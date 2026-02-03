//! GitHub Skill
//!
//! Integration with GitHub via the `gh` CLI.
//! Provides tools for issues, PRs, runs, and API access.

use serde_json::json;
use std::sync::Arc;
use tokio::process::Command;

use crate::tools::{Tool, ToolError, ToolOutput};

const GH_CLI_NOT_INSTALLED_MSG: &str =
    "GitHub CLI (gh) is not installed. Install via: brew install gh";

/// Check if gh CLI is available
async fn check_gh_available() -> bool {
    Command::new("gh")
        .arg("--version")
        .output()
        .await
        .ok()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Execute gh command
async fn exec_gh_command(args: &[&str], repo: Option<&str>) -> Result<ToolOutput, ToolError> {
    if !check_gh_available().await {
        return Ok(ToolOutput::error(GH_CLI_NOT_INSTALLED_MSG));
    }

    let mut cmd_args = args.to_vec();
    if let Some(r) = repo {
        cmd_args.push("--repo");
        cmd_args.push(r);
    }

    let output = Command::new("gh")
        .args(&cmd_args)
        .output()
        .await
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if output.status.success() {
        Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(ToolOutput::error(format!("gh error: {}", stderr)))
    }
}

/// Execute gh command with JSON output
async fn exec_gh_json(args: &[&str], repo: Option<&str>) -> Result<ToolOutput, ToolError> {
    if !check_gh_available().await {
        return Ok(ToolOutput::error(GH_CLI_NOT_INSTALLED_MSG));
    }

    let mut cmd_args = vec!["--json"];
    cmd_args.extend(args);
    if let Some(r) = repo {
        cmd_args.push("--repo");
        cmd_args.push(r);
    }

    let output = Command::new("gh")
        .args(&cmd_args)
        .output()
        .await
        .map_err(|e| format!("Failed to execute gh: {}", e))?;

    if output.status.success() {
        Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(ToolOutput::error(format!("gh error: {}", stderr)))
    }
}

/// GitHub PR checks
pub struct GithubPrChecksTool;

impl Tool for GithubPrChecksTool {
    fn name(&self) -> &str {
        "github_pr_checks"
    }

    fn description(&self) -> &str {
        "Check CI/CD status for a pull request."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "pr": {
                    "type": "integer",
                    "description": "Pull request number"
                },
                "repo": {
                    "type": "string",
                    "description": "Repository (owner/repo format)"
                }
            },
            "required": ["pr", "repo"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("development")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let pr = params
                .get("pr")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| ToolError::InvalidParameters("pr parameter required".to_string()))?;
            let repo = params
                .get("repo")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("repo parameter required".to_string()))?;

            let args = &["pr", "checks", &pr.to_string()];
            exec_gh_command(args, Some(repo)).await
        })
    }
}

/// GitHub workflow runs list
pub struct GithubRunListTool;

impl Tool for GithubRunListTool {
    fn name(&self) -> &str {
        "github_run_list"
    }

    fn description(&self) -> &str {
        "List recent GitHub Actions workflow runs."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "repo": {
                    "type": "string",
                    "description": "Repository (owner/repo format)"
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of runs to return",
                    "default": 10
                },
                "json": {
                    "type": "boolean",
                    "description": "Output as JSON",
                    "default": true
                }
            }
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("development")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let repo = params.get("repo").and_then(|v| v.as_str());
            let limit = params
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(10);

            let limit_str = limit.to_string();
            let mut args = vec!["run", "list", "--limit", &limit_str];
            if params.get("json").and_then(|v| v.as_bool()).unwrap_or(true) {
                args.push("--json");
            }

            exec_gh_command(&args, repo).await
        })
    }
}

/// GitHub run view
pub struct GithubRunViewTool;

impl Tool for GithubRunViewTool {
    fn name(&self) -> &str {
        "github_run_view"
    }

    fn description(&self) -> &str {
        "View details of a specific workflow run."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "run_id": {
                    "type": "string",
                    "description": "Run ID"
                },
                "repo": {
                    "type": "string",
                    "description": "Repository (owner/repo format)"
                },
                "log_failed": {
                    "type": "boolean",
                    "description": "Show only failed job logs",
                    "default": false
                },
                "json": {
                    "type": "boolean",
                    "description": "Output as JSON",
                    "default": true
                }
            },
            "required": ["run_id", "repo"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("development")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let run_id = params
                .get("run_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("run_id parameter required".to_string()))?;
            let repo = params
                .get("repo")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("repo parameter required".to_string()))?;

            let mut args = vec!["run", "view", run_id];
            if params.get("log_failed").and_then(|v| v.as_bool()) == Some(true) {
                args.push("--log-failed");
            }
            if params.get("json").and_then(|v| v.as_bool()).unwrap_or(true) {
                args.push("--json");
            }

            exec_gh_command(&args, Some(&repo)).await
        })
    }
}

/// GitHub issue list
pub struct GithubIssueListTool;

impl Tool for GithubIssueListTool {
    fn name(&self) -> &str {
        "github_issue_list"
    }

    fn description(&self) -> &str {
        "List issues in a repository."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "repo": {
                    "type": "string",
                    "description": "Repository (owner/repo format)"
                },
                "state": {
                    "type": "string",
                    "description": "Issue state",
                    "enum": ["open", "closed", "all"],
                    "default": "open"
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of issues",
                    "default": 10
                },
                "json": {
                    "type": "boolean",
                    "description": "Output as JSON",
                    "default": true
                }
            },
            "required": ["repo"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("development")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let repo = params
                .get("repo")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("repo parameter required".to_string()))?;

            let state = params
                .get("state")
                .and_then(|v| v.as_str())
                .unwrap_or("open");

            let limit = params
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(10);

            let limit_str = limit.to_string();
            let mut args = vec!["issue", "list", "--state", state, "--limit", &limit_str];
            if params.get("json").and_then(|v| v.as_bool()).unwrap_or(true) {
                args.push("--json");
            }

            exec_gh_command(&args, Some(&repo)).await
        })
    }
}

/// GitHub API request
pub struct GithubApiTool;

impl Tool for GithubApiTool {
    fn name(&self) -> &str {
        "github_api"
    }

    fn description(&self) -> &str {
        "Make authenticated API requests to GitHub. Supports GET, POST, PATCH, etc."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "method": {
                    "type": "string",
                    "description": "HTTP method",
                    "enum": ["GET", "POST", "PATCH", "PUT", "DELETE"],
                    "default": "GET"
                },
                "endpoint": {
                    "type": "string",
                    "description": "API endpoint (e.g., '/repos/owner/repo/pulls/55')"
                },
                "body": {
                    "type": "object",
                    "description": "Request body for POST/PATCH"
                },
                "jq": {
                    "type": "string",
                    "description": "JQ filter for output (optional)"
                }
            },
            "required": ["endpoint"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("development")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let method = params
                .get("method")
                .and_then(|v| v.as_str())
                .unwrap_or("GET");
            let endpoint = params
                .get("endpoint")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("endpoint parameter required".to_string()))?;

            let mut args: Vec<String> = vec!["api".to_string(), endpoint.to_string()];

            if method != "GET" {
                args.push("-X".to_string());
                args.push(method.to_string());
            }

            if let Some(body) = params.get("body") {
                args.push("-f".to_string());
                args.push(format!("data={}", body));
            }

            if let Some(jq) = params.get("jq").and_then(|v| v.as_str()) {
                args.push("--jq".to_string());
                args.push(jq.to_string());
            }

            let args_ref: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            exec_gh_command(&args_ref, None).await
        })
    }
}

/// GitHub PR list
pub struct GithubPrListTool;

impl Tool for GithubPrListTool {
    fn name(&self) -> &str {
        "github_pr_list"
    }

    fn description(&self) -> &str {
        "List pull requests in a repository."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "repo": {
                    "type": "string",
                    "description": "Repository (owner/repo format)"
                },
                "state": {
                    "type": "string",
                    "description": "PR state",
                    "enum": ["open", "closed", "all"],
                    "default": "open"
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of PRs",
                    "default": 10
                },
                "json": {
                    "type": "boolean",
                    "description": "Output as JSON",
                    "default": true
                }
            },
            "required": ["repo"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("development")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let repo = params
                .get("repo")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("repo parameter required".to_string()))?;

            let state = params
                .get("state")
                .and_then(|v| v.as_str())
                .unwrap_or("open");

            let limit = params
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(10);

            let limit_str = limit.to_string();
            let mut args = vec!["pr", "list", "--state", state, "--limit", &limit_str];
            if params.get("json").and_then(|v| v.as_bool()).unwrap_or(true) {
                args.push("--json");
            }

            exec_gh_command(&args, Some(&repo)).await
        })
    }
}

/// GitHub repo view
pub struct GithubRepoViewTool;

impl Tool for GithubRepoViewTool {
    fn name(&self) -> &str {
        "github_repo_view"
    }

    fn description(&self) -> &str {
        "View repository information."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "repo": {
                    "type": "string",
                    "description": "Repository (owner/repo format)"
                },
                "json": {
                    "type": "boolean",
                    "description": "Output as JSON",
                    "default": true
                }
            },
            "required": ["repo"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("development")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let repo = params
                .get("repo")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("repo parameter required".to_string()))?;

            let mut args = vec!["repo", "view", &repo];
            if params.get("json").and_then(|v| v.as_bool()).unwrap_or(true) {
                args.push("--json");
            }

            exec_gh_command(&args, Some(&repo)).await
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all GitHub tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(GithubPrChecksTool),
            Arc::new(GithubRunListTool),
            Arc::new(GithubRunViewTool),
            Arc::new(GithubIssueListTool),
            Arc::new(GithubPrListTool),
            Arc::new(GithubApiTool),
            Arc::new(GithubRepoViewTool),
        ]
    }
}
