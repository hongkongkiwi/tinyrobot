// Credentials page - Credential management

use leptos::prelude::*;

/// Main credentials page component
#[component]
pub fn CredentialsPage() -> impl IntoView {
    view! {
        <div class="credentials-page">
            <div class="page-header">
                <h1>"Credentials"</h1>
                <p>"Manage API keys and authentication credentials"</p>
            </div>

            <div class="card">
                <div class="card-header">
                    <h2>"Stored Credentials"</h2>
                    <button class="btn btn-primary">"+ Add Credential"</button>
                </div>
                <div class="card-body">
                    <div class="empty-state">
                        <div style="font-size: 3rem;">"🔐"</div>
                        <h3>"No credentials stored"</h3>
                        <p>"Credentials are stored securely in your system's keychain"</p>
                        <div style="margin-top: 1.5rem; text-align: left; max-width: 500px;">
                            <div class="card" style="margin-bottom: 1rem;">
                                <div class="card-body">
                                    <h4 style="margin-bottom: 0.5rem;">"Secure Storage"</h4>
                                    <p style="color: #6b7280; font-size: 0.875rem;">
                                        "Tinyrobot uses your system's secure keychain for storing credentials:"
                                    </p>
                                    <ul style="color: #6b7280; font-size: 0.875rem; margin-top: 0.5rem; padding-left: 1.5rem;">
                                        <li>"macOS: Keychain"</li>
                                        <li>"Linux: Secret Service (GNOME Keyring)"</li>
                                        <li>"Windows: Credential Manager"</li>
                                    </ul>
                                </div>
                            </div>
                            <div class="card">
                                <div class="card-body">
                                    <h4 style="margin-bottom: 0.5rem;">"Supported Backends"</h4>
                                    <p style="color: #6b7280; font-size: 0.875rem;">
                                        "Configure additional credential backends in your config file:"
                                    </p>
                                    <ul style="color: #6b7280; font-size: 0.875rem; margin-top: 0.5rem; padding-left: 1.5rem;">
                                        <li>"AWS Secrets Manager"</li>
                                        <li>"Azure Key Vault"</li>
                                        <li>"HashiCorp Vault"</li>
                                        <li>"Pass (GPG-based)"</li>
                                        <li>"KeepassXC"</li>
                                    </ul>
                                </div>
                            </div>
                        </div>
                    </div>
                </div>
            </div>
        </div>
    }
}
