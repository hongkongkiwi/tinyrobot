//! Canvas Page - Tinyrobot unique canvas workspace
//!
//! A draggable, resizable workspace for managing multiple agent tiles

use leptos::prelude::*;
use crate::ui::state::use_app_state;
use crate::ui::types::{CanvasState, CanvasTile, TileStatus};

#[component]
pub fn CanvasPage() -> impl IntoView {
    // Canvas state
    let (canvas_state, set_canvas_state) = create_signal(CanvasState::default());
    let (selected_tile_id, set_selected_tile_id) = create_signal::<Option<String>>(None);
    let (is_dragging, set_is_dragging) = create_signal(false);

    // Add a default agent tile for demo
    create_effect(move |_| {
        if canvas_state.get().tiles.is_empty() {
            set_canvas_state.set(CanvasState {
                tiles: vec![
                    CanvasTile {
                        id: "demo-1".to_string(),
                        name: "Assistant Agent".to_string(),
                        agent_id: "default".to_string(),
                        model: Some("claude-3-5-sonnet".to_string()),
                        x: 100,
                        y: 100,
                        width: 400,
                        height: 300,
                        status: TileStatus::Idle,
                        draft: String::new(),
                        last_message: None,
                        is_selected: false,
                    },
                ],
                zoom: 1.0,
                pan_x: 0,
                pan_y: 0,
                selected_tile_id: None,
            });
        }
    });

    // Handle tile selection
    let select_tile = move |id: String| {
        let id_clone = id.clone();
        set_selected_tile_id.set(Some(id_clone.clone()));
        set_canvas_state.update(|state| {
            state.selected_tile_id = Some(id_clone);
            for tile in &mut state.tiles {
                tile.is_selected = tile.id == id;
            }
        });
    };

    // Handle canvas click (deselect)
    let deselect_all = move |_| {
        if !is_dragging.get() {
            set_selected_tile_id.set(None);
            set_canvas_state.update(|state| {
                state.selected_tile_id = None;
                for tile in &mut state.tiles {
                    tile.is_selected = false;
                }
            });
        }
    };

    // Calculate transform for canvas
    let canvas_style = move || {
        format!(
            "transform: scale({}) translate({}px, {}px)",
            canvas_state.get().zoom,
            canvas_state.get().pan_x,
            canvas_state.get().pan_y
        )
    };

    view! {
        <div class="canvas-page">
            <div class="canvas-toolbar">
                <button on:click=move |_| {
                    let id = format!("tile-{}", uuid::Uuid::new_v4().to_string().chars().take(8).collect::<String>());
                    set_canvas_state.update(|state| {
                        state.tiles.push(CanvasTile {
                            id: id.clone(),
                            name: "New Agent".to_string(),
                            agent_id: "default".to_string(),
                            model: Some("claude-3-5-sonnet".to_string()),
                            x: 200,
                            y: 200,
                            width: 400,
                            height: 300,
                            status: TileStatus::Idle,
                            draft: String::new(),
                            last_message: None,
                            is_selected: false,
                        });
                    });
                }>
                    "+ Add Agent Tile"
                </button>
                <div class="zoom-controls">
                    <button on:click=move |_| {
                        set_canvas_state.update(|s| s.zoom = (s.zoom - 0.1).max(0.5));
                    }>"-"</button>
                    <span>{format!("{:.0}%", canvas_state.get().zoom * 100.0)}</span>
                    <button on:click=move |_| {
                        set_canvas_state.update(|s| s.zoom = (s.zoom + 0.1).min(2.0));
                    }>"+"</button>
                </div>
                <button on:click=move |_| {
                    set_canvas_state.update(|s| {
                        s.zoom = 1.0;
                        s.pan_x = 0;
                        s.pan_y = 0;
                    });
                }>
                    "Reset View"
                </button>
            </div>

            <div class="canvas-container" on:click=deselect_all>
                <div class="canvas-workspace" style=canvas_style>
                    {canvas_state.get().tiles.into_iter().map(|tile| {
                        let tile_id = tile.id.clone();
                        let status_str = tile.status.to_string();
                        let status_str_for_class = status_str.clone();
                        view! {
                            <div
                                class={format!("canvas-tile status-{}", status_str_for_class)}
                                class:selected=tile.is_selected
                                style={format!(
                                    "left: {}px; top: {}px; width: {}px; height: {}px;",
                                    tile.x, tile.y, tile.width, tile.height
                                )}
                                on:click=move |e| {
                                    e.stop_propagation();
                                    select_tile(tile_id.clone());
                                }
                            >
                                <div class="tile-header">
                                    <span class="tile-name">{tile.name}</span>
                                    <div class="tile-controls">
                                        <button class="tile-minimize">"-"</button>
                                        <button class="tile-close">"X"</button>
                                    </div>
                                </div>
                                <div class="tile-content">
                                    <div class="tile-status">
                                        <span class={format!("status-indicator status-{}", status_str)}></span>
                                        <span>{status_str}</span>
                                    </div>
                                    <div class="tile-agent-info">
                                        <span>{format!("Agent: {}", tile.agent_id)}</span>
                                        {tile.model.as_ref().map(|m| view! { <span>{format!("Model: {}", m)}</span> })}
                                    </div>
                                    {tile.last_message.as_ref().map(|msg| view! {
                                        <div class="tile-last-message">
                                            <span>"Last: "</span>
                                            <code>{msg.clone()}</code>
                                        </div>
                                    })}
                                </div>
                                <div class="tile-chat">
                                    <div class="chat-placeholder">
                                        <input type="text" placeholder="Type a message..." />
                                    </div>
                                </div>
                            </div>
                        }
                    }).collect::<Vec<_>>()}
                </div>
            </div>
        </div>
    }
}
