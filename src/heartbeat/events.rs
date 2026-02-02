//! Heartbeat events.
//!
//! Defines the events that flow through the heartbeat system,
//! including wake events, acknowledgments, and execution completion.

use serde::{Deserialize, Serialize};

use crate::heartbeat::config::DeliveryTarget;

/// Events emitted by the heartbeat system.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum HeartbeatEvent {
    /// Emitted when the heartbeat wakes up and wants to trigger an agent turn.
    #[serde(rename = "wake")]
    Wake {
        /// The prompt to send to the agent.
        prompt: String,
        /// Where to send the results.
        target: DeliveryTarget,
        /// Optional model override.
        #[serde(skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// Maximum characters for the response.
        #[serde(rename = "ackMaxChars")]
        ack_max_chars: usize,
    },
    /// Emitted when the agent acknowledges the heartbeat with a response.
    #[serde(rename = "ack")]
    Ack {
        /// The content of the agent's response.
        content: String,
        /// Whether the response was truncated.
        truncated: bool,
        /// The target that was used for delivery.
        #[serde(skip_serializing_if = "Option::is_none")]
        target: Option<String>,
    },
    /// Emitted when an async command execution completes.
    #[serde(rename = "execComplete")]
    ExecComplete {
        /// The output of the command.
        output: String,
        /// Whether the command succeeded.
        success: bool,
        /// The command that was executed.
        #[serde(skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
    /// Emitted when the heartbeat status changes.
    #[serde(rename = "status")]
    Status {
        /// Whether the heartbeat is now enabled.
        enabled: bool,
        /// The current interval.
        interval_secs: u64,
    },
    /// Emitted when a heartbeat tick occurs (for monitoring).
    #[serde(rename = "tick")]
    Tick {
        /// Timestamp of the tick.
        ts: u64,
        /// Whether this tick resulted in a wake (within active hours and enabled).
        woke: bool,
    },
}

impl HeartbeatEvent {
    /// Create a new wake event from config.
    pub fn wake(
        prompt: String,
        target: DeliveryTarget,
        model: Option<String>,
        ack_max_chars: usize,
    ) -> Self {
        Self::Wake {
            prompt,
            target,
            model,
            ack_max_chars,
        }
    }

    /// Create a new ack event.
    pub fn ack(content: String, truncated: bool, target: Option<String>) -> Self {
        Self::Ack {
            content,
            truncated,
            target,
        }
    }

    /// Create a new exec complete event.
    pub fn exec_complete(output: String, success: bool, command: Option<String>) -> Self {
        Self::ExecComplete {
            output,
            success,
            command,
        }
    }

    /// Create a new status event.
    pub fn status(enabled: bool, interval_secs: u64) -> Self {
        Self::Status {
            enabled,
            interval_secs,
        }
    }

    /// Create a new tick event.
    pub fn tick(ts: u64, woke: bool) -> Self {
        Self::Tick { ts, woke }
    }

    /// Get the event kind as a string.
    pub fn kind(&self) -> &'static str {
        match self {
            HeartbeatEvent::Wake { .. } => "wake",
            HeartbeatEvent::Ack { .. } => "ack",
            HeartbeatEvent::ExecComplete { .. } => "execComplete",
            HeartbeatEvent::Status { .. } => "status",
            HeartbeatEvent::Tick { .. } => "tick",
        }
    }
}

/// Event envelope for broadcast to connections.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeartbeatEventEnvelope {
    /// The event type (for frame routing).
    pub event: String,
    /// The timestamp of the event.
    pub ts: u64,
    /// The payload (the actual event).
    pub payload: HeartbeatEvent,
}

impl HeartbeatEventEnvelope {
    /// Create a new event envelope.
    pub fn new(payload: HeartbeatEvent) -> Self {
        Self {
            event: "heartbeat".to_string(),
            ts: crate::cron::now_ms(),
            payload,
        }
    }
}

/// Result of a heartbeat wake operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeartbeatWakeResult {
    /// Whether the wake was triggered.
    pub woke: bool,
    /// Reason why wake did/didn't occur.
    pub reason: Option<String>,
    /// The run ID if an agent turn was spawned.
    pub run_id: Option<String>,
}

impl HeartbeatWakeResult {
    /// Create a successful wake result.
    pub fn success(run_id: String) -> Self {
        Self {
            woke: true,
            reason: None,
            run_id: Some(run_id),
        }
    }

    /// Create a skipped wake result with a reason.
    pub fn skipped(reason: impl Into<String>) -> Self {
        Self {
            woke: false,
            reason: Some(reason.into()),
            run_id: None,
        }
    }

    /// Check if the wake was successful.
    pub fn is_success(&self) -> bool {
        self.woke
    }
}

/// Error types for heartbeat operations.
#[derive(Debug, thiserror::Error)]
pub enum HeartbeatError {
    #[error("heartbeat is disabled")]
    Disabled,
    #[error("not in active hours")]
    OutsideActiveHours,
    #[error("agent execution failed: {0}")]
    AgentExecution(String),
    #[error("no LLM provider configured")]
    NoProvider,
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
    #[error("delivery failed: {0}")]
    Delivery(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heartbeat::config::DeliveryTarget;

    #[test]
    fn test_event_wake() {
        let event =
            HeartbeatEvent::wake("Check tasks".to_string(), DeliveryTarget::Last, None, 1000);
        assert_eq!(event.kind(), "wake");
        match event {
            HeartbeatEvent::Wake {
                prompt,
                target,
                ack_max_chars,
                ..
            } => {
                assert_eq!(prompt, "Check tasks");
                assert!(target.is_last());
                assert_eq!(ack_max_chars, 1000);
            }
            _ => panic!("Expected Wake event"),
        }
    }

    #[test]
    fn test_event_ack() {
        let event =
            HeartbeatEvent::ack("Response".to_string(), false, Some("#general".to_string()));
        assert_eq!(event.kind(), "ack");
        match event {
            HeartbeatEvent::Ack {
                content,
                truncated,
                target,
            } => {
                assert_eq!(content, "Response");
                assert!(!truncated);
                assert_eq!(target, Some("#general".to_string()));
            }
            _ => panic!("Expected Ack event"),
        }
    }

    #[test]
    fn test_event_exec_complete() {
        let event =
            HeartbeatEvent::exec_complete("output".to_string(), true, Some("ls".to_string()));
        assert_eq!(event.kind(), "execComplete");
        match event {
            HeartbeatEvent::ExecComplete {
                output,
                success,
                command,
            } => {
                assert_eq!(output, "output");
                assert!(success);
                assert_eq!(command, Some("ls".to_string()));
            }
            _ => panic!("Expected ExecComplete event"),
        }
    }

    #[test]
    fn test_wake_result() {
        let success = HeartbeatWakeResult::success("run-123".to_string());
        assert!(success.is_success());
        assert_eq!(success.run_id, Some("run-123".to_string()));

        let skipped = HeartbeatWakeResult::skipped("outside hours");
        assert!(!skipped.is_success());
        assert_eq!(skipped.reason, Some("outside hours".to_string()));
    }

    #[test]
    fn test_event_envelope() {
        let event = HeartbeatEvent::status(true, 300);
        let envelope = HeartbeatEventEnvelope::new(event);
        assert_eq!(envelope.event, "heartbeat");
        assert!(envelope.ts > 0);
    }
}
