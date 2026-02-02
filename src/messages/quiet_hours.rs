//! Quiet hours and do-not-disturb support
//!
//! Provides configuration and checking for quiet hours (do-not-disturb windows).
//! Messages can be queued for later delivery during quiet hours unless they
//! are marked as urgent or emergency.

use chrono::{Datelike, Local, NaiveTime};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Days of the week for scheduling quiet hours
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DayOfWeek {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl DayOfWeek {
    /// Get all days of the week
    pub fn all() -> Vec<Self> {
        vec![
            Self::Monday,
            Self::Tuesday,
            Self::Wednesday,
            Self::Thursday,
            Self::Friday,
            Self::Saturday,
            Self::Sunday,
        ]
    }

    /// Get today's day of week
    pub fn today() -> Self {
        match Local::now().weekday() {
            chrono::Weekday::Mon => Self::Monday,
            chrono::Weekday::Tue => Self::Tuesday,
            chrono::Weekday::Wed => Self::Wednesday,
            chrono::Weekday::Thu => Self::Thursday,
            chrono::Weekday::Fri => Self::Friday,
            chrono::Weekday::Sat => Self::Saturday,
            chrono::Weekday::Sun => Self::Sunday,
        }
    }

    /// Convert to chrono weekday
    pub fn to_chrono(&self) -> chrono::Weekday {
        match self {
            Self::Monday => chrono::Weekday::Mon,
            Self::Tuesday => chrono::Weekday::Tue,
            Self::Wednesday => chrono::Weekday::Wed,
            Self::Thursday => chrono::Weekday::Thu,
            Self::Friday => chrono::Weekday::Fri,
            Self::Saturday => chrono::Weekday::Sat,
            Self::Sunday => chrono::Weekday::Sun,
        }
    }
}

/// A time window for quiet hours
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuietHoursWindow {
    /// Start time (HH:MM format, 24-hour)
    pub start_time: String,
    /// End time (HH:MM format, 24-hour)
    pub end_time: String,
    /// Days this window applies to
    #[serde(default)]
    pub days: Vec<DayOfWeek>,
    /// Whether this window is enabled
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_enabled() -> bool {
    true
}

impl QuietHoursWindow {
    /// Create a new quiet hours window
    pub fn new(start_time: impl Into<String>, end_time: impl Into<String>) -> Self {
        Self {
            start_time: start_time.into(),
            end_time: end_time.into(),
            days: DayOfWeek::all(),
            enabled: true,
        }
    }

    /// Set the days for this window
    pub fn with_days(mut self, days: Vec<DayOfWeek>) -> Self {
        self.days = days;
        self
    }

    /// Set whether this window is enabled
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Check if a time is within this window
    pub fn is_time_in_window(&self, time: NaiveTime) -> bool {
        if !self.enabled {
            return false;
        }

        // Parse start and end times
        let start = NaiveTime::parse_from_str(&self.start_time, "%H:%M").ok();
        let end = NaiveTime::parse_from_str(&self.end_time, "%H:%M").ok();

        match (start, end) {
            (Some(s), Some(e)) => {
                // Handle overnight windows (e.g., 22:00 to 07:00)
                if e < s {
                    time >= s || time <= e
                } else {
                    time >= s && time <= e
                }
            }
            _ => false,
        }
    }
}

/// Message priority levels
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessagePriority {
    /// Low priority - will be queued during quiet hours
    Low = 0,
    /// Normal priority - will be queued during quiet hours
    Normal = 1,
    /// High priority - bypasses quiet hours
    High = 2,
    /// Emergency - always delivered immediately, even during quiet hours
    Emergency = 3,
}

impl Default for MessagePriority {
    fn default() -> Self {
        Self::Normal
    }
}

/// User's quiet hours preferences
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QuietHoursPreferences {
    /// Quiet hours windows
    #[serde(default)]
    pub windows: Vec<QuietHoursWindow>,
    /// Default priority for messages during quiet hours
    #[serde(default)]
    pub default_priority: MessagePriority,
    /// Whether quiet hours are enabled globally
    #[serde(default = "default_enabled_true")]
    pub enabled: bool,
    /// Channel-specific overrides (channel_id -> priority)
    #[serde(default)]
    pub channel_overrides: std::collections::HashMap<String, MessagePriority>,
    /// Emergency override keywords - messages containing these are always delivered
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emergency_keywords: Vec<String>,
    /// Quiet hours timezone (leave empty to use local)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
}

fn default_enabled_true() -> bool {
    true
}

impl QuietHoursPreferences {
    /// Create new default preferences
    pub fn new() -> Self {
        Self {
            windows: Vec::new(),
            default_priority: MessagePriority::Normal,
            enabled: true,
            channel_overrides: std::collections::HashMap::new(),
            emergency_keywords: Vec::new(),
            timezone: None,
        }
    }

    /// Add a quiet hours window
    pub fn add_window(mut self, window: QuietHoursWindow) -> Self {
        self.windows.push(window);
        self
    }

    /// Set default priority
    pub fn with_default_priority(mut self, priority: MessagePriority) -> Self {
        self.default_priority = priority;
        self
    }

    /// Enable or disable quiet hours
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Add an emergency override keyword
    pub fn add_emergency_keyword(mut self, keyword: impl Into<String>) -> Self {
        self.emergency_keywords.push(keyword.into());
        self
    }

    /// Check if quiet hours are currently active
    pub fn is_quiet_hours_active(&self) -> bool {
        if !self.enabled {
            return false;
        }

        let now = Local::now();
        let current_time = now.time();
        let today = DayOfWeek::today();

        self.windows
            .iter()
            .any(|w| w.days.contains(&today) && w.is_time_in_window(current_time))
    }

    /// Get the priority for a channel (with override)
    pub fn get_channel_priority(&self, channel_id: &str) -> MessagePriority {
        self.channel_overrides
            .get(channel_id)
            .copied()
            .unwrap_or(self.default_priority)
    }

    /// Check if a message should be delivered during quiet hours
    pub fn should_deliver_during_quiet_hours(
        &self,
        priority: MessagePriority,
        message_content: Option<&str>,
    ) -> bool {
        // Emergency messages are always delivered
        if priority >= MessagePriority::High {
            return true;
        }

        // Check for emergency keywords in message content
        if let Some(content) = message_content {
            let content_lower = content.to_lowercase();
            for keyword in &self.emergency_keywords {
                if content_lower.contains(&keyword.to_lowercase()) {
                    return true;
                }
            }
        }

        false
    }
}

/// Result of checking quiet hours status
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuietHoursCheckResult {
    /// Whether quiet hours are currently active
    pub is_quiet_hours: bool,
    /// The window that is active (if any)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_window: Option<QuietHoursWindow>,
    /// When quiet hours will end (Unix timestamp)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quiet_hours_end_at: Option<i64>,
    /// Whether the message should be queued
    pub should_queue: bool,
    /// Reason for the decision
    pub reason: String,
}

/// Service for managing quiet hours and message delivery during DND
#[derive(Debug, Default)]
pub struct QuietHoursService {
    /// User preferences by user ID
    preferences: RwLock<std::collections::HashMap<String, QuietHoursPreferences>>,
    /// Global default preferences
    global_preferences: RwLock<QuietHoursPreferences>,
}

impl QuietHoursService {
    /// Create a new quiet hours service
    pub fn new() -> Self {
        let service = Self {
            preferences: RwLock::new(std::collections::HashMap::new()),
            global_preferences: RwLock::new(QuietHoursPreferences::new()),
        };

        // Set default global preferences with common quiet hours (10 PM - 7 AM)
        *service.global_preferences.write() = QuietHoursPreferences::new()
            .add_window(QuietHoursWindow::new("22:00", "07:00").with_days(DayOfWeek::all()))
            .with_enabled(true);

        service
    }

    /// Get preferences for a user, falling back to global defaults
    pub fn get_preferences(&self, user_id: &str) -> QuietHoursPreferences {
        self.preferences
            .read()
            .get(user_id)
            .cloned()
            .unwrap_or_else(|| self.global_preferences.read().clone())
    }

    /// Set preferences for a user
    pub fn set_preferences(&self, user_id: &str, preferences: QuietHoursPreferences) {
        self.preferences
            .write()
            .insert(user_id.to_string(), preferences);
    }

    /// Update preferences for a user
    pub fn update_preferences<F>(&self, user_id: &str, f: F)
    where
        F: FnOnce(&mut QuietHoursPreferences),
    {
        let mut prefs = self.preferences.write();
        let user_prefs = prefs.entry(user_id.to_string()).or_default();
        f(user_prefs);
    }

    /// Check if quiet hours are active for a user
    pub fn is_quiet_hours_active(&self, user_id: &str) -> bool {
        self.get_preferences(user_id).is_quiet_hours_active()
    }

    /// Check if a message should be delivered or queued
    pub fn check_delivery(
        &self,
        user_id: &str,
        channel_id: &str,
        priority: MessagePriority,
        message_content: Option<&str>,
    ) -> QuietHoursCheckResult {
        let prefs = self.get_preferences(user_id);
        let is_quiet = prefs.is_quiet_hours_active();
        let channel_priority = prefs.get_channel_priority(channel_id);
        let effective_priority = priority.max(channel_priority);

        if !is_quiet {
            return QuietHoursCheckResult {
                is_quiet_hours: false,
                active_window: None,
                quiet_hours_end_at: None,
                should_queue: false,
                reason: "Quiet hours are not active".to_string(),
            };
        }

        // Quiet hours are active, check if message should be delivered
        let should_deliver =
            prefs.should_deliver_during_quiet_hours(effective_priority, message_content);

        if should_deliver {
            let reason = if effective_priority >= MessagePriority::High {
                format!(
                    "Message priority {} bypasses quiet hours",
                    effective_priority as u8
                )
            } else {
                "Message content contains emergency keyword".to_string()
            };

            QuietHoursCheckResult {
                is_quiet_hours: true,
                active_window: None,      // Would need to find the active window
                quiet_hours_end_at: None, // Would need to calculate
                should_queue: false,
                reason,
            }
        } else {
            QuietHoursCheckResult {
                is_quiet_hours: true,
                active_window: None,
                quiet_hours_end_at: None,
                should_queue: true,
                reason: format!(
                    "Quiet hours active (priority {} < high threshold)",
                    effective_priority as u8
                ),
            }
        }
    }

    /// Get global default preferences
    pub fn global_preferences(&self) -> QuietHoursPreferences {
        self.global_preferences.read().clone()
    }

    /// Set global default preferences
    pub fn set_global_preferences(&self, preferences: QuietHoursPreferences) {
        *self.global_preferences.write() = preferences;
    }

    /// Clear all user preferences
    pub fn clear(&self) {
        self.preferences.write().clear();
    }
}

/// Create a shared quiet hours service
pub fn create_quiet_hours_service() -> Arc<QuietHoursService> {
    Arc::new(QuietHoursService::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quiet_hours_window_parsing() {
        let window = QuietHoursWindow::new("22:00", "07:00");
        let time = NaiveTime::parse_from_str("23:30", "%H:%M").unwrap();
        assert!(window.is_time_in_window(time));
    }

    #[test]
    fn test_quiet_hours_window_disabled() {
        let window = QuietHoursWindow::new("22:00", "07:00").with_enabled(false);
        let time = NaiveTime::parse_from_str("23:30", "%H:%M").unwrap();
        assert!(!window.is_time_in_window(time));
    }

    #[test]
    fn test_quiet_hours_window_outside_range() {
        let window = QuietHoursWindow::new("09:00", "17:00");
        let time = NaiveTime::parse_from_str("20:00", "%H:%M").unwrap();
        assert!(!window.is_time_in_window(time));
    }

    #[test]
    fn test_quiet_hours_preferences_active() {
        let prefs = QuietHoursPreferences::new()
            .add_window(QuietHoursWindow::new("00:00", "23:59"))
            .with_enabled(true);

        assert!(prefs.is_quiet_hours_active());
    }

    #[test]
    fn test_quiet_hours_preferences_disabled() {
        let prefs = QuietHoursPreferences::new()
            .add_window(QuietHoursWindow::new("00:00", "23:59"))
            .with_enabled(false);

        assert!(!prefs.is_quiet_hours_active());
    }

    #[test]
    fn test_quiet_hours_preferences_emergency_bypass() {
        let prefs = QuietHoursPreferences::new()
            .add_window(QuietHoursWindow::new("00:00", "23:59"))
            .with_enabled(true);

        assert!(prefs.should_deliver_during_quiet_hours(MessagePriority::Emergency, None));
        assert!(!prefs.should_deliver_during_quiet_hours(MessagePriority::Normal, None));
    }

    #[test]
    fn test_quiet_hours_preferences_emergency_keywords() {
        let prefs = QuietHoursPreferences::new()
            .add_window(QuietHoursWindow::new("00:00", "23:59"))
            .with_enabled(true)
            .add_emergency_keyword("urgent")
            .add_emergency_keyword("emergency");

        assert!(prefs
            .should_deliver_during_quiet_hours(MessagePriority::Normal, Some("This is urgent!")));
        assert!(!prefs.should_deliver_during_quiet_hours(
            MessagePriority::Normal,
            Some("Just a normal message")
        ));
    }

    #[test]
    fn test_quiet_hours_service_user_preferences() {
        let service = QuietHoursService::new();

        // Set user-specific preferences
        service.set_preferences(
            "user-123",
            QuietHoursPreferences::new()
                .add_window(QuietHoursWindow::new("22:00", "06:00"))
                .with_enabled(false),
        );

        // Check that user preferences are used
        let prefs = service.get_preferences("user-123");
        assert!(!prefs.is_quiet_hours_active());
    }

    #[test]
    fn test_quiet_hours_service_fallback_to_global() {
        let service = QuietHoursService::new();

        // Don't set user-specific preferences
        let prefs = service.get_preferences("unknown-user");
        assert!(prefs.is_quiet_hours_active()); // Global defaults are active
    }

    #[test]
    fn test_quiet_hours_service_channel_override() {
        let service = QuietHoursService::new();

        service.set_preferences(
            "user-123",
            QuietHoursPreferences::new()
                .add_window(QuietHoursWindow::new("00:00", "23:59"))
                .with_enabled(true)
                .add_emergency_keyword("help"),
        );

        // High priority on voice channel should bypass quiet hours
        let result = service.check_delivery("user-123", "voice", MessagePriority::High, None);
        assert!(!result.should_queue);

        // Normal priority on WhatsApp should be queued
        let result = service.check_delivery("user-123", "whatsapp", MessagePriority::Normal, None);
        assert!(result.should_queue);
    }

    #[test]
    fn test_quiet_hours_service_emergency_keyword() {
        let service = QuietHoursService::new();

        service.set_preferences(
            "user-123",
            QuietHoursPreferences::new()
                .add_window(QuietHoursWindow::new("00:00", "23:59"))
                .with_enabled(true)
                .add_emergency_keyword("help"),
        );

        let result = service.check_delivery(
            "user-123",
            "whatsapp",
            MessagePriority::Normal,
            Some("Help! I need assistance"),
        );
        assert!(!result.should_queue);
    }

    #[test]
    fn test_quiet_hours_service_clear() {
        let service = QuietHoursService::new();

        service.set_preferences("user-123", QuietHoursPreferences::new());
        service.clear();

        assert!(service.get_preferences("user-123").is_quiet_hours_active());
    }
}
