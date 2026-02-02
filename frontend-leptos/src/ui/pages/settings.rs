// Settings page - Application settings

use leptos::prelude::*;

/// Main settings page component
#[component]
pub fn SettingsPage() -> impl IntoView {
    view! {
        <div class="settings-page">
            <div class="page-header">
                <h1>"Settings"</h1>
                <p>"Configure the admin UI and preferences"</p>
            </div>

            <div class="grid-2">
                <div class="card">
                    <div class="card-header">
                        <h2>"General"</h2>
                    </div>
                    <div class="card-body">
                        <div class="form-group">
                            <label>"Theme"</label>
                            <select class="input">
                                <option>"Dark (default)"</option>
                                <option>"Light"</option>
                                <option>"System"</option>
                            </select>
                        </div>
                        <div class="form-group">
                            <label>"Language"</label>
                            <select class="input">
                                <option>"English"</option>
                                <option>"Japanese"</option>
                                <option>"Chinese"</option>
                            </select>
                        </div>
                        <div class="form-group">
                            <label>"Timezone"</label>
                            <select class="input">
                                <option>"UTC"</option>
                                <option>"Asia/Tokyo"</option>
                                <option>"America/New_York"</option>
                            </select>
                        </div>
                    </div>
                </div>

                <div class="card">
                    <div class="card-header">
                        <h2>"API Settings"</h2>
                    </div>
                    <div class="card-body">
                        <div class="form-group">
                            <label>"API Base URL"</label>
                            <input class="input" placeholder="http://localhost:8080/control" value="/control" />
                        </div>
                        <div class="form-group">
                            <label>"Auto-refresh Interval"</label>
                            <select class="input">
                                <option value="0">"Disabled"</option>
                                <option value="5">"5 seconds"</option>
                                <option value="30">"30 seconds"</option>
                                <option value="60">"1 minute"</option>
                            </select>
                        </div>
                        <div class="form-group">
                            <label>
                                <input type="checkbox" checked />
                                "Enable WebSocket for real-time updates"
                            </label>
                        </div>
                    </div>
                </div>

                <div class="card">
                    <div class="card-header">
                        <h2>"Notifications"</h2>
                    </div>
                    <div class="card-body">
                        <div class="form-group">
                            <label>
                                <input type="checkbox" checked />
                                "Show desktop notifications"
                            </label>
                        </div>
                        <div class="form-group">
                            <label>
                                <input type="checkbox" checked />
                                "Play sound on errors"
                            </label>
                        </div>
                        <div class="form-group">
                            <label>
                                <input type="checkbox" />
                                "Show notification for successful operations"
                            </label>
                        </div>
                    </div>
                </div>

                <div class="card">
                    <div class="card-header">
                        <h2>"Appearance"</h2>
                    </div>
                    <div class="card-body">
                        <div class="form-group">
                            <label>"Dashboard Layout"</label>
                            <select class="input">
                                <option>"Compact"</option>
                                <option>"Comfortable"</option>
                                <option>"Expanded"</option>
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
            </div>

            <div style="margin-top: 2rem; display: flex; justify-content: flex-end; gap: 1rem;">
                <button class="btn btn-secondary">"Reset to Defaults"</button>
                <button class="btn btn-primary">"Save Settings"</button>
            </div>
        </div>
    }
}
