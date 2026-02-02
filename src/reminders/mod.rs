//! Reminder system with smart contextual triggers.
//!
//! Provides time-based and context-aware reminders with natural language parsing.
//! Features include:
//! - Time-based and recurring reminders
//! - Context conditions (keywords, senders, time ranges, days, channels)
//! - Priority levels and escalation
//! - Quiet hours integration
//! - Async manager with callbacks

use chrono::{DateTime, Datelike, TimeZone, Timelike, Utc, Weekday};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use thiserror::Error;
use tokio::sync::mpsc;
use uuid::Uuid;

pub mod parser;

// Re-exports
pub use parser::{ParsedReminder, ReminderParser};

/// Maximum number of reminders allowed.
pub const MAX_REMINDERS: usize = 1000;

//////////////////////////////////////////////////////////////////////////////
// Enums (kept for backward compatibility)
//////////////////////////////////////////////////////////////////////////////

/// Reminder priority levels
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReminderPriority {
    Low = 0,
    Normal = 1,
    High = 2,
    Critical = 3,
}

/// Reminder status
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReminderStatus {
    Pending,
    Scheduled,
    Triggered,
    Completed,
    Cancelled,
    Snoozed,
}

/// Reminder trigger types (kept for backward compatibility)
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ReminderTrigger {
    /// Time-based trigger
    Time {
        /// Cron expression (optional)
        cron_expr: Option<String>,
        /// Unix timestamp for one-time trigger
        at_ms: Option<i64>,
        /// Interval in milliseconds for repeating
        interval_ms: Option<u64>,
    },
    /// Recurring reminder
    Recurring {
        frequency: String,
        interval: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        days_of_week: Option<Vec<u8>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        day_of_month: Option<u8>,
    },
}

//////////////////////////////////////////////////////////////////////////////
// New: Recurrence enum (simpler than ReminderTrigger for common cases)
//////////////////////////////////////////////////////////////////////////////

/// Recurrence patterns for reminders (simplified).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Recurrence {
    /// No recurrence (one-shot reminder).
    None,
    /// Repeat every day at the same time.
    Daily,
    /// Repeat every week on the same day.
    Weekly,
    /// Repeat every month on the same day.
    Monthly,
    /// Repeat every year on the same date.
    Yearly,
}

//////////////////////////////////////////////////////////////////////////////
// New: Context Conditions
//////////////////////////////////////////////////////////////////////////////

/// Context conditions that can trigger a reminder.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ContextCondition {
    /// Match specific keywords in messages.
    #[serde(rename = "keywordMatch")]
    KeywordMatch {
        /// Keywords to match (any match triggers).
        #[serde(rename = "keywords")]
        keywords: Vec<String>,
        /// Match case-insensitively.
        #[serde(default = "default_true")]
        case_insensitive: bool,
    },
    /// Match specific senders.
    #[serde(rename = "senderMatch")]
    SenderMatch {
        /// Sender identifiers to match.
        #[serde(rename = "senders")]
        senders: Vec<String>,
    },
    /// Trigger within specific time windows.
    #[serde(rename = "timeRange")]
    TimeRange {
        /// Start time (e.g., "09:00").
        #[serde(rename = "startTime")]
        start_time: String,
        /// End time (e.g., "17:00").
        #[serde(rename = "endTime")]
        end_time: String,
        /// Timezone for the range (default: local).
        #[serde(skip_serializing_if = "Option::is_none")]
        timezone: Option<String>,
    },
    /// Trigger on specific days of the week.
    #[serde(rename = "dayOfWeek")]
    DayOfWeek {
        /// Days of the week to trigger (0=Sun, 6=Sat).
        #[serde(rename = "days")]
        days: Vec<u8>,
    },
    /// Match specific channels.
    #[serde(rename = "channelMatch")]
    ChannelMatch {
        /// Channel identifiers to match.
        #[serde(rename = "channels")]
        channels: Vec<String>,
    },
}

fn default_true() -> bool {
    true
}

//////////////////////////////////////////////////////////////////////////////
// New: ReminderContext for context matching
//////////////////////////////////////////////////////////////////////////////

/// Context for matching contextual reminders.
#[derive(Debug, Clone, Default)]
pub struct ReminderContext {
    /// Message text to match against.
    pub message_text: Option<String>,
    /// Sender identifier.
    pub sender: Option<String>,
    /// Channel identifier.
    pub channel: Option<String>,
    /// Current time (for time range checks).
    pub current_time: Option<DateTime<Utc>>,
}

/// Result of evaluating a single condition.
#[derive(Debug, Clone)]
pub struct ConditionResult {
    /// The condition that was evaluated.
    pub condition: ContextCondition,
    /// Whether this condition matched.
    pub matched: bool,
}

/// Result of a context match.
#[derive(Debug, Clone)]
pub struct ContextMatchResult {
    /// Whether all conditions matched.
    pub matched: bool,
    /// Which specific conditions matched/failed.
    pub condition_results: Vec<ConditionResult>,
}

//////////////////////////////////////////////////////////////////////////////
// Structures
//////////////////////////////////////////////////////////////////////////////

/// Reminder escalation configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EscalationConfig {
    pub after_minutes: u32,
    pub new_priority: ReminderPriority,
    pub escalation_message: Option<String>,
    pub max_escalations: u32,
    pub current_escalation: u32,
}

/// A reminder instance (extended with new fields).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    /// Unique identifier.
    pub id: String,
    /// User ID (for multi-user systems).
    #[serde(rename = "userId", skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    /// Human-readable title.
    pub title: String,
    /// Description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Detailed message content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Priority level.
    pub priority: ReminderPriority,
    /// Current status.
    pub status: ReminderStatus,
    /// Original trigger time (for calculating next occurrence).
    #[serde(
        rename = "originalTriggerTime",
        skip_serializing_if = "Option::is_none"
    )]
    pub original_trigger_time: Option<DateTime<Utc>>,
    /// When the reminder should trigger.
    #[serde(rename = "triggerTime")]
    pub trigger_time: DateTime<Utc>,
    /// Recurrence pattern (new simplified version).
    #[serde(default)]
    pub recurrence: Recurrence,
    /// Trigger definition (legacy support).
    pub trigger: ReminderTrigger,
    /// Optional context conditions for contextual triggers.
    #[serde(rename = "contextConditions", skip_serializing_if = "Option::is_none")]
    pub context_conditions: Option<Vec<ContextCondition>>,
    /// Tags for categorization.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    /// Action URL.
    #[serde(rename = "actionUrl", skip_serializing_if = "Option::is_none")]
    pub action_url: Option<String>,
    /// Escalation config.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub escalation: Option<EscalationConfig>,
    /// When the reminder was created.
    #[serde(rename = "createdAt")]
    pub created_at: DateTime<Utc>,
    /// When the reminder was last updated.
    #[serde(rename = "updatedAt")]
    pub updated_at: DateTime<Utc>,
    /// When it was last triggered.
    #[serde(rename = "lastTriggeredAt", skip_serializing_if = "Option::is_none")]
    pub last_triggered_at: Option<DateTime<Utc>>,
}

impl Reminder {
    /// Create a new reminder (legacy constructor for backward compatibility).
    pub fn new(id: String, user_id: String, title: String, trigger: ReminderTrigger) -> Self {
        let now = Utc::now();

        Self {
            id,
            user_id: Some(user_id),
            title,
            description: None,
            content: None,
            priority: ReminderPriority::Normal,
            status: ReminderStatus::Pending,
            original_trigger_time: None,
            trigger_time: now,
            recurrence: Recurrence::None,
            trigger,
            context_conditions: None,
            tags: None,
            action_url: None,
            escalation: None,
            created_at: now,
            updated_at: now,
            last_triggered_at: None,
        }
    }

    /// Check if reminder is due.
    pub fn is_due(&self) -> bool {
        let now = Utc::now();
        self.trigger_time <= now && self.status == ReminderStatus::Pending
    }

    /// Get the next recurrence time.
    pub fn next_recurrence(&self) -> Option<DateTime<Utc>> {
        calculate_next_recurrence(self.trigger_time, self.recurrence)
    }
}

/// Input for creating a new reminder.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderCreate {
    #[serde(rename = "userId")]
    pub user_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub content: Option<String>,
    #[serde(default)]
    pub priority: ReminderPriority,
    #[serde(rename = "triggerTime")]
    pub trigger_time: DateTime<Utc>,
    #[serde(default)]
    pub recurrence: Recurrence,
    #[serde(rename = "contextConditions")]
    pub context_conditions: Option<Vec<ContextCondition>>,
    pub tags: Option<Vec<String>>,
    #[serde(rename = "actionUrl")]
    pub action_url: Option<String>,
}

/// Patch for updating a reminder.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderPatch {
    pub title: Option<String>,
    pub description: Option<String>,
    pub content: Option<String>,
    pub priority: Option<ReminderPriority>,
    pub status: Option<ReminderStatus>,
    #[serde(rename = "triggerTime")]
    pub trigger_time: Option<DateTime<Utc>>,
    pub recurrence: Option<Recurrence>,
    #[serde(rename = "contextConditions")]
    pub context_conditions: Option<Vec<ContextCondition>>,
    pub tags: Option<Vec<String>>,
    #[serde(rename = "actionUrl")]
    pub action_url: Option<String>,
}

/// A trigger event when a reminder fires.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderTriggered {
    #[serde(rename = "reminderId")]
    pub reminder_id: String,
    pub title: String,
    pub message: String,
    pub priority: ReminderPriority,
    #[serde(rename = "originalTriggerTime")]
    pub original_trigger_time: DateTime<Utc>,
    #[serde(rename = "triggeredAt")]
    pub triggered_at: DateTime<Utc>,
    #[serde(rename = "nextRecurrence", skip_serializing_if = "Option::is_none")]
    pub next_recurrence: Option<DateTime<Utc>>,
}

//////////////////////////////////////////////////////////////////////////////
// Errors
//////////////////////////////////////////////////////////////////////////////

/// Errors that can occur in the reminder system.
#[derive(Debug, Error)]
pub enum ReminderError {
    #[error("reminder not found: {0}")]
    NotFound(String),
    #[error("store error: {0}")]
    StoreError(String),
    #[error("recurrence error: {0}")]
    RecurrenceError(String),
    #[error("context match error: {0}")]
    ContextMatchError(String),
    #[error("reminder limit exceeded (max {0})")]
    LimitExceeded(usize),
    #[error("invalid recurrence calculation")]
    InvalidRecurrence,
    #[error("quiet hours violation: reminder deferred")]
    QuietHoursViolation,
}

//////////////////////////////////////////////////////////////////////////////
// Store Trait and Implementation
//////////////////////////////////////////////////////////////////////////////

/// Trait for reminder storage operations.
#[async_trait::async_trait]
pub trait ReminderStore: Send + Sync {
    /// Create a new reminder.
    async fn create(&self, reminder: Reminder) -> Result<Reminder, ReminderError>;

    /// Get a reminder by ID.
    async fn get(&self, id: &str) -> Option<Reminder>;

    /// Update a reminder.
    async fn update(&self, id: &str, patch: ReminderPatch) -> Result<Reminder, ReminderError>;

    /// Delete a reminder.
    async fn delete(&self, id: &str) -> Result<(), ReminderError>;

    /// List all reminders.
    async fn list(&self, include_cancelled: bool) -> Vec<Reminder>;

    /// Find all reminders that are due at the current time.
    async fn find_due_reminders(&self, now: DateTime<Utc>) -> Vec<Reminder>;

    /// Find reminders matching the given context.
    async fn find_by_context(&self, context: &ReminderContext) -> Vec<Reminder>;
}

/// In-memory reminder store for testing and simple use cases.
#[derive(Debug)]
pub struct InMemoryReminderStore {
    reminders: RwLock<HashMap<String, Reminder>>,
}

impl InMemoryReminderStore {
    /// Create a new in-memory store.
    pub fn new() -> Self {
        Self {
            reminders: RwLock::new(HashMap::new()),
        }
    }
}

impl Default for InMemoryReminderStore {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl ReminderStore for InMemoryReminderStore {
    async fn create(&self, reminder: Reminder) -> Result<Reminder, ReminderError> {
        let mut reminders = self.reminders.write();
        if reminders.len() >= MAX_REMINDERS {
            return Err(ReminderError::LimitExceeded(MAX_REMINDERS));
        }
        reminders.insert(reminder.id.clone(), reminder.clone());
        Ok(reminder)
    }

    async fn get(&self, id: &str) -> Option<Reminder> {
        self.reminders.read().get(id).cloned()
    }

    async fn update(&self, id: &str, patch: ReminderPatch) -> Result<Reminder, ReminderError> {
        let now = Utc::now();
        let mut reminders = self.reminders.write();

        let reminder = reminders
            .get_mut(id)
            .ok_or_else(|| ReminderError::NotFound(id.to_string()))?;

        if let Some(title) = patch.title {
            reminder.title = title;
        }
        if let Some(description) = patch.description {
            reminder.description = Some(description);
        }
        if let Some(content) = patch.content {
            reminder.content = Some(content);
        }
        if let Some(priority) = patch.priority {
            reminder.priority = priority;
        }
        if let Some(status) = patch.status {
            reminder.status = status;
        }
        if let Some(trigger_time) = patch.trigger_time {
            reminder.trigger_time = trigger_time;
        }
        if let Some(recurrence) = patch.recurrence {
            reminder.recurrence = recurrence;
        }
        if let Some(conditions) = patch.context_conditions {
            reminder.context_conditions = Some(conditions);
        }
        if let Some(tags) = patch.tags {
            reminder.tags = Some(tags);
        }
        if let Some(action_url) = patch.action_url {
            reminder.action_url = Some(action_url);
        }

        reminder.updated_at = now;

        Ok(reminder.clone())
    }

    async fn delete(&self, id: &str) -> Result<(), ReminderError> {
        let mut reminders = self.reminders.write();
        if reminders.remove(id).is_some() {
            Ok(())
        } else {
            Err(ReminderError::NotFound(id.to_string()))
        }
    }

    async fn list(&self, include_cancelled: bool) -> Vec<Reminder> {
        let reminders = self.reminders.read();
        let mut result: Vec<Reminder> = if include_cancelled {
            reminders.values().cloned().collect()
        } else {
            reminders
                .values()
                .filter(|r| r.status != ReminderStatus::Cancelled)
                .cloned()
                .collect()
        };

        // Sort by trigger time, then by priority
        result.sort_by(|a, b| {
            let time_cmp = a.trigger_time.cmp(&b.trigger_time);
            if time_cmp != std::cmp::Ordering::Equal {
                return time_cmp;
            }
            b.priority.cmp(&a.priority)
        });

        result
    }

    async fn find_due_reminders(&self, now: DateTime<Utc>) -> Vec<Reminder> {
        let reminders = self.reminders.read();
        reminders
            .values()
            .filter(|r| r.status == ReminderStatus::Pending && r.trigger_time <= now)
            .cloned()
            .collect()
    }

    async fn find_by_context(&self, context: &ReminderContext) -> Vec<Reminder> {
        let reminders = self.reminders.read();
        let now = context.current_time.unwrap_or_else(Utc::now);

        reminders
            .values()
            .filter(|r| {
                if r.status != ReminderStatus::Pending {
                    return false;
                }
                if let Some(conditions) = &r.context_conditions {
                    match_conditions(conditions, context, &now).matched
                } else {
                    false
                }
            })
            .cloned()
            .collect()
    }
}

//////////////////////////////////////////////////////////////////////////////
// Context Matching Functions
//////////////////////////////////////////////////////////////////////////////

/// Match context conditions against a given context.
pub fn match_conditions(
    conditions: &[ContextCondition],
    context: &ReminderContext,
    now: &DateTime<Utc>,
) -> ContextMatchResult {
    let mut condition_results = Vec::new();
    let mut all_matched = true;

    for condition in conditions {
        let matched = match condition {
            ContextCondition::KeywordMatch {
                keywords,
                case_insensitive,
            } => {
                let text = context.message_text.as_ref();
                let text_lower = text.map(|t| t.to_lowercase());
                let matches = if *case_insensitive {
                    keywords.iter().any(|kw| {
                        text_lower
                            .as_ref()
                            .map(|t| t.contains(&kw.to_lowercase()))
                            .unwrap_or(false)
                    })
                } else {
                    keywords
                        .iter()
                        .any(|kw| text.map(|t| t.contains(kw)).unwrap_or(false))
                };
                matches
            }
            ContextCondition::SenderMatch { senders } => {
                if let Some(sender) = &context.sender {
                    senders.iter().any(|s| s == sender)
                } else {
                    false
                }
            }
            ContextCondition::TimeRange {
                start_time,
                end_time,
                timezone: _,
            } => {
                // Parse times (assume HH:MM format)
                let parse_time = |s: &str| -> Option<(u32, u32)> {
                    let parts: Vec<&str> = s.split(':').collect();
                    if parts.len() == 2 {
                        let hour = parts[0].parse().ok()?;
                        let min = parts[1].parse().ok()?;
                        Some((hour, min))
                    } else {
                        None
                    }
                };

                if let (Some((start_h, start_m)), Some((end_h, end_m))) =
                    (parse_time(start_time), parse_time(end_time))
                {
                    let current_h = now.hour();
                    let current_m = now.minute();
                    let current_total = current_h * 60 + current_m;
                    let start_total = start_h * 60 + start_m;
                    let end_total = end_h * 60 + end_m;

                    if start_total <= end_total {
                        current_total >= start_total && current_total <= end_total
                    } else {
                        current_total >= start_total || current_total <= end_total
                    }
                } else {
                    false
                }
            }
            ContextCondition::DayOfWeek { days } => {
                let dow = now.weekday().num_days_from_sunday() as u8;
                days.contains(&dow)
            }
            ContextCondition::ChannelMatch { channels } => {
                if let Some(channel) = &context.channel {
                    channels.iter().any(|c| c == channel)
                } else {
                    false
                }
            }
        };

        condition_results.push(ConditionResult {
            condition: condition.clone(),
            matched,
        });

        if !matched {
            all_matched = false;
        }
    }

    ContextMatchResult {
        matched: all_matched,
        condition_results,
    }
}

//////////////////////////////////////////////////////////////////////////////
// Recurrence Functions
//////////////////////////////////////////////////////////////////////////////

/// Calculate the next occurrence of a recurring reminder.
pub fn calculate_next_recurrence(
    trigger_time: DateTime<Utc>,
    recurrence: Recurrence,
) -> Option<DateTime<Utc>> {
    use chrono::Duration as CDuration;

    match recurrence {
        Recurrence::None => None,
        Recurrence::Daily => Some(trigger_time + CDuration::days(1)),
        Recurrence::Weekly => Some(trigger_time + CDuration::weeks(1)),
        Recurrence::Monthly => {
            let year = trigger_time.year();
            let month = trigger_time.month();
            let day = trigger_time.day();
            let hour = trigger_time.hour();
            let min = trigger_time.minute();
            let sec = trigger_time.second();

            let next_month = if month == 12 {
                (year + 1, 1)
            } else {
                (year, month + 1)
            };

            let last_day = Utc.from_utc_datetime(
                &chrono::NaiveDate::from_ymd_opt(next_month.0, next_month.1, 1)?
                    .pred_opt()?
                    .and_hms_opt(hour, min, sec)?,
            );

            let target_day = if day > last_day.day() {
                last_day.day()
            } else {
                day
            };

            Some(
                Utc.with_ymd_and_hms(next_month.0, next_month.1, target_day, hour, min, sec)
                    .unwrap(),
            )
        }
        Recurrence::Yearly => {
            let year = trigger_time.year();
            let month = trigger_time.month();
            let day = trigger_time.day();
            let hour = trigger_time.hour();
            let min = trigger_time.minute();
            let sec = trigger_time.second();

            let target_day = if month == 2 && day == 29 {
                let is_leap_year = |y: i32| (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0);
                if is_leap_year(year + 1) {
                    29
                } else {
                    28
                }
            } else {
                day
            };

            Some(
                Utc.with_ymd_and_hms(year + 1, month, target_day, hour, min, sec)
                    .unwrap(),
            )
        }
    }
}

//////////////////////////////////////////////////////////////////////////////
// Quiet Hours Configuration
//////////////////////////////////////////////////////////////////////////////

/// Quiet hours configuration.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuietHoursConfig {
    /// Whether quiet hours are enabled.
    #[serde(default)]
    pub enabled: bool,
    /// Start time (e.g., "22:00").
    #[serde(rename = "startTime", default)]
    pub start_time: String,
    /// End time (e.g., "07:00").
    #[serde(rename = "endTime", default)]
    pub end_time: String,
    /// Priority threshold to bypass quiet hours.
    #[serde(rename = "bypassPriority", default)]
    pub bypass_priority: Option<ReminderPriority>,
}

impl QuietHoursConfig {
    /// Check if quiet hours are active at the given time.
    pub fn is_active(&self, now: &DateTime<Utc>) -> bool {
        if !self.enabled || self.start_time.is_empty() || self.end_time.is_empty() {
            return false;
        }

        let parse_time = |s: &str| -> Option<(u32, u32)> {
            let parts: Vec<&str> = s.split(':').collect();
            if parts.len() == 2 {
                let hour = parts[0].parse().ok()?;
                let min = parts[1].parse().ok()?;
                Some((hour, min))
            } else {
                None
            }
        };

        if let (Some((start_h, start_m)), Some((end_h, end_m))) =
            (parse_time(&self.start_time), parse_time(&self.end_time))
        {
            let current_h = now.hour();
            let current_m = now.minute();
            let current_total = current_h * 60 + current_m;
            let start_total = start_h * 60 + start_m;
            let end_total = end_h * 60 + end_m;

            if start_total <= end_total {
                current_total >= start_total && current_total <= end_total
            } else {
                current_total >= start_total || current_total <= end_total
            }
        } else {
            false
        }
    }

    /// Check if a reminder should bypass quiet hours.
    pub fn should_bypass(&self, priority: ReminderPriority) -> bool {
        if let Some(bypass) = self.bypass_priority {
            priority >= bypass
        } else {
            false
        }
    }
}

//////////////////////////////////////////////////////////////////////////////
// Reminder Scheduler Trait (legacy, kept for compatibility)
//////////////////////////////////////////////////////////////////////////////

#[async_trait::async_trait]
pub trait ReminderScheduler: Send + Sync {
    /// Schedule a reminder
    async fn schedule(&self, reminder: Reminder) -> Result<(), String>;
    /// Cancel a reminder
    async fn cancel(&self, reminder_id: &str) -> Result<(), String>;
    /// Get due reminders for a user
    async fn get_due_reminders(&self, user_id: &str) -> Vec<Reminder>;
    /// Snooze a reminder
    async fn snooze(&self, reminder_id: &str, minutes: u32) -> Result<(), String>;
}

//////////////////////////////////////////////////////////////////////////////
// Default Implementations
//////////////////////////////////////////////////////////////////////////////

impl Default for ReminderPriority {
    fn default() -> Self {
        ReminderPriority::Normal
    }
}

impl Default for ReminderStatus {
    fn default() -> Self {
        ReminderStatus::Pending
    }
}

impl Default for Recurrence {
    fn default() -> Self {
        Recurrence::None
    }
}

//////////////////////////////////////////////////////////////////////////////
// Reminder Manager
//////////////////////////////////////////////////////////////////////////////

/// Callback invoked when a reminder triggers.
pub type ReminderCallback = Arc<dyn Fn(ReminderTriggered) + Send + Sync>;

/// The reminder manager that checks for due reminders and invokes callbacks.
pub struct ReminderManager {
    store: Arc<dyn ReminderStore>,
    quiet_hours: Mutex<QuietHoursConfig>,
    callbacks: Mutex<Vec<ReminderCallback>>,
    event_tx: Option<mpsc::UnboundedSender<ReminderTriggered>>,
    check_interval_ms: u64,
    running: Mutex<bool>,
}

impl std::fmt::Debug for ReminderManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReminderManager")
            .field("check_interval_ms", &self.check_interval_ms)
            .field("running", &*self.running.lock())
            .finish()
    }
}

impl ReminderManager {
    /// Create a new reminder manager.
    pub fn new(store: Arc<dyn ReminderStore>, check_interval_ms: u64) -> Self {
        Self {
            store,
            quiet_hours: Mutex::new(QuietHoursConfig::default()),
            callbacks: Mutex::new(Vec::new()),
            event_tx: None,
            check_interval_ms,
            running: Mutex::new(false),
        }
    }

    /// Set the quiet hours configuration.
    pub fn set_quiet_hours(&self, config: QuietHoursConfig) {
        *self.quiet_hours.lock() = config;
    }

    /// Get the current quiet hours configuration.
    pub fn quiet_hours(&self) -> QuietHoursConfig {
        self.quiet_hours.lock().clone()
    }

    /// Register a callback to be invoked when reminders trigger.
    pub fn on_trigger(&self, callback: ReminderCallback) {
        self.callbacks.lock().push(callback);
    }

    /// Set the event channel for emitting trigger events.
    pub fn with_event_channel(mut self, tx: mpsc::UnboundedSender<ReminderTriggered>) -> Self {
        self.event_tx = Some(tx);
        self
    }

    /// Start the background task that checks for due reminders.
    pub fn start(&self) {
        let mut running = self.running.lock();
        if *running {
            return;
        }
        *running = true;
        drop(running);

        // Clone everything we need for the async task
        let check_interval_ms = self.check_interval_ms;
        let store = Arc::clone(&self.store);
        let callbacks = self.callbacks.lock().clone();
        let event_tx = self.event_tx.clone();
        let quiet_hours_config = self.quiet_hours.lock().clone();
        let running_ptr = Arc::new(std::sync::atomic::AtomicBool::new(true));

        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(check_interval_ms));
            loop {
                interval.tick().await;

                // Check if still running
                if !running_ptr.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }

                let now = Utc::now();
                let due_reminders = store.find_due_reminders(now).await;

                for reminder in due_reminders {
                    // Use the cloned quiet_hours config
                    let is_quiet = quiet_hours_config.is_active(&now);

                    if is_quiet && !quiet_hours_config.should_bypass(reminder.priority) {
                        tracing::debug!(
                            reminder_id = %reminder.id,
                            "Skipping reminder during quiet hours"
                        );
                        continue;
                    }

                    // Calculate next recurrence
                    let next_recurrence =
                        calculate_next_recurrence(reminder.trigger_time, reminder.recurrence);

                    // Mark as triggered
                    let _ = store
                        .update(
                            &reminder.id,
                            ReminderPatch {
                                status: Some(ReminderStatus::Triggered),
                                ..Default::default()
                            },
                        )
                        .await;

                    let triggered = ReminderTriggered {
                        reminder_id: reminder.id.clone(),
                        title: reminder.title.clone(),
                        message: reminder.content.clone().unwrap_or_default(),
                        priority: reminder.priority,
                        original_trigger_time: reminder.trigger_time,
                        triggered_at: now,
                        next_recurrence,
                    };

                    // Invoke callbacks
                    for callback in callbacks.iter() {
                        callback(triggered.clone());
                    }

                    // Emit event
                    if let Some(tx) = &event_tx {
                        let _ = tx.send(triggered.clone());
                    }

                    // Update for recurrence or mark completed
                    if let Some(next_time) = next_recurrence {
                        let _ = store
                            .update(
                                &reminder.id,
                                ReminderPatch {
                                    status: Some(ReminderStatus::Pending),
                                    trigger_time: Some(next_time),
                                    ..Default::default()
                                },
                            )
                            .await;
                    } else {
                        let _ = store
                            .update(
                                &reminder.id,
                                ReminderPatch {
                                    status: Some(ReminderStatus::Completed),
                                    ..Default::default()
                                },
                            )
                            .await;
                    }
                }
            }
        });
    }

    /// Stop the background task.
    pub fn stop(&self) {
        let mut running = self.running.lock();
        *running = false;
    }

    /// Internal method to check if running (used by the background task).
    #[doc(hidden)]
    pub fn is_running(&self) -> bool {
        *self.running.lock()
    }
}

/// Create a shared in-memory reminder store.
pub fn create_memory_store() -> Arc<InMemoryReminderStore> {
    Arc::new(InMemoryReminderStore::new())
}

//////////////////////////////////////////////////////////////////////////////
// Tests
//////////////////////////////////////////////////////////////////////////////

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, hour, min, sec)
            .unwrap()
    }

    #[tokio::test]
    async fn test_reminder_create_and_get() {
        let store = create_memory_store();
        let now = Utc::now();

        let trigger = ReminderTrigger::Time {
            cron_expr: None,
            at_ms: Some(now.timestamp_millis()),
            interval_ms: None,
        };

        let reminder = store
            .create(Reminder::new(
                Uuid::new_v4().to_string(),
                "user1".to_string(),
                "Test Reminder".to_string(),
                trigger,
            ))
            .await
            .unwrap();

        assert!(!reminder.id.is_empty());
        assert_eq!(reminder.title, "Test Reminder");
        assert_eq!(reminder.status, ReminderStatus::Pending);

        let fetched = store.get(&reminder.id).await;
        assert!(fetched.is_some());
        assert_eq!(fetched.unwrap().title, "Test Reminder");
    }

    #[tokio::test]
    async fn test_reminder_update() {
        let store = create_memory_store();
        let now = Utc::now();

        let trigger = ReminderTrigger::Time {
            cron_expr: None,
            at_ms: Some(now.timestamp_millis()),
            interval_ms: None,
        };

        let reminder = store
            .create(Reminder::new(
                Uuid::new_v4().to_string(),
                "user1".to_string(),
                "Original".to_string(),
                trigger,
            ))
            .await
            .unwrap();

        let updated = store
            .update(
                &reminder.id,
                ReminderPatch {
                    title: Some("Updated".to_string()),
                    priority: Some(ReminderPriority::High),
                    ..Default::default()
                },
            )
            .await
            .unwrap();

        assert_eq!(updated.title, "Updated");
        assert_eq!(updated.priority, ReminderPriority::High);
    }

    #[tokio::test]
    async fn test_reminder_delete() {
        let store = create_memory_store();
        let now = Utc::now();

        let trigger = ReminderTrigger::Time {
            cron_expr: None,
            at_ms: Some(now.timestamp_millis()),
            interval_ms: None,
        };

        let reminder = store
            .create(Reminder::new(
                Uuid::new_v4().to_string(),
                "user1".to_string(),
                "To Delete".to_string(),
                trigger,
            ))
            .await
            .unwrap();

        assert!(store.delete(&reminder.id).await.is_ok());
        assert!(store.get(&reminder.id).await.is_none());
    }

    #[tokio::test]
    async fn test_reminder_list() {
        let store = create_memory_store();
        let now = Utc::now();

        // Add some reminders
        for i in 0..3 {
            let trigger = ReminderTrigger::Time {
                cron_expr: None,
                at_ms: Some((now + chrono::Duration::minutes(i as i64)).timestamp_millis()),
                interval_ms: None,
            };

            store
                .create(Reminder::new(
                    Uuid::new_v4().to_string(),
                    "user1".to_string(),
                    format!("Reminder {}", i),
                    trigger,
                ))
                .await
                .unwrap();
        }

        let list = store.list(false).await;
        assert_eq!(list.len(), 3);
        // Should be sorted by trigger time
        assert!(list[0].trigger_time <= list[1].trigger_time);
    }

    #[tokio::test]
    async fn test_find_due_reminders() {
        let store = create_memory_store();
        let now = Utc::now();

        // Past reminder (due)
        let past_trigger = ReminderTrigger::Time {
            cron_expr: None,
            at_ms: Some((now - chrono::Duration::hours(1)).timestamp_millis()),
            interval_ms: None,
        };
        store
            .create(Reminder::new(
                Uuid::new_v4().to_string(),
                "user1".to_string(),
                "Due".to_string(),
                past_trigger,
            ))
            .await
            .unwrap();

        // Future reminder (not due)
        let future_trigger = ReminderTrigger::Time {
            cron_expr: None,
            at_ms: Some((now + chrono::Duration::hours(1)).timestamp_millis()),
            interval_ms: None,
        };
        store
            .create(Reminder::new(
                Uuid::new_v4().to_string(),
                "user1".to_string(),
                "Future".to_string(),
                future_trigger,
            ))
            .await
            .unwrap();

        let due = store.find_due_reminders(now).await;
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].title, "Due");
    }

    #[test]
    fn test_match_keyword_condition() {
        let condition = ContextCondition::KeywordMatch {
            keywords: vec!["urgent".to_string(), "important".to_string()],
            case_insensitive: true,
        };

        let context = ReminderContext {
            message_text: Some("This is URGENT!".to_string()),
            ..Default::default()
        };

        let result = match_conditions(&[condition.clone()], &context, &Utc::now());
        assert!(result.matched);

        let context2 = ReminderContext {
            message_text: Some("Normal message".to_string()),
            ..Default::default()
        };
        let result2 = match_conditions(&[condition], &context2, &Utc::now());
        assert!(!result2.matched);
    }

    #[test]
    fn test_match_time_range_condition() {
        let condition = ContextCondition::TimeRange {
            start_time: "09:00".to_string(),
            end_time: "17:00".to_string(),
            timezone: None,
        };

        // 10:00 is within 09:00-17:00
        let within = utc(2025, 1, 15, 10, 0, 0);
        let result = match_conditions(&[condition.clone()], &ReminderContext::default(), &within);
        assert!(result.matched);

        // 20:00 is outside 09:00-17:00
        let outside = utc(2025, 1, 15, 20, 0, 0);
        let result2 = match_conditions(&[condition], &ReminderContext::default(), &outside);
        assert!(!result2.matched);
    }

    #[test]
    fn test_match_day_of_week_condition() {
        // Monday = 1
        let condition = ContextCondition::DayOfWeek {
            days: vec![1, 2, 3, 4, 5], // weekdays
        };

        // 2025-06-16 is a Monday
        let monday = utc(2025, 6, 16, 10, 0, 0);
        let result = match_conditions(&[condition.clone()], &ReminderContext::default(), &monday);
        assert!(result.matched);

        // 2025-06-21 is a Saturday
        let saturday = utc(2025, 6, 21, 10, 0, 0);
        let result2 = match_conditions(&[condition], &ReminderContext::default(), &saturday);
        assert!(!result2.matched);
    }

    #[test]
    fn test_calculate_next_recurrence_daily() {
        let trigger = utc(2025, 6, 15, 9, 0, 0);
        let next = calculate_next_recurrence(trigger, Recurrence::Daily);
        assert!(next.is_some());
        assert_eq!(next.unwrap(), utc(2025, 6, 16, 9, 0, 0));
    }

    #[test]
    fn test_calculate_next_recurrence_weekly() {
        let trigger = utc(2025, 6, 15, 9, 0, 0); // Sunday
        let next = calculate_next_recurrence(trigger, Recurrence::Weekly);
        assert!(next.is_some());
        assert_eq!(next.unwrap(), utc(2025, 6, 22, 9, 0, 0)); // Next Sunday
    }

    #[test]
    fn test_calculate_next_recurrence_monthly() {
        let trigger = utc(2025, 1, 15, 9, 0, 0);
        let next = calculate_next_recurrence(trigger, Recurrence::Monthly);
        assert!(next.is_some());
        assert_eq!(next.unwrap(), utc(2025, 2, 15, 9, 0, 0));
    }

    #[test]
    fn test_calculate_next_recurrence_monthly_overflow() {
        // Jan 31 -> Feb 28 (non-leap year)
        let trigger = utc(2025, 1, 31, 9, 0, 0);
        let next = calculate_next_recurrence(trigger, Recurrence::Monthly);
        assert!(next.is_some());
        assert_eq!(next.unwrap(), utc(2025, 2, 28, 9, 0, 0));
    }

    #[test]
    fn test_calculate_next_recurrence_yearly() {
        let trigger = utc(2025, 6, 15, 9, 0, 0);
        let next = calculate_next_recurrence(trigger, Recurrence::Yearly);
        assert!(next.is_some());
        assert_eq!(next.unwrap(), utc(2026, 6, 15, 9, 0, 0));
    }

    #[test]
    fn test_quiet_hours_config() {
        let config = QuietHoursConfig {
            enabled: true,
            start_time: "22:00".to_string(),
            end_time: "07:00".to_string(),
            bypass_priority: Some(ReminderPriority::Critical),
        };

        // 23:00 is within quiet hours
        let night = utc(2025, 1, 15, 23, 0, 0);
        assert!(config.is_active(&night));

        // 08:00 is outside quiet hours
        let morning = utc(2025, 1, 15, 8, 0, 0);
        assert!(!config.is_active(&morning));

        // Critical priority bypasses quiet hours
        assert!(config.should_bypass(ReminderPriority::Critical));
        assert!(!config.should_bypass(ReminderPriority::High));
        assert!(!config.should_bypass(ReminderPriority::Normal));
        assert!(!config.should_bypass(ReminderPriority::Low));
    }

    #[tokio::test]
    async fn test_reminder_limit() {
        let store = create_memory_store();
        let now = Utc::now();

        // Fill to limit
        for i in 0..MAX_REMINDERS {
            let trigger = ReminderTrigger::Time {
                cron_expr: None,
                at_ms: Some(now.timestamp_millis()),
                interval_ms: None,
            };

            store
                .create(Reminder::new(
                    Uuid::new_v4().to_string(),
                    "user1".to_string(),
                    format!("Reminder {}", i),
                    trigger,
                ))
                .await
                .unwrap();
        }

        // One more should fail
        let trigger = ReminderTrigger::Time {
            cron_expr: None,
            at_ms: Some(now.timestamp_millis()),
            interval_ms: None,
        };
        let result = store
            .create(Reminder::new(
                Uuid::new_v4().to_string(),
                "user1".to_string(),
                "Over Limit".to_string(),
                trigger,
            ))
            .await;

        assert!(matches!(result, Err(ReminderError::LimitExceeded(1000))));
    }

    #[tokio::test]
    async fn test_reminder_is_due() {
        let store = create_memory_store();
        let now = Utc::now();

        // Due reminder
        let past_trigger = ReminderTrigger::Time {
            cron_expr: None,
            at_ms: Some((now - chrono::Duration::hours(1)).timestamp_millis()),
            interval_ms: None,
        };
        let due_reminder = Reminder::new(
            Uuid::new_v4().to_string(),
            "user1".to_string(),
            "Due".to_string(),
            past_trigger,
        );
        assert!(due_reminder.is_due());

        // Future reminder
        let future_trigger = ReminderTrigger::Time {
            cron_expr: None,
            at_ms: Some((now + chrono::Duration::hours(1)).timestamp_millis()),
            interval_ms: None,
        };
        let future_reminder = Reminder::new(
            Uuid::new_v4().to_string(),
            "user1".to_string(),
            "Future".to_string(),
            future_trigger,
        );
        assert!(!future_reminder.is_due());
    }

    #[test]
    fn test_reminder_next_recurrence() {
        let now = utc(2025, 6, 15, 9, 0, 0);

        let trigger = ReminderTrigger::Time {
            cron_expr: None,
            at_ms: Some(now.timestamp_millis()),
            interval_ms: None,
        };

        let mut reminder = Reminder::new(
            Uuid::new_v4().to_string(),
            "user1".to_string(),
            "Test".to_string(),
            trigger,
        );
        reminder.recurrence = Recurrence::Daily;

        let next = reminder.next_recurrence();
        assert!(next.is_some());
        assert_eq!(next.unwrap(), utc(2025, 6, 16, 9, 0, 0));
    }

    #[test]
    fn test_priority_ordering() {
        use std::cmp::Ordering;

        assert_eq!(
            ReminderPriority::Critical.cmp(&ReminderPriority::High),
            Ordering::Greater
        );
        assert_eq!(
            ReminderPriority::High.cmp(&ReminderPriority::Normal),
            Ordering::Greater
        );
        assert_eq!(
            ReminderPriority::Normal.cmp(&ReminderPriority::Low),
            Ordering::Greater
        );
    }
}
