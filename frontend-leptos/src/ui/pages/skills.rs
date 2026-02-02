//! Skills Page - Skill management
//!
//! Port of OpenClaw's skills-view to Leptos

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use crate::ui::state::use_app_state;
use crate::ui::types::SkillStatusReport;

#[component]
pub fn SkillsPage() -> impl IntoView {
    let app_state = use_app_state();

    // Use simple signals instead of use_resource
    let (skills, set_skills) = create_signal::<SkillStatusReport>(SkillStatusReport { skills: Vec::new() });
    let (is_loading, set_is_loading) = create_signal(false);
    let (error, set_error) = create_signal::<Option<String>>(None);

    // Fetch skills on mount
    spawn_local(async move {
        set_is_loading.set(true);
        match app_state.api.get_skills().await {
            Ok(s) => set_skills.set(s),
            Err(e) => set_error.set(Some(e)),
        }
        set_is_loading.set(false);
    });

    // Search/filter
    let (search_query, set_search_query) = create_signal(String::new());
    let (show_enabled_only, set_show_enabled_only) = create_signal(false);

    // Capture values for rendering
    let loading = is_loading.get();
    let error_msg = error.get();
    let skills_data = skills.get();
    let search = search_query.get();
    let enabled_only = show_enabled_only.get();

    // Filter skills
    let filtered_skills: Vec<_> = {
        let mut result = skills_data.skills.clone();
        if !search.is_empty() {
            let query = search.to_lowercase();
            result.retain(|s| s.name.to_lowercase().contains(&query) ||
                s.description.as_ref().map_or(false, |d| d.to_lowercase().contains(&query)));
        }
        if enabled_only {
            result.retain(|s| s.enabled);
        }
        result
    };

    view! {
        <div class="skills-page">
            <div class="page-header">
                <h2>"Skills"</h2>
            </div>

            <div class="filters">
                <div class="search-box">
                    <input
                        type="text"
                        placeholder="Search skills..."
                        value=search
                        on:input=move |e| set_search_query.set(event_target_value(&e))
                    />
                </div>
                <label class="checkbox-filter">
                    <input
                        type="checkbox"
                        checked=enabled_only
                        on:change=move |e| set_show_enabled_only.set(event_target_checked(&e))
                    />
                    "Enabled only"
                </label>
            </div>

            {if loading {
                view! { <div class="loading">"Loading skills..."</div> }.into_any()
            } else if let Some(err) = error_msg {
                view! { <div class="error">{err}</div> }.into_any()
            } else {
                view! {
                    <div class="skills-grid">
                        {filtered_skills.into_iter().map(|skill| {
                            let installed_text = if skill.installed { "Installed" } else { "Not Installed" };
                            let installed_class = if skill.installed { "installed" } else { "not-installed" };
                            view! {
                                <div class="skill-card" class:disabled=!skill.enabled>
                                    <div class="skill-header">
                                        <h3>{skill.name}</h3>
                                        <span class="skill-version">{"v"}{skill.version}</span>
                                    </div>
                                    <p class="skill-description">
                                        {skill.description.unwrap_or_default()}
                                    </p>
                                    <div class="skill-meta">
                                        <span class="skill-author">
                                            {skill.author.unwrap_or_else(|| "Unknown".to_string())}
                                        </span>
                                        <span class=format!("skill-status {}", installed_class)>
                                            {installed_text}
                                        </span>
                                        {if skill.update_available {
                                            view! { <span class="skill-status update">"Update Available"</span> }.into_any()
                                        } else {
                                            ().into_any()
                                        }}
                                    </div>
                                    <div class="skill-actions">
                                        <button disabled=!skill.installed>
                                            {if skill.enabled { "Disable" } else { "Enable" }}
                                        </button>
                                        {if skill.update_available {
                                            view! { <button>"Update"</button> }.into_any()
                                        } else if !skill.installed {
                                            view! { <button>"Install"</button> }.into_any()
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
        </div>
    }
}
