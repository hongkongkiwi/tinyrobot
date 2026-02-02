//! In-memory credential storage backend
//!
//! Ephemeral storage that lasts only for the duration of the process.
//! Useful for testing and development, but not for production use
//! where credentials need to persist.

use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::credentials::storage::{CredentialValue, StorageBackend, StorageError, StorageKey};

/// In-memory credential storage backend
#[derive(Debug, Default)]
pub struct MemoryStorageBackend {
    data: Arc<RwLock<HashMap<String, CredentialValue>>>,
}

impl MemoryStorageBackend {
    /// Create a new in-memory storage backend
    pub fn new() -> Self {
        Self {
            data: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Create a new backend pre-populated with data (for testing)
    pub fn with_data(data: HashMap<String, String>) -> Self {
        let mut map = HashMap::new();
        for (key, value) in data {
            map.insert(key, CredentialValue::new(value));
        }
        Self {
            data: Arc::new(RwLock::new(map)),
        }
    }

    /// Clear all credentials
    pub async fn clear(&self) {
        self.data.write().await.clear();
    }

    /// Get the number of stored credentials
    pub async fn len(&self) -> usize {
        self.data.read().await.len()
    }

    /// Check if empty
    pub async fn is_empty(&self) -> bool {
        self.data.read().await.is_empty()
    }
}

#[async_trait]
impl StorageBackend for MemoryStorageBackend {
    async fn get(&self, key: &StorageKey) -> Result<Option<String>, StorageError> {
        let data = self.data.read().await;
        match data.get(&key.to_string_key()) {
            Some(value) => {
                if value.is_expired() {
                    drop(data);
                    self.delete(key).await?;
                    Ok(None)
                } else {
                    Ok(Some(value.value.clone()))
                }
            }
            None => Ok(None),
        }
    }

    async fn set(&self, key: &StorageKey, value: &str) -> Result<(), StorageError> {
        let string_key = key.to_string_key();
        let mut credential = CredentialValue::new(value);

        // Preserve creation time if updating
        {
            let data = self.data.read().await;
            if let Some(existing) = data.get(&string_key) {
                credential.created_at = existing.created_at;
            }
        }

        self.data.write().await.insert(string_key, credential);
        Ok(())
    }

    async fn delete(&self, key: &StorageKey) -> Result<(), StorageError> {
        self.data.write().await.remove(&key.to_string_key());
        Ok(())
    }

    async fn list(&self) -> Result<Vec<StorageKey>, StorageError> {
        let data = self.data.read().await;
        let keys: Vec<StorageKey> = data
            .keys()
            .filter_map(|k| StorageKey::from_string_key(k))
            .collect();
        Ok(keys)
    }

    fn name(&self) -> &'static str {
        "memory"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_memory_backend_basic() {
        let backend = MemoryStorageBackend::new();

        let key = StorageKey::new("api-key", "test", "default");

        // Test set and get
        backend.set(&key, "secret123").await.unwrap();
        assert_eq!(
            backend.get(&key).await.unwrap(),
            Some("secret123".to_string())
        );

        // Test update
        backend.set(&key, "new-secret").await.unwrap();
        assert_eq!(
            backend.get(&key).await.unwrap(),
            Some("new-secret".to_string())
        );

        // Test delete
        backend.delete(&key).await.unwrap();
        assert_eq!(backend.get(&key).await.unwrap(), None);
    }

    #[tokio::test]
    async fn test_memory_backend_list() {
        let backend = MemoryStorageBackend::new();

        let key1 = StorageKey::new("api-key", "test", "key1");
        let key2 = StorageKey::new("api-key", "test", "key2");

        backend.set(&key1, "value1").await.unwrap();
        backend.set(&key2, "value2").await.unwrap();

        let keys = backend.list().await.unwrap();
        assert_eq!(keys.len(), 2);
    }

    #[tokio::test]
    async fn test_memory_backend_with_data() {
        let mut data = HashMap::new();
        data.insert("api-key:test:key1".to_string(), "value1".to_string());
        data.insert("api-key:test:key2".to_string(), "value2".to_string());

        let backend = MemoryStorageBackend::with_data(data);

        let key1 = StorageKey::new("api-key", "test", "key1");
        assert_eq!(
            backend.get(&key1).await.unwrap(),
            Some("value1".to_string())
        );
        assert_eq!(backend.len().await, 2);
    }
}
