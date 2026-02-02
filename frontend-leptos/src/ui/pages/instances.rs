//! Instances Page - Running instances
//!
//! Port of OpenClaw's instances-view to Leptos

use leptos::prelude::*;
use crate::ui::types::{InstanceInfo, InstanceStatus};

#[component]
pub fn InstancesPage() -> impl IntoView {
    let (instances, set_instances) = create_signal::<Vec<InstanceInfo>>(Vec::new());
    let (is_loading, set_is_loading) = create_signal(false);

    // Mock data for now - would be fetched from API
    let mock_instances = vec![
        InstanceInfo {
            id: "inst-1".to_string(),
            name: "gateway-primary".to_string(),
            status: InstanceStatus::Running,
            version: "1.0.0".to_string(),
            start_time: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64 - 3600000,
            memory_bytes: 512 * 1024 * 1024,
            cpu_percent: 15.5,
        },
        InstanceInfo {
            id: "inst-2".to_string(),
            name: "gateway-secondary".to_string(),
            status: InstanceStatus::Stopped,
            version: "1.0.0".to_string(),
            start_time: 0,
            memory_bytes: 0,
            cpu_percent: 0.0,
        },
    ];

    // Set instances on mount (clone to avoid move)
    create_effect(move |_| {
        set_instances.set(mock_instances.clone());
    });

    view! {
        <div class="instances-page">
            <div class="page-header">
                <h2>"Instances"</h2>
                <button>"Start All"</button>
                <button>"Stop All"</button>
            </div>

            <div class="instances-list">
                {instances.get().into_iter().map(|instance| view! {
                    <div class="instance-card">
                        <div class="instance-header">
                            <h3>{instance.name}</h3>
                            <span class={format!("status-badge status-{}", instance.status.to_string())}>
                                {instance.status.to_string()}
                            </span>
                        </div>
                        <div class="instance-details">
                            <div class="detail-row">
                                <span class="label">"ID:"</span>
                                <code>{instance.id}</code>
                            </div>
                            <div class="detail-row">
                                <span class="label">"Version:"</span>
                                <span>{instance.version}</span>
                            </div>
                            {if instance.status == InstanceStatus::Running {
                                view! {
                                    <div class="detail-row">
                                        <span class="label">"Uptime:"</span>
                                        <span>{format!("{:.1}h", (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64 - instance.start_time) as f64 / 3600000.0)}</span>
                                    </div>
                                }.into_any()
                            } else {
                                ().into_any()
                            }}
                        </div>
                        <div class="instance-actions">
                            {match instance.status {
                                InstanceStatus::Running => view! {
                                    <button>"Stop"</button>
                                    <button>"Restart"</button>
                                }.into_any(),
                                InstanceStatus::Stopped => view! {
                                    <span></span>
                                    <button>"Start"</button>
                                }.into_any(),
                                InstanceStatus::Starting => view! {
                                    <span></span>
                                    <button disabled>"Starting..."</button>
                                }.into_any(),
                            }}
                            <button>"Logs"</button>
                        </div>
                    </div>
                }).collect::<Vec<_>>()}
            </div>
        </div>
    }
}

impl ToString for InstanceStatus {
    fn to_string(&self) -> String {
        match self {
            InstanceStatus::Running => "running",
            InstanceStatus::Stopped => "stopped",
            InstanceStatus::Starting => "starting",
        }.to_string()
    }
}
