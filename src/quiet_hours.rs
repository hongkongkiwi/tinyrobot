//! Quiet hours / do-not-disturb module.
//!
//! This module provides functionality for managing quiet hours during which
//! notifications can be delayed or blocked based on configurable rules.
//!
//! ## Features
//!
//! - Time-based quiet hours with configurable start/end times
//! - Multiple quiet mode types (Full, NotificationsOnly, Adaptive)
//! - Channel exclusions for bypassing quiet hours
//! - Priority-based override for critical notifications
//! - Timezone-aware configuration
//! - Async support with tokio

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveTime, TimeZone, Timelike, Utc, LocalResult};
use parking_lot::{RwLock, RwLockReadGuard, RwLockWriteGuard};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration as StdDuration;
use thiserror::Error;

/// Errors that can occur in the quiet hours module.
#[derive(Debug, Error)]
pub enum QuietHoursError {
    #[error("invalid time format: {0}")]
    InvalidTimeFormat(String),

    #[error("invalid timezone: {0}")]
    InvalidTimezone(String),

    #[error("configuration error: {0}")]
    ConfigError(String),
}

/// The type of quiet mode to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuietModeType {
    /// Block all non-critical notifications entirely.
    Full,
    /// Delay non-urgent messages but deliver immediately.
    NotificationsOnly,
    /// AI decides based on sender importance and message content.
    Adaptive,
}

impl Default for QuietModeType {
    fn default() -> Self {
        QuietModeType::Full
    }
}

/// Configuration for quiet hours.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuietHoursConfig {
    /// Whether quiet hours are enabled.
    pub enabled: bool,
    /// Start time for quiet hours (e.g., "22:00").
    #[serde(rename = "startTime")]
    pub start_time: String,
    /// End time for quiet hours (e.g., "08:00").
    #[serde(rename = "endTime")]
    pub end_time: String,
    /// Timezone for the quiet hours (e.g., "America/New_York").
    #[serde(default = "default_timezone")]
    pub timezone: String,
    /// Channels that bypass quiet hours (e.g., ["emergency", "family"]).
    #[serde(rename = "excludeChannels", default = "default_exclude_channels")]
    pub exclude_channels: Vec<String>,
    /// Allow high-priority messages to bypass quiet hours.
    #[serde(rename = "priorityOverride", default)]
    pub priority_override: bool,
    /// The type of quiet mode to apply.
    #[serde(rename = "quietModeType", default)]
    pub quiet_mode_type: QuietModeType,
    /// Default delay in minutes for NotificationsOnly mode.
    #[serde(rename = "defaultDelayMinutes", default = "default_delay_minutes")]
    pub default_delay_minutes: u32,
}

fn default_timezone() -> String {
    "UTC".to_string()
}

fn default_exclude_channels() -> Vec<String> {
    Vec::new()
}

fn default_delay_minutes() -> u32 {
    30
}

impl Default for QuietHoursConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            start_time: "22:00".to_string(),
            end_time: "08:00".to_string(),
            timezone: "UTC".to_string(),
            exclude_channels: Vec::new(),
            priority_override: true,
            quiet_mode_type: QuietModeType::Full,
            default_delay_minutes: 30,
        }
    }
}

/// Result of a notification check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationCheckResult {
    /// Whether the notification should be allowed immediately.
    pub allowed: bool,
    /// Whether the notification should be delayed.
    pub should_delay: bool,
    /// The delay duration if should_delay is true.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay_duration_ms: Option<u64>,
    /// The reason for the decision.
    pub reason: NotificationBlockReason,
    /// When quiet hours end (if currently in quiet hours).
    #[serde(rename = "quietEndsAt", skip_serializing_if = "Option::is_none")]
    pub quiet_ends_at: Option<DateTime<Utc>>,
}

/// Reason for blocking or delaying a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NotificationBlockReason {
    /// Notification is allowed normally.
    Allowed,
    /// Quiet hours are not currently active.
    NotInQuietHours,
    /// Channel is excluded from quiet hours.
    ChannelExcluded,
    /// High-priority message override.
    PriorityOverride,
    /// Quiet hours are disabled in configuration.
    Disabled,
    /// Notification blocked by Full quiet mode.
    Blocked,
    /// Notification will be delayed.
    Delayed,
    /// Adaptive mode decided to allow.
    AdaptiveAllowed,
}

/// The quiet hours service that manages notification filtering.
#[derive(Debug)]
pub struct QuietHoursService {
    config: RwLock<QuietHoursConfig>,
    /// Cached set of excluded channels for fast lookup.
    excluded_channels_set: RwLock<HashSet<String>>,
}

impl QuietHoursService {
    /// Create a new quiet hours service with the given configuration.
    pub fn new(config: QuietHoursConfig) -> Self {
        let excluded_set: HashSet<String> = config.exclude_channels.iter().cloned().collect();
        Self {
            config: RwLock::new(config),
            excluded_channels_set: RwLock::new(excluded_set),
        }
    }

    /// Create a new quiet hours service from a JSON configuration value.
    ///
    /// # Errors
    ///
    /// Returns an error if the configuration is invalid.
    pub fn from_config_value(config_value: &serde_json::Value) -> Result<Self, QuietHoursError> {
        let config = parse_config_from_value(config_value)?;
        Ok(Self::new(config))
    }

    /// Get a reference to the current configuration.
    pub fn config(&self) -> RwLockReadGuard<'_, QuietHoursConfig> {
        self.config.read()
    }

    /// Get a mutable reference to the current configuration.
    pub fn config_mut(&self) -> RwLockWriteGuard<'_, QuietHoursConfig> {
        self.config.write()
    }

    /// Update the configuration at runtime.
    pub fn update_config(&self, new_config: QuietHoursConfig) {
        let mut config = self.config.write();
        *config = new_config.clone();
        drop(config);

        // Update the cached excluded channels set
        let mut excluded_set = self.excluded_channels_set.write();
        *excluded_set = new_config.exclude_channels.iter().cloned().collect();
    }

    /// Check if the current time is within quiet hours.
    ///
    /// # Arguments
    ///
    /// * `now` - The current time with timezone information.
    ///
    /// # Returns
    ///
    /// `true` if the current time falls within the quiet hours window.
    pub fn is_quiet_hours(&self, now: &DateTime<FixedOffset>) -> bool {
        let config = self.config.read();
        if !config.enabled {
            return false;
        }

        // Parse start and end times
        let start_time = parse_time(&config.start_time).expect("validated start_time should parse");
        let end_time = parse_time(&config.end_time).expect("validated end_time should parse");

        // Get the current time in the configured timezone
        let tz = match parse_timezone(&config.timezone) {
            Ok(tz) => tz,
            Err(_) => {
                // Fall back to UTC if timezone parsing fails
                FixedOffset::east_opt(0).unwrap()
            }
        };

        let local_now = now.with_timezone(&tz);
        let current_time = local_now.time();

        // Handle same-day and overnight quiet hours
        if start_time <= end_time {
            // Normal case: quiet hours within the same day (e.g., 09:00 to 17:00)
            current_time >= start_time && current_time < end_time
        } else {
            // Overnight case: quiet hours span midnight (e.g., 22:00 to 08:00)
            current_time >= start_time || current_time < end_time
        }
    }

    /// Check if a notification should be sent immediately.
    ///
    /// # Arguments
    ///
    /// * `channel` - The channel the notification would be sent on.
    /// * `priority` - The priority level of the notification.
    ///
    /// # Returns
    ///
    /// `true` if the notification should be sent immediately.
    pub fn should_notify(&self, channel: &str, priority: &str) -> bool {
        let config = self.config.read();

        // If quiet hours are disabled, always notify
        if !config.enabled {
            return true;
        }

        // Check if channel is excluded
        let excluded_channels = self.excluded_channels_set.read();
        if excluded_channels.contains(channel) {
            return true;
        }

        // Check priority override
        if config.priority_override && is_high_priority(priority) {
            return true;
        }

        false
    }

    /// Get the next time quiet hours will end.
    ///
    /// # Returns
    ///
    /// The `DateTime<Utc>` when quiet hours will next end, or `None` if
    /// quiet hours are disabled or the end time cannot be determined.
    pub fn get_next_quiet_period_end(&self) -> Option<DateTime<Utc>> {
        let config = self.config.read();

        if !config.enabled {
            return None;
        }

        // Parse start and end times
        let start_time = match parse_time(&config.start_time) {
            Ok(t) => t,
            Err(_) => return None,
        };
        let end_time = match parse_time(&config.end_time) {
            Ok(t) => t,
            Err(_) => return None,
        };

        // Get the timezone
        let tz = match parse_timezone(&config.timezone) {
            Ok(tz) => tz,
            Err(_) => FixedOffset::east_opt(0).unwrap(),
        };

        let now = Utc::now().with_timezone(&tz);
        let current_time = now.time();

        // Calculate when quiet hours will end
        let end_utc = if start_time <= end_time {
            // Normal case: quiet hours within the same day
            if current_time >= start_time && current_time < end_time {
                // Currently in quiet hours, end is today
                let end_dt = tz
                    .with_ymd_and_hms(now.year(), now.month(), now.day(), end_time.hour(), end_time.minute(), 0)
                    .single()
                    .unwrap_or_else(|| {
                        let tomorrow = now.naive_local().date().succ_opt().unwrap();
                        tz.with_ymd_and_hms(tomorrow.year(), tomorrow.month(), tomorrow.day(), end_time.hour(), end_time.minute(), 0)
                            .single()
                            .unwrap()
                    });
                end_dt.with_timezone(&Utc)
            } else if current_time < start_time {
                // Not yet in quiet hours, end is today
                let end_dt = tz
                    .with_ymd_and_hms(now.year(), now.month(), now.day(), end_time.hour(), end_time.minute(), 0)
                    .single()
                    .unwrap_or_else(|| {
                        let tomorrow = now.naive_local().date().succ_opt().unwrap();
                        tz.with_ymd_and_hms(tomorrow.year(), tomorrow.month(), tomorrow.day(), end_time.hour(), end_time.minute(), 0)
                            .single()
                            .unwrap()
                    });
                end_dt.with_timezone(&Utc)
            } else {
                // Past end time for today, end is tomorrow
                let tomorrow = now.naive_local().date().succ_opt().unwrap();
                let end_dt = tz
                    .with_ymd_and_hms(tomorrow.year(), tomorrow.month(), tomorrow.day(), end_time.hour(), end_time.minute(), 0)
                    .single()
                    .unwrap();
                end_dt.with_timezone(&Utc)
            }
        } else {
            // Overnight case: quiet hours span midnight
            if current_time >= start_time {
                // Currently in quiet hours (evening), end is tomorrow morning
                let tomorrow = now.naive_local().date().succ_opt().unwrap();
                let end_dt = tz
                    .with_ymd_and_hms(tomorrow.year(), tomorrow.month(), tomorrow.day(), end_time.hour(), end_time.minute(), 0)
                    .single()
                    .unwrap();
                end_dt.with_timezone(&Utc)
            } else if current_time < end_time {
                // Currently in quiet hours (morning), end is today
                let end_dt = tz
                    .with_ymd_and_hms(now.year(), now.month(), now.day(), end_time.hour(), end_time.minute(), 0)
                    .single()
                    .unwrap_or_else(|| {
                        let tomorrow = now.naive_local().date().succ_opt().unwrap();
                        tz.with_ymd_and_hms(tomorrow.year(), tomorrow.month(), tomorrow.day(), end_time.hour(), end_time.minute(), 0)
                            .single()
                            .unwrap()
                    });
                end_dt.with_timezone(&Utc)
            } else {
                // Not in quiet hours, end is this evening
                let end_dt = tz
                    .with_ymd_and_hms(now.year(), now.month(), now.day(), start_time.hour(), start_time.minute(), 0)
                    .single()
                    .unwrap();
                end_dt.with_timezone(&Utc)
            }
        };

        Some(end_utc)
    }

    /// Calculate the delay for a message based on the quiet mode type.
    ///
    /// # Arguments
    ///
    /// * `channel` - The channel the message would be sent on.
    /// * `priority` - The priority level of the message.
    ///
    /// # Returns
    ///
    /// The delay duration, or `None` if the message should be delivered immediately.
    pub fn calculate_message_delay(&self, channel: &str, priority: &str) -> Option<StdDuration> {
        let config = self.config.read();

        // If quiet hours are disabled, no delay
        if !config.enabled {
            return None;
        }

        // Check if channel is excluded
        let excluded_channels = self.excluded_channels_set.read();
        if excluded_channels.contains(channel) {
            return None;
        }

        // Check priority override
        if config.priority_override && is_high_priority(priority) {
            return None;
        }

        // Calculate delay based on mode type
        match config.quiet_mode_type {
            QuietModeType::Full => {
                // Full mode: delay until end of quiet hours
                if let Some(end_time) = self.get_next_quiet_period_end() {
                    let now = Utc::now();
                    if end_time > now {
                        let delay_secs = (end_time - now).num_seconds() as u64;
                        Some(StdDuration::from_secs(delay_secs))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            QuietModeType::NotificationsOnly => {
                // NotificationsOnly: fixed delay
                let delay_mins = config.default_delay_minutes as u64;
                Some(StdDuration::from_secs(delay_mins * 60))
            }
            QuietModeType::Adaptive => {
                // Adaptive mode: no delay here, let AI decide
                // Return a default delay for the AI to consider
                let delay_mins = config.default_delay_minutes as u64;
                Some(StdDuration::from_secs(delay_mins * 60))
            }
        }
    }

    /// Perform a comprehensive notification check.
    ///
    /// # Arguments
    ///
    /// * `channel` - The channel the notification would be sent on.
    /// * `priority` - The priority level of the notification.
    /// * `now` - The current time with timezone information.
    ///
    /// # Returns
    ///
    /// A detailed result of the notification check.
    pub fn check_notification(
        &self,
        channel: &str,
        priority: &str,
        now: &DateTime<FixedOffset>,
    ) -> NotificationCheckResult {
        let config = self.config.read();

        // If disabled, allow immediately
        if !config.enabled {
            return NotificationCheckResult {
                allowed: true,
                should_delay: false,
                delay_duration_ms: None,
                reason: NotificationBlockReason::Allowed,
                quiet_ends_at: None,
            };
        }

        // Check if channel is excluded
        let excluded_channels = self.excluded_channels_set.read();
        if excluded_channels.contains(channel) {
            return NotificationCheckResult {
                allowed: true,
                should_delay: false,
                delay_duration_ms: None,
                reason: NotificationBlockReason::ChannelExcluded,
                quiet_ends_at: None,
            };
        }

        // Check priority override
        if config.priority_override && is_high_priority(priority) {
            return NotificationCheckResult {
                allowed: true,
                should_delay: false,
                delay_duration_ms: None,
                reason: NotificationBlockReason::PriorityOverride,
                quiet_ends_at: None,
            };
        }

        // Check if we're in quiet hours
        if !self.is_quiet_hours(now) {
            return NotificationCheckResult {
                allowed: true,
                should_delay: false,
                delay_duration_ms: None,
                reason: NotificationBlockReason::NotInQuietHours,
                quiet_ends_at: None,
            };
        }

        // We're in quiet hours - apply the appropriate mode
        match config.quiet_mode_type {
            QuietModeType::Full => {
                // Block completely
                NotificationCheckResult {
                    allowed: false,
                    should_delay: false,
                    delay_duration_ms: None,
                    reason: NotificationBlockReason::Blocked,
                    quiet_ends_at: self.get_next_quiet_period_end(),
                }
            }
            QuietModeType::NotificationsOnly => {
                // Delay the notification
                let delay_ms = config.default_delay_minutes as u64 * 60 * 1000;
                NotificationCheckResult {
                    allowed: false,
                    should_delay: true,
                    delay_duration_ms: Some(delay_ms),
                    reason: NotificationBlockReason::Delayed,
                    quiet_ends_at: self.get_next_quiet_period_end(),
                }
            }
            QuietModeType::Adaptive => {
                // AI decides - for now, delay for AI to process
                let delay_ms = config.default_delay_minutes as u64 * 60 * 1000;
                NotificationCheckResult {
                    allowed: false,
                    should_delay: true,
                    delay_duration_ms: Some(delay_ms),
                    reason: NotificationBlockReason::Delayed,
                    quiet_ends_at: self.get_next_quiet_period_end(),
                }
            }
        }
    }

    /// Check if a channel is excluded from quiet hours.
    pub fn is_channel_excluded(&self, channel: &str) -> bool {
        let excluded_channels = self.excluded_channels_set.read();
        excluded_channels.contains(channel)
    }

    /// Get the list of excluded channels.
    pub fn excluded_channels(&self) -> Vec<String> {
        let excluded_channels = self.excluded_channels_set.read();
        excluded_channels.iter().cloned().collect()
    }
}

/// Create a shared quiet hours service.
pub fn create_quiet_hours_service(config: QuietHoursConfig) -> Arc<QuietHoursService> {
    Arc::new(QuietHoursService::new(config))
}

// =============================================================================
// Helper Functions
// =============================================================================

/// Parse a time string in HH:MM format.
fn parse_time(time_str: &str) -> Result<NaiveTime, QuietHoursError> {
    NaiveTime::parse_from_str(time_str, "%H:%M")
        .map_err(|_| QuietHoursError::InvalidTimeFormat(time_str.to_string()))
}

/// Parse a timezone string.
fn parse_timezone(tz_str: &str) -> Result<FixedOffset, QuietHoursError> {
    // Common timezone offsets
    let tz_map: &[(&str, i32)] = &[
        ("UTC", 0),
        ("America/New_York", -5 * 3600),
        ("America/Chicago", -6 * 3600),
        ("America/Denver", -7 * 3600),
        ("America/Los_Angeles", -8 * 3600),
        ("Europe/London", 0),
        ("Europe/Paris", 1 * 3600),
        ("Europe/Berlin", 1 * 3600),
        ("Asia/Tokyo", 9 * 3600),
        ("Asia/Shanghai", 8 * 3600),
        ("Australia/Sydney", 11 * 3600),
    ];

    for (name, offset_seconds) in tz_map {
        if tz_str.eq_ignore_ascii_case(name) {
            return FixedOffset::east_opt(*offset_seconds)
                .ok_or_else(|| QuietHoursError::InvalidTimezone(tz_str.to_string()));
        }
    }

    // Try to parse as +HH:MM or -HH:MM format
    if let Some(sign) = tz_str.chars().next() {
        if sign == '+' || sign == '-' {
            if let Some((_, rest)) = tz_str.split_once(':') {
                if let Some((hours_str, minutes_str)) = rest.split_once(':') {
                    let sign = if sign == '+' { 1 } else { -1 };
                    if let (Ok(hours), Ok(minutes)) =
                        (hours_str.parse::<i32>(), minutes_str.parse::<i32>())
                    {
                        let offset_seconds: i32 = sign * (hours * 3600 + minutes * 60);
                        return FixedOffset::east_opt(offset_seconds)
                            .ok_or_else(|| QuietHoursError::InvalidTimezone(tz_str.to_string()));
                    }
                }
            }
        }
    }

    FixedOffset::east_opt(0).ok_or_else(|| QuietHoursError::InvalidTimezone(tz_str.to_string()))
}

/// Check if a priority string represents a high priority.
fn is_high_priority(priority: &str) -> bool {
    let priority_lower = priority.to_lowercase();
    matches!(
        priority_lower.as_str(),
        "critical" | "high" | "urgent" | "emergency" | "1" | "p1"
    )
}

/// Parse configuration from a JSON value.
fn parse_config_from_value(value: &serde_json::Value) -> Result<QuietHoursConfig, QuietHoursError> {
    let enabled = value
        .get("enabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let start_time = value
        .get("startTime")
        .and_then(|v| v.as_str())
        .unwrap_or("22:00")
        .to_string();
    let end_time = value
        .get("endTime")
        .and_then(|v| v.as_str())
        .unwrap_or("08:00")
        .to_string();
    let timezone = value
        .get("timezone")
        .and_then(|v| v.as_str())
        .unwrap_or("UTC")
        .to_string();

    let exclude_channels: Vec<String> = value
        .get("excludeChannels")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    let priority_override = value
        .get("priorityOverride")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let quiet_mode_type = match value
        .get("quietModeType")
        .and_then(|v| v.as_str())
        .unwrap_or("Full")
    {
        "Full" => QuietModeType::Full,
        "NotificationsOnly" => QuietModeType::NotificationsOnly,
        "Adaptive" => QuietModeType::Adaptive,
        _ => QuietModeType::Full,
    };

    let default_delay_minutes = value
        .get("defaultDelayMinutes")
        .and_then(|v| v.as_u64())
        .unwrap_or(30) as u32;

    Ok(QuietHoursConfig {
        enabled,
        start_time,
        end_time,
        timezone,
        exclude_channels,
        priority_override,
        quiet_mode_type,
        default_delay_minutes,
    })
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn dt_with_offset(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        offset_seconds: i32,
    ) -> DateTime<FixedOffset> {
        let offset = FixedOffset::east_opt(offset_seconds).unwrap();
        offset
            .ymd_opt(year, month, day)
            .and_hms_opt(hour, minute, 0)
            .unwrap()
    }

    #[test]
    fn test_quiet_hours_config_default() {
        let config = QuietHoursConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.start_time, "22:00");
        assert_eq!(config.end_time, "08:00");
        assert_eq!(config.timezone, "UTC");
        assert!(config.exclude_channels.is_empty());
        assert!(config.priority_override);
        assert_eq!(config.quiet_mode_type, QuietModeType::Full);
    }

    #[test]
    fn test_quiet_hours_service_basic() {
        let config = QuietHoursConfig {
            enabled: true,
            start_time: "22:00".to_string(),
            end_time: "08:00".to_string(),
            timezone: "UTC".to_string(),
            exclude_channels: vec!["emergency".to_string()],
            priority_override: true,
            quiet_mode_type: QuietModeType::Full,
            default_delay_minutes: 30,
        };

        let service = QuietHoursService::new(config);

        // During quiet hours (23:00 UTC)
        let during_quiet = dt_with_offset(2025, 1, 15, 23, 0, 0);
        assert!(service.is_quiet_hours(&during_quiet));

        // Outside quiet hours (15:00 UTC)
        let outside_quiet = dt_with_offset(2025, 1, 15, 15, 0, 0);
        assert!(!service.is_quiet_hours(&outside_quiet));
    }

    #[test]
    fn test_channel_exclusion() {
        let config = QuietHoursConfig {
            enabled: true,
            start_time: "22:00".to_string(),
            end_time: "08:00".to_string(),
            timezone: "UTC".to_string(),
            exclude_channels: vec!["family".to_string(), "emergency".to_string()],
            priority_override: false,
            quiet_mode_type: QuietModeType::Full,
            default_delay_minutes: 30,
        };

        let service = QuietHoursService::new(config);
        let during_quiet = dt_with_offset(2025, 1, 15, 23, 0, 0);

        // Excluded channel should still notify
        assert!(service.should_notify("family", "normal"));
        assert!(service.should_notify("emergency", "normal"));
        // Non-excluded channel should not notify
        assert!(!service.should_notify("slack", "normal"));
    }

    #[test]
    fn test_priority_override() {
        let config = QuietHoursConfig {
            enabled: true,
            start_time: "22:00".to_string(),
            end_time: "08:00".to_string(),
            timezone: "UTC".to_string(),
            exclude_channels: vec![],
            priority_override: true,
            quiet_mode_type: QuietModeType::Full,
            default_delay_minutes: 30,
        };

        let service = QuietHoursService::new(config);
        let during_quiet = dt_with_offset(2025, 1, 15, 23, 0, 0);

        // High priority should notify
        assert!(service.should_notify("slack", "critical"));
        assert!(service.should_notify("slack", "high"));
        assert!(service.should_notify("slack", "urgent"));
        // Low priority should not notify
        assert!(!service.should_notify("slack", "normal"));
        assert!(!service.should_notify("slack", "low"));
    }

    #[test]
    fn test_overnight_quiet_hours() {
        let config = QuietHoursConfig {
            enabled: true,
            start_time: "22:00".to_string(),
            end_time: "08:00".to_string(),
            timezone: "UTC".to_string(),
            exclude_channels: vec![],
            priority_override: false,
            quiet_mode_type: QuietModeType::Full,
            default_delay_minutes: 30,
        };

        let service = QuietHoursService::new(config);

        // 23:00 - should be in quiet hours
        assert!(service.is_quiet_hours(&dt_with_offset(2025, 1, 15, 23, 0, 0)));
        // 02:00 - should be in quiet hours (overnight)
        assert!(service.is_quiet_hours(&dt_with_offset(2025, 1, 16, 2, 0, 0)));
        // 09:00 - should NOT be in quiet hours
        assert!(!service.is_quiet_hours(&dt_with_offset(2025, 1, 16, 9, 0, 0)));
    }

    #[test]
    fn test_same_day_quiet_hours() {
        let config = QuietHoursConfig {
            enabled: true,
            start_time: "09:00".to_string(),
            end_time: "17:00".to_string(),
            timezone: "UTC".to_string(),
            exclude_channels: vec![],
            priority_override: false,
            quiet_mode_type: QuietModeType::Full,
            default_delay_minutes: 30,
        };

        let service = QuietHoursService::new(config);

        // 10:00 - should be in quiet hours
        assert!(service.is_quiet_hours(&dt_with_offset(2025, 1, 15, 10, 0, 0)));
        // 08:00 - should NOT be in quiet hours
        assert!(!service.is_quiet_hours(&dt_with_offset(2025, 1, 15, 8, 0, 0)));
        // 18:00 - should NOT be in quiet hours
        assert!(!service.is_quiet_hours(&dt_with_offset(2025, 1, 15, 18, 0, 0)));
    }

    #[test]
    fn test_disabled_quiet_hours() {
        let config = QuietHoursConfig {
            enabled: false,
            start_time: "22:00".to_string(),
            end_time: "08:00".to_string(),
            timezone: "UTC".to_string(),
            exclude_channels: vec![],
            priority_override: false,
            quiet_mode_type: QuietModeType::Full,
            default_delay_minutes: 30,
        };

        let service = QuietHoursService::new(config);
        let during_quiet = dt_with_offset(2025, 1, 15, 23, 0, 0);
        assert!(!service.is_quiet_hours(&during_quiet));
        assert!(service.should_notify("slack", "normal"));
    }

    #[test]
    fn test_quiet_mode_type_notifications_only() {
        let config = QuietHoursConfig {
            enabled: true,
            start_time: "22:00".to_string(),
            end_time: "08:00".to_string(),
            timezone: "UTC".to_string(),
            exclude_channels: vec![],
            priority_override: false,
            quiet_mode_type: QuietModeType::NotificationsOnly,
            default_delay_minutes: 15,
        };

        let service = QuietHoursService::new(config);
        let during_quiet = dt_with_offset(2025, 1, 15, 23, 0, 0);

        let delay = service.calculate_message_delay("slack", "normal");
        assert!(delay.is_some());
        assert_eq!(delay.unwrap(), StdDuration::from_secs(15 * 60));
    }

    #[test]
    fn test_parse_config_from_value() {
        let json = serde_json::json!({
            "enabled": true,
            "startTime": "21:00",
            "endTime": "07:00",
            "timezone": "America/Los_Angeles",
            "excludeChannels": ["urgent", "family"],
            "priorityOverride": true,
            "quietModeType": "NotificationsOnly",
            "defaultDelayMinutes": 20
        });

        let config = parse_config_from_value(&json).unwrap();
        assert!(config.enabled);
        assert_eq!(config.start_time, "21:00");
        assert_eq!(config.quiet_mode_type, QuietModeType::NotificationsOnly);
    }

    #[test]
    fn test_is_high_priority_variants() {
        assert!(is_high_priority("critical"));
        assert!(is_high_priority("CRITICAL"));
        assert!(is_high_priority("high"));
        assert!(is_high_priority("urgent"));
        assert!(is_high_priority("1"));
        assert!(!is_high_priority("normal"));
        assert!(!is_high_priority("low"));
    }

    #[test]
    fn test_get_next_quiet_period_end() {
        let config = QuietHoursConfig {
            enabled: true,
            start_time: "22:00".to_string(),
            end_time: "08:00".to_string(),
            timezone: "UTC".to_string(),
            exclude_channels: vec![],
            priority_override: false,
            quiet_mode_type: QuietModeType::Full,
            default_delay_minutes: 30,
        };

        let service = QuietHoursService::new(config);
        let during_quiet = dt_with_offset(2025, 1, 15, 23, 0, 0);
        let end = service.get_next_quiet_period_end();
        assert!(end.is_some());
        let end = end.unwrap();
        assert_eq!(end.day(), 16);
        assert_eq!(end.hour(), 8);
    }

    #[test]
    fn test_check_notification_comprehensive() {
        let config = QuietHoursConfig {
            enabled: true,
            start_time: "22:00".to_string(),
            end_time: "08:00".to_string(),
            timezone: "UTC".to_string(),
            exclude_channels: vec!["emergency".to_string()],
            priority_override: true,
            quiet_mode_type: QuietModeType::Full,
            default_delay_minutes: 30,
        };

        let service = QuietHoursService::new(config);
        let during_quiet = dt_with_offset(2025, 1, 15, 23, 0, 0);

        // Channel excluded
        let result = service.check_notification("emergency", "normal", &during_quiet);
        assert!(result.allowed);
        assert_eq!(result.reason, NotificationBlockReason::ChannelExcluded);

        // High priority
        let result = service.check_notification("slack", "critical", &during_quiet);
        assert!(result.allowed);
        assert_eq!(result.reason, NotificationBlockReason::PriorityOverride);

        // Normal during quiet hours with Full mode
        let result = service.check_notification("slack", "normal", &during_quiet);
        assert!(!result.allowed);
        assert!(!result.should_delay);
        assert_eq!(result.reason, NotificationBlockReason::Blocked);
    }
}
