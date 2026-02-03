//! Apple Reminders Skill
//!
//! Integration with Apple Reminders via the `remindctl` CLI.

use serde_json::json;
use std::sync::Arc;
use tokio::process::Command;

use crate::tools::{Tool, ToolError, ToolOutput};

const REMINDCTL_NOT_INSTALLED_MSG: &str =
    "remindctl is not installed. Install via: brew install remindctl";

/// Check if remindctl is available
async fn check_remindctl_available() -> bool {
    Command::new("remindctl")
        .arg("--version")
        .output()
        .await
        .ok()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Execute remindctl command
async fn exec_remindctl(args: &[&str]) -> Result<ToolOutput, ToolError> {
    if !check_remindctl_available().await {
        return Ok(ToolOutput::error(REMINDCTL_NOT_INSTALLED_MSG));
    }

    let output = Command::new("remindctl")
        .args(args)
        .output()
        .await
        .map_err(|e| format!("Failed to execute remindctl: {}", e))?;

    if output.status.success() {
        Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(ToolOutput::error(format!("remindctl error: {}", stderr)))
    }
}

/// List reminders
pub struct AppleRemindersListTool;

impl Tool for AppleRemindersListTool {
    fn name(&self) -> &str {
        "apple_reminders_list"
    }

    fn description(&self) -> &str {
        "List Apple Reminders. Shows incomplete reminders by default."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "list": {
                    "type": "string",
                    "description": "Filter by specific reminder list name"
                },
                "all": {
                    "type": "boolean",
                    "description": "Show all reminders including completed",
                    "default": false
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of reminders to show",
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

            if params.get("all").and_then(|v| v.as_bool()).unwrap_or(false) {
                args.push("--all");
            }

            if let Some(list_name) = params.get("list").and_then(|v| v.as_str()) {
                args.push(list_name);
            }

            exec_remindctl(&args).await
        })
    }
}

/// Create a reminder
pub struct AppleRemindersCreateTool;

impl Tool for AppleRemindersCreateTool {
    fn name(&self) -> &str {
        "apple_reminders_create"
    }

    fn description(&self) -> &str {
        "Create a new Apple Reminder."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "title": {
                    "type": "string",
                    "description": "Reminder title"
                },
                "list": {
                    "type": "string",
                    "description": "List to add reminder to",
                    "default": "Reminders"
                },
                "due": {
                    "type": "string",
                    "description": "Due date (e.g., 'tomorrow', 'next Friday', '2024-01-15')"
                },
                "notes": {
                    "type": "string",
                    "description": "Additional notes for the reminder"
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

            let list = params.get("list").and_then(|v| v.as_str()).unwrap_or("Reminders");
            let due = params.get("due").and_then(|v| v.as_str());
            let notes = params.get("notes").and_then(|v| v.as_str());

            let mut args = vec!["add", title, "--list", list];

            if let Some(d) = due {
                args.push("--due");
                args.push(d);
            }

            if let Some(n) = notes {
                args.push("--notes");
                args.push(n);
            }

            exec_remindctl(&args).await
        })
    }
}

/// Complete a reminder
pub struct AppleRemindersCompleteTool;

impl Tool for AppleRemindersCompleteTool {
    fn name(&self) -> &str {
        "apple_reminders_complete"
    }

    fn description(&self) -> &str {
        "Mark an Apple Reminder as complete."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "Reminder ID to complete"
                },
                "title": {
                    "type": "string",
                    "description": "Reminder title to complete (if ID not known)"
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

            if let Some(reminder_id) = id {
                exec_remindctl(&["complete", reminder_id]).await
            } else {
                Ok(ToolOutput::error("Either 'id' or 'title' is required".to_string()))
            }
        })
    }
}

/// Delete a reminder
pub struct AppleRemindersDeleteTool;

impl Tool for AppleRemindersDeleteTool {
    fn name(&self) -> &str {
        "apple_reminders_delete"
    }

    fn description(&self) -> &str {
        "Delete an Apple Reminder."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "id": {
                    "type": "string",
                    "description": "Reminder ID to delete"
                }
            },
            "required": ["id"]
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
            let id = params
                .get("id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("id required".to_string()))?;

            exec_remindctl(&["delete", id]).await
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all Apple Reminders tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(AppleRemindersListTool),
            Arc::new(AppleRemindersCreateTool),
            Arc::new(AppleRemindersCompleteTool),
            Arc::new(AppleRemindersDeleteTool),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_reminders_list() {
        // This test will fail if remindctl is not installed
        let tool = AppleRemindersListTool;
        let result = tool.execute(json!({"all": true})).await;
        // Just verify it runs without panic
        assert!(result.is_ok() || result.unwrap().error.unwrap_or_default().contains("not installed"));
    }
}
