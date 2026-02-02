//! KeePassXC credential storage backend
//!
//! Stores credentials in a KeePassXC database file (.kdbx).
//!
//! Requires:
//! - keepassxc-cli tool (for CLI access), OR
//! - keepass Rust library (for native Rust access)
//!
//! This backend supports both approaches:
//! - Using keepassxc-cli (external binary, more portable)
//! - Using keepass (native Rust, no external dependency)

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::fmt::Debug;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::credentials::storage::{StorageBackend, StorageError, StorageKey};

/// Configuration for KeePassXC backend
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeePassXCStorageConfig {
    /// Path to the KeePassXC database file (.kdbx)
    pub database_path: PathBuf,
    /// Password for the database (or "env:VAR_NAME" to read from env var)
    pub password: Option<String>,
    /// Path to the key file (optional)
    pub key_file: Option<PathBuf>,
    /// Path to keepassxc-cli executable (default: "keepassxc-cli")
    pub cli_path: Option<PathBuf>,
    /// Whether to use native keepass library instead of CLI (default: false)
    pub use_native: Option<bool>,
    /// Path to find entries (relative path in database)
    pub base_path: Option<String>,
}

impl KeePassXCStorageConfig {
    /// Create config with password from environment variable
    pub fn with_password_env(database_path: PathBuf, env_var: &str) -> Self {
        Self {
            database_path,
            password: Some(format!("env:{}", env_var)),
            key_file: None,
            cli_path: None,
            use_native: None,
            base_path: None,
        }
    }
}

/// KeePassXC credential storage backend
#[derive(Debug)]
pub struct KeePassXcStorageBackend {
    database_path: PathBuf,
    password: String,
    key_file: Option<PathBuf>,
    cli_path: PathBuf,
    use_native: bool,
    base_path: Option<String>,
    /// Cache for entries to avoid repeated decryption
    cache: Arc<RwLock<KeePassCache>>,
}

type KeePassCache = serde_json::Map<String, String>;

impl KeePassXcStorageBackend {
    /// Create a new KeePassXC backend with configuration
    pub fn new(config: KeePassXCStorageConfig) -> Result<Self, StorageError> {
        let password = match config.password {
            Some(p) if p.starts_with("env:") => {
                let env_var = &p[4..];
                std::env::var(env_var).map_err(|_| {
                    StorageError::ConfigError(format!("Environment variable {} not set", env_var))
                })?
            }
            Some(p) => p,
            None => {
                return Err(StorageError::ConfigError(
                    "Password is required for KeePassXC backend".to_string(),
                ));
            }
        };

        let cli_path = config
            .cli_path
            .unwrap_or_else(|| PathBuf::from("keepassxc-cli"));
        let use_native = config.use_native.unwrap_or(false);

        // If using native, verify database exists
        if !config.database_path.exists() {
            return Err(StorageError::BackendError(format!(
                "KeePassXC database not found at: {}",
                config.database_path.display()
            )));
        }

        Ok(Self {
            database_path: config.database_path,
            password,
            key_file: config.key_file,
            cli_path,
            use_native,
            base_path: config.base_path,
            cache: Arc::new(RwLock::new(serde_json::Map::new())),
        })
    }

    /// Convert a storage key to a KeePassXC entry path
    fn key_to_entry_path(&self, key: &StorageKey) -> String {
        if let Some(ref base) = self.base_path {
            format!("{}/{}/{}/{}", base, key.kind, key.agent_id, key.id)
        } else {
            format!("{}/{}/{}", key.kind, key.agent_id, key.id)
        }
    }

    /// Execute keepassxc-cli command
    fn run_cli(&self, args: &[&str]) -> Result<std::process::Output, StorageError> {
        let mut cmd = Command::new(&self.cli_path);
        cmd.args(args);
        cmd.arg("--no-password");
        cmd.arg("--quiet");

        if let Some(ref key_file) = self.key_file {
            cmd.arg("--key-file").arg(key_file);
        }

        // Pass password via stdin
        cmd.stdin(Stdio::piped());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            StorageError::BackendError(format!("Failed to spawn keepassxc-cli: {}", e))
        })?;

        // Write password to stdin
        {
            let stdin = child
                .stdin
                .as_mut()
                .ok_or_else(|| StorageError::BackendError("Failed to get stdin".to_string()))?;
            use std::io::Write;
            stdin
                .write_all(self.password.as_bytes())
                .map_err(|e| StorageError::IoError(format!("Failed to write password: {}", e)))?;
        }

        let output = child.wait_with_output().map_err(|e| {
            StorageError::BackendError(format!("Failed to wait for keepassxc-cli: {}", e))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(StorageError::BackendError(format!(
                "keepassxc-cli failed: {}",
                stderr
            )));
        }

        Ok(output)
    }

    /// Read entry using native keepass library
    async fn read_native(&self, key: &StorageKey) -> Result<Option<String>, StorageError> {
        #[cfg(feature = "keepassxc")]
        {
            // Check cache
            {
                let cache = self.cache.read().await;
                if let Some(value) = cache.get(&key.to_string_key()) {
                    return Ok(Some(value.clone()));
                }
            }

            // Open database
            let database = std::fs::File::open(&self.database_path)
                .map_err(|e| StorageError::IoError(format!("Failed to open database: {}", e)))?;

            let master_key = keepass::MasterKey::from_password(&self.password);

            let db = keepass::KeePassDatabase::open(
                &database,
                master_key,
                self.key_file.as_ref().map(|p| p.as_path()),
            )
            .map_err(|e| {
                StorageError::BackendError(format!("Failed to open KeePass database: {}", e))
            })?;

            let entry_path = self.key_to_entry_path(key);

            // Search for entry by path
            let mut found_password = None;
            if let Some(ref root_group) = db.root_group {
                found_password = self.search_entry(root_group, &entry_path);
            }

            if let Some(ref pwd) = found_password {
                // Update cache
                let mut cache = self.cache.write().await;
                cache.insert(key.to_string_key(), pwd.clone());
            }

            Ok(found_password)
        }

        #[cfg(not(feature = "keepassxc"))]
        {
            // Fallback to CLI if native feature not enabled
            self.read_cli(key).await
        }
    }

    /// Recursively search for an entry by path
    fn search_entry(&self, group: &keepass::Group, path: &str) -> Option<String> {
        // Parse the path to find the next component
        let parts: Vec<&str> = path.splitn(2, '/').collect();
        let next = parts[0];

        // Check if this is the final component (an entry)
        if parts.len() == 1 {
            // Look for an entry with this title
            for entry in &group.entries {
                if entry.title.as_deref() == Some(next) {
                    return entry.password.clone();
                }
            }
        } else {
            // Look for a subgroup with this name
            if let Some(next_group) = group.groups.iter().find(|g| g.name == next) {
                return self.search_entry(next_group, parts[1]);
            }
        }

        None
    }

    /// Read entry using CLI
    async fn read_cli(&self, key: &StorageKey) -> Result<Option<String>, StorageError> {
        // Check cache
        {
            let cache = self.cache.read().await;
            if let Some(value) = cache.get(&key.to_string_key()) {
                return Ok(Some(value.clone()));
            }
        }

        let entry_path = self.key_to_entry_path(key);
        let output = self.run_cli(&["show", &entry_path])?;

        let content = String::from_utf8_lossy(&output.stdout);

        // Parse output - typically "Password: {password}" or just the password
        let password = content
            .lines()
            .find(|l| l.starts_with("Password: "))
            .map(|l| l.trim_start_matches("Password: ").trim().to_string())
            .or_else(|| content.lines().next().map(|l| l.trim().to_string()));

        if let Some(ref pwd) = password {
            // Update cache
            let mut cache = self.cache.write().await;
            cache.insert(key.to_string_key(), pwd.clone());
        }

        Ok(password)
    }

    /// Write entry using CLI
    async fn write_cli(&self, key: &StorageKey, value: &str) -> Result<(), StorageError> {
        let entry_path = self.key_to_entry_path(key);

        // Use keepassxc-cli to add/update entry
        let mut cmd = Command::new(&self.cli_path);
        cmd.args(&["add", &entry_path]);
        cmd.arg("--no-password");
        cmd.arg("--quiet");

        if let Some(ref key_file) = self.key_file {
            cmd.arg("--key-file").arg(key_file);
        }

        cmd.stdin(Stdio::piped());
        cmd.stdout(Stdio::null());
        cmd.stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            StorageError::BackendError(format!("Failed to spawn keepassxc-cli: {}", e))
        })?;

        {
            let stdin = child
                .stdin
                .as_mut()
                .ok_or_else(|| StorageError::BackendError("Failed to get stdin".to_string()))?;
            use std::io::Write;
            stdin
                .write_all(self.password.as_bytes())
                .map_err(|e| StorageError::IoError(format!("Failed to write password: {}", e)))?;
            stdin.write_all(b"\n")?;
            stdin
                .write_all(value.as_bytes())
                .map_err(|e| StorageError::IoError(format!("Failed to write value: {}", e)))?;
        }

        let output = child.wait_with_output().map_err(|e| {
            StorageError::BackendError(format!("Failed to wait for keepassxc-cli: {}", e))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(StorageError::BackendError(format!(
                "keepassxc-cli add failed: {}",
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

    /// Remove entry using CLI
    async fn remove_cli(&self, key: &StorageKey) -> Result<(), StorageError> {
        let entry_path = self.key_to_entry_path(key);

        let output = self.run_cli(&["rm", &entry_path])?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(StorageError::BackendError(format!(
                "keepassxc-cli rm failed: {}",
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

    /// Verify the database is accessible
    async fn verify_database(&self) -> Result<(), StorageError> {
        if self.use_native {
            #[cfg(feature = "keepassxc")]
            {
                let database = std::fs::File::open(&self.database_path).map_err(|e| {
                    StorageError::IoError(format!("Failed to open database: {}", e))
                })?;

                let master_key = keepass::MasterKey::from_password(&self.password);

                let _ = keepass::KeePassDatabase::open(
                    &database,
                    master_key,
                    self.key_file.as_ref().map(|p| p.as_path()),
                )
                .map_err(|e| {
                    StorageError::BackendError(format!("Failed to open database: {}", e))
                })?;

                Ok(())
            }
            #[cfg(not(feature = "keepassxc"))]
            {
                Err(StorageError::BackendError(
                    "Native KeePass support not enabled (missing 'keepassxc' feature)".to_string(),
                ))
            }
        } else {
            // Try to list groups to verify access
            let output = self.run_cli(&["ls", "-R", "/"])?;
            Ok(())
        }
    }
}

#[async_trait]
impl StorageBackend for KeePassXcStorageBackend {
    async fn get(&self, key: &StorageKey) -> Result<Option<String>, StorageError> {
        if self.use_native {
            self.read_native(key).await
        } else {
            self.read_cli(key).await
        }
    }

    async fn set(&self, key: &StorageKey, value: &str) -> Result<(), StorageError> {
        if self.use_native {
            #[cfg(feature = "keepassxc")]
            {
                // Note: Writing to KeePass database is complex and requires
                // modifying the in-memory database and writing it back.
                // For now, we only support reading via native library.
                // Writing requires full database rewrite.
                Err(StorageError::NotAvailable(
                    "Native KeePass write support not yet implemented".to_string(),
                ))
            }
            #[cfg(not(feature = "keepassxc"))]
            {
                Err(StorageError::BackendError(
                    "Native KeePass support not enabled".to_string(),
                ))
            }
        } else {
            self.write_cli(key, value).await
        }
    }

    async fn delete(&self, key: &StorageKey) -> Result<(), StorageError> {
        if self.use_native {
            #[cfg(feature = "keepassxc")]
            {
                // Note: Deleting from KeePass database is complex.
                // For now, we only support CLI-based deletion.
                Err(StorageError::NotAvailable(
                    "Native KeePass delete support not yet implemented".to_string(),
                ))
            }
            #[cfg(not(feature = "keepassxc"))]
            {
                Err(StorageError::BackendError(
                    "Native KeePass support not enabled".to_string(),
                ))
            }
        } else {
            self.remove_cli(key).await
        }
    }

    async fn list(&self) -> Result<Vec<StorageKey>, StorageError> {
        let output = self.run_cli(&["ls", "-R", "-f", "/"])?;
        let content = String::from_utf8_lossy(&output.stdout);

        // Parse ls output to extract entry paths
        let mut keys = Vec::new();
        for line in content.lines() {
            if line.ends_with(".txt") || line.ends_with(".png") {
                // Skip attachment entries
                continue;
            }
            if line.starts_with("/") && !line.ends_with("/") {
                // This is an entry path
                let path = line.trim_start_matches('/');
                if let Some(key) = self.path_to_key(path) {
                    keys.push(key);
                }
            }
        }

        Ok(keys)
    }

    async fn is_available(&self) -> bool {
        self.verify_database().await.is_ok()
    }

    fn name(&self) -> &'static str {
        "keepassxc"
    }
}

impl KeePassXcStorageBackend {
    /// Convert a KeePassXC entry path back to a storage key
    fn path_to_key(&self, path: &str) -> Option<StorageKey> {
        // Format: {base_path}/{kind}/{agent_id}/{id}
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() >= 3 {
            let kind = parts[0].to_string();
            let id = parts[parts.len() - 1].to_string();
            let agent_id = parts[1..parts.len() - 1].join("/");

            Some(StorageKey::new(kind, agent_id, id))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_key_to_entry_path() {
        let config = KeePassXCStorageConfig {
            database_path: PathBuf::from("/test/test.kdbx"),
            password: Some("test".to_string()),
            key_file: None,
            cli_path: None,
            use_native: Some(false),
            base_path: None,
        };
        let backend = KeePassXcStorageBackend::new(config).unwrap();

        let key = StorageKey::new("api-key", "anthropic", "default");
        let path = backend.key_to_entry_path(&key);

        assert_eq!(path, "api-key/anthropic/default");
    }

    #[test]
    fn test_key_to_entry_path_with_base() {
        let config = KeePassXCStorageConfig {
            database_path: PathBuf::from("/test/test.kdbx"),
            password: Some("test".to_string()),
            key_file: None,
            cli_path: None,
            use_native: Some(false),
            base_path: Some("Tinyrobot".to_string()),
        };
        let backend = KeePassXcStorageBackend::new(config).unwrap();

        let key = StorageKey::new("api-key", "anthropic", "default");
        let path = backend.key_to_entry_path(&key);

        assert_eq!(path, "Tinyrobot/api-key/anthropic/default");
    }

    #[test]
    fn test_backend_name() {
        let config = KeePassXCStorageConfig {
            database_path: PathBuf::from("/test/test.kdbx"),
            password: Some("test".to_string()),
            key_file: None,
            cli_path: None,
            use_native: None,
            base_path: None,
        };
        let backend = KeePassXcStorageBackend::new(config).unwrap();
        assert_eq!(backend.name(), "keepassxc");
    }
}
