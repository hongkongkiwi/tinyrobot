//! Jellyfin channel plugin.
//!
//! Connects to Jellyfin media server for media playback control.
//! Supports play, pause, skip, volume control, and now playing info.

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};

/// Jellyfin channel configuration
#[derive(Debug, Clone)]
pub struct JellyfinConfig {
    /// Jellyfin server URL (e.g., "http://jellyfin.local:8096")
    pub url: String,
    /// API key or user token
    pub token: String,
    /// Default device ID for playback
    pub device_id: Option<String>,
}

/// A channel plugin for Jellyfin media server control.
pub struct JellyfinChannel {
    client: reqwest::blocking::Client,
    url: String,
    token: String,
    device_id: String,
}

impl JellyfinChannel {
    /// Create a new Jellyfin channel.
    pub fn new(config: JellyfinConfig) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap();

        let device_id = config.device_id.unwrap_or_else(|| {
            hostname::get()
                .map(|h| h.to_string_lossy().to_string())
                .unwrap_or_else(|_| "tinyrobot".to_string())
        });

        Self {
            client,
            url: config.url.trim_end_matches('/').to_string(),
            token: config.token,
            device_id,
        }
    }

    /// Make an authenticated API request.
    fn api_request(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<reqwest::blocking::Response, BindingError> {
        let url = format!("{}/{}", self.url, path.trim_start_matches('/'));

        let mut req = self
            .client
            .request(method, &url)
            .header("X-Emby-Token", &self.token)
            .header("X-Emby-Device-Id", &self.device_id);

        if let Some(b) = body {
            req = req.json(&b);
        }

        req.send()
            .map_err(|e| BindingError::WasmtimeError(format!("HTTP error: {}", e)))
    }

    /// Send a play command.
    fn play(&self, command: &str) -> Result<DeliveryResult, BindingError> {
        let response = self.api_request(
            reqwest::Method::POST,
            "Sessions/Playing",
            Some(serde_json::json!({
                "command": command
            })),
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
                error: Some(format!("Jellyfin API error: {}", response.status())),
                retryable: response.status().is_server_error(),
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            })
        }
    }

    /// Set volume level.
    fn set_volume(&self, volume: i32) -> Result<DeliveryResult, BindingError> {
        let response = self.api_request(
            reqwest::Method::POST,
            "Sessions/Command",
            Some(serde_json::json!({
                "command": "setVolume",
                "volume": volume.clamp(0, 100)
            })),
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
                error: Some(format!("Volume control failed: {}", response.status())),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            })
        }
    }
}

impl ChannelPluginInstance for JellyfinChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "jellyfin".to_string(),
            label: "Jellyfin".to_string(),
            selection_label: "Jellyfin Media Server".to_string(),
            docs_path: "".to_string(),
            blurb: "Control Jellyfin media playback".to_string(),
            order: 70,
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
            cmd if cmd.starts_with("play") => self.play("play"),
            cmd if cmd == "pause" || cmd == "hold" => self.play("pause"),
            cmd if cmd == "unpause" || cmd == "resume" => self.play("unpause"),
            cmd if cmd == "stop" => self.play("stop"),
            cmd if cmd == "next" || cmd == "skip" => self.play("next"),
            cmd if cmd == "previous" || cmd == "prev" => self.play("previous"),
            cmd if cmd.starts_with("volume ") => {
                let vol: i32 = cmd.trim_start_matches("volume ").parse().unwrap_or(50);
                self.set_volume(vol)
            }
            _ => Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some(
                    "Unknown command. Try: play, pause, stop, next, previous, volume 0-100"
                        .to_string(),
                ),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            }),
        }
    }

    fn send_media(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        if let Some(media_url) = &ctx.media_url {
            let response = self.api_request(
                reqwest::Method::POST,
                "Items",
                Some(serde_json::json!({
                    "Name": "External Media",
                    "MediaSources": [{
                        "Path": media_url,
                        "Protocol": "Http"
                    }]
                })),
            )?;

            if response.status().is_success() || response.status() == 204 {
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
        let jf = JellyfinChannel::new(JellyfinConfig {
            url: "http://localhost:8096".to_string(),
            token: "test_token".to_string(),
            device_id: None,
        });
        let info = jf.get_info().unwrap();
        assert_eq!(info.id, "jellyfin");
        assert_eq!(info.label, "Jellyfin");
    }
}
