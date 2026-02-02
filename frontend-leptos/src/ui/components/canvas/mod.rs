// Canvas UI Components - Multi-agent workspace with draggable tiles
//
// This module provides:
// - Canvas: Main canvas container with pan/zoom
// - AgentTileComponent: Draggable, resizable agent tile
// - CompactTile: Compact tile for sidebar
// - ChatPanel: Conversation UI for agent interaction
//
// Usage:
// ```rust
// use crate::ui::components::canvas::{Canvas, use_canvas, use_tiles};
//
// #[component]
// fn MyComponent() -> impl IntoView {
//     let (canvas_state, canvas_dispatch) = use_canvas();
//
//     view! {
//         <Canvas
//             on_tile_select=|id| { /* handle tile selection */ }
//             on_tile_send=|id, msg| { /* send message to tile */ }
//             on_create_tile=|_| { /* create new tile */ }
//         />
//     }
// }
// ```

pub mod canvas;
pub mod agent_tile;
pub mod chat_panel;

pub use canvas::{
    Canvas,
    CanvasProps,
    CanvasState,
    CanvasAction,
    TilePosition,
    TileSize,
    AgentTile,
    TileStatus,
    use_canvas,
    use_tiles,
    get_tile_status_class,
    get_tile_status_label,
};

pub use agent_tile::{
    AgentTileComponent,
    CompactTile,
    TileCallbacks,
};

pub use chat_panel::{
    ChatPanel,
    ChatMessageComponent,
    ChatMessage,
    MessageRole,
    MessageAction,
    ToolCall,
    ToolCallStatus,
    ChatState,
    use_chat,
};
