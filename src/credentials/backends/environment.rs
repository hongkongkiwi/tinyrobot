//! Environment variable credential storage backend
//!
//! Stores credentials in environment variables.
//! Useful for container deployments and CI/CD pipelines.
//! Note: Environment variables are visible to all processes in the same session.

use async_trait::async_trait;
use std::env;
use std::sync::Mutex;

use crate::credentials::storage::{StorageBackend, StorageError, StorageKey};

/// Environment variable storage backend
///
/// Credentials are stored as environment variables with a configurable prefix.
/// The key format is: `{prefix}_{KIND}_{AGENT_ID}_{ID}` (uppercase, with colons replaced by underscores)
///
/// Example:
/// - Key: `api-key:anthropic:default`
/// - Env var: `TINYROBOT_API_KEY_ANTHROPIC_DEFAULT`
#[derive(Debug)]
pub struct EnvironmentStorageBackend {
    prefix: String,
    // Track which env vars we set (for listing and cleanup)
    tracked_vars: Mutex<Vec<String>>,
}

impl EnvironmentStorageBackend {
    /// Create a new environment storage backend with default prefix
    pub fn new() -> Self {
        Self::with_prefix("TINYROBOT")
    }

    /// Create a new backend with custom prefix
    pub fn with_prefix(prefix: impl Into<String>) -> Self {
        Self {
            prefix: prefix.into(),
            tracked_vars: Mutex::new(Vec::new()),
        }
    }

    /// Convert a storage key to an environment variable name
    fn key_to_env_var(&self, key: &StorageKey) -> String {
        let key_str = format!("{}_{}_{}_{}", self.prefix, key.kind, key.agent_id, key.id);
        key_str.to_uppercase().replace(['-', ':'], "_")
    }

    /// Convert an environment variable name back to a storage key (best effort)
    fn env_var_to_key(&self, env_var: &str) -> Option<StorageKey> {
        let prefix = format!("{}_", self.prefix).to_uppercase();
        if !env_var.to_uppercase().starts_with(&prefix) {
            return None;
        }

        // Remove prefix and parse
        let parts: Vec<&str> = env_var[prefix.len()..].split('_').collect();
        if parts.len() >= 3 {
            // Join all parts except first and last for agent_id (which might contain underscores)
            let kind = parts[0].to_lowercase();
            let id = parts[parts.len() - 1].to_lowercase();
            let agent_id = parts[1..parts.len() - 1].join("_").to_lowercase();

            Some(StorageKey::new(kind, agent_id, id))
        } else {
            None
        }
    }
}

impl Default for EnvironmentStorageBackend {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl StorageBackend for EnvironmentStorageBackend {
    async fn get(&self, key: &StorageKey) -> Result<Option<String>, StorageError> {
        let env_var = self.key_to_env_var(key);
        match env::var(&env_var) {
            Ok(value) => Ok(Some(value)),
            Err(env::VarError::NotPresent) => Ok(None),
            Err(env::VarError::NotUnicode(_)) => Err(StorageError::IoError(format!(
                "Environment variable {} contains invalid Unicode",
                env_var
            ))),
        }
    }

    async fn set(&self, key: &StorageKey, value: &str) -> Result<(), StorageError> {
        let env_var = self.key_to_env_var(key);

        // Note: We can only set env vars for the current process
        // This won't persist across process restarts
        env::set_var(&env_var, value);

        // Track this variable
        let mut tracked = self.tracked_vars.lock().unwrap();
        if !tracked.contains(&env_var) {
            tracked.push(env_var);
        }

        Ok(())
    }

    async fn delete(&self, key: &StorageKey) -> Result<(), StorageError> {
        let env_var = self.key_to_env_var(key);
        env::remove_var(&env_var);

        // Remove from tracking
        let mut tracked = self.tracked_vars.lock().unwrap();
        tracked.retain(|v| v != &env_var);

        Ok(())
    }

    async fn list(&self) -> Result<Vec<StorageKey>, StorageError> {
        let tracked = self.tracked_vars.lock().unwrap();
        let keys: Vec<StorageKey> = tracked
            .iter()
            .filter_map(|v| self.env_var_to_key(v))
            .collect();
        Ok(keys)
    }

    fn name(&self) -> &'static str {
        "environment"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_environment_backend_basic() {
        let backend = EnvironmentStorageBackend::new();

        let key = StorageKey::new("api-key", "test", "default");

        // Test set and get
        backend.set(&key, "secret123").await.unwrap();
        assert_eq!(
            backend.get(&key).await.unwrap(),
            Some("secret123".to_string())
        );

        // Test delete
        backend.delete(&key).await.unwrap();
        assert_eq!(backend.get(&key).await.unwrap(), None);
    }

    #[test]
    fn test_key_to_env_var() {
        let backend = EnvironmentStorageBackend::with_prefix("MYAPP");
        let key = StorageKey::new("api-key", "anthropic", "default");

        let env_var = backend.key_to_env_var(&key);
        assert_eq!(env_var, "MYAPP_API_KEY_ANTHROPIC_DEFAULT");
    }

    #[test]
    fn test_env_var_roundtrip() {
        let backend = EnvironmentStorageBackend::new();
        let key = StorageKey::new("apikey", "anthropic", "default");

        let env_var = backend.key_to_env_var(&key);
        let parsed = backend.env_var_to_key(&env_var).unwrap();

        assert_eq!(key.kind, parsed.kind);
        assert_eq!(key.agent_id, parsed.agent_id);
        assert_eq!(key.id, parsed.id);
    }
}
