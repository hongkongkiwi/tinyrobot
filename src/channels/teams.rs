//! Microsoft Teams channel plugin.
//!
//! Implements Microsoft Teams messaging via Microsoft Graph API.
//! Supports sending messages to channels, chats, and users.
//!
//! # Authentication
//! Requires a Microsoft Graph access token with appropriate permissions:
//! - `ChannelMessage.Send` - Send messages to channels
//! - `ChatMessage.Send` - Send messages to chats
//! - `Teamwork.Migrate.All` - For migration scenarios (optional)

use serde::{Deserialize, Serialize};
use std::time::Duration;
use uuid::Uuid;

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};

/// Microsoft Graph API error response
#[derive(Debug, Deserialize)]
struct GraphError {
    error: GraphErrorDetail,
}

#[derive(Debug, Deserialize)]
struct GraphErrorDetail {
    code: String,
    message: String,
}

/// Microsoft Teams channel plugin
pub struct TeamsChannel {
    /// Microsoft Graph API endpoint
    graph_endpoint: String,
    /// Access token for API
    access_token: String,
    /// Tenant ID
    tenant_id: String,
    /// Bot's Teams App ID
    bot_id: String,
    /// HTTP client
    http_client: reqwest::Client,
}

impl TeamsChannel {
    /// Create a new Teams channel.
    pub fn new(
        graph_endpoint: String,
        access_token: String,
        tenant_id: String,
        bot_id: String,
    ) -> Self {
        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .expect("Failed to create HTTP client");

        Self {
            graph_endpoint,
            access_token,
            tenant_id,
            bot_id,
            http_client,
        }
    }

    /// Set the access token (for token refresh)
    pub fn set_access_token(&mut self, token: String) {
        self.access_token = token;
    }

    /// Get authorization header
    fn auth_header(&self) -> String {
        format!("Bearer {}", self.access_token)
    }

    /// Send a message to a Teams channel
    async fn send_channel_message(
        &self,
        team_id: &str,
        channel_id: &str,
        content: &str,
    ) -> Result<String, BindingError> {
        let url = format!(
            "{}/teams/{}/channels/{}/messages",
            self.graph_endpoint, team_id, channel_id
        );

        let body = serde_json::json!({
            "body": {
                "contentType": "text",
                "content": content
            }
        });

        let response = self
            .http_client
            .post(&url)
            .header("Authorization", self.auth_header())
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| BindingError::CallError(format!("HTTP request failed: {}", e)))?;

        if response.status().is_success() {
            let json: serde_json::Value = response
                .json()
                .await
                .map_err(|e| BindingError::CallError(format!("Failed to parse response: {}", e)))?;

            let message_id = json
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| BindingError::CallError("No message ID in response".to_string()))?;

            Ok(message_id)
        } else {
            let status = response.status();
            let text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());

            // Try to parse Graph error
            if let Ok(graph_err) = serde_json::from_str::<GraphError>(&text) {
                Err(BindingError::CallError(format!(
                    "Graph API error {}: {} - {}",
                    status, graph_err.error.code, graph_err.error.message
                )))
            } else {
                Err(BindingError::CallError(format!(
                    "Graph API error {}: {}",
                    status, text
                )))
            }
        }
    }

    /// Send a message to a chat (1:1 or group)
    async fn send_chat_message(
        &self,
        chat_id: &str,
        content: &str,
    ) -> Result<String, BindingError> {
        let url = format!("{}/chats/{}/messages", self.graph_endpoint, chat_id);

        let body = serde_json::json!({
            "body": {
                "contentType": "text",
                "content": content
            }
        });

        let response = self
            .http_client
            .post(&url)
            .header("Authorization", self.auth_header())
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| BindingError::CallError(format!("HTTP request failed: {}", e)))?;

        if response.status().is_success() {
            let json: serde_json::Value = response
                .json()
                .await
                .map_err(|e| BindingError::CallError(format!("Failed to parse response: {}", e)))?;

            let message_id = json
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| BindingError::CallError("No message ID in response".to_string()))?;

            Ok(message_id)
        } else {
            let status = response.status();
            let text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());

            if let Ok(graph_err) = serde_json::from_str::<GraphError>(&text) {
                Err(BindingError::CallError(format!(
                    "Graph API error {}: {} - {}",
                    status, graph_err.error.code, graph_err.error.message
                )))
            } else {
                Err(BindingError::CallError(format!(
                    "Graph API error {}: {}",
                    status, text
                )))
            }
        }
    }

    /// Send a message using Bot Framework (for proactive messages)
    async fn send_bot_message(
        &self,
        service_url: &str,
        conversation_id: &str,
        content: &str,
    ) -> Result<String, BindingError> {
        // Bot Framework uses a different endpoint structure
        let url = format!(
            "{}/v3/conversations/{}/activities",
            service_url, conversation_id
        );

        let body = serde_json::json!({
            "type": "message",
            "text": content,
            "from": {
                "id": self.bot_id,
                "name": "Bot"
            }
        });

        let response = self
            .http_client
            .post(&url)
            .header("Authorization", self.auth_header())
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| BindingError::CallError(format!("HTTP request failed: {}", e)))?;

        if response.status().is_success() {
            let json: serde_json::Value = response
                .json()
                .await
                .map_err(|e| BindingError::CallError(format!("Failed to parse response: {}", e)))?;

            let message_id = json
                .get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| Uuid::new_v4().to_string());

            Ok(message_id)
        } else {
            let status = response.status();
            let text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());
            Err(BindingError::CallError(format!(
                "Bot Framework error {}: {}",
                status, text
            )))
        }
    }

    /// Parse destination to determine message type
    fn parse_destination(&self, to: &str) -> DestinationType {
        // Format: "team:<team_id>:<channel_id>" for channel messages
        // Format: "chat:<chat_id>" for chat messages
        // Format: "user:<user_id>" for 1:1 messages (requires creating chat first)
        // Format: "bot:<conversation_id>:<service_url>" for bot framework messages

        if let Some(rest) = to.strip_prefix("team:") {
            let parts: Vec<&str> = rest.split(':').collect();
            if parts.len() == 2 {
                return DestinationType::Channel {
                    team_id: parts[0].to_string(),
                    channel_id: parts[1].to_string(),
                };
            }
        } else if let Some(chat_id) = to.strip_prefix("chat:") {
            return DestinationType::Chat {
                chat_id: chat_id.to_string(),
            };
        } else if let Some(rest) = to.strip_prefix("bot:") {
            let parts: Vec<&str> = rest.splitn(2, ':').collect();
            if parts.len() == 2 {
                return DestinationType::BotFramework {
                    conversation_id: parts[0].to_string(),
                    service_url: parts[1].to_string(),
                };
            }
        }

        // Default to treating as chat ID
        DestinationType::Chat {
            chat_id: to.to_string(),
        }
    }
}

/// Destination type for Teams messages
enum DestinationType {
    /// Send to a channel in a team
    Channel { team_id: String, channel_id: String },
    /// Send to a chat (1:1 or group)
    Chat { chat_id: String },
    /// Send via Bot Framework
    BotFramework {
        conversation_id: String,
        service_url: String,
    },
}

impl Default for TeamsChannel {
    fn default() -> Self {
        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .expect("Failed to create HTTP client");

        Self {
            graph_endpoint: "https://graph.microsoft.com/v1.0".to_string(),
            access_token: String::new(),
            tenant_id: String::new(),
            bot_id: "teams-bot".to_string(),
            http_client,
        }
    }
}

impl ChannelPluginInstance for TeamsChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "teams".to_string(),
            label: "Microsoft Teams".to_string(),
            selection_label: "Teams Channel".to_string(),
            docs_path: "".to_string(),
            blurb: "Microsoft Teams messaging via Graph API".to_string(),
            order: 55,
        })
    }

    fn get_capabilities(&self) -> Result<ChannelCapabilities, BindingError> {
        Ok(ChannelCapabilities {
            media: true,
            polls: true,
            reactions: true,
            edit: true,
            unsend: true,
            threads: true,
            ..Default::default()
        })
    }

    fn send_text(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        // Create a tokio runtime for async execution in sync context
        let rt = tokio::runtime::Handle::try_current()
            .map_err(|e| BindingError::CallError(format!("No async runtime: {}", e)))?;

        let dest = self.parse_destination(&ctx.to);

        let message_id = match dest {
            DestinationType::Channel {
                team_id,
                channel_id,
            } => rt.block_on(self.send_channel_message(&team_id, &channel_id, &ctx.text)),
            DestinationType::Chat { chat_id } => {
                rt.block_on(self.send_chat_message(&chat_id, &ctx.text))
            }
            DestinationType::BotFramework {
                conversation_id,
                service_url,
            } => rt.block_on(self.send_bot_message(&service_url, &conversation_id, &ctx.text)),
        }?;

        tracing::info!(
            channel = "teams",
            to = %ctx.to,
            message_id = %message_id,
            "[teams] Sent message"
        );

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(message_id),
            error: None,
            retryable: false,
            conversation_id: Some(ctx.to.clone()),
            to_jid: Some(format!("{}@teams", ctx.to)),
            poll_id: None,
        })
    }

    fn send_media(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        // For media, we need to upload the file first and then send a reference
        // This is a simplified implementation that sends a message with media URL

        let media_url = ctx.media_url.as_deref().unwrap_or("No media URL provided");

        let message = format!("{}", media_url);

        let rt = tokio::runtime::Handle::try_current()
            .map_err(|e| BindingError::CallError(format!("No async runtime: {}", e)))?;

        let dest = self.parse_destination(&ctx.to);

        let message_id = match dest {
            DestinationType::Channel {
                team_id,
                channel_id,
            } => rt.block_on(self.send_channel_message(&team_id, &channel_id, &message)),
            DestinationType::Chat { chat_id } => {
                rt.block_on(self.send_chat_message(&chat_id, &message))
            }
            DestinationType::BotFramework {
                conversation_id,
                service_url,
            } => rt.block_on(self.send_bot_message(&service_url, &conversation_id, &message)),
        }?;

        tracing::info!(
            channel = "teams",
            to = %ctx.to,
            message_id = %message_id,
            "[teams] Sent media message"
        );

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(message_id),
            error: None,
            retryable: false,
            conversation_id: Some(ctx.to.clone()),
            to_jid: Some(format!("{}@teams", ctx.to)),
            poll_id: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_teams_get_info() {
        let ch = TeamsChannel::default();
        let info = ch.get_info().unwrap();
        assert_eq!(info.id, "teams");
        assert_eq!(info.label, "Microsoft Teams");
    }

    #[test]
    fn test_teams_get_capabilities() {
        let ch = TeamsChannel::default();
        let caps = ch.get_capabilities().unwrap();
        assert!(caps.media);
        assert!(caps.polls);
        assert!(caps.reactions);
        assert!(caps.edit);
        assert!(caps.unsend);
        assert!(caps.threads);
    }

    #[test]
    fn test_parse_destination_team() {
        let ch = TeamsChannel::default();
        let dest = ch.parse_destination("team:team-123:channel-456");
        match dest {
            DestinationType::Channel {
                team_id,
                channel_id,
            } => {
                assert_eq!(team_id, "team-123");
                assert_eq!(channel_id, "channel-456");
            }
            _ => panic!("Expected Channel destination"),
        }
    }

    #[test]
    fn test_parse_destination_chat() {
        let ch = TeamsChannel::default();
        let dest = ch.parse_destination("chat:chat-123");
        match dest {
            DestinationType::Chat { chat_id } => {
                assert_eq!(chat_id, "chat-123");
            }
            _ => panic!("Expected Chat destination"),
        }
    }

    #[test]
    fn test_parse_destination_bot() {
        let ch = TeamsChannel::default();
        let dest = ch.parse_destination("bot:conv-123:https://service.url/");
        match dest {
            DestinationType::BotFramework {
                conversation_id,
                service_url,
            } => {
                assert_eq!(conversation_id, "conv-123");
                assert_eq!(service_url, "https://service.url/");
            }
            _ => panic!("Expected BotFramework destination"),
        }
    }

    #[test]
    fn test_parse_destination_default() {
        let ch = TeamsChannel::default();
        let dest = ch.parse_destination("some-random-id");
        match dest {
            DestinationType::Chat { chat_id } => {
                assert_eq!(chat_id, "some-random-id");
            }
            _ => panic!("Expected Chat destination for default"),
        }
    }
}
