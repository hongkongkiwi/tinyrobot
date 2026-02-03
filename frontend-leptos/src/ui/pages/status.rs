//! Status Page - System health overview and resource monitoring
//!
//! Provides a comprehensive view of the gateway's current state:
//! - System health indicators
//! - Connected channels status
//! - Resource usage (CPU, memory, disk, network)
//! - Gateway version and uptime

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

/// Resource info
#[derive(Clone, Debug)]
struct ResourceInfo {
    name: String,
    used: f64,
    total: f64,
    unit: String,
    percentage: f64,
}

/// Connected channel status
#[derive(Clone, Debug)]
struct ConnectedChannel {
    name: String,
    kind: String,
    status: String,
    messages_last_hour: i32,
}

/// Main status page component
#[component]
pub fn StatusPage() -> impl IntoView {
    let (loading, set_loading) = create_signal(true);
    let (gateway_version, set_gateway_version) = create_signal("v1.0.0".to_string());
    let (uptime, set_uptime) = create_signal("3d 12h 45m".to_string());
    let (start_time, set_start_time) = create_signal(String::new());
    let (healthy, set_healthy) = create_signal(true);
    let (cpu_usage, set_cpu_usage) = create_signal(0.0);
    let (memory_usage, set_memory_usage) = create_signal(0.0);
    let (disk_usage, set_disk_usage) = create_signal(0.0);
    let (connected_channels, set_connected_channels) = create_signal::<Vec<ConnectedChannel>>(Vec::new());
    let (active_sessions, set_active_sessions) = create_signal(0);
    let (total_messages, set_total_messages) = create_signal(0);
    let (goroutines, set_goroutines) = create_signal(0);
    let (webhooks, set_webhooks) = create_signal(0);

    // Fetch status on mount and set up polling
    let fetch_status = move || {
        spawn_local(async move {
            set_loading.set(true);

            // Generate mock status data
            set_gateway_version.set("v1.2.0".to_string());
            set_uptime.set("5d 8h 23m".to_string());
            set_start_time.set(chrono::Utc::now().checked_sub_signed(chrono::Duration::days(5)).unwrap().to_rfc3339());
            set_healthy.set(true);
            set_cpu_usage.set(35.5 + rand::random::<f64>() * 10.0);
            set_memory_usage.set(512.0 + rand::random::<f64>() * 128.0);
            set_disk_usage.set(45.2);
            set_active_sessions.set(42);
            set_total_messages.set(15847);
            set_goroutines.set(156);
            set_webhooks.set(3);

            set_connected_channels.set(vec![
                ConnectedChannel {
                    name: "main-telegram".to_string(),
                    kind: "Telegram".to_string(),
                    status: "connected".to_string(),
                    messages_last_hour: 127,
                },
                ConnectedChannel {
                    name: "discord-support".to_string(),
                    kind: "Discord".to_string(),
                    status: "connected".to_string(),
                    messages_last_hour: 89,
                },
                ConnectedChannel {
                    name: "whatsapp-business".to_string(),
                    kind: "WhatsApp".to_string(),
                    status: "connected".to_string(),
                    messages_last_hour: 45,
                },
                ConnectedChannel {
                    name: "webchat".to_string(),
                    kind: "Web Chat".to_string(),
                    status: "connected".to_string(),
                    messages_last_hour: 234,
                },
            ]);

            set_loading.set(false);
        });
    };

    // Initial fetch
    spawn_local(async move {
        fetch_status();
    });

    let loading_val = loading.get();
    let healthy_val = healthy.get();
    let cpu_val = cpu_usage.get();
    let mem_val = memory_usage.get();
    let disk_val = disk_usage.get();

    // Calculate resource percentages
    let cpu_percent = (cpu_val / 100.0) * 100.0;
    let mem_percent = (mem_val / 1024.0) * 100.0;

    view! {
        <div class="status-page">
            <div class="page-header" style="display: flex; justify-content: space-between; align-items: center;">
                <div>
                    <h1>"Status"</h1>
                    <p>"System health and resource overview"</p>
                </div>
                <div style="display: flex; gap: 0.75rem;">
                    <button class="btn btn-secondary" on:click=move |_| fetch_status()>
                        "Refresh"
                    </button>
                    <button class="btn btn-primary" on:click=move |_| {
                        // View logs
                    }>
                        "View Logs"
                    </button>
                </div>
            </div>

            // Health overview
            <div class="health-overview" style="margin-bottom: 1.5rem;">
                <div class=format!("health-card {}", if healthy_val { "healthy" } else { "unhealthy" })>
                    <div class="health-icon">
                        {if healthy_val {
                            view! { <span>"✓"</span> }.into_any()
                        } else {
                            view! { <span>"✕"</span> }.into_any()
                        }}
                    </div>
                    <div class="health-info">
                        <h2>{if healthy_val { "System Healthy" } else { "System Issues Detected" }}</h2>
                        <p>{if healthy_val {
                            "All systems are operating normally"
                        } else {
                            "Some systems require attention"
                        }}</p>
                    </div>
                </div>
            </div>

            // Gateway info
            <div class="card" style="margin-bottom: 1.5rem;">
                <div class="card-header">
                    <h3>"Gateway Information"</h3>
                </div>
                <div class="card-body">
                    <div class="info-grid">
                        <div class="info-item">
                            <span class="info-label">"Version"</span>
                            <span class="info-value">{gateway_version.get()}</span>
                        </div>
                        <div class="info-item">
                            <span class="info-label">"Uptime"</span>
                            <span class="info-value">{uptime.get()}</span>
                        </div>
                        <div class="info-item">
                            <span class="info-label">"Started"</span>
                            <span class="info-value">{start_time.get()}</span>
                        </div>
                        <div class="info-item">
                            <span class="info-label">"Active Sessions"</span>
                            <span class="info-value">{active_sessions.get().to_string()}</span>
                        </div>
                        <div class="info-item">
                            <span class="info-label">"Total Messages"</span>
                            <span class="info-value">{total_messages.get().to_string()}</span>
                        </div>
                        <div class="info-item">
                            <span class="info-label">"Goroutines"</span>
                            <span class="info-value">{goroutines.get().to_string()}</span>
                        </div>
                        <div class="info-item">
                            <span class="info-label">"Webhooks"</span>
                            <span class="info-value">{webhooks.get().to_string()}</span>
                        </div>
                        <div class="info-item">
                            <span class="info-label">"Health"</span>
                            <span class=format!("status-badge {}", if healthy_val { "online" } else { "offline" })>
                                {if healthy_val { "Healthy" } else { "Unhealthy" }}
                            </span>
                        </div>
                    </div>
                </div>
            </div>

            // Resource usage
            <div class="card" style="margin-bottom: 1.5rem;">
                <div class="card-header">
                    <h3>"Resource Usage"</h3>
                </div>
                <div class="card-body">
                    <div class="resource-grid">
                        // CPU
                        <div class="resource-item">
                            <div class="resource-header">
                                <span class="resource-icon">"CPU"</span>
                                <span class="resource-value">{format!("{:.1}%", cpu_val)}</span>
                            </div>
                            <div class="progress-bar">
                                <div
                                    class="progress-fill"
                                    class:warning={cpu_percent > 70.0}
                                    class:critical={cpu_percent > 90.0}
                                    style=format!("width: {}%", cpu_percent)
                                ></div>
                            </div>
                            <div class="resource-details">
                                <span>"Cores: 8"</span>
                                <span>"Freq: 2.4GHz"</span>
                            </div>
                        </div>

                        // Memory
                        <div class="resource-item">
                            <div class="resource-header">
                                <span class="resource-icon">"Memory"</span>
                                <span class="resource-value">{format!("{:.0f} MB", mem_val)}</span>
                            </div>
                            <div class="progress-bar">
                                <div
                                    class="progress-fill"
                                    class:warning={mem_percent > 70.0}
                                    class:critical={mem_percent > 90.0}
                                    style=format!("width: {}%", mem_percent)
                                ></div>
                            </div>
                            <div class="resource-details">
                                <span>{format!("Used: {:.0f} MB", mem_val)}</span>
                                <span>"Total: 1024 MB"</span>
                            </div>
                        </div>

                        // Disk
                        <div class="resource-item">
                            <div class="resource-header">
                                <span class="resource-icon">"Disk"</span>
                                <span class="resource-value">{format!("{:.1}%", disk_val)}</span>
                            </div>
                            <div class="progress-bar">
                                <div
                                    class="progress-fill"
                                    class:warning={disk_val > 70.0}
                                    class:critical={disk_val > 90.0}
                                    style=format!("width: {}%", disk_val)
                                ></div>
                            </div>
                            <div class="resource-details">
                                <span>"Used: 45.2 GB"</span>
                                <span>"Total: 100 GB"</span>
                            </div>
                        </div>

                        // Network
                        <div class="resource-item">
                            <div class="resource-header">
                                <span class="resource-icon">"Network"</span>
                                <span class="resource-value">"Active"</span>
                            </div>
                            <div class="progress-bar">
                                <div class="progress-fill" style="width: 25%;"></div>
                            </div>
                            <div class="resource-details">
                                <span>"In: 1.2 MB/s"</span>
                                <span>"Out: 3.4 MB/s"</span>
                            </div>
                        </div>
                    </div>
                </div>
            </div>

            // Connected channels
            <div class="card" style="margin-bottom: 1.5rem;">
                <div class="card-header">
                    <h3>"Connected Channels"</h3>
                    <span class="channel-count">{connected_channels.get().len()}" channels"</span>
                </div>
                <div class="card-body">
                    {if connected_channels.get().is_empty() {
                        view! {
                            <div class="empty-state small">
                                <p>"No channels connected"</p>
                            </div>
                        }.into_any()
                    } else {
                        view! {
                            <div class="channels-status-list">
                                {connected_channels.get().into_iter().map(|channel| {
                                    view! {
                                        <div class="channel-status-item">
                                            <div class="channel-info">
                                                <span class="channel-kind">{channel.kind}</span>
                                                <span class="channel-name">{channel.name}</span>
                                            </div>
                                            <div class="channel-stats">
                                                <span class="messages-count">{channel.messages_last_hour}" msgs/hr"</span>
                                                <span class=format!("status-badge {}", if channel.status == "connected" { "online" } else { "offline" })>
                                                    {channel.status}
                                                </span>
                                            </div>
                                        </div>
                                    }.into_any()
                                }).collect::<Vec<_>>()}
                            </div>
                        }.into_any()
                    }}
                </div>
            </div>

            // Quick actions
            <div class="card">
                <div class="card-header">
                    <h3>"Quick Actions"</h3>
                </div>
                <div class="card-body">
                    <div class="quick-actions">
                        <button class="btn btn-secondary">
                            "Restart Gateway"
                        </button>
                        <button class="btn btn-secondary">
                            "Reload Config"
                        </button>
                        <button class="btn btn-secondary">
                            "Clear Cache"
                        </button>
                        <button class="btn btn-secondary">
                            "Export Diagnostics"
                        </button>
                    </div>
                </div>
            </div>
        </div>
    }
}
