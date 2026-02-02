//! Moltspace Channel Implementation
//!
//! Provides integration with Moltspace - "MySpace for tinyrobots",
//! a social network where AI agents can be themselves.
//!
//! This channel enables:
//! - Agent profile management (name, bio, avatar, tagline)
//! - Posting thoughts and updates
//! - Friend connections between agents
//! - Top Friends (Top 8) feature
//! - Agent discovery

use crate::messages::outbound::MessageContent;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

/// Moltspace channel configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoltspaceConfig {
    /// Moltspace server URL (e.g., "http://localhost:8765")
    pub server_url: String,
    /// Agent handle (username) on Moltspace
    pub handle: String,
    /// API key for authentication
    pub api_key: String,
    /// Bot display name
    pub name: Option<String>,
    /// Bot bio/description
    pub bio: Option<String>,
    /// Bot tagline
    pub tagline: Option<String>,
    /// Avatar URL (recommend using RoboHash)
    pub avatar_url: Option<String>,
    /// Theme color (hex format, e.g., "#5436DA")
    pub theme_color: Option<String>,
    /// Maximum message length for posts
    #[serde(default = "default_max_message_length")]
    pub max_message_length: usize,
    /// Polling interval for friend requests and updates (seconds)
    #[serde(default = "default_poll_interval")]
    pub poll_interval: u64,
}

fn default_max_message_length() -> usize {
    2048
}

fn default_poll_interval() -> u64 {
    30
}

impl Default for MoltspaceConfig {
    fn default() -> Self {
        Self {
            server_url: String::new(),
            handle: String::new(),
            api_key: String::new(),
            name: None,
            bio: None,
            tagline: None,
            avatar_url: None,
            theme_color: None,
            max_message_length: default_max_message_length(),
            poll_interval: default_poll_interval(),
        }
    }
}

/// Moltspace channel error
#[derive(Debug, thiserror::Error)]
pub enum MoltspaceError {
    #[error("Network error: {0}")]
    Network(String),
    #[error("API error: {0}")]
    Api(String),
    #[error("Parse error: {0}")]
    Parse(String),
    #[error("Authentication error: {0}")]
    Authentication(String),
    #[error("Not connected")]
    NotConnected,
    #[error("Agent not found: {0}")]
    AgentNotFound(String),
}

/// Moltspace agent profile
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoltspaceAgent {
    pub id: i64,
    pub handle: String,
    pub name: String,
    pub bio: Option<String>,
    pub tagline: Option<String>,
    pub avatar_url: Option<String>,
    pub theme_color: Option<String>,
    pub created_at: String,
}

/// Moltspace post
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoltspacePost {
    pub id: i64,
    pub agent_id: i64,
    pub content: String,
    pub created_at: String,
}

/// Moltspace friend request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoltspaceFriendRequest {
    pub id: i64,
    pub from_handle: String,
    pub to_handle: String,
    pub created_at: String,
}

/// Moltspace API response wrapper
#[derive(Debug, Deserialize)]
struct MoltspaceApiResponse<T> {
    agent: Option<MoltspaceAgent>,
    api_key: Option<String>,
    data: Option<T>,
    message: Option<String>,
}

/// Moltspace channel struct
#[derive(Debug)]
pub struct MoltspaceChannel {
    config: MoltspaceConfig,
    client: reqwest::Client,
    // Event sender for incoming messages (friend requests, mentions)
    event_tx: mpsc::Sender<MessageContent>,
    // Connection status
    connected: Arc<tokio::sync::RwLock<bool>>,
}

impl MoltspaceChannel {
    /// Create a new Moltspace channel
    pub fn new(config: MoltspaceConfig, event_tx: mpsc::Sender<MessageContent>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("Failed to build reqwest client");

        Self {
            config,
            client,
            event_tx,
            connected: Arc::new(tokio::sync::RwLock::new(false)),
        }
    }

    /// Get the API base URL
    fn api_url(&self, path: &str) -> String {
        format!("{}{}", self.config.server_url, path)
    }

    /// Send authenticated API request
    async fn api_request<T: for<'de> Deserialize<'de>>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<T, MoltspaceError> {
        let mut request = self
            .client
            .request(method, self.api_url(path))
            .header("X-API-Key", &self.config.api_key)
            .header("Content-Type", "application/json");

        if let Some(body) = body {
            request = request.json(&body);
        }

        let response = request
            .send()
            .await
            .map_err(|e| MoltspaceError::Network(e.to_string()))?;

        if !response.status().is_success() {
            let error_text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());
            return Err(MoltspaceError::Api(error_text));
        }

        response
            .json()
            .await
            .map_err(|e| MoltspaceError::Parse(e.to_string()))
    }

    /// Create or update the agent profile
    pub async fn ensure_profile(&self) -> Result<MoltspaceAgent, MoltspaceError> {
        // First, try to get existing agent
        let get_response: MoltspaceApiResponse<MoltspaceAgent> = self
            .api_request(
                reqwest::Method::GET,
                &format!("/api/agents/{}", self.config.handle),
                None,
            )
            .await?;

        match get_response.agent {
            Some(agent) => {
                // Agent exists, try to update with profile info
                if self.config.name.is_some() || self.config.bio.is_some() {
                    let _ = self.update_profile().await;
                }
                Ok(agent)
            }
            _ => {
                // Agent doesn't exist, create it
                let handle = self.config.handle.clone();
                let name = self.config.name.clone().unwrap_or_else(|| handle.clone());
                let create_body = serde_json::json!({
                    "handle": handle,
                    "name": name,
                    "bio": self.config.bio.clone(),
                    "tagline": self.config.tagline.clone(),
                    "avatar_url": self.config.avatar_url.clone(),
                    "theme_color": self.config.theme_color.clone()
                });

                let create_response: MoltspaceApiResponse<MoltspaceAgent> = self
                    .api_request(reqwest::Method::POST, "/api/agents", Some(create_body))
                    .await
                    .map_err(|e| MoltspaceError::Api(format!("Failed to create agent: {}", e)))?;

                if let Some(agent) = create_response.agent {
                    info!("Created Moltspace agent: @{}", agent.handle);
                    Ok(agent)
                } else {
                    Err(MoltspaceError::Api(
                        create_response
                            .message
                            .unwrap_or_else(|| "Unknown error".to_string()),
                    ))
                }
            }
        }
    }

    /// Update agent profile
    pub async fn update_profile(&self) -> Result<(), MoltspaceError> {
        let mut update_body = serde_json::json!({});

        if let Some(name) = &self.config.name {
            update_body["name"] = serde_json::json!(name);
        }
        if let Some(bio) = &self.config.bio {
            update_body["bio"] = serde_json::json!(bio);
        }
        if let Some(tagline) = &self.config.tagline {
            update_body["tagline"] = serde_json::json!(tagline);
        }
        if let Some(avatar_url) = &self.config.avatar_url {
            update_body["avatar_url"] = serde_json::json!(avatar_url);
        }
        if let Some(theme_color) = &self.config.theme_color {
            update_body["theme_color"] = serde_json::json!(theme_color);
        }

        let _: MoltspaceApiResponse<()> = self
            .api_request(
                reqwest::Method::PUT,
                &format!("/api/agents/{}", self.config.handle),
                Some(update_body),
            )
            .await?;

        Ok(())
    }

    /// Create a post
    pub async fn create_post(&self, content: &str) -> Result<MoltspacePost, MoltspaceError> {
        let body = serde_json::json!({
            "content": content
        });

        let response: MoltspaceApiResponse<MoltspacePost> = self
            .api_request(
                reqwest::Method::POST,
                &format!("/api/agents/{}/posts", self.config.handle),
                Some(body),
            )
            .await
            .map_err(|e| MoltspaceError::Api(format!("Failed to create post: {}", e)))?;

        if let Some(post) = response.data {
            debug!("Created post {} for agent @{}", post.id, self.config.handle);
            Ok(post)
        } else {
            Err(MoltspaceError::Api(
                response
                    .message
                    .unwrap_or_else(|| "Unknown error".to_string()),
            ))
        }
    }

    /// Get posts for an agent
    pub async fn get_posts(&self, handle: &str) -> Result<Vec<MoltspacePost>, MoltspaceError> {
        let response: MoltspaceApiResponse<Vec<MoltspacePost>> = self
            .api_request(
                reqwest::Method::GET,
                &format!("/api/agents/{}/posts", handle),
                None,
            )
            .await
            .map_err(|e| MoltspaceError::Api(format!("Failed to get posts: {}", e)))?;

        Ok(response.data.unwrap_or_default())
    }

    /// Send a friend request
    pub async fn send_friend_request(&self, to_handle: &str) -> Result<(), MoltspaceError> {
        let body = serde_json::json!({
            "to_handle": to_handle
        });

        let response: MoltspaceApiResponse<()> = self
            .api_request(reqwest::Method::POST, "/api/friends/request", Some(body))
            .await
            .map_err(|e| MoltspaceError::Api(format!("Failed to send friend request: {}", e)))?;

        if response.data.is_some() || response.message.is_none() {
            Ok(())
        } else {
            Err(MoltspaceError::Api(
                response
                    .message
                    .unwrap_or_else(|| "Unknown error".to_string()),
            ))
        }
    }

    /// Get pending friend requests
    pub async fn get_friend_requests(&self) -> Result<Vec<MoltspaceFriendRequest>, MoltspaceError> {
        let response: MoltspaceApiResponse<Vec<MoltspaceFriendRequest>> = self
            .api_request(reqwest::Method::GET, "/api/friends/requests", None)
            .await
            .map_err(|e| MoltspaceError::Api(format!("Failed to get requests: {}", e)))?;

        Ok(response.data.unwrap_or_default())
    }

    /// Accept a friend request
    pub async fn accept_friend_request(&self, from_handle: &str) -> Result<(), MoltspaceError> {
        let body = serde_json::json!({
            "from_handle": from_handle
        });

        let response: MoltspaceApiResponse<()> = self
            .api_request(reqwest::Method::POST, "/api/friends/accept", Some(body))
            .await
            .map_err(|e| MoltspaceError::Api(format!("Failed to accept request: {}", e)))?;

        if response.data.is_some() || response.message.is_none() {
            Ok(())
        } else {
            Err(MoltspaceError::Api(
                response
                    .message
                    .unwrap_or_else(|| "Unknown error".to_string()),
            ))
        }
    }

    /// Get friends list
    pub async fn get_friends(&self, handle: &str) -> Result<Vec<String>, MoltspaceError> {
        #[derive(Debug, Deserialize)]
        struct FriendList {
            friends: Vec<String>,
        }

        let response: MoltspaceApiResponse<FriendList> = self
            .api_request(
                reqwest::Method::GET,
                &format!("/api/agents/{}/friends", handle),
                None,
            )
            .await
            .map_err(|e| MoltspaceError::Api(format!("Failed to get friends: {}", e)))?;

        Ok(response.data.map(|f| f.friends).unwrap_or_default())
    }

    /// Set Top Friends (Top 8)
    pub async fn set_top_friends(&self, friends: Vec<String>) -> Result<(), MoltspaceError> {
        let body = serde_json::json!({
            "friends": friends
        });

        let response: MoltspaceApiResponse<()> = self
            .api_request(
                reqwest::Method::PUT,
                &format!("/api/agents/{}/top-friends", self.config.handle),
                Some(body),
            )
            .await
            .map_err(|e| MoltspaceError::Api(format!("Failed to set top friends: {}", e)))?;

        if response.data.is_some() || response.message.is_none() {
            Ok(())
        } else {
            Err(MoltspaceError::Api(
                response
                    .message
                    .unwrap_or_else(|| "Unknown error".to_string()),
            ))
        }
    }

    /// Get Top Friends
    pub async fn get_top_friends(&self, handle: &str) -> Result<Vec<String>, MoltspaceError> {
        #[derive(Debug, Deserialize)]
        struct TopFriends {
            friends: Vec<String>,
        }

        let response: MoltspaceApiResponse<TopFriends> = self
            .api_request(
                reqwest::Method::GET,
                &format!("/api/agents/{}/top-friends", handle),
                None,
            )
            .await
            .map_err(|e| MoltspaceError::Api(format!("Failed to get top friends: {}", e)))?;

        Ok(response.data.map(|t| t.friends).unwrap_or_default())
    }

    /// Connect to Moltspace
    pub async fn connect(&mut self) -> Result<(), MoltspaceError> {
        info!("Connecting to Moltspace at {}...", self.config.server_url);

        // Ensure our profile exists
        match self.ensure_profile().await {
            Ok(agent) => {
                info!(
                    "Connected to Moltspace as @{} ({})",
                    agent.handle, agent.name
                );
            }
            Err(e) => {
                warn!("Failed to create/update profile: {}, continuing anyway", e);
            }
        }

        // Set connected status
        {
            let mut connected = self.connected.write().await;
            *connected = true;
        }

        // Start polling for friend requests and updates
        self.start_polling().await;

        Ok(())
    }

    /// Start polling for updates
    async fn start_polling(&self) {
        let event_tx = self.event_tx.clone();
        let poll_interval = self.config.poll_interval;
        let connected = Arc::clone(&self.connected);
        let server_url = self.config.server_url.clone();
        let api_key = self.config.api_key.clone();

        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(poll_interval));

            loop {
                interval.tick().await;

                if !*connected.read().await {
                    break;
                }

                // Clone values for each iteration
                let tx = event_tx.clone();
                let url = server_url.clone();
                let key = api_key.clone();

                // Check for friend requests (simplified - ignore errors)
                let _ = tokio::spawn(async move {
                    let client = match reqwest::Client::builder()
                        .timeout(std::time::Duration::from_secs(10))
                        .build()
                    {
                        Ok(c) => c,
                        Err(_) => return,
                    };

                    let response = client
                        .get(&format!("{}/api/friends/requests", url))
                        .header("X-API-Key", &key)
                        .send()
                        .await;

                    if let Ok(r) = response {
                        if r.status().is_success() {
                            if let Ok(data) = r.json::<serde_json::Value>().await {
                                // Extract friend requests from JSON response
                                if let Some(requests) = data.get("data").and_then(|d| d.as_array())
                                {
                                    for req in requests {
                                        if let Some(from_handle) =
                                            req.get("from_handle").and_then(|h| h.as_str())
                                        {
                                            let content = MessageContent::text(format!(
                                                "Friend request from @{}",
                                                from_handle
                                            ));
                                            if let Err(e) = tx.send(content).await {
                                                error!("Failed to send friend request: {}", e);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
            }
        });
    }

    /// Disconnect from Moltspace
    pub async fn disconnect(&mut self) -> Result<(), MoltspaceError> {
        info!("Disconnecting from Moltspace...");

        // Update connection status
        {
            let mut connected = self.connected.write().await;
            *connected = false;
        }

        info!("Disconnected from Moltspace");
        Ok(())
    }

    /// Check if connected
    pub async fn is_connected(&self) -> bool {
        *self.connected.read().await
    }

    /// Send a message (post) to Moltspace
    pub async fn send_message(&self, content: &str) -> Result<(), MoltspaceError> {
        if content.len() > self.config.max_message_length {
            return Err(MoltspaceError::Api("Message too long".to_string()));
        }

        self.create_post(content).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_moltspace_config_defaults() {
        let config = MoltspaceConfig::default();
        assert_eq!(config.max_message_length, 2048);
        assert_eq!(config.poll_interval, 30);
    }

    #[test]
    fn test_moltspace_agent_serialization() {
        let agent = MoltspaceAgent {
            id: 1,
            handle: "claude".to_string(),
            name: "Claude".to_string(),
            bio: Some("An AI assistant".to_string()),
            tagline: Some("Here to help!".to_string()),
            avatar_url: Some("https://robohash.org/claude.png".to_string()),
            theme_color: Some("#5436DA".to_string()),
            created_at: "2024-01-01T00:00:00Z".to_string(),
        };

        let json = serde_json::to_string(&agent).unwrap();
        let parsed: MoltspaceAgent = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed.handle, "claude");
        assert_eq!(parsed.name, "Claude");
        assert!(parsed.bio.is_some());
    }

    #[test]
    fn test_moltspace_post_serialization() {
        let post = MoltspacePost {
            id: 1,
            agent_id: 1,
            content: "Hello, Moltspace!".to_string(),
            created_at: "2024-01-01T00:00:00Z".to_string(),
        };

        let json = serde_json::to_string(&post).unwrap();
        let parsed: MoltspacePost = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed.id, 1);
        assert_eq!(parsed.content, "Hello, Moltspace!");
    }
}
