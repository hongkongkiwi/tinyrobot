//! DM Policy Configuration
//!
//! Configuration for Direct Message (DM) handling and pairing policies.
//! Controls who can send messages to the bot via DMs.

use serde::{Deserialize, Serialize};

/// DM policy type - controls who can message the bot
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DmPolicy {
    /// Anyone can message (no restrictions)
    Open,
    /// Require pairing approval (default, secure)
    #[default]
    Pairing,
    /// No DMs accepted (block all direct messages)
    Closed,
}

impl std::fmt::Display for DmPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Open => write!(f, "open"),
            Self::Pairing => write!(f, "pairing"),
            Self::Closed => write!(f, "closed"),
        }
    }
}

impl DmPolicy {
    /// Parse a policy from string
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "open" => Some(Self::Open),
            "pairing" => Some(Self::Pairing),
            "closed" => Some(Self::Closed),
            _ => None,
        }
    }

    /// Check if this policy requires pairing
    pub fn requires_pairing(&self) -> bool {
        matches!(self, Self::Pairing)
    }

    /// Check if DMs are allowed at all
    pub fn allows_dms(&self) -> bool {
        !matches!(self, Self::Closed)
    }
}

/// DM Policy Configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DmPolicyConfig {
    /// The policy to enforce
    #[serde(default)]
    pub policy: DmPolicy,
    /// Always allowed senders (bypasses pairing)
    #[serde(default)]
    pub allowlist: Vec<String>,
    /// Always blocked senders (never allowed)
    #[serde(default)]
    pub blocklist: Vec<String>,
    /// How long pairing requests are valid (seconds)
    #[serde(default = "default_pairing_timeout")]
    pub pairing_timeout_seconds: u64,
    /// In group chats, require @mention to trigger responses
    #[serde(default)]
    pub require_mention_in_groups: bool,
}

impl Default for DmPolicyConfig {
    fn default() -> Self {
        Self {
            policy: DmPolicy::default(),
            allowlist: Vec::new(),
            blocklist: Vec::new(),
            pairing_timeout_seconds: default_pairing_timeout(),
            require_mention_in_groups: false,
        }
    }
}

impl DmPolicyConfig {
    /// Create a new config with the specified policy
    pub fn with_policy(policy: DmPolicy) -> Self {
        Self {
            policy,
            ..Default::default()
        }
    }

    /// Create an open policy config
    pub fn open() -> Self {
        Self::with_policy(DmPolicy::Open)
    }

    /// Create a pairing policy config (default)
    pub fn pairing() -> Self {
        Self::with_policy(DmPolicy::Pairing)
    }

    /// Create a closed policy config
    pub fn closed() -> Self {
        Self::with_policy(DmPolicy::Closed)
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

    /// Set pairing timeout
    pub fn with_timeout(mut self, seconds: u64) -> Self {
        self.pairing_timeout_seconds = seconds;
        self
    }

    /// Set require mention in groups
    pub fn with_require_mention(mut self, require: bool) -> Self {
        self.require_mention_in_groups = require;
        self
    }

    /// Check if a sender is on the allowlist
    pub fn is_allowlisted(&self, sender_id: &str) -> bool {
        self.allowlist.contains(&sender_id.to_string())
    }

    /// Check if a sender is on the blocklist
    pub fn is_blocklisted(&self, sender_id: &str) -> bool {
        self.blocklist.contains(&sender_id.to_string())
    }

    /// Check if a sender can send messages (based on allowlist/blocklist)
    pub fn can_message(&self, sender_id: &str) -> bool {
        // Blocklist takes precedence
        if self.is_blocklisted(sender_id) {
            return false;
        }

        // If policy is open, anyone can message (unless blocked)
        if matches!(self.policy, DmPolicy::Open) {
            return true;
        }

        // Allowlisted senders can always message
        if self.is_allowlisted(sender_id) {
            return true;
        }

        // Otherwise, depends on policy
        self.policy.allows_dms()
    }
}

fn default_pairing_timeout() -> u64 {
    3600 // 1 hour
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dm_policy_display() {
        assert_eq!(DmPolicy::Open.to_string(), "open");
        assert_eq!(DmPolicy::Pairing.to_string(), "pairing");
        assert_eq!(DmPolicy::Closed.to_string(), "closed");
    }

    #[test]
    fn test_dm_policy_from_str() {
        assert_eq!(DmPolicy::from_str("open"), Some(DmPolicy::Open));
        assert_eq!(DmPolicy::from_str("pairing"), Some(DmPolicy::Pairing));
        assert_eq!(DmPolicy::from_str("closed"), Some(DmPolicy::Closed));
        assert_eq!(DmPolicy::from_str("unknown"), None);
        assert_eq!(DmPolicy::from_str("OPEN"), Some(DmPolicy::Open)); // case insensitive
    }

    #[test]
    fn test_dm_policy_requires_pairing() {
        assert!(!DmPolicy::Open.requires_pairing());
        assert!(DmPolicy::Pairing.requires_pairing());
        assert!(!DmPolicy::Closed.requires_pairing());
    }

    #[test]
    fn test_dm_policy_allows_dms() {
        assert!(DmPolicy::Open.allows_dms());
        assert!(DmPolicy::Pairing.allows_dms());
        assert!(!DmPolicy::Closed.allows_dms());
    }

    #[test]
    fn test_default_config() {
        let config = DmPolicyConfig::default();
        assert!(matches!(config.policy, DmPolicy::Pairing));
        assert!(config.allowlist.is_empty());
        assert!(config.blocklist.is_empty());
        assert_eq!(config.pairing_timeout_seconds, 3600);
        assert!(!config.require_mention_in_groups);
    }

    #[test]
    fn test_config_builder() {
        let config = DmPolicyConfig::open()
            .allow("user1")
            .allow("user2")
            .block("blocked")
            .with_timeout(7200)
            .with_require_mention(true);

        assert!(matches!(config.policy, DmPolicy::Open));
        assert_eq!(config.allowlist.len(), 2);
        assert_eq!(config.blocklist.len(), 1);
        assert_eq!(config.pairing_timeout_seconds, 7200);
        assert!(config.require_mention_in_groups);
    }

    #[test]
    fn test_is_allowlisted() {
        let config = DmPolicyConfig::pairing().allow("trusted_user");
        assert!(config.is_allowlisted("trusted_user"));
        assert!(!config.is_allowlisted("unknown_user"));
    }

    #[test]
    fn test_is_blocklisted() {
        let config = DmPolicyConfig::open().block("banned_user");
        assert!(config.is_blocklisted("banned_user"));
        assert!(!config.is_blocklisted("normal_user"));
    }

    #[test]
    fn test_can_message() {
        // Blocklist takes precedence
        let config = DmPolicyConfig::open()
            .allow("user")
            .block("user");
        assert!(!config.can_message("user"));

        // Blocked user cannot message even in open policy
        let config = DmPolicyConfig::open().block("bad_user");
        assert!(!config.can_message("bad_user"));
        assert!(config.can_message("good_user"));

        // Closed policy blocks all
        let config = DmPolicyConfig::closed();
        assert!(!config.can_message("any_user"));

        // But allowlisted users can still message in closed policy
        let config = DmPolicyConfig::closed().allow("admin");
        assert!(config.can_message("admin"));
        assert!(!config.can_message("other"));
    }

    #[test]
    fn test_serialization() {
        let config = DmPolicyConfig::pairing()
            .allow("user1")
            .block("user2")
            .with_timeout(7200);

        let json = serde_json::to_string(&config).unwrap();
        assert!(json.contains("pairing"));
        assert!(json.contains("user1"));
        assert!(json.contains("user2"));
        assert!(json.contains("7200"));

        let deserialized: DmPolicyConfig = serde_json::from_str(&json).unwrap();
        assert!(matches!(deserialized.policy, DmPolicy::Pairing));
        assert_eq!(deserialized.allowlist.len(), 1);
        assert_eq!(deserialized.blocklist.len(), 1);
        assert_eq!(deserialized.pairing_timeout_seconds, 7200);
    }

    #[test]
    fn test_deserialization_defaults() {
        let json = r#"{"policy": "closed"}"#;
        let config: DmPolicyConfig = serde_json::from_str(json).unwrap();
        assert!(matches!(config.policy, DmPolicy::Closed));
        assert!(config.allowlist.is_empty());
        assert!(config.blocklist.is_empty());
        assert_eq!(config.pairing_timeout_seconds, 3600); // default
    }
}
