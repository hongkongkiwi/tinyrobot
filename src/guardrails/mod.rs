//! User-Configurable Guard Rails
//!
//! Provides strong, user-configurable security guard rails for the system.
//! Allows users to configure tool execution policies, file access restrictions,
//! network controls, rate limits, approval requirements, and session timeouts.
//!
//! # Example Configuration
//! ```json
//! {
//!   "tools": {
//!     "mode": "allowlist",
//!     "allowed": ["read_file", "search_files"],
//!     "blocked": ["write_file"]
//!   },
//!   "files": {
//!     "allowed_paths": ["/home/user/projects/*"],
//!     "blocked_patterns": ["*.key", "*.pem", ".env"]
//!   },
//!   "network": {
//!     "allowed_domains": ["api.github.com", "*.openai.com"],
//!     "blocked_domains": ["localhost", "*.internal"]
//!   }
//! }
//! ```

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use tracing::{debug, info, warn};

pub mod validator;

pub use validator::GuardRailValidator;

/// Guard rails configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuardRailsConfig {
    /// Tool execution policies
    #[serde(default)]
    pub tools: ToolPolicy,
    /// File access restrictions
    #[serde(default)]
    pub files: FilePolicy,
    /// Network access controls
    #[serde(default)]
    pub network: NetworkPolicy,
    /// Rate limiting configuration
    #[serde(default)]
    pub rate_limits: RateLimitPolicy,
    /// Approval requirements
    #[serde(default)]
    pub approvals: ApprovalPolicy,
    /// Session configuration
    #[serde(default)]
    pub session: SessionPolicy,
    /// Audit logging configuration
    #[serde(default)]
    pub audit: AuditPolicy,
}

impl Default for GuardRailsConfig {
    fn default() -> Self {
        Self {
            tools: ToolPolicy::default(),
            files: FilePolicy::default(),
            network: NetworkPolicy::default(),
            rate_limits: RateLimitPolicy::default(),
            approvals: ApprovalPolicy::default(),
            session: SessionPolicy::default(),
            audit: AuditPolicy::default(),
        }
    }
}

impl GuardRailsConfig {
    /// Load configuration from file
    pub fn from_file(path: &Path) -> Result<Self, GuardRailError> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| GuardRailError::ConfigLoadError(e.to_string()))?;

        let config: Self = serde_json::from_str(&content)
            .map_err(|e| GuardRailError::ConfigParseError(e.to_string()))?;

        config.validate()?;
        Ok(config)
    }

    /// Save configuration to file
    pub fn save_to_file(&self, path: &Path) -> Result<(), GuardRailError> {
        let content = serde_json::to_string_pretty(self)
            .map_err(|e| GuardRailError::ConfigParseError(e.to_string()))?;

        std::fs::write(path, content)
            .map_err(|e| GuardRailError::ConfigLoadError(e.to_string()))?;

        Ok(())
    }

    /// Validate the configuration
    pub fn validate(&self) -> Result<(), GuardRailError> {
        self.tools.validate()?;
        self.files.validate()?;
        self.network.validate()?;
        self.rate_limits.validate()?;
        self.approvals.validate()?;
        self.session.validate()?;
        Ok(())
    }

    /// Create a permissive configuration (for development)
    pub fn permissive() -> Self {
        Self {
            tools: ToolPolicy {
                mode: PolicyMode::AllowAll,
                allowed: vec![],
                blocked: vec![],
            },
            files: FilePolicy {
                allowed_paths: vec!["*".to_string()],
                blocked_paths: vec![],
                blocked_patterns: vec![],
                allow_hidden: true,
                max_file_size: 100 * 1024 * 1024, // 100MB
            },
            network: NetworkPolicy {
                allowed_domains: vec!["*".to_string()],
                blocked_domains: vec![],
                allow_private_ips: true,
                require_https: false,
            },
            rate_limits: RateLimitPolicy::default(),
            approvals: ApprovalPolicy {
                require_for_tools: vec![],
                require_for_file_write: false,
                require_for_network: false,
                require_for_system: false,
            },
            session: SessionPolicy::default(),
            audit: AuditPolicy::default(),
        }
    }

    /// Create a restrictive configuration (for production)
    pub fn restrictive() -> Self {
        Self {
            tools: ToolPolicy {
                mode: PolicyMode::BlockAll,
                allowed: vec![
                    "read_file".to_string(),
                    "search_files".to_string(),
                    "list_directory".to_string(),
                ],
                blocked: vec![],
            },
            files: FilePolicy {
                allowed_paths: vec![],
                blocked_paths: vec![],
                blocked_patterns: vec![
                    "*.key".to_string(),
                    "*.pem".to_string(),
                    "*.p12".to_string(),
                    ".env*".to_string(),
                    "*secret*".to_string(),
                    "*password*".to_string(),
                ],
                allow_hidden: false,
                max_file_size: 10 * 1024 * 1024, // 10MB
            },
            network: NetworkPolicy {
                allowed_domains: vec![],
                blocked_domains: vec![
                    "localhost".to_string(),
                    "127.0.0.1".to_string(),
                    "*.internal".to_string(),
                    "*.local".to_string(),
                ],
                allow_private_ips: false,
                require_https: true,
            },
            rate_limits: RateLimitPolicy {
                global_rpm: 60,
                per_tool_rpm: 30,
                per_session_rpm: 120,
            },
            approvals: ApprovalPolicy {
                require_for_tools: vec![
                    "write_file".to_string(),
                    "delete_file".to_string(),
                    "execute_command".to_string(),
                ],
                require_for_file_write: true,
                require_for_network: true,
                require_for_system: true,
            },
            session: SessionPolicy {
                max_duration_minutes: 60,
                idle_timeout_minutes: 10,
                max_concurrent_tools: 5,
            },
            audit: AuditPolicy {
                log_all_tool_calls: true,
                log_file_access: true,
                log_network_requests: true,
                retention_days: 30,
            },
        }
    }
}

/// Tool execution policy
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolPolicy {
    /// Policy mode
    #[serde(default)]
    pub mode: PolicyMode,
    /// Allowed tools (for allowlist mode)
    #[serde(default)]
    pub allowed: Vec<String>,
    /// Blocked tools (for blocklist mode)
    #[serde(default)]
    pub blocked: Vec<String>,
}

impl Default for ToolPolicy {
    fn default() -> Self {
        Self {
            mode: PolicyMode::AllowAll,
            allowed: vec![],
            blocked: vec![],
        }
    }
}

impl ToolPolicy {
    fn validate(&self) -> Result<(), GuardRailError> {
        match self.mode {
            PolicyMode::Allowlist if self.allowed.is_empty() => {
                warn!("Tool policy is set to allowlist but no tools are allowed");
            }
            _ => {}
        }
        Ok(())
    }

    /// Check if a tool is allowed
    pub fn is_allowed(&self, tool_name: &str) -> bool {
        match self.mode {
            PolicyMode::AllowAll => !self.blocked.iter().any(|b| pattern_matches(b, tool_name)),
            PolicyMode::BlockAll => self.allowed.iter().any(|a| pattern_matches(a, tool_name)),
            PolicyMode::Allowlist => self.allowed.iter().any(|a| pattern_matches(a, tool_name)),
            PolicyMode::Blocklist => !self.blocked.iter().any(|b| pattern_matches(b, tool_name)),
        }
    }
}

/// File access policy
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilePolicy {
    /// Allowed path patterns
    #[serde(default = "default_star")]
    pub allowed_paths: Vec<String>,
    /// Blocked path patterns
    #[serde(default)]
    pub blocked_paths: Vec<String>,
    /// Blocked file name patterns
    #[serde(default)]
    pub blocked_patterns: Vec<String>,
    /// Allow access to hidden files
    #[serde(default = "default_true")]
    pub allow_hidden: bool,
    /// Maximum file size in bytes
    #[serde(default = "default_max_file_size")]
    pub max_file_size: usize,
}

fn default_star() -> Vec<String> {
    vec!["*".to_string()]
}

fn default_true() -> bool {
    true
}

fn default_max_file_size() -> usize {
    50 * 1024 * 1024 // 50MB
}

impl Default for FilePolicy {
    fn default() -> Self {
        Self {
            allowed_paths: vec!["*".to_string()],
            blocked_paths: vec![],
            blocked_patterns: vec![],
            allow_hidden: true,
            max_file_size: 50 * 1024 * 1024,
        }
    }
}

impl FilePolicy {
    fn validate(&self) -> Result<(), GuardRailError> {
        if self.max_file_size == 0 {
            return Err(GuardRailError::InvalidConfig(
                "max_file_size must be greater than 0".to_string(),
            ));
        }
        Ok(())
    }

    /// Check if a file path is allowed
    pub fn is_allowed(&self, path: &Path) -> bool {
        let path_str = path.to_string_lossy();

        // Check blocked patterns first
        for pattern in &self.blocked_patterns {
            if pattern_matches(pattern, &path_str) {
                debug!("Path blocked by pattern: {}", pattern);
                return false;
            }
        }

        // Check blocked paths
        for blocked in &self.blocked_paths {
            if path_str.starts_with(blocked) {
                debug!("Path blocked: {}", blocked);
                return false;
            }
        }

        // Check hidden files
        if !self.allow_hidden {
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with('.'))
                .unwrap_or(false)
            {
                return false;
            }
        }

        // Check allowed paths
        if self.allowed_paths.iter().any(|a| a == "*") {
            return true;
        }

        self.allowed_paths
            .iter()
            .any(|allowed| path_str.starts_with(allowed) || pattern_matches(allowed, &path_str))
    }
}

/// Network access policy
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkPolicy {
    /// Allowed domain patterns
    #[serde(default = "default_star")]
    pub allowed_domains: Vec<String>,
    /// Blocked domain patterns
    #[serde(default)]
    pub blocked_domains: Vec<String>,
    /// Allow private IP addresses
    #[serde(default)]
    pub allow_private_ips: bool,
    /// Require HTTPS for all connections
    #[serde(default)]
    pub require_https: bool,
}

impl Default for NetworkPolicy {
    fn default() -> Self {
        Self {
            allowed_domains: vec!["*".to_string()],
            blocked_domains: vec![],
            allow_private_ips: false,
            require_https: false,
        }
    }
}

impl NetworkPolicy {
    fn validate(&self) -> Result<(), GuardRailError> {
        Ok(())
    }

    /// Check if a URL is allowed
    pub fn is_url_allowed(&self, url: &str) -> bool {
        let parsed = match url.parse::<reqwest::Url>() {
            Ok(u) => u,
            Err(_) => return false,
        };

        // Check HTTPS requirement
        if self.require_https && parsed.scheme() != "https" {
            return false;
        }

        let host = match parsed.host_str() {
            Some(h) => h,
            None => return false,
        };

        // Check blocked domains
        for blocked in &self.blocked_domains {
            if pattern_matches(blocked, host) {
                return false;
            }
        }

        // Check private IPs
        if !self.allow_private_ips {
            if let Ok(ip) = host.parse::<std::net::IpAddr>() {
                if is_private_ip(ip) {
                    return false;
                }
            }
            if host == "localhost" || host.ends_with(".local") {
                return false;
            }
        }

        // Check allowed domains
        if self.allowed_domains.iter().any(|a| a == "*") {
            return true;
        }

        self.allowed_domains
            .iter()
            .any(|allowed| pattern_matches(allowed, host))
    }
}

/// Rate limiting policy
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateLimitPolicy {
    /// Global requests per minute
    #[serde(default = "default_global_rpm")]
    pub global_rpm: u32,
    /// Per-tool requests per minute
    #[serde(default = "default_per_tool_rpm")]
    pub per_tool_rpm: u32,
    /// Per-session requests per minute
    #[serde(default = "default_per_session_rpm")]
    pub per_session_rpm: u32,
}

fn default_global_rpm() -> u32 {
    120
}

fn default_per_tool_rpm() -> u32 {
    60
}

fn default_per_session_rpm() -> u32 {
    300
}

impl Default for RateLimitPolicy {
    fn default() -> Self {
        Self {
            global_rpm: 120,
            per_tool_rpm: 60,
            per_session_rpm: 300,
        }
    }
}

impl RateLimitPolicy {
    fn validate(&self) -> Result<(), GuardRailError> {
        if self.global_rpm == 0 || self.per_tool_rpm == 0 || self.per_session_rpm == 0 {
            return Err(GuardRailError::InvalidConfig(
                "Rate limits must be greater than 0".to_string(),
            ));
        }
        Ok(())
    }
}

/// Approval policy
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalPolicy {
    /// Tools that always require approval
    #[serde(default)]
    pub require_for_tools: Vec<String>,
    /// Require approval for file write operations
    #[serde(default)]
    pub require_for_file_write: bool,
    /// Require approval for network requests
    #[serde(default)]
    pub require_for_network: bool,
    /// Require approval for system commands
    #[serde(default)]
    pub require_for_system: bool,
}

impl Default for ApprovalPolicy {
    fn default() -> Self {
        Self {
            require_for_tools: vec![],
            require_for_file_write: false,
            require_for_network: false,
            require_for_system: true,
        }
    }
}

impl ApprovalPolicy {
    fn validate(&self) -> Result<(), GuardRailError> {
        Ok(())
    }

    /// Check if a tool requires approval
    pub fn requires_approval(&self, tool_name: &str, category: Option<&str>) -> bool {
        // Check specific tool list
        if self
            .require_for_tools
            .iter()
            .any(|t| pattern_matches(t, tool_name))
        {
            return true;
        }

        // Check category-based rules
        match category {
            Some("file_write") => self.require_for_file_write,
            Some("network") => self.require_for_network,
            Some("system") => self.require_for_system,
            _ => false,
        }
    }
}

/// Session policy
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionPolicy {
    /// Maximum session duration in minutes (0 = unlimited)
    #[serde(default)]
    pub max_duration_minutes: u64,
    /// Idle timeout in minutes (0 = no timeout)
    #[serde(default = "default_idle_timeout")]
    pub idle_timeout_minutes: u64,
    /// Maximum concurrent tool executions
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent_tools: usize,
}

fn default_idle_timeout() -> u64 {
    30
}

fn default_max_concurrent() -> usize {
    10
}

impl Default for SessionPolicy {
    fn default() -> Self {
        Self {
            max_duration_minutes: 0,
            idle_timeout_minutes: 30,
            max_concurrent_tools: 10,
        }
    }
}

impl SessionPolicy {
    fn validate(&self) -> Result<(), GuardRailError> {
        Ok(())
    }
}

/// Audit policy
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditPolicy {
    /// Log all tool calls
    #[serde(default = "default_true")]
    pub log_all_tool_calls: bool,
    /// Log file access
    #[serde(default)]
    pub log_file_access: bool,
    /// Log network requests
    #[serde(default)]
    pub log_network_requests: bool,
    /// Log retention in days
    #[serde(default = "default_retention")]
    pub retention_days: u32,
}

fn default_retention() -> u32 {
    30
}

impl Default for AuditPolicy {
    fn default() -> Self {
        Self {
            log_all_tool_calls: true,
            log_file_access: false,
            log_network_requests: false,
            retention_days: 30,
        }
    }
}

impl AuditPolicy {
    fn validate(&self) -> Result<(), GuardRailError> {
        Ok(())
    }
}

/// Policy mode
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PolicyMode {
    /// Allow all except blocked (default)
    AllowAll,
    /// Block all except allowed
    BlockAll,
    /// Only allow listed tools
    Allowlist,
    /// Block listed tools
    Blocklist,
}

impl Default for PolicyMode {
    fn default() -> Self {
        PolicyMode::AllowAll
    }
}

/// Guard rail errors
#[derive(Debug, Clone, PartialEq)]
pub enum GuardRailError {
    /// Configuration loading error
    ConfigLoadError(String),
    /// Configuration parsing error
    ConfigParseError(String),
    /// Invalid configuration
    InvalidConfig(String),
    /// Policy violation
    PolicyViolation {
        /// Policy category
        category: String,
        /// Violation details
        details: String,
    },
    /// Rate limit exceeded
    RateLimitExceeded {
        /// Limit type
        limit_type: String,
        /// Retry after seconds
        retry_after_secs: u64,
    },
}

impl std::fmt::Display for GuardRailError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ConfigLoadError(msg) => write!(f, "Failed to load guard rails config: {}", msg),
            Self::ConfigParseError(msg) => write!(f, "Failed to parse guard rails config: {}", msg),
            Self::InvalidConfig(msg) => write!(f, "Invalid guard rails configuration: {}", msg),
            Self::PolicyViolation { category, details } => {
                write!(f, "Guard rail policy violation ({}): {}", category, details)
            }
            Self::RateLimitExceeded {
                limit_type,
                retry_after_secs,
            } => {
                write!(
                    f,
                    "Rate limit exceeded ({}). Retry after {} seconds.",
                    limit_type, retry_after_secs
                )
            }
        }
    }
}

impl std::error::Error for GuardRailError {}

/// Check if pattern matches text (supports * wildcards)
fn pattern_matches(pattern: &str, text: &str) -> bool {
    if pattern == "*" || pattern == text {
        return true;
    }

    if pattern.starts_with('*') && pattern.ends_with('*') {
        let inner = &pattern[1..pattern.len() - 1];
        return text.contains(inner);
    }

    if pattern.starts_with('*') {
        let suffix = &pattern[1..];
        return text.ends_with(suffix);
    }

    if pattern.ends_with('*') {
        let prefix = &pattern[..pattern.len() - 1];
        return text.starts_with(prefix);
    }

    pattern == text
}

/// Check if IP is private
fn is_private_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(ipv4) => {
            let octets = ipv4.octets();
            // 10.0.0.0/8
            octets[0] == 10
            // 172.16.0.0/12
            || (octets[0] == 172 && (octets[1] >= 16 && octets[1] <= 31))
            // 192.168.0.0/16
            || (octets[0] == 192 && octets[1] == 168)
            // 127.0.0.0/8
            || octets[0] == 127
            // 169.254.0.0/16 (link-local)
            || (octets[0] == 169 && octets[1] == 254)
        }
        std::net::IpAddr::V6(ipv6) => {
            let segments = ipv6.segments();
            // fe80::/10
            segments[0] & 0xffc0 == 0xfe80
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pattern_matching() {
        assert!(pattern_matches("*", "anything"));
        assert!(pattern_matches("exact", "exact"));
        assert!(pattern_matches("prefix*", "prefix_match"));
        assert!(pattern_matches("*suffix", "match_suffix"));
        assert!(pattern_matches("*contains*", "this_contains_text"));
        assert!(!pattern_matches("nomatch", "different"));
    }

    #[test]
    fn test_tool_policy() {
        let policy = ToolPolicy {
            mode: PolicyMode::Allowlist,
            allowed: vec!["read_file".to_string(), "write_file".to_string()],
            blocked: vec![],
        };

        assert!(policy.is_allowed("read_file"));
        assert!(policy.is_allowed("write_file"));
        assert!(!policy.is_allowed("delete_file"));
    }

    #[test]
    fn test_file_policy() {
        let policy = FilePolicy {
            allowed_paths: vec!["/home/user/projects/*".to_string()],
            blocked_patterns: vec!["*.secret".to_string()],
            ..Default::default()
        };

        assert!(policy.is_allowed(Path::new("/home/user/projects/myapp")));
        assert!(!policy.is_allowed(Path::new("/etc/passwd")));
        assert!(!policy.is_allowed(Path::new("/home/user/projects/config.secret")));
    }

    #[test]
    fn test_network_policy() {
        let policy = NetworkPolicy {
            allowed_domains: vec!["*.openai.com".to_string()],
            allow_private_ips: false,
            require_https: true,
            ..Default::default()
        };

        assert!(policy.is_url_allowed("https://api.openai.com/v1"));
        assert!(!policy.is_url_allowed("http://api.openai.com/v1")); // No HTTPS
        assert!(!policy.is_url_allowed("https://localhost:8080")); // Private IP
    }

    #[test]
    fn test_restrictive_config() {
        let config = GuardRailsConfig::restrictive();
        assert_eq!(config.tools.mode, PolicyMode::BlockAll);
        assert!(!config.files.allow_hidden);
        assert!(config.network.require_https);
    }

    #[test]
    fn test_permissive_config() {
        let config = GuardRailsConfig::permissive();
        assert_eq!(config.tools.mode, PolicyMode::AllowAll);
        assert!(config.files.allowed_paths.contains(&"*".to_string()));
    }
}
