//! AWS Bedrock LLM provider.
//!
//! Streams completions from AWS Bedrock's ConverseStream API.

#![cfg(feature = "bedrock")]

use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::llm::{
    CompletionRequest, ContentBlock, LlmError, LlmMessage, LlmProvider, LlmRole, StopReason,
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
            .input_schema(aws_sdk_bedrockruntime::types::Document::from(
                serde_json::from_str::<serde_json::Value>(&tool.input_schema.to_string())
                    .unwrap_or_default(),
            ))
            .build()
            .expect("failed to build tool specification");

        Tool::ToolSpec(tool_spec)
    }

    /// Convert our message to Bedrock message format.
    fn convert_message(&self, msg: &LlmMessage) -> Option<aws_sdk_bedrockruntime::types::Message> {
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
                        .input(aws_sdk_bedrockruntime::types::Document::from(
                            serde_json::from_str::<serde_json::Value>(&input.to_string())
                                .unwrap_or_default(),
                        ))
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
                    if let Err(e) = process_stream(response.stream, &tx, &model_id).await {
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
    fn test_available_models() {
        let models = BedrockProvider::MODELS;
        assert!(!models.is_empty());
        assert!(models.contains(&"anthropic.claude-3-opus-20240229-v1:0"));
    }
}
