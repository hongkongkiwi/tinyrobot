// Dashboard page - System overview and quick actions

use leptos::prelude::*;
use leptos::suspense::Suspense;
use wasm_bindgen_futures::spawn_local;
use crate::ui::api::{ApiClient, SystemStatus, Metrics, ChannelInfo, PluginInfo};
use crate::ui::state::use_notifications;

/// Dashboard statistics data
#[derive(Clone, Default)]
struct DashboardStats {
    status: Option<SystemStatus>,
    metrics: Option<Metrics>,
    channels_count: usize,
    plugins_count: usize,
    channels_online: usize,
    plugins_enabled: usize,
    loading: bool,
    error: Option<String>,
}

/// Main dashboard page component
#[component]
pub fn DashboardPage() -> impl IntoView {
    let (stats, set_stats) = create_signal(DashboardStats::default());
    let notify = use_notifications();

    // Fetch data on mount
    spawn_local(async move {
        set_stats.update(|s| s.loading = true);

        // Fetch data sequentially (simpler than fixing join_all type inference)
        let status_result = ApiClient::fetch_status().await;
        let metrics_result = ApiClient::fetch_metrics().await;
        let channels_result = ApiClient::fetch_channels().await;
        let plugins_result = ApiClient::fetch_plugins().await;

        let mut new_stats = DashboardStats::default();

        match status_result {
            Ok(status) => new_stats.status = Some(status),
            Err(e) => {
                notify(format!("Failed to fetch status: {}", e), crate::ui::state::NotificationKind::Error);
            }
        }

        match metrics_result {
            Ok(metrics) => new_stats.metrics = Some(metrics),
            Err(e) => {
                notify(format!("Failed to fetch metrics: {}", e), crate::ui::state::NotificationKind::Error);
            }
        }

        match channels_result {
            Ok(channels) => {
                new_stats.channels_count = channels.len();
                new_stats.channels_online = channels.iter()
                    .filter(|c| c.status == "online" || c.status == "connected")
                    .count();
            }
            Err(e) => {
                notify(format!("Failed to fetch channels: {}", e), crate::ui::state::NotificationKind::Error);
            }
        }

        match plugins_result {
            Ok(plugins) => {
                new_stats.plugins_count = plugins.len();
                new_stats.plugins_enabled = plugins.iter()
                    .filter(|p| p.enabled)
                    .count();
            }
            Err(e) => {
                notify(format!("Failed to fetch plugins: {}", e), crate::ui::state::NotificationKind::Error);
            }
        }

        new_stats.loading = false;
        set_stats.set(new_stats);
    });

    view! {
        <div class="dashboard">
            <div class="page-header">
                <h1>"Dashboard"</h1>
                <p>"System overview and quick status"</p>
            </div>

            {move || if stats.get().loading {
                view! {
                    <div class="loading">
                        <div class="spinner"></div>
                        <span style="margin-left: 1rem;">"Loading dashboard data..."</span>
                    </div>
                }.into_any()
            } else {
                view! {
                    // Status cards
                    <div class="stats-grid">
                        <StatCard
                            icon="🟢"
                            icon_class="green"
                            label="System Status"
                            value={if stats.get().status.as_ref().map(|s| s.ok).unwrap_or(false) {
                                "Online".to_string()
                            } else {
                                "Offline".to_string()
                            }}
                            subtitle={stats.get().status.as_ref().map(|s| s.version.clone()).unwrap_or_default()}
                        />
                        <StatCard
                            icon="💬"
                            icon_class="blue"
                            label="Channels"
                            value={stats.get().channels_count.to_string()}
                            subtitle={format!("{} online", stats.get().channels_online)}
                        />
                        <StatCard
                            icon="🔌"
                            icon_class="purple"
                            label="Plugins"
                            value={stats.get().plugins_count.to_string()}
                            subtitle={format!("{} enabled", stats.get().plugins_enabled)}
                        />
                        <StatCard
                            icon="⏱️"
                            icon_class="orange"
                            label="Uptime"
                            value={format_uptime(stats.get().status.as_ref().map(|s| s.uptime_seconds).unwrap_or(0))}
                            subtitle="Since last restart".to_string()
                        />
                    </div>

                    // Quick actions
                    <div class="section">
                        <h2 class="section-title">"Quick Actions"</h2>
                        <div class="grid-3">
                            <ActionCard
                                icon="🚀"
                                title="Start Channel"
                                description="Add and configure a new messaging channel"
                                href="/channels"
                            />
                            <ActionCard
                                icon="🔧"
                                title="Manage Plugins"
                                description="Install, configure, or update plugins"
                                href="/plugins"
                            />
                            <ActionCard
                                icon="📊"
                                title="View Resources"
                                description="Monitor system performance and usage"
                                href="/resources"
                            />
                        </div>
                    </div>

                    // System info card
                    <div class="card">
                        <div class="card-header">
                            <h2>"System Information"</h2>
                        </div>
                        <div class="card-body">
                            <table class="table">
                                <tbody>
                                    <tr>
                                        <td>"Version"</td>
                                        <td>{stats.get().status.as_ref().map(|s| s.version.clone()).unwrap_or_else(|| "Unknown".to_string())}</td>
                                    </tr>
                                    <tr>
                                        <td>"Connected Channels"</td>
                                        <td>{format!("{} / {}", stats.get().channels_online, stats.get().channels_count)}</td>
                                    </tr>
                                    <tr>
                                        <td>"Active Plugins"</td>
                                        <td>{format!("{} / {}", stats.get().plugins_enabled, stats.get().plugins_count)}</td>
                                    </tr>
                                    <tr>
                                        <td>"API Endpoint"</td>
                                        <td>"/control"</td>
                                    </tr>
                                </tbody>
                            </table>
                        </div>
                    </div>
                }.into_any()
            }}
        </div>
    }
}

/// Stat card component
#[component]
fn StatCard(
    icon: &'static str,
    icon_class: &'static str,
    label: &'static str,
    value: String,
    subtitle: String,
) -> impl IntoView {
    view! {
        <div class="stat-card">
            <div class=format!("stat-icon {}", icon_class)>{icon}</div>
            <h3>{label}</h3>
            <div class="stat-value">{value}</div>
            <div class="stat-change positive">{subtitle}</div>
        </div>
    }
}

/// Action card component for quick actions
#[component]
fn ActionCard(icon: &'static str, title: &'static str, description: &'static str, href: &'static str) -> impl IntoView {
    view! {
        <a href={href} class="card" style="text-decoration: none; display: block;">
            <div class="card-body" style="text-align: center; padding: 2rem;">
                <div style="font-size: 2.5rem; margin-bottom: 1rem;">{icon}</div>
                <h3 style="color: #fff; margin-bottom: 0.5rem;">{title}</h3>
                <p style="color: #6b7280; font-size: 0.875rem;">{description}</p>
            </div>
        </a>
    }
}

/// Format uptime in human-readable format
fn format_uptime(seconds: i64) -> String {
    if seconds <= 0 {
        return "Unknown".to_string();
    }

    let days = seconds / 86400;
    let hours = (seconds % 86400) / 3600;
    let minutes = (seconds % 3600) / 60;

    match (days, hours, minutes) {
        (0, 0, 0) => "< 1 min".to_string(),
        (0, 0, m) => format!("{} min", m),
        (0, h, m) => format!("{}h {}m", h, m),
        (d, 0, 0) => format!("{} days", d),
        (d, h, 0) => format!("{}d {}h", d, h),
        (d, h, m) => format!("{}d {}h {}m", d, h, m),
    }
}
