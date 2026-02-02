//! Provider health tracking for LLM failover.
//!
//! Tracks the health status of each LLM provider, including success/failure rates,
//! latency metrics, and automatic degradation/recovery detection.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use tracing;

/// The health status of a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthStatus {
    /// Provider is healthy and responding normally.
    Healthy,
    /// Provider has some failures but is still usable.
    Degraded,
    /// Provider has too many failures and is temporarily skipped.
    Unhealthy,
    /// Provider is manually disabled.
    Disabled,
}

impl Default for HealthStatus {
    fn default() -> Self {
        HealthStatus::Healthy
    }
}

impl std::fmt::Display for HealthStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HealthStatus::Healthy => write!(f, "healthy"),
            HealthStatus::Degraded => write!(f, "degraded"),
            HealthStatus::Unhealthy => write!(f, "unhealthy"),
            HealthStatus::Disabled => write!(f, "disabled"),
        }
    }
}

/// Health metrics for a single provider.
#[derive(Debug, Clone, Default)]
pub struct ProviderHealth {
    /// Provider identifier (e.g., "anthropic", "openai").
    pub provider: String,
    /// Current health status.
    pub status: HealthStatus,
    /// Timestamp of last successful request.
    pub last_success: Option<Instant>,
    /// Timestamp of last failed request.
    pub last_failure: Option<Instant>,
    /// Total number of failures recorded.
    pub failure_count: u64,
    /// Total number of successes recorded.
    pub success_count: u64,
    /// Average latency in milliseconds (exponentially weighted moving average).
    pub avg_latency_ms: u64,
    /// Number of consecutive failures.
    pub consecutive_failures: u32,
    /// Number of consecutive successes.
    pub consecutive_successes: u32,
    /// When the provider was marked unhealthy (for recovery timeout).
    pub marked_unhealthy_at: Option<Instant>,
}

/// Configuration for health monitoring.
#[derive(Debug, Clone)]
pub struct HealthMonitorConfig {
    /// Number of consecutive failures before marking unhealthy.
    pub failure_threshold: u32,
    /// Number of consecutive successes to recover from degraded.
    pub recovery_threshold: u32,
    /// Duration to wait before retrying an unhealthy provider.
    pub recovery_interval: Duration,
    /// Latency threshold in ms for marking degraded (0 = disabled).
    pub latency_threshold_ms: u64,
    /// Window for calculating failure rate.
    pub failure_rate_window: Duration,
    /// Failure rate threshold (0.0-1.0) for marking degraded.
    pub failure_rate_threshold: f64,
}

impl Default for HealthMonitorConfig {
    fn default() -> Self {
        Self {
            failure_threshold: 3,
            recovery_threshold: 2,
            recovery_interval: Duration::from_secs(300), // 5 minutes
            latency_threshold_ms: 30000,                  // 30 seconds
            failure_rate_window: Duration::from_secs(300), // 5 minutes
            failure_rate_threshold: 0.5,                  // 50%
        }
    }
}

/// Thread-safe provider health monitor.
pub struct ProviderHealthMonitor {
    /// Health state per provider.
    health: RwLock<HashMap<String, ProviderHealth>>,
    /// Configuration for health decisions.
    config: HealthMonitorConfig,
}

impl ProviderHealthMonitor {
    /// Create a new health monitor with default configuration.
    pub fn new() -> Self {
        Self::with_config(HealthMonitorConfig::default())
    }

    /// Create a new health monitor with custom configuration.
    pub fn with_config(config: HealthMonitorConfig) -> Self {
        Self {
            health: RwLock::new(HashMap::new()),
            config,
        }
    }

    /// Get a clone of the current configuration.
    pub fn config(&self) -> HealthMonitorConfig {
        self.config.clone()
    }

    /// Record a successful request to a provider.
    pub fn record_success(&self, provider: &str, latency_ms: u64) {
        let mut health = self.health.write();
        let entry = health.entry(provider.to_string()).or_insert_with(|| {
            ProviderHealth {
                provider: provider.to_string(),
                ..Default::default()
            }
        });

        let now = Instant::now();
        entry.last_success = Some(now);
        entry.success_count += 1;
        entry.consecutive_successes += 1;
        entry.consecutive_failures = 0;

        // Update exponential moving average for latency
        if entry.avg_latency_ms == 0 {
            entry.avg_latency_ms = latency_ms;
        } else {
            // EMA with alpha = 0.3
            entry.avg_latency_ms =
                ((entry.avg_latency_ms as f64 * 0.7) + (latency_ms as f64 * 0.3)) as u64;
        }

        // Check if we should recover from degraded/unhealthy
        let old_status = entry.status;
        match entry.status {
            HealthStatus::Degraded => {
                if entry.consecutive_successes >= self.config.recovery_threshold {
                    entry.status = HealthStatus::Healthy;
                    tracing::info!(
                        provider = %provider,
                        "Provider recovered from degraded to healthy"
                    );
                }
            }
            HealthStatus::Unhealthy => {
                // Can only recover from unhealthy after recovery_interval
                if let Some(marked_at) = entry.marked_unhealthy_at {
                    if now.duration_since(marked_at) >= self.config.recovery_interval {
                        entry.status = HealthStatus::Degraded;
                        entry.marked_unhealthy_at = None;
                        entry.consecutive_successes = 1;
                        tracing::info!(
                            provider = %provider,
                            "Provider recovered from unhealthy to degraded"
                        );
                    }
                }
            }
            _ => {}
        }

        if old_status != entry.status {
            tracing::debug!(
                provider = %provider,
                old_status = %old_status,
                new_status = %entry.status,
                "Provider health status changed"
            );
        }
    }

    /// Record a failed request to a provider.
    pub fn record_failure(&self, provider: &str, error: &str) {
        let mut health = self.health.write();
        let entry = health.entry(provider.to_string()).or_insert_with(|| {
            ProviderHealth {
                provider: provider.to_string(),
                ..Default::default()
            }
        });

        let now = Instant::now();
        entry.last_failure = Some(now);
        entry.failure_count += 1;
        entry.consecutive_failures += 1;
        entry.consecutive_successes = 0;

        let old_status = entry.status;

        // Update status based on consecutive failures
        match entry.status {
            HealthStatus::Healthy => {
                if entry.consecutive_failures >= self.config.failure_threshold {
                    entry.status = HealthStatus::Unhealthy;
                    entry.marked_unhealthy_at = Some(now);
                    tracing::warn!(
                        provider = %provider,
                        consecutive_failures = entry.consecutive_failures,
                        error = %error,
                        "Provider marked unhealthy due to consecutive failures"
                    );
                } else if entry.consecutive_failures > 1 {
                    // At least 2 failures but not enough for unhealthy
                    entry.status = HealthStatus::Degraded;
                    tracing::warn!(
                        provider = %provider,
                        consecutive_failures = entry.consecutive_failures,
                        error = %error,
                        "Provider marked degraded"
                    );
                }
            }
            HealthStatus::Degraded => {
                if entry.consecutive_failures >= self.config.failure_threshold {
                    entry.status = HealthStatus::Unhealthy;
                    entry.marked_unhealthy_at = Some(now);
                    tracing::warn!(
                        provider = %provider,
                        consecutive_failures = entry.consecutive_failures,
                        error = %error,
                        "Provider marked unhealthy from degraded"
                    );
                }
            }
            _ => {}
        }

        if old_status != entry.status {
            tracing::debug!(
                provider = %provider,
                old_status = %old_status,
                new_status = %entry.status,
                "Provider health status changed"
            );
        }
    }

    /// Get health status for a specific provider.
    pub fn get_health(&self, provider: &str) -> Option<ProviderHealth> {
        let health = self.health.read();
        health.get(provider).cloned()
    }

    /// Check if a provider is healthy (can be used for requests).
    pub fn is_healthy(&self, provider: &str) -> bool {
        let health = self.health.read();
        match health.get(provider) {
            Some(entry) => {
                matches!(entry.status, HealthStatus::Healthy | HealthStatus::Degraded)
            }
            None => {
                // Unknown provider is considered healthy
                true
            }
        }
    }

    /// Check if a provider is available for immediate use (not unhealthy/disabled).
    pub fn is_available(&self, provider: &str) -> bool {
        let health = self.health.read();
        match health.get(provider) {
            Some(entry) => {
                // Check if unhealthy but recovery interval has passed
                if entry.status == HealthStatus::Unhealthy {
                    if let Some(marked_at) = entry.marked_unhealthy_at {
                        if Instant::now().duration_since(marked_at) >= self.config.recovery_interval {
                            return true; // Allow retry
                        }
                    }
                    false
                } else {
                    !matches!(entry.status, HealthStatus::Disabled)
                }
            }
            None => true,
        }
    }

    /// Get list of healthy provider names.
    pub fn get_healthy_providers(&self) -> Vec<String> {
        let health = self.health.read();
        health
            .values()
            .filter(|h| matches!(h.status, HealthStatus::Healthy | HealthStatus::Degraded))
            .map(|h| h.provider.clone())
            .collect()
    }

    /// Get list of all tracked provider names.
    pub fn get_all_providers(&self) -> Vec<String> {
        let health = self.health.read();
        health.keys().cloned().collect()
    }

    /// Get a snapshot of all health data.
    pub fn get_all_health(&self) -> Vec<ProviderHealth> {
        let health = self.health.read();
        health.values().cloned().collect()
    }

    /// Manually set a provider's status (for admin operations).
    pub fn set_status(&self, provider: &str, status: HealthStatus) {
        let mut health = self.health.write();
        let entry = health.entry(provider.to_string()).or_insert_with(|| {
            ProviderHealth {
                provider: provider.to_string(),
                ..Default::default()
            }
        });

        let old_status = entry.status;
        entry.status = status;

        if status == HealthStatus::Unhealthy {
            entry.marked_unhealthy_at = Some(Instant::now());
        } else {
            entry.marked_unhealthy_at = None;
        }

        tracing::info!(
            provider = %provider,
            old_status = %old_status,
            new_status = %status,
            "Provider status manually changed"
        );
    }

    /// Reset health data for a provider.
    pub fn reset(&self, provider: &str) {
        let mut health = self.health.write();
        health.remove(provider);
        tracing::info!(provider = %provider, "Provider health data reset");
    }

    /// Reset all health data.
    pub fn reset_all(&self) {
        let mut health = self.health.write();
        health.clear();
        tracing::info!("All provider health data reset");
    }
}

impl Default for ProviderHealthMonitor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_record_success() {
        let monitor = ProviderHealthMonitor::new();

        monitor.record_success("anthropic", 100);
        let health = monitor.get_health("anthropic").unwrap();

        assert_eq!(health.success_count, 1);
        assert_eq!(health.consecutive_successes, 1);
        assert_eq!(health.avg_latency_ms, 100);
        assert_eq!(health.status, HealthStatus::Healthy);
    }

    #[test]
    fn test_record_failure() {
        let monitor = ProviderHealthMonitor::new();

        // One failure shouldn't change status
        monitor.record_failure("anthropic", "timeout");
        let health = monitor.get_health("anthropic").unwrap();
        assert_eq!(health.status, HealthStatus::Healthy);
        assert_eq!(health.consecutive_failures, 1);

        // Multiple failures should mark degraded
        monitor.record_failure("anthropic", "timeout");
        let health = monitor.get_health("anthropic").unwrap();
        assert_eq!(health.status, HealthStatus::Degraded);
        assert_eq!(health.consecutive_failures, 2);
    }

    #[test]
    fn test_mark_unhealthy() {
        let config = HealthMonitorConfig {
            failure_threshold: 3,
            ..Default::default()
        };
        let monitor = ProviderHealthMonitor::with_config(config);

        // Three failures should mark unhealthy
        monitor.record_failure("anthropic", "error 1");
        monitor.record_failure("anthropic", "error 2");
        monitor.record_failure("anthropic", "error 3");

        let health = monitor.get_health("anthropic").unwrap();
        assert_eq!(health.status, HealthStatus::Unhealthy);
        assert!(health.marked_unhealthy_at.is_some());
    }

    #[test]
    fn test_recovery_from_degraded() {
        let config = HealthMonitorConfig {
            failure_threshold: 2,
            recovery_threshold: 2,
            ..Default::default()
        };
        let monitor = ProviderHealthMonitor::with_config(config);

        // Make degraded
        monitor.record_failure("anthropic", "error");
        monitor.record_failure("anthropic", "error");
        assert_eq!(monitor.get_health("anthropic").unwrap().status, HealthStatus::Degraded);

        // Recover
        monitor.record_success("anthropic", 100);
        monitor.record_success("anthropic", 100);

        assert_eq!(monitor.get_health("anthropic").unwrap().status, HealthStatus::Healthy);
    }

    #[test]
    fn test_is_healthy() {
        let monitor = ProviderHealthMonitor::new();

        assert!(monitor.is_healthy("unknown")); // Unknown is healthy

        monitor.record_failure("anthropic", "error");
        assert!(monitor.is_healthy("anthropic")); // Still healthy after 1 failure

        monitor.record_failure("anthropic", "error");
        assert!(monitor.is_healthy("anthropic")); // Degraded is still usable

        monitor.record_failure("anthropic", "error");
        assert!(!monitor.is_healthy("anthropic")); // Unhealthy
    }

    #[test]
    fn test_set_status() {
        let monitor = ProviderHealthMonitor::new();

        monitor.set_status("anthropic", HealthStatus::Disabled);
        let health = monitor.get_health("anthropic").unwrap();
        assert_eq!(health.status, HealthStatus::Disabled);

        assert!(!monitor.is_healthy("anthropic"));
        assert!(!monitor.is_available("anthropic"));
    }
}
