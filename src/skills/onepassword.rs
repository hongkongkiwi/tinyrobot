//! 1Password Skill
//!
//! Integration with 1Password CLI for secrets management.
//! Provides tools to interact with 1Password vaults, items, and secrets.

use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;
use tokio::process::Command;
use tokio::fs;

use crate::tools::{Tool, ToolError, ToolOutput};

const OP_NOT_INSTALLED_MSG: &str =
    "1Password CLI (op) is not installed. Install via: brew install 1password-cli";

/// 1Password configuration
#[derive(Debug, Clone, Default)]
pub struct OnePasswordConfig {
    /// Account alias (optional, for multi-account setups)
    pub account: Option<String>,
    /// Custom socket directory for tmux sessions
    pub socket_dir: Option<String>,
}

impl OnePasswordConfig {
    /// Create new config
    pub fn new() -> Self {
        Self::default()
    }

    /// Set account alias
    pub fn with_account(mut self, account: impl Into<String>) -> Self {
        self.account = Some(account.into());
        self
    }
}

/// Check if op CLI is available
async fn check_op_available() -> bool {
    Command::new("op")
        .arg("--version")
        .output()
        .await
        .ok()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Execute op command with optional tmux session
async fn exec_op_command(
    args: &[&str],
    config: &OnePasswordConfig,
) -> Result<ToolOutput, ToolError> {
    if !check_op_available().await {
        return Ok(ToolOutput::error(OP_NOT_INSTALLED_MSG));
    }

    let mut cmd = Command::new("op");
    if let Some(ref account) = config.account {
        cmd.arg("--account").arg(account);
    }
    cmd.args(args);

    let output = cmd
        .output()
        .await
        .map_err(|e| ToolError::ExecutionError(format!("Failed to execute op: {}", e)))?;

    if output.status.success() {
        Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(ToolOutput::error(format!("op error: {}", stderr)))
    }
}

/// Get whoami info
pub struct OnePasswordWhoamiTool;

impl Tool for OnePasswordWhoamiTool {
    fn name(&self) -> &str {
        "op_whoami"
    }

    fn description(&self) -> &str {
        "Get the currently signed-in 1Password user. Requires op to be installed and signed in."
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
        Some("secrets")
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let output = exec_op_command(&["whoami"], &OnePasswordConfig::new()).await?;
            Ok(output)
        })
    }
}

/// List vaults
pub struct OnePasswordVaultListTool;

impl Tool for OnePasswordVaultListTool {
    fn name(&self) -> &str {
        "op_vault_list"
    }

    fn description(&self) -> &str {
        "List all accessible 1Password vaults."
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
        Some("secrets")
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let output = exec_op_command(&["vault", "list"], &OnePasswordConfig::new()).await?;
            Ok(output)
        })
    }
}

/// Get item from vault
pub struct OnePasswordGetItemTool;

impl Tool for OnePasswordGetItemTool {
    fn name(&self) -> &str {
        "op_get_item"
    }

    fn description(&self) -> &str {
        "Get an item from 1Password vault. Returns JSON with all fields. Use this to retrieve secrets securely."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "vault": {
                    "type": "string",
                    "description": "Vault name or ID (optional, searches all vaults if not specified)"
                },
                "item": {
                    "type": "string",
                    "description": "Item name or ID to retrieve"
                }
            },
            "required": ["item"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("secrets")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let item = params
                .get("item")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("item parameter required".to_string()))?;

            let mut args = vec!["item", "get", item, "--format", "json"];

            if let Some(vault) = params.get("vault").and_then(|v| v.as_str()) {
                args.push("--vault");
                args.push(vault);
            }

            let output = exec_op_command(&args, &OnePasswordConfig::new()).await?;
            Ok(output)
        })
    }
}

/// List items in a vault
pub struct OnePasswordItemListTool;

impl Tool for OnePasswordItemListTool {
    fn name(&self) -> &str {
        "op_item_list"
    }

    fn description(&self) -> &str {
        "List items in a 1Password vault."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "vault": {
                    "type": "string",
                    "description": "Vault name or ID"
                }
            },
            "required": ["vault"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("secrets")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let vault = params
                .get("vault")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("vault parameter required".to_string()))?;

            let args = &["item", "list", "--vault", vault, "--format", "json"];
            let output = exec_op_command(args, &OnePasswordConfig::new()).await?;
            Ok(output)
        })
    }
}

/// Run a command with secrets injected via op
pub struct OnePasswordRunTool;

impl Tool for OnePasswordRunTool {
    fn name(&self) -> &str {
        "op_run"
    }

    fn description(&self) -> &str {
        "Run a command with 1Password secrets injected into environment. Use this to execute commands that need API keys or passwords without exposing them."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "Command to run (will be passed to sh -c)"
                },
                "env_file": {
                    "type": "string",
                    "description": "1Password item reference or .env file path to inject"
                },
                "vault": {
                    "type": "string",
                    "description": "Vault containing the item (optional)"
                }
            },
            "required": ["command"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("secrets")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let command = params
                .get("command")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("command parameter required".to_string()))?;

            if !check_op_available().await {
                return Ok(ToolOutput::error(OP_NOT_INSTALLED_MSG));
            }

            let mut cmd_args = vec!["run", "--"];
            cmd_args.push(command);

            let output = exec_op_command(&cmd_args, &OnePasswordConfig::new()).await?;
            Ok(output)
        })
    }
}

/// Sign in to 1Password (for setup only)
pub struct OnePasswordSigninTool;

impl Tool for OnePasswordSigninTool {
    fn name(&self) -> &str {
        "op_signin"
    }

    fn description(&self) -> &str {
        "Sign in to 1Password CLI. This is typically a one-time setup operation. Requires the desktop app to be running and unlocked."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "account": {
                    "type": "string",
                    "description": "Account URL (e.g., 'my.1password.com')"
                }
            },
            "required": ["account"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("secrets")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let account = params
                .get("account")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("account parameter required".to_string()))?;

            let output = exec_op_command(&["signin", account], &OnePasswordConfig::new()).await?;
            Ok(output)
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all 1Password tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(OnePasswordWhoamiTool),
            Arc::new(OnePasswordVaultListTool),
            Arc::new(OnePasswordItemListTool),
            Arc::new(OnePasswordGetItemTool),
            Arc::new(OnePasswordRunTool),
            Arc::new(OnePasswordSigninTool),
        ]
    }
}
