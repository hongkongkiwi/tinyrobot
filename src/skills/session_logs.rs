//! Session Logs Skill
//!
//! Search and analyze session transcripts and logs.

use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

use crate::tools::{Tool, ToolError, ToolOutput};

/// Session log directory configuration
const DEFAULT_SESSION_DIR: &str = "~/.config/carapace/sessions";

/// Search session transcripts
pub struct SessionLogsSearchTool;

impl Tool for SessionLogsSearchTool {
    fn name(&self) -> &str {
        "session_logs_search"
    }

    fn description(&self) -> &str {
        "Search through session transcripts and logs for specific content."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Search query"
                },
                "session_dir": {
                    "type": "string",
                    "description": "Directory containing session logs",
                    "default": "~/.config/carapace/sessions"
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of results",
                    "default": 20
                },
                "format": {
                    "type": "string",
                    "description": "Output format",
                    "enum": ["text", "json", "compact"],
                    "default": "text"
                }
            },
            "required": ["query"]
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
            let query = params
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("query required".to_string()))?;

            let session_dir = params
                .get("session_dir")
                .and_then(|v| v.as_str())
                .unwrap_or(DEFAULT_SESSION_DIR);

            let limit = params
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(20) as usize;

            let format = params
                .get("format")
                .and_then(|v| v.as_str())
                .unwrap_or("text");

            // Expand tilde in path
            let expanded_dir = shellexpand::tilde(session_dir).into_owned();
            let session_path = PathBuf::from(expanded_dir);

            if !session_path.exists() {
                return Ok(ToolOutput::success(format!(
                    "Session directory not found: {}",
                    session_path.display()
                )));
            }

            // Search through session files
            let query_lower = query.to_lowercase();
            let mut results = Vec::new();

            match tokio::fs::read_dir(&session_path).await {
                Ok(mut entries) => {
                    let mut count = 0;
                    while let Some(entry) = entries.next_entry().await? {
                        if count >= limit {
                            break;
                        }

                        if let Ok(metadata) = entry.metadata().await {
                            if metadata.is_file() {
                                if let Some(file_name) = entry.file_name().to_str() {
                                    if file_name.ends_with(".log")
                                        || file_name.ends_with(".txt")
                                        || file_name.ends_with(".json")
                                    {
                                        match tokio::fs::read_to_string(entry.path()).await {
                                            Ok(content) => {
                                                if content.to_lowercase().contains(&query_lower) {
                                                    results.push(format!(
                                                        "[{}] {}",
                                                        entry.path().display(),
                                                        content.lines().take(3).collect::<Vec<_>>().join("\n")
                                                    ));
                                                    count += 1;
                                                }
                                            }
                                            Err(_) => continue,
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Err(_) => {
                    return Ok(ToolOutput::error(format!(
                        "Failed to read session directory: {}",
                        session_path.display()
                    )));
                }
            }

            match format {
                "json" => {
                    let json_results: serde_json::Value = json!({
                        "query": query,
                        "session_dir": session_dir,
                        "count": results.len(),
                        "results": results
                    });
                    Ok(ToolOutput::success(json_results.to_string()))
                }
                "compact" => {
                    Ok(ToolOutput::success(format!(
                        "Found {} matches for '{}' in {}",
                        results.len(),
                        query,
                        session_dir
                    )))
                }
                _ => Ok(ToolOutput::success(results.join("\n\n"))),
            }
        })
    }
}

/// Get session statistics
pub struct SessionLogsStatsTool;

impl Tool for SessionLogsStatsTool {
    fn name(&self) -> &str {
        "session_logs_stats"
    }

    fn description(&self) -> &str {
        "Get statistics about session logs."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "session_dir": {
                    "type": "string",
                    "description": "Directory containing session logs",
                    "default": "~/.config/carapace/sessions"
                }
            }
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
            let session_dir = params
                .get("session_dir")
                .and_then(|v| v.as_str())
                .unwrap_or(DEFAULT_SESSION_DIR);

            // Expand tilde in path
            let expanded_dir = shellexpand::tilde(session_dir).into_owned();
            let session_path = PathBuf::from(expanded_dir);

            if !session_path.exists() {
                return Ok(ToolOutput::success(format!(
                    "Session directory not found: {}",
                    session_path.display()
                )));
            }

            let mut total_files = 0;
            let mut total_size = 0u64;
            let mut newest_file = None;
            let mut oldest_file = None;

            match tokio::fs::read_dir(&session_path).await {
                Ok(mut entries) => {
                    while let Some(entry) = entries.next_entry().await? {
                        if let Ok(metadata) = entry.metadata().await {
                            if metadata.is_file() {
                                if let Some(file_name) = entry.file_name().to_str() {
                                    if file_name.ends_with(".log")
                                        || file_name.ends_with(".txt")
                                        || file_name.ends_with(".json")
                                    {
                                        total_files += 1;
                                        total_size += metadata.len();

                                        let modified = metadata.modified()?;
                                        if newest_file.is_none()
                                            || modified > newest_file.unwrap()
                                        {
                                            newest_file = Some(modified);
                                        }
                                        if oldest_file.is_none()
                                            || modified < oldest_file.unwrap()
                                        {
                                            oldest_file = Some(modified);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Err(_) => {
                    return Ok(ToolOutput::error(format!(
                        "Failed to read session directory: {}",
                        session_path.display()
                    )));
                }
            }

            let stats = json!({
                "session_dir": session_dir,
                "total_sessions": total_files,
                "total_size_bytes": total_size,
                "total_size_mb": format!("{:.2}", total_size as f64 / 1024.0 / 1024.0),
                "oldest_session": oldest_file.map(|_| "timestamp").unwrap_or("unknown"),
                "newest_session": newest_file.map(|_| "timestamp").unwrap_or("unknown")
            });

            Ok(ToolOutput::success(stats.to_string()))
        })
    }
}

/// Export all tools as a module
pub mod skill_tools {
    use super::*;

    /// Get all Session Logs tools
    pub fn tools() -> Vec<Arc<dyn Tool>> {
        vec![
            Arc::new(SessionLogsSearchTool),
            Arc::new(SessionLogsStatsTool),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_session_logs_search_nonexistent() {
        let tool = SessionLogsSearchTool;
        let result = tool
            .execute(json!({"query": "test", "session_dir": "/nonexistent/path"}))
            .await
            .unwrap();
        assert!(result.success);
        assert!(result.content.contains("not found"));
    }

    #[tokio::test]
    async fn test_session_logs_stats_nonexistent() {
        let tool = SessionLogsStatsTool;
        let result = tool
            .execute(json!({"session_dir": "/nonexistent/path"}))
            .await
            .unwrap();
        assert!(result.success);
        assert!(result.content.contains("not found"));
    }
}
