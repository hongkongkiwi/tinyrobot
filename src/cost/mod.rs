//! Cost Protection System (Spend Guard)
//!
//! Monitors API spending across LLM providers and enforces budget limits.
//! Provides background monitoring, alerting, and automatic shutdown protection.
//!
//! # Features
//! - Real-time cost tracking per provider
//! - Daily and hourly spend limits
//! - Alert at 80% threshold, stop at 100%
//! - Token-to-cost calculation for each provider
//! - Automatic gateway shutdown on limit breach
//!
//! # Example Configuration
//! ```json
//! {
//!   "enabled": true,
//!   "daily_limit_usd": 50.0,
//!   "hourly_limit_usd": 10.0,
//!   "alert_threshold_percent": 80,
//!   "providers": {
//!     "openai": { "input_cost_per_1m": 2.50, "output_cost_per_1m": 10.00 },
//!     "anthropic": { "input_cost_per_1m": 3.00, "output_cost_per_1m": 15.00 }
//!   }
//! }
//! ```

use chrono::Datelike;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tracing::{debug, error, info, warn};

pub mod monitor;

pub use monitor::CostMonitor;

/// Cost protection configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostConfig {
    /// Whether cost protection is enabled
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Daily spending limit in USD
    #[serde(default = "default_daily_limit")]
    pub daily_limit_usd: f64,
    /// Hourly spending limit in USD
    #[serde(default = "default_hourly_limit")]
    pub hourly_limit_usd: f64,
    /// Alert threshold percentage (0-100)
    #[serde(default = "default_alert_threshold")]
    pub alert_threshold_percent: u8,
    /// Provider-specific pricing
    #[serde(default)]
    pub providers: HashMap<String, ProviderPricing>,
    /// Notification settings
    #[serde(default)]
    pub notifications: NotificationConfig,
}

fn default_true() -> bool {
    true
}

fn default_daily_limit() -> f64 {
    50.0
}

fn default_hourly_limit() -> f64 {
    10.0
}

fn default_alert_threshold() -> u8 {
    80
}

impl Default for CostConfig {
    fn default() -> Self {
        let mut providers = HashMap::new();

        // Default OpenAI pricing (GPT-4o)
        providers.insert(
            "openai".to_string(),
            ProviderPricing {
                name: "OpenAI".to_string(),
                input_cost_per_1m_tokens: 2.50,
                output_cost_per_1m_tokens: 10.00,
                cache_discount_percent: 50,
            },
        );

        // Default Anthropic pricing (Claude 3.5 Sonnet)
        providers.insert(
            "anthropic".to_string(),
            ProviderPricing {
                name: "Anthropic".to_string(),
                input_cost_per_1m_tokens: 3.00,
                output_cost_per_1m_tokens: 15.00,
                cache_discount_percent: 90,
            },
        );

        // Default Google pricing (Gemini Pro)
        providers.insert(
            "google".to_string(),
            ProviderPricing {
                name: "Google".to_string(),
                input_cost_per_1m_tokens: 0.50,
                output_cost_per_1m_tokens: 1.50,
                cache_discount_percent: 0,
            },
        );

        Self {
            enabled: true,
            daily_limit_usd: 50.0,
            hourly_limit_usd: 10.0,
            alert_threshold_percent: 80,
            providers,
            notifications: NotificationConfig::default(),
        }
    }
}

impl CostConfig {
    /// Validate the configuration
    pub fn validate(&self) -> Result<(), CostError> {
        if self.daily_limit_usd <= 0.0 {
            return Err(CostError::InvalidConfig(
                "daily_limit_usd must be greater than 0".to_string(),
            ));
        }

        if self.hourly_limit_usd <= 0.0 {
            return Err(CostError::InvalidConfig(
                "hourly_limit_usd must be greater than 0".to_string(),
            ));
        }

        if self.alert_threshold_percent == 0 || self.alert_threshold_percent > 100 {
            return Err(CostError::InvalidConfig(
                "alert_threshold_percent must be between 1 and 100".to_string(),
            ));
        }

        if self.hourly_limit_usd > self.daily_limit_usd {
            warn!("Hourly limit is greater than daily limit");
        }

        Ok(())
    }

    /// Get pricing for a provider
    pub fn get_provider_pricing(&self, provider: &str) -> Option<&ProviderPricing> {
        self.providers.get(provider)
    }

    /// Calculate cost for a request
    pub fn calculate_cost(
        &self,
        provider: &str,
        input_tokens: u64,
        output_tokens: u64,
        cached_tokens: u64,
    ) -> f64 {
        let pricing = match self.get_provider_pricing(provider) {
            Some(p) => p,
            None => {
                warn!("No pricing found for provider: {}", provider);
                return 0.0;
            }
        };

        pricing.calculate_cost(input_tokens, output_tokens, cached_tokens)
    }
}

/// Provider pricing configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderPricing {
    /// Display name for the provider
    pub name: String,
    /// Cost per 1M input tokens in USD
    pub input_cost_per_1m_tokens: f64,
    /// Cost per 1M output tokens in USD
    pub output_cost_per_1m_tokens: f64,
    /// Cache discount percentage (0-100)
    #[serde(default)]
    pub cache_discount_percent: u8,
}

impl ProviderPricing {
    /// Calculate cost for a request
    pub fn calculate_cost(&self, input_tokens: u64, output_tokens: u64, cached_tokens: u64) -> f64 {
        let regular_input = input_tokens.saturating_sub(cached_tokens);

        // Calculate regular input cost
        let regular_input_cost =
            (regular_input as f64 / 1_000_000.0) * self.input_cost_per_1m_tokens;

        // Calculate cached input cost with discount
        let cache_multiplier = 1.0 - (self.cache_discount_percent as f64 / 100.0);
        let cached_input_cost =
            (cached_tokens as f64 / 1_000_000.0) * self.input_cost_per_1m_tokens * cache_multiplier;

        // Calculate output cost
        let output_cost = (output_tokens as f64 / 1_000_000.0) * self.output_cost_per_1m_tokens;

        regular_input_cost + cached_input_cost + output_cost
    }
}

/// Notification configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationConfig {
    /// Enable notifications
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Webhook URL for notifications
    pub webhook_url: Option<String>,
    /// Log level for notifications
    #[serde(default = "default_log_level")]
    pub log_level: String,
}

fn default_log_level() -> String {
    "warn".to_string()
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            webhook_url: None,
            log_level: "warn".to_string(),
        }
    }
}

/// Cost tracking entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostEntry {
    /// Provider name
    pub provider: String,
    /// Model name
    pub model: String,
    /// Input tokens used
    pub input_tokens: u64,
    /// Output tokens used
    pub output_tokens: u64,
    /// Cached tokens (if applicable)
    pub cached_tokens: u64,
    /// Cost in USD
    pub cost_usd: f64,
    /// Timestamp
    pub timestamp: chrono::DateTime<chrono::Utc>,
    /// Request ID for correlation
    pub request_id: String,
}

/// Spend statistics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpendStats {
    /// Total spend today in USD
    pub daily_spend_usd: f64,
    /// Total spend this hour in USD
    pub hourly_spend_usd: f64,
    /// Total spend this month in USD
    pub monthly_spend_usd: f64,
    /// Daily limit
    pub daily_limit_usd: f64,
    /// Hourly limit
    pub hourly_limit_usd: f64,
    /// Percentage of daily limit used
    pub daily_percent_used: f64,
    /// Percentage of hourly limit used
    pub hourly_percent_used: f64,
    /// Whether spending is currently blocked
    pub is_blocked: bool,
    /// Block reason if blocked
    pub block_reason: Option<String>,
    /// Spend by provider
    pub spend_by_provider: HashMap<String, f64>,
}

/// Cost errors
#[derive(Debug, Clone, PartialEq)]
pub enum CostError {
    /// Invalid configuration
    InvalidConfig(String),
    /// Spending limit exceeded
    LimitExceeded {
        /// Limit type (daily/hourly)
        limit_type: String,
        /// Current spend
        current: f64,
        /// Limit amount
        limit: f64,
    },
    /// Provider not found
    ProviderNotFound(String),
    /// Storage error
    StorageError(String),
}

impl std::fmt::Display for CostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidConfig(msg) => write!(f, "Invalid cost configuration: {}", msg),
            Self::LimitExceeded {
                limit_type,
                current,
                limit,
            } => {
                write!(
                    f,
                    "{} spending limit exceeded: ${:.2} / ${:.2}",
                    limit_type, current, limit
                )
            }
            Self::ProviderNotFound(provider) => {
                write!(
                    f,
                    "Provider '{}' not found in pricing configuration",
                    provider
                )
            }
            Self::StorageError(msg) => write!(f, "Cost storage error: {}", msg),
        }
    }
}

impl std::error::Error for CostError {}

/// Cost tracker for real-time spending monitoring
pub struct CostTracker {
    /// Configuration
    config: CostConfig,
    /// Recent cost entries (last 24 hours)
    entries: Arc<RwLock<Vec<CostEntry>>>,
    /// Last alert timestamp to prevent spam
    last_alert: Arc<RwLock<Option<Instant>>>,
    /// Whether spending is currently blocked
    blocked: Arc<RwLock<bool>>,
    /// Block reason
    block_reason: Arc<RwLock<Option<String>>>,
}

impl CostTracker {
    /// Create a new cost tracker
    pub fn new(config: CostConfig) -> Self {
        Self {
            config,
            entries: Arc::new(RwLock::new(Vec::new())),
            last_alert: Arc::new(RwLock::new(None)),
            blocked: Arc::new(RwLock::new(false)),
            block_reason: Arc::new(RwLock::new(None)),
        }
    }

    /// Record a cost entry
    pub async fn record_cost(&self, entry: CostEntry) -> Result<(), CostError> {
        if !self.config.enabled {
            return Ok(());
        }

        // Check if spending is blocked
        if *self.blocked.read().await {
            return Err(CostError::LimitExceeded {
                limit_type: self.block_reason.read().await.clone().unwrap_or_default(),
                current: self.get_daily_spend().await,
                limit: self.config.daily_limit_usd,
            });
        }

        // Add entry
        self.entries.write().await.push(entry.clone());

        // Clean old entries
        self.clean_old_entries().await;

        // Check limits
        self.check_limits().await;

        info!(
            "Cost recorded: {} ${:.4} ({} in / {} out)",
            entry.provider, entry.cost_usd, entry.input_tokens, entry.output_tokens
        );

        Ok(())
    }

    /// Check if a request should be allowed
    pub async fn check_request_allowed(&self, estimated_cost: f64) -> Result<(), CostError> {
        if !self.config.enabled {
            return Ok(());
        }

        // Check if already blocked
        if *self.blocked.read().await {
            return Err(CostError::LimitExceeded {
                limit_type: self.block_reason.read().await.clone().unwrap_or_default(),
                current: self.get_daily_spend().await,
                limit: self.config.daily_limit_usd,
            });
        }

        // Check if this request would exceed limits
        let daily_spend = self.get_daily_spend().await;
        let hourly_spend = self.get_hourly_spend().await;

        if daily_spend + estimated_cost > self.config.daily_limit_usd {
            return Err(CostError::LimitExceeded {
                limit_type: "Daily".to_string(),
                current: daily_spend + estimated_cost,
                limit: self.config.daily_limit_usd,
            });
        }

        if hourly_spend + estimated_cost > self.config.hourly_limit_usd {
            return Err(CostError::LimitExceeded {
                limit_type: "Hourly".to_string(),
                current: hourly_spend + estimated_cost,
                limit: self.config.hourly_limit_usd,
            });
        }

        Ok(())
    }

    /// Get current spend statistics
    pub async fn get_stats(&self) -> SpendStats {
        let daily_spend = self.get_daily_spend().await;
        let hourly_spend = self.get_hourly_spend().await;
        let monthly_spend = self.get_monthly_spend().await;

        let spend_by_provider = self.get_spend_by_provider().await;

        SpendStats {
            daily_spend_usd: daily_spend,
            hourly_spend_usd: hourly_spend,
            monthly_spend_usd: monthly_spend,
            daily_limit_usd: self.config.daily_limit_usd,
            hourly_limit_usd: self.config.hourly_limit_usd,
            daily_percent_used: (daily_spend / self.config.daily_limit_usd) * 100.0,
            hourly_percent_used: (hourly_spend / self.config.hourly_limit_usd) * 100.0,
            is_blocked: *self.blocked.read().await,
            block_reason: self.block_reason.read().await.clone(),
            spend_by_provider,
        }
    }

    /// Reset spending block (admin only)
    pub async fn reset_block(&self) {
        *self.blocked.write().await = false;
        *self.block_reason.write().await = None;
        info!("Spending block reset");
    }

    /// Get daily spend
    async fn get_daily_spend(&self) -> f64 {
        let now = chrono::Utc::now();

        self.entries
            .read()
            .await
            .iter()
            .filter(|e| e.timestamp.date_naive() == now.date_naive())
            .map(|e| e.cost_usd)
            .sum()
    }

    /// Get hourly spend
    async fn get_hourly_spend(&self) -> f64 {
        let now = chrono::Utc::now();
        let one_hour_ago = now - chrono::Duration::hours(1);

        self.entries
            .read()
            .await
            .iter()
            .filter(|e| e.timestamp > one_hour_ago)
            .map(|e| e.cost_usd)
            .sum()
    }

    /// Get monthly spend
    async fn get_monthly_spend(&self) -> f64 {
        let now = chrono::Utc::now();

        self.entries
            .read()
            .await
            .iter()
            .filter(|e| {
                use chrono::Datelike;
                e.timestamp.year() == now.year() && e.timestamp.month() == now.month()
            })
            .map(|e| e.cost_usd)
            .sum()
    }

    /// Get spend by provider
    async fn get_spend_by_provider(&self) -> HashMap<String, f64> {
        let mut result = HashMap::new();

        for entry in self.entries.read().await.iter() {
            *result.entry(entry.provider.clone()).or_insert(0.0) += entry.cost_usd;
        }

        result
    }

    /// Clean entries older than 24 hours
    async fn clean_old_entries(&self) {
        let cutoff = chrono::Utc::now() - chrono::Duration::hours(24);
        self.entries.write().await.retain(|e| e.timestamp > cutoff);
    }

    /// Check spending limits and trigger alerts/blocks
    async fn check_limits(&self) {
        let stats = self.get_stats().await;

        // Check daily limit
        if stats.daily_percent_used >= 100.0 {
            self.block_spending("Daily spending limit reached".to_string())
                .await;
        } else if stats.daily_percent_used >= self.config.alert_threshold_percent as f64 {
            self.send_alert(format!(
                "Daily spending at {:.1}% (${:.2} / ${:.2})",
                stats.daily_percent_used, stats.daily_spend_usd, stats.daily_limit_usd
            ))
            .await;
        }

        // Check hourly limit
        if stats.hourly_percent_used >= 100.0 {
            self.block_spending("Hourly spending limit reached".to_string())
                .await;
        } else if stats.hourly_percent_used >= self.config.alert_threshold_percent as f64 {
            self.send_alert(format!(
                "Hourly spending at {:.1}% (${:.2} / ${:.2})",
                stats.hourly_percent_used, stats.hourly_spend_usd, stats.hourly_limit_usd
            ))
            .await;
        }
    }

    /// Block further spending
    async fn block_spending(&self, reason: String) {
        if !*self.blocked.read().await {
            *self.blocked.write().await = true;
            *self.block_reason.write().await = Some(reason.clone());
            error!("SPENDING BLOCKED: {}", reason);
        }
    }

    /// Send alert notification
    async fn send_alert(&self, message: String) {
        // Throttle alerts (max 1 per 5 minutes)
        let should_send = {
            let last = *self.last_alert.read().await;
            last.map(|t| t.elapsed() > Duration::from_secs(300))
                .unwrap_or(true)
        };

        if should_send {
            *self.last_alert.write().await = Some(Instant::now());
            warn!("COST ALERT: {}", message);

            // TODO: Send webhook notification if configured
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_provider_pricing_calculation() {
        let pricing = ProviderPricing {
            name: "Test".to_string(),
            input_cost_per_1m_tokens: 2.0,
            output_cost_per_1m_tokens: 6.0,
            cache_discount_percent: 50,
        };

        // 1M input, 500K output, no cache
        let cost = pricing.calculate_cost(1_000_000, 500_000, 0);
        assert!((cost - 5.0).abs() < 0.01); // $2 + $3 = $5

        // 1M input (500K cached), 500K output
        let cost = pricing.calculate_cost(1_000_000, 500_000, 500_000);
        assert!((cost - 4.5).abs() < 0.01); // $1 (regular) + $0.5 (cached @ 50%) + $3 = $4.5
    }

    #[test]
    fn test_config_validation() {
        let mut config = CostConfig::default();
        assert!(config.validate().is_ok());

        config.daily_limit_usd = 0.0;
        assert!(config.validate().is_err());

        config.daily_limit_usd = 50.0;
        config.alert_threshold_percent = 0;
        assert!(config.validate().is_err());

        config.alert_threshold_percent = 101;
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_cost_config_defaults() {
        let config = CostConfig::default();
        assert!(config.enabled);
        assert_eq!(config.daily_limit_usd, 50.0);
        assert_eq!(config.hourly_limit_usd, 10.0);
        assert_eq!(config.alert_threshold_percent, 80);
        assert!(config.providers.contains_key("openai"));
        assert!(config.providers.contains_key("anthropic"));
    }
}
