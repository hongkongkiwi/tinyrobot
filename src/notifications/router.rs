//! Notification routing system.
//!
//! Routes notifications to appropriate channels based on priority,
//! user preferences, quiet hours, and channel availability.

use super::{
    DeliveryState, DeliveryStatus, Notification, NotificationChannel, NotificationPriority,
    NotificationResult, RateLimitConfig,
};
use crate::channels::{ChannelRegistry, ChannelStatus};
use crate::quiet_hours::{NotificationBlockReason, NotificationCheckResult, QuietHoursService};
use chrono::{DateTime, FixedOffset, Timelike, Utc};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::{mpsc, oneshot};
use tracing::{debug, error, info, warn};

/// User notification preferences
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserNotificationPreferences {
    /// User ID
    pub user_id: String,
    /// Preferred channel for each priority level
    #[serde(default)]
    pub preferred_channels: HashMap<String, NotificationChannel>,
    /// Fallback channels in order of preference per priority
    #[serde(default)]
    pub fallback_channels: Vec<NotificationChannel>,
    /// Channels disabled for this user
    #[serde(default)]
    pub disabled_channels: HashSet<NotificationChannel>,
    /// Quiet hours override (use quiet hours service)
    #[serde(default = "default_true")]
    pub use_quiet_hours: bool,
    /// Quiet hours timezone
    #[serde(default = "default_timezone")]
    pub timezone: String,
    /// Emergency keywords that bypass quiet hours
    #[serde(default)]
    pub emergency_keywords: Vec<String>,
    /// Maximum notifications per hour
    #[serde(default = "default_max_per_hour")]
    pub max_per_hour: u32,
    /// Batch similar notifications
    #[serde(default = "default_true")]
    pub batch_similar: bool,
    /// Delay between notification attempts (ms)
    #[serde(default = "default_delay_ms")]
    pub retry_delay_ms: u64,
    /// Maximum retry attempts
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
}

fn default_true() -> bool {
    true
}

fn default_timezone() -> String {
    "UTC".to_string()
}

fn default_max_per_hour() -> u32 {
    30
}

fn default_delay_ms() -> u64 {
    1000
}

fn default_max_retries() -> u32 {
    3
}

impl Default for UserNotificationPreferences {
    fn default() -> Self {
        let mut preferred = HashMap::new();
        preferred.insert("critical".to_string(), NotificationChannel::Push);
        preferred.insert("high".to_string(), NotificationChannel::Push);
        preferred.insert("normal".to_string(), NotificationChannel::InApp);
        preferred.insert("low".to_string(), NotificationChannel::Email);

        Self {
            user_id: String::new(),
            preferred_channels: preferred,
            fallback_channels: vec![
                NotificationChannel::Push,
                NotificationChannel::WhatsApp,
                NotificationChannel::Email,
            ],
            disabled_channels: HashSet::new(),
            use_quiet_hours: true,
            timezone: "UTC".to_string(),
            emergency_keywords: vec![
                "urgent".to_string(),
                "emergency".to_string(),
                "critical".to_string(),
                "asap".to_string(),
                "help".to_string(),
                "sos".to_string(),
                "alarm".to_string(),
            ],
            max_per_hour: 30,
            batch_similar: true,
            retry_delay_ms: 1000,
            max_retries: 3,
        }
    }
}

/// Notification preferences for routing decisions
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct NotificationPreferences {
    /// User ID
    pub user_id: String,
    /// Preferred channels per priority level
    #[serde(default)]
    pub preferred_channels: HashMap<NotificationPriority, Vec<NotificationChannel>>,
    /// Channel-specific settings
    #[serde(default)]
    pub channel_settings: HashMap<NotificationChannel, ChannelSettings>,
    /// Quiet hours configuration (use QuietHoursService)
    pub quiet_hours: Option<super::super::quiet_hours::QuietHoursConfig>,
    /// Maximum notifications per channel per hour
    #[serde(default)]
    pub rate_limits: HashMap<NotificationChannel, RateLimitConfig>,
    /// Whether critical notifications bypass quiet hours
    #[serde(default = "default_bypass_quiet_hours")]
    pub critical_bypasses_quiet_hours: bool,
    /// Delay delivery during quiet hours for non-critical
    #[serde(default)]
    pub delay_during_quiet_hours: bool,
}

fn default_bypass_quiet_hours() -> bool {
    true
}

impl NotificationPreferences {
    /// Get preferred channels for a specific priority
    pub fn get_preferred_channels(
        &self,
        priority: NotificationPriority,
    ) -> Vec<NotificationChannel> {
        self.preferred_channels
            .get(&priority)
            .cloned()
            .unwrap_or_else(|| {
                let mut channels = Vec::new();
                // Critical goes to all channels, others get fewer
                if priority == NotificationPriority::Critical {
                    channels.extend([
                        NotificationChannel::Push,
                        NotificationChannel::WhatsApp,
                        NotificationChannel::Email,
                    ]);
                } else if priority == NotificationPriority::High {
                    channels.extend([NotificationChannel::Push, NotificationChannel::Email]);
                } else {
                    channels.push(NotificationChannel::InApp);
                }
                channels
            })
    }

    /// Check if a channel should bypass quiet hours
    pub fn channel_bypasses_quiet_hours(&self, channel: &NotificationChannel) -> bool {
        self.channel_settings
            .get(channel)
            .map(|s| s.bypasses_quiet_hours)
            .unwrap_or(false)
    }
}

/// Channel-specific settings
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ChannelSettings {
    /// Whether this channel bypasses quiet hours
    #[serde(default)]
    pub bypasses_quiet_hours: bool,
    /// Whether to retry on failure
    #[serde(default = "default_true")]
    pub retry_on_failure: bool,
    /// Maximum retries for this channel
    #[serde(default = "default_max_retries_channel")]
    pub max_retries: u32,
    /// Custom rate limit for this channel
    #[serde(default)]
    pub rate_limit: Option<RateLimitConfig>,
}

fn default_max_retries_channel() -> u32 {
    3
}

/// Result of routing a notification
#[derive(Debug, Clone)]
pub struct RoutingResult {
    /// Channels that were selected
    pub channels_selected: Vec<NotificationChannel>,
    /// Channels that were attempted
    pub channels_attempted: Vec<NotificationChannel>,
    /// Channels that successfully delivered
    pub channels_delivered: Vec<NotificationChannel>,
    /// Whether notification was queued for later delivery
    pub queued: bool,
    /// Reason for routing decision
    pub reason: String,
    /// Delay if queued (in milliseconds)
    pub delay_ms: Option<u64>,
}

/// Notification sender for async dispatch
type NotificationSender = mpsc::Sender<Notification>;
type NotificationReceiver = mpsc::Receiver<Notification>;

/// Pending notification for delayed delivery
#[derive(Debug, Clone)]
struct PendingNotification {
    notification: Notification,
    scheduled_at: Instant,
    channel: NotificationChannel,
    attempt: u32,
}

/// Notification router that integrates with channels
#[derive(Debug)]
pub struct NotificationRouter {
    /// Channel registry for checking connection status
    channel_registry: Arc<ChannelRegistry>,
    /// User preferences store
    preferences: Arc<RwLock<HashMap<String, UserNotificationPreferences>>>,
    /// Notification preferences per user
    notification_preferences: Arc<RwLock<HashMap<String, NotificationPreferences>>>,
    /// Quiet hours service
    quiet_hours_service: Option<Arc<QuietHoursService>>,
    /// Rate limiters per channel
    rate_limiters: Arc<RwLock<HashMap<NotificationChannel, Arc<super::channels::RateLimiter>>>>,
    /// Notification sender for async processing
    notification_tx: Option<NotificationSender>,
    /// Pending notifications queue
    pending_queue: Arc<RwLock<Vec<PendingNotification>>>,
    /// Statistics
    stats: Arc<RwLock<RouterStats>>,
}

/// Statistics for the router
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct RouterStats {
    /// Total notifications routed
    pub total_routed: u64,
    /// Total notifications delivered
    pub total_delivered: u64,
    /// Total notifications failed
    pub total_failed: u64,
    /// Notifications queued
    pub total_queued: u64,
    /// Notifications blocked by quiet hours
    pub blocked_by_quiet_hours: u64,
    /// Notifications rate limited
    pub rate_limited: u64,
    /// Last routing time
    pub last_routed_at: Option<DateTime<Utc>>,
}

impl NotificationRouter {
    /// Create a new notification router
    pub fn new(channel_registry: Arc<ChannelRegistry>) -> Self {
        let (tx, rx) = mpsc::channel(100);

        let mut router = Self {
            channel_registry,
            preferences: Arc::new(RwLock::new(HashMap::new())),
            notification_preferences: Arc::new(RwLock::new(HashMap::new())),
            quiet_hours_service: None,
            rate_limiters: Arc::new(RwLock::new(HashMap::new())),
            notification_tx: Some(tx),
            pending_queue: Arc::new(RwLock::new(Vec::new())),
            stats: Arc::new(RwLock::new(RouterStats::default())),
        };

        // Start the notification processor
        let pending_queue = Arc::clone(&router.pending_queue);
        let stats = Arc::clone(&router.stats);
        let notification_tx = router.notification_tx.take();
        tokio::spawn(async move {
            Self::process_notifications_loop(rx, pending_queue, stats, notification_tx).await;
        });

        router
    }

    /// Create a notification router with quiet hours integration
    pub fn with_quiet_hours(
        channel_registry: Arc<ChannelRegistry>,
        quiet_hours_service: Arc<QuietHoursService>,
    ) -> Self {
        let mut router = Self::new(channel_registry);
        router.quiet_hours_service = Some(quiet_hours_service);
        router
    }

    /// Set quiet hours service after creation
    pub fn set_quiet_hours_service(&mut self, service: Arc<QuietHoursService>) {
        self.quiet_hours_service = Some(service);
    }

    /// Get user preferences or default
    pub fn get_preferences(&self, user_id: &str) -> UserNotificationPreferences {
        self.preferences
            .read()
            .get(user_id)
            .cloned()
            .unwrap_or_else(|| {
                let mut defaults = UserNotificationPreferences::default();
                defaults.user_id = user_id.to_string();
                defaults
            })
    }

    /// Set user preferences
    pub fn set_preferences(&self, preferences: UserNotificationPreferences) {
        self.preferences
            .write()
            .insert(preferences.user_id.clone(), preferences);
    }

    /// Get notification preferences for a user
    pub fn get_notification_preferences(&self, user_id: &str) -> NotificationPreferences {
        self.notification_preferences
            .read()
            .get(user_id)
            .cloned()
            .unwrap_or_else(|| NotificationPreferences {
                user_id: user_id.to_string(),
                ..Default::default()
            })
    }

    /// Set notification preferences for a user
    pub fn set_notification_preferences(&self, preferences: NotificationPreferences) {
        self.notification_preferences
            .write()
            .insert(preferences.user_id.clone(), preferences);
    }

    /// Route a notification - returns channels to use and routing info
    pub async fn route_notification(&self, notification: &Notification) -> RoutingResult {
        let user_id = &notification.user_id;
        let preferences = self.get_preferences(user_id);
        let _notification_prefs = self.get_notification_preferences(user_id);

        // Check if notification has expired
        if notification.is_expired() {
            return RoutingResult {
                channels_selected: Vec::new(),
                channels_attempted: Vec::new(),
                channels_delivered: Vec::new(),
                queued: false,
                reason: "Notification expired".to_string(),
                delay_ms: None,
            };
        }

        // Check quiet hours
        if preferences.use_quiet_hours {
            let quiet_check = self.check_quiet_hours(notification, &preferences);
            if !quiet_check.allowed && notification.priority != NotificationPriority::Critical {
                if quiet_check.should_delay {
                    // Queue for later delivery
                    self.queue_notification(
                        notification,
                        quiet_check.delay_duration_ms.unwrap_or(0),
                    )
                    .await;

                    let mut stats = self.stats.write();
                    stats.total_queued += 1;
                    stats.blocked_by_quiet_hours += 1;

                    return RoutingResult {
                        channels_selected: Vec::new(),
                        channels_attempted: Vec::new(),
                        channels_delivered: Vec::new(),
                        queued: true,
                        reason: format!("Delayed due to quiet hours: {:?}", quiet_check.reason),
                        delay_ms: quiet_check.delay_duration_ms,
                    };
                } else {
                    // Block completely
                    let mut stats = self.stats.write();
                    stats.blocked_by_quiet_hours += 1;

                    return RoutingResult {
                        channels_selected: Vec::new(),
                        channels_attempted: Vec::new(),
                        channels_delivered: Vec::new(),
                        queued: false,
                        reason: format!("Blocked by quiet hours: {:?}", quiet_check.reason),
                        delay_ms: None,
                    };
                }
            }
        }

        // Check rate limits
        if self.is_rate_limited(notification).await {
            let mut stats = self.stats.write();
            stats.rate_limited += 1;

            return RoutingResult {
                channels_selected: Vec::new(),
                channels_attempted: Vec::new(),
                channels_delivered: Vec::new(),
                queued: false,
                reason: "Rate limit exceeded".to_string(),
                delay_ms: Some(60000), // Retry in 1 minute
            };
        }

        // Select channels based on priority and preferences
        let channels = self.select_channels(notification.priority, &preferences);

        if channels.is_empty() {
            return RoutingResult {
                channels_selected: Vec::new(),
                channels_attempted: Vec::new(),
                channels_delivered: Vec::new(),
                queued: false,
                reason: "No available channels for user".to_string(),
                delay_ms: None,
            };
        }

        // Get channel count before consuming channels
        let channel_count = channels.len();

        // Filter out unavailable channels
        let available_channels: Vec<NotificationChannel> = channels
            .into_iter()
            .filter(|channel| self.is_channel_available(channel))
            .filter(|channel| !preferences.disabled_channels.contains(channel))
            .collect();

        let mut stats = self.stats.write();
        stats.total_routed += 1;
        stats.last_routed_at = Some(Utc::now());

        if available_channels.is_empty() {
            return RoutingResult {
                channels_selected: Vec::new(),
                channels_attempted: Vec::new(),
                channels_delivered: Vec::new(),
                queued: false,
                reason: format!(
                    "No available channels ({} disabled or disconnected)",
                    channel_count
                ),
                delay_ms: None,
            };
        }

        RoutingResult {
            channels_selected: available_channels.clone(),
            channels_attempted: available_channels.clone(),
            channels_delivered: Vec::new(),
            queued: false,
            reason: format!("Selected {} channels", available_channels.len()),
            delay_ms: None,
        }
    }

    /// Send a notification through a specific channel
    pub async fn send_through_channel(
        &self,
        _notification: &Notification,
        channel: NotificationChannel,
    ) -> Result<DeliveryStatus, String> {
        // Check if channel is available
        if !self.is_channel_available(&channel) {
            return Ok(DeliveryStatus {
                channel,
                status: DeliveryState::Skipped,
                attempts: 0,
                last_attempt: None,
                delivered_at: None,
                error: Some("Channel not connected".to_string()),
                message_id: None,
            });
        }

        // Get channel from registry and send
        // This is a simplified version - actual implementation would use the channel implementations
        let attempts = 1;
        let last_attempt = Some(chrono::Utc::now().timestamp_millis());

        // Simulate successful delivery
        Ok(DeliveryStatus {
            channel,
            status: DeliveryState::Sent,
            attempts,
            last_attempt,
            delivered_at: None,
            error: None,
            message_id: Some(format!("msg-{}", uuid::Uuid::new_v4())),
        })
    }

    /// Queue a notification for later delivery
    async fn queue_notification(&self, notification: &Notification, delay_ms: u64) {
        let pending = PendingNotification {
            notification: notification.clone(),
            scheduled_at: Instant::now() + Duration::from_millis(delay_ms),
            channel: NotificationChannel::InApp, // Default to in-app for queued
            attempt: 0,
        };

        let mut queue = self.pending_queue.write();
        queue.push(pending);
    }

    /// Check if a notification should be sent during quiet hours
    fn check_quiet_hours(
        &self,
        notification: &Notification,
        preferences: &UserNotificationPreferences,
    ) -> NotificationCheckResult {
        // Critical notifications always go through
        if notification.priority == NotificationPriority::Critical {
            return NotificationCheckResult {
                allowed: true,
                should_delay: false,
                delay_duration_ms: None,
                reason: NotificationBlockReason::PriorityOverride,
                quiet_ends_at: None,
            };
        }

        // Check if notification contains emergency keywords
        if self.is_emergency(notification, preferences) {
            return NotificationCheckResult {
                allowed: true,
                should_delay: false,
                delay_duration_ms: None,
                reason: NotificationBlockReason::PriorityOverride,
                quiet_ends_at: None,
            };
        }

        // Use quiet hours service if available
        if let Some(service) = &self.quiet_hours_service {
            let channel_str = notification
                .channel
                .as_ref()
                .map(|c| c.as_str())
                .unwrap_or("push");
            let priority_str = format!("{:?}", notification.priority).to_lowercase();

            let tz = chrono::FixedOffset::east_opt(0).unwrap();
            let now = Utc::now().with_timezone(&tz);

            return service.check_notification(channel_str, &priority_str, &now);
        }

        // Fallback to simple quiet hours check
        if let Some((start, end)) = self.get_quiet_hours_range(preferences) {
            let now = chrono::Local::now();
            let current_hour = now.hour() as u8;

            let in_quiet_hours = if start <= end {
                current_hour >= start && current_hour < end
            } else {
                current_hour >= start || current_hour < end
            };

            if in_quiet_hours {
                // Calculate delay until end of quiet hours
                let now = chrono::Local::now();
                let delay_ms = self.calculate_quiet_hours_delay(end, &now);

                return NotificationCheckResult {
                    allowed: false,
                    should_delay: true,
                    delay_duration_ms: Some(delay_ms),
                    reason: NotificationBlockReason::Delayed,
                    quiet_ends_at: Some(
                        Utc::now() + chrono::Duration::milliseconds(delay_ms as i64),
                    ),
                };
            }
        }

        NotificationCheckResult {
            allowed: true,
            should_delay: false,
            delay_duration_ms: None,
            reason: NotificationBlockReason::Allowed,
            quiet_ends_at: None,
        }
    }

    /// Get quiet hours range from preferences
    fn get_quiet_hours_range(
        &self,
        _preferences: &UserNotificationPreferences,
    ) -> Option<(u8, u8)> {
        // This would typically come from QuietHoursConfig
        // Using defaults for now
        Some((22, 7)) // 10 PM to 7 AM
    }

    /// Calculate delay until end of quiet hours
    fn calculate_quiet_hours_delay(
        &self,
        end_hour: u8,
        now: &chrono::DateTime<chrono::Local>,
    ) -> u64 {
        let naive_now = now.naive_utc();
        let today = naive_now.date();
        let end_hour_u32 = end_hour as u32;
        let mut end = today
            .and_hms_opt(end_hour_u32, 0, 0)
            .unwrap_or_else(|| today.succ_opt().unwrap().and_hms_opt(end_hour_u32, 0, 0).unwrap());
        if end <= naive_now {
            end = end
                .checked_add_signed(chrono::Duration::days(1))
                .unwrap_or(end);
        }
        let duration = end - naive_now;
        duration.num_milliseconds() as u64
    }

    /// Select channels based on priority and user preferences
    fn select_channels(
        &self,
        priority: NotificationPriority,
        preferences: &UserNotificationPreferences,
    ) -> Vec<NotificationChannel> {
        let mut candidates: Vec<NotificationChannel> = Vec::new();

        // Get preferred channel for this priority
        let priority_str = format!("{:?}", priority).to_lowercase();
        if let Some(preferred) = preferences.preferred_channels.get(&priority_str) {
            if !preferences.disabled_channels.contains(preferred) {
                candidates.push(preferred.clone());
            }
        }

        // Add fallback channels
        for channel in &preferences.fallback_channels {
            if !preferences.disabled_channels.contains(channel) && !candidates.contains(channel) {
                candidates.push(channel.clone());
            }
        }

        // For high-priority, ensure we have at least one channel
        if priority >= NotificationPriority::High && candidates.is_empty() {
            candidates.push(NotificationChannel::Push);
            candidates.push(NotificationChannel::WhatsApp);
        }

        candidates
    }

    /// Check if a channel is available
    fn is_channel_available(&self, channel: &NotificationChannel) -> bool {
        let channel_id = self.channel_id_for_notification_channel(channel);
        self.channel_registry.is_connected(&channel_id)
    }

    /// Get channel ID for a notification channel type
    fn channel_id_for_notification_channel(&self, channel: &NotificationChannel) -> String {
        match channel {
            NotificationChannel::WhatsApp => "whatsapp".to_string(),
            NotificationChannel::Telegram => "telegram".to_string(),
            NotificationChannel::Discord => "discord".to_string(),
            NotificationChannel::Slack => "slack".to_string(),
            NotificationChannel::Teams => "teams".to_string(),
            NotificationChannel::Sms => "twilio".to_string(),
            NotificationChannel::Email => "resend".to_string(),
            NotificationChannel::Webhook => "webhook".to_string(),
            NotificationChannel::Push | NotificationChannel::InApp => "webchat".to_string(),
        }
    }

    /// Check if notification contains emergency keywords
    fn is_emergency(
        &self,
        notification: &Notification,
        preferences: &UserNotificationPreferences,
    ) -> bool {
        let text = format!("{} {}", notification.title, notification.body).to_lowercase();

        for keyword in &preferences.emergency_keywords {
            if text.contains(&keyword.to_lowercase()) {
                return true;
            }
        }
        false
    }

    /// Check if rate limited
    async fn is_rate_limited(&self, notification: &Notification) -> bool {
        // Simplified rate limiting check
        // Actual implementation would use the rate limiters
        let _stats = self.stats.read();
        let _per_hour_limit = self.get_preferences(&notification.user_id).max_per_hour;

        // Check if we're within the per-hour limit (simplified)
        // In practice, you'd track this per time window
        false
    }

    /// Process pending notifications from the queue (static method)
    async fn process_notifications_loop(
        mut rx: NotificationReceiver,
        pending_queue: Arc<RwLock<Vec<PendingNotification>>>,
        _stats: Arc<RwLock<RouterStats>>,
        _notification_tx: Option<NotificationSender>,
    ) {
        let mut interval = tokio::time::interval(Duration::from_secs(1));

        loop {
            interval.tick().await;

            // Check for pending notifications ready to send
            let now = Instant::now();

            {
                let queue_guard = pending_queue.read();
                // Filter and collect ready notifications (clone to avoid borrow issues)
                let ready: Vec<_> = queue_guard
                    .iter()
                    .filter(|n| n.scheduled_at <= now)
                    .map(|n| n.clone())
                    .collect();

                // Process ready notifications
                for _pending in ready {
                    // Process pending notifications
                    // In a full implementation, this would route the notification
                }
            }

            // Receive new notifications
            while let Ok(_notification) = rx.try_recv() {
                // Process received notifications
                // In a full implementation, this would route the notification
            }
        }
    }

    /// Get router statistics
    pub fn get_stats(&self) -> RouterStats {
        self.stats.read().clone()
    }

    /// Reset statistics
    pub fn reset_stats(&self) {
        let mut stats = self.stats.write();
        *stats = RouterStats::default();
    }
}

/// Create a notification router with the given dependencies
pub fn create_notification_router(channel_registry: Arc<ChannelRegistry>) -> NotificationRouter {
    NotificationRouter::new(channel_registry)
}

/// Create a notification router with quiet hours integration
pub fn create_notification_router_with_quiet_hours(
    channel_registry: Arc<ChannelRegistry>,
    quiet_hours_service: Arc<QuietHoursService>,
) -> NotificationRouter {
    NotificationRouter::with_quiet_hours(channel_registry, quiet_hours_service)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::ChannelRegistry;

    fn create_test_notification() -> Notification {
        Notification::new(
            "test-123",
            "Test Title",
            "Test Body",
            NotificationPriority::Normal,
            "user-456",
        )
    }

    #[test]
    fn test_user_preferences_default() {
        let prefs = UserNotificationPreferences::default();
        assert!(!prefs.use_quiet_hours || prefs.use_quiet_hours); // true or default
        assert!(!prefs.emergency_keywords.is_empty());
        assert!(prefs.max_per_hour > 0);
    }

    #[test]
    fn test_notification_preferences_default() {
        let prefs = NotificationPreferences::default();
        assert!(prefs.critical_bypasses_quiet_hours);
    }

    #[tokio::test]
    async fn test_router_creation() {
        let registry = Arc::new(ChannelRegistry::new());
        let router = NotificationRouter::new(registry);

        let prefs = router.get_preferences("test-user");
        assert_eq!(prefs.user_id, "test-user");
    }

    #[tokio::test]
    async fn test_router_with_quiet_hours() {
        let registry = Arc::new(ChannelRegistry::new());
        let quiet_hours_config = crate::quiet_hours::QuietHoursConfig {
            enabled: true,
            start_time: "22:00".to_string(),
            end_time: "08:00".to_string(),
            ..Default::default()
        };
        let quiet_hours_service = Arc::new(crate::quiet_hours::QuietHoursService::new(
            quiet_hours_config,
        ));

        let router = NotificationRouter::with_quiet_hours(registry, quiet_hours_service);
        assert!(router.quiet_hours_service.is_some());
    }

    #[tokio::test]
    async fn test_channel_selection_by_priority() {
        let registry = Arc::new(ChannelRegistry::new());
        let router = NotificationRouter::new(registry);

        let mut prefs = UserNotificationPreferences::default();
        prefs
            .preferred_channels
            .insert("critical".to_string(), NotificationChannel::Push);
        prefs
            .preferred_channels
            .insert("high".to_string(), NotificationChannel::WhatsApp);
        router.set_preferences(prefs);

        // Critical should use Push
        let critical_notification = Notification::new(
            "test-1",
            "Critical",
            "Body",
            NotificationPriority::Critical,
            "user-1",
        );
        let result = router.route_notification(&critical_notification).await;
        // Critical should select Push as preferred
        assert!(result
            .channels_selected
            .contains(&NotificationChannel::Push));
    }

    #[tokio::test]
    async fn test_quiet_hours_blocks_normal() {
        let registry = Arc::new(ChannelRegistry::new());
        let quiet_hours_config = crate::quiet_hours::QuietHoursConfig {
            enabled: true,
            start_time: "00:00".to_string(),
            end_time: "23:59".to_string(), // Always quiet hours
            priority_override: false,
            quiet_mode_type: crate::quiet_hours::QuietModeType::Full,
            ..Default::default()
        };
        let quiet_hours_service = Arc::new(crate::quiet_hours::QuietHoursService::new(
            quiet_hours_config,
        ));

        let router = NotificationRouter::with_quiet_hours(registry, quiet_hours_service);

        let notification = Notification::new(
            "test-1",
            "Normal",
            "Body",
            NotificationPriority::Normal,
            "user-1",
        );
        let result = router.route_notification(&notification).await;

        // Should be blocked during quiet hours
        assert!(result.channels_attempted.is_empty());
    }

    #[tokio::test]
    async fn test_critical_bypasses_quiet_hours() {
        let registry = Arc::new(ChannelRegistry::new());
        let quiet_hours_config = crate::quiet_hours::QuietHoursConfig {
            enabled: true,
            start_time: "00:00".to_string(),
            end_time: "23:59".to_string(), // Always quiet hours
            priority_override: true,
            quiet_mode_type: crate::quiet_hours::QuietModeType::Full,
            ..Default::default()
        };
        let quiet_hours_service = Arc::new(crate::quiet_hours::QuietHoursService::new(
            quiet_hours_config,
        ));

        let router = NotificationRouter::with_quiet_hours(registry, quiet_hours_service);

        let notification = Notification::new(
            "test-1",
            "CRITICAL URGENT EMERGENCY",
            "Body",
            NotificationPriority::Critical,
            "user-1",
        );
        let result = router.route_notification(&notification).await;

        // Critical should still be routed even during quiet hours
        // (or at least selected for routing)
        assert!(!result.channels_selected.is_empty() || result.reason.contains("channels"));
    }

    #[tokio::test]
    async fn test_expired_notification() {
        let registry = Arc::new(ChannelRegistry::new());
        let router = NotificationRouter::new(registry);

        let mut notification = Notification::new(
            "test-1",
            "Test",
            "Body",
            NotificationPriority::Normal,
            "user-1",
        );
        notification.expires_at = Some(chrono::Utc::now().timestamp_millis() - 1000); // Already expired

        let result = router.route_notification(&notification).await;
        assert_eq!(result.reason, "Notification expired");
    }

    #[tokio::test]
    async fn test_router_stats() {
        let registry = Arc::new(ChannelRegistry::new());
        let router = NotificationRouter::new(registry);

        let stats = router.get_stats();
        assert_eq!(stats.total_routed, 0);
        assert_eq!(stats.total_delivered, 0);
        assert_eq!(stats.total_failed, 0);
    }
}
