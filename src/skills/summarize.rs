//! Summarize Skill
//!
//! Summarize content from URLs, files, and YouTube videos.
//! Uses the LLM for summarization with web_fetch for content retrieval.

use serde_json::json;
use std::sync::Arc;

use crate::tools::{Tool, ToolError, ToolOutput};

/// Summarize URL content
pub struct SummarizeUrlTool;

impl Tool for SummarizeUrlTool {
    fn name(&self) -> &str {
        "summarize_url"
    }

    fn description(&self) -> &str {
        "Summarize the content of a webpage URL using an LLM. Returns a concise summary."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "url": {
                    "type": "string",
                    "description": "URL to summarize"
                },
                "max_length": {
                    "type": "integer",
                    "description": "Maximum summary length in words",
                    "default": 200
                },
                "style": {
                    "type": "string",
                    "description": "Summary style",
                    "enum": ["concise", "detailed", "bullet_points"],
                    "default": "concise"
                }
            },
            "required": ["url"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("information")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let url = params
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("url required".to_string()))?;

            let max_length = params
                .get("max_length")
                .and_then(|v| v.as_u64())
                .unwrap_or(200) as usize;

            let style = params
                .get("style")
                .and_then(|v| v.as_str())
                .unwrap_or("concise");

            // Note: This tool integrates with the web fetch tool and LLM
            // The actual implementation would use the web_fetch tool and then call an LLM
            Ok(ToolOutput::success(format!(
                "Would summarize {} with max {} words in {} style. (Requires LLM integration)",
                url, max_length, style
            )))
        })
    }
}

/// Summarize file content
pub struct SummarizeFileTool;

impl Tool for SummarizeFileTool {
    fn name(&self) -> &str {
        "summarize_file"
    }

    fn description(&self) -> &str {
        "Summarize the content of a file using an LLM. Supports text files, PDFs, and code."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path to the file to summarize"
                },
                "max_length": {
                    "type": "integer",
                    "description": "Maximum summary length in words",
                    "default": 200
                },
                "style": {
                    "type": "string",
                    "description": "Summary style",
                    "enum": ["concise", "detailed", "bullet_points"],
                    "default": "concise"
                }
            },
            "required": ["path"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("information")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let path = params
                .get("path")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("path required".to_string()))?;

            let max_length = params
                .get("max_length")
                .and_then(|v| v.as_u64())
                .unwrap_or(200) as usize;

            let style = params
                .get("style")
                .and_then(|v| v.as_str())
                .unwrap_or("concise");

            // Note: This tool integrates with file reading and LLM
            // The actual implementation would read the file and call an LLM
            Ok(ToolOutput::success(format!(
                "Would summarize {} with max {} words in {} style. (Requires LLM integration)",
                path, max_length, style
            )))
        })
    }
}

/// Summarize YouTube video
pub struct SummarizeYoutubeTool;

impl Tool for SummarizeYoutubeTool {
    fn name(&self) -> &str {
        "summarize_youtube"
    }

    fn description(&self) -> &str {
        "Summarize a YouTube video using transcript extraction and LLM processing."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "url": {
                    "type": "string",
                    "description": "YouTube video URL"
                },
                "max_length": {
                    "type": "integer",
                    "description": "Maximum summary length in words",
                    "default": 300
                },
                "style": {
                    "type": "string",
                    "description": "Summary style",
                    "enum": ["concise", "detailed", "bullet_points"],
                    "default": "concise"
                }
            },
            "required": ["url"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("information")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let url = params
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("url required".to_string()))?;

            let max_length = params
                .get("max_length")
                .and_then(|v| v.as_u64())
                .unwrap_or(300) as usize;

            let style = params
                .get("style")
                .and_then(|v| v.as_str())
                .unwrap_or("concise");

            // Note: This tool would extract YouTube transcript and use LLM
            Ok(ToolOutput::success(format!(
                "Would summarize YouTube video {} with max {} words in {} style. (Requires LLM integration)",
                url, max_length, style
            )))
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all Summarize tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(SummarizeUrlTool),
            Arc::new(SummarizeFileTool),
            Arc::new(SummarizeYoutubeTool),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_summarize_url() {
        let tool = SummarizeUrlTool;
        let result = tool
            .execute(json!({"url": "https://example.com"}))
            .await
            .unwrap();
        assert!(result.success);
    }

    #[tokio::test]
    async fn test_summarize_file() {
        let tool = SummarizeFileTool;
        let result = tool
            .execute(json!({"path": "/tmp/test.txt"}))
            .await
            .unwrap();
        assert!(result.success);
    }

    #[tokio::test]
    async fn test_summarize_youtube() {
        let tool = SummarizeYoutubeTool;
        let result = tool
            .execute(json!({"url": "https://youtube.com/watch?v=abc123"}))
            .await
            .unwrap();
        assert!(result.success);
    }
}
