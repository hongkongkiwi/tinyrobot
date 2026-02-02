//! Session Communication Tools for Agents
//!
//! Provides tools that allow agents to:
//! - List other active sessions
//! - Get history/transcript from another session
//! - Send messages to other sessions
//! - Spawn sub-agents for parallel tasks

use serde_json::{json, Value};

use crate::plugins::tools::{ToolInvokeContext, ToolInvokeResult};
use crate::sessions::{SessionMessage, SessionMessageType, SessionRegistry};

/// Tool: sessions_list - List active sessions
///
/// Returns a list of active sessions with metadata including:
/// - session key
/// - agent ID
/// - creation time
/// - last activity
/// - message count
/// - whether it's a sub-agent
pub fn sessions_list(registry: &SessionRegistry) -> ToolInvokeResult {
    match registry.list_sessions() {
        Ok(sessions) => {
            let sessions_json: Vec<Value> = sessions
                .iter()
                .map(|s| {
                    json!({
                        "key": s.key,
                        "agentId": s.agent_id,
                        "createdAt": s.created_at,
                        "lastActive": s.last_active,
                        "messageCount": s.message_count,
                        "isSubagent": s.is_subagent,
                        "parentSession": s.parent_session,
                        "task": s.task,
                        "status": s.status.to_string()
                    })
                })
                .collect();

            ToolInvokeResult::success(json!({
                "count": sessions.len(),
                "sessions": sessions_json
            }))
        }
        Err(e) => ToolInvokeResult::tool_error(format!("Failed to list sessions: {}", e)),
    }
}

/// Tool: sessions_history - Get history/transcript from a session
///
/// Parameters:
/// - session_key: The session to get history from
/// - limit: Maximum number of messages to return (default: 50)
/// - include_chat: Whether to include chat messages from session store (default: true)
/// - include_comms: Whether to include inter-session messages (default: false)
pub fn sessions_history(
    registry: &SessionRegistry,
    _session_store: &crate::sessions::SessionStore,
    args: Value,
    _ctx: &ToolInvokeContext,
) -> ToolInvokeResult {
    let session_key = args
        .get("session_key")
        .and_then(|v| v.as_str())
        .ok_or_else(|| ToolInvokeResult::tool_error("session_key is required"));

    let session_key = match session_key {
        Ok(key) => key,
        Err(result) => return result,
    };

    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .unwrap_or(50)
        .min(1000); // Cap at 1000

    let include_chat = args
        .get("include_chat")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let include_comms = args
        .get("include_comms")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let mut result = json!({});

    // Get chat history from session store
    if include_chat {
        match registry.get_history(session_key, limit) {
            Ok(history) => {
                let messages: Vec<Value> = history
                    .iter()
                    .map(|m| {
                        json!({
                            "id": m.id,
                            "role": format!("{:?}", m.role).to_lowercase(),
                            "content": m.content,
                            "timestamp": m.created_at,
                            "toolCallId": m.tool_call_id,
                            "toolName": m.tool_name
                        })
                    })
                    .collect();

                if let Some(obj) = result.as_object_mut() {
                    obj.insert("chatMessages".to_string(), json!(messages));
                    obj.insert("chatCount".to_string(), json!(messages.len()));
                }
            }
            Err(e) => {
                if let Some(obj) = result.as_object_mut() {
                    obj.insert("chatError".to_string(), json!(e.to_string()));
                }
            }
        }
    }

    // Get inter-session communication history
    if include_comms {
        match registry.get_communication_history(session_key, Some(limit)) {
            Ok(messages) => {
                let comms: Vec<Value> = messages
                    .iter()
                    .map(|m| {
                        json!({
                            "id": m.id,
                            "from": m.from_session,
                            "to": m.to_session,
                            "type": m.message_type.to_string(),
                            "content": m.content,
                            "timestamp": m.timestamp,
                            "replyTo": m.reply_to
                        })
                    })
                    .collect();

                if let Some(obj) = result.as_object_mut() {
                    obj.insert("commsMessages".to_string(), json!(comms));
                    obj.insert("commsCount".to_string(), json!(comms.len()));
                }
            }
            Err(e) => {
                if let Some(obj) = result.as_object_mut() {
                    obj.insert("commsError".to_string(), json!(e.to_string()));
                }
            }
        }
    }

    // Add session info
    match registry.get_session_info(session_key) {
        Ok(info) => {
            if let Some(obj) = result.as_object_mut() {
                obj.insert("sessionKey".to_string(), json!(info.key));
                obj.insert("isSubagent".to_string(), json!(info.is_subagent));
                obj.insert("parentSession".to_string(), json!(info.parent_session));
            }
        }
        Err(_) => {
            // Session may not exist in registry yet - that's ok
        }
    }

    ToolInvokeResult::success(result)
}

/// Tool: sessions_send - Send a message to another session
///
/// Parameters:
/// - to_session: Target session key
/// - content: Message content
/// - message_type: Type of message (text, tool_request, announce, reply)
/// - reply_to: Optional message ID this is replying to
/// - wait_for_reply: Whether to wait for a reply (default: false)
/// - timeout_secs: Timeout for waiting (default: 30)
pub async fn sessions_send(
    registry: &SessionRegistry,
    args: Value,
    ctx: &ToolInvokeContext,
) -> ToolInvokeResult {
    let to_session = match args.get("to_session").and_then(|v| v.as_str()) {
        Some(s) => s.to_string(),
        None => return ToolInvokeResult::tool_error("to_session is required"),
    };

    let content = match args.get("content").and_then(|v| v.as_str()) {
        Some(s) => s.to_string(),
        None => return ToolInvokeResult::tool_error("content is required"),
    };

    let message_type = args
        .get("message_type")
        .and_then(|v| v.as_str())
        .map(|s| match s {
            "text" => SessionMessageType::Text,
            "tool_request" => SessionMessageType::ToolRequest,
            "tool_response" => SessionMessageType::ToolResponse,
            "announce" => SessionMessageType::Announce,
            "reply" => SessionMessageType::Reply,
            "status" => SessionMessageType::Status,
            "complete" => SessionMessageType::Complete,
            _ => SessionMessageType::Text,
        })
        .unwrap_or(SessionMessageType::Text);

    let reply_to = args
        .get("reply_to")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let wait_for_reply = args
        .get("wait_for_reply")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let timeout_secs = args
        .get("timeout_secs")
        .and_then(|v| v.as_u64())
        .unwrap_or(30)
        .min(300); // Max 5 minutes

    // Build the message
    let mut msg = SessionMessage::new(&ctx.session_key, &to_session, &content, message_type);
    msg.reply_to = reply_to;

    // Send the message
    if let Err(e) = registry.send(msg.clone()) {
        return ToolInvokeResult::tool_error(format!("Failed to send message: {}", e));
    }

    // If not waiting, return immediately
    if !wait_for_reply {
        return ToolInvokeResult::success(json!({
            "sent": true,
            "messageId": msg.id,
            "toSession": to_session,
            "waiting": false
        }));
    }

    // Save the message ID before sending
    let message_id = msg.id.clone();

    // Wait for reply
    match registry.send_and_wait(msg, timeout_secs).await {
        Ok(reply) => ToolInvokeResult::success(json!({
            "sent": true,
            "messageId": message_id,
            "toSession": to_session,
            "waiting": true,
            "replyReceived": true,
            "reply": {
                "id": reply.id,
                "from": reply.from_session,
                "content": reply.content,
                "type": reply.message_type.to_string(),
                "timestamp": reply.timestamp
            }
        })),
        Err(crate::sessions::SessionError::Timeout(_)) => ToolInvokeResult::success(json!({
            "sent": true,
            "messageId": message_id,
            "toSession": to_session,
            "waiting": true,
            "replyReceived": false,
            "error": "timeout waiting for reply"
        })),
        Err(e) => ToolInvokeResult::tool_error(format!("Error waiting for reply: {}", e)),
    }
}

/// Tool: sessions_spawn - Spawn a sub-agent for parallel task execution
///
/// Parameters:
/// - task: Description of the task for the sub-agent
/// - subagent_key: Optional custom session key for the sub-agent
/// - announce: Whether to send an announcement message (default: true)
pub fn sessions_spawn(
    registry: &SessionRegistry,
    args: Value,
    ctx: &ToolInvokeContext,
) -> ToolInvokeResult {
    let task = match args.get("task").and_then(|v| v.as_str()) {
        Some(s) => s.to_string(),
        None => return ToolInvokeResult::tool_error("task is required"),
    };

    let subagent_key = args
        .get("subagent_key")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let announce = args
        .get("announce")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    // Ensure parent mailbox exists
    registry.get_or_create_mailbox(&ctx.session_key);

    // Spawn the sub-agent
    match registry.spawn_subagent(&ctx.session_key, task.clone(), subagent_key) {
        Ok(subagent_key) => {
            // If announce is false, we need to remove the announcement message
            // that spawn_subagent automatically sent
            if !announce {
                // This is a bit hacky, but we remove the last message if it's an announcement
                // from the subagent
                let _ = registry.clear_mailbox(&ctx.session_key);
            }

            ToolInvokeResult::success(json!({
                "spawned": true,
                "subagentKey": subagent_key,
                "parentSession": ctx.session_key,
                "task": task
            }))
        }
        Err(e) => ToolInvokeResult::tool_error(format!("Failed to spawn sub-agent: {}", e)),
    }
}

/// Tool: sessions_status - Get status of a sub-agent
///
/// Parameters:
/// - subagent_key: The sub-agent session key
pub fn sessions_status(registry: &SessionRegistry, args: Value) -> ToolInvokeResult {
    let subagent_key = match args.get("subagent_key").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return ToolInvokeResult::tool_error("subagent_key is required"),
    };

    // Check if it's a valid sub-agent
    let parent = registry.get_parent_session(subagent_key);

    // Get sub-agent info from mailbox
    match registry.get_session_info(subagent_key) {
        Ok(info) => ToolInvokeResult::success(json!({
            "exists": true,
            "isSubagent": info.is_subagent,
            "parentSession": parent,
            "task": info.task,
            "messageCount": info.message_count,
            "lastActive": info.last_active,
            "status": info.status.to_string()
        })),
        Err(_) => ToolInvokeResult::success(json!({
            "exists": false
        })),
    }
}

/// Tool: sessions_terminate - Terminate a sub-agent session
///
/// Parameters:
/// - subagent_key: The sub-agent session key to terminate
pub fn sessions_terminate(registry: &SessionRegistry, args: Value) -> ToolInvokeResult {
    let subagent_key = match args.get("subagent_key").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return ToolInvokeResult::tool_error("subagent_key is required"),
    };

    match registry.terminate_subagent(subagent_key) {
        Ok(()) => ToolInvokeResult::success(json!({
            "terminated": true,
            "subagentKey": subagent_key
        })),
        Err(e) => ToolInvokeResult::tool_error(format!("Failed to terminate: {}", e)),
    }
}

/// Tool: sessions_report - Report completion or status from a sub-agent to its parent
///
/// Parameters:
/// - result: The result/completion message
/// - status: Optional status update (if not completing)
/// - progress: Optional progress percentage (0-100)
pub fn sessions_report(
    registry: &SessionRegistry,
    args: Value,
    ctx: &ToolInvokeContext,
) -> ToolInvokeResult {
    // Verify this is a sub-agent
    if !registry.is_subagent(&ctx.session_key) {
        return ToolInvokeResult::tool_error(
            "sessions.report can only be called from a sub-agent session",
        );
    }

    // Check if this is a completion or status update
    if let Some(result) = args.get("result").and_then(|v| v.as_str()) {
        match registry.report_completion(&ctx.session_key, result.to_string()) {
            Ok(()) => ToolInvokeResult::success(json!({
                "reported": true,
                "type": "completion"
            })),
            Err(e) => ToolInvokeResult::tool_error(format!("Failed to report: {}", e)),
        }
    } else if let Some(status) = args.get("status").and_then(|v| v.as_str()) {
        let progress = args
            .get("progress")
            .and_then(|v| v.as_u64())
            .map(|v| v.min(100) as u8);

        match registry.report_status(&ctx.session_key, status.to_string(), progress) {
            Ok(()) => ToolInvokeResult::success(json!({
                "reported": true,
                "type": "status"
            })),
            Err(e) => ToolInvokeResult::tool_error(format!("Failed to report: {}", e)),
        }
    } else {
        ToolInvokeResult::tool_error("Either 'result' or 'status' is required")
    }
}

/// Get tool definitions for session communication tools
pub fn get_session_tool_definitions() -> Vec<crate::plugins::bindings::ToolDefinition> {
    use crate::plugins::bindings::ToolDefinition;

    vec![
        ToolDefinition {
            name: "sessions_list".to_string(),
            description: "List all active sessions with metadata including message counts, sub-agent status, and activity timestamps".to_string(),
            input_schema: serde_json::to_string(&json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            })).unwrap(),
        },
        ToolDefinition {
            name: "sessions_history".to_string(),
            description: "Get chat history and/or inter-session communication history from a specific session".to_string(),
            input_schema: serde_json::to_string(&json!({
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
            })).unwrap(),
        },
        ToolDefinition {
            name: "sessions_send".to_string(),
            description: "Send a message to another session. Can optionally wait for a reply.".to_string(),
            input_schema: serde_json::to_string(&json!({
                "type": "object",
                "properties": {
                    "to_session": {
                        "type": "string",
                        "description": "Target session key"
                    },
                    "content": {
                        "type": "string",
                        "description": "Message content"
                    },
                    "message_type": {
                        "type": "string",
                        "enum": ["text", "tool_request", "tool_response", "announce", "reply", "status", "complete"],
                        "description": "Type of message (default: text)"
                    },
                    "reply_to": {
                        "type": "string",
                        "description": "Optional message ID this is replying to"
                    },
                    "wait_for_reply": {
                        "type": "boolean",
                        "description": "Whether to wait for a reply (default: false)"
                    },
                    "timeout_secs": {
                        "type": "integer",
                        "description": "Timeout for waiting for reply in seconds (default: 30, max: 300)"
                    }
                },
                "required": ["to_session", "content"]
            })).unwrap(),
        },
        ToolDefinition {
            name: "sessions_spawn".to_string(),
            description: "Spawn a sub-agent session for parallel task execution. The sub-agent will be linked to the current session as its parent.".to_string(),
            input_schema: serde_json::to_string(&json!({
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
            })).unwrap(),
        },
        ToolDefinition {
            name: "sessions_status".to_string(),
            description: "Get status of a sub-agent session including its task, parent, and activity.".to_string(),
            input_schema: serde_json::to_string(&json!({
                "type": "object",
                "properties": {
                    "subagent_key": {
                        "type": "string",
                        "description": "The sub-agent session key"
                    }
                },
                "required": ["subagent_key"]
            })).unwrap(),
        },
        ToolDefinition {
            name: "sessions_terminate".to_string(),
            description: "Terminate a sub-agent session and notify its parent.".to_string(),
            input_schema: serde_json::to_string(&json!({
                "type": "object",
                "properties": {
                    "subagent_key": {
                        "type": "string",
                        "description": "The sub-agent session key to terminate"
                    }
                },
                "required": ["subagent_key"]
            })).unwrap(),
        },
        ToolDefinition {
            name: "sessions_report".to_string(),
            description: "Report completion or status update from a sub-agent to its parent session. Can only be called from a sub-agent session.".to_string(),
            input_schema: serde_json::to_string(&json!({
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
                },
                "additionalProperties": false
            })).unwrap(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::SessionStore;
    use std::sync::Arc;
    use tempfile::TempDir;

    fn setup_test_registry() -> (SessionRegistry, TempDir) {
        let temp_dir = TempDir::new().unwrap();
        let store = Arc::new(SessionStore::with_base_path(temp_dir.path().to_path_buf()));
        (SessionRegistry::new(store), temp_dir)
    }

    #[test]
    fn test_sessions_list() {
        let (registry, _tmp) = setup_test_registry();

        registry.get_or_create_mailbox("session-a");
        registry.get_or_create_mailbox("session-b");

        let result = sessions_list(&registry);
        match result {
            ToolInvokeResult::Success { result, .. } => {
                let count = result.get("count").unwrap().as_u64().unwrap();
                assert_eq!(count, 2);
            }
            _ => panic!("Expected success"),
        }
    }

    #[test]
    fn test_sessions_spawn() {
        let (registry, _tmp) = setup_test_registry();

        let ctx = ToolInvokeContext {
            session_key: "parent-session".to_string(),
            ..Default::default()
        };

        let args = json!({
            "task": "Research Rust async"
        });

        let result = sessions_spawn(&registry, args, &ctx);
        match result {
            ToolInvokeResult::Success { result, .. } => {
                assert!(result.get("spawned").unwrap().as_bool().unwrap());
                assert!(result
                    .get("subagentKey")
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .contains("parent-session"));
            }
            _ => panic!("Expected success"),
        }
    }

    #[test]
    fn test_sessions_status() {
        let (registry, _tmp) = setup_test_registry();

        // Spawn a sub-agent first
        registry.get_or_create_mailbox("parent");
        let subagent_key = registry
            .spawn_subagent("parent", "Task".to_string(), None)
            .unwrap();

        let args = json!({
            "subagent_key": subagent_key
        });

        let result = sessions_status(&registry, args);
        match result {
            ToolInvokeResult::Success { result, .. } => {
                assert!(result.get("exists").unwrap().as_bool().unwrap());
                assert!(result.get("isSubagent").unwrap().as_bool().unwrap());
            }
            _ => panic!("Expected success"),
        }
    }

    #[test]
    fn test_sessions_terminate() {
        let (registry, _tmp) = setup_test_registry();

        registry.get_or_create_mailbox("parent");
        let subagent_key = registry
            .spawn_subagent("parent", "Task".to_string(), None)
            .unwrap();

        let args = json!({
            "subagent_key": &subagent_key
        });

        let result = sessions_terminate(&registry, args);
        match result {
            ToolInvokeResult::Success { result, .. } => {
                assert!(result.get("terminated").unwrap().as_bool().unwrap());
            }
            _ => panic!("Expected success"),
        }
    }

    #[test]
    fn test_sessions_report_not_subagent() {
        let (registry, _tmp) = setup_test_registry();

        let ctx = ToolInvokeContext {
            session_key: "regular-session".to_string(),
            ..Default::default()
        };

        let args = json!({
            "result": "Done!"
        });

        let result = sessions_report(&registry, args, &ctx);
        match result {
            ToolInvokeResult::Error { error, .. } => {
                assert!(error.message.contains("sub-agent"));
            }
            _ => panic!("Expected error"),
        }
    }
}
