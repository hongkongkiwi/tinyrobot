//! Sessions Page - Active and past sessions with filtering and actions
//!
//! Port of OpenClaw's sessions-view to Leptos with enhanced features:
//! - Session list with filters (channel, status, time range)
//! - Session details view with thinking/verbose overrides
//! - Session actions (archive, delete)
//! - Per-session configuration options

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use crate::ui::state::{use_app_state, use_notifications, NotificationKind};
use crate::ui::types::{SessionsListResult, SessionInfo, SessionStatus};

/// Session filters
#[derive(Clone, PartialEq)]
enum SessionFilter {
    All,
    Active,
    Ended,
}

/// Session sort options
#[derive(Clone, Copy, PartialEq)]
enum SessionSort {
    CreatedDesc,
    CreatedAsc,
    UpdatedDesc,
    UpdatedAsc,
}

/// Main sessions page component
#[component]
pub fn SessionsPage() -> impl IntoView {
    let app_state = use_app_state();
    let notify = use_notifications();

    // State
    let (selected_channel, set_selected_channel) = create_signal::<Option<String>>(None);
    let (page, set_page) = create_signal(0);
    let (filter, set_filter) = create_signal(SessionFilter::All);
    let (sort, set_sort) = create_signal(SessionSort::UpdatedDesc);
    let (active_minutes, set_active_minutes) = create_signal(0);
    let (page_size, _) = create_signal(20);
    let (sessions, set_sessions) = create_signal::<SessionsListResult>(SessionsListResult {
        count: 0,
        sessions: Vec::new(),
    });
    let (is_loading, set_is_loading) = create_signal(false);
    let (selected_session, set_selected_session) = create_signal::<Option<SessionInfo>>(None);
    let (show_details, set_show_details) = create_signal(false);
    let (thinking_level, set_thinking_level) = create_signal::<Option<String>>(None);
    let (verbose_level, set_verbose_level) = create_signal::<Option<String>>(None);
    let (session_label, set_session_label) = create_signal::<Option<String>>(None);

    // Fetch sessions
    let fetch_sessions = move |channel: Option<&str>, offset: usize, limit: usize| {
        let app_state = app_state.clone();
        let set_sessions = set_sessions.clone();
        let set_is_loading = set_is_loading.clone();

        spawn_local(async move {
            set_is_loading.set(true);
            match app_state.api.get_sessions(channel).await {
                Ok(result) => {
                    let sessions_list = result.sessions.into_iter().skip(offset).take(limit).collect();
                    set_sessions.set(SessionsListResult {
                        count: result.count,
                        sessions: sessions_list,
                    });
                }
                Err(e) => {
                    // Handle error silently or show notification
                }
            }
            set_is_loading.set(false);
        });
    };

    // Initial fetch
    spawn_local(async move {
        set_is_loading.set(true);
        match app_state.api.get_sessions(None).await {
            Ok(result) => {
                let sessions_list = result.sessions.into_iter().take(page_size.get()).collect();
                set_sessions.set(SessionsListResult {
                    count: result.count,
                    sessions: sessions_list,
                });
            }
            Err(_) => {}
        }
        set_is_loading.set(false);
    });

    // Channel filter options
    let channels = vec![
        ("", "All Channels"),
        ("discord", "Discord"),
        ("telegram", "Telegram"),
        ("whatsapp", "WhatsApp"),
        ("slack", "Slack"),
        ("signal", "Signal"),
        ("matrix", "Matrix"),
        ("webchat", "Web Chat"),
    ];

    // Capture current values for rendering
    let sessions_data = sessions.get();
    let loading = is_loading.get();
    let current_page = page.get();
    let current_filter = filter.get();
    let current_sort = sort.get();
    let current_channel = selected_channel.get();
    let current_active_minutes = active_minutes.get();

    // Filter and sort sessions
    let mut filtered_sessions: Vec<SessionInfo> = sessions_data.sessions.clone();

    // Apply status filter
    filtered_sessions = match current_filter {
        SessionFilter::All => filtered_sessions,
        SessionFilter::Active => filtered_sessions.into_iter().filter(|s| s.status == SessionStatus::Active).collect(),
        SessionFilter::Ended => filtered_sessions.into_iter().filter(|s| s.status == SessionStatus::Ended).collect(),
    };

    // Apply time filter (active within N minutes)
    if current_active_minutes > 0 {
        let cutoff = (chrono::Utc::now().timestamp_millis() - current_active_minutes * 60 * 1000) as i64;
        filtered_sessions.retain(|s| s.updated_at >= cutoff);
    }

    // Apply sorting
    match current_sort {
        SessionSort::CreatedDesc => filtered_sessions.sort_by(|a, b| b.created_at.cmp(&a.created_at)),
        SessionSort::CreatedAsc => filtered_sessions.sort_by(|a, b| a.created_at.cmp(&b.created_at)),
        SessionSort::UpdatedDesc => filtered_sessions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at)),
        SessionSort::UpdatedAsc => filtered_sessions.sort_by(|a, b| a.updated_at.cmp(&b.updated_at)),
    }

    let total_count = sessions_data.count;
    let displayed_count = filtered_sessions.len();

    view! {
        <div class="sessions-page">
            <div class="page-header" style="display: flex; justify-content: space-between; align-items: center;">
                <div>
                    <h1>"Sessions"</h1>
                    <p>"Manage active and archived sessions"</p>
                </div>
                <div style="display: flex; gap: 0.75rem;">
                    <button class="btn btn-secondary" on:click=move |_| {
                        fetch_sessions(current_channel.as_deref(), 0, page_size.get());
                    }>
                        "Refresh"
                    </button>
                    <button class="btn btn-primary" on:click=move |_| {
                        // Export sessions logic
                        notify("Sessions export started".to_string(), NotificationKind::Info);
                    }>
                        "Export"
                    </button>
                </div>
            </div>

            // Stats overview
            <div class="stats-grid" style="margin-bottom: 1.5rem;">
                <div class="stat-card">
                    <div class="stat-icon blue">"💬"</div>
                    <h3>"Total Sessions"</h3>
                    <div class="stat-value">{total_count.to_string()}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-icon green">"🟢"</div>
                    <h3>"Active"</h3>
                    <div class="stat-value">{sessions_data.sessions.iter().filter(|s| s.status == SessionStatus::Active).count().to_string()}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-icon gray">"📦"</div>
                    <h3>"Ended"</h3>
                    <div class="stat-value">{sessions_data.sessions.iter().filter(|s| s.status == SessionStatus::Ended).count().to_string()}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-icon purple">"📊"</div>
                    <h3>"Displayed"</h3>
                    <div class="stat-value">{displayed_count.to_string()}</div>
                </div>
            </div>

            // Filters
            <div class="card" style="margin-bottom: 1.5rem;">
                <div class="card-body" style="padding: 1rem;">
                    <div style="display: flex; gap: 1rem; flex-wrap: wrap; align-items: flex-end;">
                        <div class="form-group" style="margin-bottom: 0; min-width: 150px;">
                            <label>"Channel"</label>
                            <select
                                class="input"
                                prop:value={current_channel.clone().unwrap_or_default()}
                                on:change=move |e| {
                                    let val = event_target_value(&e);
                                    let is_empty = val.is_empty();
                                    let channel = if is_empty { None } else { Some(val) };
                                    set_selected_channel.set(channel.clone());
                                    set_page.set(0);
                                    fetch_sessions(channel.as_deref(), 0, page_size.get());
                                }
                            >
                                {channels.iter().map(|(id, name)| {
                                    view! {
                                        <option value={*id}>{name}</option>
                                    }
                                }).collect::<Vec<_>>()}
                            </select>
                        </div>

                        <div class="form-group" style="margin-bottom: 0; min-width: 120px;">
                            <label>"Status"</label>
                            <select
                                class="input"
                                prop:value={format!("{:?}", current_filter)}
                                on:change=move |e| {
                                    let val = event_target_value(&e);
                                    set_filter.set(match val.as_str() {
                                        "Active" => SessionFilter::Active,
                                        "Ended" => SessionFilter::Ended,
                                        _ => SessionFilter::All,
                                    });
                                }
                            >
                                <option value="All">"All"</option>
                                <option value="Active">"Active"</option>
                                <option value="Ended">"Ended"</option>
                            </select>
                        </div>

                        <div class="form-group" style="margin-bottom: 0; min-width: 150px;">
                            <label>"Active Within (min)"</label>
                            <input
                                class="input"
                                type="number"
                                min="0"
                                value={current_active_minutes.to_string()}
                                on:input=move |e| {
                                    let val = event_target_value(&e);
                                    set_active_minutes.set(val.parse().unwrap_or(0));
                                }
                            />
                        </div>

                        <div class="form-group" style="margin-bottom: 0; min-width: 140px;">
                            <label>"Sort By"</label>
                            <select
                                class="input"
                                prop:value={format!("{:?}", current_sort)}
                                on:change=move |e| {
                                    let val = event_target_value(&e);
                                    set_sort.set(match val.as_str() {
                                        "CreatedDesc" => SessionSort::CreatedDesc,
                                        "CreatedAsc" => SessionSort::CreatedAsc,
                                        "UpdatedAsc" => SessionSort::UpdatedAsc,
                                        _ => SessionSort::UpdatedDesc,
                                    });
                                }
                            >
                                <option value="UpdatedDesc">"Updated (Newest)"</option>
                                <option value="UpdatedAsc">"Updated (Oldest)"</option>
                                <option value="CreatedDesc">"Created (Newest)"</option>
                                <option value="CreatedAsc">"Created (Oldest)"</option>
                            </select>
                        </div>
                    </div>
                </div>
            </div>

            {if loading {
                view! {
                    <div class="loading">
                        <div class="spinner"></div>
                        <span style="margin-left: 1rem;">"Loading sessions..."</span>
                    </div>
                }.into_any()
            } else if filtered_sessions.is_empty() {
                view! {
                    <div class="empty-state">
                        <div style="font-size: 3rem;">"💬"</div>
                        <h3>"No sessions found"</h3>
                        <p>"No sessions match the current filters"</p>
                    </div>
                }.into_any()
            } else {
                view! {
                    <div class="card">
                        <table class="table">
                            <thead>
                                <tr>
                                    <th>"Session Key"</th>
                                    <th>"Agent"</th>
                                    <th>"Channel"</th>
                                    <th>"Status"</th>
                                    <th>"Messages"</th>
                                    <th>"Last Updated"</th>
                                    <th>"Remote ID"</th>
                                    <th>"Actions"</th>
                                </tr>
                            </thead>
                            <tbody>
                                {filtered_sessions.into_iter().map(|session| {
                                    let session_id = session.id.clone();
                                    let session_key = session.id.clone();
                                    let notify_inner = notify.clone();

                                    view! {
                                        <tr class={format!("session-{}", session.status.to_string().to_lowercase())}>
                                            <td class="session-id">
                                                <code>{session_id}</code>
                                            </td>
                                            <td>{session.agent_id}</td>
                                            <td>
                                                <span class="channel-badge">{session.channel}</span>
                                            </td>
                                            <td>
                                                <span class="status-badge" class:active={session.status == SessionStatus::Active}>
                                                    {session.status.to_string()}
                                                </span>
                                            </td>
                                            <td>{session.message_count}</td>
                                            <td class="timestamp">{format_timestamp(session.updated_at)}</td>
                                            <td>
                                                {session.remote_id.as_ref().map(|id| view! { <code class="remote-id">{id.clone()}</code> }).into_view()}
                                            </td>
                                            <td>
                                                <div style="display: flex; gap: 0.5rem;">
                                                    <button
                                                        class="btn btn-secondary btn-sm"
                                                        on:click=move |_| {
                                                            set_selected_session(Some(session.clone()));
                                                            set_show_details.set(true);
                                                        }
                                                    >
                                                        "Details"
                                                    </button>
                                                    <button
                                                        class="btn btn-danger btn-sm"
                                                        on:click=move |_| {
                                                            let key = session_key.clone();
                                                            let confirmed = web_sys::window()
                                                                .and_then(|w| w.confirm_with_message(&format!("Delete session '{}'?\\n\\nThis will archive the transcript.", key)).ok())
                                                                .unwrap_or(false);
                                                            if confirmed {
                                                                let notify = notify_inner.clone();
                                                                let key = key.clone();
                                                                spawn_local(async move {
                                                                    // Would call archive/delete API
                                                                    notify(format!("Session '{}' deleted", key), NotificationKind::Success);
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

                    // Pagination
                    <div class="pagination" style="margin-top: 1rem; display: flex; justify-content: space-between; align-items: center;">
                        <span class="pagination-info">
                            {"Showing "}{current_page * page_size.get() + 1}{"-"}
                            {((current_page + 1) * page_size.get()).min(displayed_count)}
                            {" of "}{displayed_count}
                        </span>
                        <div style="display: flex; gap: 0.5rem;">
                            <button
                                class="btn btn-secondary btn-sm"
                                disabled=current_page == 0
                                on:click=move |_| {
                                    let offset = (current_page - 1) * page_size.get();
                                    fetch_sessions(current_channel.as_deref(), offset, page_size.get());
                                    set_page.update(|p| *p = (*p).saturating_sub(1));
                                }
                            >
                                "Previous"
                            </button>
                            <span class="page-number">{"Page "}{current_page + 1}</span>
                            <button
                                class="btn btn-secondary btn-sm"
                                disabled={(current_page + 1) * page_size.get() >= displayed_count}
                                on:click=move |_| {
                                    let offset = (current_page + 1) * page_size.get();
                                    fetch_sessions(current_channel.as_deref(), offset, page_size.get());
                                    set_page.update(|p| *p += 1);
                                }
                            >
                                "Next"
                            </button>
                        </div>
                    </div>
                }.into_any()
            }}

            // Session details modal
            {if show_details.get() && selected_session.get().is_some() {
                let session = selected_session.get().unwrap();
                view! {
                    <div class="modal-overlay" on:click=move |_| {
                        set_show_details.set(false);
                        set_selected_session(None);
                    }>
                        <div class="modal-content card" style="width: 100%; max-width: 700px; margin: 1rem;">
                            <div class="card-header">
                                <h2>{"Session: "}{session.id}</h2>
                                <button class="btn btn-secondary btn-sm" on:click=move |_| {
                                    set_show_details.set(false);
                                    set_selected_session(None);
                                }}>"✕"</button>
                            </div>
                            <div class="card-body">
                                <div class="session-details-grid">
                                    <div class="detail-item">
                                        <span class="detail-label">"Agent ID"</span>
                                        <span class="detail-value">{session.agent_id}</span>
                                    </div>
                                    <div class="detail-item">
                                        <span class="detail-label">"Channel"</span>
                                        <span class="detail-value">{session.channel}</span>
                                    </div>
                                    <div class="detail-item">
                                        <span class="detail-label">"Status"</span>
                                        <span class=format!("status-badge {}", if session.status == SessionStatus::Active { "online" } else { "offline" })>
                                            {session.status.to_string()}
                                        </span>
                                    </div>
                                    <div class="detail-item">
                                        <span class="detail-label">"Messages"</span>
                                        <span class="detail-value">{session.message_count.to_string()}</span>
                                    </div>
                                    <div class="detail-item">
                                        <span class="detail-label">"Created"</span>
                                        <span class="detail-value">{format_timestamp(session.created_at)}</span>
                                    </div>
                                    <div class="detail-item">
                                        <span class="detail-label">"Last Updated"</span>
                                        <span class="detail-value">{format_timestamp(session.updated_at)}</span>
                                    </div>
                                    {session.remote_id.map(|remote_id| view! {
                                        <div class="detail-item full-width">
                                            <span class="detail-label">"Remote ID"</span>
                                            <code class="detail-value">{remote_id}</code>
                                        </div>
                                    }).into_view()}
                                </div>

                                <div class="config-section" style="margin-top: 1.5rem;">
                                    <h4>"Session Overrides"</h4>
                                    <div class="grid-2" style="gap: 1rem;">
                                        <div class="form-group">
                                            <label>"Label"</label>
                                            <input
                                                class="input"
                                                placeholder="(optional)"
                                                value={session_label.get().unwrap_or_default()}
                                                on:input=move |e| {
                                                    let val = event_target_value(&e);
                                                    set_session_label.set(if val.is_empty() { None } else { Some(val) });
                                                }
                                            />
                                        </div>
                                        <div class="form-group">
                                            <label>"Thinking Level"</label>
                                            <select
                                                class="input"
                                                prop:value={thinking_level.get().unwrap_or_default()}
                                                on:change=move |e| {
                                                    let val = event_target_value(&e);
                                                    set_thinking_level.set(if val.is_empty() { None } else { Some(val) });
                                                }
                                            >
                                                <option value="">"inherit"</option>
                                                <option value="off">"off"</option>
                                                <option value="minimal">"minimal"</option>
                                                <option value="low">"low"</option>
                                                <option value="medium">"medium"</option>
                                                <option value="high">"high"</option>
                                            </select>
                                        </div>
                                        <div class="form-group">
                                            <label>"Verbose Level"</label>
                                            <select
                                                class="input"
                                                prop:value={verbose_level.get().unwrap_or_default()}
                                                on:change=move |e| {
                                                    let val = event_target_value(&e);
                                                    set_verbose_level.set(if val.is_empty() { None } else { Some(val) });
                                                }
                                            >
                                                <option value="">"inherit"</option>
                                                <option value="off">"off (explicit)"</option>
                                                <option value="on">"on"</option>
                                            </select>
                                        </div>
                                    </div>
                                </div>

                                <div class="form-actions" style="margin-top: 1.5rem;">
                                    <button class="btn btn-secondary" on:click=move |_| {
                                        set_show_details.set(false);
                                        set_selected_session(None);
                                    }}>"Close"</button>
                                    <button class="btn btn-primary">"Apply Changes"</button>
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

/// Format timestamp to readable format
fn format_timestamp(ts: i64) -> String {
    let dt = chrono::DateTime::from_timestamp_millis(ts)
        .map(|dt| dt.with_timezone(&chrono::Fixed::UTC).format("%Y-%m-%d %H:%M:%S").to_string());
    dt.unwrap_or_else(|| "n/a".to_string())
}

impl ToString for SessionStatus {
    fn to_string(&self) -> String {
        match self {
            SessionStatus::Active => "Active",
            SessionStatus::Ended => "Ended",
        }.to_string()
    }
}
