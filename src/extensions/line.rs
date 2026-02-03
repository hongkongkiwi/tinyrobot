//! LINE Extension
//!
//! Provides messaging support via LINE Messaging API.
//! Supports Japan, Taiwan, and Thailand markets.

use super::{Extension, ExtensionConfig, ExtensionContext, ExtensionError, ExtensionInfo, ExtensionResult, ExtensionStatus, MessageTarget, SendResult, ConnectionState};
use crate::channels::ChannelStatus;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::{debug, error, info};
use tokio::sync::mpsc;

/// LINE extension configuration
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LineExtensionConfig {
    /// Enable LINE channel
    pub enabled: bool,
    /// Channel access token
    pub channel_access_token: String,
    /// Channel secret
    pub channel_secret: Option<String>,
    /// Channel ID
    pub channel_id: Option<String>,
    /// User ID for bot
    pub user_id: Option<String>,
    /// Rich menu ID
    pub rich_menu_id: Option<String>,
    /// Webhook URL
    pub webhook_url: Option<String>,
    /// Default reply mode (reply/push)
    pub reply_mode: String,
    /// Message quota
    pub message_quota: Option<MessageQuota>,
    /// Enable link token for login
    pub enable_link_token: bool,
    /// Enable analytics
    pub enable_analytics: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageQuota {
    pub type_: String,
    pub value: i64,
}

/// LINE message types
#[derive(Debug, Clone)]
pub enum LineMessageType {
    /// Text message
    Text,
    /// Image message
    Image,
    /// Video message
    Video,
    /// Audio message
    Audio,
    /// File message
    File,
    /// Location message
    Location,
    /// Sticker message
    Sticker,
    /// Template message
    Template,
    /// Flex message
    Flex,
    /// Imagemap message
    Imagemap,
}

/// LINE quick reply button
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickReply {
    pub items: Vec<QuickReplyItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickReplyItem {
    pub type_: String,
    pub action: QuickReplyAction,
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum QuickReplyAction {
    #[serde(rename = "message")]
    Message { label: String, text: String },
    #[serde(rename = "uri")]
    Uri { label: String, uri: String },
    #[serde(rename = "datetimepicker")]
    DateTimePicker {
        label: String,
        data: String,
        mode: String,
        initial: Option<String>,
        max: Option<String>,
        min: Option<String>,
    },
    #[serde(rename = "camera")]
    Camera { label: String },
    #[serde(rename = "cameraRoll")]
    CameraRoll { label: String },
    #[serde(rename = "location")]
    Location { label: String },
}

/// LINE extension implementation
#[derive(Debug)]
pub struct LineExtension {
    info: ExtensionInfo,
    config: LineExtensionConfig,
    status: ExtensionStatus,
    connection_state: ConnectionState,
    client: Option<reqwest::Client>,
}

impl LineExtension {
    /// Create a new LINE extension
    pub fn new() -> Self {
        Self {
            info: ExtensionInfo::new(
                "line",
                "LINE",
                "LINE Messaging API extension for Japan/Taiwan/Thailand",
                "1.0.0",
                "Carapace Team",
            )
            .with_feature(super::ExtensionFeature::Text)
            .with_feature(super::ExtensionFeature::Media)
            .with_feature(super::ExtensionFeature::DirectMessages)
            .with_feature(super::ExtensionFeature::GroupMessages),
            config: LineExtensionConfig::default(),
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
        !self.config.channel_access_token.is_empty()
    }

    /// Get API base URL
    fn api_url(&self, path: &str) -> String {
        format!("https://api.line.me/v2{}", path)
    }

    /// Get messaging API URL
    fn messaging_url(&self, path: &str) -> String {
        format!("https://api.line.me/v2/bot{}", path)
    }
}

impl Default for LineExtension {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Extension for LineExtension {
    fn info(&self) -> &ExtensionInfo {
        &self.info
    }

    async fn initialize(&mut self, _context: &ExtensionContext) -> ExtensionResult<()> {
        info!("Initializing LINE extension");
        Ok(())
    }

    async fn configure(
        &mut self,
        config: &ExtensionConfig,
    ) -> ExtensionResult<()> {
        if let Some(enabled) = config.get_typed::<bool>("enabled") {
            self.config.enabled = enabled;
        }
        if let Some(channel_access_token) = config.get_typed::<String>("channel_access_token") {
            self.config.channel_access_token = channel_access_token;
        }
        if let Some(channel_secret) = config.get_typed::<String>("channel_secret") {
            self.config.channel_secret = Some(channel_secret);
        }
        if let Some(channel_id) = config.get_typed::<String>("channel_id") {
            self.config.channel_id = Some(channel_id);
        }
        if let Some(user_id) = config.get_typed::<String>("user_id") {
            self.config.user_id = Some(user_id);
        }
        if let Some(rich_menu_id) = config.get_typed::<String>("rich_menu_id") {
            self.config.rich_menu_id = Some(rich_menu_id);
        }
        if let Some(webhook_url) = config.get_typed::<String>("webhook_url") {
            self.config.webhook_url = Some(webhook_url);
        }
        if let Some(reply_mode) = config.get_typed::<String>("reply_mode") {
            self.config.reply_mode = reply_mode;
        }
        if let Some(enable_link_token) = config.get_typed::<bool>("enable_link_token") {
            self.config.enable_link_token = enable_link_token;
        }
        if let Some(enable_analytics) = config.get_typed::<bool>("enable_analytics") {
            self.config.enable_analytics = enable_analytics;
        }

        // Initialize HTTP client if configured
        if self.is_configured() {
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
                "LINE not configured. Set channel_access_token.".into(),
            ));
        }

        self.status = ExtensionStatus::Starting;
        self.connection_state.status = ExtensionStatus::Starting;

        // Verify connection by fetching user info
        if let Some(ref client) = self.client {
            let response = client
                .get(format!("{}/oauth/verify", self.api_url("")))
                .header("Authorization", format!("Bearer {}", self.config.channel_access_token))
                .send()
                .await
                .map_err(|e| ExtensionError::Connection(e.to_string()))?;

            if !response.status().is_success() {
                let error = response.text().await.unwrap_or_default();
                return Err(ExtensionError::Authentication(format!(
                    "Failed to verify token: {}",
                    error
                )));
            }
        }

        self.status = ExtensionStatus::Running;
        self.connection_state.status = ExtensionStatus::Running;
        self.connection_state.last_connected_at = Some(now_millis());
        self.connection_state.reconnect_attempts = 0;

        info!("LINE extension started");
        Ok(())
    }

    async fn stop(&mut self) -> ExtensionResult<()> {
        self.status = ExtensionStatus::Stopping;
        self.connection_state.status = ExtensionStatus::Stopping;

        self.status = ExtensionStatus::Stopped;
        self.connection_state.status = ExtensionStatus::Stopped;
        self.connection_state.last_disconnected_at = Some(now_millis());

        info!("LINE extension stopped");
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
        let client = self
            .client
            .as_ref()
            .ok_or_else(|| ExtensionError::Connection("Not connected".into()))?;

        let user_id = match target {
            MessageTarget::User(id) => id.clone(),
            MessageTarget::Group(id) => id.clone(),
            MessageTarget::Thread { parent, .. } => match **parent {
                MessageTarget::User(ref id) => id.clone(),
                MessageTarget::Group(ref id) => id.clone(),
                _ => {
                    return Err(ExtensionError::Message("Invalid target".into()));
                }
            },
            MessageTarget::Broadcast(_) => {
                return Err(ExtensionError::Message(
                    "Broadcast not supported for LINE".into(),
                ));
            }
        };

        // LINE allows up to 5000 characters
        let text = if text.len() > 5000 {
            &text[..5000]
        } else {
            text
        };

        // Build message body
        let message_body = serde_json::json!({
            "to": user_id,
            "messages": [{
                "type": "text",
                "text": text
            }]
        });

        // Send via API
        let response: LineApiResponse = client
            .post(self.messaging_url("/message/push"))
            .header("Authorization", format!("Bearer {}", self.config.channel_access_token))
            .header("Content-Type", "application/json")
            .json(&message_body)
            .send()
            .await
            .map_err(|e| ExtensionError::Network(e.to_string()))?
            .json()
            .await
            .map_err(|e| ExtensionError::Parse(e.to_string()))?;

        Ok(SendResult {
            channel: "line".into(),
            message_id: response.message_id.unwrap_or_default(),
            destination: user_id,
            timestamp: now_millis(),
        })
    }

    async fn send_media(
        &self,
        target: &MessageTarget,
        media_url: &str,
        caption: Option<&str>,
    ) -> ExtensionResult<SendResult> {
        let client = self
            .client
            .as_ref()
            .ok_or_else(|| ExtensionError::Connection("Not connected".into()))?;

        let user_id = match target {
            MessageTarget::User(id) | MessageTarget::Group(id) => id.clone(),
            _ => {
                return Err(ExtensionError::Message(
                    "Invalid target for media".into(),
                ));
            }
        };

        // Determine message type based on URL
        let message_type = if media_url.ends_with(".mp4")
            || media_url.ends_with(".mov")
            || media_url.ends_with(".avi")
        {
            "video"
        } else if media_url.ends_with(".mp3")
            || media_url.ends_with(".wav")
            || media_url.ends_with(".m4a")
        {
            "audio"
        } else if media_url.ends_with(".pdf")
            || media_url.ends_with(".doc")
            || media_url.ends_with(".docx")
        {
            "file"
        } else {
            "image"
        };

        let mut message = serde_json::json!({
            "type": message_type,
            "originalContentUrl": media_url,
        });

        if let Some(caption) = caption {
            message["text"] = serde_json::json!(caption);
        }

        let message_body = serde_json::json!({
            "to": user_id,
            "messages": [message]
        });

        let response: LineApiResponse = client
            .post(self.messaging_url("/message/push"))
            .header("Authorization", format!("Bearer {}", self.config.channel_access_token))
            .header("Content-Type", "application/json")
            .json(&message_body)
            .send()
            .await
            .map_err(|e| ExtensionError::Network(e.to_string()))?
            .json()
            .await
            .map_err(|e| ExtensionError::Parse(e.to_string()))?;

        Ok(SendResult {
            channel: "line".into(),
            message_id: response.message_id.unwrap_or_default(),
            destination: user_id,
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

        if config.get("channel_access_token").is_none() {
            return Err(ExtensionError::Configuration(
                "LINE channel_access_token is required".into(),
            ));
        }

        Ok(())
    }

    fn default_config(&self) -> ExtensionConfig {
        let mut config = ExtensionConfig::new();
        config.set("enabled", serde_json::json!(false));
        config.set("channel_access_token", serde_json::json!(""));
        config.set("channel_secret", serde_json::json!(Value::Null));
        config.set("channel_id", serde_json::json!(Value::Null));
        config.set("user_id", serde_json::json!(Value::Null));
        config.set("reply_mode", serde_json::json!("reply"));
        config.set("enable_link_token", serde_json::json!(false));
        config.set("enable_analytics", serde_json::json!(false));
        config
    }
}

/// LINE API response
#[derive(Debug, Deserialize)]
struct LineApiResponse {
    message_id: Option<String>,
    status: Option<String>,
    error: Option<LineApiError>,
}

#[derive(Debug, Deserialize)]
struct LineApiError {
    message: String,
    details: Vec<serde_json::Value>,
}

/// Helper for serde JSON
use serde_json::Value;

/// Get current time in milliseconds since Unix epoch
fn now_millis() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::ExtensionFeature;

    #[test]
    fn test_extension_info() {
        let ext = LineExtension::new();
        let info = ext.info();

        assert_eq!(info.id, "line");
        assert_eq!(info.name, "LINE");
        assert!(info.features.contains(&ExtensionFeature::Text));
        assert!(info.features.contains(&ExtensionFeature::Media));
    }

    #[test]
    fn test_config_defaults() {
        let config = LineExtensionConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.reply_mode, "reply");
    }

    #[tokio::test]
    async fn test_configure() {
        let mut ext = LineExtension::new();
        let mut config = ExtensionConfig::new();
        config.set("enabled", serde_json::json!(true));
        config.set("channel_access_token", serde_json::json!("token123"));

        ext.configure(&config).await.unwrap();
        assert!(ext.config.enabled);
        assert!(ext.client.is_some());
    }
}
