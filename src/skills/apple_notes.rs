//! Apple Notes Skill
//!
//! Integration with Apple Notes via the `memo` CLI on macOS.
//! Provides tools to create, view, edit, delete, search, move, and export notes.

use serde_json::json;
use std::sync::Arc;
use tokio::process::Command;

use crate::tools::{Tool, ToolError, ToolOutput};

const MEMO_NOT_INSTALLED_MSG: &str =
    "memo CLI is not installed. Install via: brew tap antoniorodr/memo && brew install antoniorodr/memo/memo";

const MEMO_MACOS_ONLY_MSG: &str = "Apple Notes integration is only available on macOS";

/// Check if memo CLI is available
async fn check_memo_available() -> bool {
    Command::new("memo")
        .arg("--version")
        .output()
        .await
        .ok()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Execute memo command
async fn exec_memo_command(args: &[&str]) -> Result<ToolOutput, String> {
    if !cfg!(target_os = "macos") {
        return Ok(ToolOutput::error(MEMO_MACOS_ONLY_MSG));
    }

    if !check_memo_available().await {
        return Ok(ToolOutput::error(MEMO_NOT_INSTALLED_MSG));
    }

    let output = Command::new("memo")
        .args(args)
        .output()
        .await
        .map_err(|e| format!("Failed to execute memo: {}", e))?;

    if output.status.success() {
        Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(ToolOutput::error(format!("memo error: {}", stderr)))
    }
}

/// List all notes
pub struct AppleNotesListTool;

impl Tool for AppleNotesListTool {
    fn name(&self) -> &str {
        "apple_notes_list"
    }

    fn description(&self) -> &str {
        "List all Apple Notes. Optionally filter by folder or search query."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "folder": {
                    "type": "string",
                    "description": "Filter notes by folder name"
                },
                "search": {
                    "type": "string",
                    "description": "Search query (fuzzy search)"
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
            let mut args = vec!["notes"];

            if let Some(folder) = params.get("folder").and_then(|v| v.as_str()) {
                args.push("-f");
                args.push(folder);
            }

            if let Some(search) = params.get("search").and_then(|v| v.as_str()) {
                args.push("-s");
                args.push(search);
            }

            let output = exec_memo_command(&args).await?;
            Ok(output)
        })
    }
}

/// Create a new note
pub struct AppleNotesCreateTool;

impl Tool for AppleNotesCreateTool {
    fn name(&self) -> &str {
        "apple_notes_create"
    }

    fn description(&self) -> &str {
        "Create a new Apple Note. Opens an interactive editor unless title is provided."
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
                    "description": "Note content (if provided, skips interactive editor)"
                },
                "folder": {
                    "type": "string",
                    "description": "Folder to create note in (default: Notes)"
                }
            }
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
            let mut args = vec!["notes", "-a"];

            if let Some(title) = params.get("title").and_then(|v| v.as_str()) {
                args.push(title);
            }

            if let Some(folder) = params.get("folder").and_then(|v| v.as_str()) {
                args.push("-f");
                args.push(folder);
            }

            // If content is provided, we can't directly pass it to memo
            // This is a limitation - memo expects interactive input
            if params.get("content").is_some() {
                return Ok(ToolOutput::error(
                    "Content parameter requires interactive mode. Use title only and provide content interactively.",
                ));
            }

            let output = exec_memo_command(&args).await?;
            Ok(output)
        })
    }
}

/// Delete a note
pub struct AppleNotesDeleteTool;

impl Tool for AppleNotesDeleteTool {
    fn name(&self) -> &str {
        "apple_notes_delete"
    }

    fn description(&self) -> &str {
        "Delete an Apple Note. Interactive selection of note to delete."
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

    fn category(&self) -> Option<&str> {
        Some("notes")
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let output = exec_memo_command(&["notes", "-d"]).await?;
            Ok(output)
        })
    }
}

/// Export note to HTML/Markdown
pub struct AppleNotesExportTool;

impl Tool for AppleNotesExportTool {
    fn name(&self) -> &str {
        "apple_notes_export"
    }

    fn description(&self) -> &str {
        "Export an Apple Note to HTML or Markdown format."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "format": {
                    "type": "string",
                    "description": "Export format: html or markdown",
                    "enum": ["html", "markdown"],
                    "default": "html"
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
            let mut args = vec!["notes", "-ex"];

            if let Some(format) = params.get("format").and_then(|v| v.as_str()) {
                if format == "markdown" {
                    args.push("--markdown");
                }
            }

            let output = exec_memo_command(&args).await?;
            Ok(output)
        })
    }
}

/// Move note to folder
pub struct AppleNotesMoveTool;

impl Tool for AppleNotesMoveTool {
    fn name(&self) -> &str {
        "apple_notes_move"
    }

    fn description(&self) -> &str {
        "Move an Apple Note to a different folder."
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

    fn category(&self) -> Option<&str> {
        Some("notes")
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let output = exec_memo_command(&["notes", "-m"]).await?;
            Ok(output)
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all Apple Notes tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(AppleNotesListTool),
            Arc::new(AppleNotesCreateTool),
            Arc::new(AppleNotesDeleteTool),
            Arc::new(AppleNotesExportTool),
            Arc::new(AppleNotesMoveTool),
        ]
    }
}
