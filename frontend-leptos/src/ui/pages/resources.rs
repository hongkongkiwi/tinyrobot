// Resources page - System resources monitoring

use leptos::prelude::*;
use futures_util::future::join_all;
use crate::ui::api::{ApiClient, Metrics, ResourceInfo};
use crate::ui::state::{use_notifications, NotificationKind};

/// Main resources page component
#[component]
pub fn ResourcesPage() -> impl IntoView {
    let notify = use_notifications();
    let (resources, set_resources) = create_signal::<Vec<ResourceInfo>>(vec![]);
    let (metrics, set_metrics) = create_signal::<Option<Metrics>>(None);
    let (loading, set_loading) = create_signal(true);

    // Fetch resources on mount
    let load_resources = {
        let notify = notify.clone();
        let set_resources = set_resources.clone();
        let set_metrics = set_metrics.clone();
        move || {
            async move {
                set_loading.set(true);
                let _ = match ApiClient::fetch_resources().await {
                    Ok(r) => set_resources.set(r),
                    Err(e) => {
                        notify(format!("Failed to load resources: {}", e), NotificationKind::Error);
                    }
                };
                let _ = match ApiClient::fetch_metrics().await {
                    Ok(m) => set_metrics.set(Some(m)),
                    Err(_) => {
                        // Metrics might not be available
                    }
                };
                set_loading.set(false);
            }
        }
    };

    view! {
        <div class="resources-page">
            <div class="page-header">
                <h1>"Resources"</h1>
                <p>"Monitor system performance and resource usage"</p>
            </div>

            {move || if loading.get() {
                view! {
                    <div class="loading">
                        <div class="spinner"></div>
                        <span style="margin-left: 1rem;">"Loading resources..."</span>
                    </div>
                }.into_any()
            } else {
                view! {
                    // Metrics cards
                    <div class="stats-grid">
                        <div class="stat-card">
                            <div class="stat-icon blue">"🧠"</div>
                            <h3>"Memory"</h3>
                            <div class="stat-value">
                                {format_bytes(metrics.with(|m| m.as_ref().map(|m| m.memory_usage_bytes).unwrap_or(0)))}
                            </div>
                            <div class="stat-change positive">
                                "Limit: " {format_bytes(metrics.with(|m| m.as_ref().map(|m| m.memory_limit_bytes).unwrap_or(0)))}
                            </div>
                        </div>
                        <div class="stat-card">
                            <div class="stat-icon orange">"📊"</div>
                            <h3>"CPU"</h3>
                            <div class="stat-value">
                                {format!("{:.1}%", metrics.with(|m| m.as_ref().map(|m| m.cpu_percent).unwrap_or(0.0)))}
                            </div>
                        </div>
                        <div class="stat-card">
                            <div class="stat-icon green">"🌐"</div>
                            <h3>"Network"</h3>
                            <div class="stat-value">
                                {format_speed(metrics.with(|m| m.as_ref().map(|m| m.network_bytes_per_sec).unwrap_or(0)))}
                            </div>
                        </div>
                        <div class="stat-card">
                            <div class="stat-icon purple">"🔌"</div>
                            <h3>"Connections"</h3>
                            <div class="stat-value">
                                {metrics.with(|m| m.as_ref().map(|m| m.active_connections.to_string()).unwrap_or_else(|| "0".to_string()))}
                            </div>
                        </div>
                    </div>

                    // Resources table
                    <div class="card" style="margin-top: 2rem;">
                        <div class="card-header">
                            <h2>"Resources"</h2>
                        </div>
                        <table class="table">
                            <thead>
                                <tr>
                                    <th>"Resource"</th>
                                    <th>"Type"</th>
                                    <th>"Status"</th>
                                    <th>"Details"</th>
                                </tr>
                            </thead>
                            <tbody>
                                {move || if resources.get().is_empty() {
                                    view! {
                                        <tr>
                                            <td colspan="4">
                                                <div class="empty-state">
                                                    <div style="font-size: 3rem;">"📈"</div>
                                                    <h3>"No resources"</h3>
                                                    <p>"System resources will appear here"</p>
                                                </div>
                                            </td>
                                        </tr>
                                    }.into_any()
                                } else {
                                    resources.with(|r| r.iter().map(|resource| {
                                        view! {
                                            <tr>
                                                <td>
                                                    <div style="font-weight: 600; color: #fff;">{resource.name.clone()}</div>
                                                    <div style="font-size: 0.75rem; color: #6b7280;">{resource.id.clone()}</div>
                                                </td>
                                                <td>
                                                    <span class="status-badge" style="background: rgba(168, 85, 247, 0.15); color: #a855f7;">
                                                        {resource.kind.clone()}
                                                    </span>
                                                </td>
                                                <td>
                                                    <span class=format!("status-badge {}", if resource.status == "running" || resource.status == "ok" { "online" } else { "offline" })>
                                                        <span class="status-dot"></span>
                                                        {resource.status.clone()}
                                                    </span>
                                                </td>
                                                <td style="color: #9ca3af;">
                                                    {format!("CPU: {:.1}% | Memory: {}", resource.metrics.cpu_percent, format_bytes(resource.metrics.memory_usage_bytes))}
                                                </td>
                                            </tr>
                                        }.into_any()
                                    }).collect::<Vec<_>>()).into_any()
                                }}
                            </tbody>
                        </table>
                    </div>
                }.into_any()
            }}
        </div>
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".to_string();
    }

    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit_idx = 0;

    while size >= 1024.0 && unit_idx < units.len() - 1 {
        size /= 1024.0;
        unit_idx += 1;
    }

    format!("{:.1} {}", size, units[unit_idx])
}

fn format_speed(bytes_per_sec: u64) -> String {
    format!("{}/s", format_bytes(bytes_per_sec))
}
