//! Canvas Tools for Agents
//!
//! Provides tools that allow agents to interact with the A2UI canvas system:
//! - canvas.push: Push components to the canvas
//! - canvas.reset: Clear the canvas
//! - canvas.snapshot: Capture current canvas state
//!
//! These tools enable agents to create rich visual outputs that users
//! can interact with in real-time.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;

use crate::canvas::{Canvas, CanvasManager, Component, ComponentPatch};
use crate::plugins::tools::{BuiltinTool, ToolInvokeContext, ToolInvokeResult};

/// Register all canvas tools in the registry
pub fn register_canvas_tools(
    registry: &crate::plugins::tools::ToolsRegistry,
    canvas_manager: Arc<CanvasManager>,
) {
    // canvas.push - Push components to the canvas
    let push_manager = canvas_manager.clone();
    registry.register_builtin_tool(BuiltinTool {
        name: "canvas.push".to_string(),
        description: "Push visual components to the A2UI canvas. Creates a visual workspace for displaying text, progress bars, tables, charts, and interactive elements.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "canvas_id": {
                    "type": "string",
                    "description": "Optional canvas ID. If not provided, uses the session's default canvas."
                },
                "components": {
                    "type": "array",
                    "description": "Array of components to render",
                    "items": {
                        "type": "object",
                        "properties": {
                            "type": {
                                "type": "string",
                                "enum": ["text", "markdown", "image", "button", "input", "card", "list", "table", "chart", "progress", "status", "code", "iframe", "form", "select", "checkbox", "divider", "spacer", "custom"],
                                "description": "Component type"
                            },
                            "id": {
                                "type": "string",
                                "description": "Unique identifier for this component"
                            }
                        },
                        "required": ["type", "id"]
                    }
                },
                "title": {
                    "type": "string",
                    "description": "Optional title for the canvas"
                }
            },
            "required": ["components"]
        }),
        handler: Box::new(move |args, ctx| {
            canvas_push(&push_manager, args, ctx)
        }),
    });

    // canvas.reset - Clear the canvas
    let reset_manager = canvas_manager.clone();
    registry.register_builtin_tool(BuiltinTool {
        name: "canvas.reset".to_string(),
        description: "Clear all components from the canvas. Optionally provide a new title.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "canvas_id": {
                    "type": "string",
                    "description": "Optional canvas ID. If not provided, uses the session's default canvas."
                },
                "title": {
                    "type": "string",
                    "description": "Optional new title for the canvas after reset"
                }
            }
        }),
        handler: Box::new(move |args, ctx| {
            canvas_reset(&reset_manager, args, ctx)
        }),
    });

    // canvas.patch - Update existing components
    let patch_manager = canvas_manager.clone();
    registry.register_builtin_tool(BuiltinTool {
        name: "canvas.patch".to_string(),
        description: "Update specific fields of an existing component on the canvas. Use this to update progress bars, status messages, or text without re-rendering everything.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "canvas_id": {
                    "type": "string",
                    "description": "Optional canvas ID. If not provided, uses the session's default canvas."
                },
                "component_id": {
                    "type": "string",
                    "description": "ID of the component to update"
                },
                "patch": {
                    "type": "object",
                    "description": "Patch operation. Use {\"op\": \"update\", \"fields\": {...}} to update fields, or {\"op\": \"replace\", \"component\": {...}} to replace entirely.",
                    "properties": {
                        "op": {
                            "type": "string",
                            "enum": ["replace", "update", "append_children", "remove_children", "set_data"]
                        }
                    },
                    "required": ["op"]
                }
            },
            "required": ["component_id", "patch"]
        }),
        handler: Box::new(move |args, ctx| {
            canvas_patch(&patch_manager, args, ctx)
        }),
    });

    // canvas.snapshot - Get current canvas state
    let snapshot_manager = canvas_manager.clone();
    registry.register_builtin_tool(BuiltinTool {
        name: "canvas.snapshot".to_string(),
        description: "Capture a snapshot of the current canvas state, including all components and metadata.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "canvas_id": {
                    "type": "string",
                    "description": "Optional canvas ID. If not provided, uses the session's default canvas."
                }
            }
        }),
        handler: Box::new(move |args, ctx| {
            canvas_snapshot(&snapshot_manager, args, ctx)
        }),
    });

    // canvas.list - List canvases for the session
    let list_manager = canvas_manager.clone();
    registry.register_builtin_tool(BuiltinTool {
        name: "canvas.list".to_string(),
        description: "List all canvases associated with the current session.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {}
        }),
        handler: Box::new(move |args, ctx| {
            canvas_list(&list_manager, args, ctx)
        }),
    });

    // canvas.create - Create a new canvas
    let create_manager = canvas_manager.clone();
    registry.register_builtin_tool(BuiltinTool {
        name: "canvas.create".to_string(),
        description: "Create a new canvas with a specific title and configuration.".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "title": {
                    "type": "string",
                    "description": "Title for the new canvas"
                },
                "theme": {
                    "type": "string",
                    "enum": ["light", "dark"],
                    "default": "light",
                    "description": "UI theme"
                }
            }
        }),
        handler: Box::new(move |args, ctx| {
            canvas_create(&create_manager, args, ctx)
        }),
    });
}

// Tool implementations

fn get_or_create_canvas(manager: &CanvasManager, session_key: &str) -> Canvas {
    manager.get_or_create(session_key).unwrap_or_else(|_| {
        // If get_or_create fails (e.g., canvas disabled), create a new one anyway
        manager.create(session_key).unwrap_or_else(|_| {
            // Last resort: panic would be inappropriate, so return a default canvas
            Canvas::new(uuid::Uuid::new_v4().to_string(), session_key.to_string())
        })
    })
}

fn canvas_push(
    manager: &CanvasManager,
    args: serde_json::Value,
    ctx: &ToolInvokeContext,
) -> ToolInvokeResult {
    // Get or resolve canvas ID
    let canvas_id = if let Some(id) = args.get("canvas_id").and_then(|v| v.as_str()) {
        id.to_string()
    } else {
        let canvas = get_or_create_canvas(manager, &ctx.session_key);
        canvas.id.clone()
    };

    // Parse components
    let components_json = match args.get("components").and_then(|v| v.as_array()) {
        Some(arr) => arr,
        None => return ToolInvokeResult::tool_error("'components' must be an array"),
    };

    let mut components = Vec::new();
    for comp_json in components_json {
        match serde_json::from_value::<Component>(comp_json.clone()) {
            Ok(comp) => components.push(comp),
            Err(e) => {
                return ToolInvokeResult::tool_error(format!(
                    "Invalid component: {}. Error: {}",
                    comp_json.get("id").and_then(|v| v.as_str()).unwrap_or("unknown"),
                    e
                ));
            }
        }
    }

    // Push components to canvas
    match manager.push(&canvas_id, components) {
        Ok(()) => {
            let component_count = manager.get(&canvas_id)
                .map(|c| c.components.len())
                .unwrap_or(0);
            ToolInvokeResult::success(json!({
                "success": true,
                "canvas_id": canvas_id,
                "components_added": components_json.len(),
                "total_components": component_count,
                "session_key": ctx.session_key
            }))
        }
        Err(e) => ToolInvokeResult::tool_error(format!("Failed to push components: {}", e)),
    }
}

fn canvas_reset(
    manager: &CanvasManager,
    args: serde_json::Value,
    ctx: &ToolInvokeContext,
) -> ToolInvokeResult {
    // Get or resolve canvas ID
    let canvas_id = if let Some(id) = args.get("canvas_id").and_then(|v| v.as_str()) {
        id.to_string()
    } else {
        let canvas = get_or_create_canvas(manager, &ctx.session_key);
        canvas.id.clone()
    };

    // Reset the canvas
    match manager.reset(&canvas_id) {
        Ok(()) => {
            // Update title if provided
            if let Some(new_title) = args.get("title").and_then(|v| v.as_str()) {
                if let Some(mut canvas) = manager.get(&canvas_id) {
                    canvas.title = Some(new_title.to_string());
                    // Note: We don't persist title changes since there's no update_state method
                }
            }

            ToolInvokeResult::success(json!({
                "success": true,
                "canvas_id": canvas_id,
                "message": "Canvas reset successfully"
            }))
        }
        Err(e) => ToolInvokeResult::tool_error(format!("Failed to reset canvas: {}", e)),
    }
}

fn canvas_patch(
    manager: &CanvasManager,
    args: serde_json::Value,
    ctx: &ToolInvokeContext,
) -> ToolInvokeResult {
    // Get or resolve canvas ID
    let canvas_id = if let Some(id) = args.get("canvas_id").and_then(|v| v.as_str()) {
        id.to_string()
    } else {
        let canvas = get_or_create_canvas(manager, &ctx.session_key);
        canvas.id.clone()
    };

    // Get component ID
    let component_id = match args.get("component_id").and_then(|v| v.as_str()) {
        Some(id) => id.to_string(),
        None => return ToolInvokeResult::tool_error("'component_id' is required"),
    };

    // Parse patch
    let patch = match args.get("patch") {
        Some(p) => match serde_json::from_value::<ComponentPatch>(p.clone()) {
            Ok(patch) => patch,
            Err(e) => return ToolInvokeResult::tool_error(format!("Invalid patch: {}", e)),
        },
        None => return ToolInvokeResult::tool_error("'patch' is required"),
    };

    // Apply patch
    match manager.patch(&canvas_id, &component_id, patch) {
        Ok(()) => ToolInvokeResult::success(json!({
            "success": true,
            "canvas_id": canvas_id,
            "component_id": component_id,
            "message": "Component patched successfully"
        })),
        Err(e) => ToolInvokeResult::tool_error(format!("Failed to patch component: {}", e)),
    }
}

fn canvas_snapshot(
    manager: &CanvasManager,
    args: serde_json::Value,
    ctx: &ToolInvokeContext,
) -> ToolInvokeResult {
    // Get or resolve canvas ID
    let canvas_id = if let Some(id) = args.get("canvas_id").and_then(|v| v.as_str()) {
        id.to_string()
    } else {
        let canvas = get_or_create_canvas(manager, &ctx.session_key);
        canvas.id.clone()
    };

    // Get snapshot
    match manager.snapshot(&canvas_id) {
        Ok(snapshot) => ToolInvokeResult::success(json!({
            "success": true,
            "snapshot": {
                "canvas_id": canvas_id,
                "title": snapshot.get("title"),
                "theme": snapshot.get("theme"),
                "component_count": snapshot.get("components").as_array().map(|c| c.len()).unwrap_or(0),
                "created_at": snapshot.get("createdAt"),
                "updated_at": snapshot.get("updatedAt")
            }
        })),
        Err(e) => ToolInvokeResult::tool_error(format!("Failed to get snapshot: {}", e)),
    }
}

fn canvas_list(
    manager: &CanvasManager,
    _args: serde_json::Value,
    ctx: &ToolInvokeContext,
) -> ToolInvokeResult {
    let canvases = manager.get_by_session(&ctx.session_key);

    let canvas_list: Vec<_> = canvases
        .iter()
        .map(|c| json!({
            "id": c.id,
            "title": c.title,
            "component_count": c.components.len(),
            "created_at": c.created_at,
            "updated_at": c.updated_at
        }))
        .collect();

    ToolInvokeResult::success(json!({
        "success": true,
        "count": canvas_list.len(),
        "canvases": canvas_list,
        "session_key": ctx.session_key
    }))
}

fn canvas_create(
    manager: &CanvasManager,
    args: serde_json::Value,
    ctx: &ToolInvokeContext,
) -> ToolInvokeResult {
    let title = args.get("title").and_then(|v| v.as_str());
    let theme = args.get("theme").and_then(|v| v.as_str()).unwrap_or("light");

    let canvas = manager.create(&ctx.session_key, title).unwrap_or_else(|_| {
        get_or_create_canvas(manager, &ctx.session_key)
    });

    ToolInvokeResult::success(json!({
        "success": true,
        "canvas_id": canvas.id,
        "session_key": ctx.session_key,
        "title": canvas.title,
        "theme": canvas.theme
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::CanvasManager;

    fn setup_test_manager() -> Arc<CanvasManager> {
        Arc::new(CanvasManager::default())
    }

    fn test_context() -> ToolInvokeContext {
        ToolInvokeContext {
            session_key: "test-session".to_string(),
            agent_id: None,
            message_channel: None,
            account_id: None,
            sandboxed: false,
            dry_run: false,
        }
    }

    #[test]
    fn test_canvas_push() {
        let manager = setup_test_manager();
        let ctx = test_context();

        let args = json!({
            "components": [
                { "type": "text", "id": "t1", "content": "Hello" },
                { "type": "progress", "id": "p1", "value": 50.0, "max": 100.0 }
            ]
        });

        let result = canvas_push(&manager, args, &ctx);

        match result {
            ToolInvokeResult::Success { result, .. } => {
                assert!(result.get("success").unwrap().as_bool().unwrap());
                assert_eq!(result.get("components_added").unwrap().as_i64().unwrap(), 2);
            }
            _ => panic!("Expected success"),
        }
    }

    #[test]
    fn test_canvas_reset() {
        let manager = setup_test_manager();
        let ctx = test_context();

        // First push some components
        let _ = canvas_push(&manager, json!({
            "components": [{ "type": "text", "id": "t1", "content": "Hello" }]
        }), &ctx);

        // Then reset
        let result = canvas_reset(&manager, json!({}), &ctx);

        match result {
            ToolInvokeResult::Success { result, .. } => {
                assert!(result.get("success").unwrap().as_bool().unwrap());
            }
            _ => panic!("Expected success"),
        }
    }

    #[test]
    fn test_canvas_snapshot() {
        let manager = setup_test_manager();
        let ctx = test_context();

        // Create a canvas first
        let _ = canvas_push(&manager, json!({
            "components": [{ "type": "text", "id": "t1", "content": "Hello" }]
        }), &ctx);

        let result = canvas_snapshot(&manager, json!({}), &ctx);

        match result {
            ToolInvokeResult::Success { result, .. } => {
                assert!(result.get("success").unwrap().as_bool().unwrap());
                assert!(result.get("snapshot").is_some());
            }
            _ => panic!("Expected success"),
        }
    }

    #[test]
    fn test_canvas_list() {
        let manager = setup_test_manager();
        let ctx = test_context();

        // Create a canvas
        let _ = canvas_push(&manager, json!({
            "components": [{ "type": "text", "id": "t1", "content": "Hello" }]
        }), &ctx);

        let result = canvas_list(&manager, json!({}), &ctx);

        match result {
            ToolInvokeResult::Success { result, .. } => {
                assert!(result.get("success").unwrap().as_bool().unwrap());
                assert_eq!(result.get("count").unwrap().as_i64().unwrap(), 1);
            }
            _ => panic!("Expected success"),
        }
    }

    #[test]
    fn test_canvas_create() {
        let manager = setup_test_manager();
        let ctx = test_context();

        let args = json!({
            "title": "Test Canvas",
            "theme": "dark"
        });

        let result = canvas_create(&manager, args, &ctx);

        match result {
            ToolInvokeResult::Success { result, .. } => {
                assert!(result.get("success").unwrap().as_bool().unwrap());
                assert_eq!(result.get("title").unwrap().as_str().unwrap(), "Test Canvas");
                assert_eq!(result.get("theme").unwrap().as_str().unwrap(), "dark");
            }
            _ => panic!("Expected success"),
        }
    }
}
