//! Pairing middleware for DM security.
//!
//! Provides gating for direct messages based on pairing status.

use std::sync::Arc;

use crate::pairing::{PairingRegistry, PairingRequest, PairingStatus};
use crate::channels::config::DmPolicyConfig;

/// Result of checking if a message should be processed
#[derive(Debug, Clone)]
pub enum PairingCheckResult {
    /// Message can be processed normally
    Allow,
    /// Message is blocked (closed policy)
    Block,
    /// New pairing request created, return this message to sender
    NeedPairing(PairingRequest),
    /// Pairing is pending approval
    Pending(String),
}

/// Middleware for enforcing pairing policies
#[derive(Debug, Clone)]
pub struct PairingMiddleware {
    registry: Arc<PairingRegistry>,
}

impl PairingMiddleware {
    /// Create new pairing middleware
    pub fn new(registry: Arc<PairingRegistry>) -> Self {
        Self { registry }
    }

    /// Check if a message should be processed based on policy
    pub fn check_message(
        &self,
        channel: &str,
        sender_id: &str,
        sender_name: Option<&str>,
        is_dm: bool,
        policy: &DmPolicyConfig,
    ) -> PairingCheckResult {
        // Check blocklist first
        if policy.blocklist.iter().any(|id| id == sender_id) {
            return PairingCheckResult::Block;
        }

        // Check allowlist (always allowed)
        if policy.allowlist.iter().any(|id| id == sender_id || id == "*") {
            return PairingCheckResult::Allow;
        }

        // In groups with mention requirement, allow (mention check happens elsewhere)
        if !is_dm {
            return PairingCheckResult::Allow;
        }

        // Check based on policy
        match policy.policy {
            crate::channels::config::DmPolicy::Open => PairingCheckResult::Allow,
            crate::channels::config::DmPolicy::Closed => PairingCheckResult::Block,
            crate::channels::config::DmPolicy::Pairing => {
                // Check if already approved
                if self.registry.is_approved(channel, sender_id) {
                    return PairingCheckResult::Allow;
                }

                // Check for existing request
                if let Some(request) = self.registry.find_by_sender(channel, sender_id) {
                    match request.status {
                        PairingStatus::Approved => PairingCheckResult::Allow,
                        PairingStatus::Pending => {
                            PairingCheckResult::Pending(request.code.clone())
                        }
                        PairingStatus::Rejected | PairingStatus::Expired => {
                            // Create new request
                            let req = self.registry
                                .create_request(channel, sender_id, sender_name)
                                .expect("create request");
                            PairingCheckResult::NeedPairing(req)
                        }
                    }
                } else {
                    // Create new pairing request
                    let req = self.registry
                        .create_request(channel, sender_id, sender_name)
                        .expect("create request");
                    PairingCheckResult::NeedPairing(req)
                }
            }
        }
    }

    /// Generate pairing message for sender
    pub fn generate_pairing_message(&self, request: &PairingRequest) -> String {
        format!(
            "🔐 **Pairing Required**\n\n\
            To continue, please complete pairing.\n\n\
            Channel: {}\n\
            Code: `{}`\n\n\
            Approve with: `pairing approve {} {}`",
            request.channel, request.code, request.channel, request.code
        )
    }

    /// Generate pending message
    pub fn generate_pending_message(&self, code: &str) -> String {
        format!(
            "⏳ **Pairing Pending**\n\n\
            Your pairing request `{}` is awaiting approval.\n\
            Please wait for the owner to approve.",
            code
        )
    }

    /// Check if sender is approved (convenience method)
    pub fn is_approved(&self, channel: &str, sender_id: &str) -> bool {
        self.registry.is_approved(channel, sender_id)
    }

    /// Approve a pairing request by channel and code
    pub fn approve(&self, channel: &str, code: &str, approved_by: &str) -> Result<(), PairingError> {
        self.registry.approve_by_code(channel, code, approved_by)
            .map_err(|e| PairingError::Registry(e.to_string()))?;
        Ok(())
    }

    /// Reject a pairing request by channel and code
    pub fn reject(&self, channel: &str, code: &str) -> Result<(), PairingError> {
        self.registry.reject_by_code(channel, code)
            .map_err(|e| PairingError::Registry(e.to_string()))?;
        Ok(())
    }

    /// Get pending requests
    pub fn list_pending(&self) -> Vec<PairingRequest> {
        self.registry.list_pending()
    }
}

/// Errors from pairing operations
#[derive(Debug, thiserror::Error)]
pub enum PairingError {
    #[error("registry error: {0}")]
    Registry(String),
    
    #[error("request not found: {0}")]
    NotFound(String),
    
    #[error("invalid code: {0}")]
    InvalidCode(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pairing::PairingRegistry;
    use crate::channels::config::{DmPolicy, DmPolicyConfig};
    use std::time::Duration;

    fn create_test_registry() -> Arc<PairingRegistry> {
        Arc::new(PairingRegistry::new(Duration::from_secs(3600)))
    }

    fn create_pairing_policy() -> DmPolicyConfig {
        DmPolicyConfig {
            policy: DmPolicy::Pairing,
            allowlist: vec![],
            blocklist: vec![],
            pairing_timeout_seconds: 3600,
            require_mention_in_groups: false,
        }
    }

    #[test]
    fn test_open_policy_allows_all() {
        let registry = create_test_registry();
        let middleware = PairingMiddleware::new(registry);
        let policy = DmPolicyConfig {
            policy: DmPolicy::Open,
            ..create_pairing_policy()
        };

        let result = middleware.check_message("telegram", "user123", None, true, &policy);
        assert!(matches!(result, PairingCheckResult::Allow));
    }

    #[test]
    fn test_closed_policy_blocks_all() {
        let registry = create_test_registry();
        let middleware = PairingMiddleware::new(registry);
        let policy = DmPolicyConfig {
            policy: DmPolicy::Closed,
            ..create_pairing_policy()
        };

        let result = middleware.check_message("telegram", "user123", None, true, &policy);
        assert!(matches!(result, PairingCheckResult::Block));
    }

    #[test]
    fn test_pairing_policy_creates_request() {
        let registry = create_test_registry();
        let middleware = PairingMiddleware::new(registry.clone());
        let policy = create_pairing_policy();

        let result = middleware.check_message("telegram", "user123", Some("User"), true, &policy);
        assert!(matches!(result, PairingCheckResult::NeedPairing(_)));

        // Second check should return pending
        let result = middleware.check_message("telegram", "user123", Some("User"), true, &policy);
        assert!(matches!(result, PairingCheckResult::Pending(_)));
    }

    #[test]
    fn test_allowlist_bypasses_pairing() {
        let registry = create_test_registry();
        let middleware = PairingMiddleware::new(registry);
        let policy = DmPolicyConfig {
            policy: DmPolicy::Pairing,
            allowlist: vec!["trusted_user".to_string()],
            blocklist: vec![],
            pairing_timeout_seconds: 3600,
            require_mention_in_groups: false,
        };

        let result = middleware.check_message("telegram", "trusted_user", None, true, &policy);
        assert!(matches!(result, PairingCheckResult::Allow));
    }

    #[test]
    fn test_blocklist_blocks() {
        let registry = create_test_registry();
        let middleware = PairingMiddleware::new(registry);
        let policy = DmPolicyConfig {
            policy: DmPolicy::Open,
            allowlist: vec![],
            blocklist: vec!["blocked_user".to_string()],
            pairing_timeout_seconds: 3600,
            require_mention_in_groups: false,
        };

        let result = middleware.check_message("telegram", "blocked_user", None, true, &policy);
        assert!(matches!(result, PairingCheckResult::Block));
    }

    #[test]
    fn test_groups_bypass_pairing() {
        let registry = create_test_registry();
        let middleware = PairingMiddleware::new(registry);
        let policy = create_pairing_policy();

        // Group message (is_dm=false) should be allowed
        let result = middleware.check_message("telegram", "user123", None, false, &policy);
        assert!(matches!(result, PairingCheckResult::Allow));
    }
}
