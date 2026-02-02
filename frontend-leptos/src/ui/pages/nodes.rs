//! Nodes Page - Remote nodes/devices management
//!
//! Port of OpenClaw's nodes-view to Leptos

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use crate::ui::state::use_app_state;
use crate::ui::types::{NodeInfo, NodeStatus};

#[component]
pub fn NodesPage() -> impl IntoView {
    let app_state = use_app_state();

    // Use simple signals instead of use_resource
    let (nodes, set_nodes) = create_signal::<Vec<NodeInfo>>(Vec::new());
    let (is_loading, set_is_loading) = create_signal(false);

    // Fetch nodes on mount
    let fetch_nodes = move || {
        let api = app_state.api.clone();
        spawn_local(async move {
            set_is_loading.set(true);
            match api.get_nodes().await {
                Ok(data) => set_nodes.set(data),
                Err(_) => {}
            }
            set_is_loading.set(false);
        });
    };

    // Initial fetch
    fetch_nodes();

    let nodes_data = nodes.get();
    let loading = is_loading.get();

    view! {
        <div class="nodes-page">
            <div class="page-header">
                <h2>"Nodes"</h2>
                <button on:click=move |_| {
                    fetch_nodes();
                }>
                    "Refresh"
                </button>
            </div>

            {if loading {
                view! { <div class="loading">"Loading nodes..."</div> }.into_any()
            } else {
                view! {
                    <div class="nodes-grid">
                        {nodes_data.into_iter().map(|node| view! {
                            <div class={format!("node-card status-{}", node.status.to_string())}>
                                <div class="node-header">
                                    <span class="node-status-indicator"></span>
                                    <h3>{node.name}</h3>
                                </div>
                                <div class="node-info">
                                    <div class="info-row">
                                        <span class="label">"ID:"</span>
                                        <code>{node.id}</code>
                                    </div>
                                    <div class="info-row">
                                        <span class="label">"Status:"</span>
                                        <span class="status-badge" class:online={node.status == NodeStatus::Online}>
                                            {node.status.to_string()}
                                        </span>
                                    </div>
                                    <div class="info-row">
                                        <span class="label">"Last Seen:"</span>
                                        <span>{(node.last_seen_at / 1000).to_string()}</span>
                                    </div>
                                    {if let Some(v) = node.version {
                                        view! {
                                            <div class="info-row">
                                                <span class="label">"Version:"</span>
                                                <span>{v}</span>
                                            </div>
                                        }.into_any()
                                    } else {
                                        ().into_any()
                                    }}
                                    {if let Some(addr) = node.addr {
                                        view! {
                                            <div class="info-row">
                                                <span class="label">"Address:"</span>
                                                <code>{addr}</code>
                                            </div>
                                        }.into_any()
                                    } else {
                                        ().into_any()
                                    }}
                                </div>
                                <div class="node-actions">
                                    <button>"Details"</button>
                                    <button>"SSH"</button>
                                </div>
                            </div>
                        }).collect::<Vec<_>>()}
                    </div>
                }.into_any()
            }}
        </div>
    }
}

impl ToString for NodeStatus {
    fn to_string(&self) -> String {
        match self {
            NodeStatus::Online => "online",
            NodeStatus::Offline => "offline",
            NodeStatus::Stale => "stale",
        }.to_string()
    }
}
