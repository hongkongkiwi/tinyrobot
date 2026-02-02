//! Sessions Page - Active and past sessions
//!
//! Port of OpenClaw's sessions-view to Leptos

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use crate::ui::state::use_app_state;
use crate::ui::types::{SessionsListResult, SessionInfo, SessionStatus};

#[component]
pub fn SessionsPage() -> impl IntoView {
    // State
    let (selected_channel, set_selected_channel) = create_signal::<Option<String>>(None);
    let (page, set_page) = create_signal(0);
    let page_size = 20;
    let (sessions, set_sessions) = create_signal::<SessionsListResult>(SessionsListResult {
        count: 0,
        sessions: Vec::new(),
    });
    let (is_loading, set_is_loading) = create_signal(false);

    // Initial fetch
    spawn_local(async move {
        set_is_loading.set(true);
        match use_app_state().api.get_sessions(None).await {
            Ok(result) => {
                let sessions_list = result.sessions.into_iter().take(page_size).collect();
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
        ("discord", "Discord"),
        ("telegram", "Telegram"),
        ("whatsapp", "WhatsApp"),
        ("slack", "Slack"),
        ("signal", "Signal"),
    ];

    let sessions_data = sessions.get();
    let loading = is_loading.get();
    let current_page = page.get();

    view! {
        <div class="sessions-page">
            <div class="page-header">
                <h2>"Sessions"</h2>
                <span class="session-count">{"Total: "}{sessions_data.count}</span>
            </div>

            <div class="filters">
                <div class="filter-group">
                    <label>"Channel:"</label>
                    <select
                        prop:value=selected_channel.get()
                        on:change=move |e| {
                            let val = event_target_value(&e);
                            let is_empty = val.is_empty();
                            let channel = if is_empty { None } else { Some(val) };
                            set_selected_channel.set(channel.clone());
                            set_page.set(0);
                            // Fetch when channel changes
                            spawn_local(async move {
                                set_is_loading.set(true);
                                match use_app_state().api.get_sessions(channel.as_deref()).await {
                                    Ok(result) => {
                                        let sessions_list = result.sessions.into_iter().take(page_size).collect();
                                        set_sessions.set(SessionsListResult {
                                            count: result.count,
                                            sessions: sessions_list,
                                        });
                                    }
                                    Err(_) => {}
                                }
                                set_is_loading.set(false);
                            });
                        }
                    >
                        <option value="">"All Channels"</option>
                        {channels.into_iter().map(|(id, name)| view! {
                            <option value={id}>{name}</option>
                        }).collect::<Vec<_>>()}
                    </select>
                </div>
            </div>

            {if loading {
                view! { <div class="loading">"Loading sessions..."</div> }.into_any()
            } else {
                view! {
                    <div class="sessions-list">
                        <table>
                            <thead>
                                <tr>
                                    <th>"ID"</th>
                                    <th>"Agent"</th>
                                    <th>"Channel"</th>
                                    <th>"Status"</th>
                                    <th>"Messages"</th>
                                    <th>"Created"</th>
                                    <th>"Remote ID"</th>
                                </tr>
                            </thead>
                            <tbody>
                                {sessions_data.sessions.into_iter().map(|session| view! {
                                    <tr class={format!("session-{}", session.status.to_string())}>
                                        <td class="session-id">
                                            <code>{session.id}</code>
                                        </td>
                                        <td>{session.agent_id}</td>
                                        <td>{session.channel}</td>
                                        <td>
                                            <span class="status-badge" class:active={session.status == SessionStatus::Active}>
                                                {session.status.to_string()}
                                            </span>
                                        </td>
                                        <td>{session.message_count}</td>
                                        <td>{(session.created_at / 1000).to_string()}</td>
                                        <td>
                                            {session.remote_id.as_ref().map(|id| view! { <code>{id.clone()}</code> }).into_view()}
                                        </td>
                                    </tr>
                                }).collect::<Vec<_>>()}
                            </tbody>
                        </table>
                    </div>

                    <div class="pagination">
                        <button
                            disabled=current_page == 0
                            on:click=move |_| {
                                let offset = current_page * page_size;
                                let channel = selected_channel.get();
                                spawn_local(async move {
                                    set_is_loading.set(true);
                                    match use_app_state().api.get_sessions(channel.as_deref()).await {
                                        Ok(result) => {
                                            let sessions_list = result.sessions.into_iter().skip(offset.saturating_sub(page_size)).take(page_size).collect();
                                            set_sessions.set(SessionsListResult {
                                                count: result.count,
                                                sessions: sessions_list,
                                            });
                                        }
                                        Err(_) => {}
                                    }
                                    set_is_loading.set(false);
                                });
                                set_page.update(|p| *p = (*p).saturating_sub(1));
                            }
                        >
                            "Previous"
                        </button>
                        <span>{"Page "}{current_page + 1}</span>
                        <button
                            disabled={(current_page + 1) * page_size >= sessions_data.count as usize}
                            on:click=move |_| {
                                let offset = (current_page + 1) * page_size;
                                let channel = selected_channel.get();
                                spawn_local(async move {
                                    set_is_loading.set(true);
                                    match use_app_state().api.get_sessions(channel.as_deref()).await {
                                        Ok(result) => {
                                            let sessions_list = result.sessions.into_iter().skip(offset).take(page_size).collect();
                                            set_sessions.set(SessionsListResult {
                                                count: result.count,
                                                sessions: sessions_list,
                                            });
                                        }
                                        Err(_) => {}
                                    }
                                    set_is_loading.set(false);
                                });
                                set_page.update(|p| *p += 1);
                            }
                        >
                            "Next"
                        </button>
                    </div>
                }.into_any()
            }}
        </div>
    }
}

impl ToString for SessionStatus {
    fn to_string(&self) -> String {
        match self {
            SessionStatus::Active => "active",
            SessionStatus::Ended => "ended",
        }.to_string()
    }
}
