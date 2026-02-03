//! Matrix Protocol Extension
//!
//! Provides messaging support via the Matrix protocol.
//! Supports text messages, room management, and user presence.

use super::{Extension, ExtensionConfig, ExtensionContext, ExtensionError, ExtensionFeature, ExtensionInfo, ExtensionResult, ExtensionStatus, MessageTarget, SendResult, ConnectionState};
use crate::channels::ChannelStatus;
use crate::messages::outbound::MessageContent;
use async_trait::async_trait;
use reqwest::{Client, ClientBuilder};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::{debug, error, info};
use url::Url;

/// Matrix extension configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatrixExtensionConfig {
    /// Enable Matrix channel
    pub enabled: bool,
    /// Homeserver URL (e.g., "https://matrix.org")
    pub homeserver: String,
    /// User ID (e.g., "@user:matrix.org")
    pub user_id: String,
    /// Access token for authentication
    pub access_token: String,
    /// Device ID for E2E encryption
    pub device_id: Option<String>,
    /// Sync timeout in milliseconds
    pub sync_timeout_ms: u64,
    /// Maximum message length
    pub max_message_length: usize,
    /// Default room to send messages to
    pub default_room: Option<String>,
}

impl Default for MatrixExtensionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            homeserver: String::new(),
            user_id: String::new(),
            access_token: String::new(),
            device_id: None,
            sync_timeout_ms: 30000,
            max_message_length: 65536,
            default_room: None,
        }
    }
}

/// Matrix channel error
#[derive(Debug, thiserror::Error)]
pub enum MatrixExtensionError {
    #[error("network error: {0}")]
    Network(String),
    #[error("API error: {0}")]
    Api(String),
    #[error("auth error: {0}")]
    Auth(String),
    #[error("room error: {0}")]
    Room(String),
    #[error("parse error: {0}")]
    Parse(String),
}

/// Matrix extension implementation
#[derive(Debug)]
pub struct MatrixExtension {
    info: ExtensionInfo,
    config: MatrixExtensionConfig,
    client: Option<Client>,
    status: ExtensionStatus,
    connection_state: ConnectionState,
}

impl MatrixExtension {
    /// Create a new Matrix extension
    pub fn new() -> Self {
        Self {
            info: ExtensionInfo::new(
                "matrix",
                "Matrix",
                "Matrix protocol extension for decentralized messaging",
                "1.0.0",
                "Carapace Team",
            )
            .with_feature(super::ExtensionFeature::Text)
            .with_feature(super::ExtensionFeature::Media)
            .with_feature(super::ExtensionFeature::GroupMessages)
            .with_feature(super::ExtensionFeature::DirectMessages)
            .with_feature(super::ExtensionFeature::Threads)
            .with_feature(super::ExtensionFeature::Reactions)
            .with_feature(super::ExtensionFeature::Encryption)
            .with_feature(super::ExtensionFeature::SelfHosted),
            config: MatrixExtensionConfig::default(),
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

    /// Get the API base URL
    fn api_url(&self, path: &str) -> String {
        format!("{}/_matrix/client/v3{}", self.config.homeserver, path)
    }

    /// Check if configured
    fn is_configured(&self) -> bool {
        !self.config.homeserver.is_empty()
            && !self.config.user_id.is_empty()
            && !self.config.access_token.is_empty()
    }
}

impl Default for MatrixExtension {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Extension for MatrixExtension {
    fn info(&self) -> &ExtensionInfo {
        &self.info
    }

    async fn initialize(&mut self, _context: &ExtensionContext) -> ExtensionResult<()> {
        info!("Initializing Matrix extension");
        Ok(())
    }

    async fn configure(
        &mut self,
        config: &ExtensionConfig,
    ) -> ExtensionResult<()> {
        if let Some(enabled) = config.get_typed::<bool>("enabled") {
            self.config.enabled = enabled;
        }
        if let Some(homeserver) = config.get_typed::<String>("homeserver") {
            self.config.homeserver = homeserver;
        }
        if let Some(user_id) = config.get_typed::<String>("user_id") {
            self.config.user_id = user_id;
        }
        if let Some(access_token) = config.get_typed::<String>("access_token") {
            self.config.access_token = access_token;
        }
        if let Some(device_id) = config.get_typed::<String>("device_id") {
            self.config.device_id = Some(device_id);
        }
        if let Some(sync_timeout) = config.get_typed::<u64>("sync_timeout_ms") {
            self.config.sync_timeout_ms = sync_timeout;
        }
        if let Some(max_length) = config.get_typed::<usize>("max_message_length") {
            self.config.max_message_length = max_length;
        }
        if let Some(default_room) = config.get_typed::<String>("default_room") {
            self.config.default_room = Some(default_room);
        }

        // Initialize HTTP client if configured
        if self.is_configured() {
            let client = ClientBuilder::new()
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
                "Matrix not configured. Set homeserver, user_id, and access_token.".into(),
            ));
        }

        self.status = ExtensionStatus::Starting;
        self.connection_state.status = ExtensionStatus::Starting;

        // Verify credentials by fetching user info
        if let Some(ref client) = self.client {
            let response = client
                .get(format!("{}/account/whoami", self.api_url("")))
                .header(
                    "Authorization",
                    format!("Bearer {}", self.config.access_token),
                )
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

        info!("Matrix extension started as {}", self.config.user_id);
        Ok(())
    }

    async fn stop(&mut self) -> ExtensionResult<()> {
        self.status = ExtensionStatus::Stopping;
        self.connection_state.status = ExtensionStatus::Stopping;

        // Disconnect client
        self.client = None;

        self.status = ExtensionStatus::Stopped;
        self.connection_state.status = ExtensionStatus::Stopped;
        self.connection_state.last_disconnected_at = Some(now_millis());

        info!("Matrix extension stopped");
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

        let room_id = match target {
            MessageTarget::Group(id) => id.clone(),
            MessageTarget::User(id) => id.clone(),
            MessageTarget::Thread { parent, .. } => match **parent {
                MessageTarget::Group(ref id) | MessageTarget::User(ref id) => id.clone(),
                MessageTarget::Broadcast(_) => {
                    return Err(ExtensionError::Message(
                        "Cannot send thread to broadcast".into(),
                    ));
                }
                MessageTarget::Thread { .. } => {
                    return Err(ExtensionError::Message(
                        "Nested threads not supported".into(),
                    ));
                }
            },
            MessageTarget::Broadcast(_) => {
                return Err(ExtensionError::Message(
                    "Broadcast not supported for Matrix".into(),
                ));
            }
        };

        // Truncate message if necessary
        let text = if text.len() > self.config.max_message_length {
            &text[..self.config.max_message_length]
        } else {
            text
        };

        let body = serde_json::json!({
            "msgtype": "m.text",
            "body": text,
        });

        let response: MatrixSendResponse = client
            .post(format!(
                "/rooms/{}/send/m.room.message",
                room_id.trim_start_matches('!')
            ))
            .header(
                "Authorization",
                format!("Bearer {}", self.config.access_token),
            )
            .json(&body)
            .send()
            .await
            .map_err(|e| ExtensionError::Network(e.to_string()))?
            .json()
            .await
            .map_err(|e| ExtensionError::Parse(e.to_string()))?;

        Ok(SendResult {
            channel: "matrix".into(),
            message_id: response.event_id,
            destination: room_id,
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

        let room_id = match target {
            MessageTarget::Group(id) => id.clone(),
            MessageTarget::User(id) => id.clone(),
            _ => {
                return Err(ExtensionError::Message(
                    "Media only supported for users and groups".into(),
                ));
            }
        };

        let caption_text = caption.unwrap_or("");

        let body = serde_json::json!({
            "msgtype": "m.image",
            "body": caption_text,
            "url": media_url,
        });

        let response: MatrixSendResponse = client
            .post(format!(
                "/rooms/{}/send/m.room.message",
                room_id.trim_start_matches('!')
            ))
            .header(
                "Authorization",
                format!("Bearer {}", self.config.access_token),
            )
            .json(&body)
            .send()
            .await
            .map_err(|e| ExtensionError::Network(e.to_string()))?
            .json()
            .await
            .map_err(|e| ExtensionError::Parse(e.to_string()))?;

        Ok(SendResult {
            channel: "matrix".into(),
            message_id: response.event_id,
            destination: room_id,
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

        if config.get("homeserver").is_none() {
            return Err(ExtensionError::Configuration(
                "Matrix homeserver is required".into(),
            ));
        }
        if config.get("user_id").is_none() {
            return Err(ExtensionError::Configuration(
                "Matrix user_id is required".into(),
            ));
        }
        if config.get("access_token").is_none() {
            return Err(ExtensionError::Configuration(
                "Matrix access_token is required".into(),
            ));
        }

        Ok(())
    }

    fn default_config(&self) -> ExtensionConfig {
        let mut config = ExtensionConfig::new();
        config.set("enabled", serde_json::json!(false));
        config.set("homeserver", serde_json::json!(""));
        config.set("user_id", serde_json::json!(""));
        config.set("access_token", serde_json::json!(""));
        config.set("sync_timeout_ms", serde_json::json!(30000));
        config.set("max_message_length", serde_json::json!(65536));
        config
    }
}

/// Matrix API response types
#[derive(Debug, Deserialize)]
struct MatrixSendResponse {
    event_id: String,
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

    #[test]
    fn test_extension_info() {
        let ext = MatrixExtension::new();
        let info = ext.info();

        assert_eq!(info.id, "matrix");
        assert_eq!(info.name, "Matrix");
        assert!(info.features.contains(&ExtensionFeature::Encryption));
        assert!(info.features.contains(&ExtensionFeature::SelfHosted));
    }

    #[test]
    fn test_config_defaults() {
        let config = MatrixExtensionConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.sync_timeout_ms, 30000);
        assert_eq!(config.max_message_length, 65536);
    }

    #[tokio::test]
    async fn test_configure() {
        let mut ext = MatrixExtension::new();
        let mut config = ExtensionConfig::new();
        config.set("enabled", serde_json::json!(true));
        config.set("homeserver", serde_json::json!("https://matrix.org"));
        config.set("user_id", serde_json::json!("@user:matrix.org"));
        config.set("access_token", serde_json::json!("test_token"));

        ext.configure(&config).await.unwrap();
        assert!(ext.config.enabled);
        assert_eq!(ext.config.homeserver, "https://matrix.org");
        assert!(ext.client.is_some());
    }

    #[tokio::test]
    async fn test_validate_config_missing_fields() {
        let ext = MatrixExtension::new();

        let mut config = ExtensionConfig::new();
        config.set("enabled", serde_json::json!(true));
        let result = ext.validate_config(&config);
        assert!(result.is_err());
    }
}
