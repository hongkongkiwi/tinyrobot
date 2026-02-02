// Canvas workspace UI - React Flow-style canvas with agent tiles
//
// Implements a draggable, resizable canvas for managing multiple agent tiles
// with real-time status updates from the WebSocket connection.

use leptos::prelude::*;
use std::collections::HashMap;
use uuid::Uuid;

/// Tile position on canvas
#[derive(Debug, Clone, PartialEq)]
pub struct TilePosition {
    pub x: i32,
    pub y: i32,
}

/// Tile size
#[derive(Debug, Clone, PartialEq)]
pub struct TileSize {
    pub width: u32,
    pub height: u32,
}

/// Agent tile data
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

/// Tile status
#[derive(Debug, Clone, PartialEq)]
pub enum TileStatus {
    Idle,
    Thinking,
    Acting,
    Waiting,
    Error,
}

/// Canvas state
#[derive(Debug, Clone)]
pub struct CanvasState {
    pub tiles: Vec<AgentTile>,
    pub zoom: f64,
    pub pan_x: i32,
    pub pan_y: i32,
    pub selected_tile_id: Option<String>,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            tiles: Vec::new(),
            zoom: 1.0,
            pan_x: 0,
            pan_y: 0,
            selected_tile_id: None,
        }
    }
}

/// Canvas actions
#[derive(Debug, Clone)]
pub enum CanvasAction {
    AddTile(AgentTile),
    UpdateTile(String, AgentTile),
    RemoveTile(String),
    MoveTile(String, TilePosition),
    ResizeTile(String, TileSize),
    SelectTile(Option<String>),
    SetZoom(f64),
    Pan(i32, i32),
}

/// Canvas reducer
pub fn canvas_reducer(state: &CanvasState, action: &CanvasAction) -> CanvasState {
    match action {
        CanvasAction::AddTile(tile) => {
            let mut tiles = state.tiles.clone();
            tiles.push(tile.clone());
            CanvasState {
                tiles,
                ..state.clone()
            }
        }
        CanvasAction::UpdateTile(id, tile) => {
            let mut tiles = state.tiles.clone();
            if let Some(pos) = tiles.iter_mut().find(|t| t.id == *id) {
                *pos = tile.clone();
            }
            CanvasState { tiles, ..state.clone() }
        }
        CanvasAction::RemoveTile(id) => {
            let tiles = state.tiles.iter().filter(|t| t.id != *id).cloned().collect();
            CanvasState {
                tiles,
                selected_tile_id: if state.selected_tile_id == Some(id.clone()) {
                    None
                } else {
                    state.selected_tile_id.clone()
                },
                ..state.clone()
            }
        }
        CanvasAction::MoveTile(id, position) => {
            let mut tiles = state.tiles.clone();
            if let Some(tile) = tiles.iter_mut().find(|t| t.id == *id) {
                tile.position = position.clone();
            }
            CanvasState { tiles, ..state.clone() }
        }
        CanvasAction::ResizeTile(id, size) => {
            let mut tiles = state.tiles.clone();
            if let Some(tile) = tiles.iter_mut().find(|t| t.id == *id) {
                tile.size = size.clone();
            }
            CanvasState { tiles, ..state.clone() }
        }
        CanvasAction::SelectTile(id) => {
            CanvasState {
                selected_tile_id: id.clone(),
                ..state.clone()
            }
        }
        CanvasAction::SetZoom(zoom) => CanvasState {
            zoom: *zoom,
            ..state.clone()
        },
        CanvasAction::Pan(dx, dy) => CanvasState {
            pan_x: state.pan_x + dx,
            pan_y: state.pan_y + dy,
            ..state.clone()
        },
    }
}

/// Hook for canvas state
#[hook]
pub fn use_canvas() -> (ReadSignal<CanvasState>, WriteSignal<CanvasAction>) {
    let (state, set_state) = create_signal(CanvasState::default());
    (state, set_state)
}

/// Hook for managing tiles
#[hook]
pub fn use_tiles() -> impl IntoView {
    let (canvas_state, canvas_dispatch) = use_canvas();

    let add_tile = move |name: String, agent_id: String| {
        let tile = AgentTile {
            id: Uuid::new_v4().to_string(),
            name,
            agent_id,
            model: None,
            status: TileStatus::Idle,
            position: TilePosition {
                x: 100 + (canvas_state.read().tiles.len() as i32 * 50),
                y: 100 + (canvas_state.read().tiles.len() as i32 * 50),
            },
            size: TileSize { width: 400, height: 300 },
            draft: String::new(),
            last_message: None,
            is_selected: false,
        };
        canvas_dispatch(CanvasAction::AddTile(tile.clone()));
        tile
    };

    let update_tile = move |id: String, updates: HashMap<&str, serde_json::Value>| {
        let current = canvas_state.read().tiles.iter().find(|t| t.id == id).cloned();
        if let Some(mut tile) = current {
            if let Some(status) = updates.get("status").and_then(|v| v.as_str()) {
                tile.status = match status {
                    "thinking" => TileStatus::Thinking,
                    "acting" => TileStatus::Acting,
                    "waiting" => TileStatus::Waiting,
                    "error" => TileStatus::Error,
                    _ => TileStatus::Idle,
                };
            }
            if let Some(draft) = updates.get("draft").and_then(|v| v.as_str()) {
                tile.draft = draft.to_string();
            }
            if let Some(msg) = updates.get("last_message").and_then(|v| v.as_str()) {
                tile.last_message = Some(msg.to_string());
            }
            canvas_dispatch(CanvasAction::UpdateTile(id, tile));
        }
    };

    let move_tile = move |id: String, x: i32, y: i32| {
        canvas_dispatch(CanvasAction::MoveTile(id, TilePosition { x, y }));
    };

    let resize_tile = move |id: String, width: u32, height: u32| {
        canvas_dispatch(CanvasAction::ResizeTile(id, TileSize { width, height }));
    };

    let select_tile = move |id: Option<String>| {
        canvas_dispatch(CanvasAction::SelectTile(id));
    };

    let remove_tile = move |id: String| {
        canvas_dispatch(CanvasAction::RemoveTile(id));
    };

    view! {
        move || {
            (add_tile, update_tile, move_tile, resize_tile, select_tile, remove_tile)
        }
    }
}

/// Get tile status class for styling
pub fn get_tile_status_class(status: &TileStatus) -> &'static str {
    match status {
        TileStatus::Idle => "tile-status-idle",
        TileStatus::Thinking => "tile-status-thinking",
        TileStatus::Acting => "tile-status-acting",
        TileStatus::Waiting => "tile-status-waiting",
        TileStatus::Error => "tile-status-error",
    }
}

/// Get tile status label
pub fn get_tile_status_label(status: &TileStatus) -> &'static str {
    match status {
        TileStatus::Idle => "Idle",
        TileStatus::Thinking => "Thinking...",
        TileStatus::Acting => "Acting",
        TileStatus::Waiting => "Waiting",
        TileStatus::Error => "Error",
    }
}

/// Canvas component props
#[derive(Clone, PartialEq)]
pub struct CanvasProps {
    pub on_tile_select: Option<Callback<String>>,
    pub on_tile_send: Option<Callback<String, String>>,
    pub on_create_tile: Option<Callback<()>>,
    pub children: Option<Children>,
}

/// Main canvas component
#[component]
pub fn Canvas(
    props: CanvasProps,
) -> impl IntoView {
    let (canvas_state, canvas_dispatch) = use_canvas();
    let (is_dragging, set_is_dragging) = create_signal(false);
    let (drag_target, set_drag_target) = signal::<Option<String>>(None);
    let (resize_target, set_resize_target) = signal::<Option<(String, String)>>(None);
    let (pan_offset, set_pan_offset) = create_signal((0i32, 0i32));

    let on_tile_click = move |tile_id: String| {
        canvas_dispatch(CanvasAction::SelectTile(Some(tile_id.clone())));
        if let Some(callback) = &props.on_tile_select {
            callback(tile_id);
        }
    };

    let on_canvas_click = move |_| {
        canvas_dispatch(CanvasAction::SelectTile(None));
    };

    let on_create_tile_click = move |_| {
        if let Some(callback) = &props.on_create_tile {
            callback(());
        }
    };

    // Handle window resize for responsive canvas
    let on_window_resize = move |_| {
        // Handle window resize if needed
    };

    view! {
        <div
            class="canvas-container"
            on:click=on_canvas_click
            on:mousedown=move |e| {
                if e.button() == 1 {
                    set_is_dragging.set(true);
                }
            }
            on:mouseup=move |_| {
                set_is_dragging.set(false);
                set_drag_target.set(None);
                set_resize_target.set(None);
            }
            on:mouseleave=move |_| {
                set_is_dragging.set(false);
            }
            on:mousemove=move |e| {
                if is_dragging.get() {
                    if let Some(target) = drag_target.get() {
                        // Dragging a tile
                        canvas_dispatch(CanvasAction::MoveTile(
                            target,
                            TilePosition {
                                x: e.client_x() as i32 - pan_offset.get().0,
                                y: e.client_y() as i32 - pan_offset.get().1,
                            }
                        ));
                    } else if resize_target.get().is_none() {
                        // Panning the canvas
                        canvas_dispatch(CanvasAction::Pan(e.movement_x(), e.movement_y()));
                    }
                }
            }
            on:wheel=move |e| {
                // Zoom with ctrl+wheel
                if e.ctrl_key() {
                    e.prevent_default();
                    let delta = if e.delta_y() > 0.0 { 0.9 } else { 1.1 };
                    let new_zoom = (canvas_state.get().zoom * delta).clamp(0.25, 2.0);
                    canvas_dispatch(CanvasAction::SetZoom(new_zoom));
                }
            }
        >
            <div
                class="canvas-content"
                style:transform=format!(
                    "translate({}px, {}px) scale({})",
                    canvas_state.get().pan_x,
                    canvas_state.get().pan_y,
                    canvas_state.get().zoom
                )
            >
                // Render tiles
                {move || canvas_state.get().tiles.iter().map(|tile| {
                    let tile_id = tile.id.clone();
                    let is_selected = canvas_state.get().selected_tile_id == Some(tile_id.clone());

                    view! {
                        <AgentTileComponent
                            tile={tile.clone()}
                            is_selected={is_selected}
                            on_click=move |_| on_tile_click(tile_id.clone())
                            on_drag_start=move |_| set_drag_target.set(Some(tile_id.clone()))
                            on_resize_start=move |edge| set_resize_target.set(Some((tile_id.clone(), edge.to_string())))
                        />
                    }
                }).collect::<Vec<_>>()}

                // Add tile button
                <button
                    class="canvas-add-tile"
                    on:click=on_create_tile_click
                >
                    <span class="add-icon">"+"</span>
                    <span class="add-label">"Add Agent"</span>
                </button>

                // Canvas controls
                <div class="canvas-controls">
                    <button
                        class="canvas-zoom-btn"
                        on:click=move |_| {
                            canvas_dispatch(CanvasAction::SetZoom((canvas_state.get().zoom * 1.1).clamp(0.25, 2.0)));
                        }
                    >
                        "+"
                    </button>
                    <button
                        class="canvas-zoom-btn"
                        on:click=move |_| {
                            canvas_dispatch(CanvasAction::SetZoom((canvas_state.get().zoom * 0.9).clamp(0.25, 2.0)));
                        }
                    >
                        "-"
                    </button>
                    <button
                        class="canvas-zoom-btn"
                        on:click=move |_| {
                            canvas_dispatch(CanvasAction::SetZoom(1.0));
                            canvas_dispatch(CanvasAction::Pan(0, 0));
                        }
                    >
                        "100%"
                    </button>
                </div>
            </div>

            // Children (e.g., chat panels attached to tiles)
            {props.children.clone().map(|c| c())}
        </div>
    }
}
