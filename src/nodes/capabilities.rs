//! Node capabilities system for device-specific functionality.
//!
//! Based on OpenClaw's node system - devices advertise capabilities
//! and the gateway can invoke actions on them.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A capability that a node can advertise
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum NodeCapability {
    /// Execute system commands
    SystemRun {
        /// Whether elevated/root access is available
        elevated: bool,
        /// Available shell
        shell: String,
    },
    
    /// Post system notifications
    SystemNotify,
    
    /// Camera access (photos/videos)
    Camera {
        /// Can take photos
        photo: bool,
        /// Can record video
        video: bool,
        /// Available cameras (front, back, etc)
        #[serde(skip_serializing_if = "Option::is_none")]
        cameras: Option<Vec<String>>,
    },
    
    /// Screen recording
    ScreenRecord {
        /// Can record with audio
        with_audio: bool,
    },
    
    /// Location/GPS access
    Location {
        /// Accuracy in meters
        accuracy: f64,
    },
    
    /// Canvas rendering surface
    Canvas {
        /// Supported component types
        components: Vec<String>,
    },
    
    /// Text-to-speech
    Tts {
        /// Available voices
        voices: Vec<String>,
    },
    
    /// Speech-to-text / Voice recognition
    Stt {
        /// Continuous listening supported
        continuous: bool,
    },
    
    /// Voice wake word detection
    VoiceWake {
        /// Supported wake phrases
        phrases: Vec<String>,
    },
    
    /// File system access
    Files {
        /// Can read files
        read: bool,
        /// Can write files
        write: bool,
    },
    
    /// Browser control
    Browser {
        /// Can control browser
        control: bool,
    },
    
    /// Clipboard access
    Clipboard {
        /// Can read clipboard
        read: bool,
        /// Can write clipboard
        write: bool,
    },
}

impl NodeCapability {
    /// Get the capability type name
    pub fn type_name(&self) -> &'static str {
        match self {
            NodeCapability::SystemRun { .. } => "system.run",
            NodeCapability::SystemNotify => "system.notify",
            NodeCapability::Camera { .. } => "camera",
            NodeCapability::ScreenRecord { .. } => "screen.record",
            NodeCapability::Location { .. } => "location",
            NodeCapability::Canvas { .. } => "canvas",
            NodeCapability::Tts { .. } => "tts",
            NodeCapability::Stt { .. } => "stt",
            NodeCapability::VoiceWake { .. } => "voicewake",
            NodeCapability::Files { .. } => "files",
            NodeCapability::Browser { .. } => "browser",
            NodeCapability::Clipboard { .. } => "clipboard",
        }
    }
}

/// Permission status for TCC (macOS) or Android permissions
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PermissionStatus {
    /// Permission granted
    Granted,
    /// Permission denied
    Denied,
    /// Permission not determined/requested yet
    NotDetermined,
    /// Permission restricted (e.g., by parental controls)
    Restricted,
}

/// Map of permission types to their status
pub type PermissionMap = HashMap<String, PermissionStatus>;

/// Node capabilities advertisement
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    /// Available capabilities
    pub capabilities: Vec<NodeCapability>,
    
    /// Permission status for each capability
    #[serde(default)]
    pub permissions: PermissionMap,
    
    /// Platform (darwin, linux, android, windows)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    
    /// Platform version
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform_version: Option<String>,
    
    /// App version
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
}

impl Capabilities {
    /// Create empty capabilities
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a capability
    pub fn with_capability(mut self, cap: NodeCapability) -> Self {
        self.capabilities.push(cap);
        self
    }

    /// Check if node has a specific capability
    pub fn has_capability(&self, type_name: &str) -> bool {
        self.capabilities.iter().any(|c| c.type_name() == type_name)
    }

    /// Get a specific capability
    pub fn get_capability(&self, type_name: &str) -> Option<&NodeCapability> {
        self.capabilities.iter().find(|c| c.type_name() == type_name)
    }

    /// Check if permission is granted for a capability
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.get(permission)
            .map(|p| *p == PermissionStatus::Granted)
            .unwrap_or(false)
    }

    /// Get capabilities that require screen recording permission
    pub fn screen_recording_capabilities(&self) -> Vec<&NodeCapability> {
        self.capabilities.iter()
            .filter(|c| matches!(c, NodeCapability::ScreenRecord { .. }))
            .collect()
    }

    /// Get all capability type names
    pub fn capability_names(&self) -> Vec<&str> {
        self.capabilities.iter()
            .map(|c| c.type_name())
            .collect()
    }
}

/// Request to invoke a capability on a node
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeInvokeRequest {
    /// The capability to invoke
    pub capability: String,
    
    /// The action/method to call
    pub action: String,
    
    /// Parameters for the action
    #[serde(default)]
    pub params: serde_json::Value,
    
    /// Whether this requires screen recording permission
    #[serde(default)]
    pub needs_screen_recording: bool,
    
    /// Request timeout in seconds
    #[serde(default = "default_timeout")]
    pub timeout_seconds: u64,
}

fn default_timeout() -> u64 {
    30
}

/// Response from a node invocation
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeInvokeResponse {
    /// Whether the invocation succeeded
    pub success: bool,
    
    /// Result data (if success)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    
    /// Error message (if failed)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    
    /// Error code (if failed)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
}

impl NodeInvokeResponse {
    /// Create a successful response
    pub fn success(result: impl Serialize) -> Self {
        Self {
            success: true,
            result: serde_json::to_value(result).ok(),
            error: None,
            error_code: None,
        }
    }

    /// Create an error response
    pub fn error(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            success: false,
            result: None,
            error: Some(message.into()),
            error_code: Some(code.into()),
        }
    }

    /// Create a permission denied response
    pub fn permission_denied(capability: &str) -> Self {
        Self::error(
            "PERMISSION_DENIED",
            format!("Permission denied for capability: {}", capability)
        )
    }

    /// Create a capability not found response
    pub fn capability_not_found(capability: &str) -> Self {
        Self::error(
            "CAPABILITY_NOT_FOUND",
            format!("Capability not found: {}", capability)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_capabilities_new() {
        let caps = Capabilities::new()
            .with_capability(NodeCapability::SystemNotify)
            .with_capability(NodeCapability::Camera { photo: true, video: false, cameras: None });
        
        assert_eq!(caps.capabilities.len(), 2);
        assert!(caps.has_capability("system.notify"));
        assert!(caps.has_capability("camera"));
        assert!(!caps.has_capability("location"));
    }

    #[test]
    fn test_capability_type_name() {
        let cap = NodeCapability::SystemRun { elevated: false, shell: "bash".to_string() };
        assert_eq!(cap.type_name(), "system.run");
        
        let cap = NodeCapability::SystemNotify;
        assert_eq!(cap.type_name(), "system.notify");
    }

    #[test]
    fn test_invoke_response_success() {
        let resp = NodeInvokeResponse::success(serde_json::json!({ "data": "value" }));
        assert!(resp.success);
        assert!(resp.result.is_some());
        assert!(resp.error.is_none());
    }

    #[test]
    fn test_invoke_response_error() {
        let resp = NodeInvokeResponse::error("FAILED", "Something went wrong");
        assert!(!resp.success);
        assert!(resp.error.is_some());
        assert_eq!(resp.error_code, Some("FAILED".to_string()));
    }

    #[test]
    fn test_invoke_response_permission_denied() {
        let resp = NodeInvokeResponse::permission_denied("camera");
        assert!(!resp.success);
        assert_eq!(resp.error_code, Some("PERMISSION_DENIED".to_string()));
    }

    #[test]
    fn test_capabilities_serialization() {
        let caps = Capabilities::new()
            .with_capability(NodeCapability::Camera {
                photo: true,
                video: true,
                cameras: Some(vec!["front".to_string(), "back".to_string()]),
            });
        
        let json = serde_json::to_string(&caps).unwrap();
        assert!(json.contains("camera"));
        assert!(json.contains("front"));
    }
}
