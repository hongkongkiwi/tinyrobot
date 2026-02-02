// Channels page - Channel management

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

/// Available channel types
const CHANNEL_TYPES: &[(&str, &str)] = &[
    ("telegram", "Telegram"),
    ("discord", "Discord"),
    ("slack", "Slack"),
    ("matrix", "Matrix"),
    ("webhook", "Webhook"),
    ("webchat", "Web Chat"),
    ("line", "LINE"),
    ("whatsapp", "WhatsApp"),
    ("email", "Email"),
    ("sms", "SMS"),
];

/// Main channels page component
#[component]
pub fn ChannelsPage() -> impl IntoView {
    let notify = use_notifications();
    let (channels, set_channels) = create_signal::<Vec<ChannelInfo>>(vec![]);
    let (loading, set_loading) = create_signal(true);
    let (filter, set_filter) = create_signal(ChannelFilter::All);
    let (show_add, set_show_add) = create_signal(false);
    let (new_channel_kind, set_new_channel_kind) = create_signal("telegram".to_string());
    let (new_channel_name, set_new_channel_name) = create_signal(String::new());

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

    // Capture filter value
    let current_filter = filter.get();
    let loading_val = loading.get();

    view! {
        <div class="channels-page">
            <div class="page-header" style="display: flex; justify-content: space-between; align-items: center;">
                <div>
                    <h1>"Channels"</h1>
                    <p>"Manage messaging channels"</p>
                </div>
                <button class="btn btn-primary" on:click=move |_| set_show_add.set(true)>
                    "+" "Add Channel"
                </button>
            </div>

            // Filters
            <div style="margin-bottom: 1.5rem; display: flex; gap: 0.5rem;">
                <button
                    class=move || format!("btn {}", if filter.get() == ChannelFilter::All { "btn-primary" } else { "btn-secondary" })
                    on:click=move |_| set_filter.set(ChannelFilter::All)
                >
                    "All" ({channels.get().len()})
                </button>
                <button
                    class=move || format!("btn {}", if filter.get() == ChannelFilter::Online { "btn-primary" } else { "btn-secondary" })
                    on:click=move |_| set_filter.set(ChannelFilter::Online)
                >
                    "Online" ({channels.get().iter().filter(|c| c.status == "online" || c.status == "connected").count()})
                </button>
                <button
                    class=move || format!("btn {}", if filter.get() == ChannelFilter::Offline { "btn-primary" } else { "btn-secondary" })
                    on:click=move |_| set_filter.set(ChannelFilter::Offline)
                >
                    "Offline" ({channels.get().iter().filter(|c| c.status != "online" && c.status != "connected").count()})
                </button>
            </div>

            {if loading_val {
                view! {
                    <div class="loading">
                        <div class="spinner"></div>
                        <span style="margin-left: 1rem;">"Loading channels..."</span>
                    </div>
                }.into_any()
            } else {
                let filtered: Vec<ChannelInfo> = match current_filter {
                    ChannelFilter::All => channels.get(),
                    ChannelFilter::Online => channels.get().into_iter().filter(|c| c.status == "online" || c.status == "connected").collect(),
                    ChannelFilter::Offline => channels.get().into_iter().filter(|c| c.status != "online" && c.status != "connected").collect(),
                };
                let all_channels = channels.get();

                if filtered.is_empty() {
                    view! {
                        <div class="empty-state">
                            <div style="font-size: 3rem;">"💬"</div>
                            <h3>"No channels found"</h3>
                            <p>"Add a messaging channel to start receiving messages"</p>
                            <button class="btn btn-primary" style="margin-top: 1rem;" on:click=move |_| set_show_add.set(true)>
                                "Add Channel"
                            </button>
                        </div>
                    }.into_any()
                } else {
                    view! {
                        <div class="stats-grid">
                            <div class="stat-card">
                                <div class="stat-icon blue">"💬"</div>
                                <h3>"Total Channels"</h3>
                                <div class="stat-value">{all_channels.len().to_string()}</div>
                            </div>
                            <div class="stat-card">
                                <div class="stat-icon green">"🟢"</div>
                                <h3>"Online"</h3>
                                <div class="stat-value">{all_channels.iter().filter(|ch| ch.status == "online" || ch.status == "connected").count().to_string()}</div>
                            </div>
                            <div class="stat-card">
                                <div class="stat-icon red">"🔴"</div>
                                <h3>"Offline"</h3>
                                <div class="stat-value">{all_channels.iter().filter(|ch| ch.status != "online" && ch.status != "connected").count().to_string()}</div>
                            </div>
                        </div>

                        <div class="card">
                            <table class="table">
                                <thead>
                                    <tr>
                                        <th>"Channel"</th>
                                        <th>"Type"</th>
                                        <th>"Status"</th>
                                        <th>"Actions"</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {filtered.into_iter().map(|channel| {
                                        let channel_id = channel.id.clone();
                                        let channel_name = channel.name.clone();
                                        let notify_inner = notify.clone();
                                        view! {
                                            <tr>
                                                <td>
                                                    <div style="display: flex; align-items: center; gap: 0.75rem;">
                                                        <span style="font-size: 1.5rem;">{get_channel_icon(&channel.kind)}</span>
                                                        <div>
                                                            <div style="font-weight: 600; color: #fff;">{channel.name.clone()}</div>
                                                            <div style="font-size: 0.75rem; color: #6b7280;">{channel.id.clone()}</div>
                                                        </div>
                                                    </div>
                                                </td>
                                                <td>
                                                    <span class="status-badge" style="background: rgba(59, 130, 246, 0.15); color: #3b82f6;">
                                                        {CHANNEL_TYPES.iter().find(|(k, _)| k == &channel.kind).map(|(_, v)| *v).unwrap_or(&channel.kind)}
                                                    </span>
                                                </td>
                                                <td>
                                                    <span class=format!("status-badge {}", if channel.status == "online" || channel.status == "connected" { "online" } else { "offline" })>
                                                        <span class="status-dot"></span>
                                                        {channel.status.clone()}
                                                    </span>
                                                </td>
                                                <td>
                                                    <div style="display: flex; gap: 0.5rem;">
                                                        <button class="btn btn-secondary">
                                                            "Configure"
                                                        </button>
                                                        <button
                                                            class="btn btn-danger"
                                                            on:click=move |_| {
                                                                let id = channel_id.clone();
                                                                let name = channel_name.clone();
                                                                let notify = notify_inner.clone();
                                                                let confirmed = web_sys::window()
                                                                    .and_then(|w| w.confirm_with_message(&format!("Are you sure you want to delete '{}'?", name)).ok())
                                                                    .unwrap_or(false);
                                                                if confirmed {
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
                                                </td>
                                            </tr>
                                        }.into_any()
                                    }).collect::<Vec<_>>()}
                                </tbody>
                            </table>
                        </div>
                    }.into_any()
                }
            }}

            // Add channel modal
            {if show_add.get() {
                view! {
                    <div style="position: fixed; inset: 0; background: rgba(0,0,0,0.7); display: flex; align-items: center; justify-content: center; z-index: 1000;" on:click=move |_| set_show_add.set(false)>
                        <div class="card" style="width: 100%; max-width: 500px; margin: 1rem;">
                            <div class="card-header">
                                <h2>"Add Channel"</h2>
                                <button class="btn btn-secondary" style="padding: 0.5rem 0.75rem;" on:click=move |_| set_show_add.set(false)>"✕"</button>
                            </div>
                            <div class="card-body">
                                <div class="form-group">
                                    <label>"Channel Name"</label>
                                    <input
                                        class="input"
                                        placeholder="My Telegram Bot"
                                        value={new_channel_name.get()}
                                        on:input=move |e| set_new_channel_name.set(event_target_value(&e))
                                    />
                                </div>
                                <div class="form-group">
                                    <label>"Channel Type"</label>
                                    <select
                                        class="input"
                                        prop:value={new_channel_kind.get()}
                                        on:change=move |e| {
                                            let val = event_target_value(&e);
                                            set_new_channel_kind.set(val);
                                        }
                                    >
                                        {CHANNEL_TYPES.iter().cloned().map(|(key, name)| {
                                            view! {
                                                <option value={key}>{name}</option>
                                            }
                                        }).collect::<Vec<_>>()}
                                    </select>
                                </div>
                                <div style="display: flex; justify-content: flex-end; gap: 0.75rem; margin-top: 1.5rem;">
                                    <button class="btn btn-secondary" on:click=move |_| set_show_add.set(false)>"Cancel"</button>
                                    <button class="btn btn-primary" on:click=move |_| {
                                        let name = new_channel_name.get();
                                        let kind = new_channel_kind.get();
                                        let notify = notify.clone();
                                        if name.is_empty() {
                                            notify("Please enter a channel name".to_string(), NotificationKind::Warning);
                                        } else {
                                            spawn_local(async move {
                                                match ApiClient::create_channel(&kind, &name).await {
                                                    Ok(channel) => {
                                                        notify(format!("Channel '{}' created", channel.name), NotificationKind::Success);
                                                        set_show_add.set(false);
                                                        set_new_channel_name.set(String::new());
                                                        set_loading.set(true);
                                                        if let Ok(c) = ApiClient::fetch_channels().await {
                                                            set_channels.set(c);
                                                        }
                                                        set_loading.set(false);
                                                    }
                                                    Err(e) => notify(format!("Failed to create channel: {}", e), NotificationKind::Error),
                                                }
                                            });
                                        }
                                    }>"Create"</button>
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
    match kind.to_lowercase().as_str() {
        "telegram" => "✈️",
        "discord" => "🎮",
        "slack" => "💼",
        "matrix" => "🟣",
        "webhook" => "🔗",
        "webchat" => "💭",
        "line" => "🟢",
        "whatsapp" => "📱",
        "email" => "📧",
        "sms" => "📲",
        _ => "💬",
    }
}
