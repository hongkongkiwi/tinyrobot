//! nano-pdf Skill
//!
//! PDF editing with natural-language instructions via nano-pdf CLI.
//! Uses the media module for secure file handling.

use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::process::Command;

use crate::tools::{Tool, ToolError, ToolOutput};

const NANO_PDF_NOT_INSTALLED_MSG: &str =
    "nano-pdf is not installed. Install via: uv pip install nano-pdf";

/// Check if nano-pdf is available
async fn check_nano_pdf_available() -> bool {
    Command::new("nano-pdf")
        .arg("--version")
        .output()
        .await
        .ok()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// PDF editing tool
pub struct NanoPdfEditTool;

impl Tool for NanoPdfEditTool {
    fn name(&self) -> &str {
        "nano_pdf_edit"
    }

    fn description(&self) -> &str {
        "Edit a specific page in a PDF using natural-language instructions. Makes targeted edits based on your description."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "input": {
                    "type": "string",
                    "description": "Input PDF file path"
                },
                "output": {
                    "type": "string",
                    "description": "Output PDF file path (defaults to overwriting input)"
                },
                "page": {
                    "type": "integer",
                    "description": "Page number to edit (0-based or 1-based - try both if unsure)"
                },
                "instruction": {
                    "type": "string",
                    "description": "Natural language instruction for the edit"
                }
            },
            "required": ["input", "page", "instruction"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn category(&self) -> Option<&str> {
        Some("documents")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            if !check_nano_pdf_available().await {
                return Ok(ToolOutput::error(NANO_PDF_NOT_INSTALLED_MSG));
            }

            let input = params
                .get("input")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("input parameter required".to_string()))?;
            let page = params
                .get("page")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| ToolError::InvalidParameters("page parameter required".to_string()))?;
            let instruction = params
                .get("instruction")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("instruction parameter required".to_string()))?;

            let output = params
                .get("output")
                .and_then(|v| v.as_str())
                .unwrap_or(input);

            let output_path = PathBuf::from(output);

            let mut cmd = Command::new("nano-pdf");
            cmd.arg("edit")
                .arg(input)
                .arg(page.to_string())
                .arg(instruction)
                .arg("-o")
                .arg(&output_path);

            let result = cmd
                .output()
                .await
                .map_err(|e| format!("Failed to execute nano-pdf: {}", e))?;

            if result.status.success() {
                Ok(ToolOutput::success(format!(
                    "PDF edited successfully. Output saved to: {}",
                    output_path.display()
                )))
            } else {
                let stderr = String::from_utf8_lossy(&result.stderr);
                Ok(ToolOutput::error(format!("nano-pdf error: {}", stderr)))
            }
        })
    }
}

/// Get PDF info
pub struct NanoPdfInfoTool;

impl Tool for NanoPdfInfoTool {
    fn name(&self) -> &str {
        "nano_pdf_info"
    }

    fn description(&self) -> &str {
        "Get information about a PDF file (pages, metadata, etc.)."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "file": {
                    "type": "string",
                    "description": "PDF file path"
                }
            },
            "required": ["file"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("documents")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            if !check_nano_pdf_available().await {
                return Ok(ToolOutput::error(NANO_PDF_NOT_INSTALLED_MSG));
            }

            let file = params
                .get("file")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("file parameter required".to_string()))?;

            let output = Command::new("nano-pdf")
                .arg("info")
                .arg(file)
                .output()
                .await
                .map_err(|e| format!("Failed to execute nano-pdf: {}", e))?;

            if output.status.success() {
                Ok(ToolOutput::success(String::from_utf8_lossy(&output.stdout).to_string()))
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                Ok(ToolOutput::error(format!("nano-pdf error: {}", stderr)))
            }
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all nano-pdf tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![Arc::new(NanoPdfEditTool), Arc::new(NanoPdfInfoTool)]
    }
}
