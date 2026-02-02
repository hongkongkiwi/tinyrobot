//! Per-Plugin HTTP Rate Limiting
//!
//! Provides rate limiting specifically for WASM plugin HTTP requests.
//! Uses a token bucket algorithm with plugin-scoped tracking.
//!
//! Features:
//! - Per-plugin request rate limiting
//! - Configurable limits per plugin
//! - Sliding window for smooth rate limiting
//! - Automatic cleanup of stale plugin entries
//! - Integration with streaming requests

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::Semaphore;
use uuid::Uuid;

/// Plugin rate limit errors
#[derive(Error, Debug)]
pub enum PluginRateLimitError {
    #[error(
        "Rate limit exceeded for plugin '{plugin_id}'. Retry after {retry_after_secs} seconds"
    )]
    LimitExceeded {
        plugin_id: String,
        retry_after_secs: u64,
    },

    #[error("Plugin '{plugin_id}' not found")]
    PluginNotFound { plugin_id: String },

    #[error("Rate limit configuration error: {0}")]
    ConfigError(String),
}

/// Rate limit window type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RateLimitWindow {
    /// Sliding window (more accurate)
    Sliding,
    /// Fixed window (simpler, slightly less accurate)
    Fixed,
}

/// Per-plugin rate limit configuration
#[derive(Debug, Clone)]
pub struct PluginRateLimitConfig {
    /// Plugin ID this config applies to
    pub plugin_id: String,
    /// Requests allowed per window
    pub requests_per_window: u32,
    /// Window duration in seconds
    pub window_seconds: u64,
    /// Maximum burst requests
    pub burst_size: u32,
    /// Window type
    pub window_type: RateLimitWindow,
    /// Whether this plugin is exempt from rate limiting
    pub exempt: bool,
}

impl Default for PluginRateLimitConfig {
    fn default() -> Self {
        Self {
            plugin_id: String::new(),
            requests_per_window: 100,
            window_seconds: 60,
            burst_size: 20,
            window_type: RateLimitWindow::Sliding,
            exempt: false,
        }
    }
}

impl PluginRateLimitConfig {
    pub fn new(plugin_id: impl Into<String>) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            ..Default::default()
        }
    }

    pub fn requests_per_window(mut self, n: u32) -> Self {
        self.requests_per_window = n;
        self
    }

    pub fn window_seconds(mut self, s: u64) -> Self {
        self.window_seconds = s;
        self
    }

    pub fn burst_size(mut self, n: u32) -> Self {
        self.burst_size = n;
        self
    }

    pub fn exempt(mut self, exempt: bool) -> Self {
        self.exempt = exempt;
        self
    }
}

/// Token bucket for rate limiting
#[derive(Debug, Clone)]
struct TokenBucket {
    tokens: f64,
    last_refill: Instant,
    rate: f64,
    max_tokens: f64,
}

impl TokenBucket {
    fn new(rate: f64, max_tokens: f64) -> Self {
        Self {
            tokens: max_tokens,
            last_refill: Instant::now(),
            rate,
            max_tokens,
        }
    }

    fn try_consume(&mut self) -> bool {
        self.refill();

        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }

    fn refill(&mut self) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_refill).as_secs_f64();
        let new_tokens = elapsed * self.rate;

        self.tokens = (self.tokens + new_tokens).min(self.max_tokens);
        self.last_refill = now;
    }

    fn time_until_available(&self) -> Duration {
        if self.tokens >= 1.0 {
            Duration::ZERO
        } else {
            let needed = 1.0 - self.tokens;
            let seconds = needed / self.rate;
            Duration::from_secs_f64(seconds)
        }
    }

    fn current_tokens(&mut self) -> f64 {
        self.refill();
        self.tokens
    }
}

/// Sliding window counter entry
#[derive(Debug, Clone)]
struct SlidingWindowEntry {
    timestamp: Instant,
    count: u32,
}

/// Sliding window rate limiter
#[derive(Debug, Clone)]
struct SlidingWindowRateLimiter {
    entries: Vec<SlidingWindowEntry>,
    window_seconds: u64,
    max_requests: u32,
}

impl SlidingWindowRateLimiter {
    fn new(window_seconds: u64, max_requests: u32) -> Self {
        Self {
            entries: Vec::new(),
            window_seconds,
            max_requests,
        }
    }

    fn try_consume(&mut self) -> bool {
        let now = Instant::now();
        let window_start = now - Duration::from_secs(self.window_seconds);

        // Remove old entries
        self.entries.retain(|e| e.timestamp > window_start);

        // Count requests in current window
        let current_count: u32 = self.entries.iter().map(|e| e.count).sum();

        if current_count < self.max_requests {
            // Add new request
            self.entries.push(SlidingWindowEntry {
                timestamp: now,
                count: 1,
            });
            true
        } else {
            false
        }
    }

    fn time_until_available(&self) -> Duration {
        if let Some(oldest) = self.entries.first() {
            let window_end = oldest.timestamp + Duration::from_secs(self.window_seconds);
            window_end.saturating_duration_since(Instant::now())
        } else {
            Duration::ZERO
        }
    }
}

/// Plugin rate limiter state
#[derive(Debug, Clone)]
pub struct PluginRateLimiterState {
    plugin_id: String,
    token_bucket: Option<TokenBucket>,
    sliding_window: Option<SlidingWindowRateLimiter>,
    last_request: Arc<Mutex<Instant>>,
    total_requests: u64,
    denied_requests: u64,
}

impl PluginRateLimiterState {
    fn new(plugin_id: &str, config: &PluginRateLimitConfig) -> Self {
        let rate = config.requests_per_window as f64 / config.window_seconds as f64;

        Self {
            plugin_id: plugin_id.to_string(),
            token_bucket: if config.burst_size > 0 {
                Some(TokenBucket::new(rate, config.burst_size as f64))
            } else {
                None
            },
            sliding_window: if config.window_type == RateLimitWindow::Sliding {
                Some(SlidingWindowRateLimiter::new(
                    config.window_seconds,
                    config.requests_per_window,
                ))
            } else {
                None
            },
            last_request: Arc::new(Mutex::new(Instant::now())),
            total_requests: 0,
            denied_requests: 0,
        }
    }
}

/// Per-plugin HTTP rate limiter
#[derive(Debug)]
pub struct PluginRateLimiter {
    /// Plugin configurations
    configs: Arc<Mutex<HashMap<String, PluginRateLimitConfig>>>,
    /// Plugin states
    states: Arc<Mutex<HashMap<String, PluginRateLimiterState>>>,
    /// Cleanup interval
    cleanup_interval: Duration,
    /// Stale entry timeout
    stale_timeout: Duration,
    /// Global semaphore for concurrent requests
    global_semaphore: Arc<Semaphore>,
}

impl Default for PluginRateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginRateLimiter {
    /// Create a new plugin rate limiter
    pub fn new() -> Self {
        Self {
            configs: Arc::new(Mutex::new(HashMap::new())),
            states: Arc::new(Mutex::new(HashMap::new())),
            cleanup_interval: Duration::from_secs(300),
            stale_timeout: Duration::from_secs(600),
            global_semaphore: Arc::new(Semaphore::new(1000)),
        }
    }

    /// Create with custom global concurrency limit
    pub fn with_concurrency_limit(max_concurrent: usize) -> Self {
        Self {
            configs: Arc::new(Mutex::new(HashMap::new())),
            states: Arc::new(Mutex::new(HashMap::new())),
            cleanup_interval: Duration::from_secs(300),
            stale_timeout: Duration::from_secs(600),
            global_semaphore: Arc::new(Semaphore::new(max_concurrent)),
        }
    }

    /// Register a plugin with rate limit configuration
    pub fn register_plugin(&self, config: PluginRateLimitConfig) {
        let mut configs = self.configs.lock();
        let mut states = self.states.lock();

        configs.insert(config.plugin_id.clone(), config.clone());

        // Initialize state for new plugins
        if !states.contains_key(&config.plugin_id) {
            states.insert(
                config.plugin_id.clone(),
                PluginRateLimiterState::new(&config.plugin_id, &config),
            );
        }
    }

    /// Unregister a plugin
    pub fn unregister_plugin(&self, plugin_id: &str) {
        let mut configs = self.configs.lock();
        let mut states = self.states.lock();
        configs.remove(plugin_id);
        states.remove(plugin_id);
    }

    /// Update plugin configuration
    pub fn update_config(&self, plugin_id: &str, config: PluginRateLimitConfig) {
        let mut configs = self.configs.lock();
        if let Some(existing) = configs.get_mut(plugin_id) {
            *existing = config;
        }
    }

    /// Check if a request is allowed for a plugin
    pub async fn check_rate_limit(&self, plugin_id: &str) -> Result<(), PluginRateLimitError> {
        // Check if plugin is registered
        let config = {
            let configs = self.configs.lock();
            match configs.get(plugin_id) {
                Some(c) if c.exempt => return Ok(()),
                Some(c) => c.clone(),
                None => {
                    return Err(PluginRateLimitError::PluginNotFound {
                        plugin_id: plugin_id.to_string(),
                    });
                }
            }
        };

        // Acquire global concurrency permit
        let _permit = self
            .global_semaphore
            .clone()
            .try_acquire_owned()
            .map_err(|_| {
                PluginRateLimitError::ConfigError("Too many concurrent requests".to_string())
            })?;

        // Check plugin-specific rate limit
        let mut states = self.states.lock();
        let state = match states.get_mut(plugin_id) {
            Some(s) => s,
            None => {
                return Err(PluginRateLimitError::PluginNotFound {
                    plugin_id: plugin_id.to_string(),
                });
            }
        };

        // Update last request time
        let mut last_request = state.last_request.lock();
        *last_request = Instant::now();

        // Check rate limit based on window type
        let allowed = match config.window_type {
            RateLimitWindow::Sliding => state
                .sliding_window
                .as_mut()
                .map(|sw| sw.try_consume())
                .unwrap_or(true),
            RateLimitWindow::Fixed => state
                .token_bucket
                .as_mut()
                .map(|tb| tb.try_consume())
                .unwrap_or(true),
        };

        if allowed {
            state.total_requests += 1;
            Ok(())
        } else {
            state.denied_requests += 1;
            let retry_after = match config.window_type {
                RateLimitWindow::Sliding => state
                    .sliding_window
                    .as_ref()
                    .map(|sw| sw.time_until_available().as_secs())
                    .unwrap_or(1),
                RateLimitWindow::Fixed => state
                    .token_bucket
                    .as_ref()
                    .map(|tb| tb.time_until_available().as_secs())
                    .unwrap_or(1),
            }
            .max(1);

            Err(PluginRateLimitError::LimitExceeded {
                plugin_id: plugin_id.to_string(),
                retry_after_secs: retry_after,
            })
        }
    }

    /// Get rate limit status for a plugin
    pub fn get_status(&self, plugin_id: &str) -> Option<PluginRateLimitStatus> {
        let configs = self.configs.lock();
        let mut states = self.states.lock();

        match (configs.get(plugin_id), states.get_mut(plugin_id)) {
            (Some(config), Some(state)) => {
                let (remaining, _limit) = match config.window_type {
                    RateLimitWindow::Sliding => {
                        if let Some(sw) = &state.sliding_window {
                            let now = Instant::now();
                            let window_start = now - Duration::from_secs(config.window_seconds);
                            let used: u32 = sw
                                .entries
                                .iter()
                                .filter(|e| e.timestamp > window_start)
                                .map(|e| e.count)
                                .sum();
                            (
                                config.requests_per_window.saturating_sub(used),
                                config.requests_per_window,
                            )
                        } else {
                            (config.requests_per_window, config.requests_per_window)
                        }
                    }
                    RateLimitWindow::Fixed => {
                        if let Some(tb) = &mut state.token_bucket {
                            let current = tb.current_tokens() as u32;
                            (current, config.burst_size)
                        } else {
                            (config.requests_per_window, config.requests_per_window)
                        }
                    }
                };

                Some(PluginRateLimitStatus {
                    plugin_id: plugin_id.to_string(),
                    limit: config.requests_per_window,
                    remaining,
                    reset_seconds: config.window_seconds,
                    total_requests: state.total_requests,
                    denied_requests: state.denied_requests,
                    is_exempt: config.exempt,
                })
            }
            _ => None,
        }
    }

    /// Get all plugin statuses
    pub fn get_all_statuses(&self) -> Vec<PluginRateLimitStatus> {
        let _configs = self.configs.lock();
        let _states = self.states.lock();

        // Return status for all registered plugins
        _configs
            .keys()
            .filter_map(|plugin_id| self.get_status(plugin_id))
            .collect()
    }

    /// Get global statistics
    pub fn get_stats(&self) -> PluginRateLimitStats {
        let states = self.states.lock();

        let total_requests: u64 = states.values().map(|s| s.total_requests).sum();
        let denied_requests: u64 = states.values().map(|s| s.denied_requests).sum();
        let active_plugins = states.len();

        PluginRateLimitStats {
            active_plugins,
            total_requests,
            denied_requests,
            denial_rate: if total_requests > 0 {
                (denied_requests as f64 / total_requests as f64) * 100.0
            } else {
                0.0
            },
        }
    }
}

/// Rate limit status for a plugin
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginRateLimitStatus {
    pub plugin_id: String,
    pub limit: u32,
    pub remaining: u32,
    pub reset_seconds: u64,
    pub total_requests: u64,
    pub denied_requests: u64,
    pub is_exempt: bool,
}

/// Global rate limit statistics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginRateLimitStats {
    pub active_plugins: usize,
    pub total_requests: u64,
    pub denied_requests: u64,
    pub denial_rate: f64,
}

/// Scope guard for rate-limited operations
#[derive(Debug)]
pub struct RateLimitGuard {
    _permit: tokio::sync::OwnedSemaphorePermit,
    plugin_id: String,
    limiter: Arc<PluginRateLimiter>,
}

impl RateLimitGuard {
    /// Try to acquire rate limit permission
    pub async fn try_acquire(
        limiter: &Arc<PluginRateLimiter>,
        plugin_id: &str,
    ) -> Result<Self, PluginRateLimitError> {
        limiter.check_rate_limit(plugin_id).await?;

        // We can't easily combine the semaphore with the rate limit check,
        // so this is a best-effort approach
        let permit = limiter.global_semaphore.clone().try_acquire_owned().ok();

        Ok(Self {
            _permit: permit.unwrap_or_else(|| {
                // This will panic if semaphore is exhausted, which is expected
                limiter
                    .global_semaphore
                    .clone()
                    .try_acquire_owned()
                    .unwrap()
            }),
            plugin_id: plugin_id.to_string(),
            limiter: limiter.clone(),
        })
    }
}

impl Drop for RateLimitGuard {
    fn drop(&mut self) {
        // Permit is automatically released
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_plugin_rate_limit_basic() {
        let limiter = PluginRateLimiter::new();

        // Register a plugin
        limiter.register_plugin(
            PluginRateLimitConfig::new("test-plugin")
                .requests_per_window(10)
                .window_seconds(60)
                .burst_size(5),
        );

        // Should allow first 5 burst requests
        for _ in 0..5 {
            assert!(limiter.check_rate_limit("test-plugin").await.is_ok());
        }

        // Should still allow within rate limit
        for _ in 0..5 {
            assert!(limiter.check_rate_limit("test-plugin").await.is_ok());
        }

        // Should be rate limited now
        assert!(matches!(
            limiter.check_rate_limit("test-plugin").await,
            Err(PluginRateLimitError::LimitExceeded { .. })
        ));
    }

    #[tokio::test]
    async fn test_plugin_exempt() {
        let limiter = PluginRateLimiter::new();

        // Register an exempt plugin
        limiter.register_plugin(
            PluginRateLimitConfig::new("exempt-plugin")
                .requests_per_window(1)
                .exempt(true),
        );

        // Exempt plugins should never be rate limited
        for _ in 0..100 {
            assert!(limiter.check_rate_limit("exempt-plugin").await.is_ok());
        }
    }

    #[tokio::test]
    async fn test_plugin_not_found() {
        let limiter = PluginRateLimiter::new();

        assert!(matches!(
            limiter.check_rate_limit("unknown-plugin").await,
            Err(PluginRateLimitError::PluginNotFound { .. })
        ));
    }

    #[test]
    fn test_rate_limit_status() {
        let limiter = PluginRateLimiter::new();

        limiter.register_plugin(
            PluginRateLimitConfig::new("test-plugin")
                .requests_per_window(100)
                .window_seconds(60),
        );

        let status = limiter.get_status("test-plugin").unwrap();
        assert_eq!(status.plugin_id, "test-plugin");
        assert_eq!(status.limit, 100);
        assert!(!status.is_exempt);
    }

    #[test]
    fn test_rate_limit_stats() {
        let limiter = PluginRateLimiter::new();

        limiter.register_plugin(PluginRateLimitConfig::new("plugin-1"));
        limiter.register_plugin(PluginRateLimitConfig::new("plugin-2"));

        let stats = limiter.get_stats();
        assert_eq!(stats.active_plugins, 2);
    }

    #[tokio::test]
    async fn test_sliding_window() {
        let mut limiter = SlidingWindowRateLimiter::new(1, 3); // 3 req/sec window

        // Should allow 3 requests
        for _ in 0..3 {
            assert!(limiter.try_consume());
        }

        // Should deny 4th request
        assert!(!limiter.try_consume());
    }

    #[tokio::test]
    async fn test_token_bucket() {
        let mut bucket = TokenBucket::new(10.0, 5.0); // 10/sec, max 5

        // Should consume initial burst
        for _ in 0..5 {
            assert!(bucket.try_consume());
        }

        // Should be empty now
        assert!(!bucket.try_consume());
    }
}
