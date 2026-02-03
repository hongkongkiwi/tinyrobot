//! Mattermost Extension
//!
//! Provides messaging support via Mattermost.
//! Supports team collaboration, channels, and direct messages.

use super::{Extension, ExtensionConfig, ExtensionContext, ExtensionError, ExtensionInfo, ExtensionResult, ExtensionStatus, MessageTarget, SendResult, ConnectionState};
use crate::channels::ChannelStatus;
use async_trait::async_trait;
use reqwest::{Client, ClientBuilder};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::{debug, error, info};
use tokio::sync::mpsc;

/// Mattermost extension configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MattermostExtensionConfig {
    /// Enable Mattermost channel
    pub enabled: bool,
    /// Mattermost server URL
    pub server_url: String,
    /// Bot access token
    pub access_token: String,
    /// Team name or ID
    pub team: String,
    /// Default channel
    pub default_channel: String,
    /// WebSocket URL (auto-derived from server_url if not set)
    pub websocket_url: Option<String>,
    /// Use TLS
    pub use_tls: bool,
    /// Connection timeout in seconds
    pub timeout_secs: u64,
    /// Maximum message length
    pub max_message_length: usize,
    /// Enable plugin mode
    pub use_plugin: bool,
}

impl Default for MattermostExtensionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            server_url: String::new(),
            access_token: String::new(),
            team: String::new(),
            default_channel: String::new(),
            websocket_url: None,
            use_tls: true,
            timeout_secs: 30,
            max_message_length: 16383,
            use_plugin: false,
        }
    }
}

/// Mattermost channel types
#[derive(Debug, Clone)]
pub enum MattermostChannelType {
    /// Public channel
    Public,
    /// Private channel
    Private,
    /// Direct message
    Direct,
    /// Group message
    Group,
    /// Direct message channel
   Dm,
}

/// Mattermost extension implementation
#[derive(Debug)]
pub struct MattermostExtension {
    info: ExtensionInfo,
    config: MattermostExtensionConfig,
    client: Option<Client>,
    status: ExtensionStatus,
    connection_state: ConnectionState,
}

impl MattermostExtension {
    /// Create a new Mattermost extension
    pub fn new() -> Self {
        Self {
            info: ExtensionInfo::new(
                "mattermost",
                "Mattermost",
                "Mattermost team collaboration extension",
                "1.0.0",
                "Carapace Team",
            )
            .with_feature(super::ExtensionFeature::Text)
            .with_feature(super::ExtensionFeature::Media)
            .with_feature(super::ExtensionFeature::GroupMessages)
            .with_feature(super::ExtensionFeature::DirectMessages)
            .with_feature(super::ExtensionFeature::Threads)
            .with_feature(super::ExtensionFeature::Reactions)
            .with_feature(super::ExtensionFeature::SelfHosted),
            config: MattermostExtensionConfig::default(),
            client: None,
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
        !self.config.server_url.is_empty() && !self.config.access_token.is_empty()
    }

    /// Get API base URL
    fn api_url(&self, path: &str) -> String {
        format!("{}/api/v4{}", self.config.server_url, path)
    }
}

impl Default for MattermostExtension {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Extension for MattermostExtension {
    fn info(&self) -> &ExtensionInfo {
        &self.info
    }

    async fn initialize(&mut self, _context: &ExtensionContext) -> ExtensionResult<()> {
        info!("Initializing Mattermost extension");
        Ok(())
    }

    async fn configure(
        &mut self,
        config: &ExtensionConfig,
    ) -> ExtensionResult<()> {
        if let Some(enabled) = config.get_typed::<bool>("enabled") {
            self.config.enabled = enabled;
        }
        if let Some(server_url) = config.get_typed::<String>("server_url") {
            self.config.server_url = server_url;
        }
        if let Some(access_token) = config.get_typed::<String>("access_token") {
            self.config.access_token = access_token;
        }
        if let Some(team) = config.get_typed::<String>("team") {
            self.config.team = team;
        }
        if let Some(default_channel) = config.get_typed::<String>("default_channel") {
            self.config.default_channel = default_channel;
        }
        if let Some(websocket_url) = config.get_typed::<String>("websocket_url") {
            self.config.websocket_url = Some(websocket_url);
        }
        if let Some(use_tls) = config.get_typed::<bool>("use_tls") {
            self.config.use_tls = use_tls;
        }
        if let Some(timeout) = config.get_typed::<u64>("timeout_secs") {
            self.config.timeout_secs = timeout;
        }
        if let Some(max_length) = config.get_typed::<usize>("max_message_length") {
            self.config.max_message_length = max_length;
        }
        if let Some(use_plugin) = config.get_typed::<bool>("use_plugin") {
            self.config.use_plugin = use_plugin;
        }

        // Initialize HTTP client if configured
        if self.is_configured() {
            let client = ClientBuilder::new()
                .timeout(std::time::Duration::from_secs(self.config.timeout_secs))
                .build()
                .map_err(|e| ExtensionError::Initialization(e.to_string()))?;
            self.client = Some(client);
        }

        Ok(())
    }

    async fn start(&mut self) -> ExtensionResult<()> {
        if !self.is_configured() {
            return Err(ExtensionError::Configuration(
                "Mattermost not configured. Set server_url and access_token.".into(),
            ));
        }

        self.status = ExtensionStatus::Starting;
        self.connection_state.status = ExtensionStatus::Starting;

        // Verify connection by fetching user info
        if let Some(ref client) = self.client {
            let response = client
                .get(format!("{}/users/me", self.api_url("")))
                .header("Authorization", format!("Bearer {}", self.config.access_token))
                .send()
                .await
                .map_err(|e| ExtensionError::Connection(e.to_string()))?;

            if !response.status().is_success() {
                let error = response.text().await.unwrap_or_default();
                return Err(ExtensionError::Authentication(format!(
                    "Failed to authenticate: {}",
                    error
                )));
            }
        }

        self.status = ExtensionStatus::Running;
        self.connection_state.status = ExtensionStatus::Running;
        self.connection_state.last_connected_at = Some(now_millis());
        self.connection_state.reconnect_attempts = 0;

        info!(
            "Mattermost extension started, connected to {}",
            self.config.server_url
        );
        Ok(())
    }

    async fn stop(&mut self) -> ExtensionResult<()> {
        self.status = ExtensionStatus::Stopping;
        self.connection_state.status = ExtensionStatus::Stopping;

        // Disconnect WebSocket if connected

        self.status = ExtensionStatus::Stopped;
        self.connection_state.status = ExtensionStatus::Stopped;
        self.connection_state.last_disconnected_at = Some(now_millis());

        info!("Mattermost extension stopped");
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
        let _client = self
            .client
            .as_ref()
            .ok_or_else(|| ExtensionError::Connection("Not connected".into()))?;

        let channel_id = match target {
            MessageTarget::Group(channel) => channel.clone(),
            MessageTarget::User(username) => {
                // Resolve username to DM channel ID
                format!("dm-{}", username)
            }
            MessageTarget::Thread { parent, .. } => match **parent {
                MessageTarget::Group(ref channel) => channel.clone(),
                MessageTarget::User(ref username) => format!("dm-{}", username),
                _ => {
                    return Err(ExtensionError::Message("Invalid target".into()));
                }
            },
            MessageTarget::Broadcast(_) => {
                return Err(ExtensionError::Message(
                    "Broadcast not supported for Mattermost".into(),
                ));
            }
        };

        // Truncate message if necessary
        let _text = if text.len() > self.config.max_message_length {
            &text[..self.config.max_message_length]
        } else {
            text
        };

        // In real implementation, create post via API
        let message_id = format!("mm-msg-{}", uuid::Uuid::new_v4());

        Ok(SendResult {
            channel: "mattermost".into(),
            message_id,
            destination: channel_id,
            timestamp: now_millis(),
        })
    }

    async fn send_media(
        &self,
        target: &MessageTarget,
        _media_url: &str,
        _caption: Option<&str>,
    ) -> ExtensionResult<SendResult> {
        let channel_id = match target {
            MessageTarget::Group(channel) => channel.clone(),
            MessageTarget::User(username) => format!("dm-{}", username),
            _ => {
                return Err(ExtensionError::Message(
                    "Invalid target for media".into(),
                ));
            }
        };

        // In real implementation, upload file and create post with attachment
        let message_id = format!("mm-media-{}", uuid::Uuid::new_v4());

        Ok(SendResult {
            channel: "mattermost".into(),
            message_id,
            destination: channel_id,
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

        if config.get("server_url").is_none() {
            return Err(ExtensionError::Configuration(
                "Mattermost server_url is required".into(),
            ));
        }
        if config.get("access_token").is_none() {
            return Err(ExtensionError::Configuration(
                "Mattermost access_token is required".into(),
            ));
        }

        Ok(())
    }

    fn default_config(&self) -> ExtensionConfig {
        let mut config = ExtensionConfig::new();
        config.set("enabled", serde_json::json!(false));
        config.set("server_url", serde_json::json!(""));
        config.set("access_token", serde_json::json!(""));
        config.set("team", serde_json::json!(""));
        config.set("default_channel", serde_json::json!(""));
        config.set("use_tls", serde_json::json!(true));
        config.set("timeout_secs", serde_json::json!(30));
        config.set("max_message_length", serde_json::json!(16383));
        config.set("use_plugin", serde_json::json!(false));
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
        let ext = MattermostExtension::new();
        let info = ext.info();

        assert_eq!(info.id, "mattermost");
        assert_eq!(info.name, "Mattermost");
        assert!(info.features.contains(&ExtensionFeature::Threads));
        assert!(info.features.contains(&ExtensionFeature::SelfHosted));
    }

    #[test]
    fn test_config_defaults() {
        let config = MattermostExtensionConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.timeout_secs, 30);
        assert_eq!(config.max_message_length, 16383);
    }

    #[tokio::test]
    async fn test_configure() {
        let mut ext = MattermostExtension::new();
        let mut config = ExtensionConfig::new();
        config.set("enabled", serde_json::json!(true));
        config.set("server_url", serde_json::json!("https://mattermost.example.com"));
        config.set("access_token", serde_json::json!("token123"));
        config.set("team", serde_json::json!("myteam"));

        ext.configure(&config).await.unwrap();
        assert!(ext.config.enabled);
        assert!(ext.client.is_some());
    }
}
