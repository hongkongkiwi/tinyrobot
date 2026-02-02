//! Canvas/A2UI system for agent-driven visual workspaces.
//!
//! Provides a visual surface where agents can render components,
//! create interactive UIs, and communicate with users visually.

pub mod manager;
pub mod types;

pub use manager::*;
pub use types::*;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Canvas-related errors
#[derive(Debug, Error)]
pub enum CanvasError {
    #[error("canvas not found: {0}")]
    NotFound(String),
    
    #[error("component not found: {0}")]
    ComponentNotFound(String),
    
    #[error("invalid component: {0}")]
    InvalidComponent(String),
    
    #[error("canvas host error: {0}")]
    HostError(String),
    
    #[error("storage error: {0}")]
    StorageError(String),
}

/// Result type for canvas operations
pub type CanvasResult<T> = Result<T, CanvasError>;

/// Canvas configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasConfig {
    pub enabled: bool,
    pub max_components_per_canvas: usize,
    pub max_canvases: usize,
    pub default_ttl_seconds: u64,
}

impl Default for CanvasConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_components_per_canvas: 100,
            max_canvases: 50,
            default_ttl_seconds: 3600,
        }
    }
}

/// Canvas event for real-time updates
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CanvasEvent {
    Updated {
        canvas_id: String,
        timestamp: u64,
    },
    ComponentAdded {
        canvas_id: String,
        component_id: String,
    },
    ComponentRemoved {
        canvas_id: String,
        component_id: String,
    },
    Interaction {
        canvas_id: String,
        component_id: String,
        interaction_type: String,
        data: serde_json::Value,
    },
    Reset {
        canvas_id: String,
        timestamp: u64,
    },
}

/// Get current timestamp in milliseconds
fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_canvas_config_default() {
        let config = CanvasConfig::default();
        assert!(config.enabled);
        assert_eq!(config.max_components_per_canvas, 100);
        assert_eq!(config.max_canvases, 50);
    }

    #[test]
    fn test_canvas_event_serialization() {
        let event = CanvasEvent::Updated {
            canvas_id: "test".to_string(),
            timestamp: 12345,
        };
        let json = serde_json::to_string(&event).unwrap();
        assert!(json.contains("updated"));
        assert!(json.contains("test"));
    }
}
