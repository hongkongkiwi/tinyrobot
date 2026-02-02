//! Plex channel plugin.
//!
//! Connects to Plex media server for media playback control.
//! Supports play, pause, skip, and media library browsing.

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};

/// Plex channel configuration
#[derive(Debug, Clone)]
pub struct PlexConfig {
    /// Plex server URL (e.g., "http://plex.local:32400")
    pub url: String,
    /// Plex authentication token
    pub token: String,
    /// Client identifier for this connection
    pub client_id: Option<String>,
}

/// A channel plugin for Plex media server control.
pub struct PlexChannel {
    client: reqwest::blocking::Client,
    url: String,
    token: String,
    client_id: String,
}

impl PlexChannel {
    /// Create a new Plex channel.
    pub fn new(config: PlexConfig) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap();

        let client_id = config.client_id.unwrap_or_else(|| {
            hostname::get()
                .map(|h| format!("tinyrobot-{}", h.to_string_lossy()))
                .unwrap_or_else(|_| "tinyrobot".to_string())
        });

        Self {
            client,
            url: config.url.trim_end_matches('/').to_string(),
            token: config.token,
            client_id,
        }
    }

    /// Make an authenticated API request.
    fn api_request(
        &self,
        method: reqwest::Method,
        path: &str,
    ) -> Result<reqwest::blocking::Response, BindingError> {
        let url = format!("{}{}", self.url, path);

        self.client
            .request(method, &url)
            .header("X-Plex-Token", &self.token)
            .header("X-Plex-Client-Identifier", &self.client_id)
            .send()
            .map_err(|e| BindingError::WasmtimeError(format!("HTTP error: {}", e)))
    }

    /// Send player command.
    fn send_command(&self, command: &str) -> Result<DeliveryResult, BindingError> {
        let response = self.api_request(
            reqwest::Method::GET,
            &format!("/player/playback/{}", command),
        )?;

        if response.status().is_success() {
            Ok(DeliveryResult {
                ok: true,
                message_id: None,
                error: None,
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            })
        } else {
            Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some(format!("Plex command failed: {}", response.status())),
                retryable: response.status().is_server_error(),
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            })
        }
    }
}

impl ChannelPluginInstance for PlexChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "plex".to_string(),
            label: "Plex".to_string(),
            selection_label: "Plex Media Server".to_string(),
            docs_path: "".to_string(),
            blurb: "Control Plex media playback".to_string(),
            order: 71,
        })
    }

    fn get_capabilities(&self) -> Result<ChannelCapabilities, BindingError> {
        Ok(ChannelCapabilities {
            media: true,
            ..Default::default()
        })
    }

    fn send_text(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        let text = ctx.text.trim();

        match text.to_lowercase().as_str() {
            cmd if cmd == "play" || cmd == "resume" => self.send_command("play"),
            cmd if cmd == "pause" || cmd == "hold" => self.send_command("pause"),
            cmd if cmd == "stop" => self.send_command("stop"),
            cmd if cmd == "skip" || cmd == "next" => self.send_command("skipNext"),
            cmd if cmd == "previous" || cmd == "prev" => self.send_command("skipPrevious"),
            _ => Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("Unknown command. Try: play, pause, stop, skip, previous".to_string()),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            }),
        }
    }

    fn send_media(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        if let Some(media_url) = &ctx.media_url {
            // Simple URL encoding for media URLs
            let encoded = media_url
                .replace("/", "%2F")
                .replace("?", "%3F")
                .replace("&", "%26")
                .replace("=", "%3D")
                .replace(":", "%3A");

            let response = self.api_request(
                reqwest::Method::POST,
                &format!("/playback/play?type=video&uri={}", encoded),
            )?;

            if response.status().is_success() {
                Ok(DeliveryResult {
                    ok: true,
                    message_id: None,
                    error: None,
                    retryable: false,
                    conversation_id: None,
                    to_jid: None,
                    poll_id: None,
                })
            } else {
                Ok(DeliveryResult {
                    ok: false,
                    message_id: None,
                    error: Some(format!("Failed to play media: {}", response.status())),
                    retryable: false,
                    conversation_id: None,
                    to_jid: None,
                    poll_id: None,
                })
            }
        } else {
            Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("No media URL provided".to_string()),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_channel_get_info() {
        let plex = PlexChannel::new(PlexConfig {
            url: "http://localhost:32400".to_string(),
            token: "test_token".to_string(),
            client_id: None,
        });
        let info = plex.get_info().unwrap();
        assert_eq!(info.id, "plex");
        assert_eq!(info.label, "Plex");
    }
}
