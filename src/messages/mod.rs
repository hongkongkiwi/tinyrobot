//! Message pipeline module

pub mod delivery;
pub mod outbound;
pub mod quiet_hours;

// Re-export quiet hours types for convenience
pub use quiet_hours::{
    create_quiet_hours_service, DayOfWeek, MessagePriority, QuietHoursCheckResult,
    QuietHoursPreferences, QuietHoursService, QuietHoursWindow,
};
