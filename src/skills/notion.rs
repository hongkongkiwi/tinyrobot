//! Notion Skill
//!
//! Integration with Notion API for managing pages, databases (data sources), and blocks.
//! Provides tools to create, read, update, and search Notion content.

use serde_json::json;
use std::sync::Arc;
use reqwest;
use tokio::fs;

use crate::tools::{Tool, ToolError, ToolOutput};

const NOTION_API_KEY_NOT_SET_MSG: &str =
    "Notion API key not configured. Set NOTION_API_KEY or store in ~/.config/notion/api_key";

/// Notion configuration
#[derive(Debug, Clone)]
pub struct NotionConfig {
    /// Notion API key
    pub api_key: String,
    /// API version
    pub api_version: String,
    /// Base API URL
    pub base_url: String,
}

impl NotionConfig {
    /// Load config from file or environment
    pub async fn load() -> Self {
        let api_key = std::env::var("NOTION_API_KEY").ok();

        // Try to load from config file
        let config_path = shellexpand::tilde("~/.config/notion/api_key");
        let config_path_str = config_path.as_ref();
        let api_key = match api_key {
            Some(key) => key,
            None => {
                if let Ok(content) = fs::read_to_string(config_path_str).await {
                    content.trim().to_string()
                } else {
                    String::new()
                }
            }
        };

        Self {
            api_key,
            api_version: "2025-09-03".to_string(),
            base_url: "https://api.notion.com/v1".to_string(),
        }
    }

    /// Create a reqwest client with auth headers
    pub fn client(&self) -> reqwest::Client {
        reqwest::Client::new()
    }

    /// Check if API key is configured
    pub fn is_configured(&self) -> bool {
        !self.api_key.is_empty()
    }
}

/// Make authenticated API request to Notion
async fn notion_api_request(
    config: &NotionConfig,
    method: &str,
    endpoint: &str,
    body: Option<serde_json::Value>,
) -> Result<ToolOutput, String> {
    if !config.is_configured() {
        return Ok(ToolOutput::error(NOTION_API_KEY_NOT_SET_MSG));
    }

    let client = config.client();
    let url = format!("{}{}", config.base_url, endpoint);

    let mut request = match method {
        "GET" => client.get(&url),
        "POST" => client.post(&url),
        "PATCH" => client.patch(&url),
        _ => return Err(format!("Unsupported HTTP method: {}", method)),
    };

    request = request
        .header("Authorization", format!("Bearer {}", config.api_key))
        .header("Notion-Version", &config.api_version)
        .header("Content-Type", "application/json");

    if let Some(body) = body {
        request = request.json(&body);
    }

    let response = request.send().await.map_err(|e| format!("API request failed: {}", e))?;

    let status = response.status();
    let text = response.text().await.map_err(|e| format!("Failed to read response: {}", e))?;

    if status.is_success() {
        Ok(ToolOutput::success(text))
    } else {
        Ok(ToolOutput::error(format!("Notion API error ({}): {}", status, text)))
    }
}

/// Search pages and data sources
pub struct NotionSearchTool;

impl Tool for NotionSearchTool {
    fn name(&self) -> &str {
        "notion_search"
    }

    fn description(&self) -> &str {
        "Search for pages, databases (data sources), and blocks in Notion."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Search query"
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of results",
                    "default": 10
                }
            }
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("productivity")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = NotionConfig::load().await;
            let query = params.get("query").and_then(|v| v.as_str()).unwrap_or("");

            let body = json!({
                "query": query
            });

            let output = notion_api_request(&config, "POST", "/search", Some(body)).await?;
            Ok(output)
        })
    }
}

/// Get page by ID
pub struct NotionGetPageTool;

impl Tool for NotionGetPageTool {
    fn name(&self) -> &str {
        "notion_get_page"
    }

    fn description(&self) -> &str {
        "Get a Notion page by its ID. Returns page properties and metadata."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "page_id": {
                    "type": "string",
                    "description": "Notion page ID (UUID format)"
                }
            },
            "required": ["page_id"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("productivity")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = NotionConfig::load().await;
            let page_id = params
                .get("page_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("page_id parameter required".to_string()))?;

            let endpoint = format!("/pages/{}", page_id);
            let output = notion_api_request(&config, "GET", &endpoint, None).await?;
            Ok(output)
        })
    }
}

/// Get page content (blocks)
pub struct NotionGetBlocksTool;

impl Tool for NotionGetBlocksTool {
    fn name(&self) -> &str {
        "notion_get_blocks"
    }

    fn description(&self) -> &str {
        "Get the content blocks of a Notion page. Returns the page's children blocks."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "page_id": {
                    "type": "string",
                    "description": "Notion page ID (UUID format)"
                }
            },
            "required": ["page_id"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("productivity")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = NotionConfig::load().await;
            let page_id = params
                .get("page_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("page_id parameter required".to_string()))?;

            let endpoint = format!("/blocks/{}/children", page_id);
            let output = notion_api_request(&config, "GET", &endpoint, None).await?;
            Ok(output)
        })
    }
}

/// Create a new page in a database (data source)
pub struct NotionCreatePageTool;

impl Tool for NotionCreatePageTool {
    fn name(&self) -> &str {
        "notion_create_page"
    }

    fn description(&self) -> &str {
        "Create a new page in a Notion database (data source)."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "database_id": {
                    "type": "string",
                    "description": "Database ID to create page in"
                },
                "title": {
                    "type": "string",
                    "description": "Title of the new page"
                },
                "properties": {
                    "type": "object",
                    "description": "Additional properties as JSON object"
                },
                "content": {
                    "type": "string",
                    "description": "Initial content for the page (as block children)"
                }
            },
            "required": ["database_id", "title"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("productivity")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = NotionConfig::load().await;
            let database_id = params
                .get("database_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("database_id parameter required".to_string()))?;
            let title = params
                .get("title")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("title parameter required".to_string()))?;

            let mut body = json!({
                "parent": { "database_id": database_id },
                "properties": {
                    "Name": {
                        "title": [{ "text": { "content": title } }]
                    }
                }
            });

            // Add additional properties if provided
            if let Some(props) = params.get("properties").and_then(|v| v.as_object()) {
                if let Some(body_props) = body.as_object_mut() {
                    for (key, value) in props {
                        body_props.insert(key.clone(), value.clone());
                    }
                }
            }

            // Add content blocks if provided
            if let Some(content) = params.get("content").and_then(|v| v.as_str()) {
                if let Some(body_obj) = body.as_object_mut() {
                    body_obj.insert("children".to_string(), json!([
                        {
                            "object": "block",
                            "type": "paragraph",
                            "paragraph": {
                                "rich_text": [{ "text": { "content": content } }]
                            }
                        }
                    ]));
                }
            }

            let output = notion_api_request(&config, "POST", "/pages", Some(body)).await?;
            Ok(output)
        })
    }
}

/// Query a database (data source)
pub struct NotionQueryDatabaseTool;

impl Tool for NotionQueryDatabaseTool {
    fn name(&self) -> &str {
        "notion_query_database"
    }

    fn description(&self) -> &str {
        "Query a Notion database (data source) with optional filters and sorts."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "database_id": {
                    "type": "string",
                    "description": "Database ID to query"
                },
                "filter": {
                    "type": "object",
                    "description": "Filter conditions as JSON"
                },
                "sorts": {
                    "type": "array",
                    "description": "Sort conditions as JSON array"
                }
            },
            "required": ["database_id"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("productivity")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = NotionConfig::load().await;
            let database_id = params
                .get("database_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("database_id parameter required".to_string()))?;

            let mut body = json!({});

            if let Some(filter) = params.get("filter") {
                if let Some(body_obj) = body.as_object_mut() {
                    body_obj.insert("filter".to_string(), filter.clone());
                }
            }

            if let Some(sorts) = params.get("sorts") {
                if let Some(body_obj) = body.as_object_mut() {
                    body_obj.insert("sorts".to_string(), sorts.clone());
                }
            }

            let endpoint = format!("/data_sources/{}/query", database_id);
            let output = notion_api_request(&config, "POST", &endpoint, Some(body)).await?;
            Ok(output)
        })
    }
}

/// Update page properties
pub struct NotionUpdatePageTool;

impl Tool for NotionUpdatePageTool {
    fn name(&self) -> &str {
        "notion_update_page"
    }

    fn description(&self) -> &str {
        "Update properties of an existing Notion page."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "page_id": {
                    "type": "string",
                    "description": "Page ID to update"
                },
                "properties": {
                    "type": "object",
                    "description": "Properties to update as JSON"
                }
            },
            "required": ["page_id", "properties"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("productivity")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = NotionConfig::load().await;
            let page_id = params
                .get("page_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("page_id parameter required".to_string()))?;
            let properties = params
                .get("properties")
                .ok_or_else(|| ToolError::InvalidParameters("properties parameter required".to_string()))?;

            let body = json!({
                "properties": properties
            });

            let endpoint = format!("/pages/{}", page_id);
            let output = notion_api_request(&config, "PATCH", &endpoint, Some(body)).await?;
            Ok(output)
        })
    }
}

/// Append blocks to a page
pub struct NotionAppendBlocksTool;

impl Tool for NotionAppendBlocksTool {
    fn name(&self) -> &str {
        "notion_append_blocks"
    }

    fn description(&self) -> &str {
        "Append blocks (content) to an existing Notion page."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "page_id": {
                    "type": "string",
                    "description": "Page ID to append blocks to"
                },
                "blocks": {
                    "type": "array",
                    "description": "Array of blocks to add"
                }
            },
            "required": ["page_id", "blocks"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("productivity")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = NotionConfig::load().await;
            let page_id = params
                .get("page_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("page_id parameter required".to_string()))?;
            let blocks = params
                .get("blocks")
                .ok_or_else(|| ToolError::InvalidParameters("blocks parameter required".to_string()))?;

            let body = json!({
                "children": blocks
            });

            let endpoint = format!("/blocks/{}/children", page_id);
            let output = notion_api_request(&config, "PATCH", &endpoint, Some(body)).await?;
            Ok(output)
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all Notion tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(NotionSearchTool),
            Arc::new(NotionGetPageTool),
            Arc::new(NotionGetBlocksTool),
            Arc::new(NotionCreatePageTool),
            Arc::new(NotionQueryDatabaseTool),
            Arc::new(NotionUpdatePageTool),
            Arc::new(NotionAppendBlocksTool),
        ]
    }
}
