//! Canvas component types for A2UI (Agent-to-UI) protocol.

use serde::{Deserialize, Serialize};

/// A canvas instance
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Canvas {
    pub id: String,
    pub session_key: String,
    pub title: Option<String>,
    pub components: Vec<Component>,
    pub created_at: u64,
    pub updated_at: u64,
    pub theme: String,
}

impl Canvas {
    pub fn new(id: String, session_key: String) -> Self {
        let now = now_ms();
        Self {
            id,
            session_key,
            title: None,
            components: Vec::new(),
            created_at: now,
            updated_at: now,
            theme: "dark".to_string(),
        }
    }

    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn add_component(&mut self, component: Component) {
        self.components.push(component);
        self.updated_at = now_ms();
    }

    pub fn remove_component(&mut self, component_id: &str) -> bool {
        let initial_len = self.components.len();
        self.components.retain(|c| c.id() != component_id);
        if self.components.len() != initial_len {
            self.updated_at = now_ms();
            true
        } else {
            false
        }
    }

    pub fn get_component(&self, id: &str) -> Option<&Component> {
        self.components.iter().find(|c| c.id() == id)
    }

    pub fn get_component_mut(&mut self, id: &str) -> Option<&mut Component> {
        self.components.iter_mut().find(|c| c.id() == id)
    }

    pub fn reset(&mut self) {
        self.components.clear();
        self.updated_at = now_ms();
    }
}

/// UI Component types that agents can render
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Component {
    /// Plain text display
    Text {
        id: String,
        content: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        style: Option<TextStyle>,
    },

    /// Markdown-formatted text
    Markdown {
        id: String,
        content: String,
    },

    /// Clickable button
    Button {
        id: String,
        label: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        action: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        variant: Option<ButtonVariant>,
    },

    /// Text input field
    Input {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        value: Option<String>,
    },

    /// Container card with optional title
    Card {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        children: Vec<Component>,
    },

    /// Data table
    Table {
        id: String,
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },

    /// Progress indicator
    Progress {
        id: String,
        value: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        max: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },

    /// Status indicator with message
    Status {
        id: String,
        status: StatusType,
        message: String,
    },

    /// Code block with syntax highlighting
    Code {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        language: Option<String>,
        code: String,
    },

    /// Image display
    Image {
        id: String,
        url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        alt: Option<String>,
    },

    /// List of items
    List {
        id: String,
        items: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        ordered: Option<bool>,
    },

    /// Divider/horizontal rule
    Divider { id: String },
}

impl Component {
    pub fn id(&self) -> &str {
        match self {
            Component::Text { id, .. } => id,
            Component::Markdown { id, .. } => id,
            Component::Button { id, .. } => id,
            Component::Input { id, .. } => id,
            Component::Card { id, .. } => id,
            Component::Table { id, .. } => id,
            Component::Progress { id, .. } => id,
            Component::Status { id, .. } => id,
            Component::Code { id, .. } => id,
            Component::Image { id, .. } => id,
            Component::List { id, .. } => id,
            Component::Divider { id } => id,
        }
    }
}

/// Text styling options
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TextStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<String>, // "sm", "md", "lg", "xl"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<String>, // "normal", "bold"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// Button visual variants
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Danger,
    Ghost,
}

/// Status indicator types
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StatusType {
    Info,
    Success,
    Warning,
    Error,
    Loading,
}

/// Patch for updating a component
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ComponentPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<StatusType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub extra: Option<serde_json::Value>,
}

/// Canvas snapshot for saving state
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CanvasSnapshot {
    pub canvas_id: String,
    pub timestamp: u64,
    pub component_count: usize,
    pub data: serde_json::Value,
}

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
    fn test_canvas_new() {
        let canvas = Canvas::new("c1".to_string(), "session1".to_string());
        assert_eq!(canvas.id, "c1");
        assert_eq!(canvas.session_key, "session1");
        assert!(canvas.components.is_empty());
    }

    #[test]
    fn test_canvas_add_component() {
        let mut canvas = Canvas::new("c1".to_string(), "session1".to_string());
        let text = Component::Text {
            id: "t1".to_string(),
            content: "Hello".to_string(),
            style: None,
        };
        canvas.add_component(text);
        assert_eq!(canvas.components.len(), 1);
    }

    #[test]
    fn test_component_id() {
        let text = Component::Text {
            id: "t1".to_string(),
            content: "Hello".to_string(),
            style: None,
        };
        assert_eq!(text.id(), "t1");
    }

    #[test]
    fn test_canvas_reset() {
        let mut canvas = Canvas::new("c1".to_string(), "session1".to_string());
        canvas.add_component(Component::Divider { id: "d1".to_string() });
        canvas.reset();
        assert!(canvas.components.is_empty());
    }

    #[test]
    fn test_component_serialization() {
        let button = Component::Button {
            id: "b1".to_string(),
            label: "Click me".to_string(),
            action: Some("do_something".to_string()),
            variant: Some(ButtonVariant::Primary),
        };
        let json = serde_json::to_string(&button).unwrap();
        assert!(json.contains("button"));
        assert!(json.contains("Click me"));
    }
}
