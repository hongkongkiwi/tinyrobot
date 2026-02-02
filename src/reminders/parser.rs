//! Natural language parser for reminders.
//!
//! Parses natural language strings like:
//! - "Remind me to call mom tomorrow at 3pm"
//! - "Every day at 9am exercise for 30 minutes"
//! - "Meeting in 2 hours - prepare slides"

use super::{Reminder, ReminderPriority, ReminderTrigger};
use chrono::{DateTime, Datelike, TimeZone, Timelike, Utc};
use std::time::{Duration, SystemTime};

/// Parsed reminder from natural language
#[derive(Debug, Clone)]
pub struct ParsedReminder {
    pub title: Option<String>,
    pub description: Option<String>,
    pub content: Option<String>,
    pub priority: Option<ReminderPriority>,
    pub trigger: ReminderTrigger,
    pub requires_confirmation: bool,
    pub tags: Vec<String>,
}

/// Reminder parser
pub struct ReminderParser {
    /// Keyword patterns
    reminder_keywords: Vec<&'static str>,
    /// Priority keywords
    priority_keywords: Vec<(&'static str, ReminderPriority)>,
}

impl ReminderParser {
    /// Create a new parser with default patterns
    pub fn new() -> Self {
        Self {
            reminder_keywords: vec![
                "remind me",
                "reminder",
                "remember to",
                "don't forget",
                "make sure to",
                "notify me",
                "alert me",
            ],
            priority_keywords: vec![
                ("urgent", ReminderPriority::Critical),
                ("important", ReminderPriority::High),
                ("asap", ReminderPriority::High),
                ("when you get a chance", ReminderPriority::Low),
                ("whenever", ReminderPriority::Low),
            ],
        }
    }

    /// Parse a natural language reminder string
    pub fn parse(&self, text: &str) -> Result<ParsedReminder, String> {
        let text_lower = text.to_lowercase();

        // Extract title/content
        let (title, content) = self.extract_title_content(&text_lower)?;

        // Detect priority
        let priority = self.detect_priority(&text_lower);

        // Parse trigger
        let trigger = self.parse_trigger(&text_lower)?;

        // Check for confirmation requirement
        let requires_confirmation = text_lower.contains("confirm")
            || text_lower.contains("verify")
            || text_lower.contains("make sure");

        // Extract tags
        let tags = self.extract_tags(&text_lower);

        Ok(ParsedReminder {
            title: Some(title),
            description: None,
            content: Some(content),
            priority,
            trigger,
            requires_confirmation,
            tags,
        })
    }

    /// Extract title and content from text
    fn extract_title_content(&self, text: &str) -> Result<(String, String), String> {
        // Remove common prefix keywords
        let mut cleaned = text.to_string();

        for keyword in &self.reminder_keywords {
            if let Some(idx) = cleaned.find(keyword) {
                cleaned = cleaned[idx + keyword.len()..].trim().to_string();
                break;
            }
        }

        // Clean up leading articles
        for article in &["to ", "that ", "me to ", "me that ", ""] {
            if cleaned.starts_with(article) {
                cleaned = cleaned[article.len()..].trim().to_string();
                break;
            }
        }

        // Capitalize first letter
        if let Some(first_char) = cleaned.chars().next() {
            if first_char.is_ascii_lowercase() {
                cleaned.replace_range(..1, &(first_char.to_ascii_uppercase().to_string()));
            }
        }

        // Use first sentence as title (truncated)
        let title = if let Some(idx) = cleaned.find('.') {
            cleaned[..idx.min(50)].trim_end().to_string()
        } else {
            cleaned.chars().take(50).collect::<String>()
        };

        Ok((title, cleaned))
    }

    /// Detect priority from keywords
    fn detect_priority(&self, text: &str) -> Option<ReminderPriority> {
        for (keyword, priority) in &self.priority_keywords {
            if text.contains(keyword) {
                return Some(*priority);
            }
        }
        None
    }

    /// Extract tags from text
    fn extract_tags(&self, text: &str) -> Vec<String> {
        let mut tags = Vec::new();

        // Extract #hashtags
        let hashtag_pattern = regex::Regex::new(r"#(\w+)").unwrap();
        for cap in hashtag_pattern.captures_iter(text) {
            if let Some(tag) = cap.get(1) {
                tags.push(tag.as_str().to_string());
            }
        }

        // Detect category tags
        let categories = [
            ("call", "phone"),
            ("meeting", "meetings"),
            ("email", "email"),
            ("doctor", "health"),
            ("gym", "fitness"),
            ("exercise", "fitness"),
            ("medicine", "health"),
            ("pay", "finance"),
            ("birthday", "social"),
            ("anniversary", "social"),
        ];

        for (keyword, category) in &categories {
            if text.contains(keyword) && !tags.contains(&category.to_string()) {
                tags.push(category.to_string());
            }
        }

        tags
    }

    /// Parse the trigger from text
    fn parse_trigger(&self, text: &str) -> Result<ReminderTrigger, String> {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);

        // Check for "at X time" pattern (e.g., "at 3pm", "at 9:30 am")
        if let Some(caps) = regex::Regex::new(r"(?i)at\s+(\d{1,2})(?::(\d{2}))?\s*(am|pm)")
            .unwrap()
            .captures(text)
        {
            let hour: u32 = caps
                .get(1)
                .unwrap()
                .as_str()
                .parse()
                .map_err(|_| "Invalid hour")?;
            let minute: u32 = caps
                .get(2)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(0);
            let period = caps.get(3).unwrap().as_str().to_lowercase();

            let mut hour_24 = hour;
            if period == "pm" && hour != 12 {
                hour_24 = hour + 12;
            } else if period == "am" && hour == 12 {
                hour_24 = 0;
            }

            let at_ms = chrono::Local::now()
                .with_hour(hour_24 as u32)
                .unwrap()
                .with_minute(minute as u32)
                .unwrap()
                .with_second(0)
                .unwrap()
                .timestamp_millis();

            // If time has passed today, schedule for tomorrow
            let at_ms = if at_ms < now {
                at_ms + 24 * 60 * 60 * 1000
            } else {
                at_ms
            };

            return Ok(ReminderTrigger::Time {
                cron_expr: None,
                at_ms: Some(at_ms),
                interval_ms: None,
            });
        }

        // Check for "in X time" pattern (e.g., "in 2 hours", "in 30 minutes")
        if let Some(caps) = regex::Regex::new(r"(?i)in\s+(\d+)\s+(minute|hour|day|week)s?")
            .unwrap()
            .captures(text)
        {
            let amount: u64 = caps
                .get(1)
                .unwrap()
                .as_str()
                .parse()
                .map_err(|_| "Invalid amount")?;
            let unit = caps.get(2).unwrap().as_str().to_lowercase();

            let interval_ms = match unit.as_str() {
                "minute" | "minutes" => amount * 60_000,
                "hour" | "hours" => amount * 3600_000,
                "day" | "days" => amount * 86_400_000,
                "week" | "weeks" => amount * 604_800_000,
                _ => return Err("Unknown time unit".to_string()),
            };

            let at_ms = now + interval_ms as i64;

            return Ok(ReminderTrigger::Time {
                cron_expr: None,
                at_ms: Some(at_ms),
                interval_ms: Some(interval_ms),
            });
        }

        // Check for relative day references
        let day_offsets: Vec<(&str, i64)> = vec![
            ("today", 0),
            ("tomorrow", 1),
            ("tonight", 0),
            ("this evening", 0),
            ("this afternoon", 0),
            ("this morning", 0),
        ];

        for (pattern, offset) in day_offsets {
            if text.contains(pattern) {
                let target = chrono::Local::now() + chrono::Duration::days(offset);
                let hour = if text.contains("morning") {
                    9
                } else if text.contains("afternoon") {
                    14
                } else if text.contains("evening") || text.contains("tonight") {
                    19
                } else {
                    10 // Default mid-morning
                };

                let at_ms = target
                    .with_hour(hour)
                    .unwrap()
                    .with_minute(0)
                    .unwrap()
                    .timestamp_millis();

                return Ok(ReminderTrigger::Time {
                    cron_expr: None,
                    at_ms: Some(at_ms),
                    interval_ms: None,
                });
            }
        }

        // Check for "every X" recurrence
        if text.contains("every day") || text.contains("daily") {
            return Ok(ReminderTrigger::Recurring {
                frequency: "daily".to_string(),
                interval: 1,
                days_of_week: None,
                day_of_month: None,
            });
        }

        if text.contains("every week") || text.contains("weekly") {
            return Ok(ReminderTrigger::Recurring {
                frequency: "weekly".to_string(),
                interval: 1,
                days_of_week: None,
                day_of_month: None,
            });
        }

        if text.contains("every month") || text.contains("monthly") {
            return Ok(ReminderTrigger::Recurring {
                frequency: "monthly".to_string(),
                interval: 1,
                days_of_week: None,
                day_of_month: None,
            });
        }

        // Default: 1 hour from now
        let at_ms = now + 3600_000;
        Ok(ReminderTrigger::Time {
            cron_expr: None,
            at_ms: Some(at_ms),
            interval_ms: None,
        })
    }
}

impl Default for ReminderParser {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_reminder() {
        let parser = ReminderParser::new();

        let result = parser
            .parse("Remind me to call mom tomorrow at 3pm")
            .unwrap();

        assert!(result.title.unwrap().contains("Call"));
        assert!(result.content.unwrap().contains("call mom"));
    }

    #[test]
    fn test_parse_priority_detection() {
        let parser = ReminderParser::new();

        let urgent = parser.parse("URGENT: Submit report by 5pm").unwrap();
        assert_eq!(urgent.priority, Some(ReminderPriority::Critical));

        let important = parser.parse("Important meeting at 2pm").unwrap();
        assert_eq!(important.priority, Some(ReminderPriority::High));

        let low = parser.parse("When you get a chance, review this").unwrap();
        assert_eq!(low.priority, Some(ReminderPriority::Low));
    }

    #[test]
    fn test_parse_recurring_reminder() {
        let parser = ReminderParser::new();

        let daily = parser.parse("Daily reminder to drink water").unwrap();
        match daily.trigger {
            ReminderTrigger::Recurring { frequency, .. } => {
                assert_eq!(frequency, "daily");
            }
            _ => panic!("Expected Recurring trigger"),
        }

        let weekly = parser
            .parse("Weekly team sync every Monday at 10am")
            .unwrap();
        match weekly.trigger {
            ReminderTrigger::Recurring { frequency, .. } => {
                assert_eq!(frequency, "weekly");
            }
            _ => panic!("Expected Recurring trigger"),
        }
    }

    #[test]
    fn test_parse_tag_extraction() {
        let parser = ReminderParser::new();

        let result = parser.parse("Call the doctor #health #important").unwrap();

        assert!(result.tags.contains(&"health".to_string()));
        assert!(result.tags.contains(&"important".to_string()));
    }

    #[test]
    fn test_parse_relative_time() {
        let parser = ReminderParser::new();

        let in_hours = parser.parse("Meeting in 2 hours").unwrap();
        match in_hours.trigger {
            ReminderTrigger::Time { at_ms, .. } => {
                assert!(at_ms.is_some());
            }
            _ => panic!("Expected Time trigger"),
        }
    }
}
