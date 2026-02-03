//! Bear Notes Skill
//!
//! Integration with Bear notes via the grizzly CLI.
//! Provides tools to create, read, search, and manage Bear notes on macOS.

use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::process::Command;

use crate::tools::{Tool, ToolError, ToolOutput};

const GRIZZLY_NOT_INSTALLED_MSG: &str =
    "grizzly CLI is not installed. Install via: go install github.com/tylerwince/grizzly/cmd/grizzly@latest";

const GRIZZLY_MACOS_ONLY_MSG: &str = "Bear Notes integration is only available on macOS";

/// Check if grizzly CLI is available
async fn check_grizzly_available() -> bool {
    Command::new("grizzly")
        .arg("--version")
        .output()
        .await
        .ok()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Bear notes configuration
#[derive(Debug, Clone)]
pub struct BearNotesConfig {
    /// Path to token file
    pub token_file: PathBuf,
    /// Callback URL
    pub callback_url: String,
    /// Timeout for callbacks
    pub timeout_secs: u64,
}

impl Default for BearNotesConfig {
    fn default() -> Self {
        let token_path = shellexpand::tilde("~/.config/grizzly/token");
        Self {
            token_file: PathBuf::from(token_path.as_ref()),
            callback_url: "http://127.0.0.1:42123/success".to_string(),
            timeout_secs: 5,
        }
    }
}

/// Execute grizzly command
async fn exec_grizzly_command(
    args: &[&str],
    config: &BearNotesConfig,
) -> Result<ToolOutput, String> {
    if !cfg!(target_os = "macos") {
        return Ok(ToolOutput::error(GRIZZLY_MACOS_ONLY_MSG));
    }

    if !check_grizzly_available().await {
        return Ok(ToolOutput::error(GRIZZLY_NOT_INSTALLED_MSG));
    }

    let mut cmd = Command::new("grizzly");
    cmd.args(args);

    // Add common options
    cmd.arg("--enable-callback");
    cmd.arg("--json");
    cmd.arg("--token-file");
    cmd.arg(&config.token_file);

    let output = cmd
        .output()
        .await
        .map_err(|e| format!("Failed to execute grizzly: {}", e))?;

    if output.status.success() {
        Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(ToolOutput::error(format!("grizzly error: {}", stderr)))
    }
}

/// Create a new note
pub struct BearNotesCreateTool;

impl Tool for BearNotesCreateTool {
    fn name(&self) -> &str {
        "bear_notes_create"
    }

    fn description(&self) -> &str {
        "Create a new Bear note with optional title and tags."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "title": {
                    "type": "string",
                    "description": "Note title"
                },
                "content": {
                    "type": "string",
                    "description": "Note content (read from stdin if not provided)"
                },
                "tags": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Tags to add to the note"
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

            let mut args = vec!["create", "--title", title];

            if let Some(tags) = params.get("tags").and_then(|v| v.as_array()) {
                for tag in tags {
                    if let Some(tag_str) = tag.as_str() {
                        args.push("--tag");
                        args.push(tag_str);
                    }
                }
            }

            let config = BearNotesConfig::default();
            let output = exec_grizzly_command(&args, &config).await?;
            Ok(output)
        })
    }
}

/// Open/read a note by ID
pub struct BearNotesOpenTool;

impl Tool for BearNotesOpenTool {
    fn name(&self) -> &str {
        "bear_notes_open"
    }

    fn description(&self) -> &str {
        "Open/read a Bear note by its ID. Returns note content."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "Bear note ID"
                }
            },
            "required": ["id"]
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
            let id = params
                .get("id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("id parameter required".to_string()))?;

            let args = &["open-note", "--id", id];
            let config = BearNotesConfig::default();
            let output = exec_grizzly_command(args, &config).await?;
            Ok(output)
        })
    }
}

/// Append text to a note
pub struct BearNotesAddTextTool;

impl Tool for BearNotesAddTextTool {
    fn name(&self) -> &str {
        "bear_notes_add_text"
    }

    fn description(&self) -> &str {
        "Append text to an existing Bear note."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "Bear note ID"
                },
                "content": {
                    "type": "string",
                    "description": "Text to append"
                },
                "mode": {
                    "type": "string",
                    "description": "Append mode: prepend or append",
                    "enum": ["prepend", "append"],
                    "default": "append"
                }
            },
            "required": ["id", "content"]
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
            let id = params
                .get("id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("id parameter required".to_string()))?;
            let content = params
                .get("content")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("content parameter required".to_string()))?;
            let mode = params
                .get("mode")
                .and_then(|v| v.as_str())
                .unwrap_or("append");

            let args = &["add-text", "--id", id, "--mode", mode];
            let config = BearNotesConfig::default();

            let mut cmd = Command::new("grizzly");
            cmd.args(args)
                .arg("--token-file")
                .arg(&config.token_file)
                .stdin(std::process::Stdio::piped());

            let mut child = cmd
                .spawn()
                .map_err(|e| format!("Failed to spawn grizzly: {}", e))?;

            use tokio::io::AsyncWriteExt;
            let mut stdin = child.stdin.take().unwrap();
            stdin.write_all(content.as_bytes()).await?;
            stdin.shutdown().await?;

            let output = child
                .wait_with_output()
                .await
                .map_err(|e| format!("Failed to read grizzly output: {}", e))?;

            if output.status.success() {
                Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                Ok(ToolOutput::error(format!("grizzly error: {}", stderr)))
            }
        })
    }
}

/// List all tags
pub struct BearNotesTagsTool;

impl Tool for BearNotesTagsTool {
    fn name(&self) -> &str {
        "bear_notes_tags"
    }

    fn description(&self) -> &str {
        "List all tags used in Bear notes."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {}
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
        _params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let args = &["tags"];
            let config = BearNotesConfig::default();
            let output = exec_grizzly_command(args, &config).await?;
            Ok(output)
        })
    }
}

/// Search notes by tag
pub struct BearNotesOpenTagTool;

impl Tool for BearNotesOpenTagTool {
    fn name(&self) -> &str {
        "bear_notes_search_tag"
    }

    fn description(&self) -> &str {
        "Search/filter notes by tag name."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "Tag name to search"
                }
            },
            "required": ["name"]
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
            let name = params
                .get("name")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("name parameter required".to_string()))?;

            let args = &["open-tag", "--name", name];
            let config = BearNotesConfig::default();
            let output = exec_grizzly_command(args, &config).await?;
            Ok(output)
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all Bear Notes tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(BearNotesCreateTool),
            Arc::new(BearNotesOpenTool),
            Arc::new(BearNotesAddTextTool),
            Arc::new(BearNotesTagsTool),
            Arc::new(BearNotesOpenTagTool),
        ]
    }
}
