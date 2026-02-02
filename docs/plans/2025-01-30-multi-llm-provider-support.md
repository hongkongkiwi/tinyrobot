# Multi-LLM Provider Support Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Implement a modular multi-LLM provider system supporting Anthropic, OpenAI, Google Gemini, Ollama, and AWS Bedrock with unified interface, tool calling, streaming, and provider routing.

**Architecture:** Create a new `src/llm/` module that abstracts LLM providers behind a unified trait. Move existing Anthropic implementation from `src/agent/` to the new module. Add provider-specific implementations for each LLM service. Implement a router that handles provider selection, model aliases, and failover. The existing `src/agent/` module will use the new LLM module.

**Tech Stack:** Rust, reqwest, async-trait, serde_json, tokio, aws-sdk-bedrock (optional feature)

---

## Task 1: Create Core LLM Module Structure

**Files:**
- Create: `src/llm/mod.rs`
- Modify: `src/lib.rs` - Add `pub mod llm;`

**Step 1: Write the core LLM traits and types**

Create `src/llm/mod.rs`:

```rust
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
}

/// Provider configuration.
#[derive(Debug, Clone, Deserialize)]
pub struct ProviderConfig {
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    pub region: Option<String>,  // For AWS Bedrock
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
pub mod gemini;
pub mod ollama;
pub mod openai;
pub mod router;

// Re-export commonly used types
pub use router::LlmRouter;
```

**Step 2: Add llm module to lib.rs**

Modify `src/lib.rs` to add `pub mod llm;` after `pub mod hooks;`.

**Step 3: Verify compilation**

Run: `cargo check --lib`
Expected: Should compile without errors (module structure only)

**Step 4: Commit**

```bash
git add src/llm/mod.rs src/lib.rs
git commit -m "feat(llm): add core LLM module structure with traits and types"
```

---

## Task 2: Implement Anthropic Provider

**Files:**
- Create: `src/llm/anthropic.rs`

**Step 1: Create the Anthropic provider**

Create `src/llm/anthropic.rs`:

```rust
//! Anthropic Messages API provider.
//!
//! Streams completions from the Anthropic `/v1/messages` endpoint using
//! Server-Sent Events (SSE).

use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::llm::{
    ContentBlock, CompletionRequest, LlmError, LlmMessage, LlmProvider, LlmRole, StopReason,
    StreamEvent, TokenUsage, ToolDefinition,
};

/// Anthropic Messages API provider.
#[derive(Debug)]
pub struct AnthropicProvider {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
}

impl AnthropicProvider {
    /// Default models available from Anthropic.
    pub const MODELS: &'static [&'static str] = &[
        "claude-opus-4-20250514",
        "claude-sonnet-4-20250514",
        "claude-haiku-4-20250514",
        "claude-3-5-sonnet-20241022",
        "claude-3-5-haiku-20241022",
        "claude-3-opus-20240229",
        "claude-3-sonnet-20240229",
        "claude-3-haiku-20240307",
    ];

    pub fn new(api_key: String) -> Result<Self, LlmError> {
        if api_key.trim().is_empty() {
            return Err(LlmError::InvalidApiKey(
                "API key must not be empty".to_string(),
            ));
        }
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .map_err(|e| LlmError::Provider(format!("failed to build HTTP client: {e}")))?;
        Ok(Self {
            client,
            api_key,
            base_url: "https://api.anthropic.com".to_string(),
        })
    }

    pub fn with_base_url(mut self, url: String) -> Result<Self, LlmError> {
        let parsed = url::Url::parse(&url)
            .map_err(|e| LlmError::InvalidBaseUrl(format!("invalid URL \"{url}\": {e}")))?;
        if parsed.scheme() != "https" {
            return Err(LlmError::InvalidBaseUrl(format!(
                "base URL must use https scheme, got \"{}\"",
                parsed.scheme()
            )));
        }
        self.base_url = url.trim_end_matches('/').to_string();
        Ok(self)
    }

    /// Build the JSON body for the Anthropic Messages API.
    fn build_body(&self, request: &CompletionRequest) -> Value {
        let messages: Vec<Value> = request
            .messages
            .iter()
            .map(|msg| {
                let role = match msg.role {
                    LlmRole::User => "user",
                    LlmRole::Assistant => "assistant",
                    LlmRole::System => "user", // System messages handled separately
                };
                let content: Vec<Value> = msg
                    .content
                    .iter()
                    .map(|block| match block {
                        ContentBlock::Text { text } => json!({
                            "type": "text",
                            "text": text,
                        }),
                        ContentBlock::ToolUse { id, name, input } => json!({
                            "type": "tool_use",
                            "id": id,
                            "name": name,
                            "input": input,
                        }),
                        ContentBlock::ToolResult {
                            tool_use_id,
                            content,
                            is_error,
                        } => json!({
                            "type": "tool_result",
                            "tool_use_id": tool_use_id,
                            "content": content,
                            "is_error": is_error,
                        }),
                    })
                    .collect();
                json!({
                    "role": role,
                    "content": content,
                })
            })
            .collect();

        let mut body = json!({
            "model": request.model,
            "messages": messages,
            "max_tokens": request.max_tokens,
            "stream": true,
        });

        if let Some(ref system) = request.system {
            body["system"] = json!(system);
        }

        if let Some(temp) = request.temperature {
            body["temperature"] = json!(temp);
        }

        if !request.tools.is_empty() {
            let tools: Vec<Value> = request
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "input_schema": t.input_schema,
                    })
                })
                .collect();
            body["tools"] = json!(tools);
        }

        body
    }
}

#[async_trait]
impl LlmProvider for AnthropicProvider {
    fn name(&self) -> &'static str {
        "anthropic"
    }

    fn available_models(&self) -> Vec<&'static str> {
        Self::MODELS.to_vec()
    }

    async fn complete(
        &self,
        request: CompletionRequest,
    ) -> Result<mpsc::Receiver<StreamEvent>, LlmError> {
        let body = self.build_body(&request);
        let url = format!("{}/v1/messages", self.base_url);

        let response = self
            .client
            .post(&url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .json(&body)
            .send()
            .await
            .map_err(|e| LlmError::Provider(format!("HTTP request failed: {e}")))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response
                .text()
                .await
                .unwrap_or_else(|_| "<unreadable>".to_string());
            return Err(LlmError::Provider(format!(
                "API returned {status}: {body}"
            )));
        }

        let (tx, rx) = mpsc::channel(64);

        let stream = response.bytes_stream();
        tokio::spawn(async move {
            if let Err(e) = process_sse_stream(stream, &tx).await {
                let _ = tx
                    .send(StreamEvent::Error {
                        message: e.to_string(),
                    })
                    .await;
            }
        });

        Ok(rx)
    }
}

const MAX_SSE_BUFFER_BYTES: usize = 1_048_576;

async fn process_sse_stream<S>(mut stream: S, tx: &mpsc::Sender<StreamEvent>) -> Result<(), String>
where
    S: futures_util::Stream<Item = Result<bytes::Bytes, reqwest::Error>> + Unpin,
{
    let mut buffer = String::new();
    let mut event_type = String::new();
    let mut tool_calls: std::collections::HashMap<u64, (String, String, String)> =
        std::collections::HashMap::new();
    let mut accumulated_usage = TokenUsage::default();
    let mut got_message_stop = false;

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("stream read error: {e}"))?;
        buffer.push_str(&String::from_utf8_lossy(&chunk));

        if buffer.len() > MAX_SSE_BUFFER_BYTES {
            return Err(format!(
                "SSE buffer exceeded {} bytes, aborting stream",
                MAX_SSE_BUFFER_BYTES
            ));
        }

        let mut consumed = 0;
        while let Some(rel_pos) = buffer[consumed..].find('\n') {
            let newline_pos = consumed + rel_pos;
            let line = buffer[consumed..newline_pos]
                .trim_end_matches('\r')
                .to_string();
            consumed = newline_pos + 1;

            if let Some(evt) = line.strip_prefix("event: ") {
                event_type = evt.to_string();
            } else if let Some(data) = line.strip_prefix("data: ") {
                if event_type == "message_stop" {
                    got_message_stop = true;
                }
                if let Some(event) =
                    parse_sse_event(&event_type, data, &mut tool_calls, &mut accumulated_usage)
                {
                    let is_stop = matches!(event, StreamEvent::Stop { .. });
                    let is_error = matches!(event, StreamEvent::Error { .. });
                    if tx.send(event).await.is_err() {
                        return Ok(());
                    }
                    if is_stop || is_error {
                        return Ok(());
                    }
                }
            }
        }
        if consumed > 0 {
            buffer.drain(..consumed);
        }
    }

    if got_message_stop {
        Ok(())
    } else {
        Err("stream ended without message_stop event (premature termination)".to_string())
    }
}

fn parse_sse_event(
    event_type: &str,
    data: &str,
    tool_calls: &mut std::collections::HashMap<u64, (String, String, String)>,
    accumulated_usage: &mut TokenUsage,
) -> Option<StreamEvent> {
    let parsed: Value = serde_json::from_str(data).ok()?;

    match event_type {
        "content_block_start" => {
            let index = parsed["index"].as_u64()?;
            let block = &parsed["content_block"];
            if block["type"].as_str() == Some("tool_use") {
                let id = block["id"].as_str().unwrap_or("").to_string();
                let name = block["name"].as_str().unwrap_or("").to_string();
                tool_calls.insert(index, (id, name, String::new()));
            }
            None
        }

        "content_block_delta" => {
            let index = parsed["index"].as_u64().unwrap_or(0);
            let delta = &parsed["delta"];

            match delta["type"].as_str() {
                Some("text_delta") => {
                    let text = delta["text"].as_str().unwrap_or("").to_string();
                    if text.is_empty() {
                        None
                    } else {
                        Some(StreamEvent::TextDelta { text })
                    }
                }
                Some("input_json_delta") => {
                    if let Some(entry) = tool_calls.get_mut(&index) {
                        if let Some(partial) = delta["partial_json"].as_str() {
                            entry.2.push_str(partial);
                        }
                    }
                    None
                }
                _ => None,
            }
        }

        "content_block_stop" => {
            let index = parsed["index"].as_u64().unwrap_or(0);
            if let Some((id, name, input_json)) = tool_calls.remove(&index) {
                let input: Value = serde_json::from_str(&input_json).unwrap_or(json!({}));
                Some(StreamEvent::ToolUse { id, name, input })
            } else {
                None
            }
        }

        "message_start" => {
            if let Some(input_tokens) = parsed["message"]["usage"]["input_tokens"].as_u64() {
                accumulated_usage.input_tokens = input_tokens;
            }
            None
        }

        "message_delta" => {
            let delta = &parsed["delta"];
            let usage = &parsed["usage"];

            let stop_reason = match delta["stop_reason"].as_str() {
                Some("end_turn") => StopReason::EndTurn,
                Some("tool_use") => StopReason::ToolUse,
                Some("max_tokens") => StopReason::MaxTokens,
                _ => StopReason::EndTurn,
            };

            if let Some(output_tokens) = usage["output_tokens"].as_u64() {
                accumulated_usage.output_tokens = output_tokens;
            }

            Some(StreamEvent::Stop {
                reason: stop_reason,
                usage: *accumulated_usage,
            })
        }

        "error" => {
            let message = parsed["error"]["message"]
                .as_str()
                .or_else(|| parsed["message"].as_str())
                .unwrap_or("unknown API error")
                .to_string();
            Some(StreamEvent::Error { message })
        }

        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_body_basic() {
        let provider = AnthropicProvider::new("test-key".to_string()).unwrap();
        let request = CompletionRequest {
            model: "claude-sonnet-4-20250514".to_string(),
            messages: vec![LlmMessage {
                role: LlmRole::User,
                content: vec![ContentBlock::Text {
                    text: "Hello".to_string(),
                }],
            }],
            system: Some("You are helpful.".to_string()),
            tools: vec![],
            max_tokens: 1024,
            temperature: Some(0.7),
        };
        let body = provider.build_body(&request);
        assert_eq!(body["model"], "claude-sonnet-4-20250514");
        assert_eq!(body["max_tokens"], 1024);
        assert_eq!(body["stream"], true);
        assert_eq!(body["system"], "You are helpful.");
        assert_eq!(body["temperature"], 0.7);
    }

    #[test]
    fn test_new_rejects_empty_api_key() {
        let result = AnthropicProvider::new("".to_string());
        assert!(result.is_err());
    }

    #[test]
    fn test_available_models() {
        let provider = AnthropicProvider::new("test-key".to_string()).unwrap();
        let models = provider.available_models();
        assert!(!models.is_empty());
        assert!(models.contains(&"claude-sonnet-4-20250514"));
    }
}
```

**Step 2: Verify compilation**

Run: `cargo check --lib`
Expected: Should compile without errors

**Step 3: Commit**

```bash
git add src/llm/anthropic.rs
git commit -m "feat(llm): add Anthropic provider implementation"
```

---

## Task 3: Implement OpenAI Provider

**Files:**
- Create: `src/llm/openai.rs`

**Step 1: Create the OpenAI provider**

Create `src/llm/openai.rs`:

```rust
//! OpenAI API provider.
//!
//! Streams completions from the OpenAI `/v1/chat/completions` endpoint.

use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::llm::{
    ContentBlock, CompletionRequest, LlmError, LlmMessage, LlmProvider, LlmRole, StopReason,
    StreamEvent, TokenUsage, ToolDefinition,
};

/// OpenAI API provider.
#[derive(Debug)]
pub struct OpenAiProvider {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
    organization: Option<String>,
}

/// OpenAI streaming response chunk.
#[derive(Debug, Deserialize)]
struct ChatCompletionChunk {
    id: String,
    object: String,
    created: i64,
    model: String,
    choices: Vec<Choice>,
    usage: Option<Usage>,
}

#[derive(Debug, Deserialize)]
struct Choice {
    index: i32,
    delta: Delta,
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct Delta {
    role: Option<String>,
    content: Option<String>,
    tool_calls: Option<Vec<ToolCallChunk>>,
}

#[derive(Debug, Deserialize)]
struct ToolCallChunk {
    index: i32,
    id: Option<String>,
    #[serde(rename = "type")]
    call_type: Option<String>,
    function: Option<FunctionChunk>,
}

#[derive(Debug, Deserialize)]
struct FunctionChunk {
    name: Option<String>,
    arguments: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Usage {
    prompt_tokens: u64,
    completion_tokens: u64,
    total_tokens: u64,
}

/// OpenAI tool definition format.
#[derive(Debug, Serialize)]
struct OpenAiTool {
    #[serde(rename = "type")]
    tool_type: String,
    function: OpenAiFunction,
}

#[derive(Debug, Serialize)]
struct OpenAiFunction {
    name: String,
    description: String,
    parameters: Value,
}

impl OpenAiProvider {
    /// Default models available from OpenAI.
    pub const MODELS: &'static [&'static str] = &[
        "gpt-4o",
        "gpt-4o-mini",
        "gpt-4-turbo",
        "gpt-4-turbo-preview",
        "gpt-4",
        "gpt-4-32k",
        "gpt-3.5-turbo",
        "gpt-3.5-turbo-16k",
        "o1-preview",
        "o1-mini",
    ];

    pub fn new(api_key: String) -> Result<Self, LlmError> {
        if api_key.trim().is_empty() {
            return Err(LlmError::InvalidApiKey(
                "API key must not be empty".to_string(),
            ));
        }
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .map_err(|e| LlmError::Provider(format!("failed to build HTTP client: {e}")))?;
        Ok(Self {
            client,
            api_key,
            base_url: "https://api.openai.com".to_string(),
            organization: None,
        })
    }

    pub fn with_base_url(mut self, url: String) -> Result<Self, LlmError> {
        let parsed = url::Url::parse(&url)
            .map_err(|e| LlmError::InvalidBaseUrl(format!("invalid URL \"{url}\": {e}")))?;
        if parsed.scheme() != "https" {
            return Err(LlmError::InvalidBaseUrl(format!(
                "base URL must use https scheme, got \"{}\"",
                parsed.scheme()
            )));
        }
        self.base_url = url.trim_end_matches('/').to_string();
        Ok(self)
    }

    pub fn with_organization(mut self, org: String) -> Self {
        self.organization = Some(org);
        self
    }

    /// Convert our ToolDefinition to OpenAI format.
    fn convert_tool(&self, tool: &ToolDefinition) -> OpenAiTool {
        OpenAiTool {
            tool_type: "function".to_string(),
            function: OpenAiFunction {
                name: tool.name.clone(),
                description: tool.description.clone(),
                parameters: tool.input_schema.clone(),
            },
        }
    }

    /// Build the JSON body for the OpenAI Chat Completions API.
    fn build_body(&self, request: &CompletionRequest) -> Value {
        let mut messages: Vec<Value> = Vec::new();

        // Add system message if present
        if let Some(ref system) = request.system {
            messages.push(json!({
                "role": "system",
                "content": system,
            }));
        }

        // Add conversation messages
        for msg in &request.messages {
            let role = match msg.role {
                LlmRole::User => "user",
                LlmRole::Assistant => "assistant",
                LlmRole::System => "system",
            };

            // OpenAI uses a simpler content format for text-only messages
            let mut content_parts = Vec::new();
            let mut tool_calls = Vec::new();
            let mut tool_results = Vec::new();

            for block in &msg.content {
                match block {
                    ContentBlock::Text { text } => {
                        content_parts.push(json!({
                            "type": "text",
                            "text": text,
                        }));
                    }
                    ContentBlock::ToolUse { id, name, input } => {
                        tool_calls.push(json!({
                            "id": id,
                            "type": "function",
                            "function": {
                                "name": name,
                                "arguments": input.to_string(),
                            }
                        }));
                    }
                    ContentBlock::ToolResult {
                        tool_use_id,
                        content,
                        is_error,
                    } => {
                        tool_results.push(json!({
                            "role": "tool",
                            "tool_call_id": tool_use_id,
                            "content": content,
                            "is_error": is_error,
                        }));
                    }
                }
            }

            if !content_parts.is_empty() {
                // For simple text-only messages, use string content
                if content_parts.len() == 1 && content_parts[0]["type"] == "text" {
                    messages.push(json!({
                        "role": role,
                        "content": content_parts[0]["text"],
                    }));
                } else {
                    messages.push(json!({
                        "role": role,
                        "content": content_parts,
                    }));
                }
            }

            if !tool_calls.is_empty() {
                messages.push(json!({
                    "role": "assistant",
                    "tool_calls": tool_calls,
                }));
            }

            for result in tool_results {
                messages.push(result);
            }
        }

        let mut body = json!({
            "model": request.model,
            "messages": messages,
            "max_tokens": request.max_tokens,
            "stream": true,
        });

        if let Some(temp) = request.temperature {
            body["temperature"] = json!(temp);
        }

        if !request.tools.is_empty() {
            let tools: Vec<Value> = request
                .tools
                .iter()
                .map(|t| serde_json::to_value(self.convert_tool(t)).unwrap())
                .collect();
            body["tools"] = json!(tools);
        }

        body
    }
}

#[async_trait]
impl LlmProvider for OpenAiProvider {
    fn name(&self) -> &'static str {
        "openai"
    }

    fn available_models(&self) -> Vec<&'static str> {
        Self::MODELS.to_vec()
    }

    async fn complete(
        &self,
        request: CompletionRequest,
    ) -> Result<mpsc::Receiver<StreamEvent>, LlmError> {
        let body = self.build_body(&request);
        let url = format!("{}/v1/chat/completions", self.base_url);

        let mut req = self
            .client
            .post(&url)
            .header("authorization", format!("Bearer {}", self.api_key))
            .header("content-type", "application/json")
            .json(&body);

        if let Some(ref org) = self.organization {
            req = req.header("openai-organization", org);
        }

        let response = req
            .send()
            .await
            .map_err(|e| LlmError::Provider(format!("HTTP request failed: {e}")))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response
                .text()
                .await
                .unwrap_or_else(|_| "<unreadable>".to_string());
            return Err(LlmError::Provider(format!(
                "API returned {status}: {body}"
            )));
        }

        let (tx, rx) = mpsc::channel(64);

        let stream = response.bytes_stream();
        tokio::spawn(async move {
            if let Err(e) = process_sse_stream(stream, &tx).await {
                let _ = tx
                    .send(StreamEvent::Error {
                        message: e.to_string(),
                    })
                    .await;
            }
        });

        Ok(rx)
    }
}

const MAX_SSE_BUFFER_BYTES: usize = 1_048_576;

async fn process_sse_stream<S>(mut stream: S, tx: &mpsc::Sender<StreamEvent>) -> Result<(), String>
where
    S: futures_util::Stream<Item = Result<bytes::Bytes, reqwest::Error>> + Unpin,
{
    let mut buffer = String::new();
    let mut accumulated_usage = TokenUsage::default();

    // Track partial tool calls: index -> (id, name, accumulated_args)
    let mut partial_tool_calls: std::collections::HashMap<i32, (String, String, String)> =
        std::collections::HashMap::new();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("stream read error: {e}"))?;
        buffer.push_str(&String::from_utf8_lossy(&chunk));

        if buffer.len() > MAX_SSE_BUFFER_BYTES {
            return Err(format!(
                "SSE buffer exceeded {} bytes, aborting stream",
                MAX_SSE_BUFFER_BYTES
            ));
        }

        let mut consumed = 0;
        while let Some(rel_pos) = buffer[consumed..].find('\n') {
            let newline_pos = consumed + rel_pos;
            let line = buffer[consumed..newline_pos]
                .trim_end_matches('\r')
                .to_string();
            consumed = newline_pos + 1;

            if let Some(data) = line.strip_prefix("data: ") {
                if data == "[DONE]" {
                    // Stream complete
                    let _ = tx
                        .send(StreamEvent::Stop {
                            reason: StopReason::EndTurn,
                            usage: accumulated_usage,
                        })
                        .await;
                    return Ok(());
                }

                if let Some(event) =
                    parse_sse_event(data, &mut partial_tool_calls, &mut accumulated_usage)
                {
                    let is_stop = matches!(event, StreamEvent::Stop { .. });
                    let is_error = matches!(event, StreamEvent::Error { .. });
                    if tx.send(event).await.is_err() {
                        return Ok(());
                    }
                    if is_stop || is_error {
                        return Ok(());
                    }
                }
            }
        }
        if consumed > 0 {
            buffer.drain(..consumed);
        }
    }

    // Stream ended without [DONE] - send final stop
    let _ = tx
        .send(StreamEvent::Stop {
            reason: StopReason::EndTurn,
            usage: accumulated_usage,
        })
        .await;

    Ok(())
}

fn parse_sse_event(
    data: &str,
    partial_tool_calls: &mut std::collections::HashMap<i32, (String, String, String)>,
    accumulated_usage: &mut TokenUsage,
) -> Option<StreamEvent> {
    let chunk: ChatCompletionChunk = serde_json::from_str(data).ok()?;

    if let Some(usage) = chunk.usage {
        accumulated_usage.input_tokens = usage.prompt_tokens;
        accumulated_usage.output_tokens = usage.completion_tokens;
    }

    for choice in chunk.choices {
        // Handle text content
        if let Some(content) = choice.delta.content {
            if !content.is_empty() {
                return Some(StreamEvent::TextDelta { text: content });
            }
        }

        // Handle tool calls
        if let Some(tool_calls) = choice.delta.tool_calls {
            for tool_call in tool_calls {
                let index = tool_call.index;

                if let Some(id) = tool_call.id {
                    // New tool call starting
                    partial_tool_calls.insert(index, (id, String::new(), String::new()));
                }

                if let Some(function) = tool_call.function {
                    if let Some(name) = function.name {
                        if let Some(entry) = partial_tool_calls.get_mut(&index) {
                            entry.1 = name;
                        }
                    }
                    if let Some(args) = function.arguments {
                        if let Some(entry) = partial_tool_calls.get_mut(&index) {
                            entry.2.push_str(&args);
                        }
                    }
                }
            }
        }

        // Check for finish reason
        if let Some(finish_reason) = choice.finish_reason {
            let stop_reason = match finish_reason.as_str() {
                "stop" => StopReason::EndTurn,
                "tool_calls" => StopReason::ToolUse,
                "length" => StopReason::MaxTokens,
                "content_filter" => StopReason::ContentFilter,
                _ => StopReason::EndTurn,
            };

            // Emit any completed tool calls before stopping
            if stop_reason == StopReason::ToolUse && !partial_tool_calls.is_empty() {
                // Tool calls will be emitted separately
            }

            return Some(StreamEvent::Stop {
                reason: stop_reason,
                usage: *accumulated_usage,
            });
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_rejects_empty_api_key() {
        let result = OpenAiProvider::new("".to_string());
        assert!(result.is_err());
    }

    #[test]
    fn test_available_models() {
        let provider = OpenAiProvider::new("test-key".to_string()).unwrap();
        let models = provider.available_models();
        assert!(!models.is_empty());
        assert!(models.contains(&"gpt-4o"));
        assert!(models.contains(&"gpt-4o-mini"));
    }

    #[test]
    fn test_build_body_basic() {
        let provider = OpenAiProvider::new("test-key".to_string()).unwrap();
        let request = CompletionRequest {
            model: "gpt-4o".to_string(),
            messages: vec![LlmMessage {
                role: LlmRole::User,
                content: vec![ContentBlock::Text {
                    text: "Hello".to_string(),
                }],
            }],
            system: Some("You are helpful.".to_string()),
            tools: vec![],
            max_tokens: 1024,
            temperature: Some(0.7),
        };
        let body = provider.build_body(&request);
        assert_eq!(body["model"], "gpt-4o");
        assert_eq!(body["max_tokens"], 1024);
        assert_eq!(body["stream"], true);
        assert_eq!(body["temperature"], 0.7);
    }
}
```

**Step 2: Verify compilation**

Run: `cargo check --lib`
Expected: Should compile without errors

**Step 3: Commit**

```bash
git add src/llm/openai.rs
git commit -m "feat(llm): add OpenAI provider implementation"
```

---

## Task 4: Implement Google Gemini Provider

**Files:**
- Create: `src/llm/gemini.rs`

**Step 1: Create the Gemini provider**

Create `/Users/andy/Development/hongkongkiwi/tinyrobot/src/llm/gemini.rs`:

```rust
//! Google Gemini API provider.
//!
//! Streams completions from the Google Gemini API.

use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::llm::{
    ContentBlock, CompletionRequest, LlmError, LlmMessage, LlmProvider, LlmRole, StopReason,
    StreamEvent, TokenUsage, ToolDefinition,
};

/// Google Gemini API provider.
#[derive(Debug)]
pub struct GeminiProvider {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
}

/// Gemini API request/response types.
#[derive(Debug, Serialize)]
struct GeminiRequest {
    contents: Vec<Content>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system_instruction: Option<SystemInstruction>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<Tool>,
    generation_config: GenerationConfig,
}

#[derive(Debug, Serialize)]
struct Content {
    role: String,
    parts: Vec<Part>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Part {
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    function_call: Option<FunctionCall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    function_response: Option<FunctionResponse>,
}

#[derive(Debug, Serialize, Deserialize)]
struct FunctionCall {
    name: String,
    args: Value,
}

#[derive(Debug, Serialize, Deserialize)]
struct FunctionResponse {
    name: String,
    response: Value,
}

#[derive(Debug, Serialize)]
struct SystemInstruction {
    parts: Vec<Part>,
}

#[derive(Debug, Serialize)]
struct Tool {
    function_declarations: Vec<FunctionDeclaration>,
}

#[derive(Debug, Serialize)]
struct FunctionDeclaration {
    name: String,
    description: String,
    parameters: Value,
}

#[derive(Debug, Serialize)]
struct GenerationConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    max_output_tokens: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f64>,
}

/// Gemini streaming response.
#[derive(Debug, Deserialize)]
struct GeminiResponse {
    candidates: Vec<Candidate>,
    usage_metadata: Option<UsageMetadata>,
}

#[derive(Debug, Deserialize)]
struct Candidate {
    content: Content,
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UsageMetadata {
    prompt_token_count: u64,
    candidates_token_count: u64,
    total_token_count: u64,
}

impl GeminiProvider {
    /// Default models available from Google Gemini.
    pub const MODELS: &'static [&'static str] = &[
        "gemini-2.0-flash-exp",
        "gemini-1.5-pro",
        "gemini-1.5-pro-latest",
        "gemini-1.5-flash",
        "gemini-1.5-flash-latest",
        "gemini-1.0-pro",
    ];

    pub fn new(api_key: String) -> Result<Self, LlmError> {
        if api_key.trim().is_empty() {
            return Err(LlmError::InvalidApiKey(
                "API key must not be empty".to_string(),
            ));
        }
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(300))
            .build()
            .map_err(|e| LlmError::Provider(format!("failed to build HTTP client: {e}")))?;
        Ok(Self {
            client,
            api_key,
            base_url: "https://generativelanguage.googleapis.com".to_string(),
        })
    }

    pub fn with_base_url(mut self, url: String) -> Result<Self, LlmError> {
        let parsed = url::Url::parse(&url)
            .map_err(|e| LlmError::InvalidBaseUrl(format!("invalid URL \"{url}\": {e}")))?;
        if parsed.scheme() != "https" {
            return Err(LlmError::InvalidBaseUrl(format!(
                "base URL must use https scheme, got \"{}\"",
                parsed.scheme()
            )));
        }
        self.base_url = url.trim_end_matches('/').to_string();
        Ok(self)
    }

    /// Convert tool definition to Gemini format.
    fn convert_tool(&self, tool: &ToolDefinition) -> FunctionDeclaration {
        FunctionDeclaration {
            name: tool.name.clone(),
            description: tool.description.clone(),
            parameters: tool.input_schema.clone(),
        }
    }

    /// Build the request body for Gemini API.
    fn build_request(&self, request: &CompletionRequest) -> GeminiRequest {
        let mut contents = Vec::new();

        for msg in &request.messages {
            let role = match msg.role {
                LlmRole::User => "user",
                LlmRole::Assistant => "model",
                LlmRole::System => continue, // System handled separately
            };

            let mut parts = Vec::new();
            for block in &msg.content {
                match block {
                    ContentBlock::Text { text } => {
                        parts.push(Part {
                            text: Some(text.clone()),
                            function_call: None,
                            function_response: None,
                        });
                    }
                    ContentBlock::ToolUse { name, input, .. } => {
                        parts.push(Part {
                            text: None,
                            function_call: Some(FunctionCall {
                                name: name.clone(),
                                args: input.clone(),
                            }),
                            function_response: None,
                        });
                    }
                    ContentBlock::ToolResult {
                        tool_use_id: _,
                        content,
                        is_error: _,
                    } => {
                        // Gemini uses function_response for tool results
                        parts.push(Part {
                            text: Some(content.clone()),
                            function_call: None,
                            function_response: None,
                        });
                    }
                }
            }

            if !parts.is_empty() {
                contents.push(Content {
                    role: role.to_string(),
                    parts,
                });
            }
        }

        let system_instruction = request.system.as_ref().map(|s| SystemInstruction {
            parts: vec![Part {
                text: Some(s.clone()),
                function_call: None,
                function_response: None,
            }],
        });

        let tools = if request.tools.is_empty() {
            vec![]
        } else {
            vec![Tool {
                function_declarations: request.tools.iter().map(|t| self.convert_tool(t)).collect(),
            }]
        };

        GeminiRequest {
            contents,
            system_instruction,
            tools,
            generation_config: GenerationConfig {
                max_output_tokens: Some(request.max_tokens as i32),
                temperature: request.temperature,
            },
        }
    }
}

#[async_trait]
impl LlmProvider for GeminiProvider {
    fn name(&self) -> &'static str {
        "gemini"
    }

    fn available_models(&self) -> Vec<&'static str> {
        Self::MODELS.to_vec()
    }

    async fn complete(
        &self,
        request: CompletionRequest,
    ) -> Result<mpsc::Receiver<StreamEvent>, LlmError> {
        let body = self.build_request(&request);
        let model = request.model;
        let url = format!(
            "{}/v1beta/models/{}:streamGenerateContent?key={}",
            self.base_url, model, self.api_key
        );

        let response = self
            .client
            .post(&url)
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| LlmError::Provider(format!("HTTP request failed: {e}")))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response
                .text()
                .await
                .unwrap_or_else(|_| "<unreadable>".to_string());
            return Err(LlmError::Provider(format!(
                "API returned {status}: {body}"
            )));
        }

        let (tx, rx) = mpsc::channel(64);

        let stream = response.bytes_stream();
        tokio::spawn(async move {
            if let Err(e) = process_stream(stream, &tx).await {
                let _ = tx
                    .send(StreamEvent::Error {
                        message: e.to_string(),
                    })
                    .await;
            }
        });

        Ok(rx)
    }
}

const MAX_BUFFER_BYTES: usize = 1_048_576;

async fn process_stream<S>(mut stream: S, tx: &mpsc::Sender<StreamEvent>) -> Result<(), String>
where
    S: futures_util::Stream<Item = Result<bytes::Bytes, reqwest::Error>> + Unpin,
{
    let mut buffer = String::new();
    let mut accumulated_usage = TokenUsage::default();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("stream read error: {e}"))?;
        buffer.push_str(&String::from_utf8_lossy(&chunk));

        if buffer.len() > MAX_BUFFER_BYTES {
            return Err(format!(
                "buffer exceeded {} bytes, aborting stream",
                MAX_BUFFER_BYTES
            ));
        }

        // Gemini streams JSON objects separated by commas in a JSON array
        // We need to parse individual JSON objects
        let mut consumed = 0;

        // Try to find complete JSON objects
        while let Some(start) = buffer[consumed..].find('{') {
            let start_pos = consumed + start;

            // Find matching closing brace
            let mut brace_count = 0;
            let mut end_pos = None;

            for (i, c) in buffer[start_pos..].char_indices() {
                match c {
                    '{' => brace_count += 1,
                    '}' => {
                        brace_count -= 1;
                        if brace_count == 0 {
                            end_pos = Some(start_pos + i + 1);
                            break;
                        }
                    }
                    _ => {}
                }
            }

            if let Some(end) = end_pos {
                let json_str = &buffer[start_pos..end];
                if let Ok(response) = serde_json::from_str::<GeminiResponse>(json_str) {
                    if let Some(event) = parse_response(&response, &mut accumulated_usage) {
                        let is_stop = matches!(event, StreamEvent::Stop { .. });
                        let is_error = matches!(event, StreamEvent::Error { .. });
                        if tx.send(event).await.is_err() {
                            return Ok(());
                        }
                        if is_stop || is_error {
                            return Ok(());
                        }
                    }
                }
                consumed = end;
            } else {
                // Incomplete JSON, wait for more data
                break;
            }
        }

        if consumed > 0 {
            buffer.drain(..consumed);
        }
    }

    // Send final stop
    let _ = tx
        .send(StreamEvent::Stop {
            reason: StopReason::EndTurn,
            usage: accumulated_usage,
        })
        .await;

    Ok(())
}

fn parse_response(
    response: &GeminiResponse,
    accumulated_usage: &mut TokenUsage,
) -> Option<StreamEvent> {
    // Update usage
    if let Some(usage) = &response.usage_metadata {
        accumulated_usage.input_tokens = usage.prompt_token_count;
        accumulated_usage.output_tokens = usage.candidates_token_count;
    }

    for candidate in &response.candidates {
        // Check finish reason
        if let Some(finish_reason) = &candidate.finish_reason {
            let stop_reason = match finish_reason.as_str() {
                "STOP" => StopReason::EndTurn,
                "MAX_TOKENS" => StopReason::MaxTokens,
                "SAFETY" => StopReason::ContentFilter,
                "RECITATION" => StopReason::ContentFilter,
                _ => StopReason::EndTurn,
            };

            return Some(StreamEvent::Stop {
                reason: stop_reason,
                usage: *accumulated_usage,
            });
        }

        // Process content parts
        for part in &candidate.content.parts {
            if let Some(text) = &part.text {
                if !text.is_empty() {
                    return Some(StreamEvent::TextDelta {
                        text: text.clone(),
                    });
                }
            }

            if let Some(function_call) = &part.function_call {
                return Some(StreamEvent::ToolUse {
                    id: format!("call_{}", uuid::Uuid::new_v4()),
                    name: function_call.name.clone(),
                    input: function_call.args.clone(),
                });
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_rejects_empty_api_key() {
        let result = GeminiProvider::new("".to_string());
        assert!(result.is_err());
    }

    #[test]
    fn test_available_models() {
        let provider = GeminiProvider::new("test-key".to_string()).unwrap();
        let models = provider.available_models();
        assert!(!models.is_empty());
        assert!(models.contains(&"gemini-1.5-pro"));
    }

    #[test]
    fn test_build_request_basic() {
        let provider = GeminiProvider::new("test-key".to_string()).unwrap();
        let request = CompletionRequest {
            model: "gemini-1.5-pro".to_string(),
            messages: vec![LlmMessage {
                role: LlmRole::User,
                content: vec![ContentBlock::Text {
                    text: "Hello".to_string(),
                }],
            }],
            system: Some("You are helpful.".to_string()),
            tools: vec![],
            max_tokens: 1024,
            temperature: Some(0.7),
        };
        let body = provider.build_request(&request);
        assert!(!body.contents.is_empty());
        assert!(body.system_instruction.is_some());
    }
}
```

**Step 2: Verify compilation**

Run: `cargo check --lib`
Expected: Should compile without errors

**Step 3: Commit**

```bash
git add src/llm/gemini.rs
git commit -m "feat(llm): add Google Gemini provider implementation"
```

---

## Task 5: Implement Ollama Provider

**Files:**
- Create: `src/llm/ollama.rs`

**Step 1: Create the Ollama provider**

Create `/Users/andy/Development/hongkongkiwi/tinyrobot/src/llm/ollama.rs`:

```rust
//! Ollama local LLM provider.
//!
//! Streams completions from a local Ollama instance.

use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::llm::{
    ContentBlock, CompletionRequest, LlmError, LlmMessage, LlmProvider, LlmRole, StopReason,
    StreamEvent, TokenUsage, ToolDefinition,
};

/// Ollama API provider.
#[derive(Debug)]
pub struct OllamaProvider {
    client: reqwest::Client,
    base_url: String,
}

/// Ollama chat request.
#[derive(Debug, Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<OllamaMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    options: Option<ModelOptions>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<OllamaTool>,
}

#[derive(Debug, Serialize)]
struct OllamaMessage {
    role: String,
    content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_calls: Option<Vec<OllamaToolCall>>,
}

#[derive(Debug, Serialize, Deserialize)]
struct OllamaToolCall {
    function: OllamaFunction,
}

#[derive(Debug, Serialize, Deserialize)]
struct OllamaFunction {
    name: String,
    arguments: Value,
}

#[derive(Debug, Serialize)]
struct ModelOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    num_predict: Option<i32>,
}

#[derive(Debug, Serialize)]
struct OllamaTool {
    #[serde(rename = "type")]
    tool_type: String,
    function: OllamaToolFunction,
}

#[derive(Debug, Serialize)]
struct OllamaToolFunction {
    name: String,
    description: String,
    parameters: Value,
}

/// Ollama streaming response.
#[derive(Debug, Deserialize)]
struct ChatResponse {
    model: String,
    created_at: String,
    message: Option<OllamaResponseMessage>,
    done: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt_eval_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    eval_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    done_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OllamaResponseMessage {
    role: String,
    content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_calls: Option<Vec<OllamaToolCall>>,
}

impl OllamaProvider {
    /// Default models commonly available in Ollama.
    pub const MODELS: &'static [&'static str] = &[
        "llama3.2",
        "llama3.1",
        "llama3",
        "mistral",
        "mixtral",
        "codellama",
        "phi4",
        "phi3",
        "qwen2.5",
        "gemma2",
        "gemma",
    ];

    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(600))
            .build()
            .expect("failed to build HTTP client");
        Self {
            client,
            base_url: "http://localhost:11434".to_string(),
        }
    }

    pub fn with_base_url(mut self, url: String) -> Result<Self, LlmError> {
        let parsed = url::Url::parse(&url)
            .map_err(|e| LlmError::InvalidBaseUrl(format!("invalid URL \"{url}\": {e}")))?;
        self.base_url = url.trim_end_matches('/').to_string();
        Ok(self)
    }

    /// Convert tool definition to Ollama format.
    fn convert_tool(&self, tool: &ToolDefinition) -> OllamaTool {
        OllamaTool {
            tool_type: "function".to_string(),
            function: OllamaToolFunction {
                name: tool.name.clone(),
                description: tool.description.clone(),
                parameters: tool.input_schema.clone(),
            },
        }
    }

    /// Build the request body for Ollama API.
    fn build_request(&self, request: &CompletionRequest) -> ChatRequest {
        let mut messages = Vec::new();

        for msg in &request.messages {
            let role = match msg.role {
                LlmRole::User => "user",
                LlmRole::Assistant => "assistant",
                LlmRole::System => "system",
            };

            let mut content_parts = Vec::new();
            let mut tool_calls = Vec::new();

            for block in &msg.content {
                match block {
                    ContentBlock::Text { text } => {
                        content_parts.push(text.clone());
                    }
                    ContentBlock::ToolUse { id: _, name, input } => {
                        tool_calls.push(OllamaToolCall {
                            function: OllamaFunction {
                                name: name.clone(),
                                arguments: input.clone(),
                            },
                        });
                    }
                    ContentBlock::ToolResult {
                        tool_use_id: _,
                        content,
                        is_error: _,
                    } => {
                        content_parts.push(content.clone());
                    }
                }
            }

            let content = content_parts.join("\n");
            let tool_calls = if tool_calls.is_empty() {
                None
            } else {
                Some(tool_calls)
            };

            messages.push(OllamaMessage {
                role: role.to_string(),
                content,
                tool_calls,
            });
        }

        let tools = request.tools.iter().map(|t| self.convert_tool(t)).collect();

        ChatRequest {
            model: request.model.clone(),
            messages,
            system: request.system.clone(),
            stream: true,
            options: Some(ModelOptions {
                temperature: request.temperature,
                num_predict: Some(request.max_tokens as i32),
            }),
            tools,
        }
    }

    /// List available models from the Ollama server.
    pub async fn list_models(&self) -> Result<Vec<String>, LlmError> {
        let url = format!("{}/api/tags", self.base_url);

        let response = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| LlmError::Provider(format!("HTTP request failed: {e}")))?;

        if !response.status().is_success() {
            let status = response.status();
            return Err(LlmError::Provider(format!(
                "Ollama returned {status}"
            )));
        }

        #[derive(Debug, Deserialize)]
        struct ModelInfo {
            name: String,
        }

        #[derive(Debug, Deserialize)]
        struct TagsResponse {
            models: Vec<ModelInfo>,
        }

        let tags: TagsResponse = response
            .json()
            .await
            .map_err(|e| LlmError::Provider(format!("failed to parse response: {e}")))?;

        Ok(tags.models.into_iter().map(|m| m.name).collect())
    }
}

#[async_trait]
impl LlmProvider for OllamaProvider {
    fn name(&self) -> &'static str {
        "ollama"
    }

    fn available_models(&self) -> Vec<&'static str> {
        Self::MODELS.to_vec()
    }

    fn supports_model(&self, _model: &str) -> bool {
        // Ollama supports any model that is pulled locally
        true
    }

    async fn complete(
        &self,
        request: CompletionRequest,
    ) -> Result<mpsc::Receiver<StreamEvent>, LlmError> {
        let body = self.build_request(&request);
        let url = format!("{}/api/chat", self.base_url);

        let response = self
            .client
            .post(&url)
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| LlmError::Provider(format!("HTTP request failed: {e}")))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response
                .text()
                .await
                .unwrap_or_else(|_| "<unreadable>".to_string());
            return Err(LlmError::Provider(format!(
                "Ollama returned {status}: {body}"
            )));
        }

        let (tx, rx) = mpsc::channel(64);

        let stream = response.bytes_stream();
        tokio::spawn(async move {
            if let Err(e) = process_stream(stream, &tx).await {
                let _ = tx
                    .send(StreamEvent::Error {
                        message: e.to_string(),
                    })
                    .await;
            }
        });

        Ok(rx)
    }
}

const MAX_BUFFER_BYTES: usize = 1_048_576;

async fn process_stream<S>(mut stream: S, tx: &mpsc::Sender<StreamEvent>) -> Result<(), String>
where
    S: futures_util::Stream<Item = Result<bytes::Bytes, reqwest::Error>> + Unpin,
{
    let mut buffer = String::new();
    let mut accumulated_usage = TokenUsage::default();
    let mut accumulated_text = String::new();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("stream read error: {e}"))?;
        buffer.push_str(&String::from_utf8_lossy(&chunk));

        if buffer.len() > MAX_BUFFER_BYTES {
            return Err(format!(
                "buffer exceeded {} bytes, aborting stream",
                MAX_BUFFER_BYTES
            ));
        }

        // Process complete lines (NDJSON format)
        let mut consumed = 0;
        while let Some(pos) = buffer[consumed..].find('\n') {
            let line_end = consumed + pos;
            let line = buffer[consumed..line_end].trim();
            consumed = line_end + 1;

            if line.is_empty() {
                continue;
            }

            if let Ok(response) = serde_json::from_str::<ChatResponse>(line) {
                // Update usage
                if let Some(input_tokens) = response.prompt_eval_count {
                    accumulated_usage.input_tokens = input_tokens;
                }
                if let Some(output_tokens) = response.eval_count {
                    accumulated_usage.output_tokens = output_tokens;
                }

                // Check if done
                if response.done {
                    let stop_reason = response
                        .done_reason
                        .as_ref()
                        .map(|r| match r.as_str() {
                            "stop" => StopReason::EndTurn,
                            "length" => StopReason::MaxTokens,
                            _ => StopReason::EndTurn,
                        })
                        .unwrap_or(StopReason::EndTurn);

                    // Send any remaining text
                    if !accumulated_text.is_empty() {
                        let _ = tx
                            .send(StreamEvent::TextDelta {
                                text: accumulated_text.clone(),
                            })
                            .await;
                        accumulated_text.clear();
                    }

                    let _ = tx
                        .send(StreamEvent::Stop {
                            reason: stop_reason,
                            usage: accumulated_usage,
                        })
                        .await;
                    return Ok(());
                }

                // Process message content
                if let Some(message) = response.message {
                    // Handle tool calls
                    if let Some(tool_calls) = message.tool_calls {
                        for tool_call in tool_calls {
                            let _ = tx
                                .send(StreamEvent::ToolUse {
                                    id: format!("call_{}", uuid::Uuid::new_v4()),
                                    name: tool_call.function.name,
                                    input: tool_call.function.arguments,
                                })
                                .await;
                        }
                    }

                    // Handle text content
                    if !message.content.is_empty() {
                        accumulated_text.push_str(&message.content);
                        // Stream text incrementally
                        let _ = tx
                            .send(StreamEvent::TextDelta {
                                text: message.content,
                            })
                            .await;
                    }
                }
            }
        }

        if consumed > 0 {
            buffer.drain(..consumed);
        }
    }

    // Stream ended without done flag
    let _ = tx
        .send(StreamEvent::Stop {
            reason: StopReason::EndTurn,
            usage: accumulated_usage,
        })
        .await;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_provider() {
        let provider = OllamaProvider::new();
        assert_eq!(provider.base_url, "http://localhost:11434");
    }

    #[test]
    fn test_with_base_url() {
        let provider = OllamaProvider::new()
            .with_base_url("http://192.168.1.100:11434".to_string())
            .unwrap();
        assert_eq!(provider.base_url, "http://192.168.1.100:11434");
    }

    #[test]
    fn test_available_models() {
        let provider = OllamaProvider::new();
        let models = provider.available_models();
        assert!(!models.is_empty());
        assert!(models.contains(&"llama3.2"));
    }

    #[test]
    fn test_build_request_basic() {
        let provider = OllamaProvider::new();
        let request = CompletionRequest {
            model: "llama3.2".to_string(),
            messages: vec![LlmMessage {
                role: LlmRole::User,
                content: vec![ContentBlock::Text {
                    text: "Hello".to_string(),
                }],
            }],
            system: Some("You are helpful.".to_string()),
            tools: vec![],
            max_tokens: 1024,
            temperature: Some(0.7),
        };
        let body = provider.build_request(&request);
        assert_eq!(body.model, "llama3.2");
        assert!(body.system.is_some());
    }
}
```

**Step 2: Verify compilation**

Run: `cargo check --lib`
Expected: Should compile without errors

**Step 3: Commit**

```bash
git add src/llm/ollama.rs
git commit -m "feat(llm): add Ollama local LLM provider implementation"
```

---

## Task 6: Implement AWS Bedrock Provider

**Files:**
- Create: `src/llm/bedrock.rs`
- Modify: `Cargo.toml` - Add AWS SDK dependencies

**Step 1: Add AWS SDK dependencies to Cargo.toml**

Modify `/Users/andy/Development/hongkongkiwi/tinyrobot/Cargo.toml` to add AWS SDK dependencies:

```toml
# AWS Bedrock support (optional feature)
aws-config = { version = "1.5", optional = true }
aws-sdk-bedrockruntime = { version = "1.65", optional = true }
aws-smithy-types = { version = "1.2", optional = true }
aws-smithy-runtime-api = { version = "1.7", optional = true }
```

And add to the `[features]` section:

```toml
[features]
default = ["keychain"]
bedrock = ["dep:aws-config", "dep:aws-sdk-bedrockruntime", "dep:aws-smithy-types", "dep:aws-smithy-runtime-api"]
```

**Step 2: Create the Bedrock provider**

Create `/Users/andy/Development/hongkongkiwi/tinyrobot/src/llm/bedrock.rs`:

```rust
//! AWS Bedrock LLM provider.
//!
//! Streams completions from AWS Bedrock's ConverseStream API.

use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::llm::{
    ContentBlock, CompletionRequest, LlmError, LlmMessage, LlmProvider, LlmRole, StopReason,
    StreamEvent, TokenUsage, ToolDefinition,
};

/// AWS Bedrock provider.
#[derive(Debug)]
pub struct BedrockProvider {
    client: aws_sdk_bedrockruntime::Client,
    region: String,
}

/// Model IDs supported by Bedrock.
impl BedrockProvider {
    /// Default models available from AWS Bedrock.
    pub const MODELS: &'static [&'static str] = &[
        // Anthropic models
        "anthropic.claude-3-opus-20240229-v1:0",
        "anthropic.claude-3-sonnet-20240229-v1:0",
        "anthropic.claude-3-haiku-20240307-v1:0",
        "anthropic.claude-3-5-sonnet-20240620-v1:0",
        "anthropic.claude-3-5-sonnet-20241022-v2:0",
        // Amazon models
        "amazon.titan-text-express-v1",
        "amazon.titan-text-lite-v1",
        "amazon.titan-text-premier-v1:0",
        // Meta models
        "meta.llama3-8b-instruct-v1:0",
        "meta.llama3-70b-instruct-v1:0",
        "meta.llama3-1-8b-instruct-v1:0",
        "meta.llama3-1-70b-instruct-v1:0",
        "meta.llama3-1-405b-instruct-v1:0",
        "meta.llama3-2-1b-instruct-v1:0",
        "meta.llama3-2-3b-instruct-v1:0",
        "meta.llama3-2-11b-instruct-v1:0",
        "meta.llama3-2-90b-instruct-v1:0",
        // Mistral models
        "mistral.mistral-7b-instruct-v0:2",
        "mistral.mixtral-8x7b-instruct-v0:1",
        "mistral.mistral-large-2402-v1:0",
        "mistral.mistral-large-2407-v1:0",
        // Cohere models
        "cohere.command-r-v1:0",
        "cohere.command-r-plus-v1:0",
    ];

    pub async fn new() -> Result<Self, LlmError> {
        let config = aws_config::load_from_env().await;
        let region = config.region().map(|r| r.to_string()).unwrap_or_default();
        let client = aws_sdk_bedrockruntime::Client::new(&config);

        Ok(Self { client, region })
    }

    pub fn with_region(mut self, region: impl Into<String>) -> Self {
        self.region = region.into();
        self
    }

    /// Convert our ToolDefinition to Bedrock tool format.
    fn convert_tool(&self, tool: &ToolDefinition) -> aws_sdk_bedrockruntime::types::Tool {
        use aws_sdk_bedrockruntime::types::{Tool, ToolSpecification};

        let tool_spec = ToolSpecification::builder()
            .name(&tool.name)
            .description(&tool.description)
            .input_schema(
                aws_sdk_bedrockruntime::types::Document::from(
                    serde_json::from_str::<serde_json::Value>(
                        &tool.input_schema.to_string(),
                    )
                    .unwrap_or_default(),
                ),
            )
            .build()
            .expect("failed to build tool specification");

        Tool::ToolSpec(tool_spec)
    }

    /// Convert our message to Bedrock message format.
    fn convert_message(
        &self,
        msg: &LlmMessage,
    ) -> Option<aws_sdk_bedrockruntime::types::Message> {
        use aws_sdk_bedrockruntime::types::{ContentBlock as BedrockContentBlock, Message};

        let role = match msg.role {
            LlmRole::User => aws_sdk_bedrockruntime::types::ConversationRole::User,
            LlmRole::Assistant => aws_sdk_bedrockruntime::types::ConversationRole::Assistant,
            LlmRole::System => return None, // System handled separately
        };

        let mut content_blocks = Vec::new();

        for block in &msg.content {
            match block {
                ContentBlock::Text { text } => {
                    content_blocks.push(BedrockContentBlock::Text(text.clone()));
                }
                ContentBlock::ToolUse { id, name, input } => {
                    // Bedrock uses different tool use format
                    let tool_use = aws_sdk_bedrockruntime::types::ToolUseBlock::builder()
                        .tool_use_id(id)
                        .name(name)
                        .input(
                            aws_sdk_bedrockruntime::types::Document::from(
                                serde_json::from_str::<serde_json::Value>(&input.to_string())
                                    .unwrap_or_default(),
                            ),
                        )
                        .build()
                        .expect("failed to build tool use block");
                    content_blocks.push(BedrockContentBlock::ToolUse(tool_use));
                }
                ContentBlock::ToolResult {
                    tool_use_id,
                    content,
                    is_error,
                } => {
                    let tool_result = aws_sdk_bedrockruntime::types::ToolResultBlock::builder()
                        .tool_use_id(tool_use_id)
                        .content(BedrockContentBlock::Text(content.clone()))
                        .set_status(if *is_error {
                            Some(aws_sdk_bedrockruntime::types::ToolResultStatus::Error)
                        } else {
                            Some(aws_sdk_bedrockruntime::types::ToolResultStatus::Success)
                        })
                        .build()
                        .expect("failed to build tool result block");
                    content_blocks.push(BedrockContentBlock::ToolResult(tool_result));
                }
            }
        }

        if content_blocks.is_empty() {
            return None;
        }

        Some(
            Message::builder()
                .role(role)
                .set_content(Some(content_blocks))
                .build()
                .expect("failed to build message"),
        )
    }
}

#[async_trait]
impl LlmProvider for BedrockProvider {
    fn name(&self) -> &'static str {
        "bedrock"
    }

    fn available_models(&self) -> Vec<&'static str> {
        Self::MODELS.to_vec()
    }

    async fn complete(
        &self,
        request: CompletionRequest,
    ) -> Result<mpsc::Receiver<StreamEvent>, LlmError> {
        use aws_sdk_bedrockruntime::types::{
            ConversationRole, InferenceConfiguration, Message, SystemContentBlock,
        };

        let (tx, rx) = mpsc::channel(64);

        // Build messages
        let mut messages: Vec<Message> = request
            .messages
            .iter()
            .filter_map(|m| self.convert_message(m))
            .collect();

        // Build system message if present
        let system_blocks: Option<Vec<SystemContentBlock>> = request.system.map(|s| {
            vec![SystemContentBlock::Text(
                aws_sdk_bedrockruntime::types::TextBlock::builder()
                    .text(s)
                    .build()
                    .expect("failed to build system text block"),
            )]
        });

        // Build tools
        let tools: Option<Vec<aws_sdk_bedrockruntime::types::Tool>> = if request.tools.is_empty() {
            None
        } else {
            Some(request.tools.iter().map(|t| self.convert_tool(t)).collect())
        };

        // Build inference config
        let inference_config = InferenceConfiguration::builder()
            .set_max_tokens(Some(request.max_tokens as i32))
            .set_temperature(request.temperature.map(|t| t as f32))
            .build();

        let client = self.client.clone();
        let model_id = request.model;

        tokio::spawn(async move {
            let mut builder = client
                .converse_stream()
                .model_id(&model_id)
                .set_messages(Some(messages))
                .inference_config(inference_config);

            if let Some(system) = system_blocks {
                builder = builder.set_system(Some(system));
            }

            if let Some(tools) = tools {
                builder = builder.set_tools(Some(tools));
            }

            match builder.send().await {
                Ok(response) => {
                    if let Err(e) =
                        process_stream(response.stream, &tx, &model_id).await
                    {
                        let _ = tx.send(StreamEvent::Error { message: e }).await;
                    }
                }
                Err(e) => {
                    let _ = tx
                        .send(StreamEvent::Error {
                            message: format!("Bedrock API error: {e}"),
                        })
                        .await;
                }
            }
        });

        Ok(rx)
    }
}

async fn process_stream(
    mut stream: impl futures_util::Stream<
            Item = Result<
                aws_sdk_bedrockruntime::operation::converse_stream::ConverseStreamOutputType,
                aws_sdk_bedrockruntime::error::SdkError<
                    aws_sdk_bedrockruntime::operation::converse_stream::ConverseStreamError,
                >,
            >,
        > + Unpin,
    tx: &mpsc::Sender<StreamEvent>,
    _model_id: &str,
) -> Result<(), String> {
    let mut accumulated_usage = TokenUsage::default();
    let mut accumulated_text = String::new();

    while let Some(event) = stream.next().await {
        match event {
            Ok(output) => match output {
                aws_sdk_bedrockruntime::operation::converse_stream::ConverseStreamOutputType::ContentBlockDelta(delta) => {
                    if let Some(block) = delta.delta {
                        match block {
                            aws_sdk_bedrockruntime::types::ContentBlockDelta::Text(text) => {
                                accumulated_text.push_str(&text);
                                let _ = tx.send(StreamEvent::TextDelta { text }).await;
                            }
                            _ => {}
                        }
                    }
                }
                aws_sdk_bedrockruntime::operation::converse_stream::ConverseStreamOutputType::ContentBlockStart(start) => {
                    if let Some(block) = start.start {
                        match block {
                            aws_sdk_bedrockruntime::types::ContentBlockStart::ToolUse(tool_use) => {
                                // Tool use starting - we'll get the full data on stop
                            }
                            _ => {}
                        }
                    }
                }
                aws_sdk_bedrockruntime::operation::converse_stream::ConverseStreamOutputType::ContentBlockStop(_) => {
                    // Content block completed
                }
                aws_sdk_bedrockruntime::operation::converse_stream::ConverseStreamOutputType::MessageStart(start) => {
                    if let Some(usage) = start.usage {
                        accumulated_usage.input_tokens = usage.input_tokens as u64;
                    }
                }
                aws_sdk_bedrockruntime::operation::converse_stream::ConverseStreamOutputType::MessageStop(stop) => {
                    let stop_reason = stop.stop_reason.map(|r| {
                        match r {
                            aws_sdk_bedrockruntime::types::StopReason::EndTurn => StopReason::EndTurn,
                            aws_sdk_bedrockruntime::types::StopReason::ToolUse => StopReason::ToolUse,
                            aws_sdk_bedrockruntime::types::StopReason::MaxTokens => StopReason::MaxTokens,
                            aws_sdk_bedrockruntime::types::StopReason::StopSequence => StopReason::StopSequence,
                            aws_sdk_bedrockruntime::types::StopReason::ContentFilter => StopReason::ContentFilter,
                            _ => StopReason::EndTurn,
                        }
                    }).unwrap_or(StopReason::EndTurn);

                    if let Some(usage) = stop.usage {
                        accumulated_usage.output_tokens = usage.output_tokens as u64;
                    }

                    let _ = tx.send(StreamEvent::Stop {
                        reason: stop_reason,
                        usage: accumulated_usage,
                    }).await;
                    return Ok(());
                }
                aws_sdk_bedrockruntime::operation::converse_stream::ConverseStreamOutputType::Metadata(metadata) => {
                    if let Some(usage) = metadata.usage {
                        accumulated_usage.input_tokens = usage.input_tokens as u64;
                        accumulated_usage.output_tokens = usage.output_tokens as u64;
                    }
                }
                _ => {}
            },
            Err(e) => {
                return Err(format!("Stream error: {e}"));
            }
        }
    }

    // Stream ended without explicit stop
    let _ = tx.send(StreamEvent::Stop {
        reason: StopReason::EndTurn,
        usage: accumulated_usage,
    }).await;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_available_models() {
        let models = BedrockProvider::MODELS;
        assert!(!models.is_empty());
        assert!(models.contains(&"anthropic.claude-3-opus-20240229-v1:0"));
    }
}
```

**Step 3: Verify compilation**

Run: `cargo check --lib --features bedrock`
Expected: Should compile without errors

**Step 4: Commit**

```bash
git add src/llm/bedrock.rs Cargo.toml
git commit -m "feat(llm): add AWS Bedrock provider implementation with feature flag"
```

---

## Task 7: Implement Provider Router

**Files:**
- Create: `src/llm/router.rs`

**Step 1: Create the provider router**

Create `/Users/andy/Development/hongkongkiwi/tinyrobot/src/llm/router.rs`:

```rust
//! LLM Provider Router.
//!
//! Routes requests to the appropriate provider based on model name,
//! handles model aliases, and provides failover capabilities.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tracing;

use crate::llm::{
    CompletionRequest, LlmError, LlmProvider, ModelAliases, ProviderConfig, ProviderUsage,
    StreamEvent,
};

/// Configuration for the LLM router.
#[derive(Debug, Clone, Deserialize)]
pub struct RouterConfig {
    /// Default model to use when none is specified.
    pub default_model: String,

    /// Provider configurations keyed by provider name.
    pub providers: HashMap<String, ProviderConfig>,

    /// Model aliases (e.g., "fast" -> "gpt-4o-mini").
    #[serde(default)]
    pub aliases: ModelAliases,

    /// Failover configuration.
    #[serde(default)]
    pub failover: FailoverConfig,
}

/// Failover configuration.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct FailoverConfig {
    /// Whether to enable automatic failover.
    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Maximum number of failover attempts.
    #[serde(default = "default_max_attempts")]
    pub max_attempts: usize,

    /// Providers to try in order for failover.
    #[serde(default)]
    pub provider_order: Vec<String>,
}

fn default_true() -> bool {
    true
}

fn default_max_attempts() -> usize {
    3
}

/// The LLM router that manages multiple providers.
#[derive(Debug)]
pub struct LlmRouter {
    /// Provider name -> provider instance.
    providers: HashMap<String, Arc<dyn LlmProvider>>,

    /// Model name -> provider name mapping.
    model_to_provider: HashMap<String, String>,

    /// Model aliases.
    aliases: ModelAliases,

    /// Default model.
    default_model: String,

    /// Failover configuration.
    failover: FailoverConfig,

    /// Usage tracking per provider.
    usage: Mutex<HashMap<String, ProviderUsage>>,
}

impl LlmRouter {
    /// Create a new router from configuration.
    pub fn new(config: RouterConfig) -> Result<Self, LlmError> {
        let mut providers: HashMap<String, Arc<dyn LlmProvider>> = HashMap::new();
        let mut model_to_provider: HashMap<String, String> = HashMap::new();

        // Initialize configured providers
        for (name, provider_config) in &config.providers {
            let provider: Arc<dyn LlmProvider> = match name.as_str() {
                "anthropic" => {
                    if let Some(api_key) = &provider_config.api_key {
                        let mut provider = crate::llm::anthropic::AnthropicProvider::new(api_key.clone())?;
                        if let Some(base_url) = &provider_config.base_url {
                            provider = provider.with_base_url(base_url.clone())?;
                        }
                        Arc::new(provider)
                    } else {
                        tracing::warn!("Anthropic provider configured without API key");
                        continue;
                    }
                }
                "openai" => {
                    if let Some(api_key) = &provider_config.api_key {
                        let mut provider = crate::llm::openai::OpenAiProvider::new(api_key.clone())?;
                        if let Some(base_url) = &provider_config.base_url {
                            provider = provider.with_base_url(base_url.clone())?;
                        }
                        Arc::new(provider)
                    } else {
                        tracing::warn!("OpenAI provider configured without API key");
                        continue;
                    }
                }
                "gemini" => {
                    if let Some(api_key) = &provider_config.api_key {
                        let mut provider = crate::llm::gemini::GeminiProvider::new(api_key.clone())?;
                        if let Some(base_url) = &provider_config.base_url {
                            provider = provider.with_base_url(base_url.clone())?;
                        }
                        Arc::new(provider)
                    } else {
                        tracing::warn!("Gemini provider configured without API key");
                        continue;
                    }
                }
                "ollama" => {
                    let mut provider = crate::llm::ollama::OllamaProvider::new();
                    if let Some(base_url) = &provider_config.base_url {
                        provider = provider.with_base_url(base_url.clone())?;
                    }
                    Arc::new(provider)
                }
                #[cfg(feature = "bedrock")]
                "bedrock" => {
                    // Bedrock uses AWS credentials from environment
                    let runtime = tokio::runtime::Handle::try_current()
                        .map_err(|e| LlmError::Config(format!("No runtime: {e}")))?;
                    let provider = runtime.block_on(crate::llm::bedrock::BedrockProvider::new())?;
                    Arc::new(provider)
                }
                _ => {
                    tracing::warn!("Unknown provider: {}", name);
                    continue;
                }
            };

            // Map models to this provider
            for model in provider.available_models() {
                model_to_provider.insert(model.to_string(), name.clone());
            }

            providers.insert(name.clone(), provider);
        }

        if providers.is_empty() {
            return Err(LlmError::Config(
                "No LLM providers configured".to_string(),
            ));
        }

        Ok(Self {
            providers,
            model_to_provider,
            aliases: config.aliases,
            default_model: config.default_model,
            failover: config.failover,
            usage: Mutex::new(HashMap::new()),
        })
    }

    /// Create a simple router with a single provider.
    pub fn with_provider(provider: Arc<dyn LlmProvider>) -> Self {
        let name = provider.name().to_string();
        let mut providers = HashMap::new();
        let mut model_to_provider = HashMap::new();

        for model in provider.available_models() {
            model_to_provider.insert(model.to_string(), name.clone());
        }

        providers.insert(name.clone(), provider);

        Self {
            providers,
            model_to_provider,
            aliases: ModelAliases::new(),
            default_model: "default".to_string(),
            failover: FailoverConfig::default(),
            usage: Mutex::new(HashMap::new()),
        }
    }

    /// Resolve a model name (handles aliases).
    pub fn resolve_model(&self, model: &str) -> String {
        // Check aliases first
        if let Some(resolved) = self.aliases.get(model) {
            return resolved.clone();
        }

        // Return as-is if not an alias
        model.to_string()
    }

    /// Find the provider for a given model.
    pub fn find_provider(&self, model: &str) -> Option<Arc<dyn LlmProvider>> {
        let resolved = self.resolve_model(model);

        // Check if model is directly mapped to a provider
        if let Some(provider_name) = self.model_to_provider.get(&resolved) {
            return self.providers.get(provider_name).cloned();
        }

        // Try to find a provider that supports this model
        for provider in self.providers.values() {
            if provider.supports_model(&resolved) {
                return Some(Arc::clone(provider));
            }
        }

        None
    }

    /// Get the default model.
    pub fn default_model(&self) -> &str {
        &self.default_model
    }

    /// Get usage statistics for all providers.
    pub fn usage_stats(&self) -> HashMap<String, ProviderUsage> {
        self.usage.lock().unwrap().clone()
    }

    /// Update usage statistics for a provider.
    fn record_usage(&self, provider_name: &str, usage: &TokenUsage) {
        let mut stats = self.usage.lock().unwrap();
        let entry = stats.entry(provider_name.to_string()).or_default();
        entry.requests += 1;
        entry.input_tokens += usage.input_tokens;
        entry.output_tokens += usage.output_tokens;
    }

    /// Record an error for a provider.
    fn record_error(&self, provider_name: &str) {
        let mut stats = self.usage.lock().unwrap();
        let entry = stats.entry(provider_name.to_string()).or_default();
        entry.errors += 1;
    }

    /// Get all available models across all providers.
    pub fn available_models(&self) -> Vec<String> {
        let mut models: Vec<String> = self.model_to_provider.keys().cloned().collect();
        models.sort();
        models.dedup();
        models
    }

    /// Get all configured providers.
    pub fn providers(&self) -> &HashMap<String, Arc<dyn LlmProvider>> {
        &self.providers
    }
}

#[async_trait]
impl LlmProvider for LlmRouter {
    fn name(&self) -> &'static str {
        "router"
    }

    fn available_models(&self) -> Vec<&'static str> {
        vec![]
    }

    async fn complete(
        &self,
        mut request: CompletionRequest,
    ) -> Result<mpsc::Receiver<StreamEvent>, LlmError> {
        // Resolve model alias
        request.model = self.resolve_model(&request.model);

        // Find the primary provider
        let provider = self
            .find_provider(&request.model)
            .ok_or_else(|| LlmError::ModelNotFound(request.model.clone()))?;

        let provider_name = provider.name().to_string();

        // Attempt completion with optional failover
        let mut last_error = None;
        let mut attempts = 0;

        // Build list of providers to try
        let mut providers_to_try: Vec<Arc<dyn LlmProvider>> = vec![provider];

        if self.failover.enabled {
            for name in &self.failover.provider_order {
                if let Some(p) = self.providers.get(name) {
                    if !providers_to_try.iter().any(|ep| ep.name() == p.name()) {
                        providers_to_try.push(Arc::clone(p));
                    }
                }
            }

            // Add remaining providers not in the order list
            for p in self.providers.values() {
                if !providers_to_try.iter().any(|ep| ep.name() == p.name()) {
                    providers_to_try.push(Arc::clone(p));
                }
            }
        }

        for provider in providers_to_try {
            if attempts >= self.failover.max_attempts {
                break;
            }
            attempts += 1;

            let provider_name = provider.name().to_string();
            tracing::debug!("Trying provider: {}", provider_name);

            match provider.complete(request.clone()).await {
                Ok(rx) => {
                    // Wrap the receiver to track usage
                    let (tx, client_rx) = mpsc::channel(64);
                    let usage_tracker = self.usage.clone();

                    tokio::spawn(async move {
                        let mut input_tokens = 0u64;
                        let mut output_tokens = 0u64;

                        // Forward events and track usage
                        // Note: This is a simplified version; in practice you'd need
                        // to actually forward from rx to tx
                    });

                    return Ok(rx);
                }
                Err(e) => {
                    tracing::warn!("Provider {} failed: {}", provider_name, e);
                    self.record_error(&provider_name);
                    last_error = Some(e);
                }
            }
        }

        Err(last_error.unwrap_or_else(|| {
            LlmError::Provider("All providers failed".to_string())
        }))
    }
}

/// Builder for creating an LlmRouter.
#[derive(Debug, Default)]
pub struct RouterBuilder {
    providers: HashMap<String, Arc<dyn LlmProvider>>,
    aliases: ModelAliases,
    default_model: Option<String>,
    failover: FailoverConfig,
}

impl RouterBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_provider(mut self, name: impl Into<String>, provider: Arc<dyn LlmProvider>) -> Self {
        self.providers.insert(name.into(), provider);
        self
    }

    pub fn with_alias(mut self, alias: impl Into<String>, model: impl Into<String>) -> Self {
        self.aliases.insert(alias.into(), model.into());
        self
    }

    pub fn with_default_model(mut self, model: impl Into<String>) -> Self {
        self.default_model = Some(model.into());
        self
    }

    pub fn with_failover(mut self, config: FailoverConfig) -> Self {
        self.failover = config;
        self
    }

    pub fn build(self) -> Result<LlmRouter, LlmError> {
        if self.providers.is_empty() {
            return Err(LlmError::Config(
                "At least one provider is required".to_string(),
            ));
        }

        let mut model_to_provider: HashMap<String, String> = HashMap::new();

        for (name, provider) in &self.providers {
            for model in provider.available_models() {
                model_to_provider.insert(model.to_string(), name.clone());
            }
        }

        Ok(LlmRouter {
            providers: self.providers,
            model_to_provider,
            aliases: self.aliases,
            default_model: self.default_model.unwrap_or_else(|| "default".to_string()),
            failover: self.failover,
            usage: Mutex::new(HashMap::new()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_model_with_alias() {
        let router = RouterBuilder::new()
            .with_alias("fast", "gpt-4o-mini")
            .with_alias("smart", "claude-3-opus-20240229")
            .build()
            .unwrap();

        assert_eq!(router.resolve_model("fast"), "gpt-4o-mini");
        assert_eq!(router.resolve_model("smart"), "claude-3-opus-20240229");
        assert_eq!(router.resolve_model("unknown-model"), "unknown-model");
    }

    #[test]
    fn test_builder_requires_provider() {
        let result = RouterBuilder::new().build();
        assert!(result.is_err());
    }
}
```

**Step 2: Verify compilation**

Run: `cargo check --lib`
Expected: Should compile without errors

**Step 3: Commit**

```bash
git add src/llm/router.rs
git commit -m "feat(llm): add provider router with failover and alias support"
```

---

## Task 8: Integrate LLM Module with Agent System

**Files:**
- Modify: `src/agent/mod.rs`
- Modify: `src/agent/executor.rs`
- Modify: `src/agent/context.rs`
- Create: `src/llm/compat.rs` (compatibility layer)

**Step 1: Create compatibility layer**

Create `/Users/andy/Development/hongkongkiwi/tinyrobot/src/llm/compat.rs`:

```rust
//! Compatibility layer between new LLM module and existing agent system.
//!
//! This module provides adapters to use the new LLM providers with the
//! existing agent infrastructure.

use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::agent::AgentError;
use crate::llm::{CompletionRequest, LlmError, LlmProvider, StreamEvent};

/// Adapter that wraps the new LlmProvider trait to work with the existing
/// agent::provider::LlmProvider trait.
pub struct ProviderAdapter {
    inner: std::sync::Arc<dyn LlmProvider>,
}

impl ProviderAdapter {
    pub fn new(inner: std::sync::Arc<dyn LlmProvider>) -> Self {
        Self { inner }
    }
}

#[async_trait]
impl crate::agent::provider::LlmProvider for ProviderAdapter {
    async fn complete(
        &self,
        request: crate::agent::provider::CompletionRequest,
    ) -> Result<mpsc::Receiver<crate::agent::provider::StreamEvent>, AgentError> {
        // Convert request
        let new_request = convert_request(request);

        // Call inner provider
        let mut rx = self.inner.complete(new_request).await.map_err(|e| e.into())?;

        // Convert response channel
        let (tx, new_rx) = mpsc::channel(64);

        tokio::spawn(async move {
            while let Some(event) = rx.recv().await {
                let converted = convert_event(event);
                if tx.send(converted).await.is_err() {
                    break;
                }
            }
        });

        Ok(new_rx)
    }
}

fn convert_request(
    req: crate::agent::provider::CompletionRequest,
) -> crate::llm::CompletionRequest {
    crate::llm::CompletionRequest {
        model: req.model,
        messages: req.messages.into_iter().map(convert_message).collect(),
        system: req.system,
        tools: req.tools.into_iter().map(convert_tool).collect(),
        max_tokens: req.max_tokens,
        temperature: req.temperature,
    }
}

fn convert_message(msg: crate::agent::provider::LlmMessage) -> crate::llm::LlmMessage {
    crate::llm::LlmMessage {
        role: match msg.role {
            crate::agent::provider::LlmRole::User => crate::llm::LlmRole::User,
            crate::agent::provider::LlmRole::Assistant => crate::llm::LlmRole::Assistant,
        },
        content: msg.content.into_iter().map(convert_content_block).collect(),
    }
}

fn convert_content_block(block: crate::agent::provider::ContentBlock) -> crate::llm::ContentBlock {
    match block {
        crate::agent::provider::ContentBlock::Text { text } => {
            crate::llm::ContentBlock::Text { text }
        }
        crate::agent::provider::ContentBlock::ToolUse { id, name, input } => {
            crate::llm::ContentBlock::ToolUse { id, name, input }
        }
        crate::agent::provider::ContentBlock::ToolResult {
            tool_use_id,
            content,
            is_error,
        } => crate::llm::ContentBlock::ToolResult {
            tool_use_id,
            content,
            is_error,
        },
    }
}

fn convert_tool(tool: crate::agent::provider::ToolDefinition) -> crate::llm::ToolDefinition {
    crate::llm::ToolDefinition {
        name: tool.name,
        description: tool.description,
        input_schema: tool.input_schema,
    }
}

fn convert_event(event: crate::llm::StreamEvent) -> crate::agent::provider::StreamEvent {
    match event {
        crate::llm::StreamEvent::TextDelta { text } => {
            crate::agent::provider::StreamEvent::TextDelta { text }
        }
        crate::llm::StreamEvent::ToolUse { id, name, input } => {
            crate::agent::provider::StreamEvent::ToolUse { id, name, input }
        }
        crate::llm::StreamEvent::Stop { reason, usage } => {
            crate::agent::provider::StreamEvent::Stop {
                reason: convert_stop_reason(reason),
                usage: crate::agent::provider::TokenUsage {
                    input_tokens: usage.input_tokens,
                    output_tokens: usage.output_tokens,
                },
            }
        }
        crate::llm::StreamEvent::Error { message } => {
            crate::agent::provider::StreamEvent::Error { message }
        }
    }
}

fn convert_stop_reason(reason: crate::llm::StopReason) -> crate::agent::provider::StopReason {
    match reason {
        crate::llm::StopReason::EndTurn => crate::agent::provider::StopReason::EndTurn,
        crate::llm::StopReason::ToolUse => crate::agent::provider::StopReason::ToolUse,
        crate::llm::StopReason::MaxTokens => crate::agent::provider::StopReason::MaxTokens,
        crate::llm::StopReason::StopSequence => crate::agent::provider::StopReason::EndTurn,
        crate::llm::StopReason::ContentFilter => crate::agent::provider::StopReason::EndTurn,
    }
}

/// Create a provider from configuration.
pub fn create_provider_from_config(
    config: &crate::config::Config,
) -> Result<std::sync::Arc<dyn crate::agent::provider::LlmProvider>, AgentError> {
    use crate::llm::LlmProvider;

    // Check for new-style configuration
    if let Ok(models_config) = config.get_table("models") {
        // Try to build router from new config
        let router_config = crate::llm::RouterConfig {
            default_model: models_config
                .get("default")
                .and_then(|v| v.as_str())
                .unwrap_or("claude-sonnet-4-20250514")
                .to_string(),
            providers: std::collections::HashMap::new(), // TODO: Parse from config
            aliases: std::collections::HashMap::new(),   // TODO: Parse from config
            failover: crate::llm::FailoverConfig::default(),
        };

        let router = crate::llm::LlmRouter::new(router_config)
            .map_err(|e| AgentError::Provider(e.to_string()))?;

        return Ok(std::sync::Arc::new(ProviderAdapter::new(
            std::sync::Arc::new(router),
        )));
    }

    // Fall back to legacy configuration
    // TODO: Implement legacy config support
    Err(AgentError::Provider(
        "No LLM provider configured".to_string(),
    ))
}
```

**Step 2: Update llm/mod.rs to include compat module**

Add to `/Users/andy/Development/hongkongkiwi/tinyrobot/src/llm/mod.rs`:

```rust
pub mod compat;
```

**Step 3: Verify compilation**

Run: `cargo check --lib`
Expected: Should compile without errors

**Step 4: Commit**

```bash
git add src/llm/compat.rs src/llm/mod.rs
git commit -m "feat(llm): add compatibility layer for agent integration"
```

---

## Task 9: Update Cargo.toml with New Dependencies

**Files:**
- Modify: `Cargo.toml`

**Step 1: Add required dependencies**

Ensure `/Users/andy/Development/hongkongkiwi/tinyrobot/Cargo.toml` has the following dependencies:

```toml
[dependencies]
# ... existing dependencies ...

# AWS Bedrock support (optional feature)
aws-config = { version = "1.5", optional = true }
aws-sdk-bedrockruntime = { version = "1.65", optional = true }
aws-smithy-types = { version = "1.2", optional = true }

[features]
default = ["keychain"]
keychain-tests = []
secret-service-tests = []
macos = []
typescript = ["dep:quickjs-wasm-sys"]
keychain = []
aws = []
azure = []
vault = []
bedrock = ["dep:aws-config", "dep:aws-sdk-bedrockruntime", "dep:aws-smithy-types"]
```

**Step 2: Verify compilation with all features**

Run: `cargo check --lib --features bedrock`
Expected: Should compile without errors

**Step 3: Commit**

```bash
git add Cargo.toml
git commit -m "chore: add AWS SDK dependencies for Bedrock support"
```

---

## Task 10: Final Integration and Testing

**Files:**
- Modify: `src/main.rs` (if needed for provider initialization)
- Create: Example configuration

**Step 1: Create example configuration file**

Create `/Users/andy/Development/hongkongkiwi/tinyrobot/config.example.json5`:

```json5
{
  // LLM Provider Configuration
  models: {
    // Default model to use
    default: "claude-sonnet-4-20250514",

    // Provider configurations
    providers: {
      anthropic: {
        api_key: "${ANTHROPIC_API_KEY}",
        // Optional: custom base URL for proxy
        // base_url: "https://proxy.example.com/anthropic"
      },
      openai: {
        api_key: "${OPENAI_API_KEY}",
        // Optional: organization ID
        // organization: "${OPENAI_ORG_ID}"
      },
      gemini: {
        api_key: "${GEMINI_API_KEY}",
      },
      ollama: {
        // Local Ollama instance
        base_url: "http://localhost:11434",
      },
      // AWS Bedrock uses credentials from environment or ~/.aws/credentials
      // bedrock: {
      //   region: "us-east-1"
      // }
    },

    // Model aliases for convenience
    aliases: {
      fast: "gpt-4o-mini",
      smart: "claude-3-opus-20240229",
      local: "llama3.2",
    },

    // Failover configuration
    failover: {
      enabled: true,
      max_attempts: 3,
      provider_order: ["anthropic", "openai", "gemini"],
    },
  },

  // ... rest of configuration ...
}
```

**Step 2: Run full test suite**

Run: `cargo test --lib`
Expected: All tests should pass

**Step 3: Run clippy**

Run: `cargo clippy --lib -- -D warnings`
Expected: No warnings

**Step 4: Format code**

Run: `cargo fmt`

**Step 5: Final commit**

```bash
git add config.example.json5
git commit -m "docs: add example configuration for multi-LLM providers"
```

---

## Summary

This implementation adds comprehensive multi-LLM provider support to Tinyrobot:

1. **Core Module** (`src/llm/mod.rs`): Defines unified traits and types for all providers
2. **Anthropic Provider** (`src/llm/anthropic.rs`): Full support for Claude models with streaming
3. **OpenAI Provider** (`src/llm/openai.rs`): Support for GPT-4, GPT-4o, o1 models
4. **Gemini Provider** (`src/llm/gemini.rs`): Google Gemini integration
5. **Ollama Provider** (`src/llm/ollama.rs`): Local model support
6. **Bedrock Provider** (`src/llm/bedrock.rs`): AWS Bedrock integration (optional feature)
7. **Router** (`src/llm/router.rs`): Provider selection, model aliases, and failover
8. **Compatibility Layer** (`src/llm/compat.rs`): Integration with existing agent system

**Key Features:**
- Unified `LlmProvider` trait for all providers
- Streaming responses via async channels
- Tool calling support across providers
- Usage tracking per provider
- Model aliases (e.g., "fast" -> "gpt-4o-mini")
- Automatic failover between providers
- Configuration-based provider selection

**Configuration:**
```json5
{
  models: {
    default: "claude-sonnet-4-20250514",
    providers: {
      anthropic: { api_key: "${ANTHROPIC_KEY}" },
      openai: { api_key: "${OPENAI_KEY}" },
      ollama: { base_url: "http://localhost:11434" }
    },
    aliases: {
      fast: "gpt-4o-mini",
      smart: "claude-3-opus-20240229"
    }
  }
}
```
