//! Tool dispatch with exec approval integration.
//!
//! Provides tool execution capabilities for agents, including:
//! - Built-in tools (time, etc.)
//! - Session communication tools (sessions_list, sessions_send, etc.)
//! - Plugin-provided tools

pub mod sessions;

use serde_json::Value;

use crate::agent::provider::ToolDefinition;
use crate::plugins::tools::{BuiltinTool, ToolInvokeContext, ToolInvokeResult, ToolsRegistry};

/// Register session communication tools in the registry
///
/// This should be called during server initialization to add the
/// sessions_* tools for agent-to-agent communication.
pub fn register_session_tools(
    registry: &ToolsRegistry,
    session_registry: std::sync::Arc<crate::sessions::SessionRegistry>,
) {
    // sessions_list - List active sessions
    let reg_list = session_registry.clone();
    registry.register_builtin_tool(BuiltinTool {
        name: "sessions_list".to_string(),
        description: "List all active sessions with metadata including message counts, sub-agent status, and activity timestamps".to_string(),
        input_schema: serde_json::json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
        handler: Box::new(move |_args, _ctx| {
            sessions::sessions_list(&reg_list)
        }),
    });

    // sessions_history - Get session history
    let reg_history = session_registry.clone();
    let store_history = session_registry.session_store.clone();
    registry.register_builtin_tool(BuiltinTool {
        name: "sessions_history".to_string(),
        description:
            "Get chat history and/or inter-session communication history from a specific session"
                .to_string(),
        input_schema: serde_json::json!({
            "type": "object",
            "properties": {
                "session_key": {
                    "type": "string",
                    "description": "The session key to get history from"
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of messages to return (default: 50, max: 1000)"
                },
                "include_chat": {
                    "type": "boolean",
                    "description": "Include chat messages from session store (default: true)"
                },
                "include_comms": {
                    "type": "boolean",
                    "description": "Include inter-session communication messages (default: false)"
                }
            },
            "required": ["session_key"]
        }),
        handler: Box::new(move |args, ctx| {
            sessions::sessions_history(&reg_history, &store_history, args, ctx)
        }),
    });

    // sessions_spawn - Spawn a sub-agent
    let reg_spawn = session_registry.clone();
    registry.register_builtin_tool(BuiltinTool {
        name: "sessions_spawn".to_string(),
        description: "Spawn a sub-agent session for parallel task execution".to_string(),
        input_schema: serde_json::json!({
            "type": "object",
            "properties": {
                "task": {
                    "type": "string",
                    "description": "Description of the task for the sub-agent"
                },
                "subagent_key": {
                    "type": "string",
                    "description": "Optional custom session key for the sub-agent"
                },
                "announce": {
                    "type": "boolean",
                    "description": "Whether to send an announcement message (default: true)"
                }
            },
            "required": ["task"]
        }),
        handler: Box::new(move |args, ctx| sessions::sessions_spawn(&reg_spawn, args, ctx)),
    });

    // sessions_status - Get sub-agent status
    let reg_status = session_registry.clone();
    registry.register_builtin_tool(BuiltinTool {
        name: "sessions_status".to_string(),
        description: "Get status of a sub-agent session".to_string(),
        input_schema: serde_json::json!({
            "type": "object",
            "properties": {
                "subagent_key": {
                    "type": "string",
                    "description": "The sub-agent session key"
                }
            },
            "required": ["subagent_key"]
        }),
        handler: Box::new(move |args, _ctx| sessions::sessions_status(&reg_status, args)),
    });

    // sessions_terminate - Terminate a sub-agent
    let reg_terminate = session_registry.clone();
    registry.register_builtin_tool(BuiltinTool {
        name: "sessions_terminate".to_string(),
        description: "Terminate a sub-agent session".to_string(),
        input_schema: serde_json::json!({
            "type": "object",
            "properties": {
                "subagent_key": {
                    "type": "string",
                    "description": "The sub-agent session key to terminate"
                }
            },
            "required": ["subagent_key"]
        }),
        handler: Box::new(move |args, _ctx| sessions::sessions_terminate(&reg_terminate, args)),
    });

    // sessions_report - Report from sub-agent to parent
    let reg_report = session_registry.clone();
    registry.register_builtin_tool(BuiltinTool {
        name: "sessions_report".to_string(),
        description: "Report completion or status from a sub-agent to its parent. Only callable from sub-agent sessions.".to_string(),
        input_schema: serde_json::json!({
            "type": "object",
            "properties": {
                "result": {
                    "type": "string",
                    "description": "The final result/completion message"
                },
                "status": {
                    "type": "string",
                    "description": "Status update message (if not completing)"
                },
                "progress": {
                    "type": "integer",
                    "minimum": 0,
                    "maximum": 100,
                    "description": "Optional progress percentage"
                }
            }
        }),
        handler: Box::new(move |args, ctx| {
            sessions::sessions_report(&reg_report, args, ctx)
        }),
    });

    // Note: sessions_send is async and needs special handling
    // It will be registered separately by the server
}

/// Result of a tool execution.
#[derive(Debug)]
pub enum ToolCallResult {
    /// Tool executed successfully.
    Ok { output: String },
    /// Tool execution failed.
    Error { message: String },
}

/// Execute a tool call via the tools registry.
pub fn execute_tool_call(
    tool_name: &str,
    tool_input: Value,
    tools_registry: &ToolsRegistry,
    session_key: &str,
    agent_id: Option<&str>,
) -> ToolCallResult {
    let ctx = ToolInvokeContext {
        agent_id: agent_id.map(|s| s.to_string()),
        session_key: session_key.to_string(),
        message_channel: None,
        account_id: None,
        sandboxed: false,
        dry_run: false,
    };

    let result = tools_registry.invoke(tool_name, tool_input, &ctx);

    match result {
        ToolInvokeResult::Success { result, .. } => ToolCallResult::Ok {
            output: serde_json::to_string(&result).unwrap_or_else(|_| "null".to_string()),
        },
        ToolInvokeResult::Error { error, .. } => ToolCallResult::Error {
            message: error.message,
        },
    }
}

/// Convert plugin tool definitions to LLM provider tool definitions.
pub fn list_provider_tools(tools_registry: &ToolsRegistry) -> Vec<ToolDefinition> {
    tools_registry
        .list_tools()
        .into_iter()
        .map(|t| ToolDefinition {
            name: t.name,
            description: t.description,
            input_schema: serde_json::from_str(&t.input_schema).unwrap_or(serde_json::json!({})),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_execute_unknown_tool() {
        let registry = ToolsRegistry::new();
        let result = execute_tool_call("nonexistent_tool", json!({}), &registry, "sess-1", None);
        match result {
            ToolCallResult::Error { message } => {
                assert!(
                    message.contains("nonexistent_tool"),
                    "error should name the tool: {message}"
                );
            }
            ToolCallResult::Ok { .. } => panic!("expected error for unknown tool"),
        }
    }

    #[test]
    fn test_execute_builtin_tool() {
        // The default registry ships with a "time" builtin
        let registry = ToolsRegistry::new();
        let result = execute_tool_call("time", json!({}), &registry, "sess-1", None);
        match result {
            ToolCallResult::Ok { output } => {
                assert!(!output.is_empty(), "time tool should return output");
                assert!(
                    output.contains("timestamp"),
                    "time output should contain timestamp: {output}"
                );
            }
            ToolCallResult::Error { message } => panic!("expected success, got error: {message}"),
        }
    }

    #[test]
    fn test_list_provider_tools_empty() {
        // Create a registry with no tools via allowlist that blocks everything
        let registry = ToolsRegistry::new();
        registry.set_allowlist(vec!["__nonexistent__".to_string()]);
        let tools = list_provider_tools(&registry);
        assert!(tools.is_empty(), "expected no tools, got {}", tools.len());
    }

    #[test]
    fn test_list_provider_tools_with_entries() {
        let registry = ToolsRegistry::new();
        let tools = list_provider_tools(&registry);
        assert!(!tools.is_empty(), "default registry should have tools");
        // Should contain the "time" builtin
        assert!(
            tools.iter().any(|t| t.name == "time"),
            "should include 'time' tool"
        );
    }

    #[test]
    fn test_execute_with_empty_name() {
        let registry = ToolsRegistry::new();
        let result = execute_tool_call("", json!({}), &registry, "sess-1", None);
        match result {
            ToolCallResult::Error { .. } => {} // expected
            ToolCallResult::Ok { .. } => panic!("expected error for empty tool name"),
        }
    }

    #[test]
    fn test_execute_with_valid_json_args() {
        let registry = ToolsRegistry::new();
        // "time" tool ignores its args, but it should still succeed with arbitrary JSON
        let result = execute_tool_call(
            "time",
            json!({"timezone": "America/New_York", "extra": 42}),
            &registry,
            "sess-1",
            Some("agent-1"),
        );
        match result {
            ToolCallResult::Ok { output } => {
                assert!(output.contains("UTC"), "time tool returns UTC: {output}");
            }
            ToolCallResult::Error { message } => panic!("expected success, got error: {message}"),
        }
    }
}
