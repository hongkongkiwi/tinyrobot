//! Conversation summarization for long-running AI sessions.
//!
//! Provides intelligent summarization of conversation history when context
//! limits are reached, preserving important decisions, pending tasks, and key facts.

use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use crate::agent::provider::{
    CompletionRequest, ContentBlock, LlmMessage, LlmProvider, LlmRole, StopReason, StreamEvent,
    TokenUsage,
};
use crate::agent::AgentError;
use crate::sessions::{ChatMessage, MessageRole};

/// Default maximum tokens for the summary output
const DEFAULT_MAX_SUMMARY_TOKENS: usize = 2048;

/// Default system prompt for summarization
const DEFAULT_SUMMARY_SYSTEM_PROMPT: &str = r#"You are a conversation summarizer. Your task is to create a concise, structured summary of the conversation history.

Output a JSON object with the following structure:
{
    "topics": ["list of main topics discussed"],
    "decisions": ["list of important decisions made"],
    "pending_tasks": ["list of tasks that are still pending"],
    "key_facts": ["list of important facts established"],
    "narrative_summary": "A brief narrative summary of the conversation flow"
}

Focus on:
- Preserving actionable information (decisions, tasks, commitments)
- Keeping track of topics that are still relevant
- Noting any important context that would be lost if messages were removed
- Summarizing tool calls and their results concisely

Keep the narrative summary to 2-3 sentences maximum. Be concise but complete."#;

/// Default system prompt for incremental summarization
const DEFAULT_INCREMENTAL_SUMMARY_SYSTEM_PROMPT: &str = r#"You are updating an existing conversation summary with new messages.

Given the existing summary and new messages, produce an updated summary that:
1. Preserves all existing topics, decisions, pending tasks, and key facts
2. Adds any new information from the recent messages
3. Updates the narrative to reflect the new flow

Output ONLY a JSON object with the same structure - no markdown, no explanations.

Example:
{
    "topics": ["updated topic list"],
    "decisions": ["updated decision list"],
    "pending_tasks": ["updated pending tasks"],
    "key_facts": ["updated key facts"],
    "narrative_summary": "Updated narrative"
}"#;

/// Result of summarizing a conversation.
#[derive(Debug, Clone)]
pub struct ConversationSummary {
    /// Main topics discussed in the conversation
    pub topics: Vec<String>,
    /// Important decisions that were made
    pub decisions: Vec<String>,
    /// Tasks that are still pending
    pub pending_tasks: Vec<String>,
    /// Important facts established
    pub key_facts: Vec<String>,
    /// Narrative summary of the conversation flow
    pub narrative_summary: String,
}

impl ConversationSummary {
    /// Convert to a single summary string for storage
    pub fn to_storage_string(&self) -> String {
        let mut parts = Vec::new();

        if !self.topics.is_empty() {
            parts.push(format!("Topics: {}", self.topics.join(", ")));
        }
        if !self.decisions.is_empty() {
            parts.push(format!("Decisions: {}", self.decisions.join(", ")));
        }
        if !self.pending_tasks.is_empty() {
            parts.push(format!("Pending: {}", self.pending_tasks.join(", ")));
        }
        if !self.key_facts.is_empty() {
            parts.push(format!("Facts: {}", self.key_facts.join(", ")));
        }
        parts.push(format!("Summary: {}", self.narrative_summary));

        parts.join("\n")
    }

    /// Create from a storage string
    pub fn from_storage_string(s: &str) -> Self {
        let mut topics = Vec::new();
        let mut decisions = Vec::new();
        let mut pending_tasks = Vec::new();
        let mut key_facts = Vec::new();
        let mut narrative_summary = String::new();

        for line in s.lines() {
            if line.starts_with("Topics: ") {
                topics = line["Topics: ".len()..]
                    .split(", ")
                    .map(|s| s.to_string())
                    .collect();
            } else if line.starts_with("Decisions: ") {
                decisions = line["Decisions: ".len()..]
                    .split(", ")
                    .map(|s| s.to_string())
                    .collect();
            } else if line.starts_with("Pending: ") {
                pending_tasks = line["Pending: ".len()..]
                    .split(", ")
                    .map(|s| s.to_string())
                    .collect();
            } else if line.starts_with("Facts: ") {
                key_facts = line["Facts: ".len()..]
                    .split(", ")
                    .map(|s| s.to_string())
                    .collect();
            } else if line.starts_with("Summary: ") {
                narrative_summary = line["Summary: ".len()..].to_string();
            }
        }

        Self {
            topics,
            decisions,
            pending_tasks,
            key_facts,
            narrative_summary: if narrative_summary.is_empty() {
                s.to_string()
            } else {
                narrative_summary
            },
        }
    }
}

/// Errors that can occur during summarization.
#[derive(Debug, thiserror::Error)]
pub enum SummarizationError {
    #[error("LLM provider error: {0}")]
    Provider(String),

    #[error("failed to parse summary response: {0}")]
    ParseError(String),

    #[error("no messages to summarize")]
    NoMessages,
}

/// Conversation summarizer for long-running AI sessions.
#[derive(Clone)]
pub struct ConversationSummarizer {
    /// LLM provider for generating summaries
    llm: Arc<dyn LlmProvider>,
    /// Maximum tokens for summary output
    max_summary_tokens: usize,
    /// System prompt for full summarization
    summary_system_prompt: String,
    /// System prompt for incremental summarization
    incremental_system_prompt: String,
    /// Timeout for summary generation
    timeout: Duration,
}

impl std::fmt::Debug for ConversationSummarizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConversationSummarizer")
            .field("max_summary_tokens", &self.max_summary_tokens)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl ConversationSummarizer {
    /// Create a new conversation summarizer.
    pub fn new(llm: Arc<dyn LlmProvider>) -> Self {
        Self::with_config(llm, Default::default())
    }

    /// Create with custom configuration.
    pub fn with_config(llm: Arc<dyn LlmProvider>, config: SummarizerConfig) -> Self {
        Self {
            llm,
            max_summary_tokens: config.max_summary_tokens,
            summary_system_prompt: config.summary_system_prompt,
            incremental_system_prompt: config.incremental_system_prompt,
            timeout: config.timeout,
        }
    }

    /// Summarize a conversation history into a concise summary.
    ///
    /// Takes a slice of chat messages and produces a structured summary
    /// that preserves important context while reducing token count.
    pub async fn summarize(
        &self,
        messages: &[ChatMessage],
    ) -> Result<ConversationSummary, SummarizationError> {
        if messages.is_empty() {
            return Err(SummarizationError::NoMessages);
        }

        debug!(
            message_count = messages.len(),
            "starting full conversation summarization"
        );

        // Convert messages to LLM format
        let llm_messages = self.messages_to_llm_format(messages);

        // Build the prompt with all messages
        let _prompt = self.build_summary_prompt(messages);

        // Create the completion request
        let request = CompletionRequest {
            model: "claude-sonnet-4-20250514".to_string(), // Use a capable model for summarization
            messages: llm_messages,
            system: Some(self.summary_system_prompt.clone()),
            tools: Vec::new(),
            max_tokens: self.max_summary_tokens as u32,
            temperature: Some(0.3), // Lower temperature for more consistent summaries
        };

        // Execute the summary request with timeout
        let rx = tokio::time::timeout(self.timeout, self.llm.complete(request))
            .await
            .map_err(|e| SummarizationError::Provider(format!("summarization timed out: {e}")))?
            .map_err(|e| SummarizationError::Provider(e.to_string()))?;

        // Collect the response
        let summary_text = self.collect_response(rx).await?;

        // Parse the JSON response
        self.parse_summary_response(&summary_text)
    }

    /// Summarize recent messages incrementally, updating an existing summary.
    ///
    /// This is more efficient than full summarization when an existing summary
    /// is available, as it only processes new messages.
    pub async fn incremental_summarize(
        &self,
        messages: &[ChatMessage],
        existing_summary: &str,
    ) -> Result<String, SummarizationError> {
        if messages.is_empty() {
            return Ok(existing_summary.to_string());
        }

        debug!(
            message_count = messages.len(),
            "starting incremental summarization"
        );

        // Convert messages to LLM format
        let llm_messages = self.messages_to_llm_format(messages);

        // Build prompt with existing summary
        let _prompt = self.build_incremental_prompt(messages, existing_summary);

        // Create the completion request
        let request = CompletionRequest {
            model: "claude-sonnet-4-20250514".to_string(),
            messages: llm_messages,
            system: Some(self.incremental_system_prompt.clone()),
            tools: Vec::new(),
            max_tokens: self.max_summary_tokens as u32,
            temperature: Some(0.3),
        };

        // Execute with timeout
        let rx = tokio::time::timeout(self.timeout, self.llm.complete(request))
            .await
            .map_err(|e| {
                SummarizationError::Provider(format!("incremental summarization timed out: {e}"))
            })?
            .map_err(|e| SummarizationError::Provider(e.to_string()))?;

        // Collect the response
        let summary_text = self.collect_response(rx).await?;

        // Return the updated summary (already JSON from the model)
        Ok(summary_text)
    }

    /// Convert chat messages to LLM message format.
    fn messages_to_llm_format(&self, messages: &[ChatMessage]) -> Vec<LlmMessage> {
        messages
            .iter()
            .filter(|m| m.role != MessageRole::System) // Filter out system messages for summarization
            .map(|m| LlmMessage {
                role: match m.role {
                    MessageRole::User => LlmRole::User,
                    MessageRole::Assistant => LlmRole::Assistant,
                    MessageRole::Tool => LlmRole::User, // Tools are treated as user context
                    MessageRole::System => LlmRole::User,
                    MessageRole::Summary => todo!(),
                },
                content: vec![ContentBlock::Text {
                    text: self.format_message_for_summary(m),
                }],
            })
            .collect()
    }

    /// Format a single message for the summary prompt.
    fn format_message_for_summary(&self, message: &ChatMessage) -> String {
        let role = match message.role {
            MessageRole::User => "User",
            MessageRole::Assistant => "Assistant",
            MessageRole::Tool => "Tool Result",
            MessageRole::System => "System",
            MessageRole::Summary => todo!(),
        };

        // Handle tool calls specially
        if let (Some(tool_name), Some(tool_call_id)) = (&message.tool_name, &message.tool_call_id) {
            format!(
                "[{}] Tool: {} (ID: {})\nResult: {}",
                role, tool_name, tool_call_id, message.content
            )
        } else {
            format!("[{}] {}", role, message.content)
        }
    }

    /// Build the summary prompt with all messages.
    fn build_summary_prompt(&self, messages: &[ChatMessage]) -> String {
        let mut formatted = Vec::new();

        for message in messages {
            if message.role != MessageRole::System {
                formatted.push(self.format_message_for_summary(message));
            }
        }

        format!(
            "Please summarize the following conversation history into a structured JSON format:\n\n{}\n\nProvide the summary as valid JSON only.",
            formatted.join("\n\n---\n\n")
        )
    }

    /// Build the incremental summary prompt.
    fn build_incremental_prompt(&self, messages: &[ChatMessage], existing_summary: &str) -> String {
        let mut new_content = Vec::new();

        for message in messages {
            if message.role != MessageRole::System {
                new_content.push(self.format_message_for_summary(message));
            }
        }

        format!(
            "EXISTING SUMMARY:\n{}\n\nNEW MESSAGES:\n{}\n\nUpdate the summary to include the new messages while preserving existing information.",
            existing_summary,
            new_content.join("\n\n---\n\n")
        )
    }

    /// Collect the streaming response from the LLM.
    async fn collect_response(
        &self,
        mut rx: mpsc::Receiver<StreamEvent>,
    ) -> Result<String, SummarizationError> {
        let mut text = String::new();

        while let Some(event) = rx.recv().await {
            match event {
                StreamEvent::TextDelta { text: chunk } => {
                    text.push_str(&chunk);
                }
                StreamEvent::Stop { .. } => break,
                StreamEvent::Error { message } => {
                    return Err(SummarizationError::Provider(message));
                }
                StreamEvent::ToolUse { .. } => {
                    // Summarization shouldn't use tools
                    warn!("summarization attempted to use tools");
                }
            }
        }

        Ok(text)
    }

    /// Parse the LLM response into a ConversationSummary.
    fn parse_summary_response(
        &self,
        response: &str,
    ) -> Result<ConversationSummary, SummarizationError> {
        // Clean up the response - remove markdown code blocks if present
        let cleaned = response
            .trim()
            .trim_start_matches("```json")
            .trim_start_matches("```")
            .trim_end_matches("```")
            .trim();

        // Parse JSON
        let value: serde_json::Value = serde_json::from_str(cleaned)
            .map_err(|e| SummarizationError::ParseError(format!("failed to parse JSON: {e}")))?;

        // Extract fields
        let topics = value
            .get("topics")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let decisions = value
            .get("decisions")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let pending_tasks = value
            .get("pending_tasks")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let key_facts = value
            .get("key_facts")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let narrative_summary = value
            .get("narrative_summary")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "Summary unavailable".to_string());

        Ok(ConversationSummary {
            topics,
            decisions,
            pending_tasks,
            key_facts,
            narrative_summary,
        })
    }

    /// Estimate token count for messages (rough approximation).
    pub fn estimate_message_tokens(&self, messages: &[ChatMessage]) -> usize {
        messages
            .iter()
            .map(|m| {
                let chars = m.content.len();
                // Rough estimate: 4 characters per token
                (chars as f64 / 4.0).ceil() as usize
            })
            .sum()
    }
}

/// Configuration for the conversation summarizer.
#[derive(Debug, Clone)]
pub struct SummarizerConfig {
    /// Maximum tokens for summary output
    pub max_summary_tokens: usize,
    /// System prompt for full summarization
    pub summary_system_prompt: String,
    /// System prompt for incremental summarization
    pub incremental_system_prompt: String,
    /// Timeout for summary generation
    pub timeout: Duration,
}

impl Default for SummarizerConfig {
    fn default() -> Self {
        Self {
            max_summary_tokens: DEFAULT_MAX_SUMMARY_TOKENS,
            summary_system_prompt: DEFAULT_SUMMARY_SYSTEM_PROMPT.to_string(),
            incremental_system_prompt: DEFAULT_INCREMENTAL_SUMMARY_SYSTEM_PROMPT.to_string(),
            timeout: Duration::from_secs(60),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::provider::{CompletionRequest, LlmProvider, StreamEvent};
    use async_trait::async_trait;
    use tokio::sync::mpsc;

    /// Mock provider for testing
    struct MockSummarizerProvider {
        response: String,
    }

    #[async_trait]
    impl LlmProvider for MockSummarizerProvider {
        async fn complete(
            &self,
            _request: CompletionRequest,
        ) -> Result<mpsc::Receiver<StreamEvent>, AgentError> {
            let (tx, rx) = mpsc::channel(64);
            let response = self.response.clone();
            tokio::spawn(async move {
                let _ = tx.send(StreamEvent::TextDelta { text: response }).await;
                let _ = tx
                    .send(StreamEvent::Stop {
                        reason: StopReason::EndTurn,
                        usage: TokenUsage::default(),
                    })
                    .await;
            });
            Ok(rx)
        }
    }

    fn create_test_messages() -> Vec<ChatMessage> {
        vec![
            ChatMessage::user("test-session-1", "I need help with my Rust project"),
            ChatMessage::assistant("test-session-1", "I'd be happy to help! What specifically do you need assistance with?"),
            ChatMessage::user("test-session-1", "I'm working on a CLI tool for my AI agent and need to implement a command system"),
            ChatMessage::tool("test-session-1", "time", "tool-1", "Current time is 10:30 AM"),
            ChatMessage::assistant("test-session-1", "Great! A command system for a CLI tool is a common pattern. Let me help you design one."),
        ]
    }

    #[tokio::test]
    async fn test_summarize_empty_messages() {
        let provider = Arc::new(MockSummarizerProvider {
            response: r#"{"topics": [], "decisions": [], "pending_tasks": [], "key_facts": [], "narrative_summary": "Empty"}"#.to_string(),
        });
        let summarizer = ConversationSummarizer::new(provider);

        let result = summarizer.summarize(&[]).await;
        assert!(result.is_err());
        assert!(matches!(result, Err(SummarizationError::NoMessages)));
    }

    #[tokio::test]
    async fn test_summarize_conversation() {
        let json_response = r#"{
            "topics": ["Rust CLI development", "command system design"],
            "decisions": [],
            "pending_tasks": ["implement command system"],
            "key_facts": ["user is working on an AI agent CLI tool"],
            "narrative_summary": "User is working on a Rust CLI tool for their AI agent and needs help implementing a command system."
        }"#;

        let provider = Arc::new(MockSummarizerProvider {
            response: json_response.to_string(),
        });
        let summarizer = ConversationSummarizer::new(provider);

        let messages = create_test_messages();
        let result = summarizer.summarize(&messages).await;

        assert!(result.is_ok());
        let summary = result.unwrap();
        assert_eq!(summary.topics.len(), 2);
        assert!(summary
            .pending_tasks
            .contains(&"implement command system".to_string()));
    }

    #[tokio::test]
    async fn test_parse_summary_response() {
        let json_response = r#"{
            "topics": ["topic1", "topic2"],
            "decisions": ["decision1"],
            "pending_tasks": ["task1", "task2"],
            "key_facts": ["fact1"],
            "narrative_summary": "Test summary"
        }"#;

        let provider = Arc::new(MockSummarizerProvider {
            response: json_response.to_string(),
        });
        let summarizer = ConversationSummarizer::new(provider);

        let result = summarizer.parse_summary_response(json_response);
        assert!(result.is_ok());

        let summary = result.unwrap();
        assert_eq!(summary.topics.len(), 2);
        assert_eq!(summary.decisions.len(), 1);
        assert_eq!(summary.pending_tasks.len(), 2);
        assert_eq!(summary.key_facts.len(), 1);
        assert_eq!(summary.narrative_summary, "Test summary");
    }

    #[tokio::test]
    async fn test_parse_summary_with_code_blocks() {
        let json_response = r#"```json
{
    "topics": ["topic1"],
    "decisions": [],
    "pending_tasks": [],
    "key_facts": [],
    "narrative_summary": "Summary with code blocks"
}
```"#;

        let provider = Arc::new(MockSummarizerProvider {
            response: json_response.to_string(),
        });
        let summarizer = ConversationSummarizer::new(provider);

        let result = summarizer.parse_summary_response(json_response);
        assert!(result.is_ok());

        let summary = result.unwrap();
        assert_eq!(summary.topics.len(), 1);
        assert_eq!(summary.narrative_summary, "Summary with code blocks");
    }

    #[tokio::test]
    async fn test_estimate_message_tokens() {
        let provider = Arc::new(MockSummarizerProvider {
            response: "".to_string(),
        });
        let summarizer = ConversationSummarizer::new(provider);

        let messages = create_test_messages();
        let tokens = summarizer.estimate_message_tokens(&messages);

        // Each message has ~20-50 chars, so estimate is rough
        assert!(tokens > 0);
    }

    #[test]
    fn test_conversation_summary_storage_roundtrip() {
        let original = ConversationSummary {
            topics: vec!["Rust".to_string(), "CLI".to_string()],
            decisions: vec!["Use clap for CLI".to_string()],
            pending_tasks: vec!["Implement commands".to_string()],
            key_facts: vec!["User likes async".to_string()],
            narrative_summary: "Discussed Rust CLI development".to_string(),
        };

        let storage_string = original.to_storage_string();
        let recovered = ConversationSummary::from_storage_string(&storage_string);

        assert_eq!(recovered.topics, original.topics);
        assert_eq!(recovered.decisions, original.decisions);
        assert_eq!(recovered.pending_tasks, original.pending_tasks);
        assert_eq!(recovered.key_facts, original.key_facts);
        assert_eq!(recovered.narrative_summary, original.narrative_summary);
    }
}
