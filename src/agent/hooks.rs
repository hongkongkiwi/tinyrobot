//! Agent in-process hooks system.
//!
//! Provides a mechanism for registering and executing hooks at various points
//! during agent execution. Hooks can modify inputs, transform outputs, and
//! short-circuit execution.
//!
//! # Hook Types
//!
//! - `PreToolUse`: Before a tool is executed
//! - `PostToolUse`: After a tool execution completes
//! - `PreAgentRun`: Before an agent run starts
//! - `PostAgentRun`: After an agent run completes
//! - `PreMemoryStore`: Before data is stored to memory
//! - `PostMemoryStore`: After data is stored to memory
//! - `PreResponse`: Before a response is sent
//! - `PostResponse`: After a response is sent

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

/// Types of hooks that can be registered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HookType {
    /// Before tool execution
    PreToolUse,
    /// After tool execution
    PostToolUse,
    /// Before an agent run starts
    PreAgentRun,
    /// After an agent run completes
    PostAgentRun,
    /// Before data is stored to memory
    PreMemoryStore,
    /// After data is stored to memory
    PostMemoryStore,
    /// Before a response is sent
    PreResponse,
    /// After a response is sent
    PostResponse,
}

impl fmt::Display for HookType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HookType::PreToolUse => write!(f, "pre_tool_use"),
            HookType::PostToolUse => write!(f, "post_tool_use"),
            HookType::PreAgentRun => write!(f, "pre_agent_run"),
            HookType::PostAgentRun => write!(f, "post_agent_run"),
            HookType::PreMemoryStore => write!(f, "pre_memory_store"),
            HookType::PostMemoryStore => write!(f, "post_memory_store"),
            HookType::PreResponse => write!(f, "pre_response"),
            HookType::PostResponse => write!(f, "post_response"),
        }
    }
}

/// Result of hook execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HookResult {
    /// Continue execution with optional modified data.
    Continue(Option<Value>),
    /// Prevent the underlying action from executing.
    Prevent(String),
    /// Hook encountered an error.
    Error(String),
}

impl HookResult {
    /// Returns true if this is a Continue result.
    pub fn is_continue(&self) -> bool {
        matches!(self, HookResult::Continue(_))
    }

    /// Returns true if this is a Prevent result.
    pub fn is_prevent(&self) -> bool {
        matches!(self, HookResult::Prevent(_))
    }

    /// Returns true if this is an Error result.
    pub fn is_error(&self) -> bool {
        matches!(self, HookResult::Error(_))
    }

    /// Get the reason from a Prevent result.
    pub fn prevent_reason(&self) -> Option<&str> {
        match self {
            HookResult::Prevent(reason) => Some(reason),
            _ => None,
        }
    }

    /// Get the error message from an Error result.
    pub fn error_message(&self) -> Option<&str> {
        match self {
            HookResult::Error(msg) => Some(msg),
            _ => None,
        }
    }

    /// Get the modified value from a Continue result.
    pub fn modified_value(&self) -> Option<&Value> {
        match self {
            HookResult::Continue(Some(v)) => Some(v),
            _ => None,
        }
    }

    /// Convert to a continue with the given value, preserving prevent/error if present.
    pub fn or_modified(self, new_value: Option<Value>) -> Self {
        match self {
            HookResult::Continue(_) => HookResult::Continue(new_value),
            HookResult::Prevent(_) => self,
            HookResult::Error(_) => self,
        }
    }
}

impl From<anyhow::Error> for HookResult {
    fn from(e: anyhow::Error) -> Self {
        HookResult::Error(e.to_string())
    }
}

/// Context provided to hooks during execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookContext {
    /// Unique identifier for the agent.
    pub agent_id: String,
    /// Unique identifier for the current run.
    pub run_id: String,
    /// Timestamp when the hook is being executed.
    #[serde(default)]
    pub timestamp: DateTime<Utc>,
    /// Additional metadata for the hook context.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub metadata: HashMap<String, Value>,
    /// The session key associated with this run.
    pub session_key: Option<String>,
    /// The tool name (for tool-related hooks).
    pub tool_name: Option<String>,
    /// The message channel (if applicable).
    pub channel: Option<String>,
}

impl HookContext {
    /// Create a new hook context.
    pub fn new(agent_id: impl Into<String>, run_id: impl Into<String>) -> Self {
        Self {
            agent_id: agent_id.into(),
            run_id: run_id.into(),
            timestamp: chrono::Utc::now(),
            metadata: HashMap::new(),
            session_key: None,
            tool_name: None,
            channel: None,
        }
    }

    /// Set a metadata value.
    pub fn with_metadata(mut self, key: impl Into<String>, value: Value) -> Self {
        self.metadata.insert(key.into(), value);
        self
    }

    /// Set the session key.
    pub fn with_session_key(mut self, session_key: impl Into<String>) -> Self {
        self.session_key = Some(session_key.into());
        self
    }

    /// Set the tool name.
    pub fn with_tool_name(mut self, tool_name: impl Into<String>) -> Self {
        self.tool_name = Some(tool_name.into());
        self
    }

    /// Set the channel.
    pub fn with_channel(mut self, channel: impl Into<String>) -> Self {
        self.channel = Some(channel.into());
        self
    }

    /// Get a metadata value.
    pub fn get_metadata(&self, key: &str) -> Option<&Value> {
        self.metadata.get(key)
    }
}

/// The hook trait for implementing custom hooks.
#[async_trait::async_trait]
pub trait Hook: Send + Sync + dyn_clone::DynClone {
    /// Return the unique name of this hook.
    fn name(&self) -> &str;

    /// Return the type of hook this is.
    fn hook_type(&self) -> HookType;

    /// Execute the hook.
    async fn execute(&self, ctx: &HookContext, input: Option<&Value>) -> HookResult;
}

dyn_clone::clone_trait_object!(Hook);

/// A boxed hook for storage in the registry.
type BoxedHook = Box<dyn Hook>;

/// Internal representation of a registered hook.
#[derive(Clone)]
struct RegisteredHook {
    /// The hook instance.
    hook: Arc<dyn Hook>,
    /// Priority for execution order (lower = runs first).
    priority: i32,
    /// Optional name filter.
    name_filter: Option<String>,
}

impl fmt::Debug for RegisteredHook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegisteredHook")
            .field("name", &self.hook.name())
            .field("hook_type", &self.hook.hook_type())
            .field("priority", &self.priority)
            .finish_non_exhaustive()
    }
}

/// Configuration for hook execution.
#[derive(Debug, Clone, Default)]
pub struct HookExecutorConfig {
    /// Whether to continue executing remaining hooks after one fails.
    pub continue_on_error: bool,
    /// Whether to allow hooks to modify inputs/outputs.
    pub allow_modifications: bool,
    /// Maximum number of hooks to execute per type (0 = unlimited).
    pub max_hooks_per_type: usize,
}

impl HookExecutorConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_continue_on_error(mut self, continue_on_error: bool) -> Self {
        self.continue_on_error = continue_on_error;
        self
    }

    pub fn with_allow_modifications(mut self, allow: bool) -> Self {
        self.allow_modifications = allow;
        self
    }

    pub fn with_max_hooks(mut self, max: usize) -> Self {
        self.max_hooks_per_type = max;
        self
    }
}

/// Errors during hook registration or execution.
#[derive(Debug, thiserror::Error)]
pub enum HookError {
    #[error("hook not found: {0}")]
    HookNotFound(String),

    #[error("hook registration failed: {0}")]
    RegistrationFailed(String),

    #[error("hook execution failed: {0}")]
    ExecutionFailed(String),

    #[error("invalid hook type: {0}")]
    InvalidHookType(String),
}

/// The hooks registry for managing registered hooks.
#[derive(Debug, Default)]
pub struct HookRegistry {
    hooks: RwLock<HashMap<HookType, Vec<RegisteredHook>>>,
}

impl HookRegistry {
    /// Create a new empty registry.
    pub fn new() -> Self {
        Self {
            hooks: RwLock::new(HashMap::new()),
        }
    }

    /// Register a hook.
    pub fn register(&self, hook: Box<dyn Hook>, priority: i32) {
        self.register_with_filter(hook, priority, None);
    }

    /// Register a hook with an optional name filter.
    pub fn register_with_filter(
        &self,
        hook: Box<dyn Hook>,
        priority: i32,
        name_filter: Option<String>,
    ) {
        let hook_type = hook.hook_type();
        let mut hooks = self.hooks.write();

        let registered = RegisteredHook {
            hook: Arc::from(hook),
            priority,
            name_filter,
        };

        hooks
            .entry(hook_type)
            .or_insert_with(Vec::new)
            .push(registered);

        if let Some(hook_list) = hooks.get_mut(&hook_type) {
            hook_list.sort_by(|a, b| a.priority.cmp(&b.priority));
        }
    }

    /// Unregister a hook by name.
    pub fn unregister(&self, name: &str) -> bool {
        let mut hooks = self.hooks.write();
        let mut removed = false;

        for hook_list in hooks.values_mut() {
            hook_list.retain(|h| h.hook.name() != name);
            if hook_list.iter().any(|h| h.hook.name() == name) {
                removed = true;
            }
        }

        removed
    }

    /// Unregister all hooks of a specific type.
    pub fn unregister_by_type(&self, hook_type: HookType) {
        let mut hooks = self.hooks.write();
        if let Some(list) = hooks.get_mut(&hook_type) {
            list.clear();
        }
    }

    /// Clear all registered hooks.
    pub fn clear(&self) {
        let mut hooks = self.hooks.write();
        hooks.clear();
    }

    /// Get the count of hooks for a type.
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

    /// Get all hook names.
    pub fn hook_names(&self) -> Vec<String> {
        let hooks = self.hooks.read();
        hooks
            .values()
            .flat_map(|list| list.iter().map(|h| h.hook.name().to_string()))
            .collect()
    }

    /// Get all registered hooks for a type.
    pub fn get_hooks(&self, hook_type: HookType) -> Vec<Arc<dyn Hook>> {
        let hooks = self.hooks.read();
        hooks
            .get(&hook_type)
            .map(|list| list.iter().map(|h| h.hook.clone()).collect())
            .unwrap_or_default()
    }

    /// Check if a hook with the given name exists.
    pub fn contains(&self, name: &str) -> bool {
        let hooks = self.hooks.read();
        hooks
            .values()
            .any(|list| list.iter().any(|h| h.hook.name() == name))
    }
}

/// The hook executor for running hooks.
#[derive(Debug)]
pub struct HookExecutor {
    registry: Arc<HookRegistry>,
    config: HookExecutorConfig,
}

impl HookExecutor {
    /// Create a new executor with the given registry.
    pub fn new(registry: Arc<HookRegistry>) -> Self {
        Self {
            registry,
            config: HookExecutorConfig::default(),
        }
    }

    /// Create a new executor with custom config.
    pub fn with_config(registry: Arc<HookRegistry>, config: HookExecutorConfig) -> Self {
        Self { registry, config }
    }

    /// Execute hooks of a specific type.
    ///
    /// If any hook returns `Prevent`, execution is short-circuited.
    pub async fn execute_hooks(
        &self,
        hook_type: HookType,
        ctx: &HookContext,
        input: Option<Value>,
    ) -> (HookResult, Vec<HookResult>) {
        let hooks = self.registry.get_hooks(hook_type);
        if hooks.is_empty() {
            return (HookResult::Continue(input), Vec::new());
        }

        let mut results = Vec::with_capacity(hooks.len());
        let mut current_input = input;

        let max_hooks = if self.config.max_hooks_per_type == 0 {
            hooks.len()
        } else {
            self.config.max_hooks_per_type.min(hooks.len())
        };

        for hook in hooks.into_iter().take(max_hooks) {
            match hook.execute(ctx, current_input.as_ref()).await {
                HookResult::Continue(modified) => {
                    if self.config.allow_modifications {
                        current_input = modified.clone();
                    }
                    results.push(HookResult::Continue(modified));
                }
                HookResult::Prevent(reason) => {
                    results.push(HookResult::Prevent(reason.clone()));
                    return (HookResult::Prevent(reason), results);
                }
                HookResult::Error(msg) => {
                    results.push(HookResult::Error(msg.clone()));

                    if !self.config.continue_on_error {
                        return (HookResult::Error(msg), results);
                    }
                }
            }
        }

        let final_result = results
            .last()
            .cloned()
            .unwrap_or_else(|| HookResult::Continue(current_input));
        (final_result, results)
    }

    /// Execute PreToolUse hooks.
    pub async fn execute_pre_tool_hooks(
        &self,
        ctx: &HookContext,
        tool_input: Value,
    ) -> (bool, Option<Value>, Vec<HookResult>) {
        let (result, results) = self
            .execute_hooks(HookType::PreToolUse, ctx, Some(tool_input))
            .await;

        match result {
            HookResult::Continue(modified) => (true, modified, results),
            HookResult::Prevent(reason) => {
                tracing::debug!(hook = "pre_tool_use", reason = %reason, "tool execution prevented");
                (false, None, results)
            }
            HookResult::Error(msg) => {
                tracing::error!(hook = "pre_tool_use", error = %msg, "hook error");
                (true, None, results)
            }
        }
    }

    /// Execute PostToolUse hooks.
    pub async fn execute_post_tool_hooks(
        &self,
        ctx: &HookContext,
        tool_output: Option<Value>,
    ) -> Vec<HookResult> {
        let (_, results) = self
            .execute_hooks(HookType::PostToolUse, ctx, tool_output)
            .await;
        results
    }

    /// Execute PreAgentRun hooks.
    pub async fn execute_pre_agent_run_hooks(&self, ctx: &HookContext) -> (bool, Vec<HookResult>) {
        let (result, results) = self.execute_hooks(HookType::PreAgentRun, ctx, None).await;

        match result {
            HookResult::Continue(_) => (true, results),
            HookResult::Prevent(reason) => {
                tracing::info!(run_id = %ctx.run_id, reason = %reason, "agent run prevented");
                (false, results)
            }
            HookResult::Error(msg) => {
                tracing::error!(run_id = %ctx.run_id, error = %msg, "pre-agent run hook error");
                (true, results)
            }
        }
    }

    /// Execute PostAgentRun hooks.
    pub async fn execute_post_agent_run_hooks(
        &self,
        ctx: &HookContext,
        run_result: Option<Value>,
    ) -> Vec<HookResult> {
        let (_, results) = self
            .execute_hooks(HookType::PostAgentRun, ctx, run_result)
            .await;
        results
    }

    /// Execute PreMemoryStore hooks.
    pub async fn execute_pre_memory_store_hooks(
        &self,
        ctx: &HookContext,
        data: Value,
    ) -> (bool, Option<Value>, Vec<HookResult>) {
        let (result, results) = self
            .execute_hooks(HookType::PreMemoryStore, ctx, Some(data))
            .await;

        match result {
            HookResult::Continue(modified) => (true, modified, results),
            HookResult::Prevent(reason) => {
                tracing::debug!(hook = "pre_memory_store", reason = %reason, "memory store prevented");
                (false, None, results)
            }
            HookResult::Error(msg) => {
                tracing::error!(hook = "pre_memory_store", error = %msg, "hook error");
                (true, None, results)
            }
        }
    }

    /// Execute PostMemoryStore hooks.
    pub async fn execute_post_memory_store_hooks(
        &self,
        ctx: &HookContext,
        store_result: Option<Value>,
    ) -> Vec<HookResult> {
        let (_, results) = self
            .execute_hooks(HookType::PostMemoryStore, ctx, store_result)
            .await;
        results
    }

    /// Execute PreResponse hooks.
    pub async fn execute_pre_response_hooks(
        &self,
        ctx: &HookContext,
        response: Value,
    ) -> (bool, Option<Value>, Vec<HookResult>) {
        let (result, results) = self
            .execute_hooks(HookType::PreResponse, ctx, Some(response))
            .await;

        match result {
            HookResult::Continue(modified) => (true, modified, results),
            HookResult::Prevent(reason) => {
                tracing::debug!(hook = "pre_response", reason = %reason, "response prevented");
                (false, None, results)
            }
            HookResult::Error(msg) => {
                tracing::error!(hook = "pre_response", error = %msg, "hook error");
                (true, None, results)
            }
        }
    }

    /// Execute PostResponse hooks.
    pub async fn execute_post_response_hooks(
        &self,
        ctx: &HookContext,
        response_result: Option<Value>,
    ) -> Vec<HookResult> {
        let (_, results) = self
            .execute_hooks(HookType::PostResponse, ctx, response_result)
            .await;
        results
    }
}

/// Create a new shared hook registry.
pub fn create_hook_registry() -> Arc<HookRegistry> {
    Arc::new(HookRegistry::new())
}

/// Create a new hook executor with the given registry.
pub fn create_hook_executor(registry: Arc<HookRegistry>) -> HookExecutor {
    HookExecutor::new(registry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Debug, Clone)]
    struct TestHook {
        name: String,
        hook_type: HookType,
        call_count: Arc<AtomicUsize>,
        should_prevent: bool,
        should_error: bool,
        modify_input: bool,
    }

    impl TestHook {
        fn new(name: String, hook_type: HookType) -> Self {
            Self {
                name,
                hook_type,
                call_count: Arc::new(AtomicUsize::new(0)),
                should_prevent: false,
                should_error: false,
                modify_input: false,
            }
        }

        fn with_prevent(mut self, prevent: bool) -> Self {
            self.should_prevent = prevent;
            self
        }

        fn with_error(mut self, error: bool) -> Self {
            self.should_error = error;
            self
        }

        fn with_modify_input(mut self, modify: bool) -> Self {
            self.modify_input = modify;
            self
        }
    }

    #[async_trait]
    impl Hook for TestHook {
        fn name(&self) -> &str {
            self.name.as_str()
        }

        fn hook_type(&self) -> HookType {
            self.hook_type
        }

        async fn execute(&self, _ctx: &HookContext, input: Option<&Value>) -> HookResult {
            self.call_count.fetch_add(1, Ordering::SeqCst);

            if self.should_error {
                return HookResult::Error("test error".to_string());
            }

            if self.should_prevent {
                return HookResult::Prevent("prevented by test".to_string());
            }

            if self.modify_input {
                let mut modified = input.cloned().unwrap_or(Value::Null);
                if let Some(obj) = modified.as_object_mut() {
                    obj.insert(
                        "modified_by".to_string(),
                        Value::String(self.name.to_string()),
                    );
                }
                return HookResult::Continue(Some(modified));
            }

            HookResult::Continue(None)
        }
    }

    #[tokio::test]
    async fn test_hook_registry_register() {
        let registry = Arc::new(HookRegistry::new());
        let hook = Box::new(TestHook::new("test-hook".to_string(), HookType::PreToolUse));

        registry.register(hook, 0);

        assert_eq!(registry.total_count(), 1);
        assert!(registry.contains("test-hook"));
        assert!(registry.has_hooks(HookType::PreToolUse));
    }

    #[tokio::test]
    async fn test_hook_registry_unregister() {
        let registry = Arc::new(HookRegistry::new());
        registry.register(
            Box::new(TestHook::new("hook-1".to_string(), HookType::PreToolUse)),
            0,
        );
        registry.register(
            Box::new(TestHook::new("hook-2".to_string(), HookType::PreToolUse)),
            1,
        );

        let removed = registry.unregister("hook-1");
        assert!(removed);
        assert_eq!(registry.total_count(), 1);
        assert!(!registry.contains("hook-1"));
        assert!(registry.contains("hook-2"));
    }

    #[tokio::test]
    async fn test_hook_prevents_execution() {
        let registry = Arc::new(HookRegistry::new());

        registry.register(
            Box::new(TestHook::new("blocker".to_string(), HookType::PreToolUse).with_prevent(true)),
            0,
        );

        let not_called_hook = TestHook::new("should-not-call".to_string(), HookType::PreToolUse);
        registry.register(Box::new(not_called_hook.clone()), 1);

        let ctx = HookContext::new("agent-1", "run-1");
        let executor = HookExecutor::new(registry.clone());

        let (result, results) = executor
            .execute_hooks(HookType::PreToolUse, &ctx, None)
            .await;

        assert!(matches!(result, HookResult::Prevent(_)));
        assert_eq!(results.len(), 1);
        assert_eq!(not_called_hook.call_count.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn test_hook_allows_execution_on_error_by_default() {
        let registry = Arc::new(HookRegistry::new());

        registry.register(
            Box::new(
                TestHook::new("error-hook".to_string(), HookType::PreToolUse).with_error(true),
            ),
            0,
        );

        let called_hook = TestHook::new("should-call".to_string(), HookType::PreToolUse);
        registry.register(Box::new(called_hook.clone()), 1);

        let ctx = HookContext::new("agent-1", "run-1");
        let executor = HookExecutor::new(registry.clone());

        let (result, results) = executor
            .execute_hooks(HookType::PreToolUse, &ctx, None)
            .await;

        assert_eq!(results.len(), 2);
        assert!(matches!(result, HookResult::Error(_)));
        assert_eq!(called_hook.call_count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn test_hook_stops_on_error_with_config() {
        let registry = Arc::new(HookRegistry::new());

        registry.register(
            Box::new(
                TestHook::new("error-hook".to_string(), HookType::PreToolUse).with_error(true),
            ),
            0,
        );

        let not_called_hook = TestHook::new("should-not-call".to_string(), HookType::PreToolUse);
        registry.register(Box::new(not_called_hook.clone()), 1);

        let ctx = HookContext::new("agent-1", "run-1");
        let config = HookExecutorConfig::new().with_continue_on_error(false);
        let executor = HookExecutor::with_config(registry.clone(), config);

        let (result, results) = executor
            .execute_hooks(HookType::PreToolUse, &ctx, None)
            .await;

        assert_eq!(results.len(), 1);
        assert!(matches!(result, HookResult::Error(_)));
        assert_eq!(not_called_hook.call_count.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn test_hook_input_modification() {
        let registry = Arc::new(HookRegistry::new());

        registry.register(
            Box::new(
                TestHook::new("modifier".to_string(), HookType::PreToolUse).with_modify_input(true),
            ),
            0,
        );

        let ctx = HookContext::new("agent-1", "run-1");
        let config = HookExecutorConfig::new().with_allow_modifications(true);
        let executor = HookExecutor::with_config(registry.clone(), config);

        let input = serde_json::json!({"original": true});
        let (result, _) = executor
            .execute_hooks(HookType::PreToolUse, &ctx, Some(input))
            .await;

        if let Some(modified) = result.modified_value() {
            assert_eq!(modified["original"], true);
            assert_eq!(modified["modified_by"], "modifier");
        } else {
            panic!("Expected modified value");
        }
    }

    #[tokio::test]
    async fn test_hook_context_creation() {
        let ctx = HookContext::new("agent-123", "run-456")
            .with_session_key("session-abc")
            .with_tool_name("read_file")
            .with_channel("whatsapp")
            .with_metadata("key", Value::String("value".to_string()));

        assert_eq!(ctx.agent_id, "agent-123");
        assert_eq!(ctx.run_id, "run-456");
        assert_eq!(ctx.session_key, Some("session-abc".to_string()));
        assert_eq!(ctx.tool_name, Some("read_file".to_string()));
        assert_eq!(ctx.channel, Some("whatsapp".to_string()));
        assert_eq!(
            ctx.get_metadata("key"),
            Some(&Value::String("value".to_string()))
        );
    }

    #[tokio::test]
    async fn test_pre_tool_hooks() {
        let registry = Arc::new(HookRegistry::new());
        let executor = HookExecutor::new(registry.clone());

        let ctx = HookContext::new("agent-1", "run-1");
        let input = serde_json::json!({"path": "/test.txt"});

        let (proceed, modified, results) = executor.execute_pre_tool_hooks(&ctx, input).await;

        assert!(proceed);
        assert!(modified.is_none());
        assert!(results.is_empty());
    }

    #[tokio::test]
    async fn test_empty_registry() {
        let registry = Arc::new(HookRegistry::new());
        let executor = HookExecutor::new(registry.clone());

        let ctx = HookContext::new("agent-1", "run-1");

        let (result, results) = executor
            .execute_hooks(HookType::PreToolUse, &ctx, None)
            .await;

        assert!(matches!(result, HookResult::Continue(None)));
        assert!(results.is_empty());
    }

    #[tokio::test]
    async fn test_clear_registry() {
        let registry = Arc::new(HookRegistry::new());
        registry.register(
            Box::new(TestHook::new("hook-1".to_string(), HookType::PreToolUse)),
            0,
        );
        registry.register(
            Box::new(TestHook::new("hook-2".to_string(), HookType::PostToolUse)),
            0,
        );

        assert_eq!(registry.total_count(), 2);

        registry.clear();

        assert_eq!(registry.total_count(), 0);
    }

    #[tokio::test]
    async fn test_max_hooks_per_type() {
        let registry = Arc::new(HookRegistry::new());

        for i in 0..10 {
            let name = format!("hook-{}", i);
            registry.register(Box::new(TestHook::new(name, HookType::PreToolUse)), i);
        }

        let config = HookExecutorConfig::new().with_max_hooks(5);
        let executor = HookExecutor::with_config(registry.clone(), config);

        let ctx = HookContext::new("agent-1", "run-1");

        let (_, results) = executor
            .execute_hooks(HookType::PreToolUse, &ctx, None)
            .await;

        assert_eq!(results.len(), 5);
    }

    #[tokio::test]
    async fn test_hook_result_utilities() {
        let continue_result = HookResult::Continue(Some(serde_json::json!({"key": "value"})));
        assert!(continue_result.is_continue());
        assert!(!continue_result.is_prevent());
        assert!(!continue_result.is_error());
        assert!(continue_result.modified_value().is_some());

        let prevent_result = HookResult::Prevent("reason".to_string());
        assert!(!prevent_result.is_continue());
        assert!(prevent_result.is_prevent());
        assert!(!prevent_result.is_error());
        assert_eq!(prevent_result.prevent_reason(), Some("reason"));

        let error_result = HookResult::Error("oops".to_string());
        assert!(!error_result.is_continue());
        assert!(!error_result.is_prevent());
        assert!(error_result.is_error());
        assert_eq!(error_result.error_message(), Some("oops"));
    }
}
