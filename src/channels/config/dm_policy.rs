//! DM Policy Configuration
//!
//! Defines policies for DM (direct message) pairing and security with channels.
//! Based on OpenClaw's DM security model.

use serde::{Deserialize, Serialize};

/// Policy for handling DMs (direct messages) with a channel
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DmPolicy {
    /// DMs are open - anyone can message (least secure)
    Open,
    /// DMs require pairing approval (default, recommended)
    #[default]
    Pairing,
    /// DMs are not allowed with this channel (most secure)
    Closed,
}

/// Configuration for DM policy and pairing
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DmPolicyConfig {
    /// The policy type: open, pairing, or closed
    #[serde(default)]
    pub policy: DmPolicy,
    
    /// List of sender IDs always allowed (bypasses pairing)
    #[serde(default)]
    pub allowlist: Vec<String>,
    
    /// List of sender IDs always blocked
    #[serde(default)]
    pub blocklist: Vec<String>,
    
    /// Pairing request timeout in seconds
    #[serde(default = "default_pairing_timeout")]
    pub pairing_timeout_seconds: u64,
    
    /// Whether to require @mention in group chats to trigger response
    #[serde(default)]
    pub require_mention_in_groups: bool,
    
    /// Whether to log DM interactions
    #[serde(default = "default_log_dms")]
    pub log_dms: bool,
    
    /// Maximum number of concurrent DMs allowed
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: usize,
}

impl Default for DmPolicyConfig {
    fn default() -> Self {
        Self {
            policy: DmPolicy::default(),
            allowlist: Vec::new(),
            blocklist: Vec::new(),
            pairing_timeout_seconds: default_pairing_timeout(),
            require_mention_in_groups: false,
            log_dms: default_log_dms(),
            max_concurrent: default_max_concurrent(),
        }
    }
}

impl DmPolicyConfig {
    /// Create a new config with pairing policy (recommended default)
    pub fn pairing() -> Self {
        Self {
            policy: DmPolicy::Pairing,
            ..Default::default()
        }
    }

    /// Create a new config with open policy
    pub fn open() -> Self {
        Self {
            policy: DmPolicy::Open,
            ..Default::default()
        }
    }

    /// Create a new config with closed policy
    pub fn closed() -> Self {
        Self {
            policy: DmPolicy::Closed,
            ..Default::default()
        }
    }

    /// Add a sender to the allowlist
    pub fn allow(mut self, sender_id: impl Into<String>) -> Self {
        self.allowlist.push(sender_id.into());
        self
    }

    /// Add a sender to the blocklist
    pub fn block(mut self, sender_id: impl Into<String>) -> Self {
        self.blocklist.push(sender_id.into());
        self
    }

    /// Check if a sender is on the allowlist
    pub fn is_allowed(&self, sender_id: &str) -> bool {
        self.allowlist.iter().any(|id| id == sender_id || id == "*")
    }

    /// Check if a sender is on the blocklist
    pub fn is_blocked(&self, sender_id: &str) -> bool {
        self.blocklist.iter().any(|id| id == sender_id)
    }
}

fn default_pairing_timeout() -> u64 {
    3600 // 1 hour
}

fn default_log_dms() -> bool {
    true
}

fn default_max_concurrent() -> usize {
    10
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dm_policy_default() {
        let policy = DmPolicyConfig::default();
        assert_eq!(policy.policy, DmPolicy::Pairing);
        assert!(policy.allowlist.is_empty());
        assert!(policy.blocklist.is_empty());
        assert_eq!(policy.pairing_timeout_seconds, 3600);
        assert!(!policy.require_mention_in_groups);
        assert!(policy.log_dms);
        assert_eq!(policy.max_concurrent, 10);
    }

    #[test]
    fn test_dm_policy_pairing() {
        let policy = DmPolicyConfig::pairing();
        assert_eq!(policy.policy, DmPolicy::Pairing);
    }

    #[test]
    fn test_dm_policy_open() {
        let policy = DmPolicyConfig::open();
        assert_eq!(policy.policy, DmPolicy::Open);
    }

    #[test]
    fn test_dm_policy_closed() {
        let policy = DmPolicyConfig::closed();
        assert_eq!(policy.policy, DmPolicy::Closed);
    }

    #[test]
    fn test_dm_policy_allowlist() {
        let policy = DmPolicyConfig::default()
            .allow("user1")
            .allow("user2");
        
        assert!(policy.is_allowed("user1"));
        assert!(policy.is_allowed("user2"));
        assert!(!policy.is_allowed("user3"));
    }

    #[test]
    fn test_dm_policy_blocklist() {
        let policy = DmPolicyConfig::default()
            .block("bad_user");
        
        assert!(policy.is_blocked("bad_user"));
        assert!(!policy.is_blocked("good_user"));
    }

    #[test]
    fn test_dm_policy_wildcard_allow() {
        let policy = DmPolicyConfig::default()
            .allow("*");
        
        assert!(policy.is_allowed("any_user"));
        assert!(policy.is_allowed("another_user"));
    }

    #[test]
    fn test_dm_policy_serialize() {
        let policy = DmPolicyConfig {
            policy: DmPolicy::Open,
            allowlist: vec!["admin".to_string()],
            blocklist: vec![],
            pairing_timeout_seconds: 1800,
            require_mention_in_groups: true,
            log_dms: false,
            max_concurrent: 5,
        };
        
        let json = serde_json::to_string(&policy).unwrap();
        assert!(json.contains("open"));
        assert!(json.contains("admin"));
        assert!(json.contains("1800"));
    }

    #[test]
    fn test_dm_policy_deserialize() {
        let json = r#"{
            "policy": "pairing",
            "allowlist": ["trusted_user"],
            "blocklist": ["blocked_user"],
            "pairingTimeoutSeconds": 7200,
            "requireMentionInGroups": true
        }"#;
        
        let policy: DmPolicyConfig = serde_json::from_str(json).unwrap();
        assert_eq!(policy.policy, DmPolicy::Pairing);
        assert!(policy.is_allowed("trusted_user"));
        assert!(policy.is_blocked("blocked_user"));
        assert_eq!(policy.pairing_timeout_seconds, 7200);
        assert!(policy.require_mention_in_groups);
    }
}
