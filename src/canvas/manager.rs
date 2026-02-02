//! Canvas manager for creating and managing canvas instances.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::RwLock;
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::canvas::{Canvas, CanvasConfig, CanvasError, CanvasEvent, CanvasResult, Component, ComponentPatch};

/// Manages canvas instances and their lifecycle
#[derive(Debug)]
pub struct CanvasManager {
    config: CanvasConfig,
    canvases: RwLock<HashMap<String, Canvas>>,
    by_session: RwLock<HashMap<String, String>>, // session_key -> canvas_id
    subscribers: RwLock<HashMap<String, Vec<mpsc::UnboundedSender<CanvasEvent>>>>,
}

impl CanvasManager {
    /// Create a new canvas manager
    pub fn new(config: CanvasConfig) -> Self {
        Self {
            config,
            canvases: RwLock::new(HashMap::new()),
            by_session: RwLock::new(HashMap::new()),
            subscribers: RwLock::new(HashMap::new()),
        }
    }

    /// Create with default configuration
    pub fn default() -> Self {
        Self::new(CanvasConfig::default())
    }

    /// Create a new canvas for a session
    pub fn create(&self, session_key: impl Into<String>) -> CanvasResult<Canvas> {
        if !self.config.enabled {
            return Err(CanvasError::HostError("canvas disabled".to_string()));
        }

        let session_key = session_key.into();
        let canvas_id = Uuid::new_v4().to_string();
        let canvas = Canvas::new(canvas_id.clone(), session_key.clone());

        // Check canvas limit
        {
            let canvases = self.canvases.read();
            if canvases.len() >= self.config.max_canvases {
                return Err(CanvasError::StorageError(
                    format!("maximum canvases reached: {}", self.config.max_canvases)
                ));
            }
        }

        // Store canvas
        {
            let mut canvases = self.canvases.write();
            canvases.insert(canvas_id.clone(), canvas.clone());
        }

        // Map session to canvas
        {
            let mut by_session = self.by_session.write();
            by_session.insert(session_key, canvas_id);
        }

        Ok(canvas)
    }

    /// Get or create canvas for session
    pub fn get_or_create(&self, session_key: impl Into<String>) -> CanvasResult<Canvas> {
        let session_key = session_key.into();
        
        // Check if exists
        {
            let by_session = self.by_session.read();
            if let Some(canvas_id) = by_session.get(&session_key) {
                let canvases = self.canvases.read();
                if let Some(canvas) = canvases.get(canvas_id) {
                    return Ok(canvas.clone());
                }
            }
        }

        // Create new
        self.create(session_key)
    }

    /// Get canvas by ID
    pub fn get(&self, canvas_id: &str) -> Option<Canvas> {
        let canvases = self.canvases.read();
        canvases.get(canvas_id).cloned()
    }

    /// Get canvas by session key
    pub fn get_by_session(&self, session_key: &str) -> Option<Canvas> {
        let by_session = self.by_session.read();
        by_session.get(session_key)
            .and_then(|id| self.get(id))
    }

    /// Push components to a canvas
    pub fn push(&self, canvas_id: &str, components: Vec<Component>) -> CanvasResult<()> {
        let mut canvases = self.canvases.write();
        let canvas = canvases.get_mut(canvas_id)
            .ok_or_else(|| CanvasError::NotFound(canvas_id.to_string()))?;

        // Check component limit
        if canvas.components.len() + components.len() > self.config.max_components_per_canvas {
            return Err(CanvasError::InvalidComponent(
                format!("would exceed max components: {}", self.config.max_components_per_canvas)
            ));
        }

        // Add components
        for component in components {
            canvas.add_component(component);
        }

        // Notify subscribers
        drop(canvases);
        self.emit_event(CanvasEvent::Updated {
            canvas_id: canvas_id.to_string(),
            timestamp: now_ms(),
        });

        Ok(())
    }

    /// Reset/clear a canvas
    pub fn reset(&self, canvas_id: &str) -> CanvasResult<()> {
        {
            let mut canvases = self.canvases.write();
            let canvas = canvases.get_mut(canvas_id)
                .ok_or_else(|| CanvasError::NotFound(canvas_id.to_string()))?;
            canvas.reset();
        }

        self.emit_event(CanvasEvent::Reset {
            canvas_id: canvas_id.to_string(),
            timestamp: now_ms(),
        });

        Ok(())
    }

    /// Patch/update a specific component
    pub fn patch(&self, canvas_id: &str, component_id: &str, patch: ComponentPatch) -> CanvasResult<()> {
        let mut canvases = self.canvases.write();
        let canvas = canvases.get_mut(canvas_id)
            .ok_or_else(|| CanvasError::NotFound(canvas_id.to_string()))?;

        let component = canvas.get_component_mut(component_id)
            .ok_or_else(|| CanvasError::ComponentNotFound(component_id.to_string()))?;

        // Apply patch based on component type
        match component {
            Component::Text { content, .. } => {
                if let Some(new_content) = patch.content {
                    *content = new_content;
                }
            }
            Component::Progress { value, label, .. } => {
                if let Some(new_value) = patch.value {
                    *value = new_value;
                }
                if let Some(new_label) = patch.message {
                    *label = Some(new_label);
                }
            }
            Component::Status { status, message, .. } => {
                if let Some(new_status) = patch.status {
                    *status = new_status;
                }
                if let Some(new_message) = patch.message {
                    *message = new_message;
                }
            }
            _ => {}
        }

        canvas.updated_at = now_ms();

        drop(canvases);
        self.emit_event(CanvasEvent::Updated {
            canvas_id: canvas_id.to_string(),
            timestamp: now_ms(),
        });

        Ok(())
    }

    /// Remove a specific component
    pub fn remove_component(&self, canvas_id: &str, component_id: &str) -> CanvasResult<bool> {
        let mut canvases = self.canvases.write();
        let canvas = canvases.get_mut(canvas_id)
            .ok_or_else(|| CanvasError::NotFound(canvas_id.to_string()))?;

        let removed = canvas.remove_component(component_id);

        if removed {
            drop(canvases);
            self.emit_event(CanvasEvent::ComponentRemoved {
                canvas_id: canvas_id.to_string(),
                component_id: component_id.to_string(),
            });
        }

        Ok(removed)
    }

    /// Get snapshot of canvas state
    pub fn snapshot(&self, canvas_id: &str) -> CanvasResult<serde_json::Value> {
        let canvases = self.canvases.read();
        let canvas = canvases.get(canvas_id)
            .ok_or_else(|| CanvasError::NotFound(canvas_id.to_string()))?;

        Ok(serde_json::json!({
            "id": canvas.id,
            "sessionKey": canvas.session_key,
            "title": canvas.title,
            "components": canvas.components,
            "createdAt": canvas.created_at,
            "updatedAt": canvas.updated_at,
            "theme": canvas.theme,
        }))
    }

    /// Subscribe to canvas events
    pub fn subscribe(&self, canvas_id: &str, tx: mpsc::UnboundedSender<CanvasEvent>) {
        let mut subscribers = self.subscribers.write();
        subscribers.entry(canvas_id.to_string())
            .or_insert_with(Vec::new)
            .push(tx);
    }

    /// Unsubscribe from canvas events
    pub fn unsubscribe(&self, canvas_id: &str, tx: &mpsc::UnboundedSender<CanvasEvent>) {
        let mut subscribers = self.subscribers.write();
        if let Some(list) = subscribers.get_mut(canvas_id) {
            list.retain(|s| !channel_ptr_eq(s, tx));
        }
    }

    /// Emit event to subscribers
    fn emit_event(&self, event: CanvasEvent) {
        let canvas_id = match &event {
            CanvasEvent::Updated { canvas_id, .. } => canvas_id,
            CanvasEvent::ComponentAdded { canvas_id, .. } => canvas_id,
            CanvasEvent::ComponentRemoved { canvas_id, .. } => canvas_id,
            CanvasEvent::Interaction { canvas_id, .. } => canvas_id,
            CanvasEvent::Reset { canvas_id, .. } => canvas_id,
        };

        let subscribers = self.subscribers.read();
        if let Some(list) = subscribers.get(canvas_id) {
            for tx in list {
                let _ = tx.send(event.clone());
            }
        }
    }

    /// List all canvases
    pub fn list(&self) -> Vec<Canvas> {
        let canvases = self.canvases.read();
        canvases.values().cloned().collect()
    }

    /// Delete a canvas
    pub fn delete(&self, canvas_id: &str) -> CanvasResult<bool> {
        let mut canvases = self.canvases.write();
        let canvas = canvases.remove(canvas_id)
            .ok_or_else(|| CanvasError::NotFound(canvas_id.to_string()))?;

        // Remove session mapping
        let mut by_session = self.by_session.write();
        by_session.remove(&canvas.session_key);

        // Remove subscribers
        let mut subscribers = self.subscribers.write();
        subscribers.remove(canvas_id);

        Ok(true)
    }

    /// Get manager status
    pub fn status(&self) -> CanvasManagerStatus {
        let canvases = self.canvases.read();
        CanvasManagerStatus {
            enabled: self.config.enabled,
            canvas_count: canvases.len(),
            max_canvases: self.config.max_canvases,
        }
    }
}

/// Status snapshot of the canvas manager
#[derive(Debug, Clone)]
pub struct CanvasManagerStatus {
    pub enabled: bool,
    pub canvas_count: usize,
    pub max_canvases: usize,
}

fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// Helper function to compare channel pointers
fn channel_ptr_eq<T>(a: &mpsc::UnboundedSender<T>, b: &mpsc::UnboundedSender<T>) -> bool {
    std::ptr::eq(a as *const _, b as *const _)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_canvas() {
        let manager = CanvasManager::default();
        let canvas = manager.create("session1").unwrap();
        assert_eq!(canvas.session_key, "session1");
        assert!(canvas.components.is_empty());
    }

    #[test]
    fn test_get_or_create() {
        let manager = CanvasManager::default();
        let canvas1 = manager.get_or_create("session1").unwrap();
        let canvas2 = manager.get_or_create("session1").unwrap();
        assert_eq!(canvas1.id, canvas2.id);
    }

    #[test]
    fn test_push_components() {
        let manager = CanvasManager::default();
        let canvas = manager.create("session1").unwrap();
        
        manager.push(&canvas.id, vec![
            crate::canvas::Component::Text {
                id: "t1".to_string(),
                content: "Hello".to_string(),
                style: None,
            }
        ]).unwrap();

        let updated = manager.get(&canvas.id).unwrap();
        assert_eq!(updated.components.len(), 1);
    }

    #[test]
    fn test_reset_canvas() {
        let manager = CanvasManager::default();
        let canvas = manager.create("session1").unwrap();
        
        manager.push(&canvas.id, vec![
            crate::canvas::Component::Divider { id: "d1".to_string() }
        ]).unwrap();
        
        manager.reset(&canvas.id).unwrap();
        
        let updated = manager.get(&canvas.id).unwrap();
        assert!(updated.components.is_empty());
    }

    #[test]
    fn test_delete_canvas() {
        let manager = CanvasManager::default();
        let canvas = manager.create("session1").unwrap();
        let id = canvas.id.clone();
        
        assert!(manager.delete(&id).unwrap());
        assert!(manager.get(&id).is_none());
    }
}
