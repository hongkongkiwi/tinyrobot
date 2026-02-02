//! Cost Monitor Background Service
//!
//! Runs in the background to continuously monitor spending and enforce limits.
//! Provides real-time cost tracking and alerting.

use super::*;
use tokio::time::{interval, Duration};
use tracing::{debug, error, info, warn};

/// Background cost monitoring service
pub struct CostMonitor {
    /// Cost tracker instance
    tracker: Arc<CostTracker>,
    /// Configuration
    config: CostConfig,
    /// Monitoring interval (seconds)
    check_interval_secs: u64,
    /// Shutdown signal
    shutdown: tokio::sync::watch::Sender<bool>,
}

impl CostMonitor {
    /// Create a new cost monitor
    pub fn new(config: CostConfig) -> Self {
        let tracker = Arc::new(CostTracker::new(config.clone()));
        let (shutdown, _) = tokio::sync::watch::channel(false);

        Self {
            tracker,
            config,
            check_interval_secs: 60, // Check every minute
            shutdown,
        }
    }

    /// Create with custom check interval
    pub fn with_interval(config: CostConfig, check_interval_secs: u64) -> Self {
        let tracker = Arc::new(CostTracker::new(config.clone()));
        let (shutdown, _) = tokio::sync::watch::channel(false);

        Self {
            tracker,
            config,
            check_interval_secs,
            shutdown,
        }
    }

    /// Get the cost tracker
    pub fn tracker(&self) -> Arc<CostTracker> {
        self.tracker.clone()
    }

    /// Start the background monitoring service
    pub async fn start(&self) {
        if !self.config.enabled {
            info!("Cost monitoring is disabled");
            return;
        }

        info!(
            "Starting cost monitor (check interval: {}s)",
            self.check_interval_secs
        );

        let mut shutdown_rx = self.shutdown.subscribe();
        let tracker = self.tracker.clone();
        let interval_secs = self.check_interval_secs;

        tokio::spawn(async move {
            let mut ticker = interval(Duration::from_secs(interval_secs));

            loop {
                tokio::select! {
                    _ = ticker.tick() => {
                        tracker.check_limits().await;

                        let stats = tracker.get_stats().await;
                        debug!(
                            "Cost check: ${:.2} daily (${:.1}%), ${:.2} hourly (${:.1}%)",
                            stats.daily_spend_usd,
                            stats.daily_percent_used,
                            stats.hourly_spend_usd,
                            stats.hourly_percent_used
                        );
                    }
                    Ok(_) = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            info!("Cost monitor shutting down");
                            break;
                        }
                    }
                }
            }
        });
    }

    /// Stop the monitoring service
    pub fn stop(&self) {
        let _ = self.shutdown.send(true);
    }

    /// Get current spending statistics
    pub async fn get_stats(&self) -> SpendStats {
        self.tracker.get_stats().await
    }

    /// Reset spending block
    pub async fn reset_block(&self) {
        self.tracker.reset_block().await;
    }

    /// Check if spending is currently blocked
    pub async fn is_blocked(&self) -> bool {
        self.tracker.get_stats().await.is_blocked
    }
}

/// CLI command handler for cost management
pub mod cli {
    use super::*;
    use colored::Colorize;

    /// Print a success message
    fn print_success(msg: impl std::fmt::Display) {
        println!("{} {}", "✓".green().bold(), msg);
    }

    /// Print an error message
    fn print_error(msg: impl std::fmt::Display) {
        eprintln!("{} {}", "✗".red().bold(), msg);
    }

    /// Print a warning message
    fn print_warning(msg: impl std::fmt::Display) {
        println!("{} {}", "⚠".yellow().bold(), msg);
    }

    /// Print an info message
    fn print_info(msg: impl std::fmt::Display) {
        println!("{} {}", "ℹ".blue().bold(), msg);
    }

    /// Print a section header
    fn print_section(title: impl std::fmt::Display) {
        println!();
        println!("{}", title.to_string().cyan().bold().underline());
    }

    /// Show cost status
    pub async fn show_status(monitor: &CostMonitor) {
        print_section("Cost Protection Status");

        let stats = monitor.get_stats().await;

        println!(
            "{:<25} {}",
            "Monitoring:",
            if monitor.config.enabled {
                "Enabled".green()
            } else {
                "Disabled".red()
            }
        );

        println!(
            "{:<25} {}",
            "Status:",
            if stats.is_blocked {
                "BLOCKED".red().bold()
            } else {
                "Active".green()
            }
        );

        if let Some(reason) = &stats.block_reason {
            println!("{:<25} {}", "Block reason:", reason.red());
        }

        println!();
        println!("{}", "Daily Spending".bright_cyan());
        println!(
            "  ${:.2} / ${:.2} ({:.1}%)",
            stats.daily_spend_usd, stats.daily_limit_usd, stats.daily_percent_used
        );

        // Progress bar
        let bar_width = 40;
        let filled = ((stats.daily_percent_used / 100.0) * bar_width as f64) as usize;
        let filled = filled.min(bar_width);
        let bar = format!(
            "[{}{}]",
            "█".repeat(filled).green(),
            "░".repeat(bar_width - filled)
        );
        println!("  {}", bar);

        println!();
        println!("{}", "Hourly Spending".bright_cyan());
        println!(
            "  ${:.2} / ${:.2} ({:.1}%)",
            stats.hourly_spend_usd, stats.hourly_limit_usd, stats.hourly_percent_used
        );

        println!();
        println!("{}", "Monthly Total".bright_cyan());
        println!("  ${:.2}", stats.monthly_spend_usd);

        if !stats.spend_by_provider.is_empty() {
            println!();
            println!("{}", "Spend by Provider".bright_cyan());
            for (provider, cost) in &stats.spend_by_provider {
                println!("  {:<20} ${:.4}", provider, cost);
            }
        }
    }

    /// Reset spending block
    pub async fn reset_block(monitor: &CostMonitor) {
        if !monitor.is_blocked().await {
            print_warning("Spending is not currently blocked");
            return;
        }

        monitor.reset_block().await;
        print_success("Spending block reset successfully");
        print_info("New requests will now be allowed");
    }

    /// Show provider pricing
    pub fn show_pricing(config: &CostConfig) {
        print_section("Provider Pricing");

        for (_key, pricing) in &config.providers {
            println!("{}", pricing.name.bright_cyan());
            println!(
                "  Input:  ${:.2} per 1M tokens",
                pricing.input_cost_per_1m_tokens
            );
            println!(
                "  Output: ${:.2} per 1M tokens",
                pricing.output_cost_per_1m_tokens
            );
            if pricing.cache_discount_percent > 0 {
                println!("  Cache discount: {}%", pricing.cache_discount_percent);
            }
            println!();
        }
    }

    /// Check if a request would be allowed
    pub async fn check_request(monitor: &CostMonitor, estimated_cost: f64) {
        print_section("Check Request");

        match monitor.tracker.check_request_allowed(estimated_cost).await {
            Ok(_) => {
                print_success(format!(
                    "Request allowed (estimated cost: ${:.4})",
                    estimated_cost
                ));
            }
            Err(e) => {
                print_error(format!("Request blocked: {}", e));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_cost_monitor_creation() {
        let config = CostConfig::default();
        let monitor = CostMonitor::new(config);

        assert!(monitor.tracker().get_stats().await.daily_spend_usd == 0.0);
    }

    #[tokio::test]
    async fn test_spending_block() {
        let mut config = CostConfig::default();
        config.daily_limit_usd = 0.01; // Very low limit

        let monitor = CostMonitor::new(config);

        // Record a cost that exceeds the limit
        let entry = CostEntry {
            provider: "test".to_string(),
            model: "test".to_string(),
            input_tokens: 1000,
            output_tokens: 1000,
            cached_tokens: 0,
            cost_usd: 0.10, // Exceeds 0.01 limit
            timestamp: chrono::Utc::now(),
            request_id: "test-1".to_string(),
        };

        monitor.tracker.record_cost(entry).await.unwrap();

        // Should be blocked now
        assert!(monitor.is_blocked().await);

        // Reset should work
        monitor.reset_block().await;
        assert!(!monitor.is_blocked().await);
    }
}
