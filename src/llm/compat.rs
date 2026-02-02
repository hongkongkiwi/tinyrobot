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
        let mut rx = self
            .inner
            .complete(new_request)
            .await
            .map_err(AgentError::from)?;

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
    _config: &serde_json::Value,
) -> Result<std::sync::Arc<dyn crate::agent::provider::LlmProvider>, AgentError> {
    // For now, return an error indicating configuration is needed
    // This can be expanded to parse the new models configuration format
    Err(AgentError::Provider(
        "LLM provider configuration not yet implemented".to_string(),
    ))
}
