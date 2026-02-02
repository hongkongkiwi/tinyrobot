//! Node pairing and registry module
//!
//! Manages node pairing state machine (request -> pending -> approved/rejected),
//! token verification, node event delivery, and capability-based invocation.
//!
//! Based on OpenClaw's node system - devices advertise capabilities and
//! the gateway invokes actions on them.

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write as IoWrite;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub mod capabilities;

pub use capabilities::*;

/// Maximum number of paired nodes
pub const MAX_PAIRED_NODES: usize = 100;

/// Maximum number of pending pairing requests
pub const MAX_PENDING_REQUESTS: usize = 50;

/// Maximum number of node tokens
pub const MAX_NODE_TOKENS: usize = 500;

/// Pairing request expiry (24 hours)
pub const PAIRING_REQUEST_EXPIRY_MS: u64 = 24 * 60 * 60 * 1000;

/// Node token expiry (30 days)
pub const NODE_TOKEN_EXPIRY_MS: u64 = 30 * 24 * 60 * 60 * 1000;

/// Default token rotation period (90 days)
pub const DEFAULT_ROTATION_PERIOD_MS: u64 = 90 * 24 * 60 * 60 * 1000;

/// Default grace period for old tokens after rotation (7 days)
pub const DEFAULT_GRACE_PERIOD_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// Pairing request state
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairingState {
    #[default]
    Pending,
    Approved,
    Rejected,
    Expired,
}

/// A node pairing request
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodePairingRequest {
    /// Unique request ID
    pub request_id: String,
    /// Node ID requesting pairing
    pub node_id: String,
    /// Optional public key for verification
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
    /// Current state of the request
    pub state: PairingState,
    /// Commands the node wants to expose
    #[serde(default)]
    pub commands: Vec<String>,
    /// Display name for the node
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Platform identifier
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// Node version
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Core version (for split-version nodes)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub core_version: Option<String>,
    /// UI version (for split-version nodes)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ui_version: Option<String>,
    /// Device family (e.g., "iPhone", "iPad", "Mac")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_family: Option<String>,
    /// Model identifier (e.g., "iPhone13,3")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_identifier: Option<String>,
    /// Node capabilities (detailed)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Capabilities>,
    /// Legacy caps (for backward compatibility)
    #[serde(default)]
    pub caps: Vec<String>,
    /// Node permissions
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<HashMap<String, bool>>,
    /// Remote IP address
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_ip: Option<String>,
    /// Whether the request was made silently (for auto-approval flows)
    #[serde(default)]
    pub silent: bool,
    /// Whether this is a repair request (node was previously paired)
    #[serde(default)]
    pub is_repair: bool,
    /// Timestamp when request was created (Unix ms)
    pub created_at_ms: u64,
    /// Timestamp when request was resolved (Unix ms)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_at_ms: Option<u64>,
    /// Reason for rejection (if rejected)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejection_reason: Option<String>,
}

pub struct NodePairingOutcome {
    pub request: NodePairingRequest,
    pub created: bool,
}

/// Builder for NodePairingRequest
#[derive(Debug, Clone, Default)]
pub struct NodePairingRequestBuilder {
    pub node_id: String,
    pub public_key: Option<String>,
    pub commands: Vec<String>,
    pub display_name: Option<String>,
    pub platform: Option<String>,
    pub version: Option<String>,
    pub core_version: Option<String>,
    pub ui_version: Option<String>,
    pub device_family: Option<String>,
    pub model_identifier: Option<String>,
    pub capabilities: Option<Capabilities>,
    pub caps: Vec<String>,
    pub permissions: Option<HashMap<String, bool>>,
    pub remote_ip: Option<String>,
    pub silent: bool,
}

impl NodePairingRequestBuilder {
    pub fn new(node_id: String) -> Self {
        Self {
            node_id,
            ..Default::default()
        }
    }

    pub fn with_capabilities(mut self, caps: Capabilities) -> Self {
        self.capabilities = Some(caps);
        self
    }
}

impl NodePairingRequest {
    /// Create a new pending pairing request from builder
    pub fn from_builder(builder: NodePairingRequestBuilder, is_repair: bool) -> Self {
        Self {
            request_id: Uuid::new_v4().to_string(),
            node_id: builder.node_id,
            public_key: builder.public_key,
            state: PairingState::Pending,
            commands: builder.commands,
            display_name: builder.display_name,
            platform: builder.platform,
            version: builder.version,
            core_version: builder.core_version,
            ui_version: builder.ui_version,
            device_family: builder.device_family,
            model_identifier: builder.model_identifier,
            capabilities: builder.capabilities,
            caps: builder.caps,
            permissions: builder.permissions,
            remote_ip: builder.remote_ip,
            silent: builder.silent,
            is_repair,
            created_at_ms: now_ms(),
            resolved_at_ms: None,
            rejection_reason: None,
        }
    }

    /// Check if the request has expired
    pub fn is_expired(&self) -> bool {
        if self.state != PairingState::Pending {
            return false;
        }
        let age = now_ms().saturating_sub(self.created_at_ms);
        age > PAIRING_REQUEST_EXPIRY_MS
    }

    /// Approve the request
    pub fn approve(&mut self) {
        self.state = PairingState::Approved;
        self.resolved_at_ms = Some(now_ms());
    }

    /// Reject the request
    pub fn reject(&mut self, reason: Option<String>) {
        self.state = PairingState::Rejected;
        self.resolved_at_ms = Some(now_ms());
        self.rejection_reason = reason;
    }

    /// Mark as expired
    pub fn mark_expired(&mut self) {
        self.state = PairingState::Expired;
        self.resolved_at_ms = Some(now_ms());
    }
}

/// A paired node
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairedNode {
    /// Node ID
    pub node_id: String,
    /// Optional public key for verification
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
    /// Allowed commands for this node
    #[serde(default)]
    pub commands: Vec<String>,
    /// Display name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Platform identifier
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// Node version
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Core version (for split-version nodes)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub core_version: Option<String>,
    /// UI version (for split-version nodes)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ui_version: Option<String>,
    /// Device family (e.g., "iPhone", "iPad", "Mac")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_family: Option<String>,
    /// Model identifier (e.g., "iPhone13,3")
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_identifier: Option<String>,
    /// Node capabilities (detailed)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Capabilities>,
    /// Legacy caps
    #[serde(default)]
    pub caps: Vec<String>,
    /// Node permissions
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<HashMap<String, bool>>,
    /// Remote IP address
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_ip: Option<String>,
    /// Timestamp when originally created (Unix ms)
    pub created_at_ms: u64,
    /// Timestamp when approved/paired (Unix ms)
    pub paired_at_ms: u64,
    /// Last seen timestamp (Unix ms)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_seen_ms: Option<u64>,
}

impl PairedNode {
    /// Create from an approved pairing request
    pub fn from_request(request: &NodePairingRequest, existing_created_at: Option<u64>) -> Self {
        let now = now_ms();
        Self {
            node_id: request.node_id.clone(),
            public_key: request.public_key.clone(),
            commands: request.commands.clone(),
            display_name: request.display_name.clone(),
            platform: request.platform.clone(),
            version: request.version.clone(),
            core_version: request.core_version.clone(),
            ui_version: request.ui_version.clone(),
            device_family: request.device_family.clone(),
            model_identifier: request.model_identifier.clone(),
            capabilities: request.capabilities.clone(),
            caps: request.caps.clone(),
            permissions: request.permissions.clone(),
            remote_ip: request.remote_ip.clone(),
            created_at_ms: existing_created_at.unwrap_or(now),
            paired_at_ms: now,
            last_seen_ms: None,
        }
    }

    /// Update last seen timestamp
    pub fn touch(&mut self) {
        self.last_seen_ms = Some(now_ms());
    }

    /// Check if node has a specific capability
    pub fn has_capability(&self, cap_type: &str) -> bool {
        if let Some(caps) = &self.capabilities {
            caps.has_capability(cap_type)
        } else {
            // Fall back to legacy caps
            self.caps.iter().any(|c| c == cap_type)
        }
    }

    /// Get capability names
    pub fn capability_names(&self) -> Vec<String> {
        if let Some(caps) = &self.capabilities {
            caps.capability_names().into_iter().map(|s| s.to_string()).collect()
        } else {
            self.caps.clone()
        }
    }
}

/// A node authentication token
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeToken {
    /// Token value
    pub token: String,
    /// Token hash for secure storage
    pub token_hash: String,
    /// Node ID this token belongs to
    pub node_id: String,
    /// Issued timestamp (Unix ms)
    pub issued_at_ms: u64,
    /// Expiry timestamp (Unix ms)
    pub expires_at_ms: u64,
    /// Whether this token has been revoked
    pub revoked: bool,
    /// Whether this token has been rotated (replaced by a new token)
    #[serde(default)]
    pub rotated: bool,
    /// Timestamp when token was rotated (Unix ms)
    #[serde(default)]
    pub rotated_at_ms: Option<u64>,
    /// Grace period expiry for rotated tokens (Unix ms)
    #[serde(default)]
    pub grace_period_expires_at_ms: Option<u64>,
    /// Previous token hash that this token replaces (for tracking rotation chain)
    #[serde(default)]
    pub previous_token_hash: Option<String>,
}

impl NodeToken {
    /// Create a new token for a node
    pub fn new(node_id: String) -> (Self, String) {
        let token = Uuid::new_v4().to_string();
        let token_hash = hash_token(&token);
        let now = now_ms();
        (
            Self {
                token: String::new(), // Don't store plain token
                token_hash,
                node_id,
                issued_at_ms: now,
                expires_at_ms: now + NODE_TOKEN_EXPIRY_MS,
                revoked: false,
                rotated: false,
                rotated_at_ms: None,
                grace_period_expires_at_ms: None,
                previous_token_hash: None,
            },
            token,
        )
    }

    /// Check if token is valid (not expired, not revoked)
    pub fn is_valid(&self) -> bool {
        !self.revoked && now_ms() < self.expires_at_ms
    }

    /// Verify a token against this entry
    pub fn verify(&self, token: &str) -> bool {
        if !self.is_valid() {
            return false;
        }
        let provided_hash = hash_token(token);
        constant_time_eq(&self.token_hash, &provided_hash)
    }

    /// Revoke the token
    pub fn revoke(&mut self) {
        self.revoked = true;
    }
}

/// Hash a token for secure storage
fn hash_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    hex::encode(digest)
}

/// Constant-time string comparison
fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut result = 0u8;
    for (x, y) in a.bytes().zip(b.bytes()) {
        result |= x ^ y;
    }
    result == 0
}

/// Persistent store for node pairing data
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodePairingStore {
    /// Version for schema migration
    pub version: u32,
    /// Pending pairing requests by request_id
    #[serde(default)]
    pub pending_requests: HashMap<String, NodePairingRequest>,
    /// Paired nodes by node_id
    #[serde(default)]
    pub paired_nodes: HashMap<String, PairedNode>,
    /// Tokens by token_hash
    #[serde(default)]
    pub tokens: HashMap<String, NodeToken>,
}

impl NodePairingStore {
    pub const VERSION: u32 = 1;

    pub fn new() -> Self {
        Self {
            version: Self::VERSION,
            pending_requests: HashMap::new(),
            paired_nodes: HashMap::new(),
            tokens: HashMap::new(),
        }
    }
}

/// Errors that can occur during node pairing operations
#[derive(Debug, Clone, PartialEq)]
pub enum NodePairingError {
    RequestNotFound,
    RequestAlreadyResolved,
    RequestExpired,
    NodeNotPaired,
    NodeAlreadyPaired,
    TokenInvalid,
    TokenExpired,
    TokenRevoked,
    TooManyPendingRequests,
    TooManyPairedNodes,
    IoError(String),
    JsonError(String),
    CapabilityNotFound(String),
    PermissionDenied(String),
}

impl std::fmt::Display for NodePairingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RequestNotFound => write!(f, "pairing request not found"),
            Self::RequestAlreadyResolved => write!(f, "pairing request already resolved"),
            Self::RequestExpired => write!(f, "pairing request expired"),
            Self::NodeNotPaired => write!(f, "node not paired"),
            Self::NodeAlreadyPaired => write!(f, "node already paired"),
            Self::TokenInvalid => write!(f, "token invalid"),
            Self::TokenExpired => write!(f, "token expired"),
            Self::TokenRevoked => write!(f, "token revoked"),
            Self::TooManyPendingRequests => write!(f, "too many pending pairing requests"),
            Self::TooManyPairedNodes => write!(f, "too many paired nodes"),
            Self::IoError(msg) => write!(f, "I/O error: {}", msg),
            Self::JsonError(msg) => write!(f, "JSON error: {}", msg),
            Self::CapabilityNotFound(cap) => write!(f, "capability not found: {}", cap),
            Self::PermissionDenied(cap) => write!(f, "permission denied for: {}", cap),
        }
    }
}

impl std::error::Error for NodePairingError {}

/// Thread-safe node pairing registry with persistence
pub struct NodePairingRegistry {
    store: RwLock<NodePairingStore>,
    storage_path: PathBuf,
}

impl std::fmt::Debug for NodePairingRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodePairingRegistry")
            .field("storage_path", &self.storage_path)
            .finish()
    }
}

impl NodePairingRegistry {
    /// Create a new in-memory only registry (for testing)
    pub fn in_memory() -> Self {
        Self {
            store: RwLock::new(NodePairingStore::new()),
            storage_path: PathBuf::new(),
        }
    }

    /// List all pairing requests
    pub fn list_requests(&self) -> (Vec<NodePairingRequest>, Vec<NodePairingRequest>) {
        let store = self.store.read();
        let pending: Vec<_> = store
            .pending_requests
            .values()
            .filter(|r| r.state == PairingState::Pending)
            .cloned()
            .collect();
        let resolved: Vec<_> = store
            .pending_requests
            .values()
            .filter(|r| r.state != PairingState::Pending)
            .cloned()
            .collect();
        (pending, resolved)
    }

    /// Get a specific pairing request
    pub fn get_request(&self, request_id: &str) -> Option<NodePairingRequest> {
        let store = self.store.read();
        store.pending_requests.get(request_id).cloned()
    }

    /// Approve a pairing request
    pub fn approve_request(&self, request_id: &str) -> Result<(PairedNode, String), NodePairingError> {
        let mut store = self.store.write();

        let request = store
            .pending_requests
            .get(request_id)
            .ok_or(NodePairingError::RequestNotFound)?;

        if request.state != PairingState::Pending {
            return Err(NodePairingError::RequestAlreadyResolved);
        }

        if request.is_expired() {
            return Err(NodePairingError::RequestExpired);
        }

        let request_clone = request.clone();
        let node_id = request.node_id.clone();

        // Mark as approved
        if let Some(req) = store.pending_requests.get_mut(request_id) {
            req.approve();
        }

        // Create or update paired node
        let existing_created_at = store.paired_nodes.get(&node_id).map(|n| n.created_at_ms);
        let paired_node = PairedNode::from_request(&request_clone, existing_created_at);
        store.paired_nodes.insert(node_id.clone(), paired_node.clone());

        // Create token
        let (token_entry, token) = NodeToken::new(node_id);
        store.tokens.insert(token_entry.token_hash.clone(), token_entry);

        Ok((paired_node, token))
    }

    /// Reject a pairing request
    pub fn reject_request(&self, request_id: &str, reason: Option<String>) -> Result<(), NodePairingError> {
        let mut store = self.store.write();

        let request = store
            .pending_requests
            .get(request_id)
            .ok_or(NodePairingError::RequestNotFound)?;

        if request.state != PairingState::Pending {
            return Err(NodePairingError::RequestAlreadyResolved);
        }

        if let Some(req) = store.pending_requests.get_mut(request_id) {
            req.reject(reason);
        }

        Ok(())
    }

    /// Get a paired node by ID
    pub fn get_node(&self, node_id: &str) -> Option<PairedNode> {
        let store = self.store.read();
        store.paired_nodes.get(node_id).cloned()
    }

    /// List all paired nodes
    pub fn list_nodes(&self) -> Vec<PairedNode> {
        let store = self.store.read();
        store.paired_nodes.values().cloned().collect()
    }

    /// Verify a node token
    pub fn verify_token(&self, token: &str) -> Result<String, NodePairingError> {
        let store = self.store.read();
        let token_hash = hash_token(token);
        
        let token_entry = store
            .tokens
            .get(&token_hash)
            .ok_or(NodePairingError::TokenInvalid)?;

        if token_entry.revoked {
            return Err(NodePairingError::TokenRevoked);
        }

        if !token_entry.is_valid() {
            return Err(NodePairingError::TokenExpired);
        }

        Ok(token_entry.node_id.clone())
    }

    /// Invoke a capability on a node
    pub async fn invoke_capability(
        &self,
        node_id: &str,
        request: NodeInvokeRequest,
    ) -> Result<NodeInvokeResponse, NodePairingError> {
        let node = self.get_node(node_id)
            .ok_or(NodePairingError::NodeNotPaired)?;

        // Check if node has the capability
        if !node.has_capability(&request.capability) {
            return Ok(NodeInvokeResponse::capability_not_found(&request.capability));
        }

        // Check permissions (e.g., screen recording)
        if request.needs_screen_recording {
            // In a real implementation, check TCC/permissions
            // For now, assume granted if capability exists
        }

        // In a real implementation, this would send the request to the node
        // via WebSocket and wait for the response
        // For now, return a placeholder
        Ok(NodeInvokeResponse::success(serde_json::json!({
            "invoked": true,
            "capability": request.capability,
            "action": request.action
        })))
    }

    /// Rename a node
    pub fn rename_node(&self, node_id: &str, new_name: &str) -> Result<(), NodePairingError> {
        let mut store = self.store.write();
        
        let node = store
            .paired_nodes
            .get_mut(node_id)
            .ok_or(NodePairingError::NodeNotPaired)?;

        node.display_name = Some(new_name.to_string());
        Ok(())
    }

    /// Remove a paired node
    pub fn remove_node(&self, node_id: &str) -> Result<(), NodePairingError> {
        let mut store = self.store.write();

        store.paired_nodes
            .remove(node_id)
            .ok_or(NodePairingError::NodeNotPaired)?;

        // Remove tokens for this node
        store.tokens.retain(|_, t| t.node_id != node_id);

        Ok(())
    }

    /// Create a pairing request using a builder
    pub fn request_pairing_with_builder(
        &self,
        builder: NodePairingRequestBuilder,
    ) -> Result<NodePairingRequest, NodePairingError> {
        let mut store = self.store.write();

        // Check pending limit
        if store.pending_requests.values().filter(|r| r.state == PairingState::Pending).count() >= MAX_PENDING_REQUESTS {
            return Err(NodePairingError::TooManyPendingRequests);
        }

        // Check if node is already paired
        if store.paired_nodes.contains_key(&builder.node_id) {
            return Err(NodePairingError::NodeAlreadyPaired);
        }

        let request = NodePairingRequest::from_builder(builder, false);
        store.pending_requests.insert(request.request_id.clone(), request.clone());

        Ok(request)
    }

    /// List all paired nodes (alias for list_nodes)
    pub fn list_paired_nodes(&self) -> Vec<PairedNode> {
        self.list_nodes()
    }

    /// Get a paired node by ID (alias for get_node)
    pub fn get_paired_node(&self, node_id: &str) -> Option<PairedNode> {
        self.get_node(node_id)
    }

    /// Check if a node is paired
    pub fn is_paired(&self, node_id: &str) -> bool {
        self.get_node(node_id).is_some()
    }

    /// Touch/update node's last seen timestamp
    pub fn touch_node(&self, node_id: &str) -> Result<(), NodePairingError> {
        let mut store = self.store.write();

        let node = store
            .paired_nodes
            .get_mut(node_id)
            .ok_or(NodePairingError::NodeNotPaired)?;

        node.last_seen_ms = Some(now_ms());
        Ok(())
    }

    /// Rotate a node's token
    pub fn rotate_token(&self, node_id: &str) -> Result<String, NodePairingError> {
        let mut store = self.store.write();

        let _node = store.paired_nodes.get(node_id).ok_or(NodePairingError::NodeNotPaired)?;

        // Get old token
        let old_token_hash = store.tokens.values()
            .find(|t| t.node_id == node_id && !t.rotated)
            .map(|t| t.token_hash.clone())
            .ok_or(NodePairingError::TokenInvalid)?;

        // Mark old token as rotated
        if let Some(old_token) = store.tokens.get_mut(&old_token_hash) {
            old_token.rotated = true;
            old_token.rotated_at_ms = Some(now_ms());
            old_token.grace_period_expires_at_ms = Some(now_ms() + DEFAULT_GRACE_PERIOD_MS);
        }

        // Create new token
        let (new_token_entry, new_token) = NodeToken::new(node_id.to_string());
        let mut new_token_entry = new_token_entry;
        new_token_entry.previous_token_hash = Some(old_token_hash);
        store.tokens.insert(new_token_entry.token_hash.clone(), new_token_entry);

        Ok(new_token)
    }
}

/// Create registry with storage path
pub fn create_registry(state_dir: PathBuf) -> Result<Arc<NodePairingRegistry>, NodePairingError> {
    let _path = state_dir.join("nodes.json");
    // For now, create in-memory registry
    // In production, load from disk
    Ok(Arc::new(NodePairingRegistry::in_memory()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_node_capabilities() {
        let caps = Capabilities::new()
            .with_capability(NodeCapability::SystemNotify)
            .with_capability(NodeCapability::Camera {
                photo: true,
                video: false,
                cameras: Some(vec!["front".to_string()]),
            });

        assert!(caps.has_capability("system.notify"));
        assert!(caps.has_capability("camera"));
        assert!(!caps.has_capability("location"));
    }

    #[test]
    fn test_paired_node_has_capability() {
        let node = PairedNode {
            node_id: "test".to_string(),
            capabilities: Some(Capabilities::new()
                .with_capability(NodeCapability::SystemNotify)),
            ..Default::default()
        };

        assert!(node.has_capability("system.notify"));
        assert!(!node.has_capability("camera"));
    }

    #[test]
    fn test_node_invoke_request() {
        let req = NodeInvokeRequest {
            capability: "system.run".to_string(),
            action: "exec".to_string(),
            params: serde_json::json!({"command": "ls"}),
            needs_screen_recording: false,
            timeout_seconds: 30,
        };

        assert_eq!(req.capability, "system.run");
    }
}
