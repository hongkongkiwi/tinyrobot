//! Ollama local LLM provider.
//!
//! Streams completions from a local Ollama instance.

use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::llm::{
    CompletionRequest, ContentBlock, LlmError, LlmMessage, LlmProvider, LlmRole, StopReason,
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
        let _parsed = url::Url::parse(&url)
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
            return Err(LlmError::Provider(format!("Ollama returned {status}")));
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
