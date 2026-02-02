//! AstrBot Channel Implementation
//!
//! Provides messaging support via the AstrBot platform.
//! AstrBot is a multi-platform chat bot framework that supports
//! various chat platforms through a unified API.
//!
//! This channel enables:
//! - Integration with AstrBot's HTTP API and WebSocket
//! - Multi-platform message routing (receive from any platform, reply to same)
//! - Unified interface for different chat platforms supported by AstrBot
//! - Bidirectional message handling

use crate::messages::outbound::MessageContent;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

/// AstrBot channel configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AstrBotConfig {
    /// AstrBot server URL (e.g., "http://localhost:6180")
    pub server_url: String,
    /// Access token for AstrBot API authentication
    pub access_token: String,
    /// Bot identifier in AstrBot
    pub bot_id: Option<String>,
    /// Webhook URL for receiving messages (optional, uses WS if not set)
    pub webhook_url: Option<String>,
    /// Webhook secret for verification (optional)
    pub webhook_secret: Option<String>,
    /// Maximum message length
    #[serde(default = "default_max_message_length")]
    pub max_message_length: usize,
    /// Enable WebSocket for real-time updates
    #[serde(default = "default_enable_ws")]
    pub enable_websocket: bool,
    /// WebSocket reconnect interval in seconds
    #[serde(default = "default_reconnect_interval")]
    pub reconnect_interval: u64,
    /// Timeout for HTTP requests in seconds
    #[serde(default = "default_http_timeout")]
    pub http_timeout: u64,
}

fn default_max_message_length() -> usize {
    4096
}

fn default_enable_ws() -> bool {
    true
}

fn default_reconnect_interval() -> u64 {
    5
}

fn default_http_timeout() -> u64 {
    30
}

impl Default for AstrBotConfig {
    fn default() -> Self {
        Self {
            server_url: String::new(),
            access_token: String::new(),
            bot_id: None,
            webhook_url: None,
            webhook_secret: None,
            max_message_length: default_max_message_length(),
            enable_websocket: default_enable_ws(),
            reconnect_interval: default_reconnect_interval(),
            http_timeout: default_http_timeout(),
        }
    }
}

/// AstrBot channel error
#[derive(Debug, thiserror::Error)]
pub enum AstrBotError {
    #[error("Network error: {0}")]
    Network(String),
    #[error("API error: {0}")]
    Api(String),
    #[error("Parse error: {0}")]
    Parse(String),
    #[error("Authentication error: {0}")]
    Authentication(String),
    #[error("WebSocket error: {0}")]
    WebSocket(String),
    #[error("Not connected")]
    NotConnected,
    #[error("Unknown platform: {0}")]
    UnknownPlatform(String),
}

/// AstrBot platform types
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AstrBotPlatform {
    /// QQ
    Qq,
    /// QQ Guild
    QqGuild,
    /// Discord
    Discord,
    /// Telegram
    Telegram,
    /// WeChat
    Wechat,
    /// Slack
    Slack,
    /// Microsoft Teams
    Teams,
    /// LINE
    Line,
    /// Kook (KOOK)
    Kook,
    /// Custom/Other
    Other(String),
}

impl std::fmt::Display for AstrBotPlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Qq => write!(f, "qq"),
            Self::QqGuild => write!(f, "qq_guild"),
            Self::Discord => write!(f, "discord"),
            Self::Telegram => write!(f, "telegram"),
            Self::Wechat => write!(f, "wechat"),
            Self::Slack => write!(f, "slack"),
            Self::Teams => write!(f, "teams"),
            Self::Line => write!(f, "line"),
            Self::Kook => write!(f, "kook"),
            Self::Other(name) => write!(f, "other:{}", name),
        }
    }
}

impl Default for AstrBotPlatform {
    fn default() -> Self {
        Self::Other("unknown".to_string())
    }
}

/// Message sender information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AstrBotSender {
    /// User ID
    pub user_id: String,
    /// Nickname or display name
    pub nickname: Option<String>,
    /// Avatar URL
    pub avatar: Option<String>,
    /// Platform from which the user is messaging
    pub platform: AstrBotPlatform,
}

/// Message content from AstrBot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AstrBotMessage {
    /// Unique message ID
    pub message_id: String,
    /// Conversation/Channel ID
    pub conversation_id: String,
    /// Message sender information
    pub sender: AstrBotSender,
    /// Message type
    #[serde(default)]
    pub message_type: String,
    /// Message content (plain text or structured)
    pub content: String,
    /// Raw message data (for media, etc.)
    #[serde(default)]
    pub raw_content: serde_json::Value,
    /// Timestamp when message was sent
    pub timestamp: i64,
    /// Whether this is a group/channel message vs direct message
    pub is_group: bool,
    /// Reply-to message ID (if this is a reply)
    #[serde(default)]
    pub reply_to: Option<String>,
}

/// AstrBot API response types
#[derive(Debug, Deserialize)]
struct AstrBotApiResponse<T> {
    ok: bool,
    data: Option<T>,
    message: Option<String>,
}

/// AstrBot user/bot info response
#[derive(Debug, Deserialize)]
pub struct AstrBotUserInfo {
    pub user_id: String,
    pub nickname: String,
    pub avatar: Option<String>,
    pub platform: String,
}

/// AstrBot channel struct
#[derive(Debug)]
pub struct AstrBotChannel {
    config: AstrBotConfig,
    client: reqwest::Client,
    // Event sender for incoming messages
    event_tx: mpsc::Sender<MessageContent>,
    // WebSocket connection state
    ws_connection: Arc<
        tokio::sync::Mutex<
            Option<
                tokio_tungstenite::WebSocketStream<
                    tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
                >,
            >,
        >,
    >,
    // Connection status
    connected: Arc<tokio::sync::RwLock<bool>>,
}

impl AstrBotChannel {
    /// Create a new AstrBot channel
    pub fn new(config: AstrBotConfig, event_tx: mpsc::Sender<MessageContent>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(config.http_timeout))
            .build()
            .expect("Failed to build reqwest client");

        Self {
            config,
            client,
            event_tx,
            ws_connection: Arc::new(tokio::sync::Mutex::new(None)),
            connected: Arc::new(tokio::sync::RwLock::new(false)),
        }
    }

    /// Get the API base URL
    fn api_url(&self, path: &str) -> String {
        format!("{}/api/v1{}", self.config.server_url, path)
    }

    /// Send a request to the AstrBot API
    async fn api_request<T: for<'de> Deserialize<'de>>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<T, AstrBotError> {
        let mut request = self
            .client
            .request(method, self.api_url(path))
            .header(
                "Authorization",
                format!("Bearer {}", self.config.access_token),
            )
            .header("Content-Type", "application/json");

        if let Some(body) = body {
            request = request.json(&body);
        }

        let response = request
            .send()
            .await
            .map_err(|e| AstrBotError::Network(e.to_string()))?;

        if !response.status().is_success() {
            let error_text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());
            return Err(AstrBotError::Api(error_text));
        }

        response
            .json()
            .await
            .map_err(|e| AstrBotError::Parse(e.to_string()))
    }

    /// Send a text message to a conversation
    pub async fn send_message(
        &self,
        conversation_id: &str,
        content: &str,
    ) -> Result<String, AstrBotError> {
        let body = serde_json::json!({
            "conversation_id": conversation_id,
            "content": content,
        });

        let response: AstrBotApiResponse<serde_json::Value> = self
            .api_request(reqwest::Method::POST, "/message/send", Some(body))
            .await?;

        if !response.ok {
            return Err(AstrBotError::Api(
                response
                    .message
                    .unwrap_or_else(|| "Unknown error".to_string()),
            ));
        }

        // Extract message ID from response
        let message_id = response
            .data
            .and_then(|d| {
                d.get("message_id")
                    .and_then(|v| v.as_str().map(String::from))
            })
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

        Ok(message_id)
    }

    /// Send a message with optional extra data
    pub async fn send_message_ext(
        &self,
        conversation_id: &str,
        content: &str,
        platform: Option<AstrBotPlatform>,
        extra: Option<serde_json::Value>,
    ) -> Result<String, AstrBotError> {
        let mut body = serde_json::json!({
            "conversation_id": conversation_id,
            "content": content,
        });

        if let Some(p) = platform {
            body["platform"] = serde_json::json!(p.to_string());
        }

        if let Some(e) = extra {
            body["extra"] = e;
        }

        let response: AstrBotApiResponse<serde_json::Value> = self
            .api_request(reqwest::Method::POST, "/message/send", Some(body))
            .await?;

        if !response.ok {
            return Err(AstrBotError::Api(
                response
                    .message
                    .unwrap_or_else(|| "Unknown error".to_string()),
            ));
        }

        let message_id = response
            .data
            .and_then(|d| {
                d.get("message_id")
                    .and_then(|v| v.as_str().map(String::from))
            })
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

        Ok(message_id)
    }

    /// Send a reply to a message
    pub async fn send_reply(
        &self,
        conversation_id: &str,
        reply_to: &str,
        content: &str,
    ) -> Result<String, AstrBotError> {
        let body = serde_json::json!({
            "conversation_id": conversation_id,
            "content": content,
            "reply_to": reply_to,
        });

        self.send_message_ext(conversation_id, content, None, Some(body))
            .await
    }

    /// Get bot/user information
    pub async fn get_bot_info(&self) -> Result<Option<AstrBotUserInfo>, AstrBotError> {
        let response: AstrBotApiResponse<AstrBotUserInfo> = self
            .api_request(reqwest::Method::GET, "/bot/info", None)
            .await?;

        if response.ok {
            Ok(response.data)
        } else {
            Err(AstrBotError::Api(
                response
                    .message
                    .unwrap_or_else(|| "Unknown error".to_string()),
            ))
        }
    }

    /// Connect to AstrBot
    pub async fn connect(&mut self) -> Result<(), AstrBotError> {
        info!("Connecting to AstrBot at {}...", self.config.server_url);

        // Verify authentication
        let bot_info = self.get_bot_info().await?;
        match bot_info {
            Some(info) => {
                info!(
                    "Connected to AstrBot as {} ({})",
                    info.nickname, info.user_id
                );
            }
            None => {
                warn!("Connected to AstrBot but bot info not available");
            }
        }

        // Set connected status
        {
            let mut connected = self.connected.write().await;
            *connected = true;
        }

        // Start WebSocket connection if enabled
        if self.config.enable_websocket {
            self.start_websocket().await?;
        }

        Ok(())
    }

    /// Start WebSocket connection for real-time updates
    async fn start_websocket(&self) -> Result<(), AstrBotError> {
        let ws_url = format!("{}/api/v1/ws", self.config.server_url);

        let (ws_stream, _) = tokio_tungstenite::connect_async(&ws_url)
            .await
            .map_err(|e| AstrBotError::WebSocket(e.to_string()))?;

        info!("WebSocket connected to AstrBot");

        let mut ws_guard = self.ws_connection.lock().await;
        *ws_guard = Some(ws_stream);

        // Spawn a task to handle incoming WebSocket messages
        let event_tx = self.event_tx.clone();
        let ws_connection = Arc::clone(&self.ws_connection);
        let connected = Arc::clone(&self.connected);
        let reconnect_interval = self.config.reconnect_interval;

        tokio::spawn(async move {
            let mut interval =
                tokio::time::interval(std::time::Duration::from_secs(reconnect_interval));

            loop {
                let mut ws_read = ws_connection.lock().await;
                if ws_read.is_none() {
                    drop(ws_read);
                    interval.tick().await;
                    continue;
                }

                let read_result = tokio::select! {
                    result = ws_read.as_mut().unwrap().next() => result,
                    _ = interval.tick() => {
                        // Send ping to keep connection alive
                        let ping_result = {
                            let mut ws_write = ws_connection.lock().await;
                            if let Some(s) = ws_write.as_mut() {
                                s.send(tokio_tungstenite::tungstenite::Message::Ping(vec![])).await.ok()
                            } else {
                                None
                            }
                        };
                        if ping_result.is_none() {
                            // Connection lost, break to reconnect
                            let mut connected = connected.write().await;
                            *connected = false;
                            break;
                        }
                        continue;
                    }
                };

                drop(ws_read);

                match read_result {
                    Some(Ok(msg)) => {
                        if let tokio_tungstenite::tungstenite::Message::Text(text) = msg {
                            if let Ok(astrbot_msg) = serde_json::from_str::<AstrBotMessage>(&text) {
                                if let Ok(content) = Self::convert_message(&astrbot_msg) {
                                    if let Err(e) = event_tx.send(content).await {
                                        error!("Failed to send message to channel: {}", e);
                                    }
                                }
                            }
                        }
                    }
                    Some(Err(e)) => {
                        error!("WebSocket error: {}", e);
                        let mut connected = connected.write().await;
                        *connected = false;
                        break;
                    }
                    None => {
                        let mut connected = connected.write().await;
                        *connected = false;
                        break;
                    }
                }
            }
        });

        Ok(())
    }

    /// Convert AstrBot message to internal MessageContent
    fn convert_message(astrbot_msg: &AstrBotMessage) -> Result<MessageContent, AstrBotError> {
        // Extract text content from the message
        let text = if astrbot_msg.content.is_empty() {
            // Try to extract text from raw_content
            if let Some(text_field) = astrbot_msg.raw_content.get("text") {
                text_field.as_str().unwrap_or("").to_string()
            } else if let Some(segments) = astrbot_msg.raw_content.get("segments") {
                // Handle structured message segments
                let mut text = String::new();
                for seg in segments.as_array().unwrap_or(&vec![]) {
                    if let Some(text_seg) = seg.get("data").and_then(|d| d.get("text")) {
                        text.push_str(text_seg.as_str().unwrap_or(""));
                    }
                }
                text
            } else {
                return Err(AstrBotError::Parse(
                    "No text content found in message".to_string(),
                ));
            }
        } else {
            astrbot_msg.content.clone()
        };

        Ok(MessageContent::text(text))
    }

    /// Disconnect from AstrBot
    pub async fn disconnect(&mut self) -> Result<(), AstrBotError> {
        info!("Disconnecting from AstrBot...");

        // Close WebSocket connection
        {
            let mut ws_guard = self.ws_connection.lock().await;
            if let Some(mut stream) = ws_guard.take() {
                if let Err(e) = stream.close(None).await {
                    warn!("Error closing WebSocket: {}", e);
                }
            }
        }

        // Update connection status
        {
            let mut connected = self.connected.write().await;
            *connected = false;
        }

        info!("Disconnected from AstrBot");
        Ok(())
    }

    /// Check if connected
    pub async fn is_connected(&self) -> bool {
        *self.connected.read().await
    }

    /// Send a typing indicator
    pub async fn send_typing(&self, conversation_id: &str) -> Result<(), AstrBotError> {
        let body = serde_json::json!({
            "conversation_id": conversation_id,
        });

        let _: AstrBotApiResponse<()> = self
            .api_request(reqwest::Method::POST, "/message/typing", Some(body))
            .await?;

        Ok(())
    }

    /// Delete a message
    pub async fn delete_message(
        &self,
        conversation_id: &str,
        message_id: &str,
    ) -> Result<(), AstrBotError> {
        let body = serde_json::json!({
            "conversation_id": conversation_id,
            "message_id": message_id,
        });

        let response: AstrBotApiResponse<()> = self
            .api_request(reqwest::Method::DELETE, "/message/delete", Some(body))
            .await?;

        if response.ok {
            Ok(())
        } else {
            Err(AstrBotError::Api(
                response
                    .message
                    .unwrap_or_else(|| "Unknown error".to_string()),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_astrbot_platform_display() {
        assert_eq!(AstrBotPlatform::Qq.to_string(), "qq");
        assert_eq!(AstrBotPlatform::Discord.to_string(), "discord");
        assert_eq!(AstrBotPlatform::Telegram.to_string(), "telegram");
    }

    #[test]
    fn test_astrbot_config_defaults() {
        let config = AstrBotConfig::default();
        assert_eq!(config.max_message_length, 4096);
        assert!(config.enable_websocket);
        assert_eq!(config.reconnect_interval, 5);
        assert_eq!(config.http_timeout, 30);
    }

    #[test]
    fn test_astrbot_message_serialization() {
        let msg = AstrBotMessage {
            message_id: "test-123".to_string(),
            conversation_id: "conv-456".to_string(),
            sender: AstrBotSender {
                user_id: "user-789".to_string(),
                nickname: Some("TestUser".to_string()),
                avatar: None,
                platform: AstrBotPlatform::Discord,
            },
            message_type: "text".to_string(),
            content: "Hello, world!".to_string(),
            raw_content: serde_json::json!({}),
            timestamp: 1234567890,
            is_group: false,
            reply_to: None,
        };

        let json = serde_json::to_string(&msg).unwrap();
        let parsed: AstrBotMessage = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed.message_id, "test-123");
        assert_eq!(parsed.content, "Hello, world!");
    }
}
