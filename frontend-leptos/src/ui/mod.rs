//! UI module - Admin Web UI for Tinyrobot
//!
//! This is a port of OpenClaw UI with additional features:
//! - Full gateway WebSocket client
//! - All OpenClaw views (chat, config, channels, cron, etc.)
//! - Tinyrobot canvas workspace with draggable agent tiles

use leptos::prelude::*;
use leptos_meta::{provide_meta_context, Meta, Title, Link};

pub mod components;
pub mod pages;
pub mod state;
pub mod api;
pub mod types;
// pub mod main;  // Disabled for now

// Re-export commonly used items
pub use state::{use_app_state, AppState, AppStateProvider};

// Re-export for convenience
pub use crate::ui::state::Notifications;
pub use leptos_router::components::{Router, Routes, Route};
pub use leptos_router::path;

use crate::ui::pages::{
    DashboardPage, PluginsPage, ChannelsPage, ConfigPage,
    AuditPage, ResourcesPage, CredentialsPage, SettingsPage,
    SessionsPage, SkillsPage, NodesPage, AgentsPage,
    MetricsPage, StatusPage, DebugPage, LogsPage,
};

// UI entry point
#[component]
pub fn TinyrobotUi() -> impl IntoView {
    provide_meta_context();

    view! {
        <Title text="Tinyrobot Admin" />
        <Meta charset="utf-8" />
        <Meta name="viewport" content="width=device-width, initial-scale=1" />

        <AppStateProvider>
            <Notifications />
            <Router>
                <Routes fallback=|| view! { <div class="not-found">"Page not found"</div> }>
                    <Route path=path!("/") view=DashboardPage />
                    <Route path=path!("/plugins") view=PluginsPage />
                    <Route path=path!("/channels") view=ChannelsPage />
                    <Route path=path!("/config") view=ConfigPage />
                    <Route path=path!("/audit") view=AuditPage />
                    <Route path=path!("/resources") view=ResourcesPage />
                    <Route path=path!("/credentials") view=CredentialsPage />
                    <Route path=path!("/settings") view=SettingsPage />
                    <Route path=path!("/sessions") view=SessionsPage />
                    <Route path=path!("/skills") view=SkillsPage />
                    <Route path=path!("/nodes") view=NodesPage />
                    <Route path=path!("/agents") view=AgentsPage />
                    <Route path=path!("/metrics") view=MetricsPage />
                    <Route path=path!("/status") view=StatusPage />
                    <Route path=path!("/debug") view=DebugPage />
                    <Route path=path!("/logs") view=LogsPage />
                </Routes>
            </Router>
        </AppStateProvider>
    }
}
