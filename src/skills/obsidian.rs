//! Obsidian Skill
//!
//! Integration with Obsidian vaults via obsidian-cli.
//! Provides tools to search, create, move, and delete notes in Obsidian vaults.

use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::process::Command;

use crate::tools::{Tool, ToolError, ToolOutput};

const OBSIDIAN_CLI_NOT_INSTALLED_MSG: &str =
    "obsidian-cli is not installed. Install via: brew install yakitrak/yakitrak/obsidian-cli";

/// Check if obsidian-cli is available
async fn check_obsidian_cli_available() -> bool {
    Command::new("obsidian-cli")
        .arg("--version")
        .output()
        .await
        .ok()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Obsidian configuration
#[derive(Debug, Clone)]
pub struct ObsidianConfig {
    /// Path to obsidian.json config
    pub config_path: PathBuf,
    /// Default vault name
    pub default_vault: Option<String>,
}

impl Default for ObsidianConfig {
    fn default() -> Self {
        let config_p = shellexpand::tilde("~/Library/Application Support/obsidian/obsidian.json");
        Self {
            config_path: PathBuf::from(config_p.as_ref()),
            default_vault: None,
        }
    }
}

/// Execute obsidian-cli command
async fn exec_obsidian_command(args: &[&str]) -> Result<ToolOutput, String> {
    if !check_obsidian_cli_available().await {
        return Ok(ToolOutput::error(OBSIDIAN_CLI_NOT_INSTALLED_MSG));
    }

    let output = Command::new("obsidian-cli")
        .args(args)
        .output()
        .await
        .map_err(|e| format!("Failed to execute obsidian-cli: {}", e))?;

    if output.status.success() {
        Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(ToolOutput::error(format!("obsidian-cli error: {}", stderr)))
    }
}

/// Get default vault path
pub struct ObsidianGetDefaultTool;

impl Tool for ObsidianGetDefaultTool {
    fn name(&self) -> &str {
        "obsidian_get_default"
    }

    fn description(&self) -> &str {
        "Get the default Obsidian vault path. Returns the vault path as a string."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path_only": {
                    "type": "boolean",
                    "description": "Return only the path, not the vault name",
                    "default": false
                }
            }
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("notes")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let path_only = params
                .get("path_only")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            let mut args = vec!["print-default"];
            if path_only {
                args.push("--path-only");
            }

            let output = exec_obsidian_command(&args).await?;
            Ok(output)
        })
    }
}

/// Set default vault
pub struct ObsidianSetDefaultTool;

impl Tool for ObsidianSetDefaultTool {
    fn name(&self) -> &str {
        "obsidian_set_default"
    }

    fn description(&self) -> &str {
        "Set the default Obsidian vault by name."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "vault_name": {
                    "type": "string",
                    "description": "Vault folder name to set as default"
                }
            },
            "required": ["vault_name"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("notes")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let vault_name = params
                .get("vault_name")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("vault_name parameter required".to_string()))?;

            let args = &["set-default", vault_name];
            let output = exec_obsidian_command(args).await?;
            Ok(output)
        })
    }
}

/// Search notes by name
pub struct ObsidianSearchTool;

impl Tool for ObsidianSearchTool {
    fn name(&self) -> &str {
        "obsidian_search"
    }

    fn description(&self) -> &str {
        "Search for notes in the Obsidian vault by name (not content)."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Search query"
                }
            },
            "required": ["query"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("notes")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let query = params
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("query parameter required".to_string()))?;

            let args = &["search", query];
            let output = exec_obsidian_command(args).await?;
            Ok(output)
        })
    }
}

/// Search note content
pub struct ObsidianSearchContentTool;

impl Tool for ObsidianSearchContentTool {
    fn name(&self) -> &str {
        "obsidian_search_content"
    }

    fn description(&self) -> &str {
        "Search for text inside Obsidian notes. Shows matching lines with snippets."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Search query"
                }
            },
            "required": ["query"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("notes")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let query = params
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("query parameter required".to_string()))?;

            let args = &["search-content", query];
            let output = exec_obsidian_command(args).await?;
            Ok(output)
        })
    }
}

/// Create a new note
pub struct ObsidianCreateTool;

impl Tool for ObsidianCreateTool {
    fn name(&self) -> &str {
        "obsidian_create"
    }

    fn description(&self) -> &str {
        "Create a new Obsidian note. Optionally specify content and whether to open it."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "title": {
                    "type": "string",
                    "description": "Note title/path (e.g., 'Folder/New Note')"
                },
                "content": {
                    "type": "string",
                    "description": "Initial content for the note"
                },
                "open": {
                    "type": "boolean",
                    "description": "Open the note in Obsidian after creation",
                    "default": false
                }
            },
            "required": ["title"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("notes")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let title = params
                .get("title")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("title parameter required".to_string()))?;

            let mut args = vec!["create", title];

            if let Some(content) = params.get("content").and_then(|v| v.as_str()) {
                args.push("--content");
                args.push(content);
            }

            if params.get("open").and_then(|v| v.as_bool()) == Some(true) {
                args.push("--open");
            }

            let output = exec_obsidian_command(&args).await?;
            Ok(output)
        })
    }
}

/// Move/rename a note
pub struct ObsidianMoveTool;

impl Tool for ObsidianMoveTool {
    fn name(&self) -> &str {
        "obsidian_move"
    }

    fn description(&self) -> &str {
        "Move or rename an Obsidian note. This safely updates wikilinks across the vault."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "from": {
                    "type": "string",
                    "description": "Current note path"
                },
                "to": {
                    "type": "string",
                    "description": "New note path"
                }
            },
            "required": ["from", "to"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("notes")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let from = params
                .get("from")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("from parameter required".to_string()))?;
            let to = params
                .get("to")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("to parameter required".to_string()))?;

            let args = &["move", from, to];
            let output = exec_obsidian_command(args).await?;
            Ok(output)
        })
    }
}

/// Delete a note
pub struct ObsidianDeleteTool;

impl Tool for ObsidianDeleteTool {
    fn name(&self) -> &str {
        "obsidian_delete"
    }

    fn description(&self) -> &str {
        "Delete an Obsidian note."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Note path to delete"
                }
            },
            "required": ["path"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("notes")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let path = params
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("path parameter required".to_string()))?;

            let args = &["delete", path];
            let output = exec_obsidian_command(args).await?;
            Ok(output)
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all Obsidian tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(ObsidianGetDefaultTool),
            Arc::new(ObsidianSetDefaultTool),
            Arc::new(ObsidianSearchTool),
            Arc::new(ObsidianSearchContentTool),
            Arc::new(ObsidianCreateTool),
            Arc::new(ObsidianMoveTool),
            Arc::new(ObsidianDeleteTool),
        ]
    }
}
