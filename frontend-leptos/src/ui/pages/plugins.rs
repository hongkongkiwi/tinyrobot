// Plugins page - Plugin management

use wasm_bindgen_futures::spawn_local;
use leptos::prelude::*;
use crate::ui::api::{ApiClient, PluginInfo};
use crate::ui::state::{use_notifications, NotificationKind};

/// Plugin filters
#[derive(Clone, Copy, PartialEq)]
enum PluginFilter {
    All,
    Enabled,
    Disabled,
}

/// Main plugins page component
#[component]
pub fn PluginsPage() -> impl IntoView {
    let notify = use_notifications();
    let (plugins, set_plugins) = create_signal::<Vec<PluginInfo>>(vec![]);
    let (loading, set_loading) = create_signal(true);
    let (filter, set_filter) = create_signal(PluginFilter::All);
    let (show_install, set_show_install) = create_signal(false);
    let (install_url, set_install_url) = create_signal(String::new());

    // Fetch plugins on mount
    {
        let notify = notify.clone();
        spawn_local(async move {
            set_loading.set(true);
            match ApiClient::fetch_plugins().await {
                Ok(p) => set_plugins.set(p),
                Err(e) => notify(e, NotificationKind::Error),
            }
            set_loading.set(false);
        });
    }

    // Capture values once for rendering
    let loading_val = loading.get();
    let filter_val = filter.get();
    let plugins_list = plugins.get();
    let install_url_val = install_url.get();
    let show_install_val = show_install.get();

    // Filter plugins
    let filtered: Vec<PluginInfo> = match filter_val {
        PluginFilter::All => plugins_list.clone(),
        PluginFilter::Enabled => plugins_list.iter().filter(|p| p.enabled).cloned().collect(),
        PluginFilter::Disabled => plugins_list.iter().filter(|p| !p.enabled).cloned().collect(),
    };

    view! {
        <div class="plugins-page">
            <div class="page-header" style="display: flex; justify-content: space-between; align-items: center;">
                <div>
                    <h1>"Plugins"</h1>
                    <p>"Manage plugins and extensions"</p>
                </div>
                <button class="btn btn-primary" on:click=move |_| set_show_install.set(true)>
                    "+" "Install Plugin"
                </button>
            </div>

            <div style="margin-bottom: 1.5rem; display: flex; gap: 0.5rem;">
                <button
                    class=move || format!("btn {}", if filter.get() == PluginFilter::All { "btn-primary" } else { "btn-secondary" })
                    on:click=move |_| set_filter.set(PluginFilter::All)
                >
                    "All" ({plugins_list.len()})
                </button>
                <button
                    class=move || format!("btn {}", if filter.get() == PluginFilter::Enabled { "btn-primary" } else { "btn-secondary" })
                    on:click=move |_| set_filter.set(PluginFilter::Enabled)
                >
                    "Enabled" ({plugins_list.iter().filter(|p| p.enabled).count()})
                </button>
                <button
                    class=move || format!("btn {}", if filter.get() == PluginFilter::Disabled { "btn-primary" } else { "btn-secondary" })
                    on:click=move |_| set_filter.set(PluginFilter::Disabled)
                >
                    "Disabled" ({plugins_list.iter().filter(|p| !p.enabled).count()})
                </button>
            </div>

            {if loading_val {
                view! {
                    <div class="loading">
                        <div class="spinner"></div>
                        <span style="margin-left: 1rem;">"Loading plugins..."</span>
                    </div>
                }.into_any()
            } else if filtered.is_empty() {
                view! {
                    <div class="empty-state">
                        <div style="font-size: 3rem;">"🔌"</div>
                        <h3>"No plugins found"</h3>
                        <p>"Install plugins to extend Tinyrobot's functionality"</p>
                        <button class="btn btn-primary" style="margin-top: 1rem;" on:click=move |_| set_show_install.set(true)>
                            "Install Plugin"
                        </button>
                    </div>
                }.into_any()
            } else {
                view! {
                    <div class="card">
                        <table class="table">
                            <thead>
                                <tr>
                                    <th>"Name"</th>
                                    <th>"Version"</th>
                                    <th>"Kind"</th>
                                    <th>"Status"</th>
                                    <th>"Actions"</th>
                                </tr>
                            </thead>
                            <tbody>
                                {filtered.into_iter().map(|plugin| {
                                    // Pre-clone values for each button closure
                                    let enable_id = plugin.id.clone();
                                    let enable_name = plugin.name.clone();
                                    let enable_enabled = plugin.enabled;
                                    let uninstall_id = plugin.id.clone();
                                    let uninstall_name = plugin.name.clone();
                                    let notify_for_enable = notify.clone();
                                    let notify_for_uninstall = notify.clone();
                                    view! {
                                        <tr>
                                            <td>
                                                <div style="display: flex; align-items: center; gap: 0.75rem;">
                                                    <span style="font-size: 1.5rem;">{get_plugin_icon(&plugin.kind)}</span>
                                                    <div>
                                                        <div style="font-weight: 600; color: #fff;">{plugin.name.clone()}</div>
                                                        <div style="font-size: 0.75rem; color: #6b7280;">{plugin.description.clone()}</div>
                                                    </div>
                                                </div>
                                            </td>
                                            <td>{plugin.version.clone()}</td>
                                            <td>
                                                <span class="status-badge" style="background: rgba(168, 85, 247, 0.15); color: #a855f7;">
                                                    {plugin.kind.clone()}
                                                </span>
                                            </td>
                                            <td>
                                                <span class=format!("status-badge {}", if plugin.enabled { "online" } else { "offline" })>
                                                    <span class="status-dot"></span>
                                                    {if plugin.enabled { "Enabled" } else { "Disabled" }}
                                                </span>
                                            </td>
                                            <td>
                                                <div style="display: flex; gap: 0.5rem;">
                                                    <button
                                                        class=format!("btn {}", if plugin.enabled { "btn-secondary" } else { "btn-primary" })
                                                        on:click=move |_| {
                                                            let id = enable_id.clone();
                                                            let name = enable_name.clone();
                                                            let was_enabled = enable_enabled;
                                                            let notify_inner = notify_for_enable.clone();
                                                            spawn_local(async move {
                                                                let result = if was_enabled {
                                                                    ApiClient::disable_plugin(&id).await
                                                                } else {
                                                                    ApiClient::enable_plugin(&id).await
                                                                };
                                                                match result {
                                                                    Ok(_) => {
                                                                        let msg = format!("Plugin '{}' {}", name, if was_enabled { "disabled" } else { "enabled" });
                                                                        notify_inner(msg, if was_enabled { NotificationKind::Info } else { NotificationKind::Success });
                                                                        set_loading.set(true);
                                                                        if let Ok(p) = ApiClient::fetch_plugins().await {
                                                                            set_plugins.set(p);
                                                                        }
                                                                        set_loading.set(false);
                                                                    }
                                                                    Err(e) => notify_inner(format!("Failed: {}", e), NotificationKind::Error),
                                                                }
                                                            });
                                                        }
                                                    >
                                                        {if plugin.enabled { "Disable" } else { "Enable" }}
                                                    </button>
                                                    <button
                                                        class="btn btn-danger"
                                                        on:click=move |_| {
                                                            let id = uninstall_id.clone();
                                                            let name = uninstall_name.clone();
                                                            let notify_inner = notify_for_uninstall.clone();
                                                            let confirmed = web_sys::window()
                                                                .and_then(|w| w.confirm_with_message(&format!("Uninstall '{}'?", name)).ok())
                                                                .unwrap_or(false);
                                                            if confirmed {
                                                                spawn_local(async move {
                                                                    match ApiClient::uninstall_plugin(&id).await {
                                                                        Ok(_) => {
                                                                            notify_inner(format!("Plugin '{}' uninstalled", name), NotificationKind::Success);
                                                                            set_loading.set(true);
                                                                            if let Ok(p) = ApiClient::fetch_plugins().await {
                                                                                set_plugins.set(p);
                                                                            }
                                                                            set_loading.set(false);
                                                                        }
                                                                        Err(e) => notify_inner(format!("Failed: {}", e), NotificationKind::Error),
                                                                    }
                                                                });
                                                            }
                                                        }
                                                    >
                                                        "Uninstall"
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
            }}

            {if show_install_val {
                view! {
                    <div style="position: fixed; inset: 0; background: rgba(0,0,0,0.7); display: flex; align-items: center; justify-content: center; z-index: 1000;" on:click=move |_| set_show_install.set(false)>
                        <div class="card" style="width: 100%; max-width: 500px; margin: 1rem;">
                            <div class="card-header">
                                <h2>"Install Plugin"</h2>
                                <button class="btn btn-secondary" style="padding: 0.5rem 0.75rem;" on:click=move |_| set_show_install.set(false)>"✕"</button>
                            </div>
                            <div class="card-body">
                                <div class="form-group">
                                    <label>"Plugin URL"</label>
                                    <input
                                        class="input"
                                        placeholder="https://example.com/plugin.tar.gz"
                                        value={install_url_val}
                                        on:input=move |e| set_install_url.set(event_target_value(&e))
                                    />
                                    <p style="font-size: 0.75rem; color: #6b7280; margin-top: 0.5rem;">
                                        "Enter the URL to a plugin archive"
                                    </p>
                                </div>
                                <div style="display: flex; justify-content: flex-end; gap: 0.75rem; margin-top: 1.5rem;">
                                    <button class="btn btn-secondary" on:click=move |_| set_show_install.set(false)>"Cancel"</button>
                                    <button class="btn btn-primary" on:click=move |_| {
                                        let url = install_url.get();
                                        let notify = notify.clone();
                                        if !url.is_empty() {
                                            spawn_local(async move {
                                                match ApiClient::install_plugin(&url).await {
                                                    Ok(plugin) => {
                                                        notify(format!("Plugin '{}' installed", plugin.name), NotificationKind::Success);
                                                        set_show_install.set(false);
                                                        set_install_url.set(String::new());
                                                        set_loading.set(true);
                                                        if let Ok(p) = ApiClient::fetch_plugins().await {
                                                            set_plugins.set(p);
                                                        }
                                                        set_loading.set(false);
                                                    }
                                                    Err(e) => notify(format!("Failed: {}", e), NotificationKind::Error),
                                                }
                                            });
                                        } else {
                                            notify("Enter a URL".to_string(), NotificationKind::Warning);
                                        }
                                    }>"Install"</button>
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

fn get_plugin_icon(kind: &str) -> &'static str {
    match kind.to_lowercase().as_str() {
        "filter" | "message" => "💬",
        "storage" | "database" => "💾",
        "ai" | "llm" | "model" => "🤖",
        "auth" | "authentication" => "🔐",
        "webhook" | "integration" => "🔗",
        "analytics" | "metrics" => "📊",
        "tool" | "executable" => "🛠️",
        "channel" => "📡",
        _ => "📦",
    }
}
