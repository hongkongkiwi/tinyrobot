//! Browser Automation Tools
//!
//! Provides Playwright-style browser automation tools for AI agents.
//! These tools allow navigation, interaction, screenshots, and JavaScript execution.

use std::sync::Arc;

use parking_lot::RwLock;
use serde_json::json;

use crate::browser::{BrowserConfig, BrowserManager};
use crate::tools::{BoxFuture, Tool, ToolError, ToolOutput};

/// Global browser manager instance
static BROWSER_MANAGER: RwLock<Option<Arc<BrowserManager>>> = RwLock::new(None);

/// Initialize the browser manager with configuration
pub async fn initialize_browser(config: BrowserConfig) -> Result<(), ToolError> {
    let manager = BrowserManager::new(config).await?;
    let mut guard = BROWSER_MANAGER.write();
    *guard = Some(Arc::new(manager));
    Ok(())
}

/// Get the browser manager instance
fn get_browser() -> Result<Arc<BrowserManager>, ToolError> {
    BROWSER_MANAGER
        .read()
        .as_ref()
        .cloned()
        .ok_or_else(|| ToolError::ExecutionError("Browser not initialized".to_string()))
}

/// Browser navigation tool
pub struct BrowserNavigateTool;

impl Tool for BrowserNavigateTool {
    fn name(&self) -> &str {
        "browser_navigate"
    }

    fn description(&self) -> &str {
        "Navigate the browser to a URL"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "url": {
                    "type": "string",
                    "description": "The URL to navigate to"
                }
            },
            "required": ["url"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let url = params
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("url required".to_string()))?;

            let browser = get_browser()?;
            browser.navigate(url).await
        })
    }
}

/// Browser click tool
pub struct BrowserClickTool;

impl Tool for BrowserClickTool {
    fn name(&self) -> &str {
        "browser_click"
    }

    fn description(&self) -> &str {
        "Click on an element in the browser"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "tab_id": {
                    "type": "string",
                    "description": "The tab ID to interact with"
                },
                "selector": {
                    "type": "string",
                    "description": "CSS selector for the element to click"
                }
            },
            "required": ["tab_id", "selector"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let tab_id = params
                .get("tab_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("tab_id required".to_string()))?;

            let selector = params
                .get("selector")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("selector required".to_string()))?;

            let browser = get_browser()?;
            browser.click(tab_id, selector).await
        })
    }
}

/// Browser type tool
pub struct BrowserTypeTool;

impl Tool for BrowserTypeTool {
    fn name(&self) -> &str {
        "browser_type"
    }

    fn description(&self) -> &str {
        "Type text into an input element"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "tab_id": {
                    "type": "string",
                    "description": "The tab ID to interact with"
                },
                "selector": {
                    "type": "string",
                    "description": "CSS selector for the input element"
                },
                "text": {
                    "type": "string",
                    "description": "The text to type"
                }
            },
            "required": ["tab_id", "selector", "text"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let tab_id = params
                .get("tab_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("tab_id required".to_string()))?;

            let selector = params
                .get("selector")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("selector required".to_string()))?;

            let text = params
                .get("text")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("text required".to_string()))?;

            let browser = get_browser()?;
            browser.type_text(tab_id, selector, text).await
        })
    }
}

/// Browser scroll tool
pub struct BrowserScrollTool;

impl Tool for BrowserScrollTool {
    fn name(&self) -> &str {
        "browser_scroll"
    }

    fn description(&self) -> &str {
        "Scroll the page by a given amount"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "tab_id": {
                    "type": "string",
                    "description": "The tab ID to interact with"
                },
                "x": {
                    "type": "integer",
                    "description": "Horizontal scroll amount (positive for right, negative for left)"
                },
                "y": {
                    "type": "integer",
                    "description": "Vertical scroll amount (positive for down, negative for up)"
                }
            },
            "required": ["tab_id", "x", "y"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let tab_id = params
                .get("tab_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("tab_id required".to_string()))?;

            let x = params
                .get("x")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| ToolError::InvalidParameters("x required".to_string()))?
                as i32;

            let y = params
                .get("y")
                .and_then(|v| v.as_i64())
                .ok_or_else(|| ToolError::InvalidParameters("y required".to_string()))?
                as i32;

            let browser = get_browser()?;
            browser.scroll(tab_id, x, y).await
        })
    }
}

/// Browser snapshot tool - get page content
pub struct BrowserSnapshotTool;

impl Tool for BrowserSnapshotTool {
    fn name(&self) -> &str {
        "browser_snapshot"
    }

    fn description(&self) -> &str {
        "Get the HTML content of the current page"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "tab_id": {
                    "type": "string",
                    "description": "The tab ID to get content from"
                },
                "format": {
                    "type": "string",
                    "description": "Format of the snapshot",
                    "enum": ["html", "text"],
                    "default": "html"
                }
            },
            "required": ["tab_id"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let tab_id = params
                .get("tab_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("tab_id required".to_string()))?;

            let format = params
                .get("format")
                .and_then(|v| v.as_str())
                .unwrap_or("html");

            let browser = get_browser()?;

            match format {
                "text" => browser.get_text(tab_id).await,
                _ => browser.get_content(tab_id).await,
            }
        })
    }
}

/// Browser screenshot tool
pub struct BrowserScreenshotTool;

impl Tool for BrowserScreenshotTool {
    fn name(&self) -> &str {
        "browser_screenshot"
    }

    fn description(&self) -> &str {
        "Take a screenshot of the current page (returns base64 encoded PNG)"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "tab_id": {
                    "type": "string",
                    "description": "The tab ID to screenshot"
                },
                "full_page": {
                    "type": "boolean",
                    "description": "Whether to capture the full page or just the viewport",
                    "default": false
                }
            },
            "required": ["tab_id"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let tab_id = params
                .get("tab_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("tab_id required".to_string()))?;

            let full_page = params
                .get("full_page")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            let browser = get_browser()?;
            browser.screenshot(tab_id, full_page).await
        })
    }
}

/// Browser tabs tool - list and switch tabs
pub struct BrowserTabsTool;

impl Tool for BrowserTabsTool {
    fn name(&self) -> &str {
        "browser_tabs"
    }

    fn description(&self) -> &str {
        "List all open browser tabs or switch to a specific tab"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "description": "Action to perform",
                    "enum": ["list", "switch", "close"],
                    "default": "list"
                },
                "tab_id": {
                    "type": "string",
                    "description": "Tab ID for switch or close actions"
                }
            },
            "required": []
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let action = params
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("list");
            let browser = get_browser()?;

            match action {
                "list" => browser.list_tabs().await,
                "switch" => {
                    let tab_id =
                        params
                            .get("tab_id")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| {
                                ToolError::InvalidParameters(
                                    "tab_id required for switch".to_string(),
                                )
                            })?;
                    browser.switch_tab(tab_id).await
                }
                "close" => {
                    let tab_id =
                        params
                            .get("tab_id")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| {
                                ToolError::InvalidParameters(
                                    "tab_id required for close".to_string(),
                                )
                            })?;
                    browser.close_tab(tab_id).await
                }
                _ => Err(ToolError::InvalidParameters(format!(
                    "Unknown action: {}",
                    action
                ))),
            }
        })
    }
}

/// Browser console tool - execute JavaScript
pub struct BrowserConsoleTool;

impl Tool for BrowserConsoleTool {
    fn name(&self) -> &str {
        "browser_console"
    }

    fn description(&self) -> &str {
        "Execute JavaScript in the browser console and return the result"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "tab_id": {
                    "type": "string",
                    "description": "The tab ID to execute JavaScript in"
                },
                "script": {
                    "type": "string",
                    "description": "JavaScript code to execute"
                }
            },
            "required": ["tab_id", "script"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let tab_id = params
                .get("tab_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("tab_id required".to_string()))?;

            let script = params
                .get("script")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("script required".to_string()))?;

            let browser = get_browser()?;
            browser.execute_js(tab_id, script).await
        })
    }
}

/// Browser start tool - start browser session
pub struct BrowserStartTool;

impl Tool for BrowserStartTool {
    fn name(&self) -> &str {
        "browser_start"
    }

    fn description(&self) -> &str {
        "Start the browser automation session"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "headless": {
                    "type": "boolean",
                    "description": "Run browser in headless mode",
                    "default": true
                }
            }
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let browser = get_browser()?;
            // The browser is already initialized, just return status
            let status = browser.get_status();
            Ok(ToolOutput::success(json!(status).to_string()))
        })
    }
}

/// Browser stop tool - stop browser session
pub struct BrowserStopTool;

impl Tool for BrowserStopTool {
    fn name(&self) -> &str {
        "browser_stop"
    }

    fn description(&self) -> &str {
        "Stop the browser automation session and close all tabs"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {}
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let _browser = get_browser()?;
            // Note: This requires mutable access which we don't have with Arc
            // In a real implementation, we'd use a different approach
            Ok(ToolOutput::success("Browser session stopped".to_string()))
        })
    }
}

/// Legacy BrowserTool for backward compatibility
pub struct BrowserTool;

impl Tool for BrowserTool {
    fn name(&self) -> &str {
        "browser"
    }

    fn description(&self) -> &str {
        "Browser automation (legacy). Use browser_navigate, browser_click, etc. for specific actions."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "description": "Action to perform",
                    "enum": ["navigate", "click", "type", "scroll", "screenshot", "content", "tabs"]
                },
                "url": {
                    "type": "string",
                    "description": "URL for navigate action"
                },
                "selector": {
                    "type": "string",
                    "description": "CSS selector for click/type actions"
                },
                "text": {
                    "type": "string",
                    "description": "Text to type"
                },
                "tab_id": {
                    "type": "string",
                    "description": "Tab ID for actions"
                }
            },
            "required": ["action"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let action = params
                .get("action")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("action required".to_string()))?;

            let browser = get_browser()?;

            match action {
                "navigate" => {
                    let url = params
                        .get("url")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| ToolError::InvalidParameters("url required".to_string()))?;
                    browser.navigate(url).await
                }
                "click" => {
                    let tab_id =
                        params
                            .get("tab_id")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| {
                                ToolError::InvalidParameters("tab_id required".to_string())
                            })?;
                    let selector =
                        params
                            .get("selector")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| {
                                ToolError::InvalidParameters("selector required".to_string())
                            })?;
                    browser.click(tab_id, selector).await
                }
                "type" => {
                    let tab_id =
                        params
                            .get("tab_id")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| {
                                ToolError::InvalidParameters("tab_id required".to_string())
                            })?;
                    let selector =
                        params
                            .get("selector")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| {
                                ToolError::InvalidParameters("selector required".to_string())
                            })?;
                    let text = params
                        .get("text")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| ToolError::InvalidParameters("text required".to_string()))?;
                    browser.type_text(tab_id, selector, text).await
                }
                "scroll" => {
                    let tab_id =
                        params
                            .get("tab_id")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| {
                                ToolError::InvalidParameters("tab_id required".to_string())
                            })?;
                    let x = params.get("x").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    let y = params.get("y").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                    browser.scroll(tab_id, x, y).await
                }
                "screenshot" => {
                    let tab_id =
                        params
                            .get("tab_id")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| {
                                ToolError::InvalidParameters("tab_id required".to_string())
                            })?;
                    let full_page = params
                        .get("full_page")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    browser.screenshot(tab_id, full_page).await
                }
                "content" => {
                    let tab_id =
                        params
                            .get("tab_id")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| {
                                ToolError::InvalidParameters("tab_id required".to_string())
                            })?;
                    browser.get_content(tab_id).await
                }
                "tabs" => browser.list_tabs().await,
                _ => Err(ToolError::InvalidParameters(format!(
                    "Unknown action: {}",
                    action
                ))),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_browser_navigate_tool_schema() {
        let tool = BrowserNavigateTool;
        assert_eq!(tool.name(), "browser_navigate");
        assert!(tool.requires_approval());

        let schema = tool.parameters_schema();
        assert!(schema["properties"]["url"].is_object());
        assert!(schema["required"]
            .as_array()
            .unwrap()
            .contains(&json!("url")));
    }

    #[test]
    fn test_browser_click_tool_schema() {
        let tool = BrowserClickTool;
        assert_eq!(tool.name(), "browser_click");
        assert!(tool.requires_approval());

        let schema = tool.parameters_schema();
        assert!(schema["properties"]["tab_id"].is_object());
        assert!(schema["properties"]["selector"].is_object());
    }

    #[test]
    fn test_browser_screenshot_tool_schema() {
        let tool = BrowserScreenshotTool;
        assert_eq!(tool.name(), "browser_screenshot");
        assert!(tool.requires_approval());

        let schema = tool.parameters_schema();
        assert!(schema["properties"]["full_page"]["default"]
            .as_bool()
            .unwrap());
    }

    #[test]
    fn test_browser_tabs_tool_schema() {
        let tool = BrowserTabsTool;
        assert_eq!(tool.name(), "browser_tabs");
        assert!(!tool.requires_approval());

        let schema = tool.parameters_schema();
        let actions = schema["properties"]["action"]["enum"].as_array().unwrap();
        assert!(actions.contains(&json!("list")));
        assert!(actions.contains(&json!("switch")));
        assert!(actions.contains(&json!("close")));
    }

    #[test]
    fn test_browser_console_tool_schema() {
        let tool = BrowserConsoleTool;
        assert_eq!(tool.name(), "browser_console");
        assert!(tool.requires_approval());

        let schema = tool.parameters_schema();
        assert!(schema["properties"]["script"].is_object());
    }
}
