//! Heartbeat system for tinyrobot.
//!
//! This module provides a periodic "heartbeat" that wakes the agent
//! at configurable intervals to check for tasks, messages, or other
//! items requiring attention.
//!
//! ## Overview
//!
//! The heartbeat system consists of:
//!
//! - **Config**: `HeartbeatConfig` defines when and how often to wake,
//!   what prompt to use, and where to deliver responses.
//!
//! - **Runner**: `HeartbeatRunner` manages the periodic check loop,
//!   tracking when the next heartbeat is due and triggering agent runs.
//!
//! - **Events**: `HeartbeatEvent` types for wake, ack, exec completion,
//!   and status changes.
//!
//! - **Agent Integration**: Handles triggering agent runs and delivering
//!   responses to the configured target channel.
//!
//! ## Example
//!
//! ```rust
//! use std::time::Duration;
//! use tinyrobot::heartbeat::{HeartbeatConfig, HeartbeatRunner, DeliveryTarget};
//!
//! let config = HeartbeatConfig {
//!     enabled: true,
//!     every: Duration::from_secs(300), // 5 minutes
//!     prompt: "Check for urgent messages".to_string(),
//!     target: DeliveryTarget::Last,
//!     ack_max_chars: 1000,
//!     active_hours: None,
//!     model: None,
//! };
//!
//! let runner = HeartbeatRunner::new(config);
//! ```

pub mod agent;
pub mod config;
pub mod events;
pub mod runner;

// Re-export commonly used types
pub use agent::{
    handle_agent_completion, handle_exec_completion, HeartbeatAgentRegistry, HeartbeatAgentResult,
    HeartbeatAgentTracker,
};
pub use config::{
    DeliveryTarget, HeartbeatConfig, HeartbeatConfigPatch, HeartbeatStatus, TimeOfDay,
};
pub use events::{HeartbeatError, HeartbeatEvent, HeartbeatEventEnvelope, HeartbeatWakeResult};
pub use runner::{HeartbeatLoopConfig, HeartbeatRunner};

use std::sync::Arc;

use crate::server::ws::WsServerState;

/// Initialize the heartbeat system with the given configuration.
///
/// This creates a new `HeartbeatRunner` and spawns the background
/// heartbeat loop task.
pub fn init_heartbeat(
    config: HeartbeatConfig,
    state: Arc<WsServerState>,
    shutdown: tokio::sync::watch::Receiver<bool>,
) -> Arc<HeartbeatRunner> {
    let runner = Arc::new(HeartbeatRunner::new(config));
    let runner_clone = runner.clone();

    // Spawn the heartbeat loop
    tokio::spawn(async move {
        runner_clone.run(state, shutdown).await;
    });

    runner
}

/// Initialize the heartbeat system with default configuration.
///
/// The heartbeat is disabled by default and must be enabled via
/// configuration updates.
pub fn init_heartbeat_default(
    state: Arc<WsServerState>,
    shutdown: tokio::sync::watch::Receiver<bool>,
) -> Arc<HeartbeatRunner> {
    init_heartbeat(HeartbeatConfig::default(), state, shutdown)
}

/// Start a manual heartbeat wake.
///
/// This can be called from WebSocket handlers to trigger an immediate
/// heartbeat wake, bypassing the normal schedule.
pub async fn manual_wake(
    runner: &HeartbeatRunner,
    state: Arc<WsServerState>,
) -> Result<HeartbeatWakeResult, HeartbeatError> {
    runner.wake(state).await
}

/// Get the current heartbeat status.
pub fn get_status(runner: &HeartbeatRunner) -> HeartbeatStatus {
    runner.status()
}

/// Update heartbeat configuration.
pub fn update_config(runner: &HeartbeatRunner, patch: HeartbeatConfigPatch) {
    runner.update_config(patch);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn test_module_exports() {
        // Verify all types are accessible
        let _config = HeartbeatConfig::default();
        let _target = DeliveryTarget::Last;
        let _time = TimeOfDay::new(9, 0, 0);

        // Verify events
        let _event = HeartbeatEvent::status(true, 300);
        let _result = HeartbeatWakeResult::success("run-123".to_string());

        // Verify agent types
        let _agent_result = HeartbeatAgentResult::success("test".to_string(), None);
    }

    #[tokio::test]
    async fn test_heartbeat_runner_lifecycle() {
        // Create a simple test runner
        let config = HeartbeatConfig {
            enabled: false,
            every: Duration::from_secs(60),
            prompt: "Test".to_string(),
            target: DeliveryTarget::Last,
            ack_max_chars: 100,
            active_hours: None,
            model: None,
        };

        let runner = HeartbeatRunner::new(config);

        // Check initial state
        assert!(!runner.is_enabled());
        assert!(!runner.is_due());

        // Enable it
        let patch = HeartbeatConfigPatch {
            enabled: Some(true),
            every: None,
            prompt: None,
            target: None,
            ack_max_chars: None,
            active_hours: None,
            model: None,
        };
        runner.update_config(patch);

        // Should now be enabled (but not due immediately since time hasn't passed)
        assert!(runner.is_enabled());
    }

    #[test]
    fn test_delivery_target_variants() {
        // Test all target variants
        let last = DeliveryTarget::Last;
        assert!(last.is_last());

        let dm = DeliveryTarget::Dm;
        assert!(dm.is_dm());

        let channel = DeliveryTarget::Channel {
            id: "#general".to_string(),
        };
        assert_eq!(channel.channel_id(), Some("#general"));
    }

    #[test]
    fn test_time_of_day() {
        // Valid times
        let morning = TimeOfDay::new(9, 30, 0).unwrap();
        assert_eq!(morning.hour, 9);
        assert_eq!(morning.minute, 30);

        // Invalid times
        assert!(TimeOfDay::new(24, 0, 0).is_none());
        assert!(TimeOfDay::new(0, 60, 0).is_none());
        assert!(TimeOfDay::new(0, 0, 60).is_none());
    }
}
