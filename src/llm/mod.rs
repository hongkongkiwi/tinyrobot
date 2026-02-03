//! Multi-LLM provider module.
//!
//! Provides a unified interface for multiple LLM providers including
//! Anthropic, OpenAI, Google Gemini, Ollama, and AWS Bedrock.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

/// Errors that can occur during LLM operations.
#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("Provider error: {0}")]
    Provider(String),

    #[error("Invalid API key: {0}")]
    InvalidApiKey(String),

    #[error("Invalid base URL: {0}")]
    InvalidBaseUrl(String),

    #[error("Model not found: {0}")]
    ModelNotFound(String),

    #[error("Streaming error: {0}")]
    Stream(String),

    #[error("Tool execution error: {0}")]
    ToolExecution(String),

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Rate limit exceeded")]
    RateLimit,

    #[error("Request timeout")]
    Timeout,
}

impl From<crate::agent::AgentError> for LlmError {
    fn from(e: crate::agent::AgentError) -> Self {
        match e {
            crate::agent::AgentError::Provider(msg) => LlmError::Provider(msg),
            crate::agent::AgentError::InvalidApiKey(msg) => LlmError::InvalidApiKey(msg),
            crate::agent::AgentError::InvalidBaseUrl(msg) => LlmError::InvalidBaseUrl(msg),
            crate::agent::AgentError::ToolExecution(msg) => LlmError::ToolExecution(msg),
            crate::agent::AgentError::Stream(msg) => LlmError::Stream(msg),
            _ => LlmError::Provider(e.to_string()),
        }
    }
}

impl From<crate::llm::oauth::OAuthError> for LlmError {
    fn from(e: crate::llm::oauth::OAuthError) -> Self {
        LlmError::Provider(e.to_string())
    }
}

impl From<LlmError> for crate::agent::AgentError {
    fn from(e: LlmError) -> Self {
        match e {
            LlmError::Provider(msg) => crate::agent::AgentError::Provider(msg),
            LlmError::InvalidApiKey(msg) => crate::agent::AgentError::InvalidApiKey(msg),
            LlmError::InvalidBaseUrl(msg) => crate::agent::AgentError::InvalidBaseUrl(msg),
            LlmError::ToolExecution(msg) => crate::agent::AgentError::ToolExecution(msg),
            LlmError::Stream(msg) => crate::agent::AgentError::Stream(msg),
            _ => crate::agent::AgentError::Provider(e.to_string()),
        }
    }
}

/// A streaming event from the LLM.
#[derive(Debug, Clone)]
pub enum StreamEvent {
    /// Incremental text output.
    TextDelta { text: String },

    /// The model wants to call a tool.
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },

    /// The model finished its turn.
    Stop {
        reason: StopReason,
        usage: TokenUsage,
    },

    /// Unrecoverable error from the provider.
    Error { message: String },
}

/// Why the model stopped generating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    EndTurn,
    ToolUse,
    MaxTokens,
    StopSequence,
    ContentFilter,
}

/// Token counts for a single LLM response.
#[derive(Debug, Clone, Copy, Default)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

/// A request to the LLM.
#[derive(Debug, Clone)]
pub struct CompletionRequest {
    pub model: String,
    pub messages: Vec<LlmMessage>,
    pub system: Option<String>,
    pub tools: Vec<ToolDefinition>,
    pub max_tokens: u32,
    pub temperature: Option<f64>,
}

/// A message in the LLM conversation.
#[derive(Debug, Clone)]
pub struct LlmMessage {
    pub role: LlmRole,
    pub content: Vec<ContentBlock>,
}

impl LlmMessage {
    pub fn user(text: impl Into<String>) -> Self {
        Self {
            role: LlmRole::User,
            content: vec![ContentBlock::Text { text: text.into() }],
        }
    }

    pub fn assistant(text: impl Into<String>) -> Self {
        Self {
            role: LlmRole::Assistant,
            content: vec![ContentBlock::Text { text: text.into() }],
        }
    }
}

/// Role of a message in the LLM conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LlmRole {
    User,
    Assistant,
    System,
}

/// A content block within a message.
#[derive(Debug, Clone)]
pub enum ContentBlock {
    Text {
        text: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },
    ToolResult {
        tool_use_id: String,
        content: String,
        is_error: bool,
    },
}

/// A tool definition for the LLM.
#[derive(Debug, Clone)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
}

/// Health status returned by health check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthCheckStatus {
    /// Provider is healthy and ready.
    Healthy,
    /// Provider is degraded but functional.
    Degraded,
    /// Provider is unhealthy and should not be used.
    Unhealthy,
}

/// Trait for LLM providers.
#[async_trait]
pub trait LlmProvider: Send + Sync {
    /// Get the provider name.
    fn name(&self) -> &'static str;

    /// Get available models from this provider.
    fn available_models(&self) -> Vec<&'static str>;

    /// Check if this provider supports the given model.
    fn supports_model(&self, model: &str) -> bool {
        self.available_models().contains(&model)
    }

    /// Send a completion request and return a channel that yields streaming events.
    async fn complete(
        &self,
        request: CompletionRequest,
    ) -> Result<mpsc::Receiver<StreamEvent>, LlmError>;

    /// Perform a health check on the provider.
    /// Default implementation always returns healthy.
    async fn health_check(&self) -> Result<HealthCheckStatus, LlmError> {
        Ok(HealthCheckStatus::Healthy)
    }
}

/// Provider configuration.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProviderConfig {
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    pub region: Option<String>, // For AWS Bedrock
    /// OAuth profile ID to use for this provider.
    #[serde(default)]
    pub oauth_profile_id: Option<String>,
    /// Whether to use OAuth rotation for this provider.
    #[serde(default)]
    pub use_oauth_rotation: bool,
    /// Fallback order of OAuth profiles when rotation is enabled.
    #[serde(default)]
    pub oauth_profile_order: Vec<String>,
}

/// Model alias configuration.
pub type ModelAliases = std::collections::HashMap<String, String>;

/// Usage tracking for a provider.
#[derive(Debug, Clone, Default)]
pub struct ProviderUsage {
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub errors: u64,
}

pub mod anthropic;
pub mod bedrock;
pub mod compat;
pub mod failover;
pub mod gemini;
pub mod health;
pub mod oauth;
pub mod ollama;
pub mod openai;
pub mod router;

// Re-export commonly used types
pub use router::LlmRouter;
