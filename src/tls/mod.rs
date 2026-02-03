//! TLS support for the carapace gateway
//!
//! Provides:
//! - Self-signed certificate auto-generation using `rcgen`
//! - Certificate and key loading from PEM files
//! - SHA-256 fingerprint computation for trust-on-first-use pairing
//! - TLS configuration types for the gateway config schema
//! - Cluster CA management for mTLS gateway-to-gateway authentication
//! - mTLS configuration and rustls server/client config builders

pub mod ca;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Datelike;
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};
use sha2::{Digest, Sha256};
use thiserror::Error;
use tracing::{debug, info, warn};

/// Errors that can occur during TLS setup
#[derive(Error, Debug)]
pub enum TlsError {
    #[error("Failed to generate self-signed certificate: {0}")]
    CertGenerationFailed(String),

    #[error("Failed to read certificate file {path}: {message}")]
    CertReadError { path: String, message: String },

    #[error("Failed to read key file {path}: {message}")]
    KeyReadError { path: String, message: String },

    #[error("No certificates found in PEM file: {0}")]
    NoCertsFound(String),

    #[error("No private key found in PEM file: {0}")]
    NoKeyFound(String),

    #[error("Failed to build TLS config: {0}")]
    ConfigBuildError(String),

    #[error("Failed to create TLS directory {path}: {message}")]
    DirCreationError { path: String, message: String },

    #[error("Failed to write certificate file {path}: {message}")]
    CertWriteError { path: String, message: String },

    #[error("Failed to write key file {path}: {message}")]
    KeyWriteError { path: String, message: String },
}

/// TLS configuration parsed from the gateway config
#[derive(Debug, Clone)]
pub struct TlsConfig {
    /// Whether TLS is enabled
    pub enabled: bool,
    /// Path to the certificate PEM file
    pub cert_path: Option<PathBuf>,
    /// Path to the private key PEM file
    pub key_path: Option<PathBuf>,
    /// Whether to auto-generate a self-signed certificate when cert/key paths are not provided
    pub auto_generate: bool,
}

impl Default for TlsConfig {
    fn default() -> Self {
        TlsConfig {
            enabled: false,
            cert_path: None,
            key_path: None,
            auto_generate: true,
        }
    }
}

/// Parse TLS configuration from the loaded JSON config value.
pub fn parse_tls_config(cfg: &serde_json::Value) -> TlsConfig {
    let tls_obj = cfg
        .get("gateway")
        .and_then(|g| g.get("tls"))
        .and_then(|t| t.as_object());

    let tls_obj = match tls_obj {
        Some(obj) => obj,
        None => return TlsConfig::default(),
    };

    let enabled = tls_obj
        .get("enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let cert_path = tls_obj
        .get("certPath")
        .and_then(|v| v.as_str())
        .map(PathBuf::from);

    let key_path = tls_obj
        .get("keyPath")
        .and_then(|v| v.as_str())
        .map(PathBuf::from);

    let auto_generate = tls_obj
        .get("autoGenerate")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    TlsConfig {
        enabled,
        cert_path,
        key_path,
        auto_generate,
    }
}

/// Result of TLS setup, containing the rustls ServerConfig and certificate fingerprint
pub struct TlsSetupResult {
    /// The rustls server configuration
    pub server_config: Arc<rustls::ServerConfig>,
    /// SHA-256 fingerprint of the server certificate
    pub fingerprint: String,
    /// Path to the certificate file being used
    pub cert_path: PathBuf,
    /// Path to the key file being used
    pub key_path: PathBuf,
}

/// Ensure a self-signed certificate exists in the default TLS directory
fn auto_generate_certificate() -> Result<(PathBuf, PathBuf), TlsError> {
    info!("Auto-generating self-signed TLS certificate");
    let tls_dir = default_tls_dir();
    ensure_tls_dir(&tls_dir)?;

    let cert_path = tls_dir.join("cert.pem");
    let key_path = tls_dir.join("key.pem");

    if !cert_path.exists() || !key_path.exists() {
        generate_self_signed_cert(&cert_path, &key_path)?;
        info!("Generated self-signed certificate at {}", cert_path.display());
    } else {
        info!("Using existing self-signed certificate at {}", cert_path.display());
    }

    Ok((cert_path, key_path))
}

/// Resolve the certificate and key file paths.
fn resolve_certificate_paths(config: &TlsConfig) -> Result<(PathBuf, PathBuf), TlsError> {
    match (&config.cert_path, &config.key_path) {
        (Some(cert), Some(key)) => {
            info!("Loading TLS certificate from provided paths");
            Ok((cert.clone(), key.clone()))
        }
        (None, None) if config.auto_generate => auto_generate_certificate(),
        _ => Err(TlsError::ConfigBuildError(
            "TLS enabled but cert/key paths are incomplete and auto-generate is disabled".to_string(),
        )),
    }
}

/// Build a rustls ServerConfig
fn build_server_config(
    cert_path: &Path,
    key_path: &Path,
) -> Result<(Arc<rustls::ServerConfig>, String), TlsError> {
    let certs = load_certs(cert_path)?;
    let key = load_private_key(key_path)?;

    let fingerprint = compute_cert_fingerprint(&certs[0]);

    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    let server_config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| TlsError::ConfigBuildError(e.to_string()))?;

    Ok((Arc::new(server_config), fingerprint))
}

/// Set up TLS based on the provided configuration.
pub fn setup_tls(config: &TlsConfig) -> Result<TlsSetupResult, TlsError> {
    let (cert_path, key_path) = resolve_certificate_paths(config)?;
    let (server_config, fingerprint) = build_server_config(&cert_path, &key_path)?;

    Ok(TlsSetupResult {
        server_config,
        fingerprint,
        cert_path,
        key_path,
    })
}

/// Get the default TLS directory path.
pub fn default_tls_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join("carapace")
        .join("tls")
}

/// Ensure the TLS directory exists
fn ensure_tls_dir(dir: &Path) -> Result<(), TlsError> {
    if !dir.exists() {
        std::fs::create_dir_all(dir).map_err(|e| TlsError::DirCreationError {
            path: dir.display().to_string(),
            message: e.to_string(),
        })?;
        debug!("Created TLS directory: {}", dir.display());
    }
    Ok(())
}

/// Generate a self-signed certificate and private key, writing them to PEM files.
pub fn generate_self_signed_cert(cert_path: &Path, key_path: &Path) -> Result<(), TlsError> {
    use rcgen::{CertificateParams, KeyPair, SanType};

    let mut params = CertificateParams::new(vec!["localhost".to_string()])
        .map_err(|e| TlsError::CertGenerationFailed(e.to_string()))?;

    params.subject_alt_names = vec![
        SanType::DnsName(
            "localhost"
                .try_into()
                .map_err(|e: rcgen::Error| TlsError::CertGenerationFailed(e.to_string()))?,
        ),
        SanType::IpAddress(std::net::IpAddr::V4(std::net::Ipv4Addr::new(127, 0, 0, 1))),
        SanType::IpAddress(std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)),
    ];

    let now = chrono::Utc::now();
    params.not_before = rcgen::date_time_ymd(now.year(), now.month() as u8, now.day() as u8);
    let future = now + chrono::Duration::days(365);
    params.not_after =
        rcgen::date_time_ymd(future.year(), future.month() as u8, future.day() as u8);

    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "Carapace Gateway");
    params
        .distinguished_name
        .push(rcgen::DnType::OrganizationName, "Carapace");

    let key_pair =
        KeyPair::generate().map_err(|e| TlsError::CertGenerationFailed(e.to_string()))?;

    let cert = params
        .self_signed(&key_pair)
        .map_err(|e| TlsError::CertGenerationFailed(e.to_string()))?;

    let cert_pem = cert.pem();
    std::fs::write(cert_path, cert_pem.as_bytes()).map_err(|e| TlsError::CertWriteError {
        path: cert_path.display().to_string(),
        message: e.to_string(),
    })?;

    let key_pem = key_pair.serialize_pem();
    std::fs::write(key_path, key_pem.as_bytes()).map_err(|e| TlsError::KeyWriteError {
        path: key_path.display().to_string(),
        message: e.to_string(),
    })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o600);
        if let Err(e) = std::fs::set_permissions(key_path, perms) {
            warn!("Failed to set restrictive permissions on key file: {}", e);
        }
    }

    Ok(())
}

/// Load certificates from a PEM file
pub fn load_certs(path: &Path) -> Result<Vec<CertificateDer<'static>>, TlsError> {
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(path)
        .map_err(|e| TlsError::CertReadError {
            path: path.display().to_string(),
            message: e.to_string(),
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| TlsError::CertReadError {
            path: path.display().to_string(),
            message: e.to_string(),
        })?;

    if certs.is_empty() {
        return Err(TlsError::NoCertsFound(path.display().to_string()));
    }

    debug!("Loaded {} certificate(s) from {}", certs.len(), path.display());
    Ok(certs)
}

/// Load a private key from a PEM file.
pub fn load_private_key(path: &Path) -> Result<PrivateKeyDer<'static>, TlsError> {
    match PrivateKeyDer::from_pem_file(path) {
        Ok(key) => {
            debug!("Loaded private key from {}", path.display());
            Ok(key)
        }
        Err(rustls_pki_types::pem::Error::NoItemsFound) => {
            Err(TlsError::NoKeyFound(path.display().to_string()))
        }
        Err(e) => Err(TlsError::KeyReadError {
            path: path.display().to_string(),
            message: e.to_string(),
        }),
    }
}

/// Compute the SHA-256 fingerprint of a DER-encoded certificate.
pub fn compute_cert_fingerprint(cert_der: &CertificateDer<'_>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(cert_der.as_ref());
    let hash = hasher.finalize();

    hash.iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(":")
}

// ============================================================================
// mTLS configuration
// ============================================================================

/// mTLS configuration for gateway-to-gateway communication.
#[derive(Debug, Clone)]
pub struct MtlsConfig {
    /// Whether mTLS is enabled for gateway connections.
    pub enabled: bool,
    /// Path to the cluster CA certificate PEM file.
    pub ca_cert: Option<PathBuf>,
    /// Path to this node's certificate PEM file.
    pub node_cert: Option<PathBuf>,
    /// Path to this node's private key PEM file.
    pub node_key: Option<PathBuf>,
    /// Whether to require client certificates from connecting gateways.
    pub require_client_cert: bool,
}

impl Default for MtlsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            ca_cert: None,
            node_cert: None,
            node_key: None,
            require_client_cert: true,
        }
    }
}

/// Parse mTLS configuration from the loaded JSON config value.
pub fn parse_mtls_config(cfg: &serde_json::Value) -> MtlsConfig {
    let mtls_obj = cfg
        .get("gateway")
        .and_then(|g| g.get("mtls"))
        .and_then(|t| t.as_object());

    let mtls_obj = match mtls_obj {
        Some(obj) => obj,
        None => return MtlsConfig::default(),
    };

    let enabled = mtls_obj
        .get("enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let ca_cert = mtls_obj
        .get("caCert")
        .and_then(|v| v.as_str())
        .map(PathBuf::from);

    let node_cert = mtls_obj
        .get("nodeCert")
        .and_then(|v| v.as_str())
        .map(PathBuf::from);

    let node_key = mtls_obj
        .get("nodeKey")
        .and_then(|v| v.as_str())
        .map(PathBuf::from);

    let require_client_cert = mtls_obj
        .get("requireClientCert")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    MtlsConfig {
        enabled,
        ca_cert,
        node_cert,
        node_key,
        require_client_cert,
    }
}

/// Result of mTLS setup
pub struct MtlsSetupResult {
    /// Server-side TLS config with client certificate verification.
    pub server_config: Arc<rustls::ServerConfig>,
    /// Client-side TLS config that presents this node's certificate.
    pub client_config: Arc<rustls::ClientConfig>,
    /// SHA-256 fingerprint of this node's certificate.
    pub node_fingerprint: String,
    /// SHA-256 fingerprint of the CA certificate.
    pub ca_fingerprint: String,
}

/// Set up mTLS for gateway-to-gateway communication.
pub fn setup_mtls(config: &MtlsConfig) -> Result<MtlsSetupResult, TlsError> {
    let ca_cert_path = config.ca_cert.as_deref().ok_or_else(|| {
        TlsError::ConfigBuildError("mTLS enabled but gateway.mtls.caCert is not set".to_string())
    })?;
    let node_cert_path = config.node_cert.as_deref().ok_or_else(|| {
        TlsError::ConfigBuildError("mTLS enabled but gateway.mtls.nodeCert is not set".to_string())
    })?;
    let node_key_path = config.node_key.as_deref().ok_or_else(|| {
        TlsError::ConfigBuildError("mTLS enabled but gateway.mtls.nodeKey is not set".to_string())
    })?;

    let ca_certs = load_certs(ca_cert_path)?;
    let ca_fingerprint = compute_cert_fingerprint(&ca_certs[0]);

    let node_certs = load_certs(node_cert_path)?;
    let node_key = load_private_key(node_key_path)?;
    let node_fingerprint = compute_cert_fingerprint(&node_certs[0]);

    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    let mut root_store = rustls::RootCertStore::empty();
    for ca_cert in &ca_certs {
        root_store
            .add(ca_cert.clone())
            .map_err(|e| TlsError::ConfigBuildError(format!("failed to add CA cert: {}", e)))?;
    }

    let client_verifier = if config.require_client_cert {
        rustls::server::WebPkiClientVerifier::builder(Arc::new(root_store.clone()))
            .build()
            .map_err(|e| TlsError::ConfigBuildError(format!("failed to build client verifier: {}", e)))?
    } else {
        rustls::server::WebPkiClientVerifier::builder(Arc::new(root_store.clone()))
            .allow_unauthenticated()
            .build()
            .map_err(|e| TlsError::ConfigBuildError(format!("failed to build client verifier: {}", e)))?
    };

    let server_config = rustls::ServerConfig::builder()
        .with_client_cert_verifier(client_verifier)
        .with_single_cert(node_certs.clone(), node_key.clone_key())
        .map_err(|e| TlsError::ConfigBuildError(format!("server config: {}", e)))?;

    let client_config = rustls::ClientConfig::builder()
        .with_root_certificates(root_store)
        .with_client_auth_cert(node_certs, node_key)
        .map_err(|e| TlsError::ConfigBuildError(format!("client config: {}", e)))?;

    info!(
        node_fingerprint = %node_fingerprint,
        ca_fingerprint = %ca_fingerprint,
        require_client_cert = config.require_client_cert,
        "mTLS configured for gateway-to-gateway communication"
    );

    Ok(MtlsSetupResult {
        server_config: Arc::new(server_config),
        client_config: Arc::new(client_config),
        node_fingerprint,
        ca_fingerprint,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_default_tls_config() {
        let config = TlsConfig::default();
        assert!(!config.enabled);
        assert!(config.cert_path.is_none());
        assert!(config.key_path.is_none());
        assert!(config.auto_generate);
    }

    #[test]
    fn test_parse_tls_config_empty() {
        let cfg = serde_json::json!({});
        let tls = parse_tls_config(&cfg);
        assert!(!tls.enabled);
    }

    #[test]
    fn test_parse_tls_config_enabled() {
        let cfg = serde_json::json!({
            "gateway": {
                "tls": {
                    "enabled": true,
                    "certPath": "/path/to/cert.pem",
                    "keyPath": "/path/to/key.pem",
                    "autoGenerate": false
                }
            }
        });
        let tls = parse_tls_config(&cfg);
        assert!(tls.enabled);
        assert_eq!(tls.cert_path, Some(PathBuf::from("/path/to/cert.pem")));
    }

    #[test]
    fn test_generate_self_signed_cert() {
        let dir = TempDir::new().unwrap();
        let cert_path = dir.path().join("cert.pem");
        let key_path = dir.path().join("key.pem");

        generate_self_signed_cert(&cert_path, &key_path).unwrap();

        assert!(cert_path.exists());
        assert!(key_path.exists());

        let cert_content = std::fs::read_to_string(&cert_path).unwrap();
        assert!(cert_content.contains("BEGIN CERTIFICATE"));
    }

    #[test]
    fn test_load_certs_nonexistent() {
        let result = load_certs(Path::new("/nonexistent/cert.pem"));
        assert!(result.is_err());
    }

    #[test]
    fn test_compute_fingerprint() {
        let dir = TempDir::new().unwrap();
        let cert_path = dir.path().join("cert.pem");
        let key_path = dir.path().join("key.pem");

        generate_self_signed_cert(&cert_path, &key_path).unwrap();

        let certs = load_certs(&cert_path).unwrap();
        let fingerprint = compute_cert_fingerprint(&certs[0]);

        let parts: Vec<&str> = fingerprint.split(':').collect();
        assert_eq!(parts.len(), 32);
    }

    #[test]
    fn test_mtls_config_default() {
        let config = MtlsConfig::default();
        assert!(!config.enabled);
        assert!(config.require_client_cert);
    }

    #[test]
    fn test_parse_mtls_config_empty() {
        let cfg = serde_json::json!({});
        let mtls = parse_mtls_config(&cfg);
        assert!(!mtls.enabled);
    }

    #[test]
    fn test_parse_mtls_config_enabled() {
        let cfg = serde_json::json!({
            "gateway": {
                "mtls": {
                    "enabled": true,
                    "caCert": "/path/to/ca.pem",
                    "nodeCert": "/path/to/node-cert.pem",
                    "nodeKey": "/path/to/node-key.pem",
                    "requireClientCert": false
                }
            }
        });
        let mtls = parse_mtls_config(&cfg);
        assert!(mtls.enabled);
        assert!(!mtls.require_client_cert);
    }

    #[test]
    fn test_setup_mtls_with_valid_certs() {
        let dir = TempDir::new().unwrap();

        let ca = ca::ClusterCA::generate(dir.path()).unwrap();
        let node_dir = dir.path().join("nodes");
        let node_cert = ca.issue_node_cert("test-node", &node_dir).unwrap();

        let config = MtlsConfig {
            enabled: true,
            ca_cert: Some(ca.ca_cert_path()),
            node_cert: Some(node_cert.cert_path.clone()),
            node_key: Some(node_cert.key_path.clone()),
            require_client_cert: true,
        };

        let result = setup_mtls(&config).unwrap();
        assert!(!result.node_fingerprint.is_empty());
        assert!(!result.ca_fingerprint.is_empty());
    }
}
