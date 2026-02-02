// Audit page - Audit logs viewer

use leptos::prelude::*;
use leptos::suspense::Suspense;
use crate::ui::api::{ApiClient, AuditEntry};
use crate::ui::state::use_notifications;
use wasm_bindgen_futures::spawn_local;

/// Main audit page component
#[component]
pub fn AuditPage() -> impl IntoView {
    let notify = use_notifications();
    let (logs, set_logs) = create_signal::<Vec<AuditEntry>>(vec![]);
    let (loading, set_loading) = create_signal(true);
    let (limit, set_limit) = create_signal(100);

    // Fetch audit logs on mount
    let load_audit_logs = {
        let notify = notify.clone();
        let set_logs = set_logs.clone();
        let set_loading = set_loading.clone();
        move |new_limit: i32| {
            let notify = notify.clone();
            let set_logs = set_logs.clone();
            let set_loading = set_loading.clone();
            async move {
                set_loading.set(true);
                match ApiClient::fetch_audit_logs(new_limit as usize).await {
                    Ok(l) => set_logs.set(l),
                    Err(e) => {
                        notify(format!("Failed to load audit logs: {}", e), crate::ui::state::NotificationKind::Error);
                    }
                }
                set_loading.set(false);
            }
        }
    };

    let initial_limit = limit.get();
    let load_audit_logs_clone = load_audit_logs.clone();

    view! {
        <div class="audit-page">
            <div class="page-header" style="display: flex; justify-content: space-between; align-items: center;">
                <div>
                    <h1>"Audit Logs"</h1>
                    <p>"View system activity and security events"</p>
                </div>
                <div style="display: flex; gap: 0.5rem; align-items: center;">
                    <label style="color: #6b7280; font-size: 0.875rem;">"Limit:"</label>
                    <select
                        class="input"
                        style="width: auto;"
                        prop:value={initial_limit.to_string()}
                        on:change=move |e| {
                            let new_limit = event_target_value(&e).parse().unwrap_or(100);
                            set_limit.set(new_limit);
                            let handler = load_audit_logs_clone.clone();
                            spawn_local(handler(new_limit));
                        }
                    >
                        <option value="50">"50"</option>
                        <option value="100">"100"</option>
                        <option value="200">"200"</option>
                        <option value="500">"500"</option>
                    </select>
                    <button class="btn btn-secondary" on:click=move |_| {
                        spawn_local(load_audit_logs(initial_limit));
                    }>
                        "Refresh"
                    </button>
                </div>
            </div>

            <div class="card">
                <table class="table">
                    <thead>
                        <tr>
                            <th>"Timestamp"</th>
                            <th>"Level"</th>
                            <th>"Source"</th>
                            <th>"Message"</th>
                            <th>"User"</th>
                        </tr>
                    </thead>
                    <tbody>
                        {move || if loading.get() {
                            view! {
                                <tr>
                                    <td colspan="5">
                                        <div class="loading">
                                            <div class="spinner"></div>
                                            <span style="margin-left: 1rem;">"Loading audit logs..."</span>
                                        </div>
                                    </td>
                                </tr>
                            }.into_any()
                        } else if logs.get().is_empty() {
                            view! {
                                <tr>
                                    <td colspan="5">
                                        <div class="empty-state">
                                            <div style="font-size: 3rem;">"📋"</div>
                                            <h3>"No audit logs"</h3>
                                            <p>"System events will appear here"</p>
                                        </div>
                                    </td>
                                </tr>
                            }.into_any()
                        } else {
                            logs.with(|logs| logs.iter().map(|log| view! {
                                <tr>
                                    <td style="font-family: monospace; font-size: 0.8rem;">{log.timestamp.clone()}</td>
                                    <td>
                                        <span class=format!("status-badge {}", get_level_class(&log.level))>
                                            {log.level.clone()}
                                        </span>
                                    </td>
                                    <td style="color: #9ca3af;">{log.source.clone()}</td>
                                    <td>{log.message.clone()}</td>
                                    <td style="color: #9ca3af;">{log.user_id.clone().unwrap_or_else(|| "None".to_string())}</td>
                                </tr>
                            }.into_any()).collect::<Vec<_>>()).into_any()
                        }}
                    </tbody>
                </table>
            </div>
        </div>
    }
}

fn get_level_class(level: &str) -> &'static str {
    match level.to_lowercase().as_str() {
        "error" | "err" | "fatal" => "offline",
        "warn" | "warning" => "warning",
        "info" | "information" => "online",
        "debug" | "trace" => "online",
        _ => "online",
    }
}
