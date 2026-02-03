// Pages module
// Port of OpenClaw UI pages to Leptos

use leptos::prelude::*;

// Existing pages
mod dashboard;
mod plugins;
mod channels;
mod config;
mod audit;
mod resources;
mod credentials;
mod settings;

// New pages from OpenClaw UI
mod chat;
mod cron;
mod sessions;
mod skills;
mod debug;
mod logs;
mod nodes;
mod agents;
mod instances;
mod canvas;

// New enhanced pages
mod metrics;
mod status;

// Re-exports
pub use dashboard::DashboardPage;
pub use plugins::PluginsPage;
pub use channels::ChannelsPage;
pub use config::ConfigPage;
pub use audit::AuditPage;
pub use resources::ResourcesPage;
pub use credentials::CredentialsPage;
pub use settings::SettingsPage;
pub use chat::ChatPage;
pub use cron::CronPage;
pub use sessions::SessionsPage;
pub use skills::SkillsPage;
pub use debug::DebugPage;
pub use logs::LogsPage;
pub use nodes::NodesPage;
pub use agents::AgentsPage;
pub use instances::InstancesPage;
pub use canvas::CanvasPage;
pub use metrics::MetricsPage;
pub use status::StatusPage;
