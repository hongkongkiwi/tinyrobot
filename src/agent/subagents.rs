//! Subagent System
//!
//! Provides specialized AI agents (subagents) with:
//! - Custom system prompts and rules
//! - Isolated tool access (allowlist/denylist)
//! - Independent session management
//! - Tool-triggered subagent spawning

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::mpsc;

use crate::plugins::tools::ToolsRegistry;

/// Subagent configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubagentConfig {
    /// Unique subagent ID
    pub id: String,
    /// Human-readable name
    pub name: String,
    /// System prompt that defines subagent behavior
    pub system_prompt: String,
    /// Description for agent selection
    pub description: String,
    /// Allowed tool names (empty = all allowed)
    pub allowed_tools: Vec<String>,
    /// Denied tool names
    pub denied_tools: Vec<String>,
    /// Allowed channel IDs
    pub allowed_channels: Vec<String>,
    /// Maximum context messages
    pub max_history: usize,
    /// Whether this subagent can spawn other subagents
    pub allow_spawning: bool,
    /// Parent subagent ID (for nesting)
    pub parent: Option<String>,
}

impl Default for SubagentConfig {
    fn default() -> Self {
        Self {
            id: "default".to_string(),
            name: "Default Agent".to_string(),
            system_prompt: "You are a helpful AI assistant.".to_string(),
            description: "Default general-purpose agent".to_string(),
            allowed_tools: Vec::new(),
            denied_tools: Vec::new(),
            allowed_channels: Vec::new(),
            max_history: 50,
            allow_spawning: true,
            parent: None,
        }
    }
}

/// Subagent instance
#[derive(Clone)]
pub struct SubagentInstance {
    /// Subagent configuration
    pub config: SubagentConfig,
    /// Tools registry for this subagent
    pub tools_registry: Arc<ToolsRegistry>,
    /// Session key for this subagent
    pub session_key: String,
    /// Parent session key (if spawned)
    pub parent_session: Option<String>,
    /// Spawn timestamp
    pub spawned_at: chrono::DateTime<chrono::Utc>,
}

impl SubagentInstance {
    /// Check if a tool is allowed for this subagent
    pub fn can_use_tool(&self, tool_name: &str) -> bool {
        // Check denylist first
        if self.config.denied_tools.iter().any(|t| t == tool_name) {
            return false;
        }

        // Check allowlist
        if !self.config.allowed_tools.is_empty() {
            return self.config.allowed_tools.iter().any(|t| t == tool_name);
        }

        true
    }

    /// Check if a channel is allowed
    pub fn can_use_channel(&self, channel_id: &str) -> bool {
        if self.config.allowed_channels.is_empty() {
            return true;
        }
        self.config.allowed_channels.iter().any(|c| c == channel_id)
    }
}

/// Subagent registry
pub struct SubagentRegistry {
    /// Registered subagent configurations
    configs: RwLock<HashMap<String, SubagentConfig>>,
    /// Active subagent instances
    instances: RwLock<HashMap<String, SubagentInstance>>,
}

impl Default for SubagentRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl SubagentRegistry {
    /// Create a new registry
    pub fn new() -> Self {
        let registry = Self {
            configs: RwLock::new(HashMap::new()),
            instances: RwLock::new(HashMap::new()),
        };

        // Register default subagents
        registry.register_default_subagents();

        registry
    }

    /// Register default subagents
    fn register_default_subagents(&self) {
        // Photo Agent - specialized for media tasks
        self.register(SubagentConfig {
            id: "photo_agent".to_string(),
            name: "Photo Agent".to_string(),
            system_prompt: r##"You are a specialized agent for capturing photos and videos.
Your expertise includes:
- Taking photos from video streams
- Recording video clips
- Announcing countdowns before captures
- Using audio feedback

When asked to take a photo or record video:
1. Use the videostream tools to capture
2. Use audio tools to announce countdowns
3. Confirm successful capture with details

You have access to: videostream_snapshot, videostream_burst, videostream_record,
videostream_record_send, audio_countdown, audio_announce, audio_speak, audio_beep.
"##
            .to_string(),
            description: "Specialized agent for photo and video capture".to_string(),
            allowed_tools: vec![
                "videostream_snapshot".to_string(),
                "videostream_burst".to_string(),
                "videostream_record".to_string(),
                "videostream_record_send".to_string(),
                "audio_countdown".to_string(),
                "audio_announce".to_string(),
                "audio_speak".to_string(),
                "audio_beep".to_string(),
                "whatsapp_send".to_string(),
                "whatsapp_send_media".to_string(),
                "telegram_send".to_string(),
            ],
            denied_tools: Vec::new(),
            allowed_channels: vec![
                "videostream".to_string(),
                "whatsapp".to_string(),
                "telegram".to_string(),
            ],
            max_history: 20,
            allow_spawning: false,
            parent: None,
        });

        // Home Agent - for home automation
        self.register(SubagentConfig {
            id: "home_agent".to_string(),
            name: "Home Agent".to_string(),
            system_prompt: r##"You are a home automation specialist.
Your expertise includes:
- Controlling smart home devices via Home Assistant
- Monitoring sensors and alerts
- Managing automations

When asked to control devices or check status:
1. Use homeassistant tools to interact with devices
2. Provide clear feedback on actions taken
3. Report sensor readings accurately

You have access to: homeassistant_control, homeassistant_scene, homeassistant_sensor.
"##
            .to_string(),
            description: "Specialized agent for home automation".to_string(),
            allowed_tools: vec![
                "homeassistant_control".to_string(),
                "homeassistant_scene".to_string(),
                "homeassistant_sensor".to_string(),
                "audio_announce".to_string(),
            ],
            denied_tools: Vec::new(),
            allowed_channels: vec!["homeassistant".to_string(), "audio".to_string()],
            max_history: 30,
            allow_spawning: false,
            parent: None,
        });

        // Messenger Agent - for messaging tasks
        self.register(SubagentConfig {
            id: "messenger_agent".to_string(),
            name: "Messenger Agent".to_string(),
            system_prompt: r##"You are a messaging specialist.
Your expertise includes:
- Sending messages via various channels
- Managing group communications
- Handling media sharing

When asked to send a message:
1. Choose the appropriate channel
2. Format the message appropriately
3. Confirm delivery

You have access to tools for: whatsapp, telegram, discord, slack, signal, sms.
"##
            .to_string(),
            description: "Specialized agent for messaging".to_string(),
            allowed_tools: vec![
                "whatsapp_send".to_string(),
                "whatsapp_send_media".to_string(),
                "telegram_send".to_string(),
                "discord_send".to_string(),
                "slack_send".to_string(),
                "signal_send".to_string(),
                "twilio_sms".to_string(),
            ],
            denied_tools: Vec::new(),
            allowed_channels: vec![
                "whatsapp".to_string(),
                "telegram".to_string(),
                "discord".to_string(),
                "slack".to_string(),
                "signal".to_string(),
                "twilio".to_string(),
            ],
            max_history: 50,
            allow_spawning: false,
            parent: None,
        });

        // Code Agent - for coding tasks
        self.register(SubagentConfig {
            id: "code_agent".to_string(),
            name: "Code Agent".to_string(),
            system_prompt: r##"You are a coding specialist.
Your expertise includes:
- Writing and editing code
- Running shell commands
- Working with files and git

When asked to write code or perform development tasks:
1. Write clean, well-documented code
2. Use appropriate tools for the task
3. Test your work when possible

You have access to: bash, file_read, file_write, git tools.
"##
            .to_string(),
            description: "Specialized agent for coding tasks".to_string(),
            allowed_tools: vec![
                "bash".to_string(),
                "file_read".to_string(),
                "file_write".to_string(),
                "git_status".to_string(),
                "git_commit".to_string(),
            ],
            denied_tools: Vec::new(),
            allowed_channels: Vec::new(),
            max_history: 100,
            allow_spawning: false,
            parent: None,
        });
    }

    /// Register a subagent configuration
    pub fn register(&self, config: SubagentConfig) {
        let mut configs = self.configs.write();
        configs.insert(config.id.clone(), config);
    }

    /// Unregister a subagent
    pub fn unregister(&self, id: &str) {
        let mut configs = self.configs.write();
        configs.remove(id);
    }

    /// Get a subagent configuration
    pub fn get(&self, id: &str) -> Option<SubagentConfig> {
        let configs = self.configs.read();
        configs.get(id).cloned()
    }

    /// List all subagent configurations
    pub fn list(&self) -> Vec<SubagentConfig> {
        let configs = self.configs.read();
        configs.values().cloned().collect()
    }

    /// Spawn a subagent instance
    pub fn spawn(
        &self,
        subagent_id: &str,
        session_key: &str,
        parent_session: Option<String>,
        tools_registry: Arc<ToolsRegistry>,
    ) -> Option<SubagentInstance> {
        let config = self.get(subagent_id)?;
        let filtered_registry = Arc::new(create_filtered_registry(&config, tools_registry));

        let instance = SubagentInstance {
            config: config.clone(),
            tools_registry: filtered_registry,
            session_key: session_key.to_string(),
            parent_session: parent_session.clone(),
            spawned_at: chrono::Utc::now(),
        };

        let mut instances = self.instances.write();
        instances.insert(session_key.to_string(), instance.clone());

        Some(instance)
    }

    /// Get a subagent instance by session key
    pub fn get_instance(&self, session_key: &str) -> Option<SubagentInstance> {
        let instances = self.instances.read();
        instances.get(session_key).cloned()
    }

    /// Terminate a subagent instance
    pub fn terminate(&self, session_key: &str) -> bool {
        let mut instances = self.instances.write();
        instances.remove(session_key).is_some()
    }

    /// Get all active instances
    pub fn active_instances(&self) -> Vec<SubagentInstance> {
        let instances = self.instances.read();
        instances.values().cloned().collect()
    }
}

/// Create a filtered tools registry based on subagent config
fn create_filtered_registry(
    config: &SubagentConfig,
    base_registry: Arc<ToolsRegistry>,
) -> ToolsRegistry {
    let registry = ToolsRegistry::new();

    // Copy allowed tools
    for tool_def in base_registry.list_tools() {
        if config.allowed_tools.is_empty() || config.allowed_tools.contains(&tool_def.name) {
            if !config.denied_tools.contains(&tool_def.name) {
                // Note: In a real implementation, we'd copy the tool handlers
                // For now, this is a placeholder
            }
        }
    }

    registry
}

/// Create a shared subagent registry
pub fn create_registry() -> Arc<SubagentRegistry> {
    Arc::new(SubagentRegistry::new())
}

/// Spawn request from a tool
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnRequest {
    /// Subagent ID to spawn
    pub subagent_id: String,
    /// Task description
    pub task: String,
    /// Context from parent session
    pub context: HashMap<String, serde_json::Value>,
    /// Whether to wait for result
    pub wait: bool,
    /// Timeout for subagent execution (seconds)
    pub timeout: u64,
}

/// Spawn result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnResult {
    /// Whether spawn was successful
    pub success: bool,
    /// Subagent session key
    pub session_key: Option<String>,
    /// Result from subagent
    pub result: Option<serde_json::Value>,
    /// Error message if failed
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::tools::create_registry as create_tools_registry;

    #[test]
    fn test_subagent_registry_creation() {
        let registry = SubagentRegistry::new();
        let subagents = registry.list();

        // Should have default subagents
        assert!(!subagents.is_empty());
        assert!(subagents.iter().any(|s| s.id == "photo_agent"));
        assert!(subagents.iter().any(|s| s.id == "home_agent"));
        assert!(subagents.iter().any(|s| s.id == "messenger_agent"));
        assert!(subagents.iter().any(|s| s.id == "code_agent"));
    }

    #[test]
    fn test_subagent_config() {
        let config = SubagentConfig {
            id: "test_agent".to_string(),
            name: "Test Agent".to_string(),
            system_prompt: "You are a test agent.".to_string(),
            description: "A test subagent".to_string(),
            allowed_tools: vec!["time".to_string(), "echo".to_string()],
            denied_tools: vec!["dangerous".to_string()],
            allowed_channels: vec!["telegram".to_string()],
            max_history: 100,
            allow_spawning: true,
            parent: None,
        };

        assert_eq!(config.id, "test_agent");
        assert!(config.allowed_tools.contains(&"time".to_string()));
    }

    #[test]
    fn test_subagent_instance_tool_check() {
        let config = SubagentConfig {
            id: "test".to_string(),
            name: "Test".to_string(),
            system_prompt: "Test".to_string(),
            description: "Test".to_string(),
            allowed_tools: vec!["allowed_tool".to_string()],
            denied_tools: vec!["denied_tool".to_string()],
            allowed_channels: vec!["test_channel".to_string()],
            max_history: 50,
            allow_spawning: true,
            parent: None,
        };

        let tools_registry = create_tools_registry();

        let instance = SubagentInstance {
            config,
            tools_registry,
            session_key: "test-session".to_string(),
            parent_session: None,
            spawned_at: chrono::Utc::now(),
        };

        // Should allow allowed_tool
        assert!(instance.can_use_tool("allowed_tool"));

        // Should deny denied_tool
        assert!(!instance.can_use_tool("denied_tool"));

        // Should deny unknown tool when allowlist is set
        assert!(!instance.can_use_tool("unknown_tool"));

        // Should allow test_channel
        assert!(instance.can_use_channel("test_channel"));

        // Should deny unknown channel when allowlist is set
        assert!(!instance.can_use_channel("unknown_channel"));
    }

    #[test]
    fn test_subagent_spawn() {
        let registry = SubagentRegistry::new();
        let tools_registry = create_tools_registry();

        let instance = registry.spawn(
            "photo_agent",
            "new-session-123",
            Some("parent-session".to_string()),
            tools_registry,
        );

        assert!(instance.is_some());
        let inst = instance.unwrap();
        assert_eq!(inst.config.id, "photo_agent");
        assert_eq!(inst.session_key, "new-session-123");
        assert_eq!(inst.parent_session, Some("parent-session".to_string()));
    }

    #[test]
    fn test_subagent_terminate() {
        let registry = SubagentRegistry::new();
        let tools_registry = create_tools_registry();

        // Spawn a subagent
        registry.spawn("photo_agent", "session-to-terminate", None, tools_registry);

        // Verify it exists
        assert!(registry.get_instance("session-to-terminate").is_some());

        // Terminate it
        assert!(registry.terminate("session-to-terminate"));

        // Verify it's gone
        assert!(registry.get_instance("session-to-terminate").is_none());
    }
}
