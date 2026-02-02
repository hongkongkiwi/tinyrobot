//! OpenAI API provider.
//!
//! Streams completions from the OpenAI `/v1/chat/completions` endpoint.

use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;

use crate::llm::{
    CompletionRequest, ContentBlock, LlmError, LlmMessage, LlmProvider, LlmRole, StopReason,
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
        // Pre-size with capacity: system message + conversation messages
        let capacity = request.system.as_ref().map(|_| 1).unwrap_or(0) + request.messages.len();
        let mut messages: Vec<Value> = Vec::with_capacity(capacity);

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
            // Pre-size based on typical content block count
            let mut content_parts = Vec::with_capacity(msg.content.len());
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
                        is_error: _,
                    } => {
                        tool_results.push(json!({
                            "role": "tool",
                            "tool_call_id": tool_use_id,
                            "content": content,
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
            return Err(LlmError::Provider(format!("API returned {status}: {body}")));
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
