//! Configuration hot-reload module
//!
//! Provides file watching and automatic configuration reloading with change
//! detection and notification callbacks. Uses efficient debouncing to handle
//! rapid file changes.

use parking_lot::RwLock;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio::time::sleep;

use super::{clear_cache, get_config_path, load_config, load_config_uncached, ConfigError};
use serde_json::Value;

/// Default debounce duration for config changes
const DEFAULT_DEBOUNCE_MS: u64 = 500;

/// Configuration reload errors
#[derive(Debug, thiserror::Error)]
pub enum HotReloadError {
    #[error("Config error: {0}")]
    Config(#[from] ConfigError),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Watch error: {0}")]
    Watch(String),
}

/// Type alias for config change callbacks
pub type ConfigChangeCallback = Arc<dyn Fn(&ConfigChangeEvent) + Send + Sync>;

/// Event fired when configuration changes
#[derive(Debug, Clone)]
pub struct ConfigChangeEvent {
    /// The path of the file that changed
    pub path: PathBuf,
    /// The old configuration value (None on initial load)
    pub old_config: Option<Value>,
    /// The new configuration value
    pub new_config: Value,
    /// When the change was detected
    pub changed_at: Instant,
}

/// Configuration for hot-reload behavior
#[derive(Debug, Clone)]
pub struct HotReloadConfig {
    /// Whether hot-reload is enabled
    pub enabled: bool,
    /// Debounce duration to handle rapid changes
    pub debounce_ms: u64,
    /// Whether to watch include files recursively
    pub watch_includes: bool,
    /// Whether to reload on change or just notify
    pub auto_reload: bool,
}

impl Default for HotReloadConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            debounce_ms: DEFAULT_DEBOUNCE_MS,
            watch_includes: true,
            auto_reload: true,
        }
    }
}

impl HotReloadConfig {
    /// Create from environment variables
    pub fn from_env() -> Self {
        let enabled = std::env::var("TINYROBOT_HOT_RELOAD_ENABLED")
            .ok()
            .map(|v| v != "0" && v.to_lowercase() != "false")
            .unwrap_or(true);

        let debounce_ms = std::env::var("TINYROBOT_HOT_RELOAD_DEBOUNCE_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(DEFAULT_DEBOUNCE_MS);

        let watch_includes = std::env::var("TINYROBOT_HOT_RELOAD_WATCH_INCLUDES")
            .ok()
            .map(|v| v != "0" && v.to_lowercase() != "false")
            .unwrap_or(true);

        let auto_reload = std::env::var("TINYROBOT_HOT_RELOAD_AUTO")
            .ok()
            .map(|v| v != "0" && v.to_lowercase() != "false")
            .unwrap_or(true);

        Self {
            enabled,
            debounce_ms,
            watch_includes,
            auto_reload,
        }
    }
}

/// Configuration hot-reload manager
pub struct ConfigHotReload {
    config: HotReloadConfig,
    /// Currently loaded configuration
    current_config: Arc<RwLock<Value>>,
    /// Registered change callbacks
    callbacks: Arc<RwLock<Vec<ConfigChangeCallback>>>,
    /// File watcher handle
    watcher_handle: Arc<RwLock<Option<tokio::task::JoinHandle<()>>>>,
    /// Shutdown signal sender
    shutdown_tx: Arc<RwLock<Option<mpsc::Sender<()>>>>,
}

impl ConfigHotReload {
    /// Create a new hot-reload manager
    pub fn new(config: HotReloadConfig) -> Self {
        let current_config = Arc::new(RwLock::new(Value::Object(serde_json::Map::new())));

        Self {
            config,
            current_config,
            callbacks: Arc::new(RwLock::new(Vec::new())),
            watcher_handle: Arc::new(RwLock::new(None)),
            shutdown_tx: Arc::new(RwLock::new(None)),
        }
    }

    /// Create with default configuration
    pub fn default() -> Self {
        Self::new(HotReloadConfig::default())
    }

    /// Initialize with environment-based configuration
    pub fn from_env() -> Self {
        Self::new(HotReloadConfig::from_env())
    }

    /// Get the current configuration
    pub fn current(&self) -> Value {
        self.current_config.read().clone()
    }

    /// Register a callback to be called when configuration changes
    pub fn on_change<F>(&self, callback: F)
    where
        F: Fn(&ConfigChangeEvent) + Send + Sync + 'static,
    {
        let mut callbacks = self.callbacks.write();
        callbacks.push(Arc::new(callback));
    }

    /// Start watching for configuration changes
    pub async fn start(&self) -> Result<(), HotReloadError> {
        if !self.config.enabled {
            tracing::info!("Config hot-reload is disabled");
            return Ok(());
        }

        // Stop any existing watcher
        self.stop().await;

        // Load initial config
        let initial_config = load_config()?;
        {
            let mut current = self.current_config.write();
            *current = initial_config.clone();
        }

        let config_path = get_config_path();

        // Create shutdown channel
        let (shutdown_tx, mut shutdown_rx) = mpsc::channel::<()>(1);
        {
            let mut tx = self.shutdown_tx.write();
            *tx = Some(shutdown_tx);
        }

        let callbacks = Arc::clone(&self.callbacks);
        let current_config = Arc::clone(&self.current_config);
        let debounce_ms = self.config.debounce_ms;
        let auto_reload = self.config.auto_reload;
        let config_path_clone = config_path.clone();

        // Start file watcher task
        let handle = tokio::spawn(async move {
            let mut last_modified = None;
            let mut last_change_time = Instant::now();

            loop {
                // Check for shutdown signal
                if shutdown_rx.try_recv().is_ok() {
                    tracing::debug!("Config hot-reload watcher shutting down");
                    break;
                }

                // Check if file has been modified
                if let Ok(metadata) = tokio::fs::metadata(&config_path_clone).await {
                    if let Ok(modified) = metadata.modified() {
                        let should_reload = match last_modified {
                            None => {
                                last_modified = Some(modified);
                                false
                            }
                            Some(last) if modified > last => {
                                // Debounce: wait for changes to settle
                                let elapsed = last_change_time.elapsed();
                                if elapsed >= Duration::from_millis(debounce_ms) {
                                    last_modified = Some(modified);
                                    last_change_time = Instant::now();
                                    true
                                } else {
                                    false
                                }
                            }
                            _ => false,
                        };

                        if should_reload && auto_reload {
                            // Clear cache to force reload
                            clear_cache();

                            match load_config() {
                                Ok(new_config) => {
                                    let old_config = {
                                        let mut current = current_config.write();
                                        let old = current.clone();
                                        *current = new_config.clone();
                                        old
                                    };

                                    let event = ConfigChangeEvent {
                                        path: config_path_clone.clone(),
                                        old_config: Some(old_config),
                                        new_config,
                                        changed_at: Instant::now(),
                                    };

                                    // Notify all callbacks
                                    let callbacks_list = callbacks.read();
                                    for callback in callbacks_list.iter() {
                                        callback(&event);
                                    }

                                    tracing::info!("Configuration hot-reloaded successfully");
                                }
                                Err(e) => {
                                    tracing::error!("Failed to reload configuration: {}", e);
                                }
                            }
                        }
                    }
                }

                // Sleep before next check
                sleep(Duration::from_millis(100)).await;
            }
        });

        {
            let mut watcher_handle = self.watcher_handle.write();
            *watcher_handle = Some(handle);
        }

        tracing::info!(
            config_path = %config_path.display(),
            debounce_ms = debounce_ms,
            "Started config hot-reload watcher"
        );

        Ok(())
    }

    /// Stop the file watcher
    pub async fn stop(&self) {
        // Send shutdown signal
        if let Some(tx) = self.shutdown_tx.write().take() {
            let _ = tx.send(()).await;
        }

        // Wait for watcher to complete
        if let Some(handle) = self.watcher_handle.write().take() {
            let _ = handle.await;
        }

        tracing::debug!("Config hot-reload watcher stopped");
    }

    /// Force a manual reload of the configuration
    pub async fn reload(&self) -> Result<Value, HotReloadError> {
        clear_cache();

        let new_config = load_config()?;
        let old_config = {
            let mut current = self.current_config.write();
            let old = current.clone();
            *current = new_config.clone();
            old
        };

        let event = ConfigChangeEvent {
            path: get_config_path(),
            old_config: Some(old_config),
            new_config: new_config.clone(),
            changed_at: Instant::now(),
        };

        // Notify all callbacks
        let callbacks_list = self.callbacks.read();
        for callback in callbacks_list.iter() {
            callback(&event);
        }

        Ok(new_config)
    }

    /// Check if the watcher is currently running
    pub fn is_running(&self) -> bool {
        self.watcher_handle.read().is_some()
    }
}

impl Drop for ConfigHotReload {
    fn drop(&mut self) {
        // Try to stop the watcher, but don't block since we're in a destructor
        if let Some(tx) = self.shutdown_tx.write().take() {
            let _ = tx.try_send(());
        }
    }
}

/// Global hot-reload manager instance
static GLOBAL_HOT_RELOAD: RwLock<Option<Arc<ConfigHotReload>>> = RwLock::new(None);

/// Initialize the global hot-reload manager
pub fn init_global(config: HotReloadConfig) -> Arc<ConfigHotReload> {
    let manager = Arc::new(ConfigHotReload::new(config));
    let mut global = GLOBAL_HOT_RELOAD.write();
    *global = Some(Arc::clone(&manager));
    manager
}

/// Initialize the global hot-reload manager with environment-based configuration
pub fn init_global_from_env() -> Arc<ConfigHotReload> {
    init_global(HotReloadConfig::from_env())
}

/// Get the global hot-reload manager if initialized
pub fn global() -> Option<Arc<ConfigHotReload>> {
    GLOBAL_HOT_RELOAD.read().clone()
}

/// Start the global hot-reload manager
pub async fn start_global() -> Result<(), HotReloadError> {
    if let Some(manager) = global() {
        manager.start().await
    } else {
        // Initialize and start with defaults
        let manager = init_global_from_env();
        manager.start().await
    }
}

/// Stop the global hot-reload manager
pub async fn stop_global() {
    if let Some(manager) = global() {
        manager.stop().await;
    }
    let mut global = GLOBAL_HOT_RELOAD.write();
    *global = None;
}

/// Simple file change detector for non-async contexts
pub struct FileChangeDetector {
    path: PathBuf,
    last_modified: Option<std::time::SystemTime>,
}

impl FileChangeDetector {
    /// Create a new file change detector
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            last_modified: None,
        }
    }

    /// Check if the file has changed since last check
    pub fn has_changed(&mut self) -> bool {
        match std::fs::metadata(&self.path) {
            Ok(metadata) => {
                match metadata.modified() {
                    Ok(modified) => {
                        let changed = match self.last_modified {
                            None => false, // First check
                            Some(last) => modified > last,
                        };
                        self.last_modified = Some(modified);
                        changed
                    }
                    Err(_) => false,
                }
            }
            Err(_) => false,
        }
    }

    /// Get the file path
    pub fn path(&self) -> &PathBuf {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use tempfile::TempDir;
    use tokio::time::timeout;

    #[test]
    fn test_hot_reload_config_default() {
        let config = HotReloadConfig::default();
        assert!(config.enabled);
        assert_eq!(config.debounce_ms, DEFAULT_DEBOUNCE_MS);
        assert!(config.watch_includes);
        assert!(config.auto_reload);
    }

    #[test]
    fn test_file_change_detector() {
        let dir = TempDir::new().unwrap();
        let file_path = dir.path().join("test.txt");

        // Create initial file
        let mut file = File::create(&file_path).unwrap();
        writeln!(file, "initial content").unwrap();
        drop(file);

        let mut detector = FileChangeDetector::new(file_path.clone());

        // First check should not report change (establishing baseline)
        assert!(!detector.has_changed());

        // Modify file
        std::thread::sleep(Duration::from_millis(10));
        let mut file = File::create(&file_path).unwrap();
        writeln!(file, "modified content").unwrap();
        drop(file);

        // Should detect change
        assert!(detector.has_changed());

        // Should not report change again without modification
        assert!(!detector.has_changed());
    }

    #[tokio::test]
    async fn test_config_hot_reload_lifecycle() {
        let dir = TempDir::new().unwrap();
        let config_path = dir.path().join("config.json5");

        // Create initial config
        let mut file = File::create(&config_path).unwrap();
        writeln!(file, r#"{{ "key": "initial" }}"#).unwrap();
        drop(file);

        // Temporarily override config path
        std::env::set_var("TINYROBOT_CONFIG_PATH", config_path.to_str().unwrap());

        let hot_reload = ConfigHotReload::new(HotReloadConfig {
            enabled: true,
            debounce_ms: 50,
            watch_includes: false,
            auto_reload: true,
        });

        // Track change events
        let changes = Arc::new(RwLock::new(Vec::new()));
        let changes_clone = Arc::clone(&changes);

        hot_reload.on_change(move |event| {
            let mut list = changes_clone.write();
            list.push(event.new_config.clone());
        });

        // Start watching
        hot_reload.start().await.unwrap();

        // Verify watcher is running
        assert!(hot_reload.is_running());

        // Modify config file
        std::thread::sleep(Duration::from_millis(100));
        let mut file = File::create(&config_path).unwrap();
        writeln!(file, r#"{{ "key": "modified" }}"#).unwrap();
        drop(file);

        // Wait for change to be detected
        sleep(Duration::from_millis(300)).await;

        // Stop watcher
        hot_reload.stop().await;

        // Verify watcher stopped
        assert!(!hot_reload.is_running());

        // Cleanup
        std::env::remove_var("TINYROBOT_CONFIG_PATH");
    }

    #[tokio::test]
    async fn test_manual_reload() {
        use std::io::Write;

        let dir = TempDir::new().unwrap();
        let config_path = dir.path().join("config.json5");

        // Create initial config
        {
            let mut file = File::create(&config_path).unwrap();
            write!(file, r#"{{ "key": "initial" }}"#).unwrap();
            file.flush().unwrap();
        }

        // Temporarily override config path
        std::env::set_var("TINYROBOT_CONFIG_PATH", config_path.to_str().unwrap());

        // Clear any existing cache
        clear_cache();

        let hot_reload = ConfigHotReload::new(HotReloadConfig::default());

        // Track change events
        let changes = Arc::new(RwLock::new(Vec::new()));
        let changes_clone = Arc::clone(&changes);

        hot_reload.on_change(move |event| {
            let mut list = changes_clone.write();
            list.push(event.new_config.clone());
        });

        // Small delay to ensure file timestamp changes
        sleep(Duration::from_millis(10)).await;

        // Modify config file
        {
            let mut file = File::create(&config_path).unwrap();
            write!(file, r#"{{ "key": "manual" }}"#).unwrap();
            file.flush().unwrap();
        }

        // Trigger manual reload
        let result = hot_reload.reload().await;
        assert!(result.is_ok(), "Reload failed: {:?}", result.err());

        // Verify config was loaded
        let config = result.unwrap();
        assert_eq!(
            config["key"].as_str(),
            Some("manual"),
            "Config value mismatch: {:?}",
            config
        );

        // Verify change was recorded
        let changes_list = changes.read();
        assert_eq!(changes_list.len(), 1);
        assert_eq!(changes_list[0]["key"].as_str(), Some("manual"));

        // Cleanup
        std::env::remove_var("TINYROBOT_CONFIG_PATH");
    }
}
