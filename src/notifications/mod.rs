//! Notification types and interfaces.
//!
//! Provides types and traits for multi-channel notifications including
//! routing, channel implementations, and quiet hours integration.

pub mod channels;
pub mod router;

pub use router::{
    create_notification_router, NotificationRouter, RoutingResult, UserNotificationPreferences,
};

/// Re-export types from channels module
pub use channels::{
    ChannelError, EmailChannel, EmailConfig, NotificationChannelTrait, PushChannel, PushConfig,
    WebhookChannel, WebhookNotificationConfig, WhatsAppConfig, WhatsappChannel,
};

/// Re-export NotificationPreferences from router for convenience
pub use router::NotificationPreferences;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use thiserror::Error;

/// Notification priority levels
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotificationPriority {
    /// Background updates, no urgency
    Low = 0,
    /// Standard notifications
    Normal = 1,
    /// Time-sensitive notifications
    High = 2,
    /// Urgent, may wake user
    Critical = 3,
}

impl Default for NotificationPriority {
    fn default() -> Self {
        NotificationPriority::Normal
    }
}

/// Notification channel types
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotificationChannel {
    /// Push notification (mobile/web)
    Push,
    /// WhatsApp message
    WhatsApp,
    /// Telegram message
    Telegram,
    /// Discord message
    Discord,
    /// Slack message
    Slack,
    /// Microsoft Teams message
    Teams,
    /// Webhook HTTP POST
    Webhook,
    /// SMS via Twilio
    Sms,
    /// Email
    Email,
    /// In-app notification
    InApp,
}

impl NotificationChannel {
    /// Get the channel name as a string
    pub fn as_str(&self) -> &'static str {
        match self {
            NotificationChannel::Push => "push",
            NotificationChannel::WhatsApp => "whatsapp",
            NotificationChannel::Telegram => "telegram",
            NotificationChannel::Discord => "discord",
            NotificationChannel::Slack => "slack",
            NotificationChannel::Teams => "teams",
            NotificationChannel::Webhook => "webhook",
            NotificationChannel::Sms => "sms",
            NotificationChannel::Email => "email",
            NotificationChannel::InApp => "inapp",
        }
    }

    /// Parse from string
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "push" => Some(NotificationChannel::Push),
            "whatsapp" => Some(NotificationChannel::WhatsApp),
            "telegram" => Some(NotificationChannel::Telegram),
            "discord" => Some(NotificationChannel::Discord),
            "slack" => Some(NotificationChannel::Slack),
            "teams" => Some(NotificationChannel::Teams),
            "webhook" => Some(NotificationChannel::Webhook),
            "sms" => Some(NotificationChannel::Sms),
            "email" => Some(NotificationChannel::Email),
            "inapp" => Some(NotificationChannel::InApp),
            _ => None,
        }
    }
}

impl std::fmt::Display for NotificationChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Notification status
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationStatus {
    /// Not yet sent
    #[default]
    Pending,
    /// Successfully sent to channel
    Sent,
    /// Successfully delivered
    Delivered,
    /// Delivery failed
    Failed,
    /// Notification cancelled
    Cancelled,
}

/// Notification content and metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Notification {
    /// Unique notification ID
    pub id: String,
    /// Notification title
    pub title: String,
    /// Notification body
    pub body: String,
    /// Priority level
    pub priority: NotificationPriority,
    /// Target user ID
    pub user_id: String,
    /// Target channel (can be overridden by router)
    pub channel: Option<NotificationChannel>,
    /// Channel-specific data
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
    /// Action URL (for clickable notifications)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_url: Option<String>,
    /// Image URL for rich notifications
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    /// When to expire (Unix ms)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    /// Tags for grouping/filtering
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// When the notification was created
    pub created_at: DateTime<Utc>,
    /// When the notification was sent (if sent)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent_at: Option<DateTime<Utc>>,
    /// Why the notification failed (if failed)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
    /// Current status
    #[serde(default)]
    pub status: NotificationStatus,
}

impl Notification {
    /// Create a new notification
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        body: impl Into<String>,
        priority: NotificationPriority,
        user_id: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            body: body.into(),
            priority,
            user_id: user_id.into(),
            channel: None,
            metadata: None,
            action_url: None,
            image_url: None,
            expires_at: None,
            tags: None,
            created_at: Utc::now(),
            sent_at: None,
            failure_reason: None,
            status: NotificationStatus::Pending,
        }
    }

    /// Check if notification has expired
    pub fn is_expired(&self) -> bool {
        if let Some(expires_at) = self.expires_at {
            let now = chrono::Utc::now().timestamp_millis();
            now > expires_at
        } else {
            false
        }
    }

    /// Check if this is a high-priority notification
    pub fn is_high_priority(&self) -> bool {
        matches!(
            self.priority,
            NotificationPriority::High | NotificationPriority::Critical
        )
    }
}

impl Default for Notification {
    fn default() -> Self {
        Self::new(
            uuid::Uuid::new_v4().to_string(),
            String::new(),
            String::new(),
            NotificationPriority::Normal,
            String::new(),
        )
    }
}

/// Result of sending a notification
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationSendResult {
    pub notification_id: String,
    pub channel: NotificationChannel,
    pub success: bool,
    pub message_id: Option<String>,
    pub error: Option<String>,
    pub duration_ms: u64,
}

/// Delivery status for a notification
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryStatus {
    pub channel: NotificationChannel,
    pub status: DeliveryState,
    pub attempts: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_attempt: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivered_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
}

/// Delivery states
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryState {
    /// Not yet sent
    Pending,
    /// Successfully sent to channel
    Sent,
    /// Successfully delivered
    Delivered,
    /// Delivery failed
    Failed,
    /// No suitable channel available
    NoChannel,
    /// Skipped (channel not available)
    Skipped,
}

/// Result of sending a notification
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationResult {
    pub notification_id: String,
    pub delivered: bool,
    pub channels_attempted: Vec<NotificationChannel>,
    pub channel_results: Vec<DeliveryStatus>,
}

/// Channel-specific configuration for notifications
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ChannelConfig {
    Push(PushConfig),
    WhatsApp(WhatsAppConfig),
    Webhook(WebhookNotificationConfig),
    Email(EmailConfig),
}

/// Rate limit configuration for channels
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateLimitConfig {
    /// Maximum requests per window
    pub max_requests: u32,
    /// Window size in seconds
    pub window_secs: u64,
    /// Burst size (max concurrent)
    pub burst_size: u32,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            max_requests: 100,
            window_secs: 60,
            burst_size: 10,
        }
    }
}
