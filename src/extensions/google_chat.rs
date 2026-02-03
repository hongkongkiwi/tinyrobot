//! Google Chat Extension
//!
//! Provides messaging support via Google Chat.
//! Supports spaces, direct messages, and webhooks.

use super::{Extension, ExtensionConfig, ExtensionContext, ExtensionError, ExtensionInfo, ExtensionResult, ExtensionStatus, MessageTarget, SendResult, ConnectionState};
use crate::channels::ChannelStatus;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::{debug, error, info};
use tokio::sync::mpsc;

/// Google Chat extension configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleChatExtensionConfig {
    /// Enable Google Chat channel
    pub enabled: bool,
    /// Service account JSON credentials
    pub credentials: Option<String>,
    /// Service account file path
    pub credentials_file: Option<String>,
    /// Bot user ID
    pub bot_user_id: Option<String>,
    /// Space name (spaces/xxx)
    pub space: String,
    /// Space type (space, direct, group)
    pub space_type: String,
    /// Webhook URL (alternative to service account)
    pub webhook_url: Option<String>,
    /// Thread key for replies
    pub thread_key: Option<String>,
    /// Message prefix
    pub prefix: Option<String>,
    /// Maximum message length
    pub max_message_length: usize,
    /// Enable smart reply
    pub smart_reply: bool,
}

impl Default for GoogleChatExtensionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            credentials: None,
            credentials_file: None,
            bot_user_id: None,
            space: String::new(),
            space_type: "space".to_string(),
            webhook_url: None,
            thread_key: None,
            prefix: None,
            max_message_length: 4000,
            smart_reply: false,
        }
    }
}

/// Google Chat message types
#[derive(Debug, Clone)]
pub enum GoogleChatMessageType {
    /// Regular message
    Message,
    /// Card message
    Card,
    /// Slash command response
    Command,
    /// Uploaded file
    File,
}

/// Google Chat card structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleChatCard {
    pub header: Option<CardHeader>,
    pub sections: Vec<CardSection>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardHeader {
    pub title: String,
    pub subtitle: Option<String>,
    pub image_url: Option<String>,
    pub image_style: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardSection {
    pub header: Option<String>,
    pub widgets: Vec<CardWidget>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum CardWidget {
    #[serde(rename = "textParagraph")]
    TextParagraph { text: String },
    #[serde(rename = "image")]
    Image { image_url: String },
    #[serde(rename = "keyValue")]
    KeyValue {
        top_label: Option<String>,
        content: String,
        bottom_label: Option<String>,
        icon: Option<String>,
    },
    #[serde(rename = "buttons")]
    Buttons { buttons: Vec<CardButton> },
    #[serde(rename = "textInput")]
    TextInput {
        name: String,
        label: String,
        hint_text: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardButton {
    pub text: String,
    pub icon: Option<String>,
    pub on_click: CardOnClick,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "onClick")]
pub enum CardOnClick {
    #[serde(rename = "openLink")]
    OpenLink { open_link: OpenLink },
    #[serde(rename = "action")]
    CardAction { function: String, parameters: Vec<ActionParameter> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenLink {
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardAction {
    pub function: String,
    pub parameters: Vec<ActionParameter>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionParameter {
    pub key: String,
    pub value: String,
}

/// Google Chat extension implementation
#[derive(Debug)]
pub struct GoogleChatExtension {
    info: ExtensionInfo,
    config: GoogleChatExtensionConfig,
    status: ExtensionStatus,
    connection_state: ConnectionState,
    client: Option<reqwest::Client>,
}

impl GoogleChatExtension {
    /// Create a new Google Chat extension
    pub fn new() -> Self {
        Self {
            info: ExtensionInfo::new(
                "googlechat",
                "Google Chat",
                "Google Chat messaging extension with cards and webhooks",
                "1.0.0",
                "Carapace Team",
            )
            .with_feature(super::ExtensionFeature::Text)
            .with_feature(super::ExtensionFeature::Media)
            .with_feature(super::ExtensionFeature::GroupMessages)
            .with_feature(super::ExtensionFeature::DirectMessages)
            .with_feature(super::ExtensionFeature::Threads),
            config: GoogleChatExtensionConfig::default(),
            status: ExtensionStatus::Loaded,
            connection_state: ConnectionState {
                status: ExtensionStatus::Loaded,
                last_connected_at: None,
                last_disconnected_at: None,
                last_error: None,
                reconnect_attempts: 0,
            },
            client: None,
        }
    }

    /// Check if configured
    fn is_configured(&self) -> bool {
        self.config.webhook_url.is_some()
            || self.config.credentials.is_some()
            || self.config.credentials_file.is_some()
    }

    /// Get API base URL
    fn api_url(&self, path: &str) -> String {
        format!("https://chat.googleapis.com/v1{}", path)
    }
}

impl Default for GoogleChatExtension {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Extension for GoogleChatExtension {
    fn info(&self) -> &ExtensionInfo {
        &self.info
    }

    async fn initialize(&mut self, _context: &ExtensionContext) -> ExtensionResult<()> {
        info!("Initializing Google Chat extension");
        Ok(())
    }

    async fn configure(
        &mut self,
        config: &ExtensionConfig,
    ) -> ExtensionResult<()> {
        if let Some(enabled) = config.get_typed::<bool>("enabled") {
            self.config.enabled = enabled;
        }
        if let Some(credentials) = config.get_typed::<String>("credentials") {
            self.config.credentials = Some(credentials);
        }
        if let Some(credentials_file) = config.get_typed::<String>("credentials_file") {
            self.config.credentials_file = Some(credentials_file);
        }
        if let Some(bot_user_id) = config.get_typed::<String>("bot_user_id") {
            self.config.bot_user_id = Some(bot_user_id);
        }
        if let Some(space) = config.get_typed::<String>("space") {
            self.config.space = space;
        }
        if let Some(space_type) = config.get_typed::<String>("space_type") {
            self.config.space_type = space_type;
        }
        if let Some(webhook_url) = config.get_typed::<String>("webhook_url") {
            self.config.webhook_url = Some(webhook_url);
        }
        if let Some(thread_key) = config.get_typed::<String>("thread_key") {
            self.config.thread_key = Some(thread_key);
        }
        if let Some(prefix) = config.get_typed::<String>("prefix") {
            self.config.prefix = Some(prefix);
        }
        if let Some(max_length) = config.get_typed::<usize>("max_message_length") {
            self.config.max_message_length = max_length;
        }
        if let Some(smart_reply) = config.get_typed::<bool>("smart_reply") {
            self.config.smart_reply = smart_reply;
        }

        // Initialize HTTP client if using service account
        if self.config.credentials.is_some() || self.config.credentials_file.is_some() {
            let client = reqwest::ClientBuilder::new()
                .timeout(std::time::Duration::from_secs(30))
                .build()
                .map_err(|e| ExtensionError::Initialization(e.to_string()))?;
            self.client = Some(client);
        }

        Ok(())
    }

    async fn start(&mut self) -> ExtensionResult<()> {
        if !self.is_configured() {
            return Err(ExtensionError::Configuration(
                "Google Chat not configured. Set credentials or webhook_url.".into(),
            ));
        }

        self.status = ExtensionStatus::Starting;
        self.connection_state.status = ExtensionStatus::Starting;

        // If using service account, verify authentication
        if self.client.is_some() && !self.config.space.is_empty() {
            // In real implementation, verify by fetching space info
        }

        self.status = ExtensionStatus::Running;
        self.connection_state.status = ExtensionStatus::Running;
        self.connection_state.last_connected_at = Some(now_millis());
        self.connection_state.reconnect_attempts = 0;

        info!(
            "Google Chat extension started for space {}",
            self.config.space
        );
        Ok(())
    }

    async fn stop(&mut self) -> ExtensionResult<()> {
        self.status = ExtensionStatus::Stopping;
        self.connection_state.status = ExtensionStatus::Stopping;

        self.status = ExtensionStatus::Stopped;
        self.connection_state.status = ExtensionStatus::Stopped;
        self.connection_state.last_disconnected_at = Some(now_millis());

        info!("Google Chat extension stopped");
        Ok(())
    }

    fn status(&self) -> ExtensionStatus {
        self.status
    }

    fn connection_state(&self) -> Option<ConnectionState> {
        Some(self.connection_state.clone())
    }

    async fn send_text(
        &self,
        target: &MessageTarget,
        text: &str,
    ) -> ExtensionResult<SendResult> {
        // Build message body
        let space = match target {
            MessageTarget::Group(space_name) => space_name.clone(),
            MessageTarget::User(user_id) => format!("users/{}", user_id),
            MessageTarget::Thread { parent, .. } => match **parent {
                MessageTarget::Group(ref space) => space.clone(),
                MessageTarget::User(ref user) => format!("users/{}", user),
                _ => {
                    return Err(ExtensionError::Message("Invalid target".into()));
                }
            },
            MessageTarget::Broadcast(_) => {
                return Err(ExtensionError::Message(
                    "Broadcast not supported for Google Chat".into(),
                ));
            }
        };

        // Truncate message if necessary
        let text = if text.len() > self.config.max_message_length {
            &text[..self.config.max_message_length]
        } else {
            text
        };

        // Apply prefix if configured
        let _text = if let Some(ref prefix) = self.config.prefix {
            format!("{}{}", prefix, text)
        } else {
            text.to_string()
        };

        // In real implementation, send via webhook or API
        let message_id = format!("gchat-msg-{}", uuid::Uuid::new_v4());

        Ok(SendResult {
            channel: "googlechat".into(),
            message_id,
            destination: space,
            timestamp: now_millis(),
        })
    }

    async fn send_media(
        &self,
        target: &MessageTarget,
        _media_url: &str,
        _caption: Option<&str>,
    ) -> ExtensionResult<SendResult> {
        let space = match target {
            MessageTarget::Group(space_name) => space_name.clone(),
            MessageTarget::User(user_id) => format!("users/{}", user_id),
            _ => {
                return Err(ExtensionError::Message(
                    "Invalid target for media".into(),
                ));
            }
        };

        // In real implementation, upload file and send message with attachment
        let message_id = format!("gchat-media-{}", uuid::Uuid::new_v4());

        Ok(SendResult {
            channel: "googlechat".into(),
            message_id,
            destination: space,
            timestamp: now_millis(),
        })
    }

    async fn get_channel_status(&self) -> ExtensionResult<ChannelStatus> {
        match self.status {
            ExtensionStatus::Running => Ok(ChannelStatus::Connected),
            ExtensionStatus::Error => Ok(ChannelStatus::Error),
            ExtensionStatus::Starting | ExtensionStatus::Stopping => Ok(ChannelStatus::Connecting),
            ExtensionStatus::Loaded | ExtensionStatus::Stopped => Ok(ChannelStatus::Disconnected),
        }
    }

    fn validate_config(&self, config: &ExtensionConfig) -> ExtensionResult<()> {
        if !config.get_typed::<bool>("enabled").unwrap_or(false) {
            return Ok(());
        }

        // Either webhook or credentials must be set
        let has_webhook = config.get("webhook_url").is_some();
        let has_credentials = config.get("credentials").is_some()
            || config.get("credentials_file").is_some();

        if !has_webhook && !has_credentials {
            return Err(ExtensionError::Configuration(
                "Google Chat requires webhook_url or credentials".into(),
            ));
        }

        Ok(())
    }

    fn default_config(&self) -> ExtensionConfig {
        let mut config = ExtensionConfig::new();
        config.set("enabled", serde_json::json!(false));
        config.set("space", serde_json::json!(""));
        config.set("space_type", serde_json::json!("space"));
        config.set("webhook_url", serde_json::json!(Value::Null));
        config.set("credentials", serde_json::json!(Value::Null));
        config.set("credentials_file", serde_json::json!(Value::Null));
        config.set("max_message_length", serde_json::json!(4000));
        config.set("smart_reply", serde_json::json!(false));
        config
    }
}

/// Get current time in milliseconds since Unix epoch
fn now_millis() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Helper for serde JSON
use serde_json::Value;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::ExtensionFeature;

    #[test]
    fn test_extension_info() {
        let ext = GoogleChatExtension::new();
        let info = ext.info();

        assert_eq!(info.id, "googlechat");
        assert_eq!(info.name, "Google Chat");
        assert!(info.features.contains(&ExtensionFeature::Text));
        assert!(info.features.contains(&ExtensionFeature::Media));
    }

    #[test]
    fn test_config_defaults() {
        let config = GoogleChatExtensionConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.max_message_length, 4000);
    }

    #[tokio::test]
    async fn test_configure() {
        let mut ext = GoogleChatExtension::new();
        let mut config = ExtensionConfig::new();
        config.set("enabled", serde_json::json!(true));
        config.set("webhook_url", serde_json::json!("https://chat.googleapis.com/..."));
        config.set("space", serde_json::json!("spaces/abc123"));

        ext.configure(&config).await.unwrap();
        assert!(ext.config.enabled);
        assert!(ext.config.webhook_url.is_some());
    }
}
