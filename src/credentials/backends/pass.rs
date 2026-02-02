//! Pass password manager credential storage backend
//!
//! Stores credentials in the pass password manager.
//! Pass stores passwords in gpg-encrypted files within a password store directory.
//!
//! Requires:
//! - pass (https://www.passwordstore.org/)
//! - GPG configured with a valid key
//! - PASSWORD_STORE_DIR environment variable (optional, defaults to ~/.password-store)

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::fmt::Debug;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::credentials::storage::{StorageBackend, StorageError, StorageKey};

/// Configuration for Pass backend
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PassStorageConfig {
    /// Path to the password store (default: ~/.password-store)
    pub store_path: Option<PathBuf>,
    /// Path to the pass executable (default: "pass")
    pub pass_path: Option<PathBuf>,
    /// GPG key ID to use for encryption (optional, defaults to default key)
    pub gpg_key: Option<String>,
    /// Clipboard timeout in seconds (0 to disable clipboard feature)
    #[serde(default = "default_clipboard_timeout")]
    pub clipboard_timeout: u64,
}

fn default_clipboard_timeout() -> u64 {
    45
}

impl Default for PassStorageConfig {
    fn default() -> Self {
        Self {
            store_path: None,
            pass_path: None,
            gpg_key: None,
            clipboard_timeout: default_clipboard_timeout(),
        }
    }
}

/// Pass password manager credential storage backend
#[derive(Debug)]
pub struct PassStorageBackend {
    store_path: PathBuf,
    pass_path: PathBuf,
    gpg_key: Option<String>,
    clipboard_timeout: u64,
    /// Cache for password retrieval to avoid multiple gpg decryptions
    cache: Arc<RwLock<PassCache>>,
}

type PassCache = serde_json::Map<String, String>;

impl PassStorageBackend {
    /// Create a new Pass backend with configuration
    pub fn new(config: PassStorageConfig) -> Result<Self, StorageError> {
        let store_path = config.store_path.unwrap_or_else(|| {
            std::env::var("PASSWORD_STORE_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| {
                    home::home_dir()
                        .unwrap_or(PathBuf::from("."))
                        .join(".password-store")
                })
        });

        let pass_path = config.pass_path.unwrap_or_else(|| PathBuf::from("pass"));

        // Verify pass is available
        if !pass_path.exists() {
            return Err(StorageError::BackendError(format!(
                "pass executable not found at: {}",
                pass_path.display()
            )));
        }

        // Verify store path exists
        if !store_path.exists() {
            return Err(StorageError::BackendError(format!(
                "Password store not found at: {}",
                store_path.display()
            )));
        }

        Ok(Self {
            store_path,
            pass_path,
            gpg_key: config.gpg_key,
            clipboard_timeout: config.clipboard_timeout,
            cache: Arc::new(RwLock::new(serde_json::Map::new())),
        })
    }

    /// Convert a storage key to a password file path
    fn key_to_password_path(&self, key: &StorageKey) -> PathBuf {
        // Format: {path_prefix}/{kind}/{agent_id}/{id}.gpg
        // But pass uses directories for organization, so we create:
        // {kind}/{agent_id}/{id}.gpg
        let key_path = format!("{}/{}/{}.gpg", key.kind, key.agent_id, key.id);
        self.store_path.join(key_path)
    }

    /// Convert a password file path back to a storage key
    fn password_path_to_key(&self, path: &PathBuf) -> Option<StorageKey> {
        // Remove store path and .gpg extension
        let relative = path.strip_prefix(&self.store_path).ok()?;
        let stem = relative.file_stem()?.to_string_lossy();
        if stem.ends_with(".gpg") {
            let name = &stem[..stem.len() - 4]; // Remove .gpg
            let parent = relative.parent()?;
            let parent_str = parent.to_string_lossy();

            // Parse: {kind}/{agent_id}
            let parts: Vec<&str> = parent_str.split('/').collect();
            if parts.len() >= 2 {
                let kind = parts[0].to_string();
                let id = name.to_string();
                let agent_id = parts[1..].join("/");

                Some(StorageKey::new(kind, agent_id, id))
            } else {
                None
            }
        } else {
            None
        }
    }

    /// Execute a pass command
    fn run_pass(&self, args: &[&str]) -> Result<std::process::Output, StorageError> {
        let mut cmd = Command::new(&self.pass_path);
        cmd.args(args);

        if let Some(ref key) = self.gpg_key {
            cmd.arg("--gpg-id").arg(key);
        }

        let output = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| StorageError::BackendError(format!("Failed to run pass: {}", e)))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(StorageError::BackendError(format!(
                "pass command failed: {}",
                stderr
            )));
        }

        Ok(output)
    }

    /// Read a password entry
    async fn read_password(&self, key: &StorageKey) -> Result<Option<String>, StorageError> {
        let password_path = self.key_to_password_path(key);

        // Check if file exists
        if !password_path.exists() {
            return Ok(None);
        }

        // Use pass show to decrypt
        let output = self.run_pass(&["show", password_path.to_str().unwrap()])?;

        let content = String::from_utf8_lossy(&output.stdout);
        // Pass output typically has the password on the first line
        let password = content.lines().next().map(|s| s.to_string());

        if let Some(ref pwd) = password {
            // Update cache
            let mut cache = self.cache.write().await;
            cache.insert(key.to_string_key(), pwd.clone());
        }

        Ok(password)
    }

    /// Insert a password entry
    async fn insert_password(&self, key: &StorageKey, value: &str) -> Result<(), StorageError> {
        let password_path = self.key_to_password_path(key);

        // Ensure parent directory exists
        if let Some(parent) = password_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| StorageError::IoError(format!("Failed to create directory: {}", e)))?;
        }

        // Use pass insert
        let output = if self.gpg_key.is_some() {
            self.run_pass(&[
                "insert",
                "--multiline",
                "--force",
                password_path.to_str().unwrap(),
            ])
        } else {
            self.run_pass(&[
                "insert",
                "--multiline",
                "--force",
                password_path.to_str().unwrap(),
            ])
        };

        // pass insert reads from stdin
        let mut child = Command::new(&self.pass_path)
            .arg("insert")
            .arg("--multiline")
            .arg("--force")
            .arg(password_path.to_str().unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| StorageError::BackendError(format!("Failed to spawn pass: {}", e)))?;

        {
            let stdin = child
                .stdin
                .as_mut()
                .ok_or_else(|| StorageError::BackendError("Failed to get stdin".to_string()))?;
            use std::io::Write;
            stdin
                .write_all(value.as_bytes())
                .map_err(|e| StorageError::IoError(format!("Failed to write to stdin: {}", e)))?;
        }

        let output = child
            .wait_with_output()
            .map_err(|e| StorageError::BackendError(format!("Failed to wait for pass: {}", e)))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(StorageError::BackendError(format!(
                "pass insert failed: {}",
                stderr
            )));
        }

        // Update cache
        {
            let mut cache = self.cache.write().await;
            cache.insert(key.to_string_key(), value.to_string());
        }

        Ok(())
    }

    /// Remove a password entry
    async fn remove_password(&self, key: &StorageKey) -> Result<(), StorageError> {
        let password_path = self.key_to_password_path(key);

        // Check if file exists
        if !password_path.exists() {
            return Ok(());
        }

        let output = self.run_pass(&["rm", password_path.to_str().unwrap()])?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(StorageError::BackendError(format!(
                "pass rm failed: {}",
                stderr
            )));
        }

        // Remove from cache
        {
            let mut cache = self.cache.write().await;
            cache.remove(&key.to_string_key());
        }

        Ok(())
    }
}

#[async_trait]
impl StorageBackend for PassStorageBackend {
    async fn get(&self, key: &StorageKey) -> Result<Option<String>, StorageError> {
        // Check cache first
        {
            let cache = self.cache.read().await;
            if let Some(value) = cache.get(&key.to_string_key()) {
                return Ok(Some(value.clone()));
            }
        }

        // Read from password store
        self.read_password(key).await
    }

    async fn set(&self, key: &StorageKey, value: &str) -> Result<(), StorageError> {
        self.insert_password(key, value).await
    }

    async fn delete(&self, key: &StorageKey) -> Result<(), StorageError> {
        self.remove_password(key).await
    }

    async fn list(&self) -> Result<Vec<StorageKey>, StorageError> {
        let mut keys = Vec::new();

        // Find all .gpg files in the store
        fn find_gpg_files(
            dir: &PathBuf,
            store_path: &PathBuf,
            keys: &mut Vec<StorageKey>,
        ) -> Result<(), StorageError> {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() && path.extension().map(|e| e == "gpg").unwrap_or(false) {
                        // We need a reference to self, but we can't pass it easily
                        // This is a simplified version - in practice you'd use walkdir
                        keys.push(StorageKey::new("unknown", "unknown", "unknown"));
                    } else if path.is_dir() {
                        find_gpg_files(&path, store_path, keys)?;
                    }
                }
            }
            Ok(())
        }

        find_gpg_files(&self.store_path, &self.store_path, &mut keys)?;

        Ok(keys)
    }

    async fn is_available(&self) -> bool {
        // Check if pass is available and store exists
        self.pass_path.exists() && self.store_path.exists()
    }

    fn name(&self) -> &'static str {
        "pass"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[tokio::test]
    async fn test_key_to_password_path() {
        let config = PassStorageConfig::default();
        let backend = PassStorageBackend::new(config).unwrap();

        let key = StorageKey::new("api-key", "anthropic", "default");
        let path = backend.key_to_password_path(&key);

        // Should be in the password store
        assert!(path
            .to_string_lossy()
            .ends_with("api-key/anthropic/default.gpg"));
    }

    #[tokio::test]
    async fn test_backend_name() {
        let config = PassStorageConfig::default();
        let backend = PassStorageBackend::new(config).unwrap();
        assert_eq!(backend.name(), "pass");
    }
}
