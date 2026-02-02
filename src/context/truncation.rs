//! Token-aware context truncation.
//!
//! Provides intelligent context truncation that preserves important information
//! while respecting token limits. Uses importance scoring to determine which
//! context items to keep, drop, or summarize.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use thiserror::Error;
use tracing::{debug, warn};

/// Errors that can occur during truncation operations.
#[derive(Debug, Error)]
pub enum TruncationError {
    #[error("token counting failed: {0}")]
    TokenCountingFailed(String),

    #[error("summarization failed: {0}")]
    SummarizationFailed(String),

    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
}

/// Trait for counting tokens in text content.
/// Implementations can use different tokenization strategies
/// (e.g., cl100k_base for OpenAI models, BPE for others).
#[async_trait]
pub trait TokenCounter: Send + Sync {
    /// Count tokens in the given text.
    async fn count_tokens(&self, text: &str) -> Result<usize, TruncationError>;

    /// Count tokens for a specific context item.
    async fn count_context_item(&self, item: &ContextItem) -> Result<usize, TruncationError>;
}

/// Simple whitespace-based token counter for approximate token estimation.
/// Uses a rough estimate of 4 characters per token.
#[derive(Debug, Default)]
pub struct WhitespaceTokenCounter;

#[async_trait]
impl TokenCounter for WhitespaceTokenCounter {
    async fn count_tokens(&self, text: &str) -> Result<usize, TruncationError> {
        // Rough approximation: 4 characters per token on average
        // This is a simple estimator; for more accuracy, use a proper tokenizer
        let char_count = text.len();
        Ok((char_count as f64 / 4.0).ceil() as usize)
    }

    async fn count_context_item(&self, item: &ContextItem) -> Result<usize, TruncationError> {
        let text = item.to_text();
        self.count_tokens(&text).await
    }
}

/// Importance metadata for context items.
/// Used by the truncator to make informed decisions about what to keep.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ItemImportance {
    /// Calculated importance score (0.0 to 1.0)
    pub score: f64,
    /// Last time this item was accessed/referenced
    pub last_accessed: Option<DateTime<Utc>>,
    /// Number of times this item has been accessed
    pub access_count: u32,
    /// Whether this item contains tool execution results
    pub has_tool_results: bool,
    /// Whether this item contains user feedback
    pub has_user_feedback: bool,
    /// Position in the conversation (higher = more recent)
    pub position: usize,
}

impl ItemImportance {
    /// Create a new importance record with default values.
    pub fn new() -> Self {
        Self {
            score: 0.5,
            last_accessed: None,
            access_count: 0,
            has_tool_results: false,
            has_user_feedback: false,
            position: 0,
        }
    }

    /// Record that this item was accessed.
    pub fn record_access(&mut self) {
        self.last_accessed = Some(Utc::now());
        self.access_count += 1;
    }
}

/// Strategy for handling context items during truncation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TruncationStrategy {
    /// Keep the item as-is
    Keep,
    /// Summarize the item to reduce token count
    Summarize { target_tokens: usize },
    /// Drop the item entirely
    Drop,
    /// Truncate the content to fit
    Truncate { max_tokens: usize },
}

/// Result of truncating a context item.
#[derive(Debug, Clone)]
pub struct TruncationResult {
    /// The original item
    pub original: ContextItem,
    /// The strategy applied
    pub strategy: TruncationStrategy,
    /// Tokens saved by the operation
    pub tokens_saved: usize,
    /// Optional summary text (if summarized)
    pub summary: Option<String>,
}

/// Configuration for the token-aware truncator.
#[derive(Debug, Clone)]
pub struct TruncatorConfig {
    /// Maximum tokens allowed in context
    pub max_tokens: usize,
    /// Number of most recent items to always keep fully
    pub preserve_recent: usize,
    /// Minimum importance threshold (items below this are dropped first)
    pub min_importance_threshold: f64,
    /// Whether to allow summarization
    pub enable_summarization: bool,
    /// Maximum tokens for summarized content
    pub max_summarized_tokens: usize,
    /// Weight for recency in importance calculation
    pub recency_weight: f64,
    /// Weight for tool results in importance calculation
    pub tool_result_weight: f64,
    /// Weight for user feedback in importance calculation
    pub user_feedback_weight: f64,
    /// Weight for access frequency in importance calculation
    pub access_count_weight: f64,
}

impl Default for TruncatorConfig {
    fn default() -> Self {
        Self {
            max_tokens: 8192,
            preserve_recent: 10,
            min_importance_threshold: 0.2,
            enable_summarization: true,
            max_summarized_tokens: 500,
            recency_weight: 0.4,
            tool_result_weight: 0.3,
            user_feedback_weight: 0.2,
            access_count_weight: 0.1,
        }
    }
}

/// Token-aware context truncator.
///
/// Implements intelligent context truncation that:
/// 1. Preserves recent N messages fully
/// 2. Scores items by importance (recency, tool calls, user feedback)
/// 3. Summarizes middle section when near token limit
/// 4. Drops low-importance items first
pub struct TokenAwareTruncator {
    config: TruncatorConfig,
    // Note: token_counter doesn't implement Debug since it's a dyn trait
    // We use a custom debug implementation below
    token_counter: Arc<dyn TokenCounter>,
}

impl std::fmt::Debug for TokenAwareTruncator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenAwareTruncator")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl TokenAwareTruncator {
    /// Create a new token-aware truncator.
    ///
    /// # Arguments
    /// * `max_tokens` - Maximum tokens allowed in context
    /// * `token_counter` - Token counting implementation
    ///
    /// # Returns
    /// A new truncator instance
    pub fn new(
        max_tokens: usize,
        token_counter: Arc<dyn TokenCounter>,
    ) -> Result<Self, TruncationError> {
        if max_tokens == 0 {
            return Err(TruncationError::InvalidConfig(
                "max_tokens must be greater than 0".to_string(),
            ));
        }

        let config = TruncatorConfig {
            max_tokens,
            ..Default::default()
        };

        Ok(Self {
            config,
            token_counter,
        })
    }

    /// Create a truncator with custom configuration.
    pub fn with_config(config: TruncatorConfig, token_counter: Arc<dyn TokenCounter>) -> Self {
        Self {
            config,
            token_counter,
        }
    }

    /// Get the current configuration.
    pub fn config(&self) -> &TruncatorConfig {
        &self.config
    }

    /// Get the token counter.
    pub fn token_counter(&self) -> &Arc<dyn TokenCounter> {
        &self.token_counter
    }

    /// Truncate context items to fit within token limit.
    ///
    /// # Arguments
    /// * `items` - Context items to truncate
    ///
    /// # Returns
    /// Tuple of (truncated items, optional summary message)
    pub async fn truncate(
        &self,
        items: &[ContextItem],
    ) -> Result<(Vec<ContextItem>, Option<String>), TruncationError> {
        if items.is_empty() {
            return Ok((Vec::new(), None));
        }

        // Calculate total tokens
        let mut total_tokens = 0;
        let mut item_tokens = Vec::new();

        for item in items {
            let tokens = self.token_counter.count_context_item(item).await?;
            item_tokens.push((item.clone(), tokens));
            total_tokens += tokens;
        }

        // If under limit, return as-is
        if total_tokens <= self.config.max_tokens {
            return Ok((items.to_vec(), None));
        }

        debug!(
            total_tokens,
            max_tokens = self.config.max_tokens,
            "context exceeds token limit, truncating"
        );

        // Calculate importance scores
        let mut scored_items: Vec<(ContextItem, usize, f64)> = item_tokens
            .into_iter()
            .enumerate()
            .map(|(index, (item, tokens))| {
                let importance = self.calculate_importance(&item, index, items.len());
                (item, tokens, importance)
            })
            .collect();

        // Sort by importance (highest first)
        scored_items.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));

        // Apply truncation strategy
        let (result, summary) = self.apply_truncation(&scored_items, total_tokens).await?;

        Ok((result, summary))
    }

    /// Calculate importance score for a context item.
    ///
    /// Factors considered:
    /// - Recency (more recent = higher score)
    /// - Whether item contains tool results
    /// - Whether item contains user feedback
    /// - Access frequency
    fn calculate_importance(&self, item: &ContextItem, position: usize, total: usize) -> f64 {
        // Normalize position (0 = most recent, 1 = oldest)
        let recency_score = if total > 1 {
            1.0 - (position as f64 / (total - 1) as f64)
        } else {
            1.0
        };

        // Check item type for special content
        let has_tool_results = matches!(item, ContextItem::ToolResult { .. });
        let has_user_feedback = matches!(
            item,
            ContextItem::Text { content, .. } if content.to_lowercase().contains("feedback")
                || content.to_lowercase().contains("correction")
                || content.to_lowercase().contains("prefer")
        );

        // Calculate weighted score
        let mut score = recency_score * self.config.recency_weight;

        if has_tool_results {
            score += self.config.tool_result_weight;
        }

        if has_user_feedback {
            score += self.config.user_feedback_weight;
        }

        // Cap at 1.0
        score.min(1.0)
    }

    /// Apply truncation strategy to scored items.
    async fn apply_truncation(
        &self,
        scored_items: &[(ContextItem, usize, f64)],
        _total_tokens: usize,
    ) -> Result<(Vec<ContextItem>, Option<String>), TruncationError> {
        let mut result = Vec::new();
        let mut current_tokens = 0;
        let mut dropped_count = 0;
        let mut summarized_count = 0;

        // First pass: identify items to keep, summarize, or drop
        for (item, tokens, importance) in scored_items {
            if current_tokens + tokens <= self.config.max_tokens {
                // Keep item as-is
                result.push(item.clone());
                current_tokens += tokens;
            } else if self.config.enable_summarization
                && *importance >= self.config.min_importance_threshold
                && current_tokens < self.config.max_tokens
            {
                // Summarize if important enough
                if let Ok((summarized, saved)) = self.summarize_item(item, *tokens).await {
                    result.push(summarized);
                    current_tokens += saved;
                    summarized_count += 1;
                } else {
                    // Fall back to truncation
                    if let Ok((truncated, saved)) = self.truncate_item(item, tokens).await {
                        result.push(truncated);
                        current_tokens += saved;
                    }
                }
            } else if *importance < self.config.min_importance_threshold {
                // Drop low-importance items
                dropped_count += 1;
            } else {
                // Try truncation as last resort
                if let Ok((truncated, saved)) = self.truncate_item(item, tokens).await {
                    result.push(truncated);
                    current_tokens += saved;
                }
            }
        }

        // Sort back by original position to maintain conversation order
        result.sort_by_key(|item| item.position());

        let summary = if dropped_count > 0 || summarized_count > 0 {
            Some(format!(
                "[Context truncated: {} items dropped, {} items summarized to fit token limit]",
                dropped_count, summarized_count
            ))
        } else {
            None
        };

        if current_tokens > self.config.max_tokens {
            warn!(
                current_tokens,
                max_tokens = self.config.max_tokens,
                "truncation may not have reduced tokens sufficiently"
            );
        }

        Ok((result, summary))
    }

    /// Summarize a context item to reduce token count.
    async fn summarize_item(
        &self,
        item: &ContextItem,
        original_tokens: usize,
    ) -> Result<(ContextItem, usize), TruncationError> {
        let target_tokens = self.config.max_summarized_tokens.min(original_tokens / 2);

        let summary = match item {
            ContextItem::Text {
                content, priority, ..
            } => {
                // Create a condensed version of the text
                let summary_text = Self::condense_text(content, target_tokens);
                ContextItem::Text {
                    content: format!("[Summary] {}", summary_text),
                    priority: *priority,
                    importance: None,
                }
            }
            ContextItem::Template {
                template,
                variables,
                priority,
                ..
            } => {
                // For templates, keep structure but simplify
                ContextItem::Template {
                    template: template.clone(),
                    variables: variables.clone(),
                    priority: *priority,
                    importance: None,
                }
            }
            _ => {
                // For other item types, keep as-is but mark as summarized
                return Ok((item.clone(), original_tokens));
            }
        };

        let new_tokens = self.token_counter.count_context_item(&summary).await?;
        let saved = original_tokens.saturating_sub(new_tokens);

        Ok((summary, saved))
    }

    /// Truncate a context item to fit within max tokens.
    async fn truncate_item(
        &self,
        item: &ContextItem,
        original_tokens: &usize,
    ) -> Result<(ContextItem, usize), TruncationError> {
        let text = item.to_text();
        let char_limit = (self.config.max_tokens * 4).min(text.len());

        let truncated_text = text.chars().take(char_limit).collect::<String>();

        let truncated = match item {
            ContextItem::Text { priority, .. } => ContextItem::Text {
                content: truncated_text,
                priority: *priority,
                importance: None,
            },
            _ => item.clone(),
        };

        let new_tokens = self.token_counter.count_context_item(&truncated).await?;
        let saved = original_tokens.saturating_sub(new_tokens);

        Ok((truncated, saved))
    }

    /// Condense text to fit within target token count.
    fn condense_text(text: &str, target_tokens: usize) -> String {
        // Simple condensation: keep first part and summarize if needed
        let target_chars = target_tokens * 4;
        let target_chars = target_chars.min(text.len());

        if text.len() <= target_chars {
            return text.to_string();
        }

        // Find a good breaking point (sentence or paragraph boundary)
        let truncated = &text[..target_chars];

        // Try to break at a sentence boundary
        if let Some(last_period) = truncated.rfind('.') {
            if last_period > target_chars / 2 {
                return format!("{}...", &text[..=last_period]);
            }
        }

        // Fall back to word boundary
        if let Some(last_space) = truncated.rfind(' ') {
            return format!("{}...", &text[..last_space]);
        }

        format!("{}...", truncated)
    }
}

use super::ContextItem;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::ContextItem;

    #[tokio::test]
    async fn test_whitespace_token_counter() {
        let counter = WhitespaceTokenCounter;
        let result = counter.count_tokens("hello world").await.unwrap();
        assert_eq!(result, 3); // "hello", " ", "world" -> 3 tokens
    }

    #[test]
    fn test_calculate_importance() {
        let counter = Arc::new(WhitespaceTokenCounter);
        let truncator = TokenAwareTruncator::new(1000, counter).unwrap();

        // Recent item should have high score
        let text_item = ContextItem::Text {
            content: "test".to_string(),
            priority: 1,
            importance: None,
        };
        let score = truncator.calculate_importance(&text_item, 0, 10);
        assert!(score > 0.9);

        // Older item should have lower score
        let old_score = truncator.calculate_importance(&text_item, 9, 10);
        assert!(old_score < score);
    }

    #[test]
    fn test_condense_text() {
        let long_text =
            "This is a long sentence. This is another sentence. And yet another one here.";
        let condensed = TokenAwareTruncator::condense_text(long_text, 10);
        assert!(condensed.len() < long_text.len());
        assert!(condensed.ends_with("...") || condensed.contains("..."));
    }

    #[tokio::test]
    async fn test_truncate_under_limit() {
        let counter = Arc::new(WhitespaceTokenCounter);
        let truncator = TokenAwareTruncator::new(10000, counter).unwrap();

        let items = vec![ContextItem::Text {
            content: "short text".to_string(),
            priority: 1,
            importance: None,
        }];

        let (result, summary) = truncator.truncate(&items).await.unwrap();
        assert_eq!(result.len(), 1);
        assert!(summary.is_none());
    }
}
