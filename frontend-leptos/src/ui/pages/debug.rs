//! Debug Page - System debug information
//!
//! Port of OpenClaw's debug-view to Leptos

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use crate::ui::state::use_app_state;
use crate::ui::types::{HealthSnapshot, StatusSummary};

#[component]
pub fn DebugPage() -> impl IntoView {
    let app_state = use_app_state();

    // Use simple signals instead of use_resource
    let (health, set_health) = create_signal::<Option<HealthSnapshot>>(None);
    let (status, set_status) = create_signal::<Option<StatusSummary>>(None);
    let (is_loading, set_is_loading) = create_signal(true);

    // Fetch data on mount
    spawn_local(async move {
        set_is_loading.set(true);
        match app_state.api.health().await {
            Ok(h) => set_health.set(Some(h)),
            Err(_) => {}
        }
        match app_state.api.status().await {
            Ok(s) => set_status.set(Some(s)),
            Err(_) => {}
        }
        set_is_loading.set(false);
    });

    let (active_tab, set_active_tab) = create_signal("health".to_string());

    let health_data = move || health.get();
    let status_data = move || status.get();
    let loading = move || is_loading.get();

    view! {
        <div class="debug-page">
            <div class="page-header">
                <h2>"Debug"</h2>
            </div>

            <div class="debug-tabs">
                <button
                    class:active=active_tab.get() == "health"
                    on:click=move |_| set_active_tab.set("health".to_string())
                >
                    "Health"
                </button>
                <button
                    class:active=active_tab.get() == "status"
                    on:click=move |_| set_active_tab.set("status".to_string())
                >
                    "Status"
                </button>
                <button
                    class:active=active_tab.get() == "info"
                    on:click=move |_| set_active_tab.set("info".to_string())
                >
                    "Info"
                </button>
            </div>

            {move || if loading() {
                view! { <div class="loading">"Loading..."</div> }.into_any()
            } else {
                view! {
                    <div class="debug-content">
                        {match active_tab.get().as_str() {
                            "health" => view! {
                                <div class="health-info">
                                    <div class="health-status" class:healthy=health_data().map(|h| h.healthy).unwrap_or(false)>
                                        <span class="status-icon">
                                            {if health_data().map(|h| h.healthy).unwrap_or(false) {
                                                view! { <span>"✓"</span> }.into_view()
                                            } else {
                                                view! { <span>"✗"</span> }.into_view()
                                            }}
                                        </span>
                                        <span class="status-text">
                                            {if health_data().map(|h| h.healthy).unwrap_or(false) {
                                                view! { <span>"Healthy"</span> }.into_view()
                                            } else {
                                                view! { <span>"Unhealthy"</span> }.into_view()
                                            }}
                                        </span>
                                    </div>
                                    {health_data().map(|h| view! {
                                        <div class="health-details">
                                            <div class="detail-row">
                                                <span class="label">"Version:"</span>
                                                <span class="value">{h.version}</span>
                                            </div>
                                            <div class="detail-row">
                                                <span class="label">"Uptime:"</span>
                                                <span class="value">{h.uptime_secs}{"s"}</span>
                                            </div>
                                            <div class="detail-row">
                                                <span class="label">"CPU Usage:"</span>
                                                <span class="value">{format!("{:.1}%", h.cpu_usage)}</span>
                                            </div>
                                            <div class="detail-row">
                                                <span class="label">"Memory:"</span>
                                                <span class="value">{format!("{:.1} MB", h.memory_usage_bytes as f64 / 1024.0 / 1024.0)}</span>
                                            </div>
                                            <div class="detail-row">
                                                <span class="label">"Goroutines:"</span>
                                                <span class="value">{h.num_goroutines}</span>
                                            </div>
                                            <div class="detail-row">
                                                <span class="label">"Webhooks:"</span>
                                                <span class="value">{h.num_webhooks}</span>
                                            </div>
                                        </div>
                                    }.into_any()).unwrap_or_else(|| view! { <div class="error">"No health data"</div> }.into_any())}
                                </div>
                            }.into_any(),
                            "status" => view! {
                                <div class="status-info">
                                    {status_data().map(|s| view! {
                                        <div class="status-grid">
                                            <div class="status-card">
                                                <span class="card-value">{s.num_cpus}</span>
                                                <span class="card-label">"CPUs"</span>
                                            </div>
                                            <div class="status-card">
                                                <span class="card-value">{format!("{:.1}%", s.cpu_usage)}</span>
                                                <span class="card-label">"CPU"</span>
                                            </div>
                                            <div class="status-card">
                                                <span class="card-value">{format!("{:.1} MB", s.memory_usage_bytes as f64 / 1024.0 / 1024.0)}</span>
                                                <span class="card-label">"Memory"</span>
                                            </div>
                                            <div class="status-card">
                                                <span class="card-value">{format!("{:.1} MB", s.disk_usage_bytes as f64 / 1024.0 / 1024.0)}</span>
                                                <span class="card-label">"Disk"</span>
                                            </div>
                                            <div class="status-card">
                                                <span class="card-value">{s.num_goroutines}</span>
                                                <span class="card-label">"Goroutines"</span>
                                            </div>
                                            <div class="status-card">
                                                <span class="card-value">{s.num_webhooks}</span>
                                                <span class="card-label">"Webhooks"</span>
                                            </div>
                                            <div class="status-card">
                                                <span class="card-value">{s.num_agents}</span>
                                                <span class="card-label">"Agents"</span>
                                            </div>
                                            <div class="status-card">
                                                <span class="card-value">{s.num_channels}</span>
                                                <span class="card-label">"Channels"</span>
                                            </div>
                                            <div class="status-card">
                                                <span class="card-value">{s.num_sessions}</span>
                                                <span class="card-label">"Sessions"</span>
                                            </div>
                                        </div>
                                    }.into_any()).unwrap_or_else(|| view! { <div class="error">"No status data"</div> }.into_any())
                                    }
                                </div>
                            }.into_any(),
                            "info" => view! {
                                <div class="system-info">
                                    <h3>"System Information"</h3>
                                    <p>"Detailed system information will be displayed here."</p>
                                    <ul>
                                        <li>"OS: " {std::env::consts::OS}</li>
                                        <li>"Architecture: " {std::env::consts::ARCH}</li>
                                    </ul>
                                </div>
                            }.into_any(),
                            _ => view! {}.into_any(),
                        }}
                    </div>
                }.into_any()
            }}
        </div>
    }
}
