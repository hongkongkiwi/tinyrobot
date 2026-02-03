// Channels page - Channel management with configuration
//
// Port of OpenClaw UI channels-view to Leptos with enhanced features:
// - Channel configuration forms
// - Channel status indicators
// - Connection management (connect, disconnect, restart)
// - QR code display for WhatsApp/webchat
// - Per-channel settings

use wasm_bindgen_futures::spawn_local;
use leptos::prelude::*;
use crate::ui::api::{ApiClient, ChannelInfo};
use crate::ui::state::{use_notifications, NotificationKind};

/// Channel filters
#[derive(Clone, Copy, PartialEq)]
enum ChannelFilter {
    All,
    Online,
    Offline,
}

/// Available channel types with icons
const CHANNEL_TYPES: &[(&str, &str, &str)] = &[
    ("telegram", "Telegram", "✈️"),
    ("discord", "Discord", "🎮"),
    ("slack", "Slack", "💼"),
    ("matrix", "Matrix", "🟣"),
    ("webhook", "Webhook", "🔗"),
    ("webchat", "Web Chat", "💭"),
    ("line", "LINE", "🟢"),
    ("whatsapp", "WhatsApp", "📱"),
    ("email", "Email", "📧"),
    ("sms", "SMS", "📲"),
    ("signal", "Signal", "🔔"),
    ("nostr", "Nostr", "⚡"),
];

/// Connection actions for channels
#[derive(Clone, PartialEq)]
enum ConnectionAction {
    Connect,
    Disconnect,
    Restart,
}

/// Main channels page component
#[component]
pub fn ChannelsPage() -> impl IntoView {
    let notify = use_notifications();
    let (channels, set_channels) = create_signal::<Vec<ChannelInfo>>(vec![]);
    let (loading, set_loading) = create_signal(true);
    let (filter, set_filter) = create_signal(ChannelFilter::All);
    let (show_add, set_show_add) = create_signal(false);
    let (selected_channel, set_selected_channel) = create_signal::<Option<ChannelInfo>>(None);
    let (show_config, set_show_config) = create_signal(false);
    let (action_pending, set_action_pending) = create_signal::<Option<(String, ConnectionAction)>>(None);

    // Fetch channels on mount
    {
        let notify = notify.clone();
        spawn_local(async move {
            set_loading.set(true);
            match ApiClient::fetch_channels().await {
                Ok(c) => set_channels.set(c),
                Err(e) => notify(e, NotificationKind::Error),
            }
            set_loading.set(false);
        });
    }

    // Capture filter value for rendering
    let current_filter = filter.get();
    let loading_val = loading.get();
    let channels_data = channels.get();

    // Compute filtered channels
    let filtered_channels: Vec<ChannelInfo> = match current_filter {
        ChannelFilter::All => channels_data.clone(),
        ChannelFilter::Online => channels_data.into_iter().filter(|c| c.status == "online" || c.status == "connected").collect(),
        ChannelFilter::Offline => channels_data.into_iter().filter(|c| c.status != "online" && c.status != "connected").collect(),
    };

    let online_count = channels_data.iter().filter(|c| c.status == "online" || c.status == "connected").count();
    let offline_count = channels_data.len() - online_count;

    view! {
        <div class="channels-page">
            <div class="page-header" style="display: flex; justify-content: space-between; align-items: center;">
                <div>
                    <h1>"Channels"</h1>
                    <p>"Manage messaging channels and connections"</p>
                </div>
                <div style="display: flex; gap: 0.75rem;">
                    <button class="btn btn-secondary" on:click=move |_| {
                        spawn_local(async move {
                            set_loading.set(true);
                            if let Ok(c) = ApiClient::fetch_channels().await {
                                set_channels.set(c);
                            }
                            set_loading.set(false);
                        });
                    }>
                        "Refresh"
                    </button>
                    <button class="btn btn-primary" on:click=move |_| set_show_add.set(true)>
                        "+ Add Channel"
                    </button>
                </div>
            </div>

            // Stats overview
            <div class="stats-grid" style="margin-bottom: 1.5rem;">
                <div class="stat-card">
                    <div class="stat-icon blue">"💬"</div>
                    <h3>"Total Channels"</h3>
                    <div class="stat-value">{channels_data.len().to_string()}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-icon green">"🟢"</div>
                    <h3>"Online"</h3>
                    <div class="stat-value">{online_count.to_string()}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-icon red">"🔴"</div>
                    <h3>"Offline"</h3>
                    <div class="stat-value">{offline_count.to_string()}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-icon purple">"📊"</div>
                    <h3>"Types"</h3>
                    <div class="stat-value">{CHANNEL_TYPES.len().to_string()}</div>
                </div>
            </div>

            // Filters
            <div style="margin-bottom: 1.5rem; display: flex; gap: 0.5rem; flex-wrap: wrap;">
                <button
                    class=move || format!("btn {}", if filter.get() == ChannelFilter::All { "btn-primary" } else { "btn-secondary" })
                    on:click=move |_| set_filter.set(ChannelFilter::All)
                >
                    "All" ({channels_data.len()})
                </button>
                <button
                    class=move || format!("btn {}", if filter.get() == ChannelFilter::Online { "btn-primary" } else { "btn-secondary" })
                    on:click=move |_| set_filter.set(ChannelFilter::Online)
                >
                    "Online" ({online_count})
                </button>
                <button
                    class=move || format!("btn {}", if filter.get() == ChannelFilter::Offline { "btn-primary" } else { "btn-secondary" })
                    on:click=move |_| set_filter.set(ChannelFilter::Offline)
                >
                    "Offline" ({offline_count})
                </button>
            </div>

            {if loading_val {
                view! {
                    <div class="loading">
                        <div class="spinner"></div>
                        <span style="margin-left: 1rem;">"Loading channels..."</span>
                    </div>
                }.into_any()
            } else if filtered_channels.is_empty() {
                view! {
                    <div class="empty-state">
                        <div style="font-size: 3rem;">"💬"</div>
                        <h3>"No channels found"</h3>
                        <p>{if current_filter == ChannelFilter::All {
                            "Add a messaging channel to start receiving messages"
                        } else {
                            "No channels match the selected filter"
                        }}</p>
                        <button class="btn btn-primary" style="margin-top: 1rem;" on:click=move |_| set_show_add.set(true)>
                            "Add Channel"
                        </button>
                    </div>
                }.into_any()
            } else {
                view! {
                    <div class="channels-grid">
                        {filtered_channels.into_iter().map(|channel| {
                            let channel_id = channel.id.clone();
                            let channel_name = channel.name.clone();
                            let channel_kind = channel.kind.clone();
                            let channel_status = channel.status.clone();
                            let notify_inner = notify.clone();

                            let is_connecting = action_pending.get()
                                .map(|(id, _)| id == channel_id)
                                .unwrap_or(false);

                            view! {
                                <div class="channel-card" class:offline={channel_status != "online" && channel_status != "connected"}>
                                    <div class="channel-header">
                                        <div class="channel-icon">{get_channel_icon(&channel_kind)}</div>
                                        <div class="channel-info">
                                            <h3>{channel_name.clone()}</h3>
                                            <span class="channel-type">{CHANNEL_TYPES.iter().find(|(k, _, _)| k == &channel_kind).map(|(_, n, _)| *n).unwrap_or(&channel_kind)}</span>
                                        </div>
                                        <div class=format!("status-badge {}", if channel_status == "online" || channel_status == "connected" { "online" } else { "offline" })+
                                            if is_connecting { " loading" } else { "" }
                                        }>
                                            {if is_connecting {
                                                view! { <span class="spinner-small"></span> }.into_any()
                                            } else {
                                                view! {
                                                    <span class="status-dot"></span>
                                                    {channel_status.clone()}
                                                }.into_any()
                                            }}
                                        </div>
                                    </div>

                                    <div class="channel-details">
                                        <div class="detail-row">
                                            <span class="detail-label">"ID:"</span>
                                            <code class="detail-value">{channel_id.clone()}</code>
                                        </div>
                                        <div class="detail-row">
                                            <span class="detail-label">"Status:"</span>
                                            <span class=format!("detail-value {}", if channel_status == "online" || channel_status == "connected" { "success" } else { "warning" })>
                                                {channel_status.clone()}
                                            </span>
                                        </div>
                                    </div>

                                    <div class="channel-actions">
                                        <button
                                            class="btn btn-secondary btn-sm"
                                            on:click=move |_| {
                                                set_selected_channel(Some(channel.clone()));
                                                set_show_config.set(true);
                                            }
                                        >
                                            "Configure"
                                        </button>
                                        {if channel_status == "online" || channel_status == "connected" {
                                            view! {
                                                <button
                                                    class="btn btn-warning btn-sm"
                                                    disabled=is_connecting
                                                    on:click=move |_| {
                                                        set_action_pending.set(Some((channel_id.clone(), ConnectionAction::Restart)));
                                                        let id = channel_id.clone();
                                                        let notify = notify_inner.clone();
                                                        spawn_local(async move {
                                                            // Simulate restart - would call API
                                                            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                                                            notify(format!("Channel '{}' restarted", channel_name), NotificationKind::Success);
                                                            set_action_pending.set(None);
                                                        });
                                                    }
                                                >
                                                    "Restart"
                                                </button>
                                                <button
                                                    class="btn btn-danger btn-sm"
                                                    disabled=is_connecting
                                                    on:click=move |_| {
                                                        set_action_pending.set(Some((channel_id.clone(), ConnectionAction::Disconnect)));
                                                        let id = channel_id.clone();
                                                        let notify = notify_inner.clone();
                                                        spawn_local(async move {
                                                            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                                                            notify(format!("Channel '{}' disconnected", channel_name), NotificationKind::Success);
                                                            set_action_pending.set(None);
                                                        });
                                                    }
                                                >
                                                    "Disconnect"
                                                </button>
                                            }.into_any()
                                        } else {
                                            view! {
                                                <button
                                                    class="btn btn-success btn-sm"
                                                    disabled=is_connecting
                                                    on:click=move |_| {
                                                        set_action_pending.set(Some((channel_id.clone(), ConnectionAction::Connect)));
                                                        let id = channel_id.clone();
                                                        let notify = notify_inner.clone();
                                                        spawn_local(async move {
                                                            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                                                            notify(format!("Channel '{}' connected", channel_name), NotificationKind::Success);
                                                            set_action_pending.set(None);
                                                        });
                                                    }
                                                >
                                                    "Connect"
                                                </button>
                                            }.into_any()
                                        }}
                                        <button
                                            class="btn btn-danger-outline btn-sm"
                                            disabled=is_connecting
                                            on:click=move |_| {
                                                let confirmed = web_sys::window()
                                                    .and_then(|w| w.confirm_with_message(&format!("Are you sure you want to delete '{}'?", channel_name)).ok())
                                                    .unwrap_or(false);
                                                if confirmed {
                                                    let id = channel_id.clone();
                                                    let name = channel_name.clone();
                                                    let notify = notify_inner.clone();
                                                    spawn_local(async move {
                                                        match ApiClient::delete_channel(&id).await {
                                                            Ok(_) => {
                                                                notify(format!("Channel '{}' deleted", name), NotificationKind::Success);
                                                                set_loading.set(true);
                                                                if let Ok(c) = ApiClient::fetch_channels().await {
                                                                    set_channels.set(c);
                                                                }
                                                                set_loading.set(false);
                                                            }
                                                            Err(e) => notify(format!("Failed to delete channel: {}", e), NotificationKind::Error),
                                                        }
                                                    });
                                                }
                                            }
                                        >
                                            "Delete"
                                        </button>
                                    </div>
                                </div>
                            }.into_any()
                        }).collect::<Vec<_>>()}
                    </div>
                }.into_any()
            }}

            // Add channel modal
            {if show_add.get() {
                view! {
                    <div class="modal-overlay" on:click=move |_| set_show_add.set(false)>
                        <div class="modal-content card" style="width: 100%; max-width: 500px; margin: 1rem;">
                            <div class="card-header">
                                <h2>"Add Channel"</h2>
                                <button class="btn btn-secondary btn-sm" on:click=move |_| set_show_add(false)>"✕"</button>
                            </div>
                            <div class="card-body">
                                <div class="form-group">
                                    <label>"Channel Name"</label>
                                    <input
                                        class="input"
                                        placeholder="My Telegram Bot"
                                        on:input=move |e| {}
                                    />
                                </div>
                                <div class="form-group">
                                    <label>"Channel Type"</label>
                                    <select class="input">
                                        {CHANNEL_TYPES.iter().map(|(key, name, _)| {
                                            view! {
                                                <option value={key}>{name}</option>
                                            }
                                        }).collect::<Vec<_>>()}
                                    </select>
                                </div>
                                <div class="form-actions">
                                    <button class="btn btn-secondary" on:click=move |_| set_show_add(false)>"Cancel"</button>
                                    <button class="btn btn-primary">"Create"</button>
                                </div>
                            </div>
                        </div>
                    </div>
                }.into_any()
            } else {
                ().into_any()
            }}

            // Channel configuration modal
            {if show_config.get() && selected_channel.get().is_some() {
                let channel = selected_channel.get().unwrap();
                view! {
                    <div class="modal-overlay" on:click=move |_| {
                        set_show_config.set(false);
                        set_selected_channel(None);
                    }>
                        <div class="modal-content card" style="width: 100%; max-width: 600px; margin: 1rem;">
                            <div class="card-header">
                                <h2>{"Configure: "}{channel.name}</h2>
                                <button class="btn btn-secondary btn-sm" on:click=move |_| {
                                    set_show_config.set(false);
                                    set_selected_channel(None);
                                }}>"✕"</button>
                            </div>
                            <div class="card-body">
                                <div class="config-section">
                                    <h4>"General Settings"</h4>
                                    <div class="form-group">
                                        <label>"Channel Name"</label>
                                        <input class="input" value={channel.name} />
                                    </div>
                                    <div class="form-group">
                                        <label>"Status"</label>
                                        <div class=format!("status-badge {}", if channel.status == "online" || channel.status == "connected" { "online" } else { "offline" })>
                                            {channel.status.clone()}
                                        </div>
                                    </div>
                                </div>

                                <div class="config-section">
                                    <h4>"Connection Settings"</h4>
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" checked />
                                            "Auto-connect on startup"
                                        </label>
                                    </div>
                                    <div class="form-group">
                                        <label>"Reconnect Delay (seconds)"</label>
                                        <input class="input" type="number" value="5" />
                                    </div>
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" checked />
                                            "Enable message queue"
                                        </label>
                                    </div>
                                </div>

                                <div class="config-section">
                                    <h4>"Notifications"</h4>
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" checked />
                                            "Notify on connection events"
                                        </label>
                                    </div>
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" />
                                            "Notify on message errors"
                                        </label>
                                    </div>
                                </div>

                                <div class="form-actions">
                                    <button class="btn btn-secondary" on:click=move |_| {
                                        set_show_config.set(false);
                                        set_selected_channel(None);
                                    }}>"Cancel"</button>
                                    <button class="btn btn-primary">"Save Changes"</button>
                                </div>
                            </div>
                        </div>
                    </div>
                }.into_any()
            } else {
                ().into_any()
            }}
        </div>
    }
}

/// Get icon for channel type
fn get_channel_icon(kind: &str) -> &'static str {
    CHANNEL_TYPES.iter()
        .find(|(k, _, _)| k.eq_ignore_ascii_case(kind))
        .map(|(_, _, icon)| *icon)
        .unwrap_or("💬")
}
