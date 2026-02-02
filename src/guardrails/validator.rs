//! Guard Rail Validator
//!
//! Runtime validator that enforces guard rail policies.
//! Tracks rate limits, session state, and validates operations.

use super::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tracing::{debug, info, warn};

/// Runtime validator for guard rails
pub struct GuardRailValidator {
    /// Configuration
    config: GuardRailsConfig,
    /// Rate limit tracking
    rate_limits: Arc<RwLock<RateLimitState>>,
    /// Session start time
    session_start: Instant,
    /// Last activity time
    last_activity: Arc<RwLock<Instant>>,
}

/// Rate limit state tracking
#[derive(Debug)]
struct RateLimitState {
    /// Global request timestamps
    global_requests: Vec<Instant>,
    /// Per-tool request timestamps
    tool_requests: HashMap<String, Vec<Instant>>,
    /// Per-session request timestamps
    session_requests: Vec<Instant>,
}

impl Default for RateLimitState {
    fn default() -> Self {
        Self {
            global_requests: Vec::new(),
            tool_requests: HashMap::new(),
            session_requests: Vec::new(),
        }
    }
}

impl GuardRailValidator {
    /// Create a new validator with the given configuration
    pub fn new(config: GuardRailsConfig) -> Self {
        Self {
            config,
            rate_limits: Arc::new(RwLock::new(RateLimitState::default())),
            session_start: Instant::now(),
            last_activity: Arc::new(RwLock::new(Instant::now())),
        }
    }

    /// Create with default configuration
    pub fn default() -> Self {
        Self::new(GuardRailsConfig::default())
    }

    /// Validate a tool execution request
    pub async fn validate_tool_execution(
        &self,
        tool_name: &str,
        _category: Option<&str>,
    ) -> Result<(), GuardRailError> {
        // Check tool policy
        if !self.config.tools.is_allowed(tool_name) {
            return Err(GuardRailError::PolicyViolation {
                category: "tools".to_string(),
                details: format!("Tool '{}' is not allowed by policy", tool_name),
            });
        }

        // Check rate limits
        self.check_rate_limits(tool_name).await?;

        // Check session limits
        self.check_session_limits().await?;

        // Record the request
        self.record_request(tool_name).await;

        Ok(())
    }

    /// Check if a tool requires approval
    pub fn requires_approval(&self, tool_name: &str, category: Option<&str>) -> bool {
        self.config.approvals.requires_approval(tool_name, category)
    }

    /// Validate a file access request
    pub fn validate_file_access(
        &self,
        path: &Path,
        operation: FileOperation,
    ) -> Result<(), GuardRailError> {
        // Check if path is allowed
        if !self.config.files.is_allowed(path) {
            return Err(GuardRailError::PolicyViolation {
                category: "files".to_string(),
                details: format!("Access to '{}' is not allowed by policy", path.display()),
            });
        }

        // Check file size for read operations
        if operation == FileOperation::Read {
            if let Ok(metadata) = std::fs::metadata(path) {
                if metadata.len() > self.config.files.max_file_size as u64 {
                    return Err(GuardRailError::PolicyViolation {
                        category: "files".to_string(),
                        details: format!(
                            "File size {} exceeds maximum allowed size {}",
                            metadata.len(),
                            self.config.files.max_file_size
                        ),
                    });
                }
            }
        }

        // Check if write operation requires approval
        if operation == FileOperation::Write && self.config.approvals.require_for_file_write {
            // This is just a validation check - the approval requirement
            // is handled separately by the caller
        }

        Ok(())
    }

    /// Validate a network request
    pub fn validate_network_access(&self, url: &str) -> Result<(), GuardRailError> {
        // Check if URL is allowed
        if !self.config.network.is_url_allowed(url) {
            return Err(GuardRailError::PolicyViolation {
                category: "network".to_string(),
                details: format!("Access to '{}' is not allowed by policy", url),
            });
        }

        Ok(())
    }

    /// Check if network request requires approval
    pub fn network_requires_approval(&self, _url: &str) -> bool {
        self.config.approvals.require_for_network
    }

    /// Get configuration reference
    pub fn config(&self) -> &GuardRailsConfig {
        &self.config
    }

    /// Update configuration
    pub fn update_config(&mut self, config: GuardRailsConfig) -> Result<(), GuardRailError> {
        config.validate()?;
        self.config = config;
        info!("Guard rails configuration updated");
        Ok(())
    }

    /// Get session status
    pub async fn session_status(&self) -> SessionStatus {
        let elapsed = self.session_start.elapsed();
        let idle = self.last_activity.read().await.elapsed();

        SessionStatus {
            duration_secs: elapsed.as_secs(),
            idle_secs: idle.as_secs(),
            request_count: self.rate_limits.read().await.session_requests.len(),
            is_expired: self.is_session_expired().await,
        }
    }

    /// Check if session has expired
    async fn is_session_expired(&self) -> bool {
        let elapsed = self.session_start.elapsed().as_secs() / 60;
        let idle = self.last_activity.read().await.elapsed().as_secs() / 60;

        // Check max duration
        if self.config.session.max_duration_minutes > 0
            && elapsed >= self.config.session.max_duration_minutes
        {
            return true;
        }

        // Check idle timeout
        if self.config.session.idle_timeout_minutes > 0
            && idle >= self.config.session.idle_timeout_minutes
        {
            return true;
        }

        false
    }

    /// Check rate limits
    async fn check_rate_limits(&self, tool_name: &str) -> Result<(), GuardRailError> {
        let now = Instant::now();
        let one_minute = Duration::from_secs(60);

        let limits = self.rate_limits.read().await;

        // Check global rate limit
        let global_recent: Vec<_> = limits
            .global_requests
            .iter()
            .filter(|t| now.duration_from(**t) < one_minute)
            .collect();

        if global_recent.len() >= self.config.rate_limits.global_rpm as usize {
            return Err(GuardRailError::RateLimitExceeded {
                limit_type: "global".to_string(),
                retry_after_secs: 60,
            });
        }

        // Check per-tool rate limit
        if let Some(tool_requests) = limits.tool_requests.get(tool_name) {
            let tool_recent: Vec<_> = tool_requests
                .iter()
                .filter(|t| now.duration_from(**t) < one_minute)
                .collect();

            if tool_recent.len() >= self.config.rate_limits.per_tool_rpm as usize {
                return Err(GuardRailError::RateLimitExceeded {
                    limit_type: format!("tool:{}", tool_name),
                    retry_after_secs: 60,
                });
            }
        }

        // Check per-session rate limit
        let session_recent: Vec<_> = limits
            .session_requests
            .iter()
            .filter(|t| now.duration_from(**t) < one_minute)
            .collect();

        if session_recent.len() >= self.config.rate_limits.per_session_rpm as usize {
            return Err(GuardRailError::RateLimitExceeded {
                limit_type: "session".to_string(),
                retry_after_secs: 60,
            });
        }

        Ok(())
    }

    /// Check session limits
    async fn check_session_limits(&self) -> Result<(), GuardRailError> {
        if self.is_session_expired().await {
            return Err(GuardRailError::PolicyViolation {
                category: "session".to_string(),
                details: "Session has expired".to_string(),
            });
        }
        Ok(())
    }

    /// Record a request for rate limiting
    async fn record_request(&self, tool_name: &str) {
        let now = Instant::now();
        let mut limits = self.rate_limits.write().await;

        // Record global request
        limits.global_requests.push(now);

        // Record tool request
        limits
            .tool_requests
            .entry(tool_name.to_string())
            .or_default()
            .push(now);

        // Record session request
        limits.session_requests.push(now);

        // Update last activity
        *self.last_activity.write().await = now;

        // Clean up old requests (older than 2 minutes)
        let cutoff = now - Duration::from_secs(120);
        limits.global_requests.retain(|t| *t > cutoff);
        limits.session_requests.retain(|t| *t > cutoff);
        for requests in limits.tool_requests.values_mut() {
            requests.retain(|t| *t > cutoff);
        }
    }
}

/// File operation types
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FileOperation {
    /// Read operation
    Read,
    /// Write operation
    Write,
    /// Delete operation
    Delete,
}

/// Session status information
#[derive(Debug, Clone)]
pub struct SessionStatus {
    /// Session duration in seconds
    pub duration_secs: u64,
    /// Idle time in seconds
    pub idle_secs: u64,
    /// Total request count
    pub request_count: usize,
    /// Whether the session has expired
    pub is_expired: bool,
}

/// Trait for getting duration from an Instant
trait DurationFrom {
    fn duration_from(&self, earlier: Instant) -> Duration;
}

impl DurationFrom for Instant {
    fn duration_from(&self, earlier: Instant) -> Duration {
        self.saturating_duration_since(earlier)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validator_creation() {
        let config = GuardRailsConfig::default();
        let validator = GuardRailValidator::new(config);
        assert_eq!(validator.config().tools.mode, PolicyMode::AllowAll);
    }

    #[test]
    fn test_file_operation_validation() {
        let config = GuardRailsConfig::restrictive();
        let validator = GuardRailValidator::new(config);

        // Should block write_file tool
        assert!(!validator.config().tools.is_allowed("write_file"));

        // Should allow read_file
        assert!(validator.config().tools.is_allowed("read_file"));
    }

    #[test]
    fn test_approval_check() {
        let config = GuardRailsConfig::restrictive();
        let validator = GuardRailValidator::new(config);

        assert!(validator.requires_approval("write_file", Some("file_write")));
        assert!(!validator.requires_approval("read_file", None));
    }
}
