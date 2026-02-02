//! Logs Page - System logs viewer
//!
//! Port of OpenClaw's logs-view to Leptos

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use gloo_timers::callback::Interval;
use crate::ui::state::use_app_state;
use crate::ui::types::{LogEntry, LogLevel};

#[component]
pub fn LogsPage() -> impl IntoView {
    let app_state = use_app_state();

    // State
    let (log_level, set_log_level) = create_signal::<Option<String>>(None);
    let (limit, set_limit) = create_signal(100);
    let (auto_refresh, set_auto_refresh) = create_signal(false);
    let (paused, set_paused) = create_signal(false);
    let (logs, set_logs) = create_signal::<Vec<LogEntry>>(Vec::new());
    let (is_loading, set_is_loading) = create_signal(false);

    // Fetch logs
    let fetch_logs = move || {
        let api = app_state.api.clone();
        spawn_local(async move {
            set_is_loading.set(true);
            match api.get_logs(None, Some(100)).await {
                Ok(data) => set_logs.set(data),
                Err(_) => {}
            }
            set_is_loading.set(false);
        });
    };

    // Initial fetch
    fetch_logs();

    // Auto-refresh (no-op for now - refetch is not fully implemented)
    create_effect(move |_| {
        if auto_refresh.get() && !paused.get() {
            // Auto-refresh would trigger here
        }
    });

    let logs_data = logs.get();
    let loading = is_loading.get();

    view! {
        <div class="logs-page">
            <div class="page-header">
                <h2>"Logs"</h2>
                <div class="log-actions">
                    <button
                        class:active=auto_refresh.get()
                        on:click=move |_| set_auto_refresh.set(!auto_refresh.get())
                    >
                        {if auto_refresh.get() { "Auto-refresh ON" } else { "Auto-refresh OFF" }}
                    </button>
                    <button
                        class:active=paused.get()
                        on:click=move |_| set_paused.set(!paused.get())
                    >
                        {if paused.get() { "Resume" } else { "Pause" }}
                    </button>
                    <button on:click=move |_| {
                        fetch_logs();
                    }>
                        "Refresh"
                    </button>
                </div>
            </div>

            <div class="filters">
                <div class="filter-group">
                    <label>"Level:"</label>
                    <select
                        prop:value=log_level.get()
                        on:change=move |e| {
                            let val = event_target_value(&e);
                            set_log_level.set(if val.is_empty() { None } else { Some(val) });
                        }
                    >
                        <option value="">"All"</option>
                        <option value="debug">"Debug"</option>
                        <option value="info">"Info"</option>
                        <option value="warn">"Warning"</option>
                        <option value="error">"Error"</option>
                    </select>
                </div>
                <div class="filter-group">
                    <label>"Limit:"</label>
                    <input
                        type="number"
                        value=limit.get()
                        min=10
                        max=1000
                        on:input=move |e| {
                            set_limit.set(event_target_value(&e).parse().unwrap_or(100));
                        }
                    />
                </div>
            </div>

            {if loading {
                view! { <div class="loading">"Loading logs..."</div> }.into_any()
            } else {
                view! {
                    <div class="logs-container">
                        <div class="logs-list">
                            {logs_data.into_iter().map(|entry| view! {
                                <div class={format!("log-entry level-{}", entry.level.to_string())}>
                                    <span class="log-time">{(entry.ts / 1000).to_string()}</span>
                                    <span class="log-level">{entry.level.to_string().to_uppercase()}</span>
                                    <span class="log-source">{entry.source}</span>
                                    <span class="log-message">{entry.message}</span>
                                    {entry.data.as_ref().map(|d| view! {
                                        <pre class="log-data">{serde_json::to_string_pretty(&d).unwrap_or_default()}</pre>
                                    }).into_any()}
                                </div>
                            }.into_any()).collect::<Vec<_>>()}
                        </div>
                    </div>
                }.into_any()
            }}
        </div>
    }
}

impl ToString for LogLevel {
    fn to_string(&self) -> String {
        match self {
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::Error => "error",
        }.to_string()
    }
}
