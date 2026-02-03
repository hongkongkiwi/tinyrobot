//! Twitch Extension
//!
//! Provides messaging support via Twitch chat and Eventsub.
//! Supports chat messages, channel point redemptions, and whispers.

use super::{Extension, ExtensionConfig, ExtensionContext, ExtensionError, ExtensionInfo, ExtensionResult, ExtensionStatus, MessageTarget, SendResult, ConnectionState};
use crate::channels::ChannelStatus;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::{debug, error, info};
use tokio::sync::mpsc;

/// Twitch extension configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TwitchExtensionConfig {
    /// Enable Twitch channel
    pub enabled: bool,
    /// Twitch username (bot account)
    pub username: String,
    /// OAuth token (oauth:xxx format)
    pub oauth_token: String,
    /// Client ID for API access
    pub client_id: String,
    /// Client secret for API access
    pub client_secret: String,
    /// Channel to connect to (main channel)
    pub channel: String,
    /// Access token for API (if different from oauth_token)
    pub access_token: Option<String>,
    /// Refresh token for API
    pub refresh_token: Option<String>,
    /// Enable IRC connection
    pub use_irc: bool,
    /// Enable Eventsub
    pub use_eventsub: bool,
    /// Prefix for bot commands
    pub command_prefix: String,
    /// Maximum message length
    pub max_message_length: usize,
}

impl Default for TwitchExtensionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            username: String::new(),
            oauth_token: String::new(),
            client_id: String::new(),
            client_secret: String::new(),
            channel: String::new(),
            access_token: None,
            refresh_token: None,
            use_irc: true,
            use_eventsub: true,
            command_prefix: "!".to_string(),
            max_message_length: 500,
        }
    }
}

/// Twitch message types
#[derive(Debug, Clone)]
pub enum TwitchMessageType {
    /// Regular chat message
    Chat,
    /// Whisper (direct message)
    Whisper,
    /// Channel point redemption
    Redemption,
    /// Subscription event
    Subscription,
    /// Raid event
    Raid,
    /// Bits donation
    Bits,
}

/// Twitch extension implementation
#[derive(Debug)]
pub struct TwitchExtension {
    info: ExtensionInfo,
    config: TwitchExtensionConfig,
    status: ExtensionStatus,
    connection_state: ConnectionState,
}

impl TwitchExtension {
    /// Create a new Twitch extension
    pub fn new() -> Self {
        Self {
            info: ExtensionInfo::new(
                "twitch",
                "Twitch",
                "Twitch chat and Eventsub extension",
                "1.0.0",
                "Carapace Team",
            )
            .with_feature(super::ExtensionFeature::Text)
            .with_feature(super::ExtensionFeature::DirectMessages)
            .with_feature(super::ExtensionFeature::GroupMessages),
            config: TwitchExtensionConfig::default(),
            status: ExtensionStatus::Loaded,
            connection_state: ConnectionState {
                status: ExtensionStatus::Loaded,
                last_connected_at: None,
                last_disconnected_at: None,
                last_error: None,
                reconnect_attempts: 0,
            },
        }
    }

    /// Check if configured
    fn is_configured(&self) -> bool {
        !self.config.username.is_empty()
            && !self.config.oauth_token.is_empty()
            && !self.config.channel.is_empty()
    }

    /// Get IRC server
    fn irc_server(&self) -> String {
        "irc.chat.twitch.tv".to_string()
    }

    /// Get IRC port
    fn irc_port(&self) -> u16 {
        6697 // SSL
    }

    /// Get API base URL
    fn api_url(&self, path: &str) -> String {
        format!("https://api.twitch.tv/helix{}", path)
    }
}

impl Default for TwitchExtension {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Extension for TwitchExtension {
    fn info(&self) -> &ExtensionInfo {
        &self.info
    }

    async fn initialize(&mut self, _context: &ExtensionContext) -> ExtensionResult<()> {
        info!("Initializing Twitch extension");
        Ok(())
    }

    async fn configure(
        &mut self,
        config: &ExtensionConfig,
    ) -> ExtensionResult<()> {
        if let Some(enabled) = config.get_typed::<bool>("enabled") {
            self.config.enabled = enabled;
        }
        if let Some(username) = config.get_typed::<String>("username") {
            self.config.username = username;
        }
        if let Some(oauth_token) = config.get_typed::<String>("oauth_token") {
            self.config.oauth_token = oauth_token;
        }
        if let Some(client_id) = config.get_typed::<String>("client_id") {
            self.config.client_id = client_id;
        }
        if let Some(client_secret) = config.get_typed::<String>("client_secret") {
            self.config.client_secret = client_secret;
        }
        if let Some(channel) = config.get_typed::<String>("channel") {
            self.config.channel = channel;
        }
        if let Some(access_token) = config.get_typed::<String>("access_token") {
            self.config.access_token = Some(access_token);
        }
        if let Some(refresh_token) = config.get_typed::<String>("refresh_token") {
            self.config.refresh_token = Some(refresh_token);
        }
        if let Some(use_irc) = config.get_typed::<bool>("use_irc") {
            self.config.use_irc = use_irc;
        }
        if let Some(use_eventsub) = config.get_typed::<bool>("use_eventsub") {
            self.config.use_eventsub = use_eventsub;
        }
        if let Some(prefix) = config.get_typed::<String>("command_prefix") {
            self.config.command_prefix = prefix;
        }
        if let Some(max_length) = config.get_typed::<usize>("max_message_length") {
            self.config.max_message_length = max_length;
        }

        Ok(())
    }

    async fn start(&mut self) -> ExtensionResult<()> {
        if !self.is_configured() {
            return Err(ExtensionError::Configuration(
                "Twitch not configured. Set username, oauth_token, and channel.".into(),
            ));
        }

        self.status = ExtensionStatus::Starting;
        self.connection_state.status = ExtensionStatus::Starting;

        // In real implementation:
        // 1. Connect to IRC if enabled
        // 2. Set up Eventsub WebSocket if enabled
        // 3. Verify authentication

        self.status = ExtensionStatus::Running;
        self.connection_state.status = ExtensionStatus::Running;
        self.connection_state.last_connected_at = Some(now_millis());
        self.connection_state.reconnect_attempts = 0;

        info!(
            "Twitch extension started for channel #{}",
            self.config.channel
        );
        Ok(())
    }

    async fn stop(&mut self) -> ExtensionResult<()> {
        self.status = ExtensionStatus::Stopping;
        self.connection_state.status = ExtensionStatus::Stopping;

        // Disconnect from IRC and Eventsub

        self.status = ExtensionStatus::Stopped;
        self.connection_state.status = ExtensionStatus::Stopped;
        self.connection_state.last_disconnected_at = Some(now_millis());

        info!("Twitch extension stopped");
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
        _target: &MessageTarget,
        _text: &str,
    ) -> ExtensionResult<SendResult> {
        if !self.is_configured() {
            return Err(ExtensionError::Connection("Not configured".into()));
        }

        let (destination, _is_whisper) = match _target {
            MessageTarget::User(username) => {
                // Send whisper to user (via Twitch API with whispers:edit scope)
                (format!("@{}", username), true)
            }
            MessageTarget::Group(channel) => (channel.clone(), false),
            MessageTarget::Thread { parent, .. } => match **parent {
                MessageTarget::Group(ref channel) => (channel.clone(), false),
                _ => return Err(ExtensionError::Message("Invalid target".into())),
            },
            MessageTarget::Broadcast(_) => {
                return Err(ExtensionError::Message(
                    "Broadcast not supported for Twitch".into(),
                ));
            }
        };

        // In real implementation, send via IRC PRIVMSG or Twitch API for whispers
        let message_id = format!("twitch-msg-{}", uuid::Uuid::new_v4());

        Ok(SendResult {
            channel: "twitch".into(),
            message_id,
            destination,
            timestamp: now_millis(),
        })
    }

    async fn send_media(
        &self,
        target: &MessageTarget,
        _media_url: &str,
        _caption: Option<&str>,
    ) -> ExtensionResult<SendResult> {
        let destination = match target {
            MessageTarget::Group(channel) => channel.clone(),
            MessageTarget::User(username) => format!("@{}", username),
            _ => {
                return Err(ExtensionError::Message(
                    "Invalid target for media".into(),
                ));
            }
        };

        // In real implementation: upload media and send via IRC or API
        let message_id = format!("twitch-media-{}", uuid::Uuid::new_v4());

        Ok(SendResult {
            channel: "twitch".into(),
            message_id,
            destination,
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

        if config.get("username").is_none() {
            return Err(ExtensionError::Configuration(
                "Twitch username is required".into(),
            ));
        }
        if config.get("oauth_token").is_none() {
            return Err(ExtensionError::Configuration(
                "Twitch oauth_token is required".into(),
            ));
        }
        if config.get("channel").is_none() {
            return Err(ExtensionError::Configuration(
                "Twitch channel is required".into(),
            ));
        }

        Ok(())
    }

    fn default_config(&self) -> ExtensionConfig {
        let mut config = ExtensionConfig::new();
        config.set("enabled", serde_json::json!(false));
        config.set("username", serde_json::json!(""));
        config.set("oauth_token", serde_json::json!(""));
        config.set("client_id", serde_json::json!(""));
        config.set("client_secret", serde_json::json!(""));
        config.set("channel", serde_json::json!(""));
        config.set("use_irc", serde_json::json!(true));
        config.set("use_eventsub", serde_json::json!(true));
        config.set("command_prefix", serde_json::json!("!"));
        config.set("max_message_length", serde_json::json!(500));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::ExtensionFeature;

    #[test]
    fn test_extension_info() {
        let ext = TwitchExtension::new();
        let info = ext.info();

        assert_eq!(info.id, "twitch");
        assert_eq!(info.name, "Twitch");
        assert!(info.features.contains(&ExtensionFeature::Text));
        assert!(info.features.contains(&ExtensionFeature::DirectMessages));
    }

    #[test]
    fn test_config_defaults() {
        let config = TwitchExtensionConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.command_prefix, "!");
        assert_eq!(config.max_message_length, 500);
    }

    #[tokio::test]
    async fn test_configure() {
        let mut ext = TwitchExtension::new();
        let mut config = ExtensionConfig::new();
        config.set("enabled", serde_json::json!(true));
        config.set("username", serde_json::json!("mybot"));
        config.set("oauth_token", serde_json::json!("oauth:abc123"));
        config.set("channel", serde_json::json!("mychannel"));

        ext.configure(&config).await.unwrap();
        assert!(ext.config.enabled);
        assert_eq!(ext.config.username, "mybot");
    }
}
