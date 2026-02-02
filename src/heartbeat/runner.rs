//! Heartbeat runner.
//!
//! The core heartbeat loop that periodically wakes the agent
//! and triggers agent turns based on configuration.

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Local, NaiveTime};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::heartbeat::config::{HeartbeatConfig, HeartbeatStatus, TimeOfDay};
use crate::heartbeat::events::{HeartbeatEvent, HeartbeatWakeResult};
use crate::heartbeat::HeartbeatError;
use crate::server::ws::WsServerState;

/// The heartbeat runner manages the periodic wake schedule.
pub struct HeartbeatRunner {
    /// Current configuration.
    config: Mutex<HeartbeatConfig>,
    /// When the last heartbeat was triggered.
    last_delivery: Mutex<Option<Instant>>,
    /// When the next heartbeat should occur.
    next_scheduled: Mutex<Option<Instant>>,
    /// Event channel for observers.
    event_tx: Mutex<Option<mpsc::UnboundedSender<HeartbeatEvent>>>,
    /// Track if the runner is currently processing a wake.
    is_processing: Mutex<bool>,
}

impl std::fmt::Debug for HeartbeatRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeartbeatRunner")
            .field("config", &self.config)
            .field("last_delivery", &self.last_delivery)
            .field("next_scheduled", &self.next_scheduled)
            .field("is_processing", &self.is_processing)
            .finish()
    }
}

/// Internal state for the heartbeat loop.
#[derive(Debug, Clone)]
struct HeartbeatLoopState {
    config: HeartbeatConfig,
    next_wake: Instant,
}

impl HeartbeatRunner {
    /// Create a new heartbeat runner with the given configuration.
    pub fn new(config: HeartbeatConfig) -> Self {
        let next_wake = Instant::now() + config.every;
        Self {
            config: Mutex::new(config),
            last_delivery: Mutex::new(None),
            next_scheduled: Mutex::new(Some(next_wake)),
            event_tx: Mutex::new(None),
            is_processing: Mutex::new(false),
        }
    }

    /// Create a new heartbeat runner with default configuration.
    pub fn default() -> Self {
        Self::new(HeartbeatConfig::default())
    }

    /// Set the event channel for emitting heartbeat events.
    pub fn with_event_channel(self, tx: mpsc::UnboundedSender<HeartbeatEvent>) -> Self {
        *self.event_tx.lock() = Some(tx);
        self
    }

    /// Get a copy of the current configuration.
    pub fn config(&self) -> HeartbeatConfig {
        self.config.lock().clone()
    }

    /// Update the configuration with a patch.
    pub fn update_config(&self, patch: crate::heartbeat::config::HeartbeatConfigPatch) {
        let mut config = self.config.lock();
        patch.apply(&mut *config);

        // Recalculate next scheduled time based on new interval
        let now = Instant::now();
        let next_wake = now + config.every;
        let interval_secs = config.every.as_secs();
        let is_enabled = config.enabled;
        *self.next_scheduled.lock() = Some(next_wake);

        // Emit status event
        drop(config);
        self.emit_event(HeartbeatEvent::status(is_enabled, interval_secs));
    }

    /// Replace the entire configuration.
    pub fn set_config(&self, config: HeartbeatConfig) {
        let was_enabled = self.config.lock().enabled;
        let interval_secs = config.every.as_secs();
        let every = config.every;
        *self.config.lock() = config;
        let is_enabled = self.config.lock().enabled;

        // Update next scheduled time
        let now = Instant::now();
        let next_wake = now + every;
        *self.next_scheduled.lock() = Some(next_wake);

        // Emit event if status changed
        if was_enabled != is_enabled {
            self.emit_event(HeartbeatEvent::status(is_enabled, interval_secs));
        }
    }

    /// Check if the heartbeat is currently enabled.
    pub fn is_enabled(&self) -> bool {
        self.config.lock().enabled
    }

    /// Check if currently in active hours.
    pub fn is_in_active_hours(&self) -> bool {
        let config = self.config.lock();
        is_in_active_hours(config.active_hours.as_ref())
    }

    /// Check if a heartbeat is due.
    pub fn is_due(&self) -> bool {
        if !self.is_enabled() {
            return false;
        }

        if !self.is_in_active_hours() {
            return false;
        }

        let next_scheduled = *self.next_scheduled.lock();
        if let Some(next) = next_scheduled {
            return Instant::now() >= next;
        }

        false
    }

    /// Get the current status.
    pub fn status(&self) -> HeartbeatStatus {
        let config = self.config.lock();
        let now = Instant::now();
        let last_delivery = *self.last_delivery.lock();
        let next_scheduled = *self.next_scheduled.lock();

        let now_ms = crate::cron::now_ms();
        let last_heartbeat_at = last_delivery.map(|i| {
            let elapsed = i.elapsed().as_millis() as u64;
            now_ms.saturating_sub(elapsed)
        });
        let next_heartbeat_at = next_scheduled.map(|i| {
            let until = if i > now {
                i.duration_since(now).as_millis() as u64
            } else {
                0
            };
            now_ms + until
        });

        HeartbeatStatus {
            enabled: config.enabled,
            interval_secs: config.every.as_secs(),
            prompt: config.prompt.clone(),
            target: config.target.clone(),
            in_active_hours: self.is_in_active_hours(),
            last_heartbeat_at,
            next_heartbeat_at,
        }
    }

    /// Manually trigger a heartbeat wake.
    pub async fn wake(
        &self,
        state: Arc<WsServerState>,
    ) -> Result<HeartbeatWakeResult, HeartbeatError> {
        if !self.is_enabled() {
            return Ok(HeartbeatWakeResult::skipped("heartbeat disabled"));
        }

        // Check if already processing
        {
            let mut is_processing = self.is_processing.lock();
            if *is_processing {
                return Ok(HeartbeatWakeResult::skipped("already processing"));
            }
            *is_processing = true;
        }

        // Process the wake and ensure we reset the flag
        let result = self.do_wake(state).await;
        *self.is_processing.lock() = false;
        result
    }

    /// Internal wake implementation.
    async fn do_wake(
        &self,
        state: Arc<WsServerState>,
    ) -> Result<HeartbeatWakeResult, HeartbeatError> {
        // Extract config values while holding the lock, then release it
        let (prompt, target, model, ack_max_chars, every) = {
            let config = self.config.lock();
            (
                config.prompt.clone(),
                config.target.clone(),
                config.model.clone(),
                config.ack_max_chars,
                config.every,
            )
        };

        let now = Instant::now();

        // Update last delivery and schedule next
        *self.last_delivery.lock() = Some(now);
        *self.next_scheduled.lock() = Some(now + every);

        // Build the wake event
        let event = HeartbeatEvent::Wake {
            prompt,
            target,
            model,
            ack_max_chars,
        };

        // Emit the wake event
        self.emit_event(event.clone());

        // Execute the wake
        let result = self.execute_wake(event, state).await;

        // Emit tick event
        self.emit_event(HeartbeatEvent::tick(crate::cron::now_ms(), result.is_ok()));

        result
    }

    /// Execute the wake by triggering an agent turn.
    async fn execute_wake(
        &self,
        event: HeartbeatEvent,
        state: Arc<WsServerState>,
    ) -> Result<HeartbeatWakeResult, HeartbeatError> {
        let HeartbeatEvent::Wake {
            prompt,
            target: _,
            model,
            ack_max_chars: _,
        } = event
        else {
            return Err(HeartbeatError::InvalidConfig(
                "expected wake event".to_string(),
            ));
        };

        // Get LLM provider
        let provider = state
            .llm_provider()
            .cloned()
            .ok_or(HeartbeatError::NoProvider)?;

        // Create a session key for heartbeat
        let session_key = "heartbeat:main".to_string();
        let run_id = uuid::Uuid::new_v4().to_string();

        // Ensure session exists
        let session = state
            .session_store()
            .get_or_create_session(&session_key, crate::sessions::SessionMetadata::default())
            .map_err(|e| HeartbeatError::AgentExecution(format!("session error: {e}")))?;

        // Append the heartbeat prompt as a system message
        let msg = crate::sessions::ChatMessage::system(&session.id, &prompt);
        state
            .session_store()
            .append_message(msg)
            .map_err(|e| HeartbeatError::AgentExecution(format!("message error: {e}")))?;

        // Build agent config
        let agent_config = crate::agent::AgentConfig {
            model: model.unwrap_or_else(|| crate::agent::DEFAULT_MODEL.to_string()),
            deliver: true,
            ..Default::default()
        };

        // Register the agent run
        let cancel_token = tokio_util::sync::CancellationToken::new();
        {
            use crate::server::ws::{AgentRunRegistry, AgentRunStatus};
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            let mut registry = state.agent_run_registry.lock();
            registry.register(crate::server::ws::AgentRun {
                run_id: run_id.clone(),
                session_key: session_key.clone(),
                status: AgentRunStatus::Queued,
                message: prompt,
                response: String::new(),
                error: None,
                created_at: now,
                started_at: None,
                completed_at: None,
                cancel_token: cancel_token.clone(),
                waiters: Vec::new(),
            });
        }

        // Spawn the agent run
        crate::agent::spawn_run(
            run_id.clone(),
            session_key,
            agent_config,
            state,
            provider,
            cancel_token,
            None,
        );

        Ok(HeartbeatWakeResult::success(run_id))
    }

    /// Run the heartbeat loop.
    ///
    /// This should be spawned as a background task. It periodically checks
    /// if a heartbeat is due and triggers the wake if so.
    pub async fn run(
        &self,
        state: Arc<WsServerState>,
        mut shutdown: tokio::sync::watch::Receiver<bool>,
    ) {
        // Initial delay before first check
        let mut ticker = tokio::time::interval(Duration::from_secs(10));

        loop {
            tokio::select! {
                _ = ticker.tick() => {}
                _ = shutdown.changed() => break,
            }

            if *shutdown.borrow() {
                break;
            }

            // Check if heartbeat is due
            if self.is_due() {
                match self.wake(state.clone()).await {
                    Ok(result) => {
                        if result.woke {
                            tracing::info!(
                                run_id = %result.run_id.as_deref().unwrap_or("unknown"),
                                "heartbeat wake triggered"
                            );
                        } else {
                            tracing::debug!(
                                reason = %result.reason.as_deref().unwrap_or("unknown"),
                                "heartbeat wake skipped"
                            );
                        }
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "heartbeat wake failed");
                    }
                }
            }
        }

        tracing::info!("heartbeat runner shutting down");
    }

    /// Emit an event to the event channel if configured.
    fn emit_event(&self, event: HeartbeatEvent) {
        if let Some(tx) = self.event_tx.lock().as_ref() {
            let _ = tx.send(event);
        }
    }
}

impl Default for HeartbeatRunner {
    fn default() -> Self {
        Self::default()
    }
}

/// Check if the current time is within active hours.
fn is_in_active_hours(active_hours: Option<&(TimeOfDay, TimeOfDay)>) -> bool {
    let Some((start, end)) = active_hours else {
        // No active hours means always active
        return true;
    };

    let now = Local::now();
    let current_time = now.time();
    let start_time = start.to_naive_time();
    let end_time = end.to_naive_time();

    // Handle cases where the time window spans midnight
    if start_time <= end_time {
        // Same day window (e.g., 9:00 - 18:00)
        current_time >= start_time && current_time <= end_time
    } else {
        // Spanning midnight (e.g., 22:00 - 6:00)
        current_time >= start_time || current_time <= end_time
    }
}

/// Configuration for the heartbeat loop.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeartbeatLoopConfig {
    /// Check interval in seconds (how often to check if heartbeat is due).
    pub check_interval_secs: u64,
    /// Jitter in milliseconds (random delay to avoid thundering herd).
    pub jitter_ms: u64,
}

impl Default for HeartbeatLoopConfig {
    fn default() -> Self {
        Self {
            check_interval_secs: 10,
            jitter_ms: 1000,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heartbeat::config::{DeliveryTarget, HeartbeatConfigPatch};

    #[test]
    fn test_runner_creation() {
        let config = HeartbeatConfig::default();
        let runner = HeartbeatRunner::new(config);
        assert!(!runner.is_enabled());
    }

    #[test]
    fn test_runner_config_update() {
        let config = HeartbeatConfig::default();
        let runner = HeartbeatRunner::new(config);

        let patch = HeartbeatConfigPatch {
            enabled: Some(true),
            every: Some(Duration::from_secs(600)),
            prompt: Some("Updated prompt".to_string()),
            target: Some(DeliveryTarget::Dm),
            ack_max_chars: Some(500),
            active_hours: Some(None),
            model: Some(None),
        };

        runner.update_config(patch);

        let status = runner.status();
        assert!(status.enabled);
        assert_eq!(status.interval_secs, 600);
    }

    #[test]
    fn test_is_due_disabled() {
        let config = HeartbeatConfig::default();
        let runner = HeartbeatRunner::new(config);
        assert!(!runner.is_due());
    }

    #[test]
    fn test_active_hours_same_day() {
        let start = TimeOfDay::new(9, 0, 0).unwrap();
        let end = TimeOfDay::new(18, 0, 0).unwrap();

        // This test depends on the current time, so we just verify the function exists
        // and doesn't panic
        let _ = is_in_active_hours(Some(&(start, end)));
    }

    #[test]
    fn test_active_hours_spanning_midnight() {
        let start = TimeOfDay::new(22, 0, 0).unwrap();
        let end = TimeOfDay::new(6, 0, 0).unwrap();

        // This test depends on the current time
        let _ = is_in_active_hours(Some(&(start, end)));
    }

    #[test]
    fn test_no_active_hours() {
        assert!(is_in_active_hours(None));
    }

    #[test]
    fn test_status() {
        let config = HeartbeatConfig {
            enabled: true,
            every: Duration::from_secs(300),
            prompt: "Test".to_string(),
            target: DeliveryTarget::Last,
            ack_max_chars: 1000,
            active_hours: None,
            model: None,
        };

        let runner = HeartbeatRunner::new(config);
        let status = runner.status();

        assert!(status.enabled);
        assert_eq!(status.interval_secs, 300);
        assert_eq!(status.prompt, "Test");
        assert!(status.in_active_hours);
    }

    #[test]
    fn test_wake_result() {
        let result = HeartbeatWakeResult::success("run-123".to_string());
        assert!(result.woke);
        assert_eq!(result.run_id, Some("run-123".to_string()));

        let skipped = HeartbeatWakeResult::skipped("test reason");
        assert!(!skipped.woke);
        assert_eq!(skipped.reason, Some("test reason".to_string()));
    }
}
