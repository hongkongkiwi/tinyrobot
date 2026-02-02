//! Canvas WebSocket Handlers
//!
//! WebSocket message handlers for canvas operations:
//! - canvas.create: Create new canvas
//! - canvas.push: Push components
//! - canvas.reset: Reset canvas
//! - canvas.patch: Update component
//! - canvas.snapshot: Get snapshot
//! - canvas.list: List canvases
//! - canvas.get: Get a specific canvas
//! - canvas.delete: Delete a canvas

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

use crate::canvas::{CanvasManager, Component, ComponentPatch};
use crate::server::ws::{
    error_shape, now_ms, ConnectionContext, ErrorShape, WsServerState, ERROR_INVALID_PARAMS,
    ERROR_NOT_FOUND, ERROR_UNAVAILABLE,
};

/// Handle canvas.create - Create a new canvas
pub fn handle_canvas_create(
    state: &WsServerState,
    _params: Option<&Value>,
    conn: &ConnectionContext,
) -> Result<Value, ErrorShape> {
    let manager = get_canvas_manager(state)?;

    let canvas = manager.create(&conn.session_key).map_err(|e| {
        error_shape(ERROR_INVALID_PARAMS, &format!("Failed to create canvas: {}", e), None)
    })?;

    Ok(json!({
        "success": true,
        "canvas": {
            "id": canvas.id,
            "session_key": canvas.session_key,
            "title": canvas.title,
            "theme": canvas.theme,
            "component_count": canvas.components.len(),
            "created_at": canvas.created_at
        }
    }))
}

/// Handle canvas.push - Push components to a canvas
pub fn handle_canvas_push(
    state: &WsServerState,
    params: Option<&Value>,
    conn: &ConnectionContext,
) -> Result<Value, ErrorShape> {
    let manager = get_canvas_manager(state)?;

    let params = params.ok_or_else(|| {
        error_shape(
            ERROR_UNAVAILABLE,
            "Parameters required",
            Some(json!({ "method": "canvas.push" })),
        )
    })?;

    // Get canvas ID or use default
    let canvas = if let Some(id) = params.get("canvas_id").and_then(|v| v.as_str()) {
        manager.get(id).ok_or_else(|| {
            error_shape(
                ERROR_NOT_FOUND,
                &format!("Canvas not found: {}", id),
                Some(json!({ "canvas_id": id })),
            )
        })?
    } else {
        manager.get_or_create(&conn.session_key).map_err(|e| {
            error_shape(ERROR_UNAVAILABLE, &e.to_string(), None)
        })?
    };

    // Parse components
    let components_json = params
        .get("components")
        .and_then(|v| v.as_array())
        .ok_or_else(|| {
            error_shape(
                ERROR_UNAVAILABLE,
                "'components' array is required",
                None,
            )
        })?;

    let mut components = Vec::new();
    for comp_json in components_json {
        let component: Component = serde_json::from_value(comp_json.clone()).map_err(|e| {
            error_shape(
                ERROR_UNAVAILABLE,
                &format!("Invalid component: {}", e),
                Some(json!({ "component": comp_json })),
            )
        })?;
        components.push(component);
    }

    // Push components
    manager.push(&canvas.id, components).map_err(|e| {
        error_shape(
            ERROR_UNAVAILABLE,
            &format!("Failed to push components: {}", e),
            None,
        )
    })?;

    Ok(json!({
        "success": true,
        "canvas_id": canvas.id,
        "components_added": components_json.len(),
        "total_components": manager.get(&canvas.id).map(|c| c.components.len()).unwrap_or(0)
    }))
}

/// Handle canvas.reset - Reset/clear a canvas
pub fn handle_canvas_reset(
    state: &WsServerState,
    params: Option<&Value>,
    conn: &ConnectionContext,
) -> Result<Value, ErrorShape> {
    let manager = get_canvas_manager(state)?;

    let canvas_id = if let Some(id) = params.and_then(|p| p.get("canvas_id")).and_then(|v| v.as_str()) {
        id.to_string()
    } else {
        let canvas = manager.get_or_create(&conn.session_key).map_err(|e| {
            error_shape(ERROR_UNAVAILABLE, &e.to_string(), None)
        })?;
        canvas.id
    };

    manager.reset(&canvas_id).map_err(|e| {
        error_shape(
            ERROR_NOT_FOUND,
            &e.to_string(),
            Some(json!({ "canvas_id": canvas_id })),
        )
    })?;

    // Note: Title update on reset is not supported in current Canvas implementation

    Ok(json!({
        "success": true,
        "canvas_id": canvas_id,
        "message": "Canvas reset successfully"
    }))
}

/// Handle canvas.patch - Update a component
pub fn handle_canvas_patch(
    state: &WsServerState,
    params: Option<&Value>,
    conn: &ConnectionContext,
) -> Result<Value, ErrorShape> {
    let manager = get_canvas_manager(state)?;

    let params = params.ok_or_else(|| {
        error_shape(
            ERROR_UNAVAILABLE,
            "Parameters required",
            Some(json!({ "method": "canvas.patch" })),
        )
    })?;

    // Get canvas ID
    let canvas_id = if let Some(id) = params.get("canvas_id").and_then(|v| v.as_str()) {
        id.to_string()
    } else {
        let canvas = manager.get_or_create(&conn.session_key).map_err(|e| {
            error_shape(ERROR_UNAVAILABLE, &e.to_string(), None)
        })?;
        canvas.id
    };

    // Get component ID
    let component_id = params
        .get("component_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            error_shape(
                ERROR_UNAVAILABLE,
                "'component_id' is required",
                None,
            )
        })?;

    // Parse patch
    let patch: ComponentPatch = params
        .get("patch")
        .cloned()
        .ok_or_else(|| {
            error_shape(
                ERROR_UNAVAILABLE,
                "'patch' is required",
                None,
            )
        })
        .and_then(|p| {
            serde_json::from_value(p).map_err(|e| {
                error_shape(
                    ERROR_UNAVAILABLE,
                    &format!("Invalid patch: {}", e),
                    None,
                )
            })
        })?;

    manager.patch(&canvas_id, component_id, patch).map_err(|e| {
        error_shape(
            match e {
                crate::canvas::CanvasError::NotFound(_) => ERROR_NOT_FOUND,
                _ => ERROR_UNAVAILABLE,
            },
            &e.to_string(),
            Some(json!({
                "canvas_id": canvas_id,
                "component_id": component_id
            })),
        )
    })?;

    Ok(json!({
        "success": true,
        "canvas_id": canvas_id,
        "component_id": component_id,
        "message": "Component patched successfully"
    }))
}

/// Handle canvas.snapshot - Get canvas snapshot
pub fn handle_canvas_snapshot(
    state: &WsServerState,
    params: Option<&Value>,
    conn: &ConnectionContext,
) -> Result<Value, ErrorShape> {
    let manager = get_canvas_manager(state)?;

    // Get canvas ID
    let canvas_id = if let Some(id) = params.and_then(|p| p.get("canvas_id")).and_then(|v| v.as_str()) {
        id.to_string()
    } else {
        let canvas = manager.get_or_create(&conn.session_key).map_err(|e| {
            error_shape(ERROR_UNAVAILABLE, &e.to_string(), None)
        })?;
        canvas.id
    };

    let snapshot = manager.snapshot(&canvas_id).map_err(|e| {
        error_shape(
            ERROR_NOT_FOUND,
            &e.to_string(),
            Some(json!({ "canvas_id": canvas_id })),
        )
    })?;

    Ok(json!({
        "success": true,
        "snapshot": snapshot
    }))
}

/// Handle canvas.list - List canvases for the session
pub fn handle_canvas_list(
    state: &WsServerState,
    _params: Option<&Value>,
    conn: &ConnectionContext,
) -> Result<Value, ErrorShape> {
    let manager = get_canvas_manager(state)?;

    let canvases: Vec<_> = manager.get_by_session(&conn.session_key).into_iter().collect();

    let canvas_list: Vec<Value> = canvases
        .iter()
        .map(|c| {
            json!({
                "id": c.id,
                "title": c.title,
                "theme": c.theme,
                "component_count": c.components.len(),
                "created_at": c.created_at,
                "updated_at": c.updated_at
            })
        })
        .collect();

    Ok(json!({
        "success": true,
        "count": canvas_list.len(),
        "canvases": canvas_list,
        "session_key": conn.session_key
    }))
}

/// Handle canvas.get - Get a specific canvas
pub fn handle_canvas_get(
    state: &WsServerState,
    params: Option<&Value>,
    conn: &ConnectionContext,
) -> Result<Value, ErrorShape> {
    let manager = get_canvas_manager(state)?;

    let params = params.ok_or_else(|| {
        error_shape(
            ERROR_UNAVAILABLE,
            "Parameters required",
            Some(json!({ "method": "canvas.get" })),
        )
    })?;

    // Get canvas ID or use default
    let canvas = if let Some(id) = params.get("canvas_id").and_then(|v| v.as_str()) {
        manager.get(id).ok_or_else(|| {
            error_shape(
                ERROR_NOT_FOUND,
                &format!("Canvas not found: {}", id),
                Some(json!({ "canvas_id": id })),
            )
        })?
    } else {
        manager.get_or_create(&conn.session_key).map_err(|e| {
            error_shape(ERROR_UNAVAILABLE, &e.to_string(), None)
        })?
    };

    Ok(json!({
        "success": true,
        "canvas": {
            "id": canvas.id,
            "session_key": canvas.session_key,
            "title": canvas.title,
            "theme": canvas.theme,
            "components": canvas.components,
            "created_at": canvas.created_at,
            "updated_at": canvas.updated_at
        }
    }))
}

/// Handle canvas.delete - Delete a canvas
pub fn handle_canvas_delete(
    state: &WsServerState,
    params: Option<&Value>,
    _conn: &ConnectionContext,
) -> Result<Value, ErrorShape> {
    let manager = get_canvas_manager(state)?;

    let canvas_id = params
        .and_then(|p| p.get("canvas_id"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            error_shape(
                ERROR_UNAVAILABLE,
                "'canvas_id' is required",
                None,
            )
        })?;

    manager.delete(canvas_id).map_err(|e| {
        error_shape(
            ERROR_NOT_FOUND,
            &e.to_string(),
            Some(json!({ "canvas_id": canvas_id })),
        )
    })?;

    Ok(json!({
        "success": true,
        "canvas_id": canvas_id,
        "message": "Canvas deleted successfully"
    }))
}

/// Get canvas manager from server state
fn get_canvas_manager(state: &WsServerState) -> Result<Arc<CanvasManager>, ErrorShape> {
    state.canvas_manager().ok_or_else(|| {
        error_shape(
            ERROR_UNAVAILABLE,
            "Canvas system not initialized",
            None,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::CanvasManager;
    use crate::server::ws::{ClientInfo, WsServerConfig};

    fn create_test_state() -> WsServerState {
        WsServerState::new(WsServerConfig::default())
            .with_canvas_manager(Arc::new(CanvasManager::default()))
    }

    fn create_test_context(session_key: &str) -> ConnectionContext {
        ConnectionContext {
            conn_id: "test-conn".to_string(),
            session_key: session_key.to_string(),
            client: ClientInfo {
                id: "test".to_string(),
                version: "1.0".to_string(),
                platform: "test".to_string(),
                mode: "test".to_string(),
                device_family: None,
                model_identifier: None,
                instance_id: None,
                display_name: None,
            },
            role: "admin".to_string(),
            scopes: vec![],
            device_id: None,
        }
    }

    #[test]
    fn test_canvas_create() {
        let state = create_test_state();
        let conn = create_test_context("test-session");

        let result = handle_canvas_create(
            &state,
            Some(&json!({ "title": "Test Canvas" })),
            &conn,
        );

        assert!(result.is_ok());
        let value = result.unwrap();
        assert!(value.get("success").unwrap().as_bool().unwrap());
        assert_eq!(value["canvas"]["title"], "Test Canvas");
    }

    #[test]
    fn test_canvas_push() {
        let state = create_test_state();
        let conn = create_test_context("test-session");

        // Push components
        let result = handle_canvas_push(
            &state,
            Some(&json!({
                "components": [
                    { "type": "text", "id": "t1", "content": "Hello" }
                ]
            })),
            &conn,
        );

        assert!(result.is_ok());
        let value = result.unwrap();
        assert!(value.get("success").unwrap().as_bool().unwrap());
        assert_eq!(value["components_added"], 1);
    }

    #[test]
    fn test_canvas_list() {
        let state = create_test_state();
        let conn = create_test_context("test-session");

        // Create a canvas first
        let _ = handle_canvas_create(&state, None, &conn);

        // List canvases
        let result = handle_canvas_list(&state, None, &conn);

        assert!(result.is_ok());
        let value = result.unwrap();
        assert!(value.get("success").unwrap().as_bool().unwrap());
        assert_eq!(value["count"], 1);
    }
}
