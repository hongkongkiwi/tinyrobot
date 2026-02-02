//! In-process hooks system for agent lifecycle events.
//!
//! Provides a mechanism for plugins to register callbacks for various lifecycle events:
//! - PreToolUse: Before a tool is executed
//! - PostToolUse: After a tool execution completes
//! - SessionStart: When a new agent session starts
//! - SessionEnd: When an agent session ends
//! - MessageSend: Before a message is sent
//! - MessageReceive: After a message is received

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

/// Types of lifecycle hooks that can be registered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HookType {
    /// Before tool execution
    PreToolUse,
    /// After tool execution
    PostToolUse,
    /// Session start
    SessionStart,
    /// Session end
    SessionEnd,
    /// Before message send
    MessageSend,
    /// After message receive
    MessageReceive,
    /// Before agent turn
    PreAgentTurn,
    /// After agent turn
    PostAgentTurn,
}

/// Context for tool use hooks.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ToolHookContext {
    /// The tool name being called.
    pub tool_name: String,
    /// The input parameters to the tool.
    pub tool_input: serde_json::Value,
    /// The session key.
    pub session_key: String,
    /// The agent ID, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// The message channel, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
}

/// Result of a tool use hook.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolHookResult {
    /// Whether to continue with the tool execution.
    pub proceed: bool,
    /// Optional modified input to pass to the tool.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified_input: Option<serde_json::Value>,
    /// Optional error message if not proceeding.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Context for session hooks.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SessionHookContext {
    /// The session key.
    pub session_key: String,
    /// The agent ID, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// The initial message that started the session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initial_message: Option<String>,
    /// Additional metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<HashMap<String, serde_json::Value>>,
}

/// Result of a session hook.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionHookResult {
    /// Whether the hook was successful.
    pub success: bool,
    /// Optional error message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Optional data to pass to subsequent hooks or the session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

/// Context for message hooks.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageHookContext {
    /// The message content.
    pub content: String,
    /// The message channel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// The session key.
    pub session_key: String,
    /// Whether this is an outbound (send) or inbound (receive) message.
    pub outbound: bool,
}

/// Result of a message hook.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageHookResult {
    /// Whether to continue with message processing.
    pub proceed: bool,
    /// Optional modified content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified_content: Option<String>,
    /// Optional error message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A registered hook callback.
#[derive(Clone)]
pub struct RegisteredHook {
    /// The plugin ID that registered this hook.
    pub plugin_id: String,
    /// The hook type.
    pub hook_type: HookType,
    /// The priority (lower numbers = higher priority).
    pub priority: i32,
    /// The callback function (stored as a boxed closure).
    pub callback: Arc<dyn Fn(serde_json::Value) -> serde_json::Value + Send + Sync>,
}

impl std::fmt::Debug for RegisteredHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegisteredHook")
            .field("plugin_id", &self.plugin_id)
            .field("hook_type", &self.hook_type)
            .field("priority", &self.priority)
            .finish_non_exhaustive()
    }
}

/// The in-process hooks registry.
#[derive(Debug)]
pub struct HookRegistry {
    /// Registered hooks organized by hook type.
    hooks: RwLock<HashMap<HookType, Vec<RegisteredHook>>>,
}

impl Default for HookRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl HookRegistry {
    /// Create a new empty hooks registry.
    pub fn new() -> Self {
        Self {
            hooks: RwLock::new(HashMap::new()),
        }
    }

    /// Register a hook callback.
    ///
    /// # Arguments
    /// * `plugin_id` - The ID of the plugin registering the hook.
    /// * `hook_type` - The type of hook to register.
    /// * `priority` - The priority (lower = runs first). Use 0 as default.
    /// * `callback` - The callback function to execute.
    pub fn register<F>(&self, plugin_id: String, hook_type: HookType, priority: i32, callback: F)
    where
        F: Fn(serde_json::Value) -> serde_json::Value + Send + Sync + 'static,
    {
        let mut hooks = self.hooks.write();

        let registered = RegisteredHook {
            plugin_id,
            hook_type,
            priority,
            callback: Arc::new(callback),
        };

        hooks
            .entry(hook_type)
            .or_insert_with(Vec::new)
            .push(registered);

        // Sort by priority
        if let Some(hook_list) = hooks.get_mut(&hook_type) {
            hook_list.sort_by(|a, b| a.priority.cmp(&b.priority));
        }
    }

    /// Register a PreToolUse hook.
    pub fn register_pre_tool_use<F>(&self, plugin_id: String, priority: i32, callback: F)
    where
        F: Fn(ToolHookContext) -> ToolHookResult + Send + Sync + 'static,
    {
        self.register(plugin_id, HookType::PreToolUse, priority, move |ctx| {
            let context: ToolHookContext = serde_json::from_value(ctx).unwrap_or_default();
            let result = callback(context);
            serde_json::to_value(result).unwrap_or(serde_json::json!({ "proceed": true }))
        });
    }

    /// Register a PostToolUse hook.
    pub fn register_post_tool_use<F>(&self, plugin_id: String, priority: i32, callback: F)
    where
        F: Fn(ToolHookContext, String, bool) -> ToolHookResult + Send + Sync + 'static,
    {
        self.register(plugin_id, HookType::PostToolUse, priority, move |ctx| {
            let context: ToolHookContext = serde_json::from_value(ctx).unwrap_or_default();
            // For post-tool, we expect modified_input to contain output info
            let result = callback(context, String::new(), true);
            serde_json::to_value(result).unwrap_or(serde_json::json!({ "proceed": true }))
        });
    }

    /// Register a SessionStart hook.
    pub fn register_session_start<F>(&self, plugin_id: String, priority: i32, callback: F)
    where
        F: Fn(SessionHookContext) -> SessionHookResult + Send + Sync + 'static,
    {
        self.register(plugin_id, HookType::SessionStart, priority, move |ctx| {
            let context: SessionHookContext = serde_json::from_value(ctx).unwrap_or_default();
            let result = callback(context);
            serde_json::to_value(result).unwrap_or(serde_json::json!({ "success": true }))
        });
    }

    /// Register a SessionEnd hook.
    pub fn register_session_end<F>(&self, plugin_id: String, priority: i32, callback: F)
    where
        F: Fn(SessionHookContext) -> SessionHookResult + Send + Sync + 'static,
    {
        self.register(plugin_id, HookType::SessionEnd, priority, move |ctx| {
            let context: SessionHookContext = serde_json::from_value(ctx).unwrap_or_default();
            let result = callback(context);
            serde_json::to_value(result).unwrap_or(serde_json::json!({ "success": true }))
        });
    }

    /// Unregister all hooks for a plugin.
    pub fn unregister_plugin(&self, plugin_id: &str) {
        let mut hooks = self.hooks.write();
        for hook_list in hooks.values_mut() {
            hook_list.retain(|h| h.plugin_id != plugin_id);
        }
    }

    /// Get the count of registered hooks for a type.
    pub fn count(&self, hook_type: HookType) -> usize {
        self.hooks
            .read()
            .get(&hook_type)
            .map(|v| v.len())
            .unwrap_or(0)
    }

    /// Get total hook count.
    pub fn total_count(&self) -> usize {
        self.hooks.read().values().map(|v| v.len()).sum()
    }

    /// Check if there are any hooks registered for a type.
    pub fn has_hooks(&self, hook_type: HookType) -> bool {
        self.count(hook_type) > 0
    }

    /// Execute hooks of a given type with context.
    ///
    /// Hooks are executed in priority order. If a hook returns `proceed: false`,
    /// subsequent hooks are still executed but the final result will indicate
    /// that one hook blocked execution.
    ///
    /// # Returns
    /// A tuple of (all_proceeded, combined_results) where all_proceeded is true
    /// if no hook blocked execution.
    pub fn execute_hooks(
        &self,
        hook_type: HookType,
        context: serde_json::Value,
    ) -> (bool, Vec<serde_json::Value>) {
        let hooks = self.hooks.read();
        let hook_list = match hooks.get(&hook_type) {
            Some(list) => list.clone(),
            None => return (true, Vec::new()),
        };
        drop(hooks);

        let mut all_proceeded = true;
        let mut results = Vec::with_capacity(hook_list.len());

        for hook in hook_list {
            let result = (hook.callback)(context.clone());
            results.push(result.clone());

            // Check if this hook blocked execution
            if let Some(proceed) = result.get("proceed").and_then(|v| v.as_bool()) {
                if !proceed {
                    all_proceeded = false;
                }
            }
        }

        (all_proceeded, results)
    }

    /// Execute PreToolUse hooks.
    ///
    /// # Returns
    /// A tuple of (should_proceed, modified_input, errors).
    pub fn execute_pre_tool_hooks(
        &self,
        context: ToolHookContext,
    ) -> (bool, Option<serde_json::Value>, Vec<String>) {
        let context_value = serde_json::to_value(context).unwrap_or_default();
        let (all_proceeded, results) = self.execute_hooks(HookType::PreToolUse, context_value);

        let mut errors = Vec::new();
        let mut modified_input = None;

        for result in results {
            if let Some(err) = result.get("error").and_then(|v| v.as_str()) {
                errors.push(err.to_string());
            }
            if let Some(input) = result.get("modified_input").cloned() {
                modified_input = Some(input);
            }
        }

        (all_proceeded, modified_input, errors)
    }

    /// Execute PostToolUse hooks.
    pub fn execute_post_tool_hooks(&self, context: ToolHookContext, _output: String, _success: bool) {
        let context_value = serde_json::to_value(context).unwrap_or_default();
        let _ = self.execute_hooks(HookType::PostToolUse, context_value);
        // Post-tool hooks are fire-and-forget for now
    }

    /// Execute SessionStart hooks.
    ///
    /// # Returns
    /// A tuple of (success, data, errors).
    pub fn execute_session_start_hooks(
        &self,
        context: SessionHookContext,
    ) -> (bool, Option<serde_json::Value>, Vec<String>) {
        let context_value = serde_json::to_value(context).unwrap_or_default();
        let (_, results) = self.execute_hooks(HookType::SessionStart, context_value);

        let mut success = true;
        let mut errors = Vec::new();
        let mut data = None;

        for result in results {
            if let Some(s) = result.get("success").and_then(|v| v.as_bool()) {
                if !s {
                    success = false;
                }
            }
            if let Some(err) = result.get("error").and_then(|v| v.as_str()) {
                errors.push(err.to_string());
            }
            if let Some(d) = result.get("data").cloned() {
                data = Some(d);
            }
        }

        (success, data, errors)
    }

    /// Execute SessionEnd hooks.
    pub fn execute_session_end_hooks(&self, context: SessionHookContext) {
        let context_value = serde_json::to_value(context).unwrap_or_default();
        let _ = self.execute_hooks(HookType::SessionEnd, context_value);
    }

    /// Clear all hooks.
    pub fn clear(&self) {
        let mut hooks = self.hooks.write();
        hooks.clear();
    }
}

/// Create a new shared hook registry.
pub fn create_hook_registry() -> Arc<HookRegistry> {
    Arc::new(HookRegistry::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hook_registry_new() {
        let registry = HookRegistry::new();
        assert_eq!(registry.total_count(), 0);
    }

    #[test]
    fn test_register_pre_tool_use_hook() {
        let registry = HookRegistry::new();

        let called = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let called_clone = called.clone();

        registry.register_pre_tool_use(
            "test-plugin".to_string(),
            0,
            move |_ctx: ToolHookContext| {
                called_clone.store(true, std::sync::atomic::Ordering::SeqCst);
                ToolHookResult {
                    proceed: true,
                    modified_input: None,
                    error: None,
                }
            },
        );

        assert_eq!(registry.count(HookType::PreToolUse), 1);
        assert!(registry.has_hooks(HookType::PreToolUse));
    }

    #[test]
    fn test_execute_pre_tool_hooks() {
        let registry = HookRegistry::new();

        registry.register_pre_tool_use("test-plugin".to_string(), 0, |_ctx: ToolHookContext| {
            ToolHookResult {
                proceed: true,
                modified_input: None,
                error: None,
            }
        });

        let ctx = ToolHookContext {
            tool_name: "read_file".to_string(),
            tool_input: serde_json::json!({"path": "/test.txt"}),
            session_key: "session-1".to_string(),
            agent_id: None,
            channel: None,
        };

        let (proceed, modified_input, errors) = registry.execute_pre_tool_hooks(ctx);

        assert!(proceed);
        assert!(modified_input.is_none());
        assert!(errors.is_empty());
    }

    #[test]
    fn test_hook_blocks_execution() {
        let registry = HookRegistry::new();

        registry.register_pre_tool_use("blocker-plugin".to_string(), 0, |_ctx: ToolHookContext| {
            ToolHookResult {
                proceed: false,
                modified_input: None,
                error: Some("Blocked by plugin".to_string()),
            }
        });

        registry.register_pre_tool_use("second-plugin".to_string(), 10, |_ctx: ToolHookContext| {
            ToolHookResult {
                proceed: true,
                modified_input: None,
                error: None,
            }
        });

        let ctx = ToolHookContext {
            tool_name: "dangerous_tool".to_string(),
            tool_input: serde_json::json!({}),
            session_key: "session-1".to_string(),
            agent_id: None,
            channel: None,
        };

        let (proceed, _, errors) = registry.execute_pre_tool_hooks(ctx);

        assert!(!proceed);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("Blocked"));
    }

    #[test]
    fn test_modified_input_from_hook() {
        let registry = HookRegistry::new();

        registry.register_pre_tool_use(
            "modifier-plugin".to_string(),
            0,
            |_ctx: ToolHookContext| ToolHookResult {
                proceed: true,
                modified_input: Some(serde_json::json!({"path": "/modified.txt"})),
                error: None,
            },
        );

        let ctx = ToolHookContext {
            tool_name: "read_file".to_string(),
            tool_input: serde_json::json!({"path": "/original.txt"}),
            session_key: "session-1".to_string(),
            agent_id: None,
            channel: None,
        };

        let (_, modified_input, _) = registry.execute_pre_tool_hooks(ctx);

        assert!(modified_input.is_some());
        let input = modified_input.unwrap();
        assert_eq!(input["path"], "/modified.txt");
    }

    #[test]
    fn test_unregister_plugin() {
        let registry = HookRegistry::new();

        registry.register_pre_tool_use("plugin-1".to_string(), 0, |_ctx: ToolHookContext| {
            ToolHookResult {
                proceed: true,
                modified_input: None,
                error: None,
            }
        });

        registry.register_session_start("plugin-1".to_string(), 0, |_ctx: SessionHookContext| {
            SessionHookResult {
                success: true,
                error: None,
                data: None,
            }
        });

        assert_eq!(registry.total_count(), 2);

        registry.unregister_plugin("plugin-1");

        assert_eq!(registry.total_count(), 0);
    }

    #[test]
    fn test_execute_session_start_hooks() {
        let registry = HookRegistry::new();

        let called = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let called_clone = called.clone();

        registry.register_session_start(
            "test-plugin".to_string(),
            0,
            move |_ctx: SessionHookContext| {
                called_clone.store(true, std::sync::atomic::Ordering::SeqCst);
                SessionHookResult {
                    success: true,
                    error: None,
                    data: Some(serde_json::json!({"initialized": true})),
                }
            },
        );

        let ctx = SessionHookContext {
            session_key: "session-new".to_string(),
            agent_id: None,
            initial_message: Some("Hello".to_string()),
            metadata: None,
        };

        let (success, data, errors) = registry.execute_session_start_hooks(ctx);

        assert!(success);
        assert!(errors.is_empty());
        assert!(data.is_some());
        assert!(called.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn test_priority_ordering() {
        let registry = HookRegistry::new();

        let order = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let order_clone = order.clone();

        // Register in reverse priority order
        registry.register(
            "plugin-low".to_string(),
            HookType::PreToolUse,
            100, // lower priority = runs later
            move |_ctx: serde_json::Value| {
                let mut guard = order_clone.lock().unwrap();
                guard.push("plugin-low");
                serde_json::json!({ "proceed": true })
            },
        );

        let order_clone = order.clone();
        registry.register(
            "plugin-high".to_string(),
            HookType::PreToolUse,
            0, // higher priority = runs first
            move |_ctx: serde_json::Value| {
                let mut guard = order_clone.lock().unwrap();
                guard.push("plugin-high");
                serde_json::json!({ "proceed": true })
            },
        );

        let ctx = ToolHookContext {
            tool_name: "test".to_string(),
            tool_input: serde_json::json!({}),
            session_key: "s".to_string(),
            agent_id: None,
            channel: None,
        };
        let ctx_value = serde_json::to_value(ctx).unwrap();
        let _ = registry.execute_hooks(HookType::PreToolUse, ctx_value);

        let guard = order.lock().unwrap();
        assert_eq!(guard.len(), 2);
        assert_eq!(guard[0], "plugin-high"); // higher priority first
        assert_eq!(guard[1], "plugin-low"); // lower priority second
    }
}
