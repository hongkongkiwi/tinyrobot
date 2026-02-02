// Agent Tile Component - Draggable, resizable tile for agent display
//
// Provides a complete agent interaction tile with:
// - Drag to move
// - Resize handles (bottom-right corner)
// - Status indicator
// - Draft input with mentions
// - Send message functionality

use leptos::prelude::*;
use std::collections::HashMap;
use uuid::Uuid;
use wasm_bindgen_futures::spawn_local;
use crate::ui::api::ApiClient;
use crate::ui::state::{use_notifications, NotificationKind};

/// Agent tile data (from canvas module)
#[derive(Debug, Clone, PartialEq)]
pub struct TilePosition {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TileSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TileStatus {
    Idle,
    Thinking,
    Acting,
    Waiting,
    Error,
}

#[derive(Debug, Clone)]
pub struct AgentTile {
    pub id: String,
    pub name: String,
    pub agent_id: String,
    pub model: Option<String>,
    pub status: TileStatus,
    pub position: TilePosition,
    pub size: TileSize,
    pub draft: String,
    pub last_message: Option<String>,
    pub is_selected: bool,
}

/// Callback for tile interactions
#[derive(Clone)]
pub struct TileCallbacks {
    pub on_click: Callback<()>,
    pub on_send: Callback<String>,
    pub on_resize: Callback<(u32, u32)>,
    pub on_name_change: Callback<String>,
    pub on_shuffle_name: Callback<()>,
    pub on_avatar_shuffle: Callback<()>,
}

/// Props for AgentTileComponent
#[component]
pub fn AgentTileComponent(
    tile: AgentTile,
    is_selected: bool,
    on_click: Callback<()>,
    on_drag_start: Callback<()>,
    on_resize_start: Callback<String>,
) -> impl IntoView {
    let notify = use_notifications();
    let (is_resizing, set_is_resizing) = create_signal(false);
    let (draft, set_draft) = create_signal(tile.draft.clone());
    let (is_sending, set_is_sending) = create_signal(false);

    // Update draft when tile changes
    let _ = move || {
        set_draft.set(tile.draft.clone());
    };

    let get_status_class = move || -> String {
        match tile.status {
            TileStatus::Idle => "tile-status-idle".to_string(),
            TileStatus::Thinking => "tile-status-thinking".to_string(),
            TileStatus::Acting => "tile-status-acting".to_string(),
            TileStatus::Waiting => "tile-status-waiting".to_string(),
            TileStatus::Error => "tile-status-error".to_string(),
        }
    };

    let get_status_label = move || -> String {
        match tile.status {
            TileStatus::Idle => "Idle".to_string(),
            TileStatus::Thinking => "...".to_string(),
            TileStatus::Acting => "Acting".to_string(),
            TileStatus::Waiting => "Waiting".to_string(),
            TileStatus::Error => "Error".to_string(),
        }
    };

    let on_send_click = move |_| {
        let message = draft.get().trim().to_string();
        if message.is_empty() {
            notify("Please enter a message".to_string(), NotificationKind::Warning);
            return;
        }

        set_is_sending.set(true);
        let message_clone = message.clone();

        // Spawn async send
        spawn_local(async move {
            // In a real implementation, this would send via WebSocket
            // For now, simulate the send
            // let result = ApiClient.send_message(&tile.id, &message_clone).await;

            // Simulate success using gloo timeout
            let timeout = gloo_timers::callback::Timeout::new(500, move || {
                set_draft.set("".to_string());
                set_is_sending.set(false);
                notify(format!("Message sent to {}", tile.name), NotificationKind::Success);
            });
            timeout.forget();
        });
    };

    let on_draft_input = move |e: web_sys::Event| {
        let value = event_target_value(&e);
        set_draft.set(value);
    };

    let on_tile_mousedown = move |e: web_sys::MouseEvent| {
        if e.button() == 0 {
            e.prevent_default();
            on_drag_start(());
        }
    };

    let on_resize_mousedown = move |e: web_sys::MouseEvent| {
        e.prevent_default();
        e.stop_propagation();
        set_is_resizing.set(true);
        on_resize_start("se".to_string());
    };

    let on_resize_mousemove = move |e: web_sys::MouseEvent| {
        if is_resizing.get() {
            // Handle resize - in real implementation, this would update the tile size
            let new_width = (e.client_x() - tile.position.x as i32).max(200) as u32;
            let new_height = (e.client_y() - tile.position.y as i32).max(150) as u32;
        }
    };

    let on_resize_mouseup = move |_| {
        set_is_resizing.set(false);
    };

    view! {
        <div
            class=format!("agent-tile {}", if is_selected { "selected" } else { "" })
            style:left=format!("{}px", tile.position.x)
            style:top=format!("{}px", tile.position.y)
            style:width=format!("{}px", tile.size.width)
            style:height=format!("{}px", tile.size.height)
            on:click=on_click
            on:mousedown=on_tile_mousedown
        >
            // Header
            <div class="tile-header">
                <div class="tile-drag-handle">
                    <div class="tile-avatar">
                        <span class="avatar-initial">
                            {tile.name.chars().next().unwrap_or('?').to_string()}
                        </span>
                    </div>
                    <div class="tile-info">
                        <div class="tile-name">{&tile.name}</div>
                        <div class="tile-model">
                            {tile.model.clone().unwrap_or_else(|| "Default".to_string())}
                        </div>
                    </div>
                </div>
                <div class="tile-actions">
                    <button class="tile-action-btn" title="Shuffle name" on:click=move |_| {}>
                        "🎲"
                    </button>
                    <button class="tile-action-btn" title="Shuffle avatar" on:click=move |_| {}>
                        "👤"
                    </button>
                    <button class="tile-action-btn tile-close" title="Close" on:click=move |_| {}>
                        "×"
                    </button>
                </div>
            </div>

            // Status bar
            <div class="tile-status-bar">
                <span class=format!("tile-status-indicator {}", get_status_class())>
                    <span class="status-dot"></span>
                    {get_status_label()}
                </span>
                {tile.last_message.clone().map(|msg| {
                    view! {
                        <span class="tile-last-message">
                            {msg.chars().take(50).collect::<String>()}
                            {if msg.len() > 50 { "..." } else { "" }}
                        </span>
                    }
                })}
            </div>

            // Content area
            <div class="tile-content">
                {tile.last_message.clone().map(|msg| {
                    view! {
                        <div class="tile-message">
                            {msg}
                        </div>
                    }
                }).unwrap_or_else(|| view! {
                    <div class="tile-empty">
                        <p>{"No messages yet"}</p>
                        <p class="tile-hint">{"Send a message to start the conversation"}</p>
                    </div>
                })}
            </div>

            // Draft input
            <div class="tile-draft-container">
                <textarea
                    class="tile-draft"
                    placeholder={"Message " + &tile.name + "..."}
                    prop:value={draft.get()}
                    on:input=on_draft_input
                    on:keydown=move |e| {
                        if e.key() == "Enter" && !e.shift_key() {
                            e.prevent_default();
                            on_send_click(());
                        }
                    }
                />
                <div class="tile-draft-actions">
                    <span class="draft-hint">"@ to mention files"</span>
                    <button
                        class="tile-send-btn"
                        class:sending={is_sending.get()}
                        disabled={draft.get().trim().is_empty() || is_sending.get()}
                        on:click=on_send_click
                    >
                        {if is_sending.get() {
                            view! { <span class="spinner-small"></span> }
                        } else {
                            view! { <span>{"Send"}</span> }
                        }}
                    </button>
                </div>
            </div>

            // Resize handle
            <div
                class="tile-resize-handle"
                on:mousedown=on_resize_mousedown
            >
                <div class="resize-grip"></div>
            </div>
        </div>
    }
}

/// Minimal tile for compact display
#[component]
pub fn CompactTile(
    tile: AgentTile,
    on_click: Callback<()>,
) -> impl IntoView {
    let get_status_class = move || -> String {
        match tile.status {
            TileStatus::Idle => "compact-tile-status-idle".to_string(),
            TileStatus::Thinking => "compact-tile-status-thinking".to_string(),
            TileStatus::Acting => "compact-tile-status-acting".to_string(),
            TileStatus::Waiting => "compact-tile-status-waiting".to_string(),
            TileStatus::Error => "compact-tile-status-error".to_string(),
        }
    };

    view! {
        <div
            class=format!("compact-tile {}", get_status_class())
            on:click=on_click
        >
            <div class="compact-tile-avatar">
                {tile.name.chars().next().unwrap_or('?').to_string()}
            </div>
            <div class="compact-tile-info">
                <div class="compact-tile-name">{&tile.name}</div>
                <div class="compact-tile-preview">
                    {tile.last_message.clone()
                        .map(|m| m.chars().take(30).collect::<String>())
                        .unwrap_or_else(|| "Ready".to_string())}
                </div>
            </div>
            <div class="compact-tile-status">
                <span class="status-dot"></span>
            </div>
        </div>
    }
}
