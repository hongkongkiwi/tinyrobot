//! Plugin Signature Verification
//!
//! Provides cryptographic signature verification for plugin manifests and binaries.
//! Supports Ed25519 signature scheme.

use crate::plugins::loader::PluginManifest;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use ed25519_dalek::{Signature, Signer, Verifier, VerifyingKey};
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum SignatureError {
    #[error("Invalid signature format: {0}")]
    InvalidFormat(String),

    #[error("Signature verification failed: {0}")]
    VerificationFailed(String),

    #[error("No public key provided for verification")]
    NoPublicKey,

    #[error("Unsupported signature algorithm: {0}")]
    UnsupportedAlgorithm(String),

    #[error("Signature expired (not implemented)")]
    Expired,

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

/// Signature algorithm types
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SignatureAlgorithm {
    #[serde(rename = "ed25519")]
    Ed25519,
}

/// Information about the signing key
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SigningKeyInfo {
    /// Key fingerprint (hex encoded)
    pub fingerprint: String,
    /// Key type
    pub algorithm: SignatureAlgorithm,
    /// Key creation timestamp
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// Key description or owner
    pub description: Option<String>,
}

/// Signed plugin package
#[derive(Debug, Clone)]
pub struct SignedPlugin {
    /// The plugin manifest
    pub manifest: PluginManifest,
    /// The raw WASM bytes
    pub wasm_bytes: Vec<u8>,
    /// The signature (raw bytes)
    pub signature: Vec<u8>,
    /// The algorithm used
    pub algorithm: SignatureAlgorithm,
    /// The signer's public key fingerprint
    pub key_fingerprint: String,
    /// The signing timestamp
    pub signed_at: chrono::DateTime<chrono::Utc>,
}

/// Data to be signed (manifest + wasm hash)
#[derive(Serialize)]
struct SignableData<'a> {
    /// The plugin manifest JSON
    manifest: &'a PluginManifest,
    /// SHA-256 hash of the WASM bytes
    wasm_hash: &'a str,
    /// Timestamp of signing
    timestamp: chrono::DateTime<chrono::Utc>,
}

/// Plugin publisher registry for trusted keys
#[derive(Debug, Default)]
pub struct PublisherRegistry {
    trusted_keys: std::collections::HashMap<String, VerifyingKey>,
    revoked_keys: std::collections::HashSet<String>,
}

impl PublisherRegistry {
    /// Create a new publisher registry
    pub fn new() -> Self {
        Self {
            trusted_keys: std::collections::HashMap::new(),
            revoked_keys: std::collections::HashSet::new(),
        }
    }

    /// Add a trusted public key (from 32-byte slice)
    pub fn add_trusted_key(
        &mut self,
        fingerprint: &str,
        public_key_bytes: &[u8],
    ) -> Result<(), SignatureError> {
        let key_array: [u8; 32] = public_key_bytes
            .try_into()
            .map_err(|e| SignatureError::InvalidFormat(format!("Expected 32 bytes, got {}", e)))?;
        let verifying_key = VerifyingKey::from_bytes(&key_array)
            .map_err(|e| SignatureError::InvalidFormat(e.to_string()))?;

        self.trusted_keys
            .insert(fingerprint.to_string(), verifying_key);
        Ok(())
    }

    /// Revoke a key by fingerprint
    pub fn revoke_key(&mut self, fingerprint: &str) {
        self.revoked_keys.insert(fingerprint.to_string());
    }

    /// Check if a key is trusted and not revoked
    pub fn is_trusted(&self, fingerprint: &str) -> bool {
        self.trusted_keys.contains_key(fingerprint) && !self.revoked_keys.contains(fingerprint)
    }

    /// Get a trusted key by fingerprint
    pub fn get_key(&self, fingerprint: &str) -> Option<&VerifyingKey> {
        if self.is_trusted(fingerprint) {
            self.trusted_keys.get(fingerprint)
        } else {
            None
        }
    }
}

/// Compute SHA-256 hash of WASM bytes
pub fn compute_wasm_hash(wasm_bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(wasm_bytes);
    let result = hasher.finalize();
    hex::encode(result)
}

/// Sign plugin data with Ed25519 key
pub fn sign_plugin(
    manifest: &PluginManifest,
    wasm_bytes: &[u8],
    signing_key: &ed25519_dalek::SigningKey,
) -> Result<(String, String, chrono::DateTime<chrono::Utc>), SignatureError> {
    let timestamp = chrono::Utc::now();

    // Compute WASM hash
    let wasm_hash = compute_wasm_hash(wasm_bytes);

    // Create signable data
    let signable_data = SignableData {
        manifest,
        wasm_hash: &wasm_hash,
        timestamp,
    };

    // Serialize
    let signable_bytes = serde_json::to_vec(&signable_data)
        .map_err(|e| SignatureError::InvalidFormat(e.to_string()))?;

    // Sign
    let signature = signing_key.sign(&signable_bytes);

    // Get fingerprint of verifying key
    let verifying_key: VerifyingKey = signing_key.verifying_key();
    let fingerprint = hex::encode(verifying_key.as_bytes());

    Ok((
        STANDARD.encode(signature.to_bytes()),
        fingerprint,
        timestamp,
    ))
}

/// Verify a signed plugin against a registry
pub fn verify_signed_plugin(
    signed_plugin: &SignedPlugin,
    registry: &PublisherRegistry,
) -> Result<bool, SignatureError> {
    // Check if key is trusted
    let key = registry.get_key(&signed_plugin.key_fingerprint).ok_or(
        SignatureError::VerificationFailed("Key not found or not trusted".to_string()),
    )?;

    // Compute WASM hash
    let wasm_hash = compute_wasm_hash(&signed_plugin.wasm_bytes);

    // Create signable data
    let signable_data = SignableData {
        manifest: &signed_plugin.manifest,
        wasm_hash: &wasm_hash,
        timestamp: signed_plugin.signed_at,
    };

    // Serialize
    let signable_bytes = serde_json::to_vec(&signable_data)
        .map_err(|e| SignatureError::InvalidFormat(e.to_string()))?;

    // Decode signature
    let sig_array: [u8; 64] =
        signed_plugin.signature.as_slice().try_into().map_err(|e| {
            SignatureError::InvalidFormat(format!("Signature must be 64 bytes: {}", e))
        })?;
    let signature = Signature::from_bytes(&sig_array);

    // Verify
    key.verify(&signable_bytes, &signature)
        .map_err(|e| SignatureError::VerificationFailed(e.to_string()))?;

    Ok(true)
}

/// Load a signed plugin from files
pub fn load_signed_plugin(
    manifest_path: &Path,
    wasm_path: &Path,
) -> Result<SignedPlugin, SignatureError> {
    // Load manifest
    let manifest_content = std::fs::read_to_string(manifest_path)
        .map_err(|e| SignatureError::InvalidFormat(e.to_string()))?;
    let manifest: PluginManifest = serde_json::from_str(&manifest_content)
        .map_err(|e| SignatureError::InvalidFormat(e.to_string()))?;

    // Load WASM
    let wasm_bytes = std::fs::read(wasm_path)?;

    // Extract signature info from manifest (clone to avoid borrow issues)
    let signature = manifest
        .signature
        .as_ref()
        .ok_or(SignatureError::NoPublicKey)?
        .clone();
    let algorithm = manifest
        .signature_type
        .as_ref()
        .map(|s| s.clone())
        .unwrap_or_else(|| "ed25519".to_string());
    let fingerprint = manifest
        .public_key_fingerprint
        .as_ref()
        .ok_or(SignatureError::NoPublicKey)?
        .clone();
    let signed_at = manifest
        .published_at
        .as_ref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.with_timezone(&chrono::Utc))
        .unwrap_or_else(chrono::Utc::now);

    // Clone manifest for the signed plugin
    let manifest_clone = manifest.clone();

    Ok(SignedPlugin {
        manifest: manifest_clone,
        wasm_bytes,
        signature: STANDARD
            .decode(&signature)
            .map_err(|e| SignatureError::InvalidFormat(e.to_string()))?,
        algorithm: if algorithm == "ed25519" {
            SignatureAlgorithm::Ed25519
        } else {
            SignatureAlgorithm::Ed25519 // Default to Ed25519
        },
        key_fingerprint: fingerprint,
        signed_at,
    })
}

/// Generate a new signing key pair
pub fn generate_signing_key() -> (ed25519_dalek::SigningKey, String) {
    let mut secret_key_bytes = [0u8; 32];
    OsRng.fill_bytes(&mut secret_key_bytes);
    let signing_key = ed25519_dalek::SigningKey::from_bytes(&secret_key_bytes);
    let verifying_key: VerifyingKey = signing_key.verifying_key();
    let fingerprint = hex::encode(verifying_key.as_bytes());
    (signing_key, fingerprint)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_signing_key() {
        let (key, fingerprint) = generate_signing_key();
        assert_eq!(fingerprint.len(), 64); // Ed25519 public key is 32 bytes = 64 hex chars
        assert!(!fingerprint.is_empty());
        let _verifying_key: VerifyingKey = key.verifying_key();
    }

    #[test]
    fn test_compute_wasm_hash() {
        let wasm = b"hello wasm world";
        let hash1 = compute_wasm_hash(wasm);
        let hash2 = compute_wasm_hash(wasm);
        assert_eq!(hash1, hash2);
        assert_eq!(hash1.len(), 64); // SHA-256 produces 64 hex chars
    }

    #[test]
    fn test_sign_and_verify() {
        let (signing_key, fingerprint) = generate_signing_key();

        let mut manifest = PluginManifest {
            id: "test-plugin".to_string(),
            name: "Test Plugin".to_string(),
            description: "A test plugin".to_string(),
            version: "1.0.0".to_string(),
            kind: crate::plugins::loader::PluginKind::Tool,
            author: Some("Test Author".to_string()),
            contributors: None,
            homepage: None,
            repository: None,
            bugs: None,
            license: Some("MIT".to_string()),
            funding: None,
            categories: None,
            keywords: None,
            capabilities: None,
            dependencies: None,
            peer_dependencies: None,
            min_version: None,
            max_version: None,
            notes: None,
            readme_path: None,
            readme_content: None,
            changelog_path: None,
            changelog_content: None,
            publisher_id: None,
            signature: None,
            signature_type: None,
            public_key_fingerprint: None,
            published_at: None,
            verified: None,
        };

        let wasm_bytes = b"test wasm content";

        let (sig_b64, returned_fingerprint, _timestamp) =
            sign_plugin(&manifest, wasm_bytes, &signing_key).unwrap();
        assert_eq!(fingerprint, returned_fingerprint);

        // Set up registry and verify
        let mut registry = PublisherRegistry::new();
        let verifying_key: VerifyingKey = signing_key.verifying_key();
        registry.add_trusted_key(&fingerprint, verifying_key.as_bytes());

        // Update manifest with signature info
        manifest.signature = Some(sig_b64.clone());
        manifest.public_key_fingerprint = Some(fingerprint.clone());

        let signed_plugin = SignedPlugin {
            manifest: manifest.clone(),
            wasm_bytes: wasm_bytes.to_vec(),
            signature: STANDARD.decode(&sig_b64).unwrap(),
            algorithm: SignatureAlgorithm::Ed25519,
            key_fingerprint: fingerprint,
            signed_at: chrono::Utc::now(),
        };

        let result = verify_signed_plugin(&signed_plugin, &registry);
        assert!(result.unwrap());
    }

    #[test]
    fn test_trusted_key_revocation() {
        let mut registry = PublisherRegistry::new();
        let (signing_key, fingerprint) = generate_signing_key();
        let verifying_key: VerifyingKey = signing_key.verifying_key();

        // Add key
        registry.add_trusted_key(&fingerprint, verifying_key.as_bytes());
        assert!(registry.is_trusted(&fingerprint));

        // Revoke key
        registry.revoke_key(&fingerprint);
        assert!(!registry.is_trusted(&fingerprint));
    }
}
