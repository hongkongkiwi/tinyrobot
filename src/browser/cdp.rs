//! Chrome DevTools Protocol (CDP) Wrapper
//!
//! Provides a simplified interface for CDP operations used by the browser automation tools.
//! This module abstracts the low-level CDP protocol details.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// CDP command types
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CdpCommand {
    /// Navigate to a URL
    Navigate { url: String },
    /// Reload the page
    Reload { ignore_cache: bool },
    /// Go back in history
    GoBack,
    /// Go forward in history
    GoForward,
    /// Evaluate JavaScript
    Evaluate { expression: String },
    /// Query selector
    QuerySelector { selector: String },
    /// Query all selectors
    QuerySelectorAll { selector: String },
    /// Click element
    Click { node_id: u32 },
    /// Type text
    Type { node_id: u32, text: String },
    /// Get document
    GetDocument,
    /// Capture screenshot
    CaptureScreenshot {
        format: ScreenshotFormat,
        full_page: bool,
    },
    /// Get page content
    GetContent,
    /// Set viewport
    SetViewport {
        width: u32,
        height: u32,
        device_scale_factor: Option<f64>,
    },
    /// Enable network domain
    EnableNetwork,
    /// Disable network domain
    DisableNetwork,
    /// Get all cookies
    GetCookies,
    /// Delete cookie
    DeleteCookie { name: String, url: String },
}

/// Screenshot format
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenshotFormat {
    Png,
    Jpeg,
    Webp,
}

impl Default for ScreenshotFormat {
    fn default() -> Self {
        Self::Png
    }
}

/// CDP response wrapper
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CdpResponse {
    /// Whether the command succeeded
    pub success: bool,
    /// Response data
    pub data: Option<Value>,
    /// Error message if failed
    pub error: Option<String>,
}

impl CdpResponse {
    /// Create a successful response
    pub fn success(data: impl Into<Value>) -> Self {
        Self {
            success: true,
            data: Some(data.into()),
            error: None,
        }
    }

    /// Create an error response
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            success: false,
            data: None,
            error: Some(message.into()),
        }
    }
}

/// DOM node information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomNode {
    /// Node ID
    pub node_id: u32,
    /// Node type
    pub node_type: u32,
    /// Node name
    pub node_name: String,
    /// Local name
    pub local_name: String,
    /// Node value
    pub node_value: String,
    /// Child node IDs
    pub child_node_ids: Vec<u32>,
    /// Attributes as key-value pairs
    pub attributes: Vec<String>,
}

/// Network request information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkRequest {
    /// Request ID
    pub request_id: String,
    /// Request URL
    pub url: String,
    /// Request method
    pub method: String,
    /// Request headers
    pub headers: Value,
    /// Post data
    pub post_data: Option<String>,
}

/// Network response information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkResponse {
    /// Request ID
    pub request_id: String,
    /// Response URL
    pub url: String,
    /// Status code
    pub status: u32,
    /// Status text
    pub status_text: String,
    /// Response headers
    pub headers: Value,
    /// Response body size
    pub encoded_data_length: u64,
}

/// Console message
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsoleMessage {
    /// Message level
    pub level: String,
    /// Message text
    pub text: String,
    /// Source URL
    pub url: Option<String>,
    /// Line number
    pub line: Option<u32>,
    /// Column number
    pub column: Option<u32>,
}

/// Page metrics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageMetrics {
    /// Document title
    pub title: String,
    /// Document URL
    pub url: String,
    /// Document ready state
    pub ready_state: String,
    /// Number of DOM nodes
    pub node_count: u32,
    /// Page load time in milliseconds
    pub load_time_ms: Option<u64>,
}

/// Viewport configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewportConfig {
    /// Viewport width
    pub width: u32,
    /// Viewport height
    pub height: u32,
    /// Device scale factor
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_scale_factor: Option<f64>,
    /// Mobile emulation
    #[serde(default)]
    pub is_mobile: bool,
    /// Touch enabled
    #[serde(default)]
    pub has_touch: bool,
    /// Landscape orientation
    #[serde(default)]
    pub is_landscape: bool,
}

impl Default for ViewportConfig {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            device_scale_factor: None,
            is_mobile: false,
            has_touch: false,
            is_landscape: true,
        }
    }
}

/// Cookie information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cookie {
    /// Cookie name
    pub name: String,
    /// Cookie value
    pub value: String,
    /// Domain
    pub domain: String,
    /// Path
    pub path: String,
    /// Expiration time
    pub expires: Option<f64>,
    /// HTTP only
    pub http_only: bool,
    /// Secure
    pub secure: bool,
    /// Same site policy
    pub same_site: Option<String>,
}

/// Element box model
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoxModel {
    /// Content box
    pub content: [f64; 4],
    /// Padding box
    pub padding: [f64; 4],
    /// Border box
    pub border: [f64; 4],
    /// Margin box
    pub margin: [f64; 4],
    /// Width
    pub width: f64,
    /// Height
    pub height: f64,
}

/// JavaScript execution result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsResult {
    /// Result type
    pub result_type: String,
    /// Result value
    pub value: Option<Value>,
    /// Exception details if any
    pub exception: Option<JsException>,
}

/// JavaScript exception
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsException {
    /// Exception type
    pub exception_type: String,
    /// Exception text
    pub text: String,
    /// Line number
    pub line_number: Option<u32>,
    /// Column number
    pub column_number: Option<u32>,
    /// Script ID
    pub script_id: Option<String>,
    /// Stack trace
    pub stack_trace: Option<String>,
}

/// Tab/Target information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetInfo {
    /// Target ID
    pub target_id: String,
    /// Target type
    pub target_type: String,
    /// Target title
    pub title: String,
    /// Target URL
    pub url: String,
    /// Whether attached
    pub attached: bool,
    /// Opener ID
    pub opener_id: Option<String>,
    /// Browser context ID
    pub browser_context_id: Option<String>,
}

/// Security state
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityState {
    /// Security state
    pub state: String,
    /// Security state explanations
    pub explanations: Vec<String>,
    /// Insecure content status
    pub insecure_content_status: Option<Value>,
}

/// CDP session wrapper
///
/// This is a simplified wrapper that provides a high-level interface
/// for CDP operations. The actual implementation would use chromiumoxide
/// or another CDP client library.
pub struct CdpSession {
    session_id: String,
    target_id: String,
}

impl CdpSession {
    /// Create a new CDP session
    pub fn new(session_id: impl Into<String>, target_id: impl Into<String>) -> Self {
        Self {
            session_id: session_id.into(),
            target_id: target_id.into(),
        }
    }

    /// Get the session ID
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Get the target ID
    pub fn target_id(&self) -> &str {
        &self.target_id
    }
}

/// Helper functions for CDP operations
pub mod helpers {
    use super::*;

    /// Parse attributes from CDP attribute array
    /// CDP returns attributes as [key1, value1, key2, value2, ...]
    pub fn parse_attributes(attrs: &[String]) -> Vec<(String, String)> {
        let mut result = Vec::new();
        let mut iter = attrs.iter();

        while let Some(key) = iter.next() {
            if let Some(value) = iter.next() {
                result.push((key.clone(), value.clone()));
            }
        }

        result
    }

    /// Convert screenshot format to MIME type
    pub fn format_to_mime(format: &ScreenshotFormat) -> &'static str {
        match format {
            ScreenshotFormat::Png => "image/png",
            ScreenshotFormat::Jpeg => "image/jpeg",
            ScreenshotFormat::Webp => "image/webp",
        }
    }

    /// Create a simple JavaScript expression for element selection
    pub fn selector_to_js(selector: &str) -> String {
        format!("document.querySelector({})", serde_json::json!(selector))
    }

    /// Create a JavaScript expression for element text content
    pub fn element_text_js(selector: &str) -> String {
        format!(
            "(document.querySelector({})?.textContent || '')",
            serde_json::json!(selector)
        )
    }

    /// Create a JavaScript expression for element click
    pub fn element_click_js(selector: &str) -> String {
        format!(
            "(document.querySelector({})?.click() || false)",
            serde_json::json!(selector)
        )
    }

    /// Create a JavaScript expression to scroll to element
    pub fn scroll_to_element_js(selector: &str) -> String {
        format!(
            "(document.querySelector({})?.scrollIntoView() || false)",
            serde_json::json!(selector)
        )
    }

    /// Create a JavaScript expression to get element bounds
    pub fn element_bounds_js(selector: &str) -> String {
        format!(
            "(() => {{ const el = document.querySelector({}); \
             if (!el) return null; \
             const rect = el.getBoundingClientRect(); \
             return {{ x: rect.x, y: rect.y, width: rect.width, height: rect.height }}; \
             }})()",
            serde_json::json!(selector)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::helpers::*;
    use super::*;

    #[test]
    fn test_parse_attributes() {
        let attrs = vec![
            "class".to_string(),
            "btn primary".to_string(),
            "id".to_string(),
            "submit-btn".to_string(),
        ];

        let parsed = parse_attributes(&attrs);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0], ("class".to_string(), "btn primary".to_string()));
        assert_eq!(parsed[1], ("id".to_string(), "submit-btn".to_string()));
    }

    #[test]
    fn test_format_to_mime() {
        assert_eq!(format_to_mime(&ScreenshotFormat::Png), "image/png");
        assert_eq!(format_to_mime(&ScreenshotFormat::Jpeg), "image/jpeg");
        assert_eq!(format_to_mime(&ScreenshotFormat::Webp), "image/webp");
    }

    #[test]
    fn test_selector_to_js() {
        let js = selector_to_js("#my-button");
        assert!(js.contains("document.querySelector"));
        assert!(js.contains("#my-button"));
    }

    #[test]
    fn test_cdp_response() {
        let success = CdpResponse::success(serde_json::json!({"url": "https://example.com"}));
        assert!(success.success);
        assert!(success.data.is_some());
        assert!(success.error.is_none());

        let error = CdpResponse::error("Something went wrong");
        assert!(!error.success);
        assert!(error.data.is_none());
        assert_eq!(error.error, Some("Something went wrong".to_string()));
    }

    #[test]
    fn test_viewport_config_default() {
        let config = ViewportConfig::default();
        assert_eq!(config.width, 1280);
        assert_eq!(config.height, 720);
        assert!(!config.is_mobile);
    }
}
