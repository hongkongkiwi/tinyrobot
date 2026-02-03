//! Cluster Certificate Authority (CA) for mTLS gateway-to-gateway authentication.
//!
//! Provides:
//! - Self-signed CA certificate generation for the cluster
//! - Node certificate signing (CSR-less flow using rcgen)
//! - CA certificate and key loading from PEM files
//! - Certificate revocation list (CRL) management
//! - Node identity extraction from certificate CN/SAN

use std::path::{Path, PathBuf};

use chrono::Datelike;
use parking_lot::RwLock;
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, IsCa, KeyPair, KeyUsagePurpose,
    SanType,
};
use rustls::pki_types::CertificateDer;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{debug, info, warn};

use super::TlsError;

// ============================================================================
// Constants
// ============================================================================

/// Default CA certificate validity in days (10 years).
const CA_VALIDITY_DAYS: i64 = 3650;

/// Default node certificate validity in days (1 year).
const NODE_CERT_VALIDITY_DAYS: i64 = 365;

/// CA certificate filename.
const CA_CERT_FILENAME: &str = "cluster-ca.pem";

/// CA private key filename.
const CA_KEY_FILENAME: &str = "cluster-ca-key.pem";

/// CRL filename.
const CRL_FILENAME: &str = "cluster-crl.json";

// ============================================================================
// CRL types
// ============================================================================

/// A revoked certificate entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevokedCert {
    /// SHA-256 fingerprint of the revoked certificate.
    pub fingerprint: String,
    /// Node ID (from the certificate CN).
    pub node_id: String,
    /// Timestamp when the certificate was revoked (Unix ms).
    pub revoked_at_ms: u64,
    /// Reason for revocation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Persisted certificate revocation list.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CertRevocationList {
    /// Schema version.
    pub version: u32,
    /// Revoked certificate entries.
    #[serde(default)]
    pub entries: Vec<RevokedCert>,
}

impl CertRevocationList {
    const VERSION: u32 = 1;

    fn new() -> Self {
        Self {
            version: Self::VERSION,
            entries: Vec::new(),
        }
    }

    /// Check whether a certificate fingerprint is revoked.
    pub fn is_revoked(&self, fingerprint: &str) -> bool {
        self.entries
            .iter()
            .any(|e| e.fingerprint.eq_ignore_ascii_case(fingerprint))
    }

    /// Revoke a certificate.
    pub fn revoke(&mut self, fingerprint: String, node_id: String, reason: Option<String>) -> bool {
        if self.is_revoked(&fingerprint) {
            return false;
        }
        self.entries.push(RevokedCert {
            fingerprint,
            node_id,
            revoked_at_ms: now_ms(),
            reason,
        });
        true
    }
}

// ============================================================================
// ClusterCA
// ============================================================================

/// Cluster Certificate Authority for mTLS.
pub struct ClusterCA {
    /// CA certificate in DER format.
    ca_cert_der: CertificateDer<'static>,
    /// CA certificate PEM (for distribution to nodes).
    ca_cert_pem: String,
    /// CA key pair (for signing node certificates).
    ca_key_pair: KeyPair,
    /// CA certificate parameters (for signing).
    ca_params: CertificateParams,
    /// Certificate revocation list.
    crl: RwLock<CertRevocationList>,
    /// Directory for storing CA files.
    ca_dir: PathBuf,
}

impl std::fmt::Debug for ClusterCA {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClusterCA")
            .field("ca_dir", &self.ca_dir)
            .field("fingerprint", &self.ca_fingerprint())
            .finish()
    }
}

impl ClusterCA {
    /// Generate a new self-signed cluster CA.
    pub fn generate(ca_dir: &Path) -> Result<Self, TlsError> {
        info!("Generating new cluster CA certificate");
        std::fs::create_dir_all(ca_dir).map_err(|e| TlsError::DirCreationError {
            path: ca_dir.display().to_string(),
            message: e.to_string(),
        })?;

        let mut params = CertificateParams::new(Vec::<String>::new())
            .map_err(|e| TlsError::CertGenerationFailed(e.to_string()))?;

        // CA distinguished name
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, "Carapace Cluster CA");
        dn.push(DnType::OrganizationName, "Carapace");
        params.distinguished_name = dn;

        // CA constraints
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];

        // Validity period
        let now = chrono::Utc::now();
        params.not_before = rcgen::date_time_ymd(now.year(), now.month() as u8, now.day() as u8);
        let future = now + chrono::Duration::days(CA_VALIDITY_DAYS);
        params.not_after =
            rcgen::date_time_ymd(future.year(), future.month() as u8, future.day() as u8);

        // Generate key pair
        let key_pair =
            KeyPair::generate().map_err(|e| TlsError::CertGenerationFailed(e.to_string()))?;

        // Self-sign the CA certificate
        let ca_cert = params
            .clone()
            .self_signed(&key_pair)
            .map_err(|e| TlsError::CertGenerationFailed(e.to_string()))?;

        let ca_cert_pem = ca_cert.pem();
        let ca_cert_der = CertificateDer::from(ca_cert.der().to_vec());

        // Persist to disk
        let cert_path = ca_dir.join(CA_CERT_FILENAME);
        let key_path = ca_dir.join(CA_KEY_FILENAME);

        std::fs::write(&cert_path, ca_cert_pem.as_bytes()).map_err(|e| {
            TlsError::CertWriteError {
                path: cert_path.display().to_string(),
                message: e.to_string(),
            }
        })?;

        let key_pem = key_pair.serialize_pem();
        std::fs::write(&key_path, key_pem.as_bytes()).map_err(|e| TlsError::KeyWriteError {
            path: key_path.display().to_string(),
            message: e.to_string(),
        })?;

        // Set restrictive permissions on the key file
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o600);
            if let Err(e) = std::fs::set_permissions(&key_path, perms) {
                warn!("Failed to set restrictive permissions on CA key file: {}", e);
            }
        }

        info!("Cluster CA generated and saved to {}", ca_dir.display());

        // Initialize empty CRL
        let crl = CertRevocationList::new();
        let crl_path = ca_dir.join(CRL_FILENAME);
        if let Ok(content) = serde_json::to_string_pretty(&crl) {
            let _ = std::fs::write(&crl_path, content.as_bytes());
        }

        Ok(Self {
            ca_cert_der,
            ca_cert_pem,
            ca_key_pair: key_pair,
            ca_params: params,
            crl: RwLock::new(crl),
            ca_dir: ca_dir.to_path_buf(),
        })
    }

    /// Load an existing cluster CA from disk.
    pub fn load(ca_dir: &Path) -> Result<Self, TlsError> {
        let cert_path = ca_dir.join(CA_CERT_FILENAME);
        let key_path = ca_dir.join(CA_KEY_FILENAME);

        if !cert_path.exists() || !key_path.exists() {
            return Err(TlsError::CertReadError {
                path: ca_dir.display().to_string(),
                message: "CA certificate or key not found".to_string(),
            });
        }

        // Load CA certificate PEM
        let ca_cert_pem =
            std::fs::read_to_string(&cert_path).map_err(|e| TlsError::CertReadError {
                path: cert_path.display().to_string(),
                message: e.to_string(),
            })?;

        // Load CA certificate DER
        let certs = super::load_certs(&cert_path)?;
        let ca_cert_der = certs
            .into_iter()
            .next()
            .ok_or_else(|| TlsError::NoCertsFound(cert_path.display().to_string()))?;

        // Load CA key pair from PEM
        let key_pem = std::fs::read_to_string(&key_path).map_err(|e| TlsError::KeyReadError {
            path: key_path.display().to_string(),
            message: e.to_string(),
        })?;
        let ca_key_pair = KeyPair::from_pem(&key_pem).map_err(|e| TlsError::KeyReadError {
            path: key_path.display().to_string(),
            message: e.to_string(),
        })?;

        // Reconstruct CA params
        let mut params = CertificateParams::new(Vec::<String>::new())
            .map_err(|e| TlsError::CertGenerationFailed(e.to_string()))?;
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, "Carapace Cluster CA");
        dn.push(DnType::OrganizationName, "Carapace");
        params.distinguished_name = dn;
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];

        // Load CRL
        let crl_path = ca_dir.join(CRL_FILENAME);
        let crl = if crl_path.exists() {
            let content = std::fs::read_to_string(&crl_path).unwrap_or_else(|_| "{}".to_string());
            serde_json::from_str(&content).unwrap_or_else(|_| {
                warn!("CRL file corrupted; starting empty");
                CertRevocationList::new()
            })
        } else {
            CertRevocationList::new()
        };

        debug!("Loaded cluster CA from {}", ca_dir.display());

        Ok(Self {
            ca_cert_der,
            ca_cert_pem,
            ca_key_pair,
            ca_params: params,
            crl: RwLock::new(crl),
            ca_dir: ca_dir.to_path_buf(),
        })
    }

    /// Load an existing CA or generate a new one.
    pub fn load_or_generate(ca_dir: &Path) -> Result<Self, TlsError> {
        let cert_path = ca_dir.join(CA_CERT_FILENAME);
        if cert_path.exists() {
            Self::load(ca_dir)
        } else {
            Self::generate(ca_dir)
        }
    }

    /// Issue a certificate for a node.
    pub fn issue_node_cert(
        &self,
        node_id: &str,
        output_dir: &Path,
    ) -> Result<NodeCertificate, TlsError> {
        info!(node_id = %node_id, "Issuing node certificate");

        std::fs::create_dir_all(output_dir).map_err(|e| TlsError::DirCreationError {
            path: output_dir.display().to_string(),
            message: e.to_string(),
        })?;

        let mut params = CertificateParams::new(vec![node_id.to_string()])
            .map_err(|e| TlsError::CertGenerationFailed(e.to_string()))?;

        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, node_id);
        dn.push(DnType::OrganizationName, "Carapace Cluster");
        params.distinguished_name = dn;

        params.is_ca = IsCa::NoCa;
        params.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];

        params.subject_alt_names =
            vec![SanType::DnsName(node_id.try_into().map_err(
                |e: rcgen::Error| TlsError::CertGenerationFailed(e.to_string()),
            )?)];

        let now = chrono::Utc::now();
        params.not_before = rcgen::date_time_ymd(now.year(), now.month() as u8, now.day() as u8);
        let future = now + chrono::Duration::days(NODE_CERT_VALIDITY_DAYS);
        params.not_after =
            rcgen::date_time_ymd(future.year(), future.month() as u8, future.day() as u8);

        let node_key_pair =
            KeyPair::generate().map_err(|e| TlsError::CertGenerationFailed(e.to_string()))?;

        let ca_cert_for_signing = self
            .ca_params
            .clone()
            .self_signed(&self.ca_key_pair)
            .map_err(|e| TlsError::CertGenerationFailed(e.to_string()))?;

        let node_cert = params
            .signed_by(&node_key_pair, &ca_cert_for_signing, &self.ca_key_pair)
            .map_err(|e| TlsError::CertGenerationFailed(e.to_string()))?;

        let cert_pem = node_cert.pem();
        let key_pem = node_key_pair.serialize_pem();
        let cert_der = CertificateDer::from(node_cert.der().to_vec());
        let fingerprint = compute_fingerprint(&cert_der);

        let cert_path = output_dir.join(format!("{}-cert.pem", node_id));
        let key_path = output_dir.join(format!("{}-key.pem", node_id));

        std::fs::write(&cert_path, cert_pem.as_bytes()).map_err(|e| TlsError::CertWriteError {
            path: cert_path.display().to_string(),
            message: e.to_string(),
        })?;

        std::fs::write(&key_path, key_pem.as_bytes()).map_err(|e| TlsError::KeyWriteError {
            path: key_path.display().to_string(),
            message: e.to_string(),
        })?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o600);
            if let Err(e) = std::fs::set_permissions(&key_path, perms) {
                warn!("Failed to set restrictive permissions on node key file: {}", e);
            }
        }

        info!(node_id = %node_id, fingerprint = %fingerprint, "Node certificate issued");

        Ok(NodeCertificate {
            node_id: node_id.to_string(),
            cert_pem,
            key_pem,
            cert_path,
            key_path,
            fingerprint,
        })
    }

    /// Revoke a node certificate by fingerprint.
    pub fn revoke_cert(
        &self,
        fingerprint: &str,
        node_id: &str,
        reason: Option<String>,
    ) -> Result<bool, TlsError> {
        let mut crl = self.crl.write();
        let added = crl.revoke(fingerprint.to_string(), node_id.to_string(), reason);

        if added {
            let crl_path = self.ca_dir.join(CRL_FILENAME);
            let content = serde_json::to_string_pretty(&*crl)
                .map_err(|e| TlsError::ConfigBuildError(e.to_string()))?;
            std::fs::write(&crl_path, content.as_bytes()).map_err(|e| {
                TlsError::CertWriteError {
                    path: crl_path.display().to_string(),
                    message: e.to_string(),
                }
            })?;
            info!(fingerprint = %fingerprint, node_id = %node_id, "Certificate revoked");
        }

        Ok(added)
    }

    /// Check whether a certificate fingerprint is revoked.
    pub fn is_revoked(&self, fingerprint: &str) -> bool {
        self.crl.read().is_revoked(fingerprint)
    }

    /// Get the CRL entries.
    pub fn crl_entries(&self) -> Vec<RevokedCert> {
        self.crl.read().entries.clone()
    }

    /// Get the CA certificate in PEM format.
    pub fn ca_cert_pem(&self) -> &str {
        &self.ca_cert_pem
    }

    /// Get the CA certificate in DER format.
    pub fn ca_cert_der(&self) -> &CertificateDer<'static> {
        &self.ca_cert_der
    }

    /// Compute the SHA-256 fingerprint of the CA certificate.
    pub fn ca_fingerprint(&self) -> String {
        compute_fingerprint(&self.ca_cert_der)
    }

    /// Get the CA directory path.
    pub fn ca_dir(&self) -> &Path {
        &self.ca_dir
    }

    /// Get the CA certificate file path.
    pub fn ca_cert_path(&self) -> PathBuf {
        self.ca_dir.join(CA_CERT_FILENAME)
    }

    /// Get the CA key file path.
    pub fn ca_key_path(&self) -> PathBuf {
        self.ca_dir.join(CA_KEY_FILENAME)
    }
}

/// Result of issuing a node certificate.
#[derive(Debug, Clone)]
pub struct NodeCertificate {
    /// Node ID embedded in the certificate CN.
    pub node_id: String,
    /// Certificate in PEM format.
    pub cert_pem: String,
    /// Private key in PEM format.
    pub key_pem: String,
    /// Path to the certificate file.
    pub cert_path: PathBuf,
    /// Path to the key file.
    pub key_path: PathBuf,
    /// SHA-256 fingerprint of the certificate.
    pub fingerprint: String,
}

/// Extract the node identity (CN) from a DER-encoded certificate.
pub fn extract_node_identity(cert_der: &CertificateDer<'_>) -> Option<String> {
    let cert_bytes = cert_der.as_ref();
    let cn_oid: &[u8] = &[0x55, 0x04, 0x03];

    for i in 0..cert_bytes.len().saturating_sub(cn_oid.len()) {
        if &cert_bytes[i..i + cn_oid.len()] == cn_oid {
            let after_oid = i + cn_oid.len();
            if after_oid + 2 < cert_bytes.len() {
                let tag = cert_bytes[after_oid];
                if tag == 0x0C || tag == 0x13 || tag == 0x16 {
                    let len = cert_bytes[after_oid + 1] as usize;
                    let start = after_oid + 2;
                    let end = start + len;
                    if end <= cert_bytes.len() {
                        if let Ok(cn) = std::str::from_utf8(&cert_bytes[start..end]) {
                            if cn != "Carapace Cluster CA" {
                                return Some(cn.to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    None
}

/// Compute the SHA-256 fingerprint of a DER-encoded certificate.
fn compute_fingerprint(cert_der: &CertificateDer<'_>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(cert_der.as_ref());
    let hash = hasher.finalize();
    hash.iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(":")
}

/// Get current time in milliseconds since Unix epoch.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(std::time::Duration::ZERO)
        .as_millis() as u64
}

/// Get the default CA directory path.
pub fn default_ca_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join("carapace")
        .join("cluster-ca")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::PrivateKeyDer;
    use tempfile::TempDir;

    #[test]
    fn test_generate_cluster_ca() {
        let dir = TempDir::new().unwrap();
        let ca = ClusterCA::generate(dir.path()).unwrap();

        assert!(dir.path().join(CA_CERT_FILENAME).exists());
        assert!(dir.path().join(CA_KEY_FILENAME).exists());

        assert!(ca.ca_cert_pem().contains("BEGIN CERTIFICATE"));
        assert!(ca.ca_cert_pem().contains("END CERTIFICATE"));

        let fp = ca.ca_fingerprint();
        let parts: Vec<&str> = fp.split(':').collect();
        assert_eq!(parts.len(), 32);
        for part in &parts {
            assert_eq!(part.len(), 2);
            assert!(part.chars().all(|c| c.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn test_load_cluster_ca() {
        let dir = TempDir::new().unwrap();
        let ca1 = ClusterCA::generate(dir.path()).unwrap();
        let fp1 = ca1.ca_fingerprint();

        let ca2 = ClusterCA::load(dir.path()).unwrap();
        let fp2 = ca2.ca_fingerprint();

        assert_eq!(fp1, fp2);
    }

    #[test]
    fn test_load_or_generate_generates() {
        let dir = TempDir::new().unwrap();
        let ca = ClusterCA::load_or_generate(dir.path()).unwrap();
        assert!(!ca.ca_fingerprint().is_empty());
    }

    #[test]
    fn test_load_or_generate_loads_existing() {
        let dir = TempDir::new().unwrap();
        let ca1 = ClusterCA::generate(dir.path()).unwrap();
        let fp1 = ca1.ca_fingerprint();

        let ca2 = ClusterCA::load_or_generate(dir.path()).unwrap();
        assert_eq!(fp1, ca2.ca_fingerprint());
    }

    #[test]
    fn test_issue_node_cert() {
        let dir = TempDir::new().unwrap();
        let ca = ClusterCA::generate(dir.path()).unwrap();

        let node_dir = dir.path().join("nodes");
        let node_cert = ca.issue_node_cert("node-alpha", &node_dir).unwrap();

        assert_eq!(node_cert.node_id, "node-alpha");
        assert!(node_cert.cert_pem.contains("BEGIN CERTIFICATE"));
        assert!(node_cert.key_pem.contains("BEGIN PRIVATE KEY"));
        assert_ne!(node_cert.fingerprint, ca.ca_fingerprint());
    }

    #[test]
    fn test_crl_operations() {
        let dir = TempDir::new().unwrap();
        let ca = ClusterCA::generate(dir.path()).unwrap();

        let node_dir = dir.path().join("nodes");
        let node_cert = ca.issue_node_cert("node-revoke", &node_dir).unwrap();

        assert!(!ca.is_revoked(&node_cert.fingerprint));

        let revoked = ca
            .revoke_cert(&node_cert.fingerprint, "node-revoke", Some("compromised".to_string()))
            .unwrap();
        assert!(revoked);
        assert!(ca.is_revoked(&node_cert.fingerprint));

        let entries = ca.crl_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].reason, Some("compromised".to_string()));
    }

    #[test]
    fn test_extract_node_identity() {
        let dir = TempDir::new().unwrap();
        let ca = ClusterCA::generate(dir.path()).unwrap();

        let node_dir = dir.path().join("nodes");
        let node_cert = ca.issue_node_cert("gateway-east-1", &node_dir).unwrap();

        let certs = super::super::load_certs(&node_cert.cert_path).unwrap();
        let identity = extract_node_identity(&certs[0]);
        assert_eq!(identity, Some("gateway-east-1".to_string()));
    }

    #[cfg(unix)]
    #[test]
    fn test_ca_key_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new().unwrap();
        let _ca = ClusterCA::generate(dir.path()).unwrap();

        let key_path = dir.path().join(CA_KEY_FILENAME);
        let metadata = std::fs::metadata(&key_path).unwrap();
        let mode = metadata.permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
