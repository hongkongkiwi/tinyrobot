//! Parallel tool execution engine.
//!
//! Provides the ability to execute multiple independent tools in parallel,
//! with support for:
//! - Dependency tracking between tools
//! - Timeout handling
//! - Error aggregation
//! - Result collection and presentation

use crate::agent::tools::ToolCallResult;
use crate::plugins::tools::{ToolInvokeContext, ToolInvokeError, ToolInvokeResult, ToolsRegistry};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tokio::time::{timeout, Duration};

/// A tool call with metadata for parallel execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParallelToolCall {
    /// Unique identifier for this call.
    pub id: String,
    /// The tool name.
    pub tool_name: String,
    /// The input parameters.
    pub input: Value,
    /// Optional dependencies (other tool IDs that must complete first).
    #[serde(default)]
    pub depends_on: Vec<String>,
    /// Timeout in seconds for this specific call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_seconds: Option<u64>,
}

/// Result of a parallel tool execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParallelExecutionResult {
    /// Total number of tools executed.
    pub total: usize,
    /// Number of successful executions.
    pub success_count: usize,
    /// Number of failed executions.
    pub failure_count: usize,
    /// Results for each tool (in order of completion).
    pub results: Vec<ToolExecutionResult>,
    /// Total duration in milliseconds.
    pub duration_ms: u64,
}

/// Result of an individual tool execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolExecutionResult {
    /// The tool call ID.
    pub id: String,
    /// The tool name.
    pub tool_name: String,
    /// Whether execution succeeded.
    pub success: bool,
    /// The output content (if successful).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    /// Error message (if failed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Duration in milliseconds.
    pub duration_ms: u64,
    /// Order in which this tool completed (0-indexed).
    pub completion_order: usize,
}

/// Configuration for parallel execution.
#[derive(Debug, Clone, Default)]
pub struct ParallelExecutionConfig {
    /// Maximum number of concurrent executions.
    pub max_concurrency: usize,
    /// Default timeout for each tool call.
    pub default_timeout_seconds: u64,
    /// Whether to continue executing after a failure.
    pub continue_on_error: bool,
    /// Whether to execute truly in parallel (vs. batches).
    pub truly_parallel: bool,
}

impl ParallelExecutionConfig {
    /// Create a default configuration.
    pub fn new() -> Self {
        Self {
            max_concurrency: 10,
            default_timeout_seconds: 60,
            continue_on_error: true,
            truly_parallel: true,
        }
    }

    /// Set max concurrency.
    pub fn with_max_concurrency(mut self, n: usize) -> Self {
        self.max_concurrency = n;
        self
    }

    /// Set default timeout.
    pub fn with_default_timeout(mut self, secs: u64) -> Self {
        self.default_timeout_seconds = secs;
        self
    }

    /// Set whether to continue on error.
    pub fn with_continue_on_error(mut self, continue_on_error: bool) -> Self {
        self.continue_on_error = continue_on_error;
        self
    }
}

/// Execute tools in parallel based on their dependencies.
///
/// # Arguments
/// * `calls` - The tool calls to execute.
/// * `registry` - The tools registry.
/// * `session_key` - The session context.
/// * `agent_id` - Optional agent ID.
/// * `config` - Execution configuration.
///
/// # Returns
/// The parallel execution result.
pub async fn execute_parallel(
    calls: Vec<ParallelToolCall>,
    registry: &ToolsRegistry,
    session_key: &str,
    agent_id: Option<&str>,
    config: Option<ParallelExecutionConfig>,
) -> ParallelExecutionResult {
    let config = config.unwrap_or_default();
    let start = std::time::Instant::now();

    if calls.is_empty() {
        return ParallelExecutionResult {
            total: 0,
            success_count: 0,
            failure_count: 0,
            results: Vec::new(),
            duration_ms: 0,
        };
    }

    // Build dependency graph
    let _call_ids: HashSet<String> = calls.iter().map(|c| c.id.clone()).collect();
    let _id_to_call: HashMap<String, ParallelToolCall> =
        calls.iter().map(|c| (c.id.clone(), c.clone())).collect();

    // Find calls with no dependencies (ready to run)
    let mut ready: Vec<&ParallelToolCall> =
        calls.iter().filter(|c| c.depends_on.is_empty()).collect();

    let mut results: Vec<ToolExecutionResult> = Vec::with_capacity(calls.len());
    let _completion_order: usize = 0;

    // Semaphore for concurrency control
    let semaphore = Arc::new(tokio::sync::Semaphore::new(config.max_concurrency));
    let mut handles = Vec::new();

    // Track what's been started to avoid duplicate work
    let started: Arc<tokio::sync::Mutex<HashSet<String>>> =
        Arc::new(tokio::sync::Mutex::new(HashSet::new()));

    // Process in dependency-aware batches
    while results.len() < calls.len() {
        // Get the next batch of ready tasks
        let mut batch: Vec<ParallelToolCall> = Vec::new();

        for call in &ready {
            let mut guard = started.lock().await;
            if !guard.contains(&call.id) {
                batch.push((*call).clone());
                guard.insert(call.id.clone());
            }
        }

        // Clear ready list for next iteration
        ready.clear();

        if batch.is_empty() && !handles.is_empty() {
            // Wait for some tasks to complete
            if let Some((_completed_id, result)) = wait_for_completion(&mut handles).await {
                results.push(result.clone());

                // Check for new ready tasks
                for call in calls.iter() {
                    if !started.lock().await.contains(&call.id) {
                        let deps = &call.depends_on;
                        if deps.iter().all(|d| results.iter().any(|r| r.id == *d)) {
                            ready.push(call);
                        }
                    }
                }
            }

        } else if !batch.is_empty() {
            // Execute batch in parallel
            for call in batch {
                let semaphore = semaphore.clone();
                let registry = registry.clone();
                let session_key = session_key.to_string();
                let agent_id = agent_id.map(|s| s.to_string());
                let id = call.id.clone();
                let name = call.tool_name.clone();
                let input = call.input.clone();
                let _started = started.clone();

                let handle = tokio::spawn(async move {
                    let _permit = semaphore.acquire().await.unwrap();

                    let call_start = std::time::Instant::now();
                    let timeout_secs = call.timeout_seconds.unwrap_or(60);

                    let result = match timeout(
                        Duration::from_secs(timeout_secs),
                        execute_single_tool(
                            &name,
                            input,
                            &registry,
                            &session_key,
                            agent_id.as_deref(),
                        ),
                    )
                    .await
                    {
                        Ok(Ok(output)) => ToolExecutionResult {
                            id,
                            tool_name: name.clone(),
                            success: true,
                            output: Some(output),
                            error: None,
                            duration_ms: call_start.elapsed().as_millis() as u64,
                            completion_order: 0, // Will be set later
                        },
                        Ok(Err(e)) => ToolExecutionResult {
                            id,
                            tool_name: name.clone(),
                            success: false,
                            output: None,
                            error: Some(e),
                            duration_ms: call_start.elapsed().as_millis() as u64,
                            completion_order: 0,
                        },
                        Err(_) => ToolExecutionResult {
                            id,
                            tool_name: name.clone(),
                            success: false,
                            output: None,
                            error: Some(format!("timeout after {}s", timeout_secs)),
                            duration_ms: call_start.elapsed().as_millis() as u64,
                            completion_order: 0,
                        },
                    };

                    result
                });

                handles.push(handle);
            }
        } else if !config.continue_on_error && !results.is_empty() {
            // Stop on first error if configured
            break;
        }
    }

    // Wait for all remaining handles
    while let Some(handle) = handles.pop() {
        if let Ok(result) = handle.await {
            results.push(result);
        }
    }

    // Set completion order based on duration (faster first)
    let mut results_with_order: Vec<_> = results
        .into_iter()
        .enumerate()
        .map(|(idx, mut r)| {
            r.completion_order = idx;
            r
        })
        .collect();

    // Sort by completion order to reflect execution order
    results_with_order.sort_by_key(|r| r.completion_order);

    let success_count = results_with_order.iter().filter(|r| r.success).count();
    let duration_ms = start.elapsed().as_millis() as u64;

    ParallelExecutionResult {
        total: calls.len(),
        success_count,
        failure_count: calls.len() - success_count,
        results: results_with_order,
        duration_ms,
    }
}

/// Execute a single tool call.
async fn execute_single_tool(
    tool_name: &str,
    input: Value,
    registry: &ToolsRegistry,
    session_key: &str,
    agent_id: Option<&str>,
) -> Result<String, String> {
    let ctx = ToolInvokeContext {
        agent_id: agent_id.map(|s| s.to_string()),
        session_key: session_key.to_string(),
        message_channel: None,
        account_id: None,
        sandboxed: false,
        dry_run: false,
    };

    match registry.invoke(tool_name, input, &ctx) {
        ToolInvokeResult::Success { result, .. } => {
            serde_json::to_string(&result).map_err(|e| e.to_string())
        }
        ToolInvokeResult::Error { error, .. } => Err(error.message),
    }
}

/// Wait for one task to complete and return its result.
async fn wait_for_completion(
    handles: &mut Vec<tokio::task::JoinHandle<ToolExecutionResult>>,
) -> Option<(String, ToolExecutionResult)> {
    if handles.is_empty() {
        return None;
    }

    let (result, _idx, _) = tokio::select! {
        results = futures_util::future::select_all(handles.drain(..)) => {
            results
        }
    };

    match result {
        Ok(result) => Some((result.id.clone(), result)),
        Err(_) => None,
    }
}

/// A simpler parallel executor that runs all tasks concurrently without dependency tracking.
///
/// This is faster for truly independent tool calls.
pub async fn execute_all_parallel(
    calls: Vec<ParallelToolCall>,
    registry: &ToolsRegistry,
    session_key: &str,
    agent_id: Option<&str>,
) -> ParallelExecutionResult {
    let config = ParallelExecutionConfig::new()
        .with_max_concurrency(calls.len())
        .with_continue_on_error(true);

    let start = std::time::Instant::now();
    let calls_len = calls.len();

    if calls.is_empty() {
        return ParallelExecutionResult {
            total: 0,
            success_count: 0,
            failure_count: 0,
            results: Vec::new(),
            duration_ms: 0,
        };
    }

    let semaphore = Arc::new(tokio::sync::Semaphore::new(config.max_concurrency));
    let mut handles = Vec::with_capacity(calls.len());

    for call in calls {
        let semaphore = semaphore.clone();
        let registry = registry.clone();
        let session_key = session_key.to_string();
        let agent_id = agent_id.map(|s| s.to_string());
        let id = call.id.clone();
        let name = call.tool_name.clone();
        let input = call.input.clone();

        let handle = tokio::spawn(async move {
            let _permit = semaphore.acquire().await.unwrap();

            let call_start = std::time::Instant::now();
            let timeout_secs = call
                .timeout_seconds
                .unwrap_or(config.default_timeout_seconds);

            let result = match timeout(
                Duration::from_secs(timeout_secs),
                execute_single_tool(&name, input, &registry, &session_key, agent_id.as_deref()),
            )
            .await
            {
                Ok(Ok(output)) => ToolExecutionResult {
                    id,
                    tool_name: name.clone(),
                    success: true,
                    output: Some(output),
                    error: None,
                    duration_ms: call_start.elapsed().as_millis() as u64,
                    completion_order: 0,
                },
                Ok(Err(e)) => ToolExecutionResult {
                    id,
                    tool_name: name.clone(),
                    success: false,
                    output: None,
                    error: Some(e),
                    duration_ms: call_start.elapsed().as_millis() as u64,
                    completion_order: 0,
                },
                Err(_) => ToolExecutionResult {
                    id,
                    tool_name: name.clone(),
                    success: false,
                    output: None,
                    error: Some(format!("timeout after {}s", timeout_secs)),
                    duration_ms: call_start.elapsed().as_millis() as u64,
                    completion_order: 0,
                },
            };

            result
        });

        handles.push(handle);
    }

    // Collect all results
    let mut results: Vec<ToolExecutionResult> = Vec::with_capacity(handles.len());

    for handle in handles {
        if let Ok(result) = handle.await {
            results.push(result);
        }
    }

    // Sort by duration (faster first) to get completion order
    let mut results_with_order: Vec<_> = results
        .into_iter()
        .enumerate()
        .map(|(idx, mut r)| {
            r.completion_order = idx;
            r
        })
        .collect();

    results_with_order.sort_by_key(|r| r.duration_ms);

    let success_count = results_with_order.iter().filter(|r| r.success).count();
    let duration_ms = start.elapsed().as_millis() as u64;

    ParallelExecutionResult {
        total: calls_len,
        success_count,
        failure_count: calls_len - success_count,
        results: results_with_order,
        duration_ms,
    }
}

/// Convert a Vec of tool calls to parallel tool calls with optional dependencies.
pub fn to_parallel_calls(
    calls: Vec<(String, Value)>,
    dependencies: Option<HashMap<String, Vec<String>>>,
) -> Vec<ParallelToolCall> {
    calls
        .into_iter()
        .enumerate()
        .map(|(idx, (name, input))| ParallelToolCall {
            id: format!("call-{}", idx),
            tool_name: name,
            input,
            depends_on: dependencies
                .as_ref()
                .and_then(|d| d.get(&format!("call-{}", idx)).cloned())
                .unwrap_or_default(),
            timeout_seconds: None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn test_execute_all_parallel_empty() {
        let registry = ToolsRegistry::new();
        let result = execute_all_parallel(Vec::new(), &registry, "test", None).await;

        assert_eq!(result.total, 0);
        assert_eq!(result.success_count, 0);
        assert!(result.results.is_empty());
    }

    #[tokio::test]
    async fn test_execute_all_parallel_single_tool() {
        let registry = ToolsRegistry::new();
        let calls = vec![ParallelToolCall {
            id: "call-0".to_string(),
            tool_name: "time".to_string(),
            input: json!({}),
            depends_on: vec![],
            timeout_seconds: Some(5),
        }];

        let result = execute_all_parallel(calls, &registry, "test", None).await;

        assert_eq!(result.total, 1);
        assert_eq!(result.success_count, 1);
        assert_eq!(result.failure_count, 0);
        assert_eq!(result.results.len(), 1);
        assert!(result.results[0].success);
        assert!(result.results[0]
            .output
            .as_ref()
            .unwrap()
            .contains("timestamp"));
    }

    #[tokio::test]
    async fn test_execute_all_parallel_multiple_tools() {
        let registry = ToolsRegistry::new();
        let calls = vec![
            ParallelToolCall {
                id: "call-0".to_string(),
                tool_name: "time".to_string(),
                input: json!({}),
                depends_on: vec![],
                timeout_seconds: Some(5),
            },
            ParallelToolCall {
                id: "call-1".to_string(),
                tool_name: "echo".to_string(),
                input: json!({"text": "hello"}),
                depends_on: vec![],
                timeout_seconds: Some(5),
            },
            ParallelToolCall {
                id: "call-2".to_string(),
                tool_name: "uuid".to_string(),
                input: json!({}),
                depends_on: vec![],
                timeout_seconds: Some(5),
            },
        ];

        let result = execute_all_parallel(calls, &registry, "test", None).await;

        assert_eq!(result.total, 3);
        assert_eq!(result.success_count, 3);
        assert_eq!(result.failure_count, 0);
        assert_eq!(result.results.len(), 3);
        assert!(result.duration_ms > 0);
    }

    #[tokio::test]
    async fn test_execute_all_parallel_with_timeout() {
        let registry = ToolsRegistry::new();
        let calls = vec![ParallelToolCall {
            id: "call-0".to_string(),
            tool_name: "time".to_string(),
            input: json!({}),
            depends_on: vec![],
            timeout_seconds: Some(0), // Immediate timeout
        }];

        let result = execute_all_parallel(calls, &registry, "test", None).await;

        assert_eq!(result.total, 1);
        assert_eq!(result.success_count, 0);
        assert_eq!(result.failure_count, 1);
        assert!(result.results[0]
            .error
            .as_ref()
            .unwrap()
            .contains("timeout"));
    }

    #[tokio::test]
    async fn test_execute_all_parallel_unknown_tool() {
        let registry = ToolsRegistry::new();
        let calls = vec![ParallelToolCall {
            id: "call-0".to_string(),
            tool_name: "nonexistent_tool_xyz".to_string(),
            input: json!({}),
            depends_on: vec![],
            timeout_seconds: Some(5),
        }];

        let result = execute_all_parallel(calls, &registry, "test", None).await;

        assert_eq!(result.total, 1);
        assert_eq!(result.success_count, 0);
        assert_eq!(result.failure_count, 1);
        assert!(result.results[0].error.is_some());
    }

    #[tokio::test]
    async fn test_parallel_execution_with_dependencies() {
        let registry = ToolsRegistry::new();
        let calls = vec![
            ParallelToolCall {
                id: "call-0".to_string(),
                tool_name: "time".to_string(),
                input: json!({}),
                depends_on: vec![],
                timeout_seconds: Some(5),
            },
            ParallelToolCall {
                id: "call-1".to_string(),
                tool_name: "echo".to_string(),
                input: json!({"text": "after time"}),
                depends_on: vec!["call-0".to_string()],
                timeout_seconds: Some(5),
            },
        ];

        let result = execute_parallel(calls, &registry, "test", None, None).await;

        assert_eq!(result.total, 2);
        assert_eq!(result.success_count, 2);
        assert_eq!(result.failure_count, 0);
    }

    #[tokio::test]
    async fn test_to_parallel_calls() {
        let calls = vec![
            ("read_file".to_string(), json!({"path": "/test.txt"})),
            (
                "write_file".to_string(),
                json!({"path": "/out.txt", "content": "test"}),
            ),
        ];

        let deps: HashMap<String, Vec<String>> = [
            ("call-0".to_string(), vec![]),
            ("call-1".to_string(), vec!["call-0".to_string()]),
        ]
        .iter()
        .cloned()
        .collect();

        let parallel = to_parallel_calls(calls, Some(deps));

        assert_eq!(parallel.len(), 2);
        assert_eq!(parallel[0].id, "call-0");
        assert_eq!(parallel[0].depends_on.len(), 0);
        assert_eq!(parallel[1].id, "call-1");
        assert_eq!(parallel[1].depends_on, vec!["call-0"]);
    }

    #[tokio::test]
    async fn test_parallel_config() {
        let config = ParallelExecutionConfig::new()
            .with_max_concurrency(5)
            .with_default_timeout(120)
            .with_continue_on_error(false);

        assert_eq!(config.max_concurrency, 5);
        assert_eq!(config.default_timeout_seconds, 120);
        assert!(!config.continue_on_error);
    }
}
