//! File-based credential storage backend with encryption support

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

use crate::credentials::storage::{
    CredentialValue, EncryptionConfig, FileStorageConfig, StorageBackend, StorageError, StorageKey,
};

/// File-based credential storage backend
#[derive(Debug)]
pub struct FileStorageBackend {
    file_path: PathBuf,
    encryption: EncryptionConfig,
    cache: Arc<RwLock<HashMap<String, CredentialValue>>>,
    lock_path: PathBuf,
}

impl FileStorageBackend {
    /// Create a new file storage backend
    pub async fn new(config: FileStorageConfig) -> Result<Self, StorageError> {
        let file_path = config
            .path
            .clone()
            .unwrap_or_else(|| get_default_credentials_path());

        // Ensure parent directory exists
        if let Some(parent) = file_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| StorageError::IoError(format!("Failed to create directory: {}", e)))?;
        }

        let lock_path = file_path.with_extension("lock");

        let backend = Self {
            file_path,
            encryption: config.encryption,
            cache: Arc::new(RwLock::new(HashMap::new())),
            lock_path,
        };

        // Load existing credentials
        backend.load().await?;

        Ok(backend)
    }

    /// Get the master encryption key
    fn get_master_key(&self) -> Result<Vec<u8>, StorageError> {
        match &self.encryption {
            EncryptionConfig::AesGcm { salt, iterations } => {
                let salt = resolve_salt(salt)?;
                derive_key_from_env(&salt, *iterations)
            }
            EncryptionConfig::None => Ok(vec![0u8; 32]),
            #[cfg(feature = "aws")]
            EncryptionConfig::AwsKms { .. } => {
                // AWS KMS doesn't need a local master key
                Ok(vec![])
            }
            #[cfg(feature = "azure")]
            EncryptionConfig::AzureKey { .. } => {
                // Azure Key Vault doesn't need a local master key
                Ok(vec![])
            }
        }
    }

    /// Encrypt data
    async fn encrypt(&self, plaintext: &str) -> Result<Vec<u8>, StorageError> {
        match &self.encryption {
            EncryptionConfig::AesGcm { .. } => {
                let key = self.get_master_key()?;
                encrypt_aes_gcm(plaintext.as_bytes(), &key)
            }
            EncryptionConfig::None => Ok(plaintext.as_bytes().to_vec()),
            #[cfg(feature = "aws")]
            EncryptionConfig::AwsKms { key_id, region } => {
                encrypt_with_aws_kms(plaintext, key_id, region).await
            }
            #[cfg(feature = "azure")]
            EncryptionConfig::AzureKey {
                vault_url,
                key_name,
            } => encrypt_with_azure_key(plaintext, vault_url, key_name).await,
        }
    }

    /// Decrypt data
    async fn decrypt(&self, ciphertext: &[u8]) -> Result<String, StorageError> {
        match &self.encryption {
            EncryptionConfig::AesGcm { .. } => {
                let key = self.get_master_key()?;
                let plaintext = decrypt_aes_gcm(ciphertext, &key)?;
                String::from_utf8(plaintext)
                    .map_err(|e| StorageError::EncryptionError(format!("Invalid UTF-8: {}", e)))
            }
            EncryptionConfig::None => String::from_utf8(ciphertext.to_vec())
                .map_err(|e| StorageError::EncryptionError(format!("Invalid UTF-8: {}", e))),
            #[cfg(feature = "aws")]
            EncryptionConfig::AwsKms { .. } => decrypt_with_aws_kms(ciphertext).await,
            #[cfg(feature = "azure")]
            EncryptionConfig::AzureKey { .. } => decrypt_with_azure_key(ciphertext).await,
        }
    }

    /// Load credentials from file
    async fn load(&self) -> Result<(), StorageError> {
        if !self.file_path.exists() {
            return Ok(());
        }

        // Acquire file lock
        let _lock = FileLock::acquire(&self.lock_path, Duration::from_secs(5)).await?;

        let mut file = File::open(&self.file_path)
            .map_err(|e| StorageError::IoError(format!("Failed to open file: {}", e)))?;

        let mut encrypted_data = Vec::new();
        file.read_to_end(&mut encrypted_data)
            .map_err(|e| StorageError::IoError(format!("Failed to read file: {}", e)))?;

        if encrypted_data.is_empty() {
            return Ok(());
        }

        // Check for magic header to determine if encrypted
        if encrypted_data.starts_with(b"TINYROBOT1") {
            // New format: encrypted
            let decrypted = self.decrypt(&encrypted_data[9..]).await?;
            let data: HashMap<String, CredentialValue> =
                serde_json::from_str(&decrypted).map_err(|e| {
                    StorageError::SerializationError(format!("Failed to parse JSON: {}", e))
                })?;
            *self.cache.write().await = data;
        } else {
            // Legacy format or plaintext JSON
            let data: HashMap<String, CredentialValue> = serde_json::from_slice(&encrypted_data)
                .map_err(|e| {
                    StorageError::SerializationError(format!("Failed to parse JSON: {}", e))
                })?;
            *self.cache.write().await = data;
        }

        Ok(())
    }

    /// Save credentials to file
    async fn save(&self) -> Result<(), StorageError> {
        // Acquire file lock
        let _lock = FileLock::acquire(&self.lock_path, Duration::from_secs(5)).await?;

        let cache = self.cache.read().await;
        let json = serde_json::to_vec_pretty(&*cache)
            .map_err(|e| StorageError::SerializationError(format!("Failed to serialize: {}", e)))?;
        drop(cache);

        // Encrypt if needed
        let data = match &self.encryption {
            EncryptionConfig::None => json,
            _ => {
                let encrypted = self.encrypt(&String::from_utf8_lossy(&json)).await?;
                let mut result = b"TINYROBOT1".to_vec();
                result.extend_from_slice(&encrypted);
                result
            }
        };

        // Atomic write: write to temp file, then rename
        let temp_path = self.file_path.with_extension("tmp");
        {
            let mut file = File::create(&temp_path)
                .map_err(|e| StorageError::IoError(format!("Failed to create temp file: {}", e)))?;
            file.write_all(&data)
                .map_err(|e| StorageError::IoError(format!("Failed to write: {}", e)))?;
            file.sync_all()
                .map_err(|e| StorageError::IoError(format!("Failed to sync: {}", e)))?;
        }

        fs::rename(&temp_path, &self.file_path)
            .map_err(|e| StorageError::IoError(format!("Failed to rename file: {}", e)))?;

        // Set restrictive permissions (Unix only)
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let permissions = fs::Permissions::from_mode(0o600);
            fs::set_permissions(&self.file_path, permissions)
                .map_err(|e| StorageError::IoError(format!("Failed to set permissions: {}", e)))?;
        }

        Ok(())
    }
}

#[async_trait]
impl StorageBackend for FileStorageBackend {
    async fn get(&self, key: &StorageKey) -> Result<Option<String>, StorageError> {
        let cache = self.cache.read().await;
        match cache.get(&key.to_string_key()) {
            Some(value) => {
                if value.is_expired() {
                    drop(cache);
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
            let cache = self.cache.read().await;
            if let Some(existing) = cache.get(&string_key) {
                credential.created_at = existing.created_at;
            }
        }

        self.cache.write().await.insert(string_key, credential);
        self.save().await
    }

    async fn delete(&self, key: &StorageKey) -> Result<(), StorageError> {
        self.cache.write().await.remove(&key.to_string_key());
        self.save().await
    }

    async fn list(&self) -> Result<Vec<StorageKey>, StorageError> {
        let cache = self.cache.read().await;
        let keys: Vec<StorageKey> = cache
            .keys()
            .filter_map(|k| StorageKey::from_string_key(k))
            .collect();
        Ok(keys)
    }

    fn name(&self) -> &'static str {
        "file"
    }
}

/// File lock for atomic operations
struct FileLock {
    lock_path: PathBuf,
}

impl FileLock {
    async fn acquire(path: &Path, timeout: Duration) -> Result<Self, StorageError> {
        let start = std::time::Instant::now();

        loop {
            match File::create(path) {
                Ok(_) => {
                    return Ok(Self {
                        lock_path: path.to_path_buf(),
                    })
                }
                Err(_) => {
                    if start.elapsed() > timeout {
                        return Err(StorageError::Timeout);
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.lock_path);
    }
}

/// Get default credentials file path
fn get_default_credentials_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".tinyrobot")
        .join("credentials.enc")
}

/// Resolve salt from environment or direct value
fn resolve_salt(salt: &str) -> Result<Vec<u8>, StorageError> {
    if salt.starts_with("env:") {
        let var_name = &salt[4..];
        std::env::var(var_name)
            .map_err(|_| {
                StorageError::ConfigError(format!("Environment variable {} not set", var_name))
            })
            .and_then(|s| base64_decode(&s))
    } else {
        base64_decode(salt)
    }
}

/// Decode base64 string
fn base64_decode(s: &str) -> Result<Vec<u8>, StorageError> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(s)
        .map_err(|e| StorageError::ConfigError(format!("Invalid base64: {}", e)))
}

/// Derive encryption key from environment variable
fn derive_key_from_env(salt: &[u8], iterations: u32) -> Result<Vec<u8>, StorageError> {
    let password = std::env::var("TINYROBOT_MASTER_KEY").map_err(|_| {
        StorageError::ConfigError("TINYROBOT_MASTER_KEY environment variable not set".to_string())
    })?;

    derive_key(&password, salt, iterations)
}

/// Derive encryption key using PBKDF2
fn derive_key(password: &str, salt: &[u8], iterations: u32) -> Result<Vec<u8>, StorageError> {
    use pbkdf2::pbkdf2_hmac;
    use sha2::Sha256;

    let mut key = vec![0u8; 32];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, iterations, &mut key);
    Ok(key)
}

/// Encrypt data using AES-256-GCM
fn encrypt_aes_gcm(plaintext: &[u8], key: &[u8]) -> Result<Vec<u8>, StorageError> {
    use aes_gcm::{
        aead::{Aead, KeyInit},
        Aes256Gcm, Nonce,
    };
    use rand::Rng;

    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| StorageError::EncryptionError(format!("Invalid key: {}", e)))?;

    // Generate random nonce
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|e| StorageError::EncryptionError(format!("Encryption failed: {}", e)))?;

    // Prepend nonce to ciphertext
    let mut result = nonce_bytes.to_vec();
    result.extend_from_slice(&ciphertext);
    Ok(result)
}

/// Decrypt data using AES-256-GCM
fn decrypt_aes_gcm(ciphertext: &[u8], key: &[u8]) -> Result<Vec<u8>, StorageError> {
    use aes_gcm::{
        aead::{Aead, KeyInit},
        Aes256Gcm, Nonce,
    };

    if ciphertext.len() < 12 {
        return Err(StorageError::EncryptionError(
            "Ciphertext too short".to_string(),
        ));
    }

    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| StorageError::EncryptionError(format!("Invalid key: {}", e)))?;

    let nonce = Nonce::from_slice(&ciphertext[..12]);
    let plaintext = cipher
        .decrypt(nonce, &ciphertext[12..])
        .map_err(|e| StorageError::EncryptionError(format!("Decryption failed: {}", e)))?;

    Ok(plaintext)
}

#[cfg(feature = "aws")]
async fn encrypt_with_aws_kms(
    plaintext: &str,
    key_id: &str,
    region: &str,
) -> Result<Vec<u8>, StorageError> {
    // AWS KMS encryption implementation would go here
    // This is a placeholder - actual implementation requires aws-sdk-kms
    Err(StorageError::NotAvailable(
        "AWS KMS encryption not yet implemented".to_string(),
    ))
}

#[cfg(feature = "aws")]
async fn decrypt_with_aws_kms(ciphertext: &[u8]) -> Result<String, StorageError> {
    // AWS KMS decryption implementation would go here
    Err(StorageError::NotAvailable(
        "AWS KMS decryption not yet implemented".to_string(),
    ))
}

#[cfg(feature = "azure")]
async fn encrypt_with_azure_key(
    plaintext: &str,
    vault_url: &str,
    key_name: &str,
) -> Result<Vec<u8>, StorageError> {
    // Azure Key Vault encryption implementation would go here
    Err(StorageError::NotAvailable(
        "Azure Key Vault encryption not yet implemented".to_string(),
    ))
}

#[cfg(feature = "azure")]
async fn decrypt_with_azure_key(ciphertext: &[u8]) -> Result<String, StorageError> {
    // Azure Key Vault decryption implementation would go here
    Err(StorageError::NotAvailable(
        "Azure Key Vault decryption not yet implemented".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_file_backend_basic() {
        let temp_dir = TempDir::new().unwrap();
        let config = FileStorageConfig {
            path: Some(temp_dir.path().join("creds.enc")),
            encryption: EncryptionConfig::None,
        };

        let backend = FileStorageBackend::new(config).await.unwrap();

        // Test set and get
        let key = StorageKey::new("api-key", "test", "default");
        backend.set(&key, "secret123").await.unwrap();

        let value = backend.get(&key).await.unwrap();
        assert_eq!(value, Some("secret123".to_string()));

        // Test delete
        backend.delete(&key).await.unwrap();
        let value = backend.get(&key).await.unwrap();
        assert_eq!(value, None);
    }

    #[test]
    fn test_encryption_roundtrip() {
        let key = b"01234567890123456789012345678901"; // 32 bytes
        let plaintext = "Hello, World!";

        let encrypted = encrypt_aes_gcm(plaintext.as_bytes(), key).unwrap();
        let decrypted = decrypt_aes_gcm(&encrypted, key).unwrap();

        assert_eq!(String::from_utf8(decrypted).unwrap(), plaintext);
    }
}
