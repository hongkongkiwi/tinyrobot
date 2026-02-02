//! Session integrity — HMAC-SHA256 tamper detection for session files.
//!
//! Provides transparent signing on save and verification on load. If a session
//! file is modified outside the application, the HMAC verification will fail
//! and the session will be rejected.

use std::path::Path;

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

/// HMAC key length (256 bits = 32 bytes).
const KEY_LENGTH: usize = 32;

/// Type alias for HMAC-SHA256.
type HmacSha256 = Hmac<Sha256>;

/// Errors that can occur during session integrity operations.
#[derive(Debug, thiserror::Error)]
pub enum IntegrityError {
    #[error("HMAC verification failed — session may have been tampered with")]
    Tampered,
    #[error("Invalid HMAC length")]
    InvalidLength,
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Serialization(String),
}

/// Session integrity verifier using HMAC-SHA256.
pub struct SessionIntegrity {
    key: [u8; KEY_LENGTH],
}

impl SessionIntegrity {
    /// Create a new integrity verifier with the given key.
    ///
    /// The key should be 32 bytes. If a shorter key is provided, it will be
    /// hashed to 32 bytes. If a longer key is provided, it will be truncated.
    pub fn new(key: &[u8]) -> Self {
        let mut full_key = [0u8; KEY_LENGTH];
        if key.len() >= KEY_LENGTH {
            full_key.copy_from_slice(&key[..KEY_LENGTH]);
        } else {
            // Derive 32-byte key from shorter input using simple hash
            let hash = sha2::Sha256::digest(key);
            full_key.copy_from_slice(&hash);
        }
        Self { key: full_key }
    }

    /// Derive a key from an environment variable or config string.
    pub fn from_env_or_config(env_var: Option<&str>, config_key: Option<&str>) -> Self {
        let key_material = env_var
            .and_then(|v| std::env::var(v).ok())
            .or_else(|| config_key.map(|s| s.to_string()))
            .unwrap_or_else(|| {
                // Generate a random key if none provided
                use rand::RngCore;
                let mut key = [0u8; 32];
                rand::thread_rng().fill_bytes(&mut key);
                tracing::warn!(
                    "No session integrity key configured — using ephemeral key. Sessions won't survive restart."
                );
                hex::encode(key)
            });
        Self::new(key_material.as_bytes())
    }

    /// Sign session data and return the HMAC tag.
    pub fn sign(&self, data: &[u8]) -> Vec<u8> {
        let mut mac = HmacSha256::new_from_slice(&self.key).expect("HMAC can handle any key size");
        mac.update(data);
        mac.finalize().into_bytes().to_vec()
    }

    /// Verify session data against an HMAC tag.
    ///
    /// Returns `true` if the tag is valid, `false` otherwise.
    pub fn verify(&self, data: &[u8], tag: &[u8]) -> bool {
        let mut mac = match HmacSha256::new_from_slice(&self.key) {
            Ok(m) => m,
            Err(_) => return false,
        };
        mac.update(data);
        mac.verify_slice(tag).is_ok()
    }

    /// Sign a session and return the data with embedded HMAC.
    ///
    /// Format: `data_len:4 | data | hmac:32`
    pub fn sign_session(&self, data: &[u8]) -> Vec<u8> {
        let tag = self.sign(data);
        let mut result = Vec::with_capacity(4 + data.len() + tag.len());
        result.extend_from_slice(&(u32::try_from(data.len()).unwrap_or(0)).to_be_bytes());
        result.extend_from_slice(data);
        result.extend_from_slice(&tag);
        result
    }

    /// Verify a signed session and return the original data.
    ///
    /// Returns `Err` if the HMAC verification fails.
    pub fn verify_session(&self, signed_data: &[u8]) -> Result<Vec<u8>, IntegrityError> {
        if signed_data.len() < 4 + 32 {
            return Err(IntegrityError::InvalidLength);
        }

        let data_len = u32::from_be_bytes([
            signed_data[0],
            signed_data[1],
            signed_data[2],
            signed_data[3],
        ]) as usize;

        if signed_data.len() < 4 + data_len + 32 {
            return Err(IntegrityError::InvalidLength);
        }

        let data = &signed_data[4..4 + data_len];
        let tag = &signed_data[4 + data_len..4 + data_len + 32];

        if !self.verify(data, tag) {
            return Err(IntegrityError::Tampered);
        }

        Ok(data.to_vec())
    }

    /// Save a signed session to disk.
    pub async fn save_session(&self, path: &Path, data: &[u8]) -> Result<(), IntegrityError> {
        let signed = self.sign_session(data);
        tokio::fs::write(path, signed).await?;
        Ok(())
    }

    /// Load and verify a session from disk.
    pub async fn load_session(&self, path: &Path) -> Result<Vec<u8>, IntegrityError> {
        let signed = tokio::fs::read(path).await?;
        self.verify_session(&signed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sign_and_verify() {
        let integrity = SessionIntegrity::new(b"test_key_12345");
        let data = b"session data here";
        let tag = integrity.sign(data);
        assert!(integrity.verify(data, &tag));
    }

    #[test]
    fn test_verify_fails_on_tampered_data() {
        let integrity = SessionIntegrity::new(b"test_key_12345");
        let data = b"session data here";
        let tag = integrity.sign(data);
        let tampered_data = b"tampered data";
        assert!(!integrity.verify(tampered_data, &tag));
    }

    #[test]
    fn test_sign_and_verify_session() {
        let integrity = SessionIntegrity::new(b"test_key");
        let data = b"session data here";
        let signed = integrity.sign_session(data);
        let verified = integrity.verify_session(&signed).unwrap();
        assert_eq!(verified, data);
    }

    #[test]
    fn test_verify_session_detects_tampering() {
        let integrity = SessionIntegrity::new(b"test_key");
        let data = b"session data here";
        let mut signed = integrity.sign_session(data);
        // Tamper with the data portion
        signed[10] ^= 0xFF;
        assert!(integrity.verify_session(&signed).is_err());
    }

    #[test]
    fn test_short_key_derivation() {
        // Short key should be derived to 32 bytes
        let integrity = SessionIntegrity::new(b"short");
        let data = b"test data";
        let tag = integrity.sign(data);
        assert_eq!(tag.len(), 32);
        assert!(integrity.verify(data, &tag));
    }
}
