// Settings page - Gateway, Model, and Security configuration
//
// Enhanced settings page based on OpenClaw UI patterns:
// - Gateway settings (bind, port, control UI)
// - Model configuration (providers, defaults)
// - Security settings (auth, tokens, device pairing)
// - UI preferences

use leptos::prelude::*;

/// Settings tabs
#[derive(Clone, Copy, PartialEq)]
enum SettingsTab {
    General,
    Gateway,
    Model,
    Security,
    Appearance,
}

/// Main settings page component
#[component]
pub fn SettingsPage() -> impl IntoView {
    let (active_tab, set_active_tab) = create_signal(SettingsTab::General);
    let (gateway_url, set_gateway_url) = create_signal("ws://localhost:18789".to_string());
    let (gateway_bind, set_gateway_bind) = create_signal("localhost".to_string());
    let (gateway_port, set_gateway_port) = create_signal("18789".to_string());
    let (control_ui_path, set_control_ui_path) = create_signal("/".to_string());
    let (auth_mode, set_auth_mode) = create_signal("token".to_string());
    let (token, set_token) = create_signal(String::new());
    let (allow_tailscale, set_allow_tailscale) = create_signal(true);
    let (model_provider, set_model_provider) = create_signal("anthropic".to_string());
    let (model_name, set_model_name) = create_signal("claude-sonnet-4".to_string());
    let (temperature, set_temperature) = create_signal(0.7);
    let (max_tokens, set_max_tokens) = create_signal(4096);
    let (theme, set_theme) = create_signal("dark".to_string());
    let (language, set_language) = create_signal("en".to_string());
    let (auto_refresh, set_auto_refresh) = create_signal(true);
    let (refresh_interval, set_refresh_interval) = create_signal(30);

    let current_tab = active_tab.get();

    view! {
        <div class="settings-page">
            <div class="page-header">
                <h1>"Settings"</h1>
                <p>"Configure gateway, models, and security settings"</p>
            </div>

            <div class="settings-layout">
                // Settings navigation
                <div class="settings-nav">
                    <button
                        class=move || format!("settings-nav-item {}", if current_tab == SettingsTab::General { "active" } else { "" })
                        on:click=move |_| set_active_tab.set(SettingsTab::General)
                    >
                        <span class="nav-icon">"⚙️"</span>
                        <span class="nav-label">"General"</span>
                    </button>
                    <button
                        class=move || format!("settings-nav-item {}", if current_tab == SettingsTab::Gateway { "active" } else { "" })
                        on:click=move |_| set_active_tab.set(SettingsTab::Gateway)
                    >
                        <span class="nav-icon">"🌐"</span>
                        <span class="nav-label">"Gateway"</span>
                    </button>
                    <button
                        class=move || format!("settings-nav-item {}", if current_tab == SettingsTab::Model { "active" } else { "" })
                        on:click=move |_| set_active_tab.set(SettingsTab::Model)
                    >
                        <span class="nav-icon">"🤖"</span>
                        <span class="nav-label">"Model"</span>
                    </button>
                    <button
                        class=move || format!("settings-nav-item {}", if current_tab == SettingsTab::Security { "active" } else { "" })
                        on:click=move |_| set_active_tab.set(SettingsTab::Security)
                    >
                        <span class="nav-icon">"🔒"</span>
                        <span class="nav-label">"Security"</span>
                    </button>
                    <button
                        class=move || format!("settings-nav-item {}", if current_tab == SettingsTab::Appearance { "active" } else { "" })
                        on:click=move |_| set_active_tab.set(SettingsTab::Appearance)
                    >
                        <span class="nav-icon">"🎨"</span>
                        <span class="nav-label">"Appearance"</span>
                    </button>
                </div>

                // Settings content
                <div class="settings-content">
                    {match current_tab {
                        SettingsTab::General => view! {
                            <div class="card">
                                <div class="card-header">
                                    <h2>"General Settings"</h2>
                                </div>
                                <div class="card-body">
                                    <div class="form-group">
                                        <label>"Language"</label>
                                        <select class="input" prop:value=language on:change=move |e| set_language.set(event_target_value(&e))>
                                            <option value="en">"English"</option>
                                            <option value="ja">"Japanese"</option>
                                            <option value="zh">"Chinese"</option>
                                            <option value="ko">"Korean"</option>
                                        </select>
                                    </div>
                                    <div class="form-group">
                                        <label>"Timezone"</label>
                                        <select class="input">
                                            <option value="UTC">"UTC"</option>
                                            <option value="America/New_York">"America/New_York"</option>
                                            <option value="America/Los_Angeles">"America/Los_Angeles"</option>
                                            <option value="Europe/London">"Europe/London"</option>
                                            <option value="Asia/Tokyo">"Asia/Tokyo"</option>
                                            <option value="Asia/Shanghai">"Asia/Shanghai"</option>
                                        </select>
                                    </div>
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" checked=auto_refresh on:change=move |e| set_auto_refresh.set(event_target_checked(&e)) />
                                            "Auto-refresh data"
                                        </label>
                                    </div>
                                    {if auto_refresh.get() {
                                        view! {
                                            <div class="form-group">
                                                <label>"Refresh Interval (seconds)"</label>
                                                <input
                                                    class="input"
                                                    type="number"
                                                    min="5"
                                                    max="300"
                                                    prop:value=refresh_interval
                                                    on:input=move |e| set_refresh_interval.set(event_target_value(&e).parse().unwrap_or(30))
                                                />
                                            </div>
                                        }.into_any()
                                    } else {
                                        ().into_any()
                                    }}
                                </div>
                            </div>
                        }.into_any(),
                        SettingsTab::Gateway => view! {
                            <div class="card">
                                <div class="card-header">
                                    <h2>"Gateway Settings"</h2>
                                </div>
                                <div class="card-body">
                                    <div class="form-group">
                                        <label>"Bind Address"</label>
                                        <select class="input" prop:value=gateway_bind on:change=move |e| set_gateway_bind.set(event_target_value(&e))>
                                            <option value="localhost">"localhost"</option>
                                            <option value="127.0.0.1">"127.0.0.1"</option>
                                            <option value="0.0.0.0">"All interfaces (0.0.0.0)"</option>
                                            <option value="tailnet">"Tailnet"</option>
                                        </select>
                                        <p class="form-hint">"Network interface to bind the gateway to"</p>
                                    </div>
                                    <div class="form-group">
                                        <label>"Port"</label>
                                        <input
                                            class="input"
                                            type="number"
                                            min="1024"
                                            max="65535"
                                            prop:value=gateway_port
                                            on:input=move |e| set_gateway_port.set(event_target_value(&e))
                                        />
                                    </div>
                                    <div class="form-group">
                                        <label>"Control UI Base Path"</label>
                                        <input
                                            class="input"
                                            prop:value=control_ui_path
                                            on:input=move |e| set_control_ui_path.set(event_target_value(&e))
                                        />
                                        <p class="form-hint">"Base path for the Control UI (e.g., '/' or '/admin')"</p>
                                    </div>
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" />
                                            "Enable Tailscale Serve"
                                        </label>
                                        <p class="form-hint">"Automatically configure Tailscale to serve the Control UI"</p>
                                    </div>
                                </div>
                            </div>

                            <div class="card" style="margin-top: 1.5rem;">
                                <div class="card-header">
                                    <h2>"Connection Settings"</h2>
                                </div>
                                <div class="card-body">
                                    <div class="form-group">
                                        <label>"Gateway URL (for UI)"</label>
                                        <input
                                            class="input"
                                            prop:value=gateway_url
                                            on:input=move |e| set_gateway_url.set(event_target_value(&e))
                                        />
                                        <p class="form-hint">"WebSocket URL for connecting to the gateway"</p>
                                    </div>
                                    <div class="form-group">
                                        <label>"Connection Timeout (seconds)"</label>
                                        <input class="input" type="number" min="5" max="60" value="30" />
                                    </div>
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" checked />
                                            "Auto-reconnect on disconnect"
                                        </label>
                                    </div>
                                </div>
                            </div>
                        }.into_any(),
                        SettingsTab::Model => view! {
                            <div class="card">
                                <div class="card-header">
                                    <h2>"Model Configuration"</h2>
                                </div>
                                <div class="card-body">
                                    <div class="form-group">
                                        <label>"Default Provider"</label>
                                        <select class="input" prop:value=model_provider on:change=move |e| set_model_provider.set(event_target_value(&e))>
                                            <option value="anthropic">"Anthropic"</option>
                                            <option value="openai">"OpenAI"</option>
                                            <option value="google">"Google"</option>
                                            <option value="deepseek">"DeepSeek"</option>
                                            <option value="groq">"Groq"</option>
                                            <option value="local">"Local (Ollama)"</option>
                                        </select>
                                    </div>
                                    <div class="form-group">
                                        <label>"Model Name"</label>
                                        <input
                                            class="input"
                                            prop:value=model_name
                                            on:input=move |e| set_model_name.set(event_target_value(&e))
                                        />
                                        <p class="form-hint">"Default model for agents (e.g., claude-sonnet-4, gpt-4o)"</p>
                                    </div>
                                    <div class="form-group">
                                        <label>"Temperature"</label>
                                        <div style="display: flex; align-items: center; gap: 1rem;">
                                            <input
                                                class="input"
                                                type="range"
                                                min="0"
                                                max="2"
                                                step="0.1"
                                                prop:value=temperature
                                                on:input=move |e| set_temperature.set(event_target_value(&e).parse().unwrap_or(0.7))
                                            />
                                            <span class="value-display">{temperature.get()}</span>
                                        </div>
                                        <p class="form-hint">"Response creativity (0 = focused, 2 = creative)"</p>
                                    </div>
                                    <div class="form-group">
                                        <label>"Max Tokens"</label>
                                        <input
                                            class="input"
                                            type="number"
                                            min="256"
                                            max="128000"
                                            prop:value=max_tokens
                                            on:input=move |e| set_max_tokens.set(event_target_value(&e).parse().unwrap_or(4096))
                                        />
                                    </div>
                                </div>
                            </div>

                            <div class="card" style="margin-top: 1.5rem;">
                                <div class="card-header">
                                    <h2>"Thinking Settings"</h2>
                                </div>
                                <div class="card-body">
                                    <div class="form-group">
                                        <label>"Default Thinking Level"</label>
                                        <select class="input">
                                            <option value="">"Inherit"</option>
                                            <option value="off">"Off"</option>
                                            <option value="minimal">"Minimal"</option>
                                            <option value="low">"Low"</option>
                                            <option value="medium">"Medium"</option>
                                            <option value="high">"High"</option>
                                        </select>
                                    </div>
                                    <div class="form-group">
                                        <label>"Default Reasoning Level"</label>
                                        <select class="input">
                                            <option value="">"Inherit"</option>
                                            <option value="off">"Off"</option>
                                            <option value="on">"On"</option>
                                            <option value="stream">"Stream"</option>
                                        </select>
                                    </div>
                                </div>
                            </div>
                        }.into_any(),
                        SettingsTab::Security => view! {
                            <div class="card">
                                <div class="card-header">
                                    <h2>"Authentication"</h2>
                                </div>
                                <div class="card-body">
                                    <div class="form-group">
                                        <label>"Authentication Mode"</label>
                                        <select class="input" prop:value=auth_mode on:change=move |e| set_auth_mode.set(event_target_value(&e))>
                                            <option value="token">"Token"</option>
                                            <option value="password">"Password"</option>
                                            <option value="none">"None (Not Recommended)"</option>
                                        </select>
                                    </div>
                                    {if auth_mode.get() == "token" {
                                        view! {
                                            <div class="form-group">
                                                <label>"Gateway Token"</label>
                                                <input
                                                    class="input"
                                                    type="password"
                                                    placeholder="Enter your gateway token..."
                                                    prop:value=token
                                                    on:input=move |e| set_token.set(event_target_value(&e))
                                                />
                                                <p class="form-hint">"Token from gateway.auth.token or OPENCLAW_GATEWAY_TOKEN"</p>
                                            </div>
                                        }.into_any()
                                    } else if auth_mode.get() == "password" {
                                        view! {
                                            <div class="form-group">
                                                <label>"Gateway Password"</label>
                                                <input
                                                    class="input"
                                                    type="password"
                                                    placeholder="Enter your gateway password..."
                                                />
                                            </div>
                                        }.into_any()
                                    } else {
                                        ().into_any()
                                    }}
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" checked=allow_tailscale on:change=move |e| set_allow_tailscale.set(event_target_checked(&e)) />
                                            "Allow Tailscale Identity Auth"
                                        </label>
                                        <p class="form-hint">"Allow authentication via Tailscale identity headers when connecting via Tailscale"</p>
                                    </div>
                                </div>
                            </div>

                            <div class="card" style="margin-top: 1.5rem;">
                                <div class="card-header">
                                    <h2>"Device Management"</h2>
                                </div>
                                <div class="card-body">
                                    <p class="card-sub">"Approved devices for Control UI access"</p>
                                    <div class="device-list">
                                        <div class="device-item">
                                            <div class="device-info">
                                                <span class="device-name">"This Device"</span>
                                                <span class="device-meta">"Approved - Current session"</span>
                                            </div>
                                            <span class="status-badge online">"Active"</span>
                                        </div>
                                    </div>
                                    <div class="form-group" style="margin-top: 1rem;">
                                        <button class="btn btn-secondary">"Revoke All Devices"</button>
                                        <button class="btn btn-secondary">"View Pairing Requests"</button>
                                    </div>
                                </div>
                            </div>

                            <div class="card" style="margin-top: 1.5rem;">
                                <div class="card-header">
                                    <h2>"Security Options"</h2>
                                </div>
                                <div class="card-body">
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" />
                                            "Require device pairing for new devices"
                                        </label>
                                        <p class="form-hint">"New browser/devices require approval before connecting"</p>
                                    </div>
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" />
                                            "Enable device identity verification"
                                        </label>
                                    </div>
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" />
                                            "Block insecure contexts (non-HTTPS)"
                                        </label>
                                    </div>
                                </div>
                            </div>
                        }.into_any(),
                        SettingsTab::Appearance => view! {
                            <div class="card">
                                <div class="card-header">
                                    <h2>"Appearance"</h2>
                                </div>
                                <div class="card-body">
                                    <div class="form-group">
                                        <label>"Theme"</label>
                                        <select class="input" prop:value=theme on:change=move |e| set_theme.set(event_target_value(&e))>
                                            <option value="dark">"Dark (Default)"</option>
                                            <option value="light">"Light"</option>
                                            <option value="system">"System"</option>
                                        </select>
                                    </div>
                                    <div class="form-group">
                                        <label>"Dashboard Layout"</label>
                                        <select class="input">
                                            <option value="comfortable">"Comfortable"</option>
                                            <option value="compact">"Compact"</option>
                                            <option value="expanded">"Expanded"</option>
                                        </select>
                                    </div>
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" checked />
                                            "Show tooltips"
                                        </label>
                                    </div>
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" checked />
                                            "Animate transitions"
                                        </label>
                                    </div>
                                </div>
                            </div>
                        }.into_any(),
                    }}

                    // Save actions
                    <div style="margin-top: 2rem; display: flex; justify-content: flex-end; gap: 1rem;">
                        <button class="btn btn-secondary">"Reset to Defaults"</button>
                        <button class="btn btn-primary">"Save Settings"</button>
                    </div>
                </div>
            </div>
        </div>
    }
}
