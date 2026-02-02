//! Webhook handling module
//!
//! Provides hooks API for external integrations:
//! - POST /hooks/wake - Wake event trigger
//! - POST /hooks/agent - Dispatch message to agent
//! - POST /hooks/<mapping> - Custom hook mappings
//!
//! Also provides in-process hooks for agent lifecycle events:
//! - PreToolUse, PostToolUse - Before/after tool execution
//! - SessionStart, SessionEnd - Session lifecycle
//! - MessageSend, MessageReceive - Message lifecycle

pub mod auth;
pub mod handler;
pub mod lifecycle;
pub mod registry;

pub use auth::{extract_hooks_token, timing_safe_equal, validate_hooks_token};
pub use handler::{
    validate_agent_request, validate_wake_request, AgentRequest, AgentResponse, HooksErrorResponse,
    ValidatedAgentRequest, ValidatedWakeRequest, WakeMode, WakeRequest, WakeResponse,
};
pub use lifecycle::{
    create_hook_registry as create_lifecycle_hook_registry, HookRegistry as LifecycleHookRegistry,
    HookType, MessageHookContext, MessageHookResult, SessionHookContext, SessionHookResult,
    ToolHookContext, ToolHookResult,
};
pub use registry::{
    create_registry as create_hook_registry, HookAction, HookMapping, HookMappingContext,
    HookMappingError, HookMappingResult, HookMatch, HookRegistry, HookTransform,
};
