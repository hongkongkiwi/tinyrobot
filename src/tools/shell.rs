//! Shell Execution Tool
//!
//! Provides secure shell command execution with:
//! - Command allowlist/denylist
//! - Timeout enforcement
//! - Output size limits
//! - Environment variable filtering
//! - Shell injection prevention via argument parsing

use crate::tools::{BoxFuture, Tool, ToolError, ToolOutput};
use serde::{Deserialize, Serialize};
use shell_words;
use std::collections::HashSet;
use std::sync::Mutex;
use tokio::process::Command;
use tracing::{debug, error, info};

/// Shell execution configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellConfig {
    /// Allowed working directories (canonical paths)
    pub allowed_directories: Vec<String>,
    /// Deny list of commands (base command names only)
    pub deny_commands: Vec<String>,
    /// Allow list of commands (empty = all allowed except denylist)
    pub allow_commands: Vec<String>,
    /// Maximum output size in bytes (default 1MB)
    pub max_output_size: usize,
    /// Default timeout in seconds
    pub default_timeout: u64,
    /// Environment variables to pass through
    pub allowed_env_vars: Vec<String>,
    /// Block dangerous shell metacharacters
    pub block_metacharacters: bool,
    /// Allow shell pipes and redirections (dangerous)
    pub allow_shell_features: bool,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            allowed_directories: vec!["~".to_string(), "/tmp".to_string()],
            deny_commands: vec![
                "rm".to_string(),
                "dd".to_string(),
                "mkfs".to_string(),
                "chmod".to_string(),
                "chown".to_string(),
                "sudo".to_string(),
                "su".to_string(),
                "passwd".to_string(),
            ],
            allow_commands: Vec::new(),
            max_output_size: 1024 * 1024, // 1MB
            default_timeout: 30,
            allowed_env_vars: vec!["PATH".to_string(), "HOME".to_string()],
            block_metacharacters: true,
            allow_shell_features: false,
        }
    }
}

/// Global shell configuration
static SHELL_CONFIG: Mutex<Option<ShellConfig>> = Mutex::new(None);

/// Set the global shell configuration
pub fn set_shell_config(config: ShellConfig) {
    let mut global = SHELL_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    *global = Some(config);
}

/// Get the current shell configuration
pub fn get_shell_config() -> ShellConfig {
    let global = SHELL_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    global.clone().unwrap_or_default()
}

/// Shell execution tool
#[derive(Debug)]
pub struct ShellTool {
    config: ShellConfig,
}

/// Parsed command with arguments
#[derive(Debug)]
struct ParsedCommand {
    program: String,
    args: Vec<String>,
    has_shell_metacharacters: bool,
}

impl ShellTool {
    /// Create a new shell tool with default config
    pub fn new() -> Self {
        Self {
            config: get_shell_config(),
        }
    }

    /// Create with custom config
    pub fn with_config(config: ShellConfig) -> Self {
        Self { config }
    }

    /// Parse a command string into program and arguments
    /// Uses shell_words for safe parsing (handles quotes, escapes)
    fn parse_command(&self, command: &str) -> Result<ParsedCommand, String> {
        // Check for dangerous metacharacters if blocking is enabled
        if self.config.block_metacharacters && !self.config.allow_shell_features {
            let dangerous_chars = [';', '|', '&', '$', '`', '>', '<', '(', ')', '{', '}'];
            if command.chars().any(|c| dangerous_chars.contains(&c)) {
                return Err(format!(
                    "Shell metacharacters detected. Dangerous characters: {:?}. \
                     Set allow_shell_features=true to enable pipes and redirections.",
                    dangerous_chars
                ));
            }
        }

        // Parse using shell_words (properly handles quoting)
        let parts = shell_words::split(command)
            .map_err(|e| format!("Failed to parse command: {}", e))?;

        if parts.is_empty() {
            return Err("Empty command".to_string());
        }

        let program = parts[0].clone();
        let args = parts[1..].to_vec();

        // Check for shell metacharacters in individual arguments
        let has_shell_metacharacters = args.iter().any(|arg| {
            arg.chars().any(|c| [';', '|', '&', '$', '`', '>', '<'].contains(&c))
        });

        Ok(ParsedCommand {
            program,
            args,
            has_shell_metacharacters,
        })
    }

    /// Validate command is safe
    fn validate_command(&self, parsed: &ParsedCommand) -> Result<(), String> {
        let program_lower = parsed.program.to_lowercase();

        // Check deny list (exact match on base command)
        for deny in &self.config.deny_commands {
            if program_lower == deny.to_lowercase() {
                return Err(format!("Command '{}' is not allowed", deny));
            }
        }

        // Check allow list
        if !self.config.allow_commands.is_empty() {
            if !self.config.allow_commands.iter().any(|c| c.to_lowercase() == program_lower) {
                return Err(format!(
                    "Command '{}' not in allowlist. Allowed: {:?}",
                    parsed.program, self.config.allow_commands
                ));
            }
        }

        // Check for shell metacharacters in arguments
        if self.config.block_metacharacters && parsed.has_shell_metacharacters {
            return Err(
                "Arguments contain shell metacharacters. This is not allowed for security."
                    .to_string(),
            );
        }

        Ok(())
    }

    /// Validate working directory is allowed
    fn validate_working_dir(&self, dir: &str) -> Result<std::path::PathBuf, String> {
        let path = std::path::Path::new(dir);

        // Canonicalize to resolve symlinks and ..
        let canonical = path
            .canonicalize()
            .map_err(|e| format!("Invalid working directory '{}': {}", dir, e))?;

        // Check against allowed directories
        if self.config.allowed_directories.is_empty() {
            return Ok(canonical);
        }

        for allowed in &self.config.allowed_directories {
            let allowed_path = std::path::Path::new(allowed);
            let allowed_canonical = allowed_path
                .canonicalize()
                .unwrap_or_else(|_| allowed_path.to_path_buf());

            if canonical.starts_with(&allowed_canonical) {
                return Ok(canonical);
            }
        }

        Err(format!(
            "Working directory '{}' is not in allowed list: {:?}",
            dir, self.config.allowed_directories
        ))
    }

    /// Execute a shell command securely
    async fn execute_impl(
        &self,
        command: &str,
        working_dir: Option<&str>,
        timeout: Option<u64>,
        _capture_output: bool,
    ) -> Result<ShellResult, ShellError> {
        // Parse command safely
        let parsed = self.parse_command(command)?;

        // Validate command
        self.validate_command(&parsed)?;

        // Build command - use direct execution, not shell
        let mut cmd = Command::new(&parsed.program);
        cmd.args(&parsed.args);

        // Validate and set working directory
        if let Some(dir) = working_dir {
            let canonical_dir = self.validate_working_dir(dir)?;
            cmd.current_dir(canonical_dir);
        }

        // Filter environment variables
        cmd.env_clear(); // Start with clean environment
        for (key, value) in std::env::vars() {
            if self.config.allowed_env_vars.contains(&key) || key.starts_with("TINYROBOT_") {
                cmd.env(key, value);
            }
        }

        // Set timeout
        let timeout = timeout.unwrap_or(self.config.default_timeout);
        let output = tokio::time::timeout(std::time::Duration::from_secs(timeout), cmd.output())
            .await
            .map_err(|_| ShellError::Timeout(timeout))?;

        let output = output.map_err(|e| ShellError::Execution(e.to_string()))?;

        // Check output size
        let stdout_len = output.stdout.len();
        let stderr_len = output.stderr.len();

        if stdout_len > self.config.max_output_size {
            return Err(ShellError::OutputTooLarge(format!(
                "stdout exceeded {} bytes",
                self.config.max_output_size
            )));
        }
        if stderr_len > self.config.max_output_size {
            return Err(ShellError::OutputTooLarge(format!(
                "stderr exceeded {} bytes",
                self.config.max_output_size
            )));
        }

        Ok(ShellResult {
            success: output.status.success(),
            exit_code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        })
    }
}

/// Shell execution result
#[derive(Debug, Clone)]
pub struct ShellResult {
    pub success: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Shell execution error
#[derive(Debug, thiserror::Error)]
pub enum ShellError {
    #[error("Command validation failed: {0}")]
    Validation(String),

    #[error("Command timed out after {0}s")]
    Timeout(u64),

    #[error("Execution error: {0}")]
    Execution(String),

    #[error("Output too large: {0}")]
    OutputTooLarge(String),

    #[error("Parse error: {0}")]
    Parse(String),
}

impl std::convert::From<String> for ShellError {
    fn from(s: String) -> Self {
        ShellError::Validation(s)
    }
}

impl Tool for ShellTool {
    fn name(&self) -> &str {
        "bash"
    }

    fn description(&self) -> &str {
        "Execute a shell command securely (no pipes/redirections by default)"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "Shell command to execute. WARNING: Pipes (|), redirections (>), and other shell features are blocked by default for security."
                },
                "timeout": {
                    "type": "integer",
                    "description": "Timeout in seconds (default: 30, max: 300)",
                    "minimum": 1,
                    "maximum": 300
                },
                "working_dir": {
                    "type": "string",
                    "description": "Working directory for the command (must be in allowed list)"
                },
                "capture_output": {
                    "type": "boolean",
                    "description": "Whether to capture output (default: true)",
                    "default": true
                }
            },
            "required": ["command"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, std::result::Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let command = params
                .get("command")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("command is required".to_string()))?;

            // Additional validation: reject obviously dangerous patterns
            let dangerous_patterns = [
                "$(",
                "${",
                "`",
                "||",
                "&&",
                ";",
            ];
            
            for pattern in &dangerous_patterns {
                if command.contains(pattern) && !self.config.allow_shell_features {
                    return Err(ToolError::InvalidParameters(format!(
                        "Command contains dangerous pattern '{}' which could lead to injection. \
                         This pattern is blocked for security.",
                        pattern
                    )));
                }
            }

            let timeout = params
                .get("timeout")
                .and_then(|v| v.as_u64())
                .filter(|&t| t > 0 && t <= 300);

            let working_dir = params.get("working_dir").and_then(|v| v.as_str());

            let capture_output = params
                .get("capture_output")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);

            match self
                .execute_impl(command, working_dir, timeout, capture_output)
                .await
            {
                Ok(result) => {
                    let content = if capture_output {
                        format!(
                            "Exit code: {:?}\n\nSTDOUT:\n{}\n\nSTDERR:\n{}",
                            result.exit_code,
                            result.stdout.trim(),
                            result.stderr.trim()
                        )
                    } else {
                        format!("Exit code: {:?}", result.exit_code)
                    };

                    Ok(ToolOutput::success(content))
                }
                Err(e) => Err(ToolError::ExecutionError(e.to_string())),
            }
        })
    }
}

/// Read file tool
#[derive(Debug)]
pub struct FileReadTool {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_command_simple() {
        let tool = ShellTool::new();
        let parsed = tool.parse_command("ls -la /tmp").unwrap();
        assert_eq!(parsed.program, "ls");
        assert_eq!(parsed.args, vec!["-la", "/tmp"]);
    }

    #[test]
    fn test_parse_command_with_quotes() {
        let tool = ShellTool::new();
        let parsed = tool.parse_command("echo 'hello world'").unwrap();
        assert_eq!(parsed.program, "echo");
        assert_eq!(parsed.args, vec!["hello world"]);
    }

    #[test]
    fn test_reject_dangerous_metacharacters() {
        let tool = ShellTool::new();
        
        // Should reject command injection attempts
        let result = tool.parse_command("ls; rm -rf /");
        assert!(result.is_err());
        
        let result = tool.parse_command("ls | cat");
        assert!(result.is_err());
        
        let result = tool.parse_command("echo $(whoami)");
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_denylist() {
        let config = ShellConfig {
            deny_commands: vec!["rm".to_string()],
            ..Default::default()
        };
        let tool = ShellTool::with_config(config);
        
        let parsed = tool.parse_command("rm -rf /tmp/test").unwrap();
        let result = tool.validate_command(&parsed);
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_allowlist() {
        let config = ShellConfig {
            allow_commands: vec!["ls".to_string(), "cat".to_string()],
            ..Default::default()
        };
        let tool = ShellTool::with_config(config);
        
        // Allowed command
        let parsed = tool.parse_command("ls -la").unwrap();
        assert!(tool.validate_command(&parsed).is_ok());
        
        // Not allowed command
        let parsed = tool.parse_command("rm file").unwrap();
        assert!(tool.validate_command(&parsed).is_err());
    }
}
