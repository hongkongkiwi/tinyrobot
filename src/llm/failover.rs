//! Failover management for LLM providers.
//!
//! Implements automatic failover between providers with configurable fallback chains,
//! circuit breaker patterns, and retry logic.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use tokio::time::timeout;
use tracing;

use crate::llm::{
    health::{HealthStatus, ProviderHealth, ProviderHealthMonitor},
    CompletionRequest, LlmError, LlmProvider,
};

/// Configuration for failover behavior.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FailoverConfig {
    /// Whether failover is enabled.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Primary provider identifier.
    pub primary_provider: String,
    /// Ordered list of fallback providers.
    #[serde(default)]
    pub fallback_chain: Vec<String>,
    /// Number of failures before marking provider unhealthy.
    #[serde(default = "default_failure_threshold")]
    pub failure_threshold: u32,
    /// Request timeout in seconds.
    #[serde(default = "default_timeout_seconds")]
    pub timeout_seconds: u64,
    /// Number of retry attempts per provider before failing over.
    #[serde(default = "default_retry_attempts")]
    pub retry_attempts: u32,
    /// How long to skip an unhealthy provider before retrying (seconds).
    #[serde(default = "default_circuit_breaker_seconds")]
    pub circuit_breaker_duration_seconds: u64,
    /// Ordered list of providers for failover (computed from primary + fallback).
    #[serde(default)]
    pub provider_order: Vec<String>,
    /// Maximum number of attempts before giving up.
    #[serde(default = "default_max_attempts")]
    pub max_attempts: u32,
}

fn default_true() -> bool {
    true
}

fn default_failure_threshold() -> u32 {
    3
}

fn default_timeout_seconds() -> u64 {
    30
}

fn default_retry_attempts() -> u32 {
    2
}

fn default_max_attempts() -> u32 {
    3
}

fn default_circuit_breaker_seconds() -> u64 {
    300 // 5 minutes
}

impl Default for FailoverConfig {
    fn default() -> Self {
        let primary = "anthropic".to_string();
        let fallback = vec!["openai".to_string(), "ollama".to_string()];
        let mut provider_order = Vec::new();
        provider_order.push(primary.clone());
        provider_order.extend(fallback.clone());

        Self {
            enabled: true,
            primary_provider: primary,
            fallback_chain: fallback,
            failure_threshold: default_failure_threshold(),
            timeout_seconds: default_timeout_seconds(),
            retry_attempts: default_retry_attempts(),
            circuit_breaker_duration_seconds: default_circuit_breaker_seconds(),
            provider_order,
            max_attempts: default_max_attempts(),
        }
    }
}

impl FailoverConfig {
    /// Get the circuit breaker duration as a Duration.
    pub fn circuit_breaker_duration(&self) -> Duration {
        Duration::from_secs(self.circuit_breaker_duration_seconds)
    }

    /// Get the request timeout as a Duration.
    pub fn timeout(&self) -> Duration {
        Duration::from_secs(self.timeout_seconds)
    }
}

/// Status of the failover system.
#[derive(Debug, Clone)]
pub struct FailoverStatus {
    /// Current provider identifier.
    pub current_provider: String,
    /// Health status for all providers.
    pub health: Vec<ProviderHealth>,
    /// Total number of provider switches.
    pub total_switches: u64,
    /// Timestamp of last provider switch.
    pub last_switch: Option<Instant>,
    /// Whether failover is currently active (using non-primary).
    pub is_failover_active: bool,
}

/// Internal state for tracking failover metrics.
#[derive(Debug, Default)]
struct FailoverMetrics {
    total_switches: u64,
    last_switch: Option<Instant>,
    failed_requests: u64,
    successful_failovers: u64,
    failed_failovers: u64,
}

/// Manages failover between LLM providers.
pub struct FailoverManager {
    /// Configuration for failover behavior.
    config: FailoverConfig,
    /// Health monitor for tracking provider health.
    health_monitor: Arc<ProviderHealthMonitor>,
    /// Currently active provider.
    current_provider: RwLock<String>,
    /// Metrics for monitoring.
    metrics: RwLock<FailoverMetrics>,
}

impl FailoverManager {
    /// Create a new failover manager.
    pub fn new(config: FailoverConfig, health_monitor: Arc<ProviderHealthMonitor>) -> Self {
        let primary = config.primary_provider.clone();
        Self {
            config,
            health_monitor,
            current_provider: RwLock::new(primary),
            metrics: RwLock::new(FailoverMetrics::default()),
        }
    }

    /// Get the current provider identifier.
    pub fn current_provider(&self) -> String {
        self.current_provider.read().clone()
    }

    /// Check if failover mode is active (using non-primary provider).
    pub fn is_failover_active(&self) -> bool {
        let current = self.current_provider.read();
        &*current != &self.config.primary_provider
    }

    /// Get the list of providers to try in order (primary + fallback chain).
    fn get_provider_chain(&self) -> Vec<String> {
        let mut chain = vec![self.config.primary_provider.clone()];
        for provider in &self.config.fallback_chain {
            if !chain.contains(provider) {
                chain.push(provider.clone());
            }
        }
        chain
    }

    /// Get the next available provider in the chain that is healthy.
    pub fn next_healthy_provider(&self) -> Option<String> {
        let chain = self.get_provider_chain();

        for provider in &chain {
            if self.health_monitor.is_available(provider) {
                return Some(provider.clone());
            }
        }

        // If no healthy provider, return the primary for one last attempt
        Some(self.config.primary_provider.clone())
    }

    /// Switch to a specific provider.
    pub fn force_provider(&self, provider: &str) {
        let mut current = self.current_provider.write();
        let old_provider = current.clone();

        if old_provider != provider {
            *current = provider.to_string();

            let mut metrics = self.metrics.write();
            metrics.total_switches += 1;
            metrics.last_switch = Some(Instant::now());

            tracing::info!(
                old_provider = %old_provider,
                new_provider = %provider,
                total_switches = metrics.total_switches,
                "Provider switched"
            );
        }
    }

    /// Record a successful request.
    fn record_success(&self, provider: &str, latency_ms: u64) {
        self.health_monitor.record_success(provider, latency_ms);
    }

    /// Record a failed request.
    fn record_failure(&self, provider: &str, error: &str) {
        self.health_monitor.record_failure(provider, error);
    }

    /// Execute an operation with automatic failover.
    ///
    /// The operation closure receives the provider name and should return a future
    /// that resolves to the result or an LlmError.
    pub async fn execute_with_failover<F, Fut, T>(&self, operation: F) -> Result<T, LlmError>
    where
        F: Fn(&str) -> Fut,
        Fut: Future<Output = Result<T, LlmError>>,
    {
        if !self.config.enabled {
            // Failover disabled, just try current provider
            let provider = self.current_provider();
            return operation(&provider).await;
        }

        let chain = self.get_provider_chain();
        let mut last_error = None;
        let mut providers_tried = 0;

        for provider in &chain {
            // Skip unhealthy providers (unless it's the last one)
            let is_last = providers_tried == chain.len() - 1;
            if !self.health_monitor.is_available(provider) && !is_last {
                tracing::debug!(provider = %provider, "Skipping unhealthy provider");
                continue;
            }

            // Try this provider with retries
            for attempt in 0..self.config.retry_attempts {
                providers_tried += 1;

                tracing::debug!(
                    provider = %provider,
                    attempt = attempt + 1,
                    max_attempts = self.config.retry_attempts,
                    "Attempting request"
                );

                let start = Instant::now();

                // Execute with timeout
                let result = match timeout(self.config.timeout(), operation(provider)).await {
                    Ok(result) => result,
                    Err(_) => {
                        Err(LlmError::Timeout)
                    }
                };

                let latency_ms = start.elapsed().as_millis() as u64;

                match result {
                    Ok(value) => {
                        // Success - record and return
                        self.record_success(provider, latency_ms);

                        // Update current provider if different
                        if self.current_provider() != *provider {
                            self.force_provider(provider);
                        }

                        return Ok(value);
                    }
                    Err(e) => {
                        let error_str = e.to_string();
                        tracing::warn!(
                            provider = %provider,
                            attempt = attempt + 1,
                            error = %error_str,
                            "Request failed"
                        );

                        self.record_failure(provider, &error_str);
                        last_error = Some(e);

                        // Don't retry on certain errors
                        if matches!(last_error, Some(LlmError::InvalidApiKey(_))) {
                            break;
                        }
                    }
                }
            }
        }

        // All providers failed
        let mut metrics = self.metrics.write();
        metrics.failed_failovers += 1;

        Err(last_error.unwrap_or_else(|| {
            LlmError::Provider("All providers failed".to_string())
        }))
    }

    /// Get current failover status.
    pub fn status(&self) -> FailoverStatus {
        let health = self.health_monitor.get_all_health();
        let metrics = self.metrics.read();

        FailoverStatus {
            current_provider: self.current_provider(),
            health,
            total_switches: metrics.total_switches,
            last_switch: metrics.last_switch,
            is_failover_active: self.is_failover_active(),
        }
    }

    /// Get the configuration.
    pub fn config(&self) -> &FailoverConfig {
        &self.config
    }

    /// Update configuration.
    pub fn update_config(&mut self, config: FailoverConfig) {
        self.config = config;
    }

    /// Get health monitor reference.
    pub fn health_monitor(&self) -> &Arc<ProviderHealthMonitor> {
        &self.health_monitor
    }
}

/// Builder for FailoverManager.
pub struct FailoverManagerBuilder {
    config: FailoverConfig,
    health_monitor: Option<Arc<ProviderHealthMonitor>>,
}

impl FailoverManagerBuilder {
    /// Create a new builder with default configuration.
    pub fn new() -> Self {
        Self {
            config: FailoverConfig::default(),
            health_monitor: None,
        }
    }

    /// Set the configuration.
    pub fn with_config(mut self, config: FailoverConfig) -> Self {
        self.config = config;
        self
    }

    /// Set the health monitor.
    pub fn with_health_monitor(mut self, monitor: Arc<ProviderHealthMonitor>) -> Self {
        self.health_monitor = Some(monitor);
        self
    }

    /// Build the FailoverManager.
    pub fn build(self) -> Arc<FailoverManager> {
        let health_monitor = self.health_monitor.unwrap_or_else(|| {
            Arc::new(ProviderHealthMonitor::with_config(
                crate::llm::health::HealthMonitorConfig {
                    failure_threshold: self.config.failure_threshold,
                    recovery_interval: self.config.circuit_breaker_duration(),
                    ..Default::default()
                },
            ))
        });

        Arc::new(FailoverManager::new(self.config, health_monitor))
    }
}

impl Default for FailoverManagerBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_failover_config_defaults() {
        let config = FailoverConfig::default();
        assert!(config.enabled);
        assert_eq!(config.failure_threshold, 3);
        assert_eq!(config.timeout_seconds, 30);
        assert_eq!(config.retry_attempts, 2);
    }

    #[test]
    fn test_get_provider_chain() {
        let config = FailoverConfig {
            primary_provider: "anthropic".to_string(),
            fallback_chain: vec!["openai".to_string(), "ollama".to_string()],
            ..Default::default()
        };

        let health_monitor = Arc::new(ProviderHealthMonitor::new());
        let manager = FailoverManager::new(config, health_monitor);

        let chain = manager.get_provider_chain();
        assert_eq!(chain, vec!["anthropic", "openai", "ollama"]);
    }

    #[test]
    fn test_force_provider() {
        let config = FailoverConfig {
            primary_provider: "anthropic".to_string(),
            fallback_chain: vec!["openai".to_string()],
            ..Default::default()
        };

        let health_monitor = Arc::new(ProviderHealthMonitor::new());
        let manager = FailoverManager::new(config, health_monitor);

        assert_eq!(manager.current_provider(), "anthropic");
        assert!(!manager.is_failover_active());

        manager.force_provider("openai");

        assert_eq!(manager.current_provider(), "openai");
        assert!(manager.is_failover_active());

        let status = manager.status();
        assert_eq!(status.total_switches, 1);
        assert!(status.is_failover_active);
    }

    #[tokio::test]
    async fn test_execute_with_failover_success() {
        let config = FailoverConfig {
            primary_provider: "anthropic".to_string(),
            ..Default::default()
        };

        let health_monitor = Arc::new(ProviderHealthMonitor::new());
        let manager = FailoverManager::new(config, health_monitor);

        let result: Result<String, LlmError> = manager
            .execute_with_failover(|_provider| async {
                Ok("success".to_string())
            })
            .await;

        assert_eq!(result.unwrap(), "success");
    }

    #[tokio::test]
    async fn test_execute_with_failover_fallback() {
        let config = FailoverConfig {
            primary_provider: "anthropic".to_string(),
            fallback_chain: vec!["openai".to_string()],
            retry_attempts: 1,
            ..Default::default()
        };

        let health_monitor = Arc::new(ProviderHealthMonitor::new());
        let manager = FailoverManager::new(config, health_monitor);

        let mut attempts = 0;
        let result: Result<String, LlmError> = manager
            .execute_with_failover(|provider| {
                attempts += 1;
                async move {
                    if provider == "anthropic" {
                        Err(LlmError::Provider("primary failed".to_string()))
                    } else {
                        Ok("fallback success".to_string())
                    }
                }
            })
            .await;

        assert_eq!(result.unwrap(), "fallback success");
        assert!(attempts >= 1);
    }

    #[tokio::test]
    async fn test_execute_with_failover_all_fail() {
        let config = FailoverConfig {
            primary_provider: "anthropic".to_string(),
            fallback_chain: vec!["openai".to_string()],
            retry_attempts: 1,
            ..Default::default()
        };

        let health_monitor = Arc::new(ProviderHealthMonitor::new());
        let manager = FailoverManager::new(config, health_monitor);

        let result: Result<String, LlmError> = manager
            .execute_with_failover(|_provider| async {
                Err(LlmError::Provider("all fail".to_string()))
            })
            .await;

        assert!(result.is_err());
    }
}
