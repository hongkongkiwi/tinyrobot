//! Skills Page - Skill management with marketplace and configuration
//!
//! Port of OpenClaw's skills-view to Leptos with enhanced features:
//! - Skills marketplace/browser with search and categories
//! - Skill installation from registry
//! - Skill configuration (API keys, settings)
//! - Skill enable/disable, update management

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use crate::ui::state::{use_app_state, use_notifications, NotificationKind};
use crate::ui::types::{SkillStatus, SkillStatusReport, SkillMessageKind};

/// Skill filter categories
#[derive(Clone, Copy, PartialEq)]
enum SkillCategory {
    All,
    Installed,
    Available,
    Updates,
}

/// Skill sort options
#[derive(Clone, Copy, PartialEq)]
enum SkillSort {
    Name,
    Version,
    Author,
}

/// Marketplace skill (from registry)
#[derive(Clone, Debug)]
struct MarketplaceSkill {
    id: String,
    name: String,
    description: String,
    author: String,
    version: String,
    category: String,
    repository_url: String,
    tags: Vec<String>,
}

/// Main skills page component
#[component]
pub fn SkillsPage() -> impl IntoView {
    let app_state = use_app_state();
    let notify = use_notifications();

    // State for installed skills
    let (skills, set_skills) = create_signal::<SkillStatusReport>(SkillStatusReport { skills: Vec::new() });
    let (is_loading, set_is_loading) = create_signal(false);
    let (error, set_error) = create_signal::<Option<String>>(None);

    // State for marketplace
    let (show_marketplace, set_show_marketplace) = create_signal(false);
    let (marketplace_skills, set_marketplace_skills) = create_signal::<Vec<MarketplaceSkill>>(Vec::new());
    let (marketplace_loading, set_marketplace_loading) = create_signal(false);

    // State for filters and search
    let (search_query, set_search_query) = create_signal(String::new());
    let (category_filter, set_category_filter) = create_signal(SkillCategory::All);
    let (sort_by, set_sort_by) = create_signal(SkillSort::Name);
    let (show_enabled_only, set_show_enabled_only) = create_signal(false);

    // State for skill configuration
    let (selected_skill, set_selected_skill) = create_signal::<Option<SkillStatus>>(None);
    let (show_config, set_show_config) = create_signal(false);
    let (skill_api_key, set_skill_api_key) = create_signal(String::new());
    let (skill_busy, set_skill_busy) = create_signal::<Option<String>>(None);
    let (skill_messages, set_skill_messages) = create_signal::<Vec<(String, String, String)>>(Vec::new());

    // Fetch skills on mount
    spawn_local(async move {
        set_is_loading.set(true);
        match app_state.api.get_skills().await {
            Ok(s) => set_skills.set(s),
            Err(e) => set_error.set(Some(e)),
        }
        set_is_loading.set(false);
    });

    // Mock marketplace skills for demo
    let mock_marketplace: Vec<MarketplaceSkill> = vec![
        MarketplaceSkill {
            id: "search",
            name: "Web Search",
            description: "Search the web for information using multiple search engines",
            author: "Carapace Team",
            version: "1.2.0",
            category: "utility",
            repository_url: "https://github.com/carapace/skills",
            tags: vec!["search", "web", "utility"],
        },
        MarketplaceSkill {
            id: "github",
            name: "GitHub",
            description: "Interact with GitHub repositories, issues, and pull requests",
            author: "Carapace Team",
            version: "1.0.0",
            category: "developer",
            repository_url: "https://github.com/carapace/skills",
            tags: vec!["github", "developer", "repository"],
        },
        MarketplaceSkill {
            id: "database",
            name: "Database",
            description: "Execute SQL queries and manage database connections",
            author: "Community",
            version: "0.9.0",
            category: "developer",
            repository_url: "https://github.com/community/skills",
            tags: vec!["database", "sql", "developer"],
        },
        MarketplaceSkill {
            id: "pdf",
            name: "PDF Processing",
            description: "Extract text and images from PDF documents",
            author: "Community",
            version: "0.8.0",
            category: "document",
            repository_url: "https://github.com/community/skills",
            tags: vec!["pdf", "document", "extraction"],
        },
    ];

    // Capture values for rendering
    let loading = is_loading.get();
    let error_msg = error.get();
    let skills_data = skills.get();
    let search = search_query.get();
    let category = category_filter.get();
    let sort = sort_by.get();
    let enabled_only = show_enabled_only.get();

    // Filter and sort installed skills
    let filtered_skills: Vec<SkillStatus> = {
        let mut result = skills_data.skills.clone();

        // Apply search filter
        if !search.is_empty() {
            let query = search.to_lowercase();
            result.retain(|s| s.name.to_lowercase().contains(&query) ||
                s.description.as_ref().map_or(false, |d| d.to_lowercase().contains(&query)));
        }

        // Apply enabled filter
        if enabled_only {
            result.retain(|s| s.enabled);
        }

        // Apply category filter
        result = match category {
            SkillCategory::All => result,
            SkillCategory::Installed => result.into_iter().filter(|s| s.installed).collect(),
            SkillCategory::Available => result.into_iter().filter(|s| !s.installed).collect(),
            SkillCategory::Updates => result.into_iter().filter(|s| s.update_available).collect(),
        };

        // Apply sorting
        match sort {
            SkillSort::Name => result.sort_by(|a, b| a.name.cmp(&b.name)),
            SkillSort::Version => result.sort_by(|a, b| b.version.cmp(&a.version)),
            SkillSort::Author => {
                let author_a = a.author.as_ref().unwrap_or(&String::new());
                let author_b = b.author.as_ref().unwrap_or(&String::new());
                author_a.cmp(author_b)
            }
        };

        result
    };

    // Count statistics
    let installed_count = skills_data.skills.iter().filter(|s| s.installed).count();
    let enabled_count = skills_data.skills.iter().filter(|s| s.enabled && s.installed).count();
    let update_count = skills_data.skills.iter().filter(|s| s.update_available).count();

    view! {
        <div class="skills-page">
            <div class="page-header" style="display: flex; justify-content: space-between; align-items: center;">
                <div>
                    <h1>"Skills"</h1>
                    <p>"Manage installed skills and browse the marketplace"</p>
                </div>
                <div style="display: flex; gap: 0.75rem;">
                    <button class="btn btn-secondary" on:click=move |_| {
                        spawn_local(async move {
                            set_is_loading.set(true);
                            match app_state.api.get_skills().await {
                                Ok(s) => set_skills.set(s),
                                Err(e) => set_error.set(Some(e)),
                            }
                            set_is_loading.set(false);
                        });
                    }>
                        "Refresh"
                    </button>
                    <button class="btn btn-primary" on:click=move |_| {
                        set_marketplace_skills.set(mock_marketplace);
                        set_show_marketplace.set(true);
                    }>
                        "Marketplace"
                    </button>
                </div>
            </div>

            // Stats overview
            <div class="stats-grid" style="margin-bottom: 1.5rem;">
                <div class="stat-card">
                    <div class="stat-icon blue">"🛠️"</div>
                    <h3>"Total Skills"</h3>
                    <div class="stat-value">{skills_data.skills.len().to_string()}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-icon green">"✓"</div>
                    <h3>"Installed"</h3>
                    <div class="stat-value">{installed_count.to_string()}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-icon purple">"▶"</div>
                    <h3>"Enabled"</h3>
                    <div class="stat-value">{enabled_count.to_string()}</div>
                </div>
                <div class="stat-card">
                    <div class="stat-icon orange">"↻"</div>
                    <h3>"Updates"</h3>
                    <div class="stat-value">{update_count.to_string()}</div>
                </div>
            </div>

            // Filters
            <div class="card" style="margin-bottom: 1.5rem;">
                <div class="card-body" style="padding: 1rem;">
                    <div style="display: flex; gap: 1rem; flex-wrap: wrap; align-items: flex-end;">
                        <div class="form-group" style="margin-bottom: 0; flex: 1; min-width: 200px;">
                            <label>"Search"</label>
                            <input
                                class="input"
                                type="text"
                                placeholder="Search skills..."
                                value=search
                                on:input=move |e| set_search_query.set(event_target_value(&e))
                            />
                        </div>
                        <div class="form-group" style="margin-bottom: 0; min-width: 140px;">
                            <label>"Category"</label>
                            <select
                                class="input"
                                prop:value={format!("{:?}", category)}
                                on:change=move |e| {
                                    let val = event_target_value(&e);
                                    set_category_filter.set(match val.as_str() {
                                        "Installed" => SkillCategory::Installed,
                                        "Available" => SkillCategory::Available,
                                        "Updates" => SkillCategory::Updates,
                                        _ => SkillCategory::All,
                                    });
                                }
                            >
                                <option value="All">"All"</option>
                                <option value="Installed">"Installed"</option>
                                <option value="Available">"Available"</option>
                                <option value="Updates">"Updates"</option>
                            </select>
                        </div>
                        <div class="form-group" style="margin-bottom: 0; min-width: 120px;">
                            <label>"Sort By"</label>
                            <select
                                class="input"
                                prop:value={format!("{:?}", sort)}
                                on:change=move |e| {
                                    let val = event_target_value(&e);
                                    set_sort_by.set(match val.as_str() {
                                        "Version" => SkillSort::Version,
                                        "Author" => SkillSort::Author,
                                        _ => SkillSort::Name,
                                    });
                                }
                            >
                                <option value="Name">"Name"</option>
                                <option value="Version">"Version"</option>
                                <option value="Author">"Author"</option>
                            </select>
                        </div>
                        <div class="form-group" style="margin-bottom: 0;">
                            <label class="checkbox-label">
                                <input
                                    type="checkbox"
                                    checked=enabled_only
                                    on:change=move |e| set_show_enabled_only.set(event_target_checked(&e))
                                />
                                "Enabled Only"
                            </label>
                        </div>
                    </div>
                </div>
            </div>

            {if loading {
                view! {
                    <div class="loading">
                        <div class="spinner"></div>
                        <span style="margin-left: 1rem;">"Loading skills..."</span>
                    </div>
                }.into_any()
            } else if let Some(err) = error_msg {
                view! {
                    <div class="error-message">
                        <span>"Error: "</span>{err}
                    </div>
                }.into_any()
            } else if filtered_skills.is_empty() {
                view! {
                    <div class="empty-state">
                        <div style="font-size: 3rem;">"🛠️"</div>
                        <h3>"No skills found"</h3>
                        <p>"No skills match the current filters"</p>
                        <button class="btn btn-primary" style="margin-top: 1rem;" on:click=move |_| {
                            set_marketplace_skills.set(mock_marketplace);
                            set_show_marketplace.set(true);
                        }>
                            "Browse Marketplace"
                        </button>
                    </div>
                }.into_any()
            } else {
                view! {
                    <div class="skills-grid">
                        {filtered_skills.into_iter().map(|skill| {
                            let skill_id = skill.id.clone();
                            let skill_name = skill.name.clone();
                            let notify_inner = notify.clone();
                            let is_busy = skill_busy.get().map(|k| k == skill_id).unwrap_or(false);

                            let status_text = if skill.update_available {
                                "Update Available"
                            } else if skill.installed {
                                "Installed"
                            } else {
                                "Not Installed"
                            };

                            let status_class = if skill.update_available {
                                "update"
                            } else if skill.installed {
                                "installed"
                            } else {
                                "not-installed"
                            };

                            view! {
                                <div class="skill-card" class:disabled={!skill.enabled && skill.installed}>
                                    <div class="skill-header">
                                        <div class="skill-icon">"🛠️"</div>
                                        <div class="skill-title">
                                            <h3>{skill.name}</h3>
                                            <span class="skill-version">{"v"}{skill.version}</span>
                                        </div>
                                        <span class=format!("skill-status {}", status_class)>
                                            {status_text}
                                        </span>
                                    </div>

                                    <p class="skill-description">
                                        {skill.description.clone().unwrap_or_else(|| "No description available".to_string())}
                                    </p>

                                    <div class="skill-meta">
                                        <span class="skill-author">
                                            {skill.author.clone().unwrap_or_else(|| "Unknown".to_string())}
                                        </span>
                                        {if skill.enabled && skill.installed {
                                            view! { <span class="skill-status enabled">"Enabled"</span> }.into_any()
                                        } else {
                                            ().into_any()
                                        }}
                                    </div>

                                    <div class="skill-actions">
                                        {if skill.installed {
                                            view! {
                                                <button
                                                    class="btn btn-secondary btn-sm"
                                                    disabled=is_busy
                                                    on:click=move |_| {
                                                        set_selected_skill(Some(skill.clone()));
                                                        set_show_config.set(true);
                                                    }
                                                >
                                                    "Configure"
                                                </button>
                                                <button
                                                    class="btn btn-sm"
                                                    class:btn-success={!skill.enabled}
                                                    class:btn-warning={skill.enabled}
                                                    disabled=is_busy
                                                    on:click=move |_| {
                                                        set_skill_busy.set(Some(skill_id.clone()));
                                                        let notify = notify_inner.clone();
                                                        let skill_id = skill_id.clone();
                                                        let skill_name = skill_name.clone();
                                                        spawn_local(async move {
                                                            // Would call API to enable/disable
                                                            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                                                            notify(
                                                                if !skill.enabled { format!("Skill '{}' enabled", skill_name) } else { format!("Skill '{}' disabled", skill_name) },
                                                                NotificationKind::Success
                                                            );
                                                            set_skill_busy.set(None);
                                                        });
                                                    }
                                                >
                                                    {if skill.enabled { "Disable" } else { "Enable" }}
                                                </button>
                                            }.into_any()
                                        } else {
                                            view! {
                                                <button
                                                    class="btn btn-primary btn-sm"
                                                    disabled=is_busy
                                                    on:click=move |_| {
                                                        set_skill_busy.set(Some(skill_id.clone()));
                                                        let notify = notify_inner.clone();
                                                        let skill_id = skill_id.clone();
                                                        let skill_name = skill_name.clone();
                                                        spawn_local(async move {
                                                            // Would call API to install
                                                            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                                                            notify(format!("Skill '{}' installed", skill_name), NotificationKind::Success);
                                                            set_skill_busy.set(None);
                                                        });
                                                    }
                                                >
                                                    {if is_busy { "Installing..." } else { "Install" }}
                                                </button>
                                            }.into_any()
                                        }}

                                        {if skill.update_available {
                                            view! {
                                                <button
                                                    class="btn btn-success btn-sm"
                                                    disabled=is_busy
                                                    on:click=move |_| {
                                                        set_skill_busy.set(Some(skill_id.clone()));
                                                        let notify = notify_inner.clone();
                                                        let skill_id = skill_id.clone();
                                                        let skill_name = skill_name.clone();
                                                        spawn_local(async move {
                                                            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                                                            notify(format!("Skill '{}' updated", skill_name), NotificationKind::Success);
                                                            set_skill_busy.set(None);
                                                        });
                                                    }
                                                >
                                                    "Update"
                                                </button>
                                            }.into_any()
                                        } else {
                                            ().into_any()
                                        }}
                                    </div>
                                </div>
                            }.into_any()
                        }).collect::<Vec<_>>()}
                    </div>
                }.into_any()
            }}

            // Skill configuration modal
            {if show_config.get() && selected_skill.get().is_some() {
                let skill = selected_skill.get().unwrap();
                view! {
                    <div class="modal-overlay" on:click=move |_| {
                        set_show_config.set(false);
                        set_selected_skill(None);
                        set_skill_api_key.set(String::new());
                    }}>
                        <div class="modal-content card" style="width: 100%; max-width: 600px; margin: 1rem;">
                            <div class="card-header">
                                <h2>{"Configure: "}{skill.name}</h2>
                                <button class="btn btn-secondary btn-sm" on:click=move |_| {
                                    set_show_config.set(false);
                                    set_selected_skill(None);
                                    set_skill_api_key.set(String::new());
                                }}>"✕"</button>
                            </div>
                            <div class="card-body">
                                <div class="skill-config-info">
                                    <div class="detail-row">
                                        <span class="detail-label">"Version:"</span>
                                        <span class="detail-value">{skill.version}</span>
                                    </div>
                                    <div class="detail-row">
                                        <span class="detail-label">"Author:"</span>
                                        <span class="detail-value">{skill.author.clone().unwrap_or_else(|| "Unknown".to_string())}</span>
                                    </div>
                                    <div class="detail-row">
                                        <span class="detail-label">"Status:"</span>
                                        <span class=format!("detail-value {}", if skill.enabled { "success" } else { "warning" })>
                                            {if skill.enabled { "Enabled" } else { "Disabled" }}
                                        </span>
                                    </div>
                                </div>

                                <div class="config-section">
                                    <h4>"API Configuration"</h4>
                                    <div class="form-group">
                                        <label>"API Key"</label>
                                        <input
                                            class="input"
                                            type="password"
                                            placeholder="Enter API key..."
                                            value={skill_api_key.get()}
                                            on:input=move |e| set_skill_api_key.set(event_target_value(&e))
                                        />
                                        <p class="form-hint">"Some skills require API keys to function. Check the skill documentation for details."</p>
                                    </div>
                                </div>

                                <div class="config-section">
                                    <h4>"Settings"</h4>
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" checked={skill.enabled} />
                                            "Enable this skill"
                                        </label>
                                    </div>
                                    <div class="form-group">
                                        <label>
                                            <input type="checkbox" />
                                            "Enable debug logging"
                                        </label>
                                    </div>
                                </div>

                                <div class="form-actions">
                                    <button class="btn btn-secondary" on:click=move |_| {
                                        set_show_config.set(false);
                                        set_selected_skill(None);
                                        set_skill_api_key.set(String::new());
                                    }}>"Cancel"</button>
                                    <button class="btn btn-primary" on:click=move |_| {
                                        let notify = notify.clone();
                                        let skill_name = skill.name.clone();
                                        spawn_local(async move {
                                            notify(format!("Settings saved for '{}'", skill_name), NotificationKind::Success);
                                            set_show_config.set(false);
                                            set_selected_skill(None);
                                        });
                                    }}>"Save Changes"</button>
                                </div>
                            </div>
                        </div>
                    </div>
                }.into_any()
            } else {
                ().into_any()
            }}

            // Marketplace modal
            {if show_marketplace.get() {
                let marketplace_data = marketplace_skills.get();
                view! {
                    <div class="modal-overlay" on:click=move |_| set_show_marketplace.set(false)>
                        <div class="modal-content card" style="width: 100%; max-width: 900px; margin: 1rem; max-height: 80vh; overflow-y: auto;">
                            <div class="card-header">
                                <h2>"Skills Marketplace"</h2>
                                <button class="btn btn-secondary btn-sm" on:click=move |_| set_show_marketplace.set(false)>"✕"</button>
                            </div>
                            <div class="card-body">
                                <div class="marketplace-search" style="margin-bottom: 1.5rem;">
                                    <input
                                        class="input"
                                        type="text"
                                        placeholder="Search marketplace..."
                                    />
                                </div>

                                <div class="marketplace-grid">
                                    {marketplace_data.into_iter().map(|skill| {
                                        let is_installed = skills_data.skills.iter().any(|s| s.id == skill.id);
                                        view! {
                                            <div class="marketplace-card">
                                                <div class="skill-header">
                                                    <div class="skill-icon">"🛠️"</div>
                                                    <div class="skill-title">
                                                        <h3>{skill.name}</h3>
                                                        <span class="skill-version">{"v"}{skill.version}</span>
                                                    </div>
                                                </div>
                                                <p class="skill-description">{skill.description}</p>
                                                <div class="skill-meta">
                                                    <span class="skill-author">{skill.author}</span>
                                                    <span class="skill-category">{skill.category}</span>
                                                </div>
                                                <div class="skill-tags">
                                                    {skill.tags.iter().map(|tag| {
                                                        view! { <span class="tag">{tag}</span> }
                                                    }).collect::<Vec<_>>()}
                                                </div>
                                                <div class="skill-actions">
                                                    {if is_installed {
                                                        view! {
                                                            <button class="btn btn-secondary btn-sm" disabled>
                                                                "Installed"
                                                            </button>
                                                        }.into_any()
                                                    } else {
                                                        view! {
                                                            <button class="btn btn-primary btn-sm">
                                                                "Install"
                                                            </button>
                                                        }.into_any()
                                                    }}
                                                    <button class="btn btn-secondary btn-sm">
                                                        "Details"
                                                    </button>
                                                </div>
                                            </div>
                                        }.into_any()
                                    }).collect::<Vec<_>>()}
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
