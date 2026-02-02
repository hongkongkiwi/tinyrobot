//! Google Gemini API provider.
//!
//! Streams completions from the Google Gemini API.

use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::llm::{
    CompletionRequest, ContentBlock, LlmError, LlmMessage, LlmProvider, LlmRole, StopReason,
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

#[derive(Debug, Serialize, Deserialize)]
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
            return Err(LlmError::Provider(format!("API returned {status}: {body}")));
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
                    return Some(StreamEvent::TextDelta { text: text.clone() });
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
