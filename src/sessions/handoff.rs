//! Session handoff between channels
//!
//! Provides support for preserving conversation context when switching
//! between channels (e.g., voice to WhatsApp). Tracks channel preferences
//! and handoff history for seamless cross-channel conversations.

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Arc;
use uuid::Uuid;

/// Maximum number of handoff events to retain per session
const MAX_HANDOFF_HISTORY: usize = 20;

/// Reason for channel handoff
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandoffReason {
    /// User explicitly requested to switch channels
    UserRequested,
    /// Voice call ended, switching to text
    CallEnded,
    /// Starting a voice call, switching from text
    CallStarted,
    /// Channel became unavailable
    ChannelUnavailable,
    /// System triggered handoff (e.g., load balancing)
    SystemLoadBalancing,
    /// User preference changed
    PreferenceChange,
    /// Scheduled channel switch
    Scheduled,
    /// Other reason
    Other(String),
}

/// A single handoff event between channels
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoffEvent {
    /// Unique handoff ID
    pub id: String,
    /// Session ID this handoff belongs to
    pub session_id: String,
    /// Channel we came from
    pub from_channel: String,
    /// Channel we went to
    pub to_channel: String,
    /// Why the handoff occurred
    pub reason: HandoffReason,
    /// Timestamp of handoff (Unix ms)
    pub timestamp: i64,
    /// Whether handoff was successful
    pub successful: bool,
    /// Optional message count transferred
    pub messages_transferred: Option<usize>,
    /// Additional context or notes
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

impl HandoffEvent {
    /// Create a new handoff event
    pub fn new(
        session_id: impl Into<String>,
        from_channel: impl Into<String>,
        to_channel: impl Into<String>,
        reason: HandoffReason,
    ) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            session_id: session_id.into(),
            from_channel: from_channel.into(),
            to_channel: to_channel.into(),
            reason,
            timestamp: now_millis(),
            successful: true,
            messages_transferred: None,
            notes: None,
        }
    }

    /// Mark handoff as unsuccessful
    pub fn with_failure(mut self, notes: impl Into<String>) -> Self {
        self.successful = false;
        self.notes = Some(notes.into());
        self
    }

    /// Set message count transferred
    pub fn with_messages(mut self, count: usize) -> Self {
        self.messages_transferred = Some(count);
        self
    }

    /// Set additional notes
    pub fn with_notes(mut self, notes: impl Into<String>) -> Self {
        self.notes = Some(notes.into());
        self
    }
}

/// User's channel preferences for a session
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChannelPreferences {
    /// The user's preferred channel for responses
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_channel: Option<String>,
    /// Backup channel if preferred is unavailable
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backup_channel: Option<String>,
    /// Channels the user has used for this session
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_channels: Vec<String>,
    /// Last channel the user communicated from
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_active_channel: Option<String>,
    /// Whether to allow automatic channel switching
    #[serde(default)]
    pub auto_handoff_enabled: bool,
    /// Channel-specific settings (channel_id -> settings)
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub channel_settings: serde_json::Value,
}

impl ChannelPreferences {
    /// Create new empty preferences
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the preferred channel
    pub fn with_preferred_channel(mut self, channel: impl Into<String>) -> Self {
        self.preferred_channel = Some(channel.into());
        self
    }

    /// Set the backup channel
    pub fn with_backup_channel(mut self, channel: impl Into<String>) -> Self {
        self.backup_channel = Some(channel.into());
        self
    }

    /// Record that a channel was used
    pub fn record_channel_usage(&mut self, channel: &str) {
        if !self.used_channels.contains(&channel.to_string()) {
            self.used_channels.push(channel.to_string());
        }
        self.last_active_channel = Some(channel.to_string());
    }

    /// Check if a channel is available for handoff
    pub fn is_channel_available(&self, channel: &str) -> bool {
        self.used_channels.contains(&channel.to_string())
    }

    /// Get the best channel to use (preferred, then backup, then last active)
    pub fn get_best_channel(&self) -> Option<&str> {
        self.preferred_channel
            .as_deref()
            .or(self.backup_channel.as_deref())
            .or(self.last_active_channel.as_deref())
    }
}

/// Service for managing session handoffs between channels
#[derive(Debug, Default)]
pub struct SessionHandoffService {
    /// Thread-safe storage of channel preferences by user ID
    preferences: RwLock<std::collections::HashMap<String, ChannelPreferences>>,
    /// Handoff history by session ID
    handoff_history: RwLock<std::collections::HashMap<String, VecDeque<HandoffEvent>>>,
}

impl SessionHandoffService {
    /// Create a new handoff service
    pub fn new() -> Self {
        Self {
            preferences: RwLock::new(std::collections::HashMap::new()),
            handoff_history: RwLock::new(std::collections::HashMap::new()),
        }
    }

    /// Get channel preferences for a user
    pub fn get_preferences(&self, user_id: &str) -> Option<ChannelPreferences> {
        self.preferences.read().get(user_id).cloned()
    }

    /// Set channel preferences for a user
    pub fn set_preferences(&self, user_id: &str, preferences: ChannelPreferences) {
        self.preferences
            .write()
            .insert(user_id.to_string(), preferences);
    }

    /// Update channel preferences for a user
    pub fn update_preferences<F>(&self, user_id: &str, f: F)
    where
        F: FnOnce(&mut ChannelPreferences),
    {
        let mut preferences = self.preferences.write();
        let prefs = preferences.entry(user_id.to_string()).or_default();
        f(prefs);
    }

    /// Record a handoff event for a session
    pub fn record_handoff(&self, event: HandoffEvent) {
        let session_id = event.session_id.clone();
        let mut history = self.handoff_history.write();
        let events = history.entry(session_id).or_default();

        // Add new event
        events.push_back(event);

        // Trim to max history
        while events.len() > MAX_HANDOFF_HISTORY {
            events.pop_front();
        }
    }

    /// Get handoff history for a session
    pub fn get_handoff_history(&self, session_id: &str) -> Vec<HandoffEvent> {
        self.handoff_history
            .read()
            .get(session_id)
            .map(|e| e.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Get recent handoffs (last N events across all sessions)
    pub fn get_recent_handoffs(&self, limit: usize) -> Vec<HandoffEvent> {
        let history = self.handoff_history.read();
        let mut all_events: Vec<_> = history.values().flat_map(|e| e.iter()).cloned().collect();
        all_events.sort_by_key(|e| std::cmp::Reverse(e.timestamp));
        all_events.into_iter().take(limit).collect()
    }

    /// Perform a handoff from one channel to another
    ///
    /// Returns the handoff event created.
    pub fn perform_handoff(
        &self,
        session_id: &str,
        user_id: &str,
        from_channel: &str,
        to_channel: &str,
        reason: HandoffReason,
        messages_transferred: Option<usize>,
    ) -> HandoffEvent {
        // Record channel usage for both channels
        self.update_preferences(user_id, |prefs| {
            prefs.record_channel_usage(from_channel);
            prefs.record_channel_usage(to_channel);
            // Set preferred channel to the target channel
            prefs.preferred_channel = Some(to_channel.to_string());
        });

        // Create handoff event
        let event = HandoffEvent::new(session_id, from_channel, to_channel, reason)
            .with_messages(messages_transferred.unwrap_or(0));

        // Record in history
        self.record_handoff(event.clone());

        event
    }

    /// Suggest a channel for a user based on preferences and history
    pub fn suggest_channel(&self, user_id: &str) -> Option<String> {
        self.get_preferences(user_id)
            .and_then(|p| p.get_best_channel().map(|s| s.to_string()))
    }

    /// Clear all preferences and history (for testing or reset)
    pub fn clear(&self) {
        self.preferences.write().clear();
        self.handoff_history.write().clear();
    }
}

/// Get current time in milliseconds since Unix epoch
fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_handoff_event_creation() {
        let event = HandoffEvent::new("session-123", "voice", "whatsapp", HandoffReason::CallEnded);

        assert_eq!(event.session_id, "session-123");
        assert_eq!(event.from_channel, "voice");
        assert_eq!(event.to_channel, "whatsapp");
        assert_eq!(event.reason, HandoffReason::CallEnded);
        assert!(event.successful);
        assert!(event.id.starts_with("handoff-"));
    }

    #[test]
    fn test_handoff_event_with_failure() {
        let event = HandoffEvent::new("session-123", "voice", "whatsapp", HandoffReason::CallEnded)
            .with_failure("Connection timeout");

        assert!(!event.successful);
        assert_eq!(event.notes, Some("Connection timeout".to_string()));
    }

    #[test]
    fn test_channel_preferences_record_usage() {
        let mut prefs = ChannelPreferences::new();
        prefs.record_channel_usage("whatsapp");
        prefs.record_channel_usage("voice");

        assert_eq!(prefs.used_channels.len(), 2);
        assert_eq!(prefs.last_active_channel, Some("voice".to_string()));
    }

    #[test]
    fn test_channel_preferences_get_best_channel() {
        let prefs = ChannelPreferences::new()
            .with_preferred_channel("whatsapp")
            .with_backup_channel("voice");

        assert_eq!(prefs.get_best_channel(), Some("whatsapp"));
    }

    #[test]
    fn test_channel_preferences_no_duplicates() {
        let mut prefs = ChannelPreferences::new();
        prefs.record_channel_usage("whatsapp");
        prefs.record_channel_usage("whatsapp");

        assert_eq!(prefs.used_channels.len(), 1);
    }

    #[test]
    fn test_session_handoff_service_record_handoff() {
        let service = SessionHandoffService::new();

        let event = HandoffEvent::new(
            "session-123",
            "voice",
            "whatsapp",
            HandoffReason::UserRequested,
        );
        service.record_handoff(event.clone());

        let history = service.get_handoff_history("session-123");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].from_channel, "voice");
        assert_eq!(history[0].to_channel, "whatsapp");
    }

    #[test]
    fn test_session_handoff_service_perform_handoff() {
        let service = SessionHandoffService::new();

        let event = service.perform_handoff(
            "session-123",
            "user-456",
            "voice",
            "whatsapp",
            HandoffReason::CallEnded,
            Some(5),
        );

        assert_eq!(event.from_channel, "voice");
        assert_eq!(event.to_channel, "whatsapp");
        assert_eq!(event.messages_transferred, Some(5));

        // Check preferences were updated
        let prefs = service.get_preferences("user-456").unwrap();
        assert_eq!(prefs.preferred_channel, Some("whatsapp".to_string()));
        assert!(prefs.used_channels.contains(&"voice".to_string()));
        assert!(prefs.used_channels.contains(&"whatsapp".to_string()));
    }

    #[test]
    fn test_session_handoff_service_handoff_history_limit() {
        let service = SessionHandoffService::new();

        for i in 0..25 {
            let event = HandoffEvent::new(
                "session-123",
                format!("channel-{}", i),
                format!("channel-{}", i + 1),
                HandoffReason::Other(format!("handoff-{}", i)),
            );
            service.record_handoff(event);
        }

        let history = service.get_handoff_history("session-123");
        assert_eq!(history.len(), MAX_HANDOFF_HISTORY);
    }

    #[test]
    fn test_session_handoff_service_suggest_channel() {
        let service = SessionHandoffService::new();

        // No preferences yet
        assert!(service.suggest_channel("user-123").is_none());

        // Set preferences
        service.set_preferences(
            "user-123",
            ChannelPreferences::new().with_preferred_channel("whatsapp"),
        );

        assert_eq!(
            service.suggest_channel("user-123"),
            Some("whatsapp".to_string())
        );
    }

    #[test]
    fn test_session_handoff_service_clear() {
        let service = SessionHandoffService::new();

        service.set_preferences("user-123", ChannelPreferences::new());
        service.record_handoff(HandoffEvent::new(
            "session-123",
            "a",
            "b",
            HandoffReason::Other("test".to_string()),
        ));

        service.clear();

        assert!(service.get_preferences("user-123").is_none());
        assert!(service.get_handoff_history("session-123").is_empty());
    }
}
