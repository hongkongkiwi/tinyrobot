//! Authentication rate limiting
//!
//! Provides rate limiting for authentication attempts to prevent brute-force attacks.

use parking_lot::RwLock;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;

/// Default max attempts before rate limiting kicks in
const DEFAULT_MAX_ATTEMPTS: u32 = 5;

/// Default window for rate limiting (15 minutes)
const DEFAULT_WINDOW_SECS: u64 = 15 * 60;

/// Default block duration (30 minutes)
const DEFAULT_BLOCK_DURATION_SECS: u64 = 30 * 60;

/// Errors that can occur during rate limiting
#[derive(Error, Debug, Clone)]
pub enum AuthRateLimitError {
    #[error("Rate limit exceeded, try again in {retry_after_secs} seconds")]
    RateLimited { retry_after_secs: u64 },
}

/// Configuration for auth rate limiting
#[derive(Debug, Clone)]
pub struct AuthRateLimitConfig {
    /// Whether rate limiting is enabled
    pub enabled: bool,
    /// Maximum attempts per IP within the window
    pub ip_max_attempts: u32,
    /// Time window for counting IP attempts
    pub ip_window: Duration,
    /// Maximum attempts per account within the window
    pub account_max_attempts: u32,
    /// Time window for counting account attempts
    pub account_window: Duration,
    /// How long to block after exceeding limit
    pub block_duration: Duration,
    /// Whether to exempt loopback addresses
    pub exempt_loopback: bool,
}

impl Default for AuthRateLimitConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            ip_max_attempts: DEFAULT_MAX_ATTEMPTS,
            ip_window: Duration::from_secs(DEFAULT_WINDOW_SECS),
            account_max_attempts: DEFAULT_MAX_ATTEMPTS,
            account_window: Duration::from_secs(DEFAULT_WINDOW_SECS * 2),
            block_duration: Duration::from_secs(DEFAULT_BLOCK_DURATION_SECS),
            exempt_loopback: true,
        }
    }
}

impl AuthRateLimitConfig {
    /// Create a builder for AuthRateLimitConfig
    pub fn builder() -> AuthRateLimitConfigBuilder {
        AuthRateLimitConfigBuilder::default()
    }
}

/// Builder for AuthRateLimitConfig
#[derive(Debug, Clone)]
pub struct AuthRateLimitConfigBuilder {
    enabled: bool,
    ip_max_attempts: u32,
    ip_window: Duration,
    account_max_attempts: u32,
    account_window: Duration,
    block_duration: Duration,
    exempt_loopback: bool,
}

impl Default for AuthRateLimitConfigBuilder {
    fn default() -> Self {
        Self {
            enabled: true,
            ip_max_attempts: DEFAULT_MAX_ATTEMPTS,
            ip_window: Duration::from_secs(DEFAULT_WINDOW_SECS),
            account_max_attempts: DEFAULT_MAX_ATTEMPTS,
            account_window: Duration::from_secs(DEFAULT_WINDOW_SECS * 2),
            block_duration: Duration::from_secs(DEFAULT_BLOCK_DURATION_SECS),
            exempt_loopback: true,
        }
    }
}

impl AuthRateLimitConfigBuilder {
    /// Set enabled state
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Set IP max attempts
    pub fn ip_max_attempts(mut self, max_attempts: u32) -> Self {
        self.ip_max_attempts = max_attempts;
        self
    }

    /// Set IP window
    pub fn ip_window(mut self, window: Duration) -> Self {
        self.ip_window = window;
        self
    }

    /// Set account max attempts
    pub fn account_max_attempts(mut self, max_attempts: u32) -> Self {
        self.account_max_attempts = max_attempts;
        self
    }

    /// Set account window
    pub fn account_window(mut self, window: Duration) -> Self {
        self.account_window = window;
        self
    }

    /// Set block duration
    pub fn block_duration(mut self, duration: Duration) -> Self {
        self.block_duration = duration;
        self
    }

    /// Set exempt loopback
    pub fn exempt_loopback(mut self, exempt: bool) -> Self {
        self.exempt_loopback = exempt;
        self
    }

    /// Build the config
    pub fn build(self) -> AuthRateLimitConfig {
        AuthRateLimitConfig {
            enabled: self.enabled,
            ip_max_attempts: self.ip_max_attempts,
            ip_window: self.ip_window,
            account_max_attempts: self.account_max_attempts,
            account_window: self.account_window,
            block_duration: self.block_duration,
            exempt_loopback: self.exempt_loopback,
        }
    }
}

/// Entry tracking failed attempts for a client
#[derive(Debug, Clone)]
struct RateLimitEntry {
    /// Number of failed attempts
    attempts: u32,
    /// First attempt timestamp
    first_attempt: Instant,
    /// When the client was blocked (if applicable)
    blocked_since: Option<Instant>,
}

impl RateLimitEntry {
    fn new() -> Self {
        Self {
            attempts: 1,
            first_attempt: Instant::now(),
            blocked_since: None,
        }
    }

    fn is_blocked(&self, block_duration: Duration) -> bool {
        if let Some(blocked_since) = self.blocked_since {
            blocked_since.elapsed() < block_duration
        } else {
            false
        }
    }

    fn time_until_unblocked(&self, block_duration: Duration) -> Duration {
        if let Some(blocked_since) = self.blocked_since {
            let elapsed = blocked_since.elapsed();
            if elapsed < block_duration {
                block_duration - elapsed
            } else {
                Duration::ZERO
            }
        } else {
            Duration::ZERO
        }
    }

    fn reset(&mut self) {
        self.attempts = 0;
        self.blocked_since = None;
    }
}

/// Rate limiter for authentication attempts
#[derive(Debug, Clone)]
pub struct AuthRateLimiter {
    config: AuthRateLimitConfig,
    /// Entries keyed by IP address
    ip_entries: Arc<RwLock<HashMap<IpAddr, RateLimitEntry>>>,
    /// Entries keyed by account ID
    account_entries: Arc<RwLock<HashMap<String, RateLimitEntry>>>,
}

impl AuthRateLimiter {
    /// Create a new rate limiter with the given configuration
    pub fn new(config: AuthRateLimitConfig) -> Self {
        Self {
            config,
            ip_entries: Arc::new(RwLock::new(HashMap::new())),
            account_entries: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Check if a client is rate limited
    pub fn check(&self, ip: IpAddr, account_id: Option<&str>) -> Result<(), AuthRateLimitError> {
        if !self.config.enabled {
            return Ok(());
        }

        // Check loopback exemption
        if self.config.exempt_loopback && ip.is_loopback() {
            return Ok(());
        }

        // Check IP-based rate limit
        {
            let ip_entries = self.ip_entries.read();
            if let Some(entry) = ip_entries.get(&ip) {
                if entry.is_blocked(self.config.block_duration) {
                    let retry_after = entry.time_until_unblocked(self.config.block_duration);
                    return Err(AuthRateLimitError::RateLimited {
                        retry_after_secs: retry_after.as_secs().max(1),
                    });
                }
            }
        }

        // Check account-based rate limit
        if let Some(account) = account_id {
            let account_entries = self.account_entries.read();
            if let Some(entry) = account_entries.get(account) {
                if entry.is_blocked(self.config.block_duration) {
                    let retry_after = entry.time_until_unblocked(self.config.block_duration);
                    return Err(AuthRateLimitError::RateLimited {
                        retry_after_secs: retry_after.as_secs().max(1),
                    });
                }
            }
        }

        Ok(())
    }

    /// Record a failed authentication attempt
    pub fn record_failure(&self, ip: IpAddr, account_id: Option<&str>) {
        if !self.config.enabled {
            return;
        }

        // Record IP-based failure
        {
            let mut ip_entries = self.ip_entries.write();
            let entry = ip_entries.entry(ip).or_insert_with(RateLimitEntry::new);

            // Reset if window has passed
            if entry.first_attempt.elapsed() > self.config.ip_window {
                entry.reset();
            }

            entry.attempts += 1;

            // Block if exceeded max attempts
            if entry.attempts >= self.config.ip_max_attempts && entry.blocked_since.is_none() {
                entry.blocked_since = Some(Instant::now());
                tracing::warn!(
                    ip = %ip,
                    attempts = entry.attempts,
                    "Auth rate limit triggered for IP"
                );
            }
        }

        // Record account-based failure
        if let Some(account) = account_id {
            let mut account_entries = self.account_entries.write();
            let entry = account_entries
                .entry(account.to_string())
                .or_insert_with(RateLimitEntry::new);

            // Reset if window has passed
            if entry.first_attempt.elapsed() > self.config.account_window {
                entry.reset();
            }

            entry.attempts += 1;

            // Block if exceeded max attempts
            if entry.attempts >= self.config.account_max_attempts && entry.blocked_since.is_none() {
                entry.blocked_since = Some(Instant::now());
                tracing::warn!(
                    account = %account,
                    attempts = entry.attempts,
                    "Auth rate limit triggered for account"
                );
            }
        }
    }

    /// Record a successful authentication (clears failures)
    pub fn record_success(&self, ip: IpAddr, account_id: Option<&str>) {
        let mut ip_entries = self.ip_entries.write();
        ip_entries.remove(&ip);

        if let Some(account) = account_id {
            let mut account_entries = self.account_entries.write();
            account_entries.remove(account);
        }
    }

    /// Generate response for rate limited requests
    pub fn make_response(&self) -> (u16, String) {
        let retry_after = self.config.block_duration.as_secs();
        (
            429,
            format!(
                r#"{{"error":"Rate limit exceeded","retry_after":{}}}"#,
                retry_after
            ),
        )
    }

    /// Clean up old entries (call periodically)
    pub fn cleanup(&self) {
        {
            let mut ip_entries = self.ip_entries.write();
            let window = self.config.ip_window;
            let block_duration = self.config.block_duration;

            ip_entries.retain(|_, entry| {
                let within_window = entry.first_attempt.elapsed() < window;
                let recently_blocked = entry
                    .blocked_since
                    .map(|t| t.elapsed() < block_duration * 2)
                    .unwrap_or(true);
                within_window || recently_blocked
            });
        }

        {
            let mut account_entries = self.account_entries.write();
            let window = self.config.account_window;
            let block_duration = self.config.block_duration;

            account_entries.retain(|_, entry| {
                let within_window = entry.first_attempt.elapsed() < window;
                let recently_blocked = entry
                    .blocked_since
                    .map(|t| t.elapsed() < block_duration * 2)
                    .unwrap_or(true);
                within_window || recently_blocked
            });
        }
    }
}

/// Generate HTTP response for rate limited auth requests
pub fn auth_rate_limit_response(error: &AuthRateLimitError) -> axum::response::Response {
    use axum::response::IntoResponse;
    let retry_after_secs = match error {
        AuthRateLimitError::RateLimited { retry_after_secs } => *retry_after_secs,
    };

    let body = axum::body::Body::from(format!(
        r#"{{"error":"Too many authentication attempts","retry_after":{}}}"#,
        retry_after_secs
    ));

    axum::response::Response::builder()
        .status(429)
        .header("Content-Type", "application/json")
        .header("Retry-After", retry_after_secs.to_string())
        .body(body)
        .unwrap_or_else(|_| {
            axum::response::Response::new(axum::body::Body::from(
                r#"{"error":"Too many authentication attempts"}"#,
            ))
        })
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread::sleep;

    #[test]
    fn test_rate_limiter_allows_initial_attempts() {
        let config = AuthRateLimitConfig {
            enabled: true,
            ip_max_attempts: 5,
            ip_window: Duration::from_secs(60),
            account_max_attempts: 5,
            account_window: Duration::from_secs(60),
            block_duration: Duration::from_secs(30),
            exempt_loopback: false,
        };
        let limiter = AuthRateLimiter::new(config);
        let ip = IpAddr::from([192, 168, 1, 1]);

        // First few attempts should be allowed
        for _ in 0..4 {
            assert!(limiter.check(ip, None).is_ok());
            limiter.record_failure(ip, None);
        }
    }

    #[test]
    fn test_rate_limiter_blocks_after_max_attempts() {
        let config = AuthRateLimitConfig {
            enabled: true,
            ip_max_attempts: 3,
            ip_window: Duration::from_secs(60),
            account_max_attempts: 3,
            account_window: Duration::from_secs(60),
            block_duration: Duration::from_secs(1), // Short for testing
            exempt_loopback: false,
        };
        let limiter = AuthRateLimiter::new(config);
        let ip = IpAddr::from([192, 168, 1, 1]);

        // Record max attempts
        for _ in 0..3 {
            limiter.record_failure(ip, None);
        }

        // Next attempt should be blocked
        assert!(limiter.check(ip, None).is_err());
    }

    #[test]
    fn test_rate_limiter_resets_after_success() {
        let config = AuthRateLimitConfig {
            enabled: true,
            ip_max_attempts: 3,
            ip_window: Duration::from_secs(60),
            account_max_attempts: 3,
            account_window: Duration::from_secs(60),
            block_duration: Duration::from_secs(30),
            exempt_loopback: false,
        };
        let limiter = AuthRateLimiter::new(config);
        let ip = IpAddr::from([192, 168, 1, 1]);

        // Record some failures
        for _ in 0..2 {
            limiter.record_failure(ip, None);
        }

        // Success should reset
        limiter.record_success(ip, None);

        // Should be allowed again
        assert!(limiter.check(ip, None).is_ok());
    }

    #[test]
    fn test_rate_limiter_key_includes_account() {
        let config = AuthRateLimitConfig::default();
        let limiter = AuthRateLimiter::new(config);
        let ip = IpAddr::from([192, 168, 1, 1]);

        // Failures for different accounts should be separate
        limiter.record_failure(ip, Some("user1"));
        limiter.record_failure(ip, Some("user1"));
        limiter.record_failure(ip, Some("user2"));

        // user1 has 2 failures, user2 has 1
        assert!(limiter.check(ip, Some("user2")).is_ok());
    }

    #[test]
    fn test_make_response() {
        let config = AuthRateLimitConfig::default();
        let limiter = AuthRateLimiter::new(config);

        let (status, body) = limiter.make_response();
        assert_eq!(status, 429);
        assert!(body.contains("Rate limit exceeded"));
    }

    #[test]
    fn test_loopback_exemption() {
        let config = AuthRateLimitConfig {
            enabled: true,
            ip_max_attempts: 1,
            ip_window: Duration::from_secs(60),
            account_max_attempts: 1,
            account_window: Duration::from_secs(60),
            block_duration: Duration::from_secs(30),
            exempt_loopback: true,
        };
        let limiter = AuthRateLimiter::new(config);
        let ip = IpAddr::from([127, 0, 0, 1]);

        // Should not be rate limited even after many failures
        for _ in 0..100 {
            limiter.record_failure(ip, None);
        }

        assert!(limiter.check(ip, None).is_ok());
    }

    #[test]
    fn test_disabled_rate_limiter() {
        let config = AuthRateLimitConfig {
            enabled: false,
            ip_max_attempts: 1,
            ip_window: Duration::from_secs(60),
            account_max_attempts: 1,
            account_window: Duration::from_secs(60),
            block_duration: Duration::from_secs(30),
            exempt_loopback: false,
        };
        let limiter = AuthRateLimiter::new(config);
        let ip = IpAddr::from([192, 168, 1, 1]);

        // Should not be rate limited even after many failures
        for _ in 0..100 {
            limiter.record_failure(ip, None);
        }

        assert!(limiter.check(ip, None).is_ok());
    }
}
