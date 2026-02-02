//! Memory search tool for agents
//!
//! Provides agents with the ability to search through indexed memories
//! using vector similarity and full-text search.

use crate::tools::{BoxFuture, Tool, ToolError, ToolOutput};
use serde_json::json;
use std::sync::Arc;

use crate::memory::{MemoryManager, MemorySearchResult};

/// Memory search tool for agents
pub struct MemorySearchTool {
    memory_manager: Option<Arc<MemoryManager>>,
}

impl MemorySearchTool {
    /// Create a new memory search tool
    pub fn new(memory_manager: Option<Arc<MemoryManager>>) -> Self {
        Self { memory_manager }
    }

    /// Create a new memory search tool with memory manager
    pub fn with_manager(memory_manager: Arc<MemoryManager>) -> Self {
        Self {
            memory_manager: Some(memory_manager),
        }
    }

    /// Check if memory is available
    fn is_available(&self) -> bool {
        self.memory_manager.is_some()
    }
}

impl Tool for MemorySearchTool {
    fn name(&self) -> &str {
        "memory_search"
    }

    fn description(&self) -> &str {
        "Search through indexed memories and documents using semantic similarity and text matching. \
         Returns relevant documents, files, and previously indexed content based on the query."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "The search query to find relevant memories"
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of results to return (default: 10)",
                    "minimum": 1,
                    "maximum": 50,
                    "default": 10
                },
                "source_filter": {
                    "type": "string",
                    "description": "Optional filter to limit results to specific sources (e.g., file paths containing this string)"
                },
                "min_score": {
                    "type": "number",
                    "description": "Minimum relevance score threshold (0.0-1.0, default: 0.5)",
                    "minimum": 0.0,
                    "maximum": 1.0,
                    "default": 0.5
                }
            },
            "required": ["query"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("memory")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            if !self.is_available() {
                return Ok(ToolOutput::error(
                    "Memory system is not available. Please enable memory in the configuration.",
                ));
            }

            let manager = self.memory_manager.as_ref().unwrap();

            // Extract parameters
            let query = params
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("query is required".to_string()))?;

            let limit = params
                .get("limit")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
                .unwrap_or(10);

            let source_filter = params.get("source_filter").and_then(|v| v.as_str());

            let min_score = params
                .get("min_score")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(0.5);

            // Perform search
            let results = match manager.search(query, Some(limit)).await {
                Ok(results) => results,
                Err(e) => {
                    return Ok(ToolOutput::error(format!("Search failed: {}", e)));
                }
            };

            // Filter by source if specified
            let results: Vec<MemorySearchResult> = if let Some(filter) = source_filter {
                results
                    .into_iter()
                    .filter(|r| {
                        r.source
                            .as_ref()
                            .map(|s| s.contains(filter))
                            .unwrap_or(false)
                    })
                    .collect()
            } else {
                results
            };

            // Filter by minimum score
            let results: Vec<MemorySearchResult> = results
                .into_iter()
                .filter(|r| r.score >= min_score)
                .collect();

            if results.is_empty() {
                return Ok(ToolOutput::success(
                    json!({
                        "results": [],
                        "count": 0,
                        "message": "No relevant memories found for the given query."
                    })
                    .to_string(),
                ));
            }

            // Format results
            let formatted_results: Vec<serde_json::Value> = results
                .iter()
                .map(|r| {
                    json!({
                        "id": r.id,
                        "content": r.content,
                        "source": r.source,
                        "score": r.score,
                        "method": r.method,
                        "metadata": r.metadata
                    })
                })
                .collect();

            let output = json!({
                "results": formatted_results,
                "count": results.len(),
                "query": query
            });

            Ok(ToolOutput::success(output.to_string())
                .with_metadata("result_count", json!(results.len())))
        })
    }
}

/// Memory add tool for adding new memories
pub struct MemoryAddTool {
    memory_manager: Option<Arc<MemoryManager>>,
}

impl MemoryAddTool {
    /// Create a new memory add tool
    pub fn new(memory_manager: Option<Arc<MemoryManager>>) -> Self {
        Self { memory_manager }
    }

    /// Create a new memory add tool with memory manager
    pub fn with_manager(memory_manager: Arc<MemoryManager>) -> Self {
        Self {
            memory_manager: Some(memory_manager),
        }
    }

    /// Check if memory is available
    fn is_available(&self) -> bool {
        self.memory_manager.is_some()
    }
}

impl Tool for MemoryAddTool {
    fn name(&self) -> &str {
        "memory_add"
    }

    fn description(&self) -> &str {
        "Add a new memory entry to the vector store. The content will be embedded and stored for future retrieval."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "content": {
                    "type": "string",
                    "description": "The content to store in memory"
                },
                "source": {
                    "type": "string",
                    "description": "Optional source identifier (e.g., file path, URL, note name)"
                },
                "metadata": {
                    "type": "object",
                    "description": "Optional metadata to associate with the memory"
                }
            },
            "required": ["content"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("memory")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            if !self.is_available() {
                return Ok(ToolOutput::error(
                    "Memory system is not available. Please enable memory in the configuration.",
                ));
            }

            let manager = self.memory_manager.as_ref().unwrap();

            // Extract parameters
            let content = params
                .get("content")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("content is required".to_string()))?;

            let source = params.get("source").and_then(|v| v.as_str());

            let metadata = params.get("metadata").cloned();

            // Add memory
            match manager.add_memory(content, source, metadata).await {
                Ok(id) => {
                    let output = json!({
                        "success": true,
                        "id": id,
                        "message": "Memory added successfully"
                    });
                    Ok(ToolOutput::success(output.to_string()))
                }
                Err(e) => Ok(ToolOutput::error(format!("Failed to add memory: {}", e))),
            }
        })
    }
}

/// Memory stats tool for getting memory system statistics
pub struct MemoryStatsTool {
    memory_manager: Option<Arc<MemoryManager>>,
}

impl MemoryStatsTool {
    /// Create a new memory stats tool
    pub fn new(memory_manager: Option<Arc<MemoryManager>>) -> Self {
        Self { memory_manager }
    }

    /// Create a new memory stats tool with memory manager
    pub fn with_manager(memory_manager: Arc<MemoryManager>) -> Self {
        Self {
            memory_manager: Some(memory_manager),
        }
    }

    /// Check if memory is available
    fn is_available(&self) -> bool {
        self.memory_manager.is_some()
    }
}

impl Tool for MemoryStatsTool {
    fn name(&self) -> &str {
        "memory_stats"
    }

    fn description(&self) -> &str {
        "Get statistics about the memory system including vector count, indexer status, and embedding provider."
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
        Some("memory")
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            if !self.is_available() {
                return Ok(ToolOutput::success(
                    json!({
                        "available": false,
                        "message": "Memory system is not available"
                    })
                    .to_string(),
                ));
            }

            let manager = self.memory_manager.as_ref().unwrap();

            match manager.stats().await {
                Ok(stats) => {
                    let output = json!({
                        "available": true,
                        "vector_count": stats.vector_count,
                        "embedding_provider": stats.embedding_provider,
                        "indexer": stats.indexer_stats.map(|i| {
                            json!({
                                "files_indexed": i.files_indexed,
                                "files_skipped": i.files_skipped,
                                "errors": i.errors,
                                "watched_paths": i.watched_paths,
                                "last_indexed_at": i.last_indexed_at
                            })
                        })
                    });
                    Ok(ToolOutput::success(output.to_string()))
                }
                Err(e) => Ok(ToolOutput::error(format!("Failed to get stats: {}", e))),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_memory_search_tool_schema() {
        let tool = MemorySearchTool::new(None);
        let schema = tool.parameters_schema();

        assert!(schema.get("properties").is_some());
        assert!(schema.get("required").is_some());
    }

    #[test]
    fn test_memory_search_tool_name() {
        let tool = MemorySearchTool::new(None);
        assert_eq!(tool.name(), "memory_search");
    }

    #[test]
    fn test_memory_add_tool_schema() {
        let tool = MemoryAddTool::new(None);
        let schema = tool.parameters_schema();

        assert!(schema.get("properties").is_some());
        let required = schema.get("required").unwrap().as_array().unwrap();
        assert!(required.contains(&json!("content")));
    }

    #[test]
    fn test_memory_stats_tool_schema() {
        let tool = MemoryStatsTool::new(None);
        let schema = tool.parameters_schema();

        assert!(schema.get("properties").is_some());
    }

    #[tokio::test]
    async fn test_memory_search_tool_not_available() {
        let tool = MemorySearchTool::new(None);
        let result = tool.execute(json!({"query": "test"})).await;

        assert!(result.is_ok());
        let output = result.unwrap();
        assert!(!output.success);
        assert!(output.content.contains("not available"));
    }

    #[tokio::test]
    async fn test_memory_add_tool_not_available() {
        let tool = MemoryAddTool::new(None);
        let result = tool.execute(json!({"content": "test"})).await;

        assert!(result.is_ok());
        let output = result.unwrap();
        assert!(!output.success);
        assert!(output.content.contains("not available"));
    }

    #[tokio::test]
    async fn test_memory_search_missing_query() {
        // When memory is not available, the tool returns Ok with error message
        let tool = MemorySearchTool::new(None);
        let result = tool.execute(json!({})).await;

        // When memory is unavailable, it returns Ok with error message, not Err
        assert!(result.is_ok());
        let output = result.unwrap();
        assert!(!output.success);
    }

    #[tokio::test]
    async fn test_memory_add_missing_content() {
        // When memory is not available, the tool returns Ok with error message
        let tool = MemoryAddTool::new(None);
        let result = tool.execute(json!({})).await;

        // When memory is unavailable, it returns Ok with error message, not Err
        assert!(result.is_ok());
        let output = result.unwrap();
        assert!(!output.success);
    }
}
