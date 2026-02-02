//! Heartbeat agent integration.
//!
//! Handles the integration between the heartbeat system and the agent execution,
//! including response handling and delivery to target channels.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::heartbeat::config::DeliveryTarget;
use crate::heartbeat::events::{HeartbeatError, HeartbeatEvent};
use crate::server::ws::WsServerState;

/// Result of processing a heartbeat agent response.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeartbeatAgentResult {
    /// Whether the response was successfully processed.
    pub success: bool,
    /// The response content (potentially truncated).
    pub content: String,
    /// Whether the response was truncated.
    pub truncated: bool,
    /// The target channel the response was delivered to.
    pub target_channel: Option<String>,
    /// Error message if processing failed.
    pub error: Option<String>,
}

impl HeartbeatAgentResult {
    /// Create a successful result.
    pub fn success(content: String, target_channel: Option<String>) -> Self {
        Self {
            success: true,
            content,
            truncated: false,
            target_channel,
            error: None,
        }
    }

    /// Create a truncated result.
    pub fn truncated(content: String, target_channel: Option<String>) -> Self {
        Self {
            success: true,
            content,
            truncated: true,
            target_channel,
            error: None,
        }
    }

    /// Create a failed result.
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            success: false,
            content: String::new(),
            truncated: false,
            target_channel: None,
            error: Some(message.into()),
        }
    }
}

/// Handle a completed agent run from a heartbeat wake.
///
/// This is called when an agent run (triggered by a heartbeat) completes.
/// It handles truncating the response if needed and delivering to the target.
pub async fn handle_agent_completion(
    state: &Arc<WsServerState>,
    run_id: &str,
    _session_key: &str,
    target: &DeliveryTarget,
    ack_max_chars: usize,
) -> Result<HeartbeatAgentResult, HeartbeatError> {
    // Get the agent run result from the registry
    let (response, completed) = {
        let registry = state.agent_run_registry.lock();
        if let Some(run) = registry.get(run_id) {
            let is_completed = matches!(
                run.status,
                crate::server::ws::AgentRunStatus::Completed
                    | crate::server::ws::AgentRunStatus::Failed
                    | crate::server::ws::AgentRunStatus::Cancelled
            );
            (run.response.clone(), is_completed)
        } else {
            return Err(HeartbeatError::AgentExecution(
                "agent run not found".to_string(),
            ));
        }
    };

    if !completed {
        return Err(HeartbeatError::AgentExecution(
            "agent run not completed".to_string(),
        ));
    }

    // Truncate response if needed
    let (truncated_content, was_truncated) = if response.len() > ack_max_chars {
        let truncated = format!("{}...", &response[..ack_max_chars.saturating_sub(3)]);
        (truncated, true)
    } else {
        (response.clone(), false)
    };

    // Determine target channel
    let target_channel = resolve_target_channel(state, target, _session_key).await;

    // Deliver the response
    if let Err(e) = deliver_response(state, &truncated_content, target, &target_channel).await {
        return Ok(HeartbeatAgentResult::error(format!("delivery failed: {e}")));
    }

    // Emit ack event
    let ack_event = HeartbeatEvent::ack(
        truncated_content.clone(),
        was_truncated,
        target_channel.clone(),
    );
    emit_heartbeat_event(state, ack_event);

    let result = if was_truncated {
        HeartbeatAgentResult::truncated(truncated_content, target_channel)
    } else {
        HeartbeatAgentResult::success(truncated_content, target_channel)
    };

    Ok(result)
}

/// Resolve the target channel for delivery.
async fn resolve_target_channel(
    state: &WsServerState,
    target: &DeliveryTarget,
    _session_key: &str,
) -> Option<String> {
    match target {
        DeliveryTarget::Last => {
            // Get the last active channel from the channel registry
            // For now, we return None as the channel registry doesn't track "last active"
            // This would need to be implemented based on the specific channel system
            get_last_active_channel(state).await
        }
        DeliveryTarget::Dm => {
            // DM is a special channel type
            Some("dm".to_string())
        }
        DeliveryTarget::Channel { id } => Some(id.clone()),
    }
}

/// Get the last active channel from the system.
async fn get_last_active_channel(state: &WsServerState) -> Option<String> {
    // Check for recent sessions that might indicate active channels
    match state
        .session_store()
        .list_sessions(crate::sessions::SessionFilter::new())
    {
        Ok(sessions) => {
            // Find the most recently updated session
            let most_recent = sessions.iter().max_by_key(|s| s.updated_at);
            most_recent.map(|s| s.session_key.clone())
        }
        Err(_) => None,
    }
}

/// Deliver a response to the target channel.
async fn deliver_response(
    state: &WsServerState,
    content: &str,
    target: &DeliveryTarget,
    target_channel: &Option<String>,
) -> Result<(), HeartbeatError> {
    match target {
        DeliveryTarget::Last | DeliveryTarget::Channel { .. } => {
            // Try to deliver via the channel registry if available
            if let Some(channel_id) = target_channel {
                deliver_to_channel(state, channel_id, content).await?;
            } else {
                // No target channel available - log a warning
                tracing::warn!("no target channel available for heartbeat delivery");
            }
        }
        DeliveryTarget::Dm => {
            // Deliver as a DM
            if let Some(channel_id) = target_channel {
                deliver_to_dm(state, channel_id, content).await?;
            }
        }
    }

    Ok(())
}

/// Deliver a message to a channel.
async fn deliver_to_channel(
    state: &WsServerState,
    channel_id: &str,
    content: &str,
) -> Result<(), HeartbeatError> {
    // Get the channel registry
    let registry = state.channel_registry();

    // Try to find the channel
    let channel = registry.get(channel_id);

    if channel.is_none() {
        return Err(HeartbeatError::Delivery(format!(
            "channel not found: {}",
            channel_id
        )));
    }

    // Use the message pipeline if available
    use crate::messages::outbound::{MessageContent, OutboundContext, OutboundMessage};

    let message = OutboundMessage::new(
        channel_id.to_string(),
        MessageContent::text(content.to_string()),
    );

    // Send via pipeline
    let pipeline = state.message_pipeline();
    let context = OutboundContext::default();
    let _ = pipeline.queue(message, context);

    Ok(())
}

/// Deliver a message as a DM.
async fn deliver_to_dm(
    state: &WsServerState,
    user_id: &str,
    content: &str,
) -> Result<(), HeartbeatError> {
    // Similar to channel delivery but marks as DM
    use crate::messages::outbound::{MessageContent, OutboundContext, OutboundMessage};

    let message = OutboundMessage::new(
        format!("dm:{}", user_id),
        MessageContent::text(content.to_string()),
    );

    let pipeline = state.message_pipeline();
    let context = OutboundContext::default();
    let _ = pipeline.queue(message, context);

    Ok(())
}

/// Emit a heartbeat event to all connected clients.
fn emit_heartbeat_event(_state: &WsServerState, event: HeartbeatEvent) {
    // Create the event envelope
    let envelope = crate::heartbeat::events::HeartbeatEventEnvelope::new(event);

    // For now, just log the event
    // In production, this should use the proper broadcast mechanism
    match serde_json::to_string(&envelope) {
        Ok(json) => {
            tracing::debug!(event = %json, "heartbeat event emitted");
        }
        Err(e) => {
            tracing::warn!(error = %e, "failed to serialize heartbeat event");
        }
    }
}

/// Handle an EXEC event completion notification.
///
/// This is called when an async command (like a long-running exec)
/// completes and we want to notify the user.
pub async fn handle_exec_completion(
    state: &Arc<WsServerState>,
    command: &str,
    output: &str,
    success: bool,
    target: &DeliveryTarget,
) -> Result<(), HeartbeatError> {
    // Create a notification message
    let status_emoji = if success { "✅" } else { "❌" };
    let message = format!(
        "{} Command completed: `{}`\n```\n{}\n```",
        status_emoji,
        command,
        if output.len() > 500 {
            format!("{}...", &output[..497])
        } else {
            output.to_string()
        }
    );

    // Deliver the notification
    let target_channel = resolve_target_channel(state, target, "heartbeat:exec").await;

    if let Err(e) = deliver_response(state, &message, target, &target_channel).await {
        return Err(HeartbeatError::Delivery(format!(
            "exec notification failed: {e}"
        )));
    }

    // Emit exec complete event
    let exec_event =
        HeartbeatEvent::exec_complete(output.to_string(), success, Some(command.to_string()));
    emit_heartbeat_event(state, exec_event);

    Ok(())
}

/// Track the status of a heartbeat-triggered agent run.
#[derive(Debug, Clone)]
pub struct HeartbeatAgentTracker {
    /// The run ID being tracked.
    pub run_id: String,
    /// The target for delivery.
    pub target: DeliveryTarget,
    /// Maximum characters for the response.
    pub ack_max_chars: usize,
    /// When the run was started.
    pub started_at: u64,
}

impl HeartbeatAgentTracker {
    /// Create a new tracker.
    pub fn new(run_id: String, target: DeliveryTarget, ack_max_chars: usize) -> Self {
        Self {
            run_id,
            target,
            ack_max_chars,
            started_at: crate::cron::now_ms(),
        }
    }

    /// Check if this tracker matches a completed run.
    pub fn matches(&self, run_id: &str) -> bool {
        self.run_id == run_id
    }
}

/// Registry for tracking active heartbeat agent runs.
#[derive(Debug, Default)]
pub struct HeartbeatAgentRegistry {
    trackers: Vec<HeartbeatAgentTracker>,
}

impl HeartbeatAgentRegistry {
    /// Create a new empty registry.
    pub fn new() -> Self {
        Self {
            trackers: Vec::new(),
        }
    }

    /// Register a new tracker.
    pub fn register(&mut self, tracker: HeartbeatAgentTracker) {
        self.trackers.push(tracker);
    }

    /// Remove and return a tracker by run ID.
    pub fn remove(&mut self, run_id: &str) -> Option<HeartbeatAgentTracker> {
        let idx = self.trackers.iter().position(|t| t.matches(run_id))?;
        Some(self.trackers.remove(idx))
    }

    /// Get the number of active trackers.
    pub fn len(&self) -> usize {
        self.trackers.len()
    }

    /// Check if there are no trackers.
    pub fn is_empty(&self) -> bool {
        self.trackers.is_empty()
    }

    /// Clean up old trackers (older than a threshold).
    pub fn cleanup_old(&mut self, max_age_ms: u64) {
        let now = crate::cron::now_ms();
        self.trackers.retain(|t| {
            let age = now.saturating_sub(t.started_at);
            age < max_age_ms
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_heartbeat_agent_result() {
        let success =
            HeartbeatAgentResult::success("Hello".to_string(), Some("#general".to_string()));
        assert!(success.success);
        assert!(!success.truncated);
        assert_eq!(success.target_channel, Some("#general".to_string()));

        let error = HeartbeatAgentResult::error("test error");
        assert!(!error.success);
        assert!(error.error.is_some());
    }

    #[test]
    fn test_heartbeat_agent_tracker() {
        let tracker = HeartbeatAgentTracker::new("run-123".to_string(), DeliveryTarget::Last, 1000);
        assert!(tracker.matches("run-123"));
        assert!(!tracker.matches("run-456"));
    }

    #[test]
    fn test_heartbeat_agent_registry() {
        let mut registry = HeartbeatAgentRegistry::new();
        assert!(registry.is_empty());

        let tracker = HeartbeatAgentTracker::new("run-123".to_string(), DeliveryTarget::Last, 1000);
        registry.register(tracker);
        assert_eq!(registry.len(), 1);

        let removed = registry.remove("run-123");
        assert!(removed.is_some());
        assert!(registry.is_empty());

        let not_found = registry.remove("run-456");
        assert!(not_found.is_none());
    }

    #[test]
    fn test_delivery_target_resolution() {
        assert!(DeliveryTarget::Last.is_last());
        assert!(DeliveryTarget::Dm.is_dm());
        assert_eq!(
            DeliveryTarget::Channel {
                id: "test".to_string()
            }
            .channel_id(),
            Some("test")
        );
    }
}
