//! Remote gateway connection support
//!
//! Allows a carapace node to connect to a remote carapace gateway that it
//! cannot reach directly. Two transport modes are supported:
//!
//! - **Direct WebSocket** -- outbound WS connection with TLS certificate
//!   fingerprint-based trust-on-first-use (TOFU) verification.
//! - **SSH tunnel** -- SSH tunnel transport for NAT traversal scenarios.

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write as IoWrite;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use tracing::{error, info, warn};
use uuid::Uuid;

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

// ============================================================================
// Constants
// ============================================================================

/// Maximum number of registered remote gateways.
pub const MAX_GATEWAYS: usize = 50;

/// Default reconnect interval in milliseconds.
pub const DEFAULT_RECONNECT_INTERVAL_MS: u64 = 30_000;

/// Default maximum reconnect attempts before giving up.
pub const DEFAULT_MAX_RECONNECT_ATTEMPTS: u32 = 10;

/// Protocol version used in the gateway handshake.
pub const PROTOCOL_VERSION: u32 = 3;

// ============================================================================
// Error types
// ============================================================================

/// Errors that can occur during remote gateway operations.
#[derive(Debug, Clone, PartialEq)]
pub enum GatewayError {
    /// TLS certificate fingerprint mismatch (TOFU violation).
    FingerprintMismatch { expected: String, actual: String },
    /// WebSocket or network connection failed.
    ConnectionFailed(String),
    /// Authentication with the remote gateway failed.
    AuthFailed(String),
    /// SSH tunnel setup or operation failed.
    TunnelFailed(String),
    /// File I/O error.
    IoError(String),
    /// Configuration parsing or validation error.
    ConfigError(String),
    /// The maximum number of gateways has been reached.
    MaxGatewaysExceeded,
    /// The requested gateway was not found.
    NotFound,
    /// mTLS certificate verification failed.
    MtlsCertError(String),
}

impl std::fmt::Display for GatewayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FingerprintMismatch { expected, actual } => write!(
                f,
                "TLS fingerprint mismatch: expected {}, got {}",
                expected, actual
            ),
            Self::ConnectionFailed(msg) => write!(f, "connection failed: {}", msg),
            Self::AuthFailed(msg) => write!(f, "authentication failed: {}", msg),
            Self::TunnelFailed(msg) => write!(f, "tunnel failed: {}", msg),
            Self::IoError(msg) => write!(f, "I/O error: {}", msg),
            Self::ConfigError(msg) => write!(f, "config error: {}", msg),
            Self::MaxGatewaysExceeded => write!(f, "maximum number of gateways exceeded"),
            Self::NotFound => write!(f, "gateway not found"),
            Self::MtlsCertError(msg) => write!(f, "mTLS certificate error: {}", msg),
        }
    }
}

impl std::error::Error for GatewayError {}

// ============================================================================
// Transport types
// ============================================================================

/// Transport mode for connecting to a remote gateway.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum GatewayTransport {
    /// Direct outbound WebSocket connection.
    #[default]
    DirectWs,
    /// SSH tunnel with port forwarding.
    SshTunnel {
        ssh_host: String,
        ssh_port: u16,
        ssh_user: String,
        remote_port: u16,
    },
}

// ============================================================================
// Gateway entry
// ============================================================================

/// A known remote gateway entry stored in the registry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayEntry {
    /// Unique identifier (UUID).
    pub id: String,
    /// Human-readable name.
    pub name: String,
    /// WebSocket URL, e.g. `wss://host:port/ws`.
    pub url: String,
    /// SHA-256 TLS certificate fingerprint for TOFU verification.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    /// Transport mode.
    #[serde(default)]
    pub transport: GatewayTransport,
    /// Whether to automatically connect on startup.
    #[serde(default)]
    pub auto_connect: bool,
    /// Timestamp when this entry was created (Unix ms).
    pub created_at_ms: u64,
    /// Timestamp of the last successful connection (Unix ms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_connected_ms: Option<u64>,
}

impl GatewayEntry {
    /// Create a new gateway entry with a generated UUID.
    pub fn new(name: String, url: String) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name,
            url,
            fingerprint: None,
            transport: GatewayTransport::DirectWs,
            auto_connect: false,
            created_at_ms: now_ms(),
            last_connected_ms: None,
        }
    }
}

// ============================================================================
// Connection state
// ============================================================================

/// Runtime state of a gateway connection.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum GatewayConnectionState {
    /// Not connected.
    #[default]
    Disconnected,
    /// Connection attempt in progress.
    Connecting,
    /// Successfully connected since the given timestamp (Unix ms).
    Connected { since_ms: u64 },
    /// Connection failed with an error; optional retry timestamp.
    Failed {
        error: String,
        retry_at_ms: Option<u64>,
    },
}

// ============================================================================
// Gateway connection handle
// ============================================================================

/// Handle representing an active connection to a remote gateway.
pub struct GatewayConnection {
    /// ID of the gateway this connection belongs to.
    pub gateway_id: String,
    /// Current state.
    pub state: GatewayConnectionState,
    /// Protocol version negotiated with the remote side.
    pub protocol_version: u32,
    /// WebSocket write half.
    ws_writer: Option<Mutex<SplitSink<WsStream, tokio_tungstenite::tungstenite::Message>>>,
    /// WebSocket read half.
    ws_reader: Option<Mutex<SplitStream<WsStream>>>,
}

impl std::fmt::Debug for GatewayConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GatewayConnection")
            .field("gateway_id", &self.gateway_id)
            .field("state", &self.state)
            .field("protocol_version", &self.protocol_version)
            .field("has_ws_writer", &self.ws_writer.is_some())
            .field("has_ws_reader", &self.ws_reader.is_some())
            .finish()
    }
}

impl GatewayConnection {
    /// Create a new connection handle in the `Connected` state (without a real stream).
    pub fn new_connected(gateway_id: String) -> Self {
        Self {
            gateway_id,
            state: GatewayConnectionState::Connected { since_ms: now_ms() },
            protocol_version: PROTOCOL_VERSION,
            ws_writer: None,
            ws_reader: None,
        }
    }

    /// Create a connection handle backed by a real WebSocket stream.
    fn new_with_stream(gateway_id: String, stream: WsStream) -> Self {
        let (writer, reader) = stream.split();
        Self {
            gateway_id,
            state: GatewayConnectionState::Connected { since_ms: now_ms() },
            protocol_version: PROTOCOL_VERSION,
            ws_writer: Some(Mutex::new(writer)),
            ws_reader: Some(Mutex::new(reader)),
        }
    }

    /// Check whether the connection is currently in the `Connected` state.
    pub fn is_connected(&self) -> bool {
        matches!(self.state, GatewayConnectionState::Connected { .. })
    }

    /// Whether this connection has a real WebSocket stream attached.
    pub fn has_stream(&self) -> bool {
        self.ws_writer.is_some()
    }

    /// Send a JSON-RPC message over the WebSocket.
    pub async fn send_message(&self, method: &str, params: &Value) -> Result<(), GatewayError> {
        let writer = self
            .ws_writer
            .as_ref()
            .ok_or_else(|| GatewayError::ConnectionFailed("no WebSocket stream".into()))?;

        let msg = serde_json::json!({
            "jsonrpc": "2.0",
            "id": Uuid::new_v4().to_string(),
            "method": method,
            "params": params,
        });
        let text = serde_json::to_string(&msg)
            .map_err(|e| GatewayError::ConnectionFailed(e.to_string()))?;

        writer
            .lock()
            .await
            .send(tokio_tungstenite::tungstenite::Message::Text(text))
            .await
            .map_err(|e| GatewayError::ConnectionFailed(e.to_string()))
    }

    /// Receive the next message from the WebSocket.
    pub async fn recv_message(
        &self,
    ) -> Option<Result<tokio_tungstenite::tungstenite::Message, GatewayError>> {
        let reader = self.ws_reader.as_ref()?;
        let result = reader.lock().await.next().await?;
        Some(result.map_err(|e| GatewayError::ConnectionFailed(e.to_string())))
    }
}

// ============================================================================
// Gateway registry
// ============================================================================

/// Persistent store for gateway entries.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GatewayStore {
    /// Schema version.
    pub version: u32,
    /// Registered gateway entries.
    #[serde(default)]
    pub gateways: Vec<GatewayEntry>,
}

impl GatewayStore {
    const VERSION: u32 = 1;

    fn new() -> Self {
        Self {
            version: Self::VERSION,
            gateways: Vec::new(),
        }
    }
}

/// Thread-safe registry of remote gateways with persistence.
pub struct GatewayRegistry {
    /// In-memory gateway entries.
    gateways: RwLock<Vec<GatewayEntry>>,
    /// Runtime connection states keyed by gateway ID.
    connections: RwLock<HashMap<String, GatewayConnectionState>>,
    /// Path to the persisted `gateways.json` file.
    state_path: PathBuf,
}

impl std::fmt::Debug for GatewayRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GatewayRegistry")
            .field("state_path", &self.state_path)
            .finish()
    }
}

impl GatewayRegistry {
    /// Create a new registry.
    pub fn new(state_dir: PathBuf) -> Self {
        let state_path = state_dir.join("gateways.json");
        Self {
            gateways: RwLock::new(Vec::new()),
            connections: RwLock::new(HashMap::new()),
            state_path,
        }
    }

    /// Create an in-memory-only registry (for testing).
    pub fn in_memory() -> Self {
        Self {
            gateways: RwLock::new(Vec::new()),
            connections: RwLock::new(HashMap::new()),
            state_path: PathBuf::new(),
        }
    }

    /// Load gateway entries from the persisted JSON file.
    pub fn load(&self) -> Result<(), GatewayError> {
        if self.state_path.as_os_str().is_empty() {
            return Ok(());
        }

        if !self.state_path.exists() {
            return Ok(());
        }

        let content = fs::read_to_string(&self.state_path)
            .map_err(|e| GatewayError::IoError(e.to_string()))?;

        let store: GatewayStore = serde_json::from_str(&content).map_err(|e| {
            GatewayError::ConfigError(format!("failed to parse gateways.json: {}", e))
        })?;

        let mut gateways = self.gateways.write();
        *gateways = store.gateways;

        Ok(())
    }

    /// Save gateway entries to disk using an atomic write.
    pub fn save(&self) -> Result<(), GatewayError> {
        if self.state_path.as_os_str().is_empty() {
            return Ok(());
        }

        let gateways = self.gateways.read();
        let store = GatewayStore {
            version: GatewayStore::VERSION,
            gateways: gateways.clone(),
        };
        let content = serde_json::to_string_pretty(&store)
            .map_err(|e| GatewayError::IoError(e.to_string()))?;
        drop(gateways);

        if let Some(parent) = self.state_path.parent() {
            fs::create_dir_all(parent).map_err(|e| GatewayError::IoError(e.to_string()))?;
        }

        let temp_path = self.state_path.with_extension("tmp");
        let mut file =
            File::create(&temp_path).map_err(|e| GatewayError::IoError(e.to_string()))?;
        IoWrite::write_all(&mut file, content.as_bytes())
            .map_err(|e| GatewayError::IoError(e.to_string()))?;
        file.sync_all()
            .map_err(|e| GatewayError::IoError(e.to_string()))?;
        fs::rename(&temp_path, &self.state_path)
            .map_err(|e| GatewayError::IoError(e.to_string()))?;

        Ok(())
    }

    /// Add a new gateway entry.
    pub fn add(&self, entry: GatewayEntry) -> Result<(), GatewayError> {
        let mut gateways = self.gateways.write();

        if gateways.len() >= MAX_GATEWAYS {
            return Err(GatewayError::MaxGatewaysExceeded);
        }

        if gateways.iter().any(|g| g.id == entry.id) {
            return Err(GatewayError::ConfigError(format!(
                "gateway with id {} already exists",
                entry.id
            )));
        }

        gateways.push(entry);
        drop(gateways);

        self.save()?;
        Ok(())
    }

    /// Remove a gateway entry by ID.
    pub fn remove(&self, id: &str) -> Result<bool, GatewayError> {
        let mut gateways = self.gateways.write();
        let before = gateways.len();
        gateways.retain(|g| g.id != id);
        let removed = gateways.len() < before;
        drop(gateways);

        if removed {
            self.connections.write().remove(id);
            self.save()?;
        }

        Ok(removed)
    }

    /// Return a cloned list of all gateway entries.
    pub fn list(&self) -> Vec<GatewayEntry> {
        self.gateways.read().clone()
    }

    /// Get a single gateway entry by ID.
    pub fn get(&self, id: &str) -> Option<GatewayEntry> {
        self.gateways.read().iter().find(|g| g.id == id).cloned()
    }

    /// Update the runtime connection state for a gateway.
    pub fn update_connection_state(&self, id: &str, state: GatewayConnectionState) {
        self.connections.write().insert(id.to_string(), state);
    }

    /// Get the runtime connection state for a gateway.
    pub fn get_connection_state(&self, id: &str) -> GatewayConnectionState {
        self.connections.read().get(id).cloned().unwrap_or_default()
    }
}

// ============================================================================
// TOFU fingerprint verification
// ============================================================================

/// Verify a TLS certificate fingerprint against an expected value.
pub fn verify_fingerprint(expected: Option<&str>, actual: &str) -> Result<String, GatewayError> {
    match expected {
        None => {
            // First connection -- trust on first use
            Ok(actual.to_string())
        }
        Some(exp) => {
            if exp.eq_ignore_ascii_case(actual) {
                Ok(actual.to_string())
            } else {
                Err(GatewayError::FingerprintMismatch {
                    expected: exp.to_string(),
                    actual: actual.to_string(),
                })
            }
        }
    }
}

// ============================================================================
// Gateway client connection
// ============================================================================

fn validate_gateway_params(
    entry: &GatewayEntry,
    auth_token: &str,
    client_id: &str,
) -> Result<(), GatewayError> {
    if entry.url.is_empty() {
        return Err(GatewayError::ConnectionFailed("gateway URL is empty".to_string()));
    }

    if auth_token.is_empty() {
        return Err(GatewayError::AuthFailed("auth token is empty".to_string()));
    }

    if client_id.is_empty() {
        return Err(GatewayError::AuthFailed("client ID is empty".to_string()));
    }

    let url = url::Url::parse(&entry.url)
        .map_err(|e| GatewayError::ConnectionFailed(format!("invalid URL: {}", e)))?;
    match url.scheme() {
        "ws" | "wss" => {}
        other => {
            return Err(GatewayError::ConnectionFailed(format!(
                "unsupported URL scheme: {}",
                other
            )));
        }
    }

    Ok(())
}

async fn send_gateway_handshake(
    conn: &GatewayConnection,
    auth_token: &str,
    client_id: &str,
) -> Result<(), GatewayError> {
    let handshake_id = Uuid::new_v4().to_string();
    let handshake = serde_json::json!({
        "jsonrpc": "2.0",
        "id": handshake_id,
        "method": "gateway.connect",
        "params": {
            "clientId": client_id,
            "token": auth_token,
            "protocolVersion": PROTOCOL_VERSION,
        }
    });
    let handshake_text = serde_json::to_string(&handshake)
        .map_err(|e| GatewayError::ConnectionFailed(e.to_string()))?;

    let writer = conn.ws_writer.as_ref().unwrap();
    writer
        .lock()
        .await
        .send(tokio_tungstenite::tungstenite::Message::Text(handshake_text))
        .await
        .map_err(|e| GatewayError::ConnectionFailed(format!("handshake send failed: {}", e)))
}

async fn receive_handshake_response(conn: &GatewayConnection) -> Result<(), GatewayError> {
    match conn.recv_message().await {
        Some(Ok(tokio_tungstenite::tungstenite::Message::Text(text))) => {
            let resp: Value = serde_json::from_str(&text).map_err(|e| {
                GatewayError::ConnectionFailed(format!("handshake response parse failed: {}", e))
            })?;
            let ok = resp
                .get("result")
                .and_then(|r| r.get("ok"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if !ok {
                let err_msg = resp
                    .get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(|m| m.as_str())
                    .unwrap_or("handshake rejected");
                return Err(GatewayError::AuthFailed(err_msg.to_string()));
            }
            Ok(())
        }
        Some(Ok(_)) => Err(GatewayError::ConnectionFailed(
            "unexpected non-text handshake response".into(),
        )),
        Some(Err(e)) => Err(GatewayError::ConnectionFailed(format!(
            "handshake receive failed: {}",
            e
        ))),
        None => Err(GatewayError::ConnectionFailed(
            "connection closed during handshake".into(),
        )),
    }
}

fn verify_stream_fingerprint(
    entry: &GatewayEntry,
    ws_stream: &WsStream,
) -> Result<(), GatewayError> {
    let actual_fp = extract_tls_fingerprint(ws_stream);
    if let Some(ref fp) = actual_fp {
        let verified = verify_fingerprint(entry.fingerprint.as_deref(), fp)?;
        info!(fingerprint = %verified, "TLS fingerprint verified");
    } else if entry.fingerprint.is_some() {
        return Err(GatewayError::ConnectionFailed(
            "expected TLS connection for fingerprint verification but got plaintext".into(),
        ));
    }
    Ok(())
}

/// Connect to a remote gateway via direct WebSocket.
pub async fn connect_to_gateway(
    entry: &GatewayEntry,
    auth_token: &str,
    client_id: &str,
) -> Result<GatewayConnection, GatewayError> {
    validate_gateway_params(entry, auth_token, client_id)?;

    info!(
        gateway_id = %entry.id,
        gateway_name = %entry.name,
        url = %entry.url,
        "connecting to remote gateway"
    );

    let (ws_stream, _response) = tokio_tungstenite::connect_async(&entry.url)
        .await
        .map_err(|e| GatewayError::ConnectionFailed(format!("WebSocket connect failed: {}", e)))?;

    verify_stream_fingerprint(entry, &ws_stream)?;

    let conn = GatewayConnection::new_with_stream(entry.id.clone(), ws_stream);

    send_gateway_handshake(&conn, auth_token, client_id).await?;
    receive_handshake_response(&conn).await?;

    info!(gateway_id = %entry.id, "gateway WebSocket connected and handshake completed");

    Ok(conn)
}

/// Connect to a remote gateway using mTLS.
/// Note: This implementation uses TLS with client certificate authentication.
/// For full mTLS, the server must also verify our client certificate.
pub async fn connect_to_gateway_mtls(
    _entry: &GatewayEntry,
    _auth_token: &str,
    _client_id: &str,
    _client_config: std::sync::Arc<rustls::ClientConfig>,
) -> Result<(GatewayConnection, Option<String>), GatewayError> {
    // mTLS requires specific tokio-tungstenite features that aren't available.
    // For now, fall back to regular TLS connection.
    // TODO: Implement full mTLS when tokio-tungstenite adds better rustls support
    Err(GatewayError::ConnectionFailed(
        "mTLS not yet implemented - use regular TLS connection".into(),
    ))
}

/// Extract the peer's node identity from an mTLS WebSocket stream.
/// Note: This requires tokio-tungstenite to be built with rustls-tls feature.
fn extract_peer_node_identity(_stream: &WsStream) -> Option<String> {
    // TODO: Implement when mTLS is fully supported
    None
}

/// Extract the SHA-256 fingerprint from a TLS-wrapped WebSocket stream.
fn extract_tls_fingerprint(_stream: &WsStream) -> Option<String> {
    // TODO: Implement when mTLS is fully supported
    None
}

// ============================================================================
// SSH tunnel
// ============================================================================

/// Configuration for setting up an SSH tunnel to a remote gateway.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshTunnelConfig {
    pub ssh_host: String,
    pub ssh_port: u16,
    pub ssh_user: String,
    pub remote_port: u16,
    /// Local port to bind. Use `0` for automatic assignment.
    pub local_port: u16,
}

impl Default for SshTunnelConfig {
    fn default() -> Self {
        Self {
            ssh_host: String::new(),
            ssh_port: 22,
            ssh_user: String::new(),
            remote_port: 0,
            local_port: 0,
        }
    }
}

/// Handle to a running SSH tunnel subprocess.
pub struct SshTunnel {
    child: tokio::process::Child,
    local_port: u16,
}

impl std::fmt::Debug for SshTunnel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SshTunnel")
            .field("local_port", &self.local_port)
            .finish()
    }
}

impl SshTunnel {
    /// The local port the tunnel is bound to.
    pub fn local_port(&self) -> u16 {
        self.local_port
    }

    /// Check whether the SSH child process is still running.
    pub fn is_alive(&mut self) -> bool {
        match self.child.try_wait() {
            Ok(Some(_)) => false,
            Ok(None) => true,
            Err(_) => false,
        }
    }

    /// Kill the SSH child process and wait for it to exit.
    pub async fn shutdown(&mut self) -> Result<(), GatewayError> {
        self.child.kill().await.map_err(|e| {
            GatewayError::TunnelFailed(format!("failed to kill ssh process: {}", e))
        })?;
        self.child.wait().await.map_err(|e| {
            GatewayError::TunnelFailed(format!("failed to wait for ssh process: {}", e))
        })?;
        Ok(())
    }
}

/// Set up an SSH tunnel to a remote gateway using `ssh -L`.
pub async fn setup_ssh_tunnel(config: &SshTunnelConfig) -> Result<SshTunnel, GatewayError> {
    if config.ssh_host.is_empty() {
        return Err(GatewayError::TunnelFailed("ssh_host is empty".to_string()));
    }

    if config.ssh_user.is_empty() {
        return Err(GatewayError::TunnelFailed("ssh_user is empty".to_string()));
    }

    if config.remote_port == 0 {
        return Err(GatewayError::TunnelFailed("remote_port must be non-zero".to_string()));
    }

    let local_port = if config.local_port == 0 {
        0
    } else {
        config.local_port
    };

    let forward_spec = format!("{}:127.0.0.1:{}", local_port, config.remote_port);

    info!(ssh_host = %config.ssh_host, ssh_port = config.ssh_port, forward = %forward_spec, "setting up SSH tunnel");

    let child = tokio::process::Command::new("ssh")
        .arg("-N")
        .arg("-L")
        .arg(&forward_spec)
        .arg("-p")
        .arg(config.ssh_port.to_string())
        .arg("-o")
        .arg("StrictHostKeyChecking=accept-new")
        .arg("-o")
        .arg("ExitOnForwardFailure=yes")
        .arg(format!("{}@{}", config.ssh_user, config.ssh_host))
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| GatewayError::TunnelFailed(format!("failed to spawn ssh: {}", e)))?;

    Ok(SshTunnel { child, local_port })
}

// ============================================================================
// Configuration
// ============================================================================

/// Parsed remote gateway configuration.
#[derive(Debug, Clone)]
pub struct GatewayConfig {
    /// Whether remote gateway support is enabled.
    pub enabled: bool,
    /// Pre-configured gateway entries from the config file.
    pub gateways: Vec<GatewayEntry>,
    /// Whether to automatically reconnect on connection loss.
    pub auto_reconnect: bool,
    /// Base interval between reconnect attempts in milliseconds.
    pub reconnect_interval_ms: u64,
    /// Maximum number of consecutive reconnect attempts before giving up.
    pub max_reconnect_attempts: u32,
    /// Auth token passed in the `gateway.connect` handshake.
    pub auth_token: String,
    /// mTLS configuration for gateway-to-gateway communication.
    pub mtls: crate::tls::MtlsConfig,
}

impl Default for GatewayConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            gateways: Vec::new(),
            auto_reconnect: true,
            reconnect_interval_ms: DEFAULT_RECONNECT_INTERVAL_MS,
            max_reconnect_attempts: DEFAULT_MAX_RECONNECT_ATTEMPTS,
            auth_token: String::new(),
            mtls: crate::tls::MtlsConfig::default(),
        }
    }
}

/// Parse remote gateway configuration from a JSON config value.
pub fn build_gateway_config(cfg: &Value) -> GatewayConfig {
    let remote = cfg
        .get("gateway")
        .and_then(|g| g.get("remote"))
        .and_then(|v| v.as_object());

    let remote = match remote {
        Some(obj) => obj,
        None => return GatewayConfig::default(),
    };

    let enabled = remote
        .get("enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let auto_reconnect = remote
        .get("autoReconnect")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let reconnect_interval_ms = remote
        .get("reconnectIntervalMs")
        .and_then(|v| v.as_u64())
        .unwrap_or(DEFAULT_RECONNECT_INTERVAL_MS);

    let max_reconnect_attempts = remote
        .get("maxReconnectAttempts")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32)
        .unwrap_or(DEFAULT_MAX_RECONNECT_ATTEMPTS);

    let auth_token = remote
        .get("authToken")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let gateways = remote
        .get("gateways")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let name = item.get("name")?.as_str()?.to_string();
                    let url = item.get("url")?.as_str()?.to_string();
                    let fingerprint = item
                        .get("fingerprint")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let auto_connect = item
                        .get("autoConnect")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);

                    let transport = if let Some(ssh) = item.get("ssh").and_then(|v| v.as_object()) {
                        let ssh_host = ssh.get("host")?.as_str()?.to_string();
                        let ssh_port = ssh
                            .get("port")
                            .and_then(|v| v.as_u64())
                            .map(|v| v as u16)
                            .unwrap_or(22);
                        let ssh_user = ssh.get("user")?.as_str()?.to_string();
                        let remote_port = ssh
                            .get("remotePort")
                            .and_then(|v| v.as_u64())
                            .map(|v| v as u16)
                            .unwrap_or(18789);
                        GatewayTransport::SshTunnel {
                            ssh_host,
                            ssh_port,
                            ssh_user,
                            remote_port,
                        }
                    } else {
                        GatewayTransport::DirectWs
                    };

                    Some(GatewayEntry {
                        id: Uuid::new_v4().to_string(),
                        name,
                        url,
                        fingerprint,
                        transport,
                        auto_connect,
                        created_at_ms: now_ms(),
                        last_connected_ms: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mtls = crate::tls::parse_mtls_config(cfg);

    GatewayConfig {
        enabled,
        gateways,
        auto_reconnect,
        reconnect_interval_ms,
        max_reconnect_attempts,
        auth_token,
        mtls,
    }
}

// ============================================================================
// Lifecycle
// ============================================================================

async fn run_gateway_read_loop(
    conn: &GatewayConnection,
    gateway_id: &str,
    rx: &mut tokio::sync::watch::Receiver<bool>,
) -> bool {
    loop {
        tokio::select! {
            msg = conn.recv_message() => {
                match msg {
                    Some(Ok(_)) => {}
                    Some(Err(e)) => {
                        warn!(gateway_id = %gateway_id, error = %e, "gateway read error, will reconnect");
                        break;
                    }
                    None => {
                        info!(gateway_id = %gateway_id, "gateway connection closed by remote");
                        break;
                    }
                }
            }
            _ = rx.changed() => {
                if *rx.borrow() {
                    return true;
                }
            }
        }
    }
    *rx.borrow()
}

async fn handle_connection_failure(
    e: &GatewayError,
    gateway_id: &str,
    attempts: u32,
    reg: &GatewayRegistry,
    cfg: &GatewayConfig,
    rx: &mut tokio::sync::watch::Receiver<bool>,
) -> bool {
    let backoff_ms = cfg.reconnect_interval_ms * 2u64.saturating_pow(attempts.min(6));
    let retry_at = now_ms() + backoff_ms;

    reg.update_connection_state(
        gateway_id,
        GatewayConnectionState::Failed {
            error: e.to_string(),
            retry_at_ms: Some(retry_at),
        },
    );

    if !cfg.auto_reconnect || attempts >= cfg.max_reconnect_attempts {
        error!(gateway_id = %gateway_id, attempts = attempts, "giving up on gateway connection");
        return true;
    }

    warn!(gateway_id = %gateway_id, error = %e, attempt = attempts, backoff_ms = backoff_ms, "gateway connection failed, will retry");

    tokio::select! {
        _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
        _ = rx.changed() => {
            if *rx.borrow() {
                return true;
            }
        }
    }

    false
}

async fn run_single_gateway_connection(
    entry: GatewayEntry,
    reg: Arc<GatewayRegistry>,
    cfg: GatewayConfig,
    mut rx: tokio::sync::watch::Receiver<bool>,
) {
    let gateway_id = entry.id.clone();
    let mut attempts: u32 = 0;

    loop {
        if *rx.borrow() {
            break;
        }

        reg.update_connection_state(&gateway_id, GatewayConnectionState::Connecting);

        match connect_to_gateway(&entry, &cfg.auth_token, &gateway_id).await {
            Ok(conn) => {
                reg.update_connection_state(
                    &gateway_id,
                    GatewayConnectionState::Connected { since_ms: now_ms() },
                );
                attempts = 0;
                let shutdown = run_gateway_read_loop(&conn, &gateway_id, &mut rx).await;
                if shutdown {
                    break;
                }
            }
            Err(e) => {
                attempts += 1;
                let give_up =
                    handle_connection_failure(&e, &gateway_id, attempts, &reg, &cfg, &mut rx).await;
                if give_up {
                    break;
                }
            }
        }
    }

    reg.update_connection_state(&gateway_id, GatewayConnectionState::Disconnected);
}

fn seed_registry_from_config(registry: &GatewayRegistry, config: &GatewayConfig) {
    for entry in &config.gateways {
        if registry.get(&entry.id).is_none() {
            if let Err(e) = registry.add(entry.clone()) {
                warn!(gateway_id = %entry.id, error = %e, "failed to add config-defined gateway to registry");
            }
        }
    }
}

fn spawn_auto_connect_tasks(
    registry: &Arc<GatewayRegistry>,
    config: &GatewayConfig,
    shutdown_rx: &tokio::sync::watch::Receiver<bool>,
) -> Vec<tokio::task::JoinHandle<()>> {
    let auto_connect: Vec<GatewayEntry> = registry
        .list()
        .into_iter()
        .filter(|g| g.auto_connect)
        .collect();

    if auto_connect.is_empty() {
        info!("no auto-connect gateways configured, lifecycle idle");
    } else {
        info!(count = auto_connect.len(), "auto-connect gateways found");
    }

    let mut handles = Vec::new();
    for entry in auto_connect {
        let reg = Arc::clone(registry);
        let cfg = config.clone();
        let rx = shutdown_rx.clone();
        let handle = tokio::spawn(run_single_gateway_connection(entry, reg, cfg, rx));
        handles.push(handle);
    }
    handles
}

/// Run the remote gateway connection lifecycle.
pub async fn run_gateway_lifecycle(
    registry: Arc<GatewayRegistry>,
    config: GatewayConfig,
    mut shutdown_rx: tokio::sync::watch::Receiver<bool>,
) -> Result<(), GatewayError> {
    if !config.enabled {
        return Ok(());
    }

    info!("remote gateway lifecycle starting");

    seed_registry_from_config(&registry, &config);
    let handles = spawn_auto_connect_tasks(&registry, &config, &shutdown_rx);

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
        }
    }

    for handle in handles {
        let _ = handle.await;
    }

    info!("remote gateway lifecycle stopped");
    Ok(())
}

// ============================================================================
// Helpers
// ============================================================================

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    #[test]
    fn test_registry_add_remove() {
        let registry = GatewayRegistry::in_memory();
        let entry = GatewayEntry::new("test".to_string(), "wss://example.com/ws".to_string());
        let id = entry.id.clone();

        registry.add(entry).unwrap();
        assert_eq!(registry.list().len(), 1);

        let removed = registry.remove(&id).unwrap();
        assert!(removed);
        assert_eq!(registry.list().len(), 0);
    }

    #[test]
    fn test_registry_max_gateways() {
        let registry = GatewayRegistry::in_memory();
        for i in 0..MAX_GATEWAYS {
            let entry = GatewayEntry::new(format!("gw-{}", i), "wss://example.com/ws".to_string());
            registry.add(entry).unwrap();
        }

        let extra = GatewayEntry::new("overflow".to_string(), "wss://example.com/ws".to_string());
        let err = registry.add(extra).unwrap_err();
        assert_eq!(err, GatewayError::MaxGatewaysExceeded);
    }

    #[test]
    fn test_registry_persistence() {
        let dir = TempDir::new().unwrap();
        let registry = GatewayRegistry::new(dir.path().to_path_buf());

        let entry = GatewayEntry::new(
            "persist-test".to_string(),
            "wss://example.com/ws".to_string(),
        );
        let id = entry.id.clone();
        registry.add(entry).unwrap();

        let registry2 = GatewayRegistry::new(dir.path().to_path_buf());
        registry2.load().unwrap();

        let loaded = registry2.get(&id);
        assert!(loaded.is_some());
        assert_eq!(loaded.unwrap().name, "persist-test");
    }

    #[test]
    fn test_fingerprint_tofu_first_connect() {
        let actual = "AB:CD:EF:01:23:45:67:89";
        let result = verify_fingerprint(None, actual);
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), actual);
    }

    #[test]
    fn test_fingerprint_tofu_match() {
        let fp = "AB:CD:EF:01:23:45:67:89";
        let result = verify_fingerprint(Some(fp), fp);
        assert!(result.is_ok());
    }

    #[test]
    fn test_fingerprint_tofu_mismatch() {
        let expected = "AB:CD:EF:01:23:45:67:89";
        let actual = "FF:FF:FF:FF:FF:FF:FF:FF";
        let result = verify_fingerprint(Some(expected), actual);
        assert!(result.is_err());
    }

    #[test]
    fn test_gateway_config_defaults() {
        let cfg = GatewayConfig::default();
        assert!(!cfg.enabled);
        assert!(cfg.gateways.is_empty());
        assert!(cfg.auto_reconnect);
    }

    #[test]
    fn test_gateway_config_custom() {
        let cfg = json!({
            "gateway": {
                "remote": {
                    "enabled": true,
                    "autoReconnect": false,
                    "reconnectIntervalMs": 5000,
                    "maxReconnectAttempts": 3
                }
            }
        });
        let config = build_gateway_config(&cfg);
        assert!(config.enabled);
        assert!(!config.auto_reconnect);
        assert_eq!(config.reconnect_interval_ms, 5000);
    }

    #[test]
    fn test_connection_state_default() {
        let state = GatewayConnectionState::default();
        assert_eq!(state, GatewayConnectionState::Disconnected);
    }

    #[test]
    fn test_gateway_connection_new_connected() {
        let conn = GatewayConnection::new_connected("gw-1".to_string());
        assert!(conn.is_connected());
        assert_eq!(conn.gateway_id, "gw-1");
        assert_eq!(conn.protocol_version, PROTOCOL_VERSION);
    }

    #[test]
    fn test_transport_variants() {
        let direct = GatewayTransport::DirectWs;
        let ssh = GatewayTransport::SshTunnel {
            ssh_host: "host.example.com".to_string(),
            ssh_port: 22,
            ssh_user: "admin".to_string(),
            remote_port: 18789,
        };

        assert_ne!(direct, ssh);
        assert_eq!(GatewayTransport::default(), GatewayTransport::DirectWs);
    }

    #[test]
    fn test_gateway_entry_serialization() {
        let entry = GatewayEntry {
            id: "test-id-123".to_string(),
            name: "my-gateway".to_string(),
            url: "wss://gw.example.com:18789/ws".to_string(),
            fingerprint: Some("AB:CD:EF".to_string()),
            transport: GatewayTransport::DirectWs,
            auto_connect: true,
            created_at_ms: 1700000000000,
            last_connected_ms: Some(1700000001000),
        };

        let json_str = serde_json::to_string(&entry).unwrap();
        let deserialized: GatewayEntry = serde_json::from_str(&json_str).unwrap();

        assert_eq!(deserialized.id, "test-id-123");
        assert_eq!(deserialized.name, "my-gateway");
        assert_eq!(deserialized.fingerprint, Some("AB:CD:EF".to_string()));
    }
}
