//! Agents Page - Agent management
//!
//! Port of OpenClaw's agents-view to Leptos

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use crate::ui::state::use_app_state;
use crate::ui::types::{AgentsListResult, AgentInfo};

#[component]
pub fn AgentsPage() -> impl IntoView {
    let app_state = use_app_state();

    // Use simple signals instead of use_resource
    let (agents, set_agents) = create_signal::<AgentsListResult>(AgentsListResult {
        agents: Vec::new(),
        default_id: None,
    });
    let (is_loading, set_is_loading) = create_signal(false);
    let (error, set_error) = create_signal::<Option<String>>(None);

    // Fetch agents on mount
    spawn_local(async move {
        set_is_loading.set(true);
        match app_state.api.get_agents().await {
            Ok(result) => set_agents.set(result),
            Err(e) => set_error.set(Some(e)),
        }
        set_is_loading.set(false);
    });

    let agents_list = agents.get();
    let loading = is_loading.get();
    let error_msg = error.get();

    view! {
        <div class="agents-page">
            <div class="page-header">
                <h2>"Agents"</h2>
                <button>"Add Agent"</button>
            </div>

            {if loading {
                view! { <div class="loading">"Loading agents..."</div> }.into_any()
            } else if let Some(err) = error_msg {
                view! { <div class="error">{err}</div> }.into_any()
            } else {
                view! {
                    <div class="agents-list">
                        <table>
                            <thead>
                                <tr>
                                    <th>"Name"</th>
                                    <th>"ID"</th>
                                    <th>"Channel"</th>
                                    <th>"Identity"</th>
                                    <th>"Actions"</th>
                                </tr>
                            </thead>
                            <tbody>
                                {agents_list.agents.into_iter().map(|agent| {
                                    let agent_id = agent.id.clone();
                                    let is_default = Some(agent_id.clone()) == agents_list.default_id;
                                    view! {
                                        <tr class:default=is_default>
                                            <td>
                                                <span class="agent-name">{agent.name}</span>
                                                {if is_default {
                                                    view! { <span class="default-badge">"Default"</span> }.into_any()
                                                } else {
                                                    ().into_any()
                                                }}
                                            </td>
                                            <td><code>{agent_id}</code></td>
                                            <td>{agent.channel}</td>
                                            <td>
                                                {if let Some(identity) = agent.identity {
                                                    view! {
                                                        <div class="agent-identity">
                                                            {identity.name.map(|n| view! { <span>{n}</span> }.into_any()).unwrap_or_else(|| ().into_any())}
                                                            {identity.avatar_url.map(|url| view! { <img src=url alt="" class="avatar" /> }.into_any()).unwrap_or_else(|| ().into_any())}
                                                        </div>
                                                    }.into_any()
                                                } else {
                                                    view! { <span>-</span> }.into_any()
                                                }}
                                            </td>
                                            <td class="actions">
                                                <button>"Edit"</button>
                                                <button>"Clone"</button>
                                                <button>"Delete"</button>
                                            </td>
                                        </tr>
                                    }.into_any()
                                }).collect::<Vec<_>>()}
                            </tbody>
                        </table>
                    </div>
                }.into_any()
            }}
        </div>
    }
}
