//! Per-agent configuration module
//!
//! Provides configuration management for individual agents including:
//! - Model selection and settings
//! - System prompt/identity
//! - Tool permissions
//! - Context management
//! - Rate limiting

use std::collections::HashSet;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use chrono::{DateTime, Utc};
use async_trait::async_trait;

/// Agent configuration ID
pub type AgentConfigId = String;

/// Model provider type
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ModelProvider {
    OpenAI,
    Anthropic,
    Google,
    Groq,
    Ollama,
    Local,
    Custom(String),
}

/// Model configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelConfig {
    /// Provider
    pub provider: ModelProvider,
    /// Model name (e.g., "gpt-4", "claude-3-opus-20240229")
    pub model: String,
    /// Temperature (0.0-2.0)
    pub temperature: f32,
    /// Max tokens
    pub max_tokens: Option<u32>,
    /// Top-p sampling
    pub top_p: Option<f32>,
    /// Frequency penalty
    pub frequency_penalty: Option<f32>,
    /// Presence penalty
    pub presence_penalty: Option<f32>,
    /// Stop sequences
    pub stop_sequences: Option<Vec<String>>,
    /// Response format (for JSON mode)
    pub response_format: Option<String>,
}

impl Default for ModelConfig {
    fn default() -> Self {
        Self {
            provider: ModelProvider::OpenAI,
            model: "gpt-4o".to_string(),
            temperature: 0.7,
            max_tokens: Some(4096),
            top_p: Some(1.0),
            frequency_penalty: None,
            presence_penalty: None,
            stop_sequences: None,
            response_format: None,
        }
    }
}

/// Agent context configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextConfig {
    /// Maximum conversation history to keep
    pub max_history_messages: u32,
    /// Maximum context tokens
    pub max_context_tokens: u32,
    /// Whether to summarize older messages
    pub enable_summarization: bool,
    /// Summarization trigger (number of messages)
    pub summarization_trigger: u32,
    /// Summary model (if different from main model)
    pub summary_model: Option<String>,
    /// System prompt
    pub system_prompt: String,
    /// Additional context files
    pub context_files: Vec<String>,
    /// Embedding model for semantic search
    pub embedding_model: Option<String>,
}

impl Default for ContextConfig {
    fn default() -> Self {
        Self {
            max_history_messages: 100,
            max_context_tokens: 128000,
            enable_summarization: true,
            summarization_trigger: 20,
            summary_model: None,
            system_prompt: "You are a helpful AI assistant.".to_string(),
            context_files: Vec::new(),
            embedding_model: None,
        }
    }
}

/// Tool permission configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolPermission {
    /// Tool name
    pub tool: String,
    /// Whether enabled
    pub enabled: bool,
    /// Maximum calls per minute
    pub max_calls_per_minute: Option<u32>,
    /// Maximum daily calls
    pub max_daily_calls: Option<u32>,
    /// Required approval for sensitive operations
    pub require_approval: bool,
    /// Custom parameters
    pub custom_params: serde_json::Value,
}

impl Default for ToolPermission {
    fn default() -> Self {
        Self {
            tool: String::new(),
            enabled: true,
            max_calls_per_minute: None,
            max_daily_calls: None,
            require_approval: false,
            custom_params: serde_json::json!({}),
        }
    }
}

/// Rate limiting configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RateLimitConfig {
    /// Messages per minute
    pub messages_per_minute: u32,
    /// Tokens per minute
    pub tokens_per_minute: u32,
    /// Concurrent requests
    pub concurrent_requests: u32,
    /// Burst size
    pub burst_size: u32,
    /// Cooldown period in seconds
    pub cooldown_seconds: u32,
}

impl Default for RateLimitConfig {
    fn default() -> Self {
        Self {
            messages_per_minute: 60,
            tokens_per_minute: 100000,
            concurrent_requests: 5,
            burst_size: 10,
            cooldown_seconds: 60,
        }
    }
}

/// Per-agent configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    /// Unique ID
    pub id: AgentConfigId,
    /// Human-readable name
    pub name: String,
    /// Description
    pub description: String,
    /// Model configuration
    pub model: ModelConfig,
    /// Context configuration
    pub context: ContextConfig,
    /// Tool permissions
    pub tools: Vec<ToolPermission>,
    /// Rate limiting
    pub rate_limit: RateLimitConfig,
    /// Voice settings
    pub voice: Option<VoiceConfig>,
    /// Whether active
    pub enabled: bool,
    /// Created timestamp
    pub created_at: DateTime<Utc>,
    /// Updated timestamp
    pub updated_at: DateTime<Utc>,
    /// Version for optimistic locking
    pub version: u64,
}

impl Default for AgentConfig {
    fn default() -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            name: String::new(),
            description: String::new(),
            model: ModelConfig::default(),
            context: ContextConfig::default(),
            tools: Vec::new(),
            rate_limit: RateLimitConfig::default(),
            voice: None,
            enabled: true,
            created_at: now,
            updated_at: now,
            version: 1,
        }
    }
}

impl AgentConfig {
    /// Create a new agent config
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            id: Uuid::new_v4().to_string(),
            description: String::new(),
            ..Default::default()
        }
    }

    /// Update timestamp and version
    pub fn touch(&mut self) {
        self.updated_at = Utc::now();
        self.version += 1;
    }

    /// Check if tool is allowed
    pub fn is_tool_allowed(&self, tool_name: &str) -> bool {
        self.tools
            .iter()
            .find(|t| t.tool == tool_name)
            .map(|t| t.enabled)
            .unwrap_or(true)
    }

    /// Get tool permission
    pub fn get_tool_permission(&self, tool_name: &str) -> Option<&ToolPermission> {
        self.tools.iter().find(|t| t.tool == tool_name)
    }

    /// Add or update tool permission
    pub fn set_tool_permission(&mut self, permission: ToolPermission) {
        if let Some(existing) = self.tools.iter_mut().find(|t| t.tool == permission.tool) {
            *existing = permission;
        } else {
            self.tools.push(permission);
        }
        self.touch();
    }

    /// Remove tool permission
    pub fn remove_tool_permission(&mut self, tool_name: &str) -> bool {
        let removed = self.tools.retain(|t| t.tool != tool_name);
        self.touch();
        !removed
    }

    /// Get enabled tools
    pub fn enabled_tools(&self) -> Vec<&str> {
        self.tools
            .iter()
            .filter(|t| t.enabled)
            .map(|t| t.tool.as_str())
            .collect()
    }
}

/// Voice configuration for agent
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceConfig {
    /// TTS engine
    pub tts_engine: String,
    /// STT engine
    pub stt_engine: String,
    /// Voice ID
    pub voice_id: String,
    /// Speech rate (0.5-2.0)
    pub speech_rate: f32,
    /// Pitch adjustment
    pub pitch: i32,
    /// Wake word
    pub wake_word: Option<String>,
    /// Hotword sensitivity
    pub hotword_sensitivity: f32,
    /// Enable continuous listening
    pub continuous_listening: bool,
    /// Silence timeout in seconds
    pub silence_timeout: u32,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            tts_engine: "browser".to_string(),
            stt_engine: "browser".to_string(),
            voice_id: "default".to_string(),
            speech_rate: 1.0,
            pitch: 0,
            wake_word: None,
            hotword_sensitivity: 0.7,
            continuous_listening: false,
            silence_timeout: 5,
        }
    }
}

/// Storage trait for agent configurations
#[async_trait]
pub trait AgentConfigStore: Send + Sync {
    /// Get all configurations
    async fn get_all(&self) -> Result<Vec<AgentConfig>, Box<dyn std::error::Error>>;

    /// Get configuration by ID
    async fn get(&self, id: &AgentConfigId) -> Result<Option<AgentConfig>, Box<dyn std::error::Error>>;

    /// Get configuration by name
    async fn get_by_name(&self, name: &str) -> Result<Option<AgentConfig>, Box<dyn std::error::Error>>;

    /// Create or update configuration
    async fn save(&mut self, config: &AgentConfig) -> Result<(), Box<dyn std::error::Error>>;

    /// Delete configuration
    async fn delete(&self, id: &AgentConfigId) -> Result<(), Box<dyn std::error::Error>>;

    /// Check if name exists
    async fn exists(&self, name: &str, exclude_id: Option<&AgentConfigId>) -> Result<bool, Box<dyn std::error::Error>>;

    /// Clone configuration
    async fn clone(&self, id: &AgentConfigId, new_name: &str) -> Result<AgentConfig, Box<dyn std::error::Error>>;

    /// Export configurations
    async fn export(&self) -> Result<Vec<AgentConfig>, Box<dyn std::error::Error>>;

    /// Import configurations
    async fn import(&mut self, configs: &[AgentConfig]) -> Result<(), Box<dyn std::error::Error>>;
}

/// In-memory agent config store
#[derive(Default)]
pub struct InMemoryAgentConfigStore {
    configs: std::sync::Mutex<std::collections::HashMap<AgentConfigId, AgentConfig>>,
}

#[async_trait]
impl AgentConfigStore for InMemoryAgentConfigStore {
    async fn get_all(&self) -> Result<Vec<AgentConfig>, Box<dyn std::error::Error>> {
        Ok(self.configs.lock().unwrap().values().cloned().collect())
    }

    async fn get(&self, id: &AgentConfigId) -> Result<Option<AgentConfig>, Box<dyn std::error::Error>> {
        Ok(self.configs.lock().unwrap().get(id).cloned())
    }

    async fn get_by_name(&self, name: &str) -> Result<Option<AgentConfig>, Box<dyn std::error::Error>> {
        Ok(self.configs.lock().unwrap().values()
            .find(|c| c.name == name)
            .cloned())
    }

    async fn save(&mut self, config: &AgentConfig) -> Result<(), Box<dyn std::error::Error>> {
        let mut configs = self.configs.lock().unwrap();
        config.touch();
        configs.insert(config.id.clone(), config.clone());
        Ok(())
    }

    async fn delete(&self, id: &AgentConfigId) -> Result<(), Box<dyn std::error::Error>> {
        self.configs.lock().unwrap().remove(id);
        Ok(())
    }

    async fn exists(&self, name: &str, exclude_id: Option<&AgentConfigId>) -> Result<bool, Box<dyn std::error::Error>> {
        Ok(self.configs.lock().unwrap().values()
            .any(|c| c.name == name && exclude_id.map(|e| &c.id != e).unwrap_or(true)))
    }

    async fn clone(&self, id: &AgentConfigId, new_name: &str) -> Result<AgentConfig, Box<dyn std::error::Error>> {
        let config = self.configs.lock().unwrap().get(id)
            .ok_or("Config not found")?
            .clone();
        let mut new_config = config;
        new_config.id = Uuid::new_v4().to_string();
        new_config.name = new_name.to_string();
        new_config.created_at = Utc::now();
        new_config.updated_at = Utc::now();
        Ok(new_config)
    }

    async fn export(&self) -> Result<Vec<AgentConfig>, Box<dyn std::error::Error>> {
        Ok(self.configs.lock().unwrap().values().cloned().collect())
    }

    async fn import(&mut self, configs: &[AgentConfig]) -> Result<(), Box<dyn std::error::Error>> {
        let mut store = self.configs.lock().unwrap();
        for config in configs {
            store.insert(config.id.clone(), config.clone());
        }
        Ok(())
    }
}

/// Agent configuration manager
#[derive(Clone)]
pub struct AgentConfigManager {
    store: Arc<dyn AgentConfigStore>,
}

impl AgentConfigManager {
    /// Create with a store
    pub fn new(store: Arc<dyn AgentConfigStore>) -> Self {
        Self { store }
    }

    /// Create with in-memory store
    pub fn new_in_memory() -> Self {
        Self::new(Arc::new(InMemoryAgentConfigStore::default()))
    }

    /// Get all configurations
    pub async fn get_all(&self) -> Result<Vec<AgentConfig>, Box<dyn std::error::Error>> {
        self.store.get_all().await
    }

    /// Get configuration by ID
    pub async fn get(&self, id: &AgentConfigId) -> Result<Option<AgentConfig>, Box<dyn std::error::Error>> {
        self.store.get(id).await
    }

    /// Get enabled configurations
    pub async fn get_enabled(&self) -> Result<Vec<AgentConfig>, Box<dyn std::error::Error>> {
        let all = self.store.get_all().await?;
        Ok(all.into_iter().filter(|c| c.enabled).collect())
    }

    /// Create new configuration
    pub async fn create(&mut self, name: &str) -> Result<AgentConfig, Box<dyn std::error::Error>> {
        if self.store.exists(name, None).await? {
            return Err(format!("Agent '{}' already exists", name).into());
        }

        let mut config = AgentConfig::new(name);
        self.store.save(&config).await?;
        Ok(config)
    }

    /// Update configuration
    pub async fn update(&mut self, config: &AgentConfig) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(existing) = self.store.get(&config.id).await? {
            if self.store.exists(&config.name, Some(&config.id)).await? {
                return Err(format!("Agent '{}' already exists", config.name).into());
            }
        }
        self.store.save(config).await?;
        Ok(())
    }

    /// Delete configuration
    pub async fn delete(&self, id: &AgentConfigId) -> Result<(), Box<dyn std::error::Error>> {
        self.store.delete(id).await?;
        Ok(())
    }

    /// Clone configuration
    pub async fn clone(&self, id: &AgentConfigId, new_name: &str) -> Result<AgentConfig, Box<dyn std::error::Error>> {
        let new_config = self.store.clone(id, new_name).await?;
        Ok(new_config)
    }

    /// Enable/disable agent
    pub async fn set_enabled(&mut self, id: &AgentConfigId, enabled: bool) -> Result<(), Box<dyn std::error::Error>> {
        let mut config = self.store.get(id)
            .await?
            .ok_or("Config not found")?;
        config.enabled = enabled;
        self.store.save(&config).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_agent_config() {
        let store = Arc::new(InMemoryAgentConfigStore::default());
        let mut manager = AgentConfigManager::new(store);

        // Create
        let config = manager.create("Test Agent").await.unwrap();
        assert_eq!(config.name, "Test Agent");
        assert!(config.enabled);

        // Get
        let retrieved = manager.get(&config.id).await.unwrap().unwrap();
        assert_eq!(retrieved.name, "Test Agent");

        // Update
        let mut retrieved = retrieved;
        retrieved.description = "A test agent".to_string();
        manager.update(&retrieved).await.unwrap();

        let updated = manager.get(&config.id).await.unwrap().unwrap();
        assert_eq!(updated.description, "A test agent");

        // List
        let all = manager.get_all().await.unwrap();
        assert_eq!(all.len(), 1);

        // Delete
        manager.delete(&config.id).await.unwrap();
        let deleted = manager.get(&config.id).await.unwrap();
        assert!(deleted.is_none());
    }

    #[tokio::test]
    async fn test_tool_permissions() {
        let mut config = AgentConfig::new("Test");

        // Add tool permission
        let mut perm = ToolPermission::default();
        perm.tool = "files::read".to_string();
        perm.enabled = true;
        perm.max_calls_per_minute = Some(10);
        config.set_tool_permission(perm);

        assert!(config.is_tool_allowed("files::read"));
        assert!(config.is_tool_allowed("unknown_tool")); // Default allow

        let perm = config.get_tool_permission("files::read").unwrap();
        assert_eq!(perm.max_calls_per_minute, Some(10));
    }
}
