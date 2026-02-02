// Config page - Configuration management

use leptos::prelude::*;

/// Main config page component
#[component]
pub fn ConfigPage() -> impl IntoView {
    view! {
        <div class="config-page">
            <div class="page-header">
                <h1>"Configuration"</h1>
                <p>"Edit system configuration"</p>
            </div>

            <div class="card">
                <div class="card-header">
                    <h2>"Config Editor"</h2>
                    <div style="display: flex; gap: 0.5rem;">
                        <button class="btn btn-secondary">"Validate"</button>
                        <button class="btn btn-primary">"Save Changes"</button>
                    </div>
                </div>
                <div class="card-body">
                    <div class="empty-state">
                        <div style="font-size: 3rem;">"⚙️"</div>
                        <h3>"Configuration Editor"</h3>
                        <p>"Edit your tinyrobot configuration file directly"</p>
                        <div style="margin-top: 1.5rem; text-align: left; max-width: 600px;">
                            <div class="form-group">
                                <label>"Configuration (JSON5)"</label>
                                <textarea
                                    class="input"
                                    style="min-height: 300px; font-family: monospace;"
                                    placeholder="{\n  // Your configuration here\n}"
                                ></textarea>
                            </div>
                        </div>
                    </div>
                </div>
            </div>

            <div class="section" style="margin-top: 2rem;">
                <h2 class="section-title">"Configuration Guide"</h2>
                <div class="grid-2">
                    <div class="card">
                        <div class="card-body">
                            <h3 style="margin-bottom: 1rem;">"Basic Settings"</h3>
                            <p style="color: #6b7280; font-size: 0.875rem;">
                                "Configure basic settings like server bind address, log level, and system paths."
                            </p>
                        </div>
                    </div>
                    <div class="card">
                        <div class="card-body">
                            <h3 style="margin-bottom: 1rem;">"Channels"</h3>
                            <p style="color: #6b7280; font-size: 0.875rem;">
                                "Configure messaging channels with credentials and bot tokens."
                            </p>
                        </div>
                    </div>
                    <div class="card">
                        <div class="card-body">
                            <h3 style="margin-bottom: 1rem;">"Plugins"</h3>
                            <p style="color: #6b7280; font-size: 0.875rem;">
                                "Manage enabled plugins and their individual configurations."
                            </p>
                        </div>
                    </div>
                    <div class="card">
                        <div class="card-body">
                            <h3 style="margin-bottom: 1rem;">"Security"</h3>
                            <p style="color: #6b7280; font-size: 0.875rem;">
                                "Configure authentication, rate limiting, and security settings."
                            </p>
                        </div>
                    </div>
                </div>
            </div>
        </div>
    }
}
