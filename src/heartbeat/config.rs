//! Heartbeat configuration.
//!
//! Defines the configuration structure for the heartbeat system,
//! including delivery targets and active hours.

use chrono::{NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Configuration for the heartbeat system.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeartbeatConfig {
    /// Whether the heartbeat is enabled.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// How often to wake (e.g., 5m, 1h).
    #[serde(with = "duration_serde", default = "default_every")]
    pub every: Duration,
    /// What to ask the agent on wakeup.
    #[serde(default = "default_prompt")]
    pub prompt: String,
    /// Where to send results.
    #[serde(default)]
    pub target: DeliveryTarget,
    /// Limit response size.
    #[serde(default = "default_ack_max_chars")]
    pub ack_max_chars: usize,
    /// Optional time window (start, end) in HH:MM:SS format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_hours: Option<(TimeOfDay, TimeOfDay)>,
    /// Optional override model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl Default for HeartbeatConfig {
    fn default() -> Self {
        Self {
            enabled: default_enabled(),
            every: default_every(),
            prompt: default_prompt(),
            target: DeliveryTarget::default(),
            ack_max_chars: default_ack_max_chars(),
            active_hours: None,
            model: None,
        }
    }
}

fn default_enabled() -> bool {
    false
}

fn default_every() -> Duration {
    Duration::from_secs(300) // 5 minutes
}

fn default_prompt() -> String {
    "Check for any urgent messages or tasks that need attention".to_string()
}

fn default_ack_max_chars() -> usize {
    1000
}

/// Target for heartbeat message delivery.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DeliveryTarget {
    /// Send to last active channel.
    #[serde(rename = "last")]
    Last,
    /// Send to DM.
    #[serde(rename = "dm")]
    Dm,
    /// Send to specific channel.
    #[serde(rename = "channel")]
    Channel { id: String },
}

impl Default for DeliveryTarget {
    fn default() -> Self {
        DeliveryTarget::Last
    }
}

impl DeliveryTarget {
    /// Get the target channel ID if specified.
    pub fn channel_id(&self) -> Option<&str> {
        match self {
            DeliveryTarget::Channel { id } => Some(id),
            _ => None,
        }
    }

    /// Check if this target is "last active channel".
    pub fn is_last(&self) -> bool {
        matches!(self, DeliveryTarget::Last)
    }

    /// Check if this target is DM.
    pub fn is_dm(&self) -> bool {
        matches!(self, DeliveryTarget::Dm)
    }
}

/// Time of day representation for active hours.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct TimeOfDay {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl TimeOfDay {
    /// Create a new TimeOfDay, validating the values.
    pub fn new(hour: u8, minute: u8, second: u8) -> Option<Self> {
        if hour > 23 || minute > 59 || second > 59 {
            return None;
        }
        Some(Self {
            hour,
            minute,
            second,
        })
    }

    /// Create from a chrono NaiveTime.
    pub fn from_naive_time(time: NaiveTime) -> Self {
        Self {
            hour: time.hour() as u8,
            minute: time.minute() as u8,
            second: time.second() as u8,
        }
    }

    /// Convert to chrono NaiveTime.
    pub fn to_naive_time(self) -> NaiveTime {
        NaiveTime::from_hms_opt(self.hour as u32, self.minute as u32, self.second as u32)
            .unwrap_or_else(|| NaiveTime::from_hms_opt(0, 0, 0).unwrap())
    }

    /// Convert to seconds since midnight.
    pub fn to_seconds(self) -> u32 {
        self.hour as u32 * 3600 + self.minute as u32 * 60 + self.second as u32
    }
}

impl Default for TimeOfDay {
    fn default() -> Self {
        Self {
            hour: 0,
            minute: 0,
            second: 0,
        }
    }
}

/// Duration serialization helper.
mod duration_serde {
    use serde::{Deserialize, Deserializer, Serializer};
    use std::time::Duration;

    pub fn serialize<S>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_u64(duration.as_secs())
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Duration, D::Error>
    where
        D: Deserializer<'de>,
    {
        let secs = u64::deserialize(deserializer)?;
        Ok(Duration::from_secs(secs))
    }
}

/// Configuration patch for updating heartbeat settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeartbeatConfigPatch {
    /// Whether the heartbeat is enabled.
    pub enabled: Option<bool>,
    /// How often to wake.
    #[serde(with = "duration_serde_opt", default)]
    pub every: Option<Duration>,
    /// What to ask the agent on wakeup.
    pub prompt: Option<String>,
    /// Where to send results.
    pub target: Option<DeliveryTarget>,
    /// Limit response size.
    pub ack_max_chars: Option<usize>,
    /// Optional time window.
    pub active_hours: Option<Option<(TimeOfDay, TimeOfDay)>>,
    /// Optional override model.
    pub model: Option<Option<String>>,
}

/// Optional duration serialization helper.
mod duration_serde_opt {
    use serde::{Deserialize, Deserializer, Serializer};
    use std::time::Duration;

    pub fn serialize<S>(duration: &Option<Duration>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match duration {
            Some(d) => serializer.serialize_some(&d.as_secs()),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<Duration>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let secs: Option<u64> = Option::deserialize(deserializer)?;
        Ok(secs.map(Duration::from_secs))
    }
}

impl HeartbeatConfigPatch {
    /// Apply this patch to an existing config.
    pub fn apply(self, config: &mut HeartbeatConfig) {
        if let Some(enabled) = self.enabled {
            config.enabled = enabled;
        }
        if let Some(every) = self.every {
            config.every = every;
        }
        if let Some(prompt) = self.prompt {
            config.prompt = prompt;
        }
        if let Some(target) = self.target {
            config.target = target;
        }
        if let Some(ack_max_chars) = self.ack_max_chars {
            config.ack_max_chars = ack_max_chars;
        }
        if let Some(active_hours) = self.active_hours {
            config.active_hours = active_hours;
        }
        if let Some(model) = self.model {
            config.model = model;
        }
    }
}

/// Status of the heartbeat system.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeartbeatStatus {
    /// Whether the heartbeat is enabled.
    pub enabled: bool,
    /// The configured interval in seconds.
    pub interval_secs: u64,
    /// The configured prompt.
    pub prompt: String,
    /// The delivery target.
    pub target: DeliveryTarget,
    /// Whether currently in active hours.
    pub in_active_hours: bool,
    /// When the last heartbeat occurred (if any).
    pub last_heartbeat_at: Option<u64>,
    /// When the next heartbeat is scheduled.
    pub next_heartbeat_at: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_time_of_day_creation() {
        let time = TimeOfDay::new(9, 30, 0).unwrap();
        assert_eq!(time.hour, 9);
        assert_eq!(time.minute, 30);
        assert_eq!(time.second, 0);
        assert_eq!(time.to_seconds(), 9 * 3600 + 30 * 60);
    }

    #[test]
    fn test_time_of_day_invalid() {
        assert!(TimeOfDay::new(24, 0, 0).is_none());
        assert!(TimeOfDay::new(0, 60, 0).is_none());
        assert!(TimeOfDay::new(0, 0, 60).is_none());
    }

    #[test]
    fn test_delivery_target() {
        assert!(DeliveryTarget::Last.is_last());
        assert!(!DeliveryTarget::Dm.is_last());
        assert!(DeliveryTarget::Channel {
            id: "test".to_string()
        }
        .channel_id()
        .is_some());
    }

    #[test]
    fn test_config_default() {
        let config = HeartbeatConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.every, Duration::from_secs(300));
        assert!(!config.prompt.is_empty());
        assert_eq!(config.ack_max_chars, 1000);
    }

    #[test]
    fn test_config_patch() {
        let mut config = HeartbeatConfig::default();
        let patch = HeartbeatConfigPatch {
            enabled: Some(true),
            every: Some(Duration::from_secs(600)),
            prompt: Some("Custom prompt".to_string()),
            target: Some(DeliveryTarget::Dm),
            ack_max_chars: Some(500),
            active_hours: Some(None),
            model: Some(Some("claude-opus".to_string())),
        };

        patch.apply(&mut config);

        assert!(config.enabled);
        assert_eq!(config.every, Duration::from_secs(600));
        assert_eq!(config.prompt, "Custom prompt");
        assert!(config.target.is_dm());
        assert_eq!(config.ack_max_chars, 500);
        assert_eq!(config.model, Some("claude-opus".to_string()));
    }

    #[test]
    fn test_config_serialization() {
        let config = HeartbeatConfig {
            enabled: true,
            every: Duration::from_secs(300),
            prompt: "Test prompt".to_string(),
            target: DeliveryTarget::Channel {
                id: "#general".to_string(),
            },
            ack_max_chars: 1000,
            active_hours: Some((
                TimeOfDay::new(9, 0, 0).unwrap(),
                TimeOfDay::new(18, 0, 0).unwrap(),
            )),
            model: None,
        };

        let json = serde_json::to_string(&config).unwrap();
        assert!(json.contains("enabled"));
        assert!(json.contains("Test prompt"));

        let deserialized: HeartbeatConfig = serde_json::from_str(&json).unwrap();
        assert!(deserialized.enabled);
        assert_eq!(deserialized.prompt, "Test prompt");
    }
}
