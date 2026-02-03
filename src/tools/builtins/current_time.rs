//! Current Time Tool
//!
//! Returns ISO 8601 formatted UTC time.

use serde_json::json;
use std::sync::Arc;

use crate::tools::{Tool, ToolError, ToolOutput};

/// Current time tool - returns ISO 8601 UTC time
pub struct CurrentTimeTool;

impl Tool for CurrentTimeTool {
    fn name(&self) -> &str {
        "current_time"
    }

    fn description(&self) -> &str {
        "Returns the current time in ISO 8601 format (UTC). Optionally returns Unix timestamp or RFC 2822 format."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "format": {
                    "type": "string",
                    "description": "Output format",
                    "enum": ["iso8601", "unix", "rfc2822"],
                    "default": "iso8601"
                }
            }
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("utilities")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let format = params
                .get("format")
                .and_then(|v| v.as_str())
                .unwrap_or("iso8601");

            use chrono::{TimeZone, Utc};

            let now = Utc::now();

            let result = match format {
                "iso8601" => now.to_rfc3339(),
                "unix" => now.timestamp().to_string(),
                "rfc2822" => now.to_rfc2822(),
                _ => now.to_rfc3339(),
            };

            Ok(ToolOutput::success(result))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_current_time_iso8601() {
        let tool = CurrentTimeTool;
        let result = tool.execute(json!({})).await.unwrap();
        assert!(result.success);
        // ISO 8601 contains 'T' separator
        assert!(result.content.contains('T'));
    }

    #[tokio::test]
    async fn test_current_time_unix() {
        let tool = CurrentTimeTool;
        let result = tool.execute(json!({"format": "unix"})).await.unwrap();
        assert!(result.success);
        // Unix timestamp is all digits
        assert!(result.content.chars().all(|c| c.is_ascii_digit()));
    }

    #[tokio::test]
    async fn test_current_time_rfc2822() {
        let tool = CurrentTimeTool;
        let result = tool.execute(json!({"format": "rfc2822"})).await.unwrap();
        assert!(result.success);
        // RFC 2822 contains comma and day name
        assert!(result.content.contains(','));
    }
}
