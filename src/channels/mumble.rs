//! Mumble Channel Implementation
//!
//! Provides voice chat integration via the Mumble server (Murmur) REST API.
//! Supports text messages, channel management, and user information.

use crate::messages::outbound::MessageContent;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tracing::{debug, error, info};

/// Mumble channel configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MumbleConfig {
    /// Server URL (e.g., "https://mumble.example.com")
    pub server_url: String,
    /// API key for authentication
    pub api_key: String,
    /// Default channel ID to send messages to
    pub default_channel_id: Option<i32>,
    /// Whether to enable receiving messages
    pub enable_incoming: bool,
    /// Message polling interval in seconds
    pub poll_interval: u64,
}

impl Default for MumbleConfig {
    fn default() -> Self {
        Self {
            server_url: String::new(),
            api_key: String::new(),
            default_channel_id: None,
            enable_incoming: false,
            poll_interval: 5,
        }
    }
}

/// Mumble channel error
#[derive(Debug, thiserror::Error)]
pub enum MumbleError {
    #[error("Network error: {0}")]
    Network(String),
    #[error("API error: {0}")]
    Api(String),
    #[error("Authentication error: {0}")]
    Auth(String),
    #[error("Parse error: {0}")]
    Parse(String),
}

/// Mumble channel struct
#[derive(Debug)]
pub struct MumbleChannel {
    config: MumbleConfig,
    client: reqwest::Client,
    // Event sender for incoming messages
    event_tx: mpsc::Sender<MessageContent>,
}

impl MumbleChannel {
    /// Create a new Mumble channel
    pub fn new(config: MumbleConfig, event_tx: mpsc::Sender<MessageContent>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("Failed to build reqwest client");

        Self {
            config,
            client,
            event_tx,
        }
    }

    /// Get the API base URL
    fn api_url(&self, method: &str) -> String {
        format!("{}/api/1/{}", self.config.server_url, method)
    }

    /// Send a request to the Mumble API
    async fn api_request<T: for<'de> Deserialize<'de>>(
        &self,
        method: &str,
        body: Option<serde_json::Value>,
    ) -> Result<T, MumbleError> {
        let mut request = self
            .client
            .get(self.api_url(method))
            .header("Authorization", format!("Bearer {}", self.config.api_key));

        if let Some(body) = body {
            request = request.json(&body);
        }

        let response = request
            .send()
            .await
            .map_err(|e| MumbleError::Network(e.to_string()))?;

        if !response.status().is_success() {
            let error_text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());
            return Err(MumbleError::Api(error_text));
        }

        response
            .json()
            .await
            .map_err(|e| MumbleError::Parse(e.to_string()))
    }

    /// Send a text message to a channel
    pub async fn send_message(&self, channel_id: i32, text: &str) -> Result<(), MumbleError> {
        let body = serde_json::json!({
            "channelId": channel_id,
            "text": text,
        });

        self.api_request::<serde_json::Value>("sendMessage", Some(body))
            .await?;
        Ok(())
    }

    /// Send a private message to a user
    pub async fn send_private_message(
        &self,
        session_id: i32,
        text: &str,
    ) -> Result<(), MumbleError> {
        let body = serde_json::json!({
            "session": session_id,
            "text": text,
        });

        self.api_request::<serde_json::Value>("sendMessage", Some(body))
            .await?;
        Ok(())
    }

    /// Get server information
    pub async fn get_server_info(&self) -> Result<ServerInfo, MumbleError> {
        self.api_request("serverInfo", None).await
    }

    /// List all channels
    pub async fn list_channels(&self) -> Result<Vec<ChannelInfo>, MumbleError> {
        self.api_request("channels", None).await
    }

    /// Get channel by ID
    pub async fn get_channel(&self, channel_id: i32) -> Result<ChannelInfo, MumbleError> {
        self.api_request(&format!("channels/{}", channel_id), None)
            .await
    }

    /// List all connected users
    pub async fn list_users(&self) -> Result<Vec<UserInfo>, MumbleError> {
        self.api_request("users", None).await
    }

    /// Get user by session ID
    pub async fn get_user(&self, session_id: i32) -> Result<UserInfo, MumbleError> {
        self.api_request(&format!("users/{}", session_id), None)
            .await
    }

    /// Kick a user from the server
    pub async fn kick_user(
        &self,
        session_id: i32,
        reason: Option<&str>,
    ) -> Result<(), MumbleError> {
        let body = serde_json::json!({
            "session": session_id,
            "reason": reason.unwrap_or(""),
        });

        self.api_request::<serde_json::Value>("kickUser", Some(body))
            .await?;
        Ok(())
    }

    /// Move a user to a channel
    pub async fn move_user(&self, session_id: i32, channel_id: i32) -> Result<(), MumbleError> {
        let body = serde_json::json!({
            "session": session_id,
            "channelId": channel_id,
        });

        self.api_request::<serde_json::Value>("moveUser", Some(body))
            .await?;
        Ok(())
    }

    /// Mute/unmute a user
    pub async fn set_user_mute(&self, session_id: i32, muted: bool) -> Result<(), MumbleError> {
        let body = serde_json::json!({
            "session": session_id,
            "muted": muted,
        });

        self.api_request::<serde_json::Value>("muteUser", Some(body))
            .await?;
        Ok(())
    }

    /// Get server channels
    pub async fn get_root_channel(&self) -> Result<ChannelInfo, MumbleError> {
        self.api_request("channels/0", None).await
    }
}

/// Server information response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerInfo {
    pub id: i32,
    pub name: String,
    pub uptime: i64,
    pub users_online: i32,
    pub users_max: i32,
    pub bandwidth: i64,
    pub version: String,
}

/// Channel information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelInfo {
    pub id: i32,
    pub parent: Option<i32>,
    pub name: String,
    pub description: Option<String>,
    pub position: i32,
    pub users: i32,
}

/// User information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserInfo {
    pub session: i32,
    pub user_id: Option<i32>,
    pub name: String,
    pub channel_id: i32,
    pub is_muted: bool,
    pub is_deafened: bool,
    pub is_suppressed: bool,
    pub is_priority_speaker: bool,
    pub recording: bool,
    pub self_mute: bool,
    pub self_deaf: bool,
    pub version: String,
    pub onlinesecs: i64,
    pub bytes_per_sec: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mumble_config_default() {
        let config = MumbleConfig::default();
        assert!(config.server_url.is_empty());
        assert!(config.api_key.is_empty());
        assert!(config.default_channel_id.is_none());
    }

    #[test]
    fn test_server_info_serialization() {
        let json = r#"{
            "id": 1,
            "name": "Test Server",
            "uptime": 3600,
            "users_online": 5,
            "users_max": 100,
            "bandwidth": 1024000,
            "version": "1.4.0"
        }"#;

        let info: ServerInfo = serde_json::from_str(json).unwrap();
        assert_eq!(info.id, 1);
        assert_eq!(info.name, "Test Server");
        assert_eq!(info.users_online, 5);
    }

    #[test]
    fn test_channel_info_serialization() {
        let json = r#"{
            "id": 2,
            "parent": 1,
            "name": "General",
            "description": "General discussion",
            "position": 0,
            "users": 3
        }"#;

        let channel: ChannelInfo = serde_json::from_str(json).unwrap();
        assert_eq!(channel.id, 2);
        assert_eq!(channel.parent, Some(1));
        assert_eq!(channel.name, "General");
    }

    #[test]
    fn test_user_info_serialization() {
        let json = r#"{
            "session": 1,
            "user_id": 1,
            "name": "TestUser",
            "channel_id": 0,
            "is_muted": false,
            "is_deafened": false,
            "is_suppressed": false,
            "is_priority_speaker": false,
            "recording": false,
            "self_mute": true,
            "self_deaf": false,
            "version": "1.4.0",
            "onlinesecs": 3600,
            "bytes_per_sec": 1024
        }"#;

        let user: UserInfo = serde_json::from_str(json).unwrap();
        assert_eq!(user.session, 1);
        assert_eq!(user.name, "TestUser");
        assert!(user.self_mute);
    }
}
