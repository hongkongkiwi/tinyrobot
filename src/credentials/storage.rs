//! Pluggable credential storage trait and implementations
//!
//! Provides a unified interface for credential storage with multiple backend options:
//! - File-based storage with encryption
//! - Memory-based storage (for testing)
//! - OS-native keychain (optional)
//! - AWS Parameter Store
//! - Azure Key Vault
//! - HashiCorp Vault
//!
//! Encryption providers:
//! - AES-256-GCM (default, software-based)
//! - AWS KMS
//! - Azure Key Vault

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt::Debug;
use std::sync::Arc;

/// Errors that can occur during credential storage operations
#[derive(Debug, Clone, PartialEq)]
pub enum StorageError {
    /// Storage backend is not available
    NotAvailable(String),
    /// Credential not found
    NotFound,
    /// Access denied
    AccessDenied,
    /// I/O error
    IoError(String),
    /// Serialization error
    SerializationError(String),
    /// Encryption/decryption error
    EncryptionError(String),
    /// Key too long
    KeyTooLong,
    /// Value too long
    ValueTooLong,
    /// Quota exceeded
    QuotaExceeded,
    /// Rate limit exceeded
    RateLimitExceeded,
    /// Operation timed out
    Timeout,
    /// Configuration error
    ConfigError(String),
    /// Backend-specific error
    BackendError(String),
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAvailable(msg) => write!(f, "Storage not available: {}", msg),
            Self::NotFound => write!(f, "Credential not found"),
            Self::AccessDenied => write!(f, "Access denied"),
            Self::IoError(msg) => write!(f, "I/O error: {}", msg),
            Self::SerializationError(msg) => write!(f, "Serialization error: {}", msg),
            Self::EncryptionError(msg) => write!(f, "Encryption error: {}", msg),
            Self::KeyTooLong => write!(f, "Key exceeds maximum length"),
            Self::ValueTooLong => write!(f, "Value exceeds maximum length"),
            Self::QuotaExceeded => write!(f, "Credential quota exceeded"),
            Self::RateLimitExceeded => write!(f, "Rate limit exceeded"),
            Self::Timeout => write!(f, "Operation timed out"),
            Self::ConfigError(msg) => write!(f, "Configuration error: {}", msg),
            Self::BackendError(msg) => write!(f, "Backend error: {}", msg),
        }
    }
}

impl std::error::Error for StorageError {}

/// Credential key for storage lookup
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct StorageKey {
    /// The kind of credential (e.g., "api-key", "token")
    pub kind: String,
    /// The agent or plugin ID
    pub agent_id: String,
    /// The credential identifier
    pub id: String,
}

impl StorageKey {
    /// Create a new storage key
    pub fn new(
        kind: impl Into<String>,
        agent_id: impl Into<String>,
        id: impl Into<String>,
    ) -> Self {
        Self {
            kind: kind.into(),
            agent_id: agent_id.into(),
            id: id.into(),
        }
    }

    /// Convert to a string representation for storage
    pub fn to_string_key(&self) -> String {
        format!("{}:{}:{}", self.kind, self.agent_id, self.id)
    }

    /// Parse from a string representation
    pub fn from_string_key(key: &str) -> Option<Self> {
        let parts: Vec<&str> = key.split(':').collect();
        if parts.len() == 3 {
            Some(Self {
                kind: parts[0].to_string(),
                agent_id: parts[1].to_string(),
                id: parts[2].to_string(),
            })
        } else {
            None
        }
    }
}

/// Storage backend configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum StorageConfig {
    /// File-based storage with encryption
    File(FileStorageConfig),
    /// In-memory storage (ephemeral)
    Memory,
    /// Environment variables
    Environment,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self::File(FileStorageConfig::default())
    }
}

/// File storage configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileStorageConfig {
    /// Path to the credentials file
    pub path: Option<std::path::PathBuf>,
    /// Encryption configuration
    pub encryption: EncryptionConfig,
}

impl Default for FileStorageConfig {
    fn default() -> Self {
        Self {
            path: None,
            encryption: EncryptionConfig::default(),
        }
    }
}

/// Encryption configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum EncryptionConfig {
    /// AES-256-GCM with password-derived key
    AesGcm {
        /// Key derivation salt (base64 encoded, or "env:SALT_VAR")
        salt: String,
        /// Key derivation iterations
        #[serde(default = "default_iterations")]
        iterations: u32,
    },
    /// No encryption (plaintext - not recommended for production)
    #[serde(rename = "none")]
    None,
}

impl Default for EncryptionConfig {
    fn default() -> Self {
        Self::AesGcm {
            salt: "env:TINYROBOT_ENCRYPTION_SALT".to_string(),
            iterations: default_iterations(),
        }
    }
}

fn default_iterations() -> u32 {
    100_000
}

/// Storage backend trait
#[async_trait]
pub trait StorageBackend: Send + Sync + Debug {
    /// Get a credential value
    async fn get(&self, key: &StorageKey) -> Result<Option<String>, StorageError>;

    /// Set a credential value
    async fn set(&self, key: &StorageKey, value: &str) -> Result<(), StorageError>;

    /// Delete a credential
    async fn delete(&self, key: &StorageKey) -> Result<(), StorageError>;

    /// List all credential keys (optional - not all backends support this)
    async fn list(&self) -> Result<Vec<StorageKey>, StorageError> {
        Err(StorageError::NotAvailable(
            "Listing not supported".to_string(),
        ))
    }

    /// Check if storage is available
    async fn is_available(&self) -> bool {
        true
    }

    /// Get backend name
    fn name(&self) -> &'static str;
}

/// Storage backend factory
pub struct StorageBackendFactory;

impl StorageBackendFactory {
    /// Create a storage backend from configuration
    pub async fn create(config: &StorageConfig) -> Result<Arc<dyn StorageBackend>, StorageError> {
        match config {
            StorageConfig::File(file_config) => {
                let backend = super::backends::FileStorageBackend::new(file_config.clone()).await?;
                Ok(Arc::new(backend))
            }
            StorageConfig::Memory => {
                let backend = super::backends::MemoryStorageBackend::new();
                Ok(Arc::new(backend))
            }
            StorageConfig::Environment => {
                let backend = super::backends::EnvironmentStorageBackend::new();
                Ok(Arc::new(backend))
            }
        }
    }

    /// Create the default file-based backend
    pub async fn create_default(
        state_dir: &std::path::Path,
    ) -> Result<Arc<dyn StorageBackend>, StorageError> {
        let config = FileStorageConfig {
            path: Some(state_dir.join("credentials.enc")),
            encryption: EncryptionConfig::default(),
        };
        let backend = super::backends::FileStorageBackend::new(config).await?;
        Ok(Arc::new(backend))
    }
}

/// Credential value with metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CredentialValue {
    /// The credential value
    pub value: String,
    /// Created timestamp (Unix seconds)
    pub created_at: u64,
    /// Last modified timestamp (Unix seconds)
    pub modified_at: u64,
    /// Optional expiration timestamp (Unix seconds)
    pub expires_at: Option<u64>,
    /// Metadata (e.g., description)
    #[serde(default)]
    pub metadata: HashMap<String, String>,
}

impl CredentialValue {
    /// Create a new credential value
    pub fn new(value: impl Into<String>) -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        Self {
            value: value.into(),
            created_at: now,
            modified_at: now,
            expires_at: None,
            metadata: HashMap::new(),
        }
    }

    /// Check if the credential has expired
    pub fn is_expired(&self) -> bool {
        if let Some(expires) = self.expires_at {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            now > expires
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_storage_key_roundtrip() {
        let key = StorageKey::new("api-key", "anthropic", "default");
        let string_key = key.to_string_key();
        let parsed = StorageKey::from_string_key(&string_key).unwrap();

        assert_eq!(key.kind, parsed.kind);
        assert_eq!(key.agent_id, parsed.agent_id);
        assert_eq!(key.id, parsed.id);
    }

    #[test]
    fn test_credential_value_expiry() {
        let mut cred = CredentialValue::new("secret");
        assert!(!cred.is_expired());

        // Set expiry in the past
        cred.expires_at = Some(1);
        assert!(cred.is_expired());
    }
}
