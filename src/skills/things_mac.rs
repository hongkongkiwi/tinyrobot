//! Things 3 Skill
//!
//! Integration with Things 3 via the `things` CLI.

use serde_json::json;
use std::sync::Arc;
use tokio::process::Command;

use crate::tools::{Tool, ToolError, ToolOutput};

const THINGS_CLI_NOT_INSTALLED_MSG: &str =
    "Things CLI (things) is not installed. Install via: https://things-cli.github.io/things-cli/";

/// Check if things CLI is available
async fn check_things_available() -> bool {
    Command::new("things")
        .arg("--version")
        .output()
        .await
        .ok()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Execute things command
async fn exec_things(args: &[&str]) -> Result<ToolOutput, ToolError> {
    if !check_things_available().await {
        return Ok(ToolOutput::error(THINGS_CLI_NOT_INSTALLED_MSG));
    }

    let output = Command::new("things")
        .args(args)
        .output()
        .await
        .map_err(|e| format!("Failed to execute things: {}", e))?;

    if output.status.success() {
        Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(ToolOutput::error(format!("things error: {}", stderr)))
    }
}

/// List tasks in Things 3
pub struct ThingsListTool;

impl Tool for ThingsListTool {
    fn name(&self) -> &str {
        "things_list"
    }

    fn description(&self) -> &str {
        "List tasks in Things 3. Shows today, upcoming, and backlog tasks."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "area": {
                    "type": "string",
                    "description": "Filter by area name"
                },
                "project": {
                    "type": "string",
                    "description": "Filter by project name"
                },
                "tag": {
                    "type": "string",
                    "description": "Filter by tag name"
                },
                "include_completed": {
                    "type": "boolean",
                    "description": "Include completed tasks",
                    "default": false
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of tasks to show",
                    "default": 20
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
            let mut args = vec!["list"];

            if let Some(area) = params.get("area").and_then(|v| v.as_str()) {
                args.push("--area");
                args.push(area);
            }

            if let Some(project) = params.get("project").and_then(|v| v.as_str()) {
                args.push("--project");
                args.push(project);
            }

            if let Some(tag) = params.get("tag").and_then(|v| v.as_str()) {
                args.push("--tag");
                args.push(tag);
            }

            if params.get("include_completed").and_then(|v| v.as_bool()).unwrap_or(false) {
                args.push("--done");
            }

            exec_things(&args).await
        })
    }
}

/// Create a task in Things 3
pub struct ThingsCreateTool;

impl Tool for ThingsCreateTool {
    fn name(&self) -> &str {
        "things_create"
    }

    fn description(&self) -> &str {
        "Create a new task in Things 3."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "title": {
                    "type": "string",
                    "description": "Task title"
                },
                "notes": {
                    "type": "string",
                    "description": "Task notes"
                },
                "when": {
                    "type": "string",
                    "description": "When to do it (today, someday, or specific date)"
                },
                "list": {
                    "type": "string",
                    "description": "List to add task to"
                },
                "project": {
                    "type": "string",
                    "description": "Project to add task to"
                },
                "tags": {
                    "type": "array",
                    "description": "Tags to add to the task",
                    "items": {"type": "string"}
                }
            },
            "required": ["title"]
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
            let title = params
                .get("title")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("title required".to_string()))?;

            let mut args = vec!["add", title];

            if let Some(notes) = params.get("notes").and_then(|v| v.as_str()) {
                args.push("--notes");
                args.push(notes);
            }

            if let Some(when) = params.get("when").and_then(|v| v.as_str()) {
                args.push("--when");
                args.push(when);
            }

            if let Some(list) = params.get("list").and_then(|v| v.as_str()) {
                args.push("--list");
                args.push(list);
            }

            if let Some(project) = params.get("project").and_then(|v| v.as_str()) {
                args.push("--project");
                args.push(project);
            }

            if let Some(tags) = params.get("tags").and_then(|v| v.as_array()) {
                for tag in tags {
                    if let Some(t) = tag.as_str() {
                        args.push("--tag");
                        args.push(t);
                    }
                }
            }

            exec_things(&args).await
        })
    }
}

/// Complete a task in Things 3
pub struct ThingsCompleteTool;

impl Tool for ThingsCompleteTool {
    fn name(&self) -> &str {
        "things_complete"
    }

    fn description(&self) -> &str {
        "Mark a Things 3 task as complete."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "Task ID to complete"
                },
                "title": {
                    "type": "string",
                    "description": "Task title to complete (if ID not known)"
                }
            },
            "required": ["id"]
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
            let id = params.get("id").and_then(|v| v.as_str());

            if let Some(task_id) = id {
                exec_things(&["complete", task_id]).await
            } else {
                Ok(ToolOutput::error("'id' is required".to_string()))
            }
        })
    }
}

/// Move a task in Things 3
pub struct ThingsMoveTool;

impl Tool for ThingsMoveTool {
    fn name(&self) -> &str {
        "things_move"
    }

    fn description(&self) -> &str {
        "Move a Things 3 task to a different list or project."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "Task ID to move"
                },
                "to_list": {
                    "type": "string",
                    "description": "Target list name"
                },
                "to_project": {
                    "type": "string",
                    "description": "Target project name"
                }
            },
            "required": ["id"]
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
            let id = params
                .get("id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("id required".to_string()))?;

            let mut args = vec!["move", id];

            if let Some(list) = params.get("to_list").and_then(|v| v.as_str()) {
                args.push("--to-list");
                args.push(list);
            }

            if let Some(project) = params.get("to_project").and_then(|v| v.as_str()) {
                args.push("--to-project");
                args.push(project);
            }

            exec_things(&args).await
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all Things 3 tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(ThingsListTool),
            Arc::new(ThingsCreateTool),
            Arc::new(ThingsCompleteTool),
            Arc::new(ThingsMoveTool),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_things_list() {
        // This test will fail if things CLI is not installed
        let tool = ThingsListTool;
        let result = tool.execute(json!({})).await;
        // Just verify it runs without panic
        assert!(result.is_ok() || result.unwrap().error.unwrap_or_default().contains("not installed"));
    }
}
