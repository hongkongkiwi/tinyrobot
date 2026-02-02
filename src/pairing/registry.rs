//! Pairing Registry
//!
//! Manages DM pairing requests and approved senders.
//! Thread-safe with in-memory storage (persistent storage via channels config).

use parking_lot::RwLock;
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Default pairing request timeout (1 hour)
pub const DEFAULT_PAIRING_TIMEOUT_SECONDS: u64 = 3600;

/// Maximum number of pending pairing requests
pub const MAX_PENDING_REQUESTS: usize = 100;

/// Maximum number of approved senders (per channel)
pub const MAX_APPROVED_SENDERS: usize = 1000;

/// Length of generated pairing codes
pub const PAIRING_CODE_LENGTH: usize = 6;

/// Pairing status for a request
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairingStatus {
    /// Waiting for approval
    #[default]
    Pending,
    /// Approved, can message
    Approved,
    /// Rejected, cannot message
    Rejected,
    /// Timed out
    Expired,
}

impl std::fmt::Display for PairingStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pending => write!(f, "pending"),
            Self::Approved => write!(f, "approved"),
            Self::Rejected => write!(f, "rejected"),
            Self::Expired => write!(f, "expired"),
        }
    }
}

/// A DM pairing request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingRequest {
    /// Unique request ID
    pub id: String,
    /// Channel type (e.g., "telegram", "discord")
    pub channel: String,
    /// User ID on that channel
    pub sender_id: String,
    /// Optional sender name/display name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sender_name: Option<String>,
    /// Pairing code shown to user
    pub code: String,
    /// Current status
    pub status: PairingStatus,
    /// When request was created (Unix seconds)
    pub created_at: u64,
    /// When request expires (Unix seconds)
    pub expires_at: u64,
    /// When request was approved (Unix seconds)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved_at: Option<u64>,
    /// Who approved the request (user identifier)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved_by: Option<String>,
}

impl PairingRequest {
    /// Create a new pairing request
    pub fn new(
        channel: String,
        sender_id: String,
        sender_name: Option<String>,
        code: String,
        timeout_seconds: u64,
    ) -> Self {
        let now = now_secs();
        Self {
            id: format!("{}-{}", channel, code.to_lowercase()),
            channel,
            sender_id,
            sender_name,
            code: code.to_uppercase(),
            status: PairingStatus::Pending,
            created_at: now,
            expires_at: now + timeout_seconds,
            approved_at: None,
            approved_by: None,
        }
    }

    /// Check if the request has expired
    pub fn is_expired(&self) -> bool {
        if self.status != PairingStatus::Pending {
            return false;
        }
        now_secs() > self.expires_at
    }

    /// Approve the request
    pub fn approve(&mut self, approved_by: String) {
        self.status = PairingStatus::Approved;
        self.approved_at = Some(now_secs());
        self.approved_by = Some(approved_by);
    }

    /// Reject the request
    pub fn reject(&mut self) {
        self.status = PairingStatus::Rejected;
    }

    /// Mark as expired
    pub fn mark_expired(&mut self) {
        self.status = PairingStatus::Expired;
    }
}

/// Errors that can occur during pairing operations
#[derive(Debug, Clone, PartialEq)]
pub enum PairingError {
    /// Request not found
    RequestNotFound,
    /// Request already resolved
    RequestAlreadyResolved,
    /// Request expired
    RequestExpired,
    /// Sender already approved
    SenderAlreadyApproved,
    /// Too many pending requests
    TooManyPendingRequests,
    /// Too many approved senders
    TooManyApprovedSenders,
    /// Invalid pairing code
    InvalidCode,
    /// Channel not found
    ChannelNotFound,
}

impl std::fmt::Display for PairingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RequestNotFound => write!(f, "pairing request not found"),
            Self::RequestAlreadyResolved => write!(f, "pairing request already resolved"),
            Self::RequestExpired => write!(f, "pairing request expired"),
            Self::SenderAlreadyApproved => write!(f, "sender already approved"),
            Self::TooManyPendingRequests => write!(f, "too many pending pairing requests"),
            Self::TooManyApprovedSenders => write!(f, "too many approved senders"),
            Self::InvalidCode => write!(f, "invalid pairing code"),
            Self::ChannelNotFound => write!(f, "channel not found"),
        }
    }
}

impl std::error::Error for PairingError {}

/// Thread-safe registry for DM pairing
#[derive(Debug)]
pub struct PairingRegistry {
    /// Pending requests by request ID
    requests: RwLock<HashMap<String, PairingRequest>>,
    /// Index: (channel, sender_id) -> request_id
    by_sender: RwLock<HashMap<(String, String), String>>,
    /// Approved senders: (channel, sender_id) pairs
    approved: RwLock<HashSet<(String, String)>>,
    /// Pairing timeout in seconds
    timeout_seconds: RwLock<u64>,
}

impl Default for PairingRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl PairingRegistry {
    /// Create a new pairing registry
    pub fn new() -> Self {
        Self {
            requests: RwLock::new(HashMap::new()),
            by_sender: RwLock::new(HashMap::new()),
            approved: RwLock::new(HashSet::new()),
            timeout_seconds: RwLock::new(DEFAULT_PAIRING_TIMEOUT_SECONDS),
        }
    }

    /// Create a registry with a custom timeout
    pub fn with_timeout(timeout_seconds: u64) -> Self {
        Self {
            requests: RwLock::new(HashMap::new()),
            by_sender: RwLock::new(HashMap::new()),
            approved: RwLock::new(HashSet::new()),
            timeout_seconds: RwLock::new(timeout_seconds),
        }
    }

    /// Set the pairing timeout
    pub fn set_timeout(&self, timeout_seconds: u64) {
        *self.timeout_seconds.write() = timeout_seconds;
    }

    /// Get the current pairing timeout
    pub fn get_timeout(&self) -> u64 {
        *self.timeout_seconds.read()
    }

    /// Generate a random pairing code
    fn generate_code() -> String {
        use rand::Rng;
        const CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789"; // Omit similar chars (0/O, 1/I)
        let mut rng = rand::thread_rng();
        (0..PAIRING_CODE_LENGTH)
            .map(|_| {
                let idx = rng.gen_range(0..CHARSET.len());
                CHARSET[idx] as char
            })
            .collect()
    }

    /// Create a new pairing request
    ///
    /// If a pending request already exists for this sender, returns the existing request.
    pub fn create_request(
        &self,
        channel: &str,
        sender_id: &str,
        sender_name: Option<&str>,
    ) -> Result<PairingRequest, PairingError> {
        self.cleanup_expired();

        let key = (channel.to_string(), sender_id.to_string());

        // Check if already approved
        if self.approved.read().contains(&key) {
            return Err(PairingError::SenderAlreadyApproved);
        }

        // Check for existing pending request
        {
            let by_sender = self.by_sender.read();
            if let Some(request_id) = by_sender.get(&key) {
                let requests = self.requests.read();
                if let Some(req) = requests.get(request_id) {
                    if req.status == PairingStatus::Pending && !req.is_expired() {
                        return Ok(req.clone());
                    }
                }
            }
        }

        // Check pending request limit
        {
            let requests = self.requests.read();
            let pending_count = requests
                .values()
                .filter(|r| r.status == PairingStatus::Pending)
                .count();
            if pending_count >= MAX_PENDING_REQUESTS {
                return Err(PairingError::TooManyPendingRequests);
            }
        }

        // Generate unique code
        let code = Self::generate_code();
        let request_id = format!("{}-{}", channel, code.to_lowercase());

        // Ensure code is unique
        {
            let requests = self.requests.read();
            if requests.contains_key(&request_id) {
                // Very unlikely, but regenerate if collision
                return self.create_request(channel, sender_id, sender_name);
            }
        }

        let timeout = *self.timeout_seconds.read();
        let request = PairingRequest::new(
            channel.to_string(),
            sender_id.to_string(),
            sender_name.map(String::from),
            code,
            timeout,
        );

        // Store the request
        {
            let mut requests = self.requests.write();
            let mut by_sender = self.by_sender.write();
            requests.insert(request_id.clone(), request.clone());
            by_sender.insert(key, request_id);
        }

        tracing::info!(
            channel = %channel,
            sender_id = %sender_id,
            code = %request.code,
            "Created DM pairing request"
        );

        Ok(request)
    }

    /// Approve a pairing request by request ID
    pub fn approve(&self, request_id: &str, approved_by: &str) -> Result<PairingRequest, PairingError> {
        let mut requests = self.requests.write();

        let request = requests
            .get_mut(request_id)
            .ok_or(PairingError::RequestNotFound)?;

        if request.status != PairingStatus::Pending {
            return Err(PairingError::RequestAlreadyResolved);
        }

        if request.is_expired() {
            request.mark_expired();
            return Err(PairingError::RequestExpired);
        }

        // Check approved sender limit
        {
            let approved = self.approved.read();
            if approved.len() >= MAX_APPROVED_SENDERS {
                return Err(PairingError::TooManyApprovedSenders);
            }
        }

        // Approve the request
        request.approve(approved_by.to_string());

        // Add to approved set
        let key = (request.channel.clone(), request.sender_id.clone());
        drop(requests); // Release lock before acquiring write lock on approved

        {
            let mut approved = self.approved.write();
            approved.insert(key);
        }

        tracing::info!(
            request_id = %request_id,
            channel = %request_id.split('-').next().unwrap_or("unknown"),
            approved_by = %approved_by,
            "Approved DM pairing request"
        );

        // Return the approved request
        self.get_request(request_id).ok_or(PairingError::RequestNotFound)
    }

    /// Approve a pairing request by code
    pub fn approve_by_code(
        &self,
        channel: &str,
        code: &str,
        approved_by: &str,
    ) -> Result<PairingRequest, PairingError> {
        let request_id = format!("{}-{}", channel, code.to_lowercase());
        self.approve(&request_id, approved_by)
    }

    /// Reject a pairing request
    pub fn reject(&self, request_id: &str) -> Result<PairingRequest, PairingError> {
        let mut requests = self.requests.write();

        let request = requests
            .get_mut(request_id)
            .ok_or(PairingError::RequestNotFound)?;

        if request.status != PairingStatus::Pending {
            return Err(PairingError::RequestAlreadyResolved);
        }

        request.reject();

        // Remove from by_sender index
        let key = (request.channel.clone(), request.sender_id.clone());
        drop(requests);

        {
            let mut by_sender = self.by_sender.write();
            by_sender.remove(&key);
        }

        tracing::info!(
            request_id = %request_id,
            channel = %request_id.split('-').next().unwrap_or("unknown"),
            "Rejected DM pairing request"
        );

        self.get_request(request_id).ok_or(PairingError::RequestNotFound)
    }

    /// Reject a pairing request by channel and code
    pub fn reject_by_code(&self, channel: &str, code: &str) -> Result<PairingRequest, PairingError> {
        let request_id = format!("{}-{}", channel, code.to_lowercase());
        self.reject(&request_id)
    }

    /// Remove approved pairing by sender
    pub fn remove_by_sender(&self, channel: &str, sender_id: &str) -> Result<(), PairingError> {
        let key = (channel.to_string(), sender_id.to_string());
        let mut approved = self.approved.write();
        if approved.remove(&key) {
            tracing::info!(channel = %channel, sender_id = %sender_id, "Revoked DM pairing approval");
            Ok(())
        } else {
            Err(PairingError::RequestNotFound)
        }
    }

    /// Check if a sender is approved
    pub fn is_approved(&self, channel: &str, sender_id: &str) -> bool {
        let key = (channel.to_string(), sender_id.to_string());
        self.approved.read().contains(&key)
    }

    /// Get a specific pairing request
    pub fn get_request(&self, request_id: &str) -> Option<PairingRequest> {
        self.requests.read().get(request_id).cloned()
    }

    /// Get pairing request by sender
    pub fn get_request_by_sender(&self, channel: &str, sender_id: &str) -> Option<PairingRequest> {
        let key = (channel.to_string(), sender_id.to_string());
        let by_sender = self.by_sender.read();
        by_sender.get(&key).and_then(|id| self.get_request(id))
    }

    /// List all pending pairing requests
    pub fn list_pending(&self) -> Vec<PairingRequest> {
        self.cleanup_expired();
        self.requests
            .read()
            .values()
            .filter(|r| r.status == PairingStatus::Pending)
            .cloned()
            .collect()
    }

    /// List all approved senders for a channel
    pub fn list_approved(&self, channel: Option<&str>) -> Vec<(String, String)> {
        let approved = self.approved.read();
        if let Some(_ch) = channel {
            approved
                .iter()
                .filter(|(ch, _)| ch == channel.unwrap_or(ch))
                .cloned()
                .collect()
        } else {
            approved.iter().cloned().collect()
        }
    }

    /// Revoke approval for a sender
    pub fn revoke_approval(&self, channel: &str, sender_id: &str) -> bool {
        let key = (channel.to_string(), sender_id.to_string());
        let removed = self.approved.write().remove(&key);

        if removed {
            tracing::info!(
                channel = %channel,
                sender_id = %sender_id,
                "Revoked DM pairing approval"
            );
        }

        removed
    }

    /// Clean up expired requests
    pub fn cleanup_expired(&self) {
        let now = now_secs();
        let mut requests = self.requests.write();
        let mut by_sender = self.by_sender.write();

        let expired: Vec<(String, (String, String))> = requests
            .iter_mut()
            .filter(|(_, req)| req.status == PairingStatus::Pending && now > req.expires_at)
            .map(|(id, req)| {
                req.mark_expired();
                (id.clone(), (req.channel.clone(), req.sender_id.clone()))
            })
            .collect();

        // Remove expired from by_sender index
        for (_, key) in &expired {
            by_sender.remove(key);
        }

        // Also clean up old resolved requests (older than 24 hours)
        let cutoff = now.saturating_sub(24 * 3600);
        let old_resolved: Vec<String> = requests
            .iter()
            .filter(|(_, req)| {
                req.status != PairingStatus::Pending && req.created_at < cutoff
            })
            .map(|(id, _)| id.clone())
            .collect();

        for id in old_resolved {
            if let Some(req) = requests.remove(&id) {
                by_sender.remove(&(req.channel, req.sender_id));
            }
        }

        if !expired.is_empty() {
            tracing::debug!(count = expired.len(), "Cleaned up expired pairing requests");
        }
    }

    /// Get statistics
    pub fn stats(&self) -> PairingStats {
        let requests = self.requests.read();
        let approved = self.approved.read();

        let pending = requests
            .values()
            .filter(|r| r.status == PairingStatus::Pending)
            .count();

        PairingStats {
            pending_requests: pending,
            total_requests: requests.len(),
            approved_senders: approved.len(),
        }
    }

    /// Find requests by sender (alias for get_request_by_sender)
    pub fn find_by_sender(&self, channel: &str, sender_id: &str) -> Option<PairingRequest> {
        self.get_request_by_sender(channel, sender_id)
    }

    /// Check if a sender is paired (alias for is_approved)
    pub fn is_paired(&self, channel: &str, sender_id: &str) -> bool {
        self.is_approved(channel, sender_id)
    }

    /// List all approved sender pairs (alias for list_approved with None)
    pub fn list_paired_nodes(&self) -> Vec<(String, String)> {
        self.list_approved(None)
    }
}

/// Pairing statistics
#[derive(Debug, Clone, Copy, Default)]
pub struct PairingStats {
    /// Number of pending requests
    pub pending_requests: usize,
    /// Total number of requests (including resolved)
    pub total_requests: usize,
    /// Number of approved senders
    pub approved_senders: usize,
}

/// Get current time in seconds since Unix epoch
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pairing_status_display() {
        assert_eq!(PairingStatus::Pending.to_string(), "pending");
        assert_eq!(PairingStatus::Approved.to_string(), "approved");
        assert_eq!(PairingStatus::Rejected.to_string(), "rejected");
        assert_eq!(PairingStatus::Expired.to_string(), "expired");
    }

    #[test]
    fn test_create_request() {
        let registry = PairingRegistry::new();
        let request = registry
            .create_request("telegram", "123456", Some("Test User"))
            .unwrap();

        assert_eq!(request.channel, "telegram");
        assert_eq!(request.sender_id, "123456");
        assert_eq!(request.sender_name, Some("Test User".to_string()));
        assert_eq!(request.status, PairingStatus::Pending);
        assert_eq!(request.code.len(), PAIRING_CODE_LENGTH);
        assert!(!request.is_expired());
    }

    #[test]
    fn test_approve_request() {
        let registry = PairingRegistry::new();
        let request = registry
            .create_request("telegram", "123456", None)
            .unwrap();

        // Not approved yet
        assert!(!registry.is_approved("telegram", "123456"));

        // Approve the request
        let approved = registry.approve(&request.id, "admin").unwrap();
        assert_eq!(approved.status, PairingStatus::Approved);
        assert_eq!(approved.approved_by, Some("admin".to_string()));

        // Now approved
        assert!(registry.is_approved("telegram", "123456"));
    }

    #[test]
    fn test_approve_by_code() {
        let registry = PairingRegistry::new();
        let request = registry
            .create_request("telegram", "123456", None)
            .unwrap();

        // Approve by code
        let approved = registry
            .approve_by_code("telegram", &request.code, "admin")
            .unwrap();
        assert_eq!(approved.status, PairingStatus::Approved);

        // Should be approved
        assert!(registry.is_approved("telegram", "123456"));
    }

    #[test]
    fn test_reject_request() {
        let registry = PairingRegistry::new();
        let request = registry
            .create_request("telegram", "123456", None)
            .unwrap();

        // Reject
        let rejected = registry.reject(&request.id).unwrap();
        assert_eq!(rejected.status, PairingStatus::Rejected);

        // Not approved
        assert!(!registry.is_approved("telegram", "123456"));
    }

    #[test]
    fn test_duplicate_request() {
        let registry = PairingRegistry::new();
        let request1 = registry
            .create_request("telegram", "123456", None)
            .unwrap();
        let request2 = registry
            .create_request("telegram", "123456", None)
            .unwrap();

        // Should return the same request
        assert_eq!(request1.id, request2.id);
        assert_eq!(request1.code, request2.code);
    }

    #[test]
    fn test_already_approved_error() {
        let registry = PairingRegistry::new();
        let request = registry
            .create_request("telegram", "123456", None)
            .unwrap();

        // Approve
        registry.approve(&request.id, "admin").unwrap();

        // Creating a new request should fail
        let result = registry.create_request("telegram", "123456", None);
        assert!(matches!(result, Err(PairingError::SenderAlreadyApproved)));
    }

    #[test]
    fn test_revoke_approval() {
        let registry = PairingRegistry::new();
        let request = registry
            .create_request("telegram", "123456", None)
            .unwrap();

        // Approve
        registry.approve(&request.id, "admin").unwrap();
        assert!(registry.is_approved("telegram", "123456"));

        // Revoke
        assert!(registry.revoke_approval("telegram", "123456"));
        assert!(!registry.is_approved("telegram", "123456"));

        // Can create a new request now
        let new_request = registry.create_request("telegram", "123456", None);
        assert!(new_request.is_ok());
    }

    #[test]
    fn test_list_pending() {
        let registry = PairingRegistry::new();

        registry.create_request("telegram", "1", None).unwrap();
        registry.create_request("telegram", "2", None).unwrap();
        registry.create_request("discord", "3", None).unwrap();

        let pending = registry.list_pending();
        assert_eq!(pending.len(), 3);
    }

    #[test]
    fn test_stats() {
        let registry = PairingRegistry::new();

        let request = registry.create_request("telegram", "1", None).unwrap();
        registry.create_request("telegram", "2", None).unwrap();

        let stats = registry.stats();
        assert_eq!(stats.pending_requests, 2);
        assert_eq!(stats.total_requests, 2);
        assert_eq!(stats.approved_senders, 0);

        // Approve one
        registry.approve(&request.id, "admin").unwrap();

        let stats = registry.stats();
        assert_eq!(stats.pending_requests, 1);
        assert_eq!(stats.approved_senders, 1);
    }
}
