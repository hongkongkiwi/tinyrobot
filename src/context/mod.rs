//! Context Injection System (ClawdBoost)
//!
//! Provides context augmentation for AI agents with:
//! - Dynamic context injection based on rules
//! - Context templates for common scenarios
//! - Memory-aware context enrichment
//! - Session context preservation
//! - Token-aware context truncation

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, error, info};

use crate::context::truncation::{
    TokenAwareTruncator, TokenCounter, TruncationError, TruncatorConfig,
};

/// Token truncation module
pub mod truncation;

/// Context injection types
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ContextItem {
    /// Static text
    Text {
        content: String,
        priority: i32,
        #[serde(default)]
        importance: Option<f64>,
    },
    /// Template with variables
    Template {
        template: String,
        variables: HashMap<String, serde_json::Value>,
        priority: i32,
        #[serde(default)]
        importance: Option<f64>,
    },
    /// Memory query result
    Memory {
        query: String,
        max_results: usize,
        min_similarity: f32,
        #[serde(default)]
        importance: Option<f64>,
    },
    /// Channel state
    ChannelState {
        channel_id: String,
        include_history: bool,
        #[serde(default)]
        importance: Option<f64>,
    },
    /// Tool result reference
    ToolResult {
        tool_name: String,
        session_key: String,
        #[serde(default)]
        importance: Option<f64>,
    },
    /// Time-based context
    TimeContext {
        include_time: bool,
        include_date: bool,
        include_timezone: bool,
        #[serde(default)]
        importance: Option<f64>,
    },
}

impl ContextItem {
    /// Get the text content of this context item.
    pub fn to_text(&self) -> String {
        match self {
            ContextItem::Text { content, .. } => content.clone(),
            ContextItem::Template {
                template,
                variables,
                ..
            } => {
                let mut result = template.clone();
                for (key, value) in variables {
                    let placeholder = format!("{{{}}}", key);
                    let value_str = value.to_string();
                    result = result.replace(&placeholder, &value_str);
                }
                result
            }
            _ => String::new(),
        }
    }

    /// Get the priority of this item.
    pub fn priority(&self) -> i32 {
        match self {
            ContextItem::Text { priority, .. } => *priority,
            ContextItem::Template { priority, .. } => *priority,
            ContextItem::Memory { .. } => 0,
            ContextItem::ChannelState { .. } => 0,
            ContextItem::ToolResult { .. } => 10,
            ContextItem::TimeContext { .. } => 0,
        }
    }

    /// Get the importance score, calculating from priority if not set.
    pub fn importance_score(&self) -> f64 {
        match self {
            ContextItem::Text { importance, .. } => importance.unwrap_or(0.5),
            ContextItem::Template { importance, .. } => importance.unwrap_or(0.5),
            ContextItem::Memory { importance, .. } => importance.unwrap_or(0.6),
            ContextItem::ChannelState { importance, .. } => importance.unwrap_or(0.4),
            ContextItem::ToolResult { importance, .. } => importance.unwrap_or(0.8),
            ContextItem::TimeContext { importance, .. } => importance.unwrap_or(0.3),
        }
    }

    /// Set the importance score.
    pub fn with_importance(mut self, importance: f64) -> Self {
        match &mut self {
            ContextItem::Text {
                importance: imp, ..
            }
            | ContextItem::Template {
                importance: imp, ..
            }
            | ContextItem::Memory {
                importance: imp, ..
            }
            | ContextItem::ChannelState {
                importance: imp, ..
            }
            | ContextItem::ToolResult {
                importance: imp, ..
            }
            | ContextItem::TimeContext {
                importance: imp, ..
            } => {
                *imp = Some(importance.clamp(0.0, 1.0));
            }
        }
        self
    }

    /// Get the position of this item for ordering.
    pub fn position(&self) -> usize {
        // Items without explicit position are sorted by their priority
        // and creation order. This is a simple default implementation.
        match self {
            ContextItem::Text { .. } => 0,
            ContextItem::Template { .. } => 1,
            ContextItem::Memory { .. } => 2,
            ContextItem::ChannelState { .. } => 3,
            ContextItem::ToolResult { .. } => 4,
            ContextItem::TimeContext { .. } => 5,
        }
    }

    /// Create a text item with high importance for tool results.
    pub fn tool_result(tool_name: String, session_key: String) -> Self {
        ContextItem::ToolResult {
            tool_name,
            session_key,
            importance: Some(0.8),
        }
    }

    /// Create a text item with medium importance for memory queries.
    pub fn memory_query(query: String, max_results: usize, min_similarity: f32) -> Self {
        ContextItem::Memory {
            query,
            max_results,
            min_similarity,
            importance: Some(0.6),
        }
    }
}

/// Context injection rule
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextRule {
    /// Unique rule ID
    pub id: String,
    /// Rule name
    pub name: String,
    /// When to apply this rule
    pub trigger: ContextTrigger,
    /// Items to inject
    pub items: Vec<ContextItem>,
    /// Whether rule is enabled
    pub enabled: bool,
    /// Priority (higher = applied first)
    pub priority: i32,
}

/// Context triggers
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "trigger_type")]
pub enum ContextTrigger {
    /// Always apply
    Always,
    /// Match tool name
    ToolCall { tool_name: String },
    /// Match tool names (any)
    ToolCallAny { tool_names: Vec<String> },
    /// Match channel
    Channel { channel_id: String },
    /// Match session prefix
    SessionPrefix { prefix: String },
    /// Time-based trigger
    Time { cron: String },
    /// Custom condition
    Condition { expression: String },
}

/// Context bundle - the final injected context
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContextBundle {
    /// Items in this bundle
    pub items: Vec<ContextItem>,
    /// Total text length
    pub total_length: usize,
    /// Total token count
    pub total_tokens: usize,
    /// Metadata
    pub metadata: HashMap<String, serde_json::Value>,
}

impl ContextBundle {
    /// Create an empty bundle
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an item
    pub fn add_item(&mut self, item: ContextItem) {
        self.items.push(item);
    }

    /// Build final text from items
    pub fn to_text(&self) -> String {
        self.items
            .iter()
            .filter_map(|item| match item {
                ContextItem::Text { content, .. } => Some(content.clone()),
                ContextItem::Template {
                    template,
                    variables,
                    ..
                } => Some(render_template(template, variables)),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Calculate total length (characters)
    pub fn calculate_length(&mut self) {
        self.total_length = self.to_text().len();
    }

    /// Calculate token count using the provided counter.
    pub async fn calculate_tokens<C: TokenCounter>(
        &mut self,
        counter: &C,
    ) -> Result<(), TruncationError> {
        let mut tokens = 0;
        for item in &self.items {
            tokens += counter.count_context_item(item).await?;
        }
        self.total_tokens = tokens;
        Ok(())
    }

    /// Check if bundle exceeds token limit
    pub fn exceeds_token_limit(&self, max_tokens: usize) -> bool {
        self.total_tokens > max_tokens
    }
}

/// Render a template with variables
fn render_template(template: &str, variables: &HashMap<String, serde_json::Value>) -> String {
    let mut result = template.to_string();
    for (key, value) in variables {
        let placeholder = format!("{{{}}}", key);
        let value_str = value.to_string();
        result = result.replace(&placeholder, &value_str);
    }
    result
}

/// Context injection engine
#[derive(Debug)]
pub struct ContextEngine {
    /// Registered rules
    rules: RwLock<HashMap<String, ContextRule>>,
    /// Active context bundles by session
    sessions: RwLock<HashMap<String, ContextBundle>>,
    /// Global context items
    global_items: RwLock<Vec<ContextItem>>,
    /// Configuration
    config: ContextConfig,
    /// Token-aware truncator
    truncator: Option<TokenAwareTruncator>,
}

/// Context engine configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextConfig {
    /// Maximum context length (in characters, deprecated, use max_tokens)
    pub max_context_length: usize,
    /// Maximum context tokens
    pub max_tokens: usize,
    /// Default priority for rules
    pub default_priority: i32,
    /// Enable rule auto-discovery
    pub auto_discover: bool,
    /// Paths to scan for rule files
    pub rule_paths: Vec<String>,
    /// Number of recent items to always preserve
    pub preserve_recent: usize,
    /// Minimum importance threshold for dropping items
    pub min_importance_threshold: f64,
    /// Enable token-aware truncation
    pub enable_token_aware_truncation: bool,
    /// Enable summarization for truncated content
    pub enable_summarization: bool,
}

impl Default for ContextConfig {
    fn default() -> Self {
        Self {
            max_context_length: 8192,
            max_tokens: 8192,
            default_priority: 0,
            auto_discover: false,
            rule_paths: vec!["~/.tinyrobot/context_rules".to_string()],
            preserve_recent: 10,
            min_importance_threshold: 0.2,
            enable_token_aware_truncation: true,
            enable_summarization: true,
        }
    }
}

impl ContextEngine {
    /// Create a new context engine
    pub fn new(config: Option<ContextConfig>) -> Arc<Self> {
        let config = config.unwrap_or_default();
        let truncator = if config.enable_token_aware_truncation {
            let truncator_config = TruncatorConfig {
                max_tokens: config.max_tokens,
                preserve_recent: config.preserve_recent,
                min_importance_threshold: config.min_importance_threshold,
                enable_summarization: config.enable_summarization,
                ..Default::default()
            };
            // Create with a default token counter; can be set later with set_token_counter
            let token_counter = Arc::new(truncation::WhitespaceTokenCounter::default());
            Some(TokenAwareTruncator::with_config(
                truncator_config,
                token_counter,
            ))
        } else {
            None
        };

        Arc::new(Self {
            rules: RwLock::new(HashMap::new()),
            sessions: RwLock::new(HashMap::new()),
            global_items: RwLock::new(Vec::new()),
            config: config.clone(),
            truncator,
        })
    }

    /// Set a custom token counter for the truncator.
    pub fn set_token_counter(&mut self, token_counter: Arc<dyn TokenCounter>) {
        if let Some(ref mut truncator) = self.truncator {
            let config = TruncatorConfig {
                max_tokens: self.config.max_tokens,
                preserve_recent: self.config.preserve_recent,
                min_importance_threshold: self.config.min_importance_threshold,
                enable_summarization: self.config.enable_summarization,
                ..Default::default()
            };
            *truncator = TokenAwareTruncator::with_config(config, token_counter);
        }
    }

    /// Get the current token count.
    pub async fn get_token_count(&self, items: &[ContextItem]) -> Result<usize, TruncationError> {
        if let Some(ref truncator) = self.truncator {
            let mut total = 0;
            for item in items {
                total += truncator.token_counter().count_context_item(item).await?;
            }
            Ok(total)
        } else {
            // Fallback to character-based estimation
            let text: String = items.iter().map(|i| i.to_text()).collect();
            Ok((text.len() as f64 / 4.0).ceil() as usize)
        }
    }

    /// Register a rule
    pub async fn register_rule(&self, rule: ContextRule) {
        let rule_id = rule.id.clone();
        let mut rules = self.rules.write().await;
        rules.insert(rule_id.clone(), rule);
        debug!("Registered context rule: {}", rule_id);
    }

    /// Unregister a rule
    pub async fn unregister_rule(&self, rule_id: &str) -> Option<ContextRule> {
        let mut rules = self.rules.write().await;
        rules.remove(rule_id)
    }

    /// Add a global context item
    pub async fn add_global_item(&self, item: ContextItem) {
        let mut items = self.global_items.write().await;
        items.push(item);
    }

    /// Clear global items
    pub async fn clear_global_items(&self) {
        let mut items = self.global_items.write().await;
        items.clear();
    }

    /// Get context for a session
    pub async fn get_context(&self, session_key: &str, trigger: &ContextTrigger) -> ContextBundle {
        let mut bundle = ContextBundle::new();

        // Add global items
        let global = self.global_items.read().await;
        for item in global.iter() {
            bundle.add_item(item.clone());
        }

        // Apply matching rules
        let rules = self.rules.read().await;
        let mut matching_rules: Vec<&ContextRule> = rules
            .values()
            .filter(|rule| rule.enabled && self.matches_trigger(trigger, &rule.trigger))
            .collect();

        // Sort by priority (higher first)
        matching_rules.sort_by(|a, b| b.priority.cmp(&a.priority));

        for rule in matching_rules {
            for item in &rule.items {
                bundle.add_item(item.clone());
            }
        }

        // Load session-specific context
        let sessions = self.sessions.read().await;
        if let Some(session_bundle) = sessions.get(session_key) {
            for item in &session_bundle.items {
                bundle.add_item(item.clone());
            }
        }

        bundle.calculate_length();

        // Truncate if necessary
        if bundle.total_length > self.config.max_context_length {
            // Keep higher priority items
            let mut items = bundle.items;
            items.truncate(self.config.max_context_length);
            bundle.items = items;
            bundle.total_length = self.config.max_context_length;
        }

        bundle
    }

    /// Check if trigger matches rule condition
    fn matches_trigger(&self, trigger: &ContextTrigger, rule_trigger: &ContextTrigger) -> bool {
        match rule_trigger {
            ContextTrigger::Always => true,
            ContextTrigger::ToolCall { tool_name } => {
                if let ContextTrigger::ToolCall { tool_name: t } = trigger {
                    tool_name == t
                } else {
                    false
                }
            }
            ContextTrigger::ToolCallAny { tool_names } => {
                if let ContextTrigger::ToolCall { tool_name } = trigger {
                    tool_names.contains(tool_name)
                } else {
                    false
                }
            }
            ContextTrigger::Channel { channel_id } => {
                if let ContextTrigger::Channel { channel_id: c } = trigger {
                    channel_id == c
                } else {
                    false
                }
            }
            ContextTrigger::SessionPrefix { prefix: _ } => {
                if let ContextTrigger::SessionPrefix { prefix: _p } = trigger {
                    // This requires knowing the session key, which should be passed separately
                    // For now, we'll handle this case differently
                    false
                } else {
                    false
                }
            }
            _ => false, // Time and Condition triggers need special handling
        }
    }

    /// Set session-specific context
    pub async fn set_session_context(&self, session_key: &str, items: Vec<ContextItem>) {
        let mut sessions = self.sessions.write().await;
        let mut bundle = ContextBundle::new();
        for item in items {
            bundle.add_item(item);
        }
        bundle.calculate_length();
        sessions.insert(session_key.to_string(), bundle);
    }

    /// Clear session context
    pub async fn clear_session_context(&self, session_key: &str) {
        let mut sessions = self.sessions.write().await;
        sessions.remove(session_key);
    }

    /// List all rules
    pub async fn list_rules(&self) -> Vec<ContextRule> {
        self.rules.read().await.values().cloned().collect()
    }

    /// Get rule by ID
    pub async fn get_rule(&self, rule_id: &str) -> Option<ContextRule> {
        self.rules.read().await.get(rule_id).cloned()
    }
}

/// Predefined context templates
pub mod templates {
    use super::*;

    /// Default system prompt template
    pub fn system_prompt(system_name: &str, capabilities: &[&str]) -> ContextItem {
        let capabilities_str = capabilities.join("\n  - ");
        ContextItem::Text {
            content: format!(
                "You are {}, an AI assistant. Your capabilities include:\n  - {}",
                system_name, capabilities_str
            ),
            priority: 100,
            importance: Some(1.0),
        }
    }

    /// Time context template
    pub fn time_context(_timezone: &str) -> ContextItem {
        ContextItem::TimeContext {
            include_time: true,
            include_date: true,
            include_timezone: true,
            importance: None,
        }
    }

    /// Channel context template
    pub fn channel_context(channel_id: &str, include_history: bool) -> ContextItem {
        ContextItem::ChannelState {
            channel_id: channel_id.to_string(),
            include_history,
            importance: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_context_bundle_creation() {
        let mut bundle = ContextBundle::new();
        bundle.add_item(ContextItem::Text {
            content: "Hello".to_string(),
            priority: 1,
            importance: None,
        });
        assert_eq!(bundle.items.len(), 1);
    }

    #[test]
    fn test_context_bundle_to_text() {
        let mut bundle = ContextBundle::new();
        bundle.add_item(ContextItem::Text {
            content: "Hello".to_string(),
            priority: 1,
            importance: None,
        });
        bundle.add_item(ContextItem::Text {
            content: "World".to_string(),
            priority: 1,
            importance: None,
        });

        let text = bundle.to_text();
        assert_eq!(text, "Hello\n\nWorld");
    }

    #[test]
    fn test_template_rendering() {
        let variables: HashMap<String, serde_json::Value> = [
            ("name".to_string(), serde_json::json!("John")),
            ("age".to_string(), serde_json::json!(25)),
        ]
        .iter()
        .cloned()
        .collect();

        let template = "Hello {name}, you are {age} years old";
        let result = render_template(template, &variables);
        assert_eq!(result, "Hello John, you are 25 years old");
    }

    #[test]
    fn test_context_rule_serialization() {
        let rule = ContextRule {
            id: "test-rule".to_string(),
            name: "Test Rule".to_string(),
            trigger: ContextTrigger::ToolCall {
                tool_name: "time".to_string(),
            },
            items: vec![ContextItem::Text {
                content: "Current time context".to_string(),
                priority: 1,
                importance: None,
            }],
            enabled: true,
            priority: 10,
        };

        let json = serde_json::to_string(&rule).unwrap();
        assert!(json.contains("test-rule"));
        assert!(json.contains("tool_call"));
    }
}
