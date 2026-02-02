//! Dropbox channel plugin.
//!
//! Provides integration with Dropbox for file operations.

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};

/// Dropbox channel configuration
#[derive(Debug, Clone)]
pub struct DropboxConfig {
    /// Dropbox access token
    pub access_token: String,
    /// Default folder path
    pub default_path: Option<String>,
    /// Dropbox API base URL
    pub api_url: Option<String>,
}

/// A channel plugin for Dropbox operations.
pub struct DropboxChannel {
    client: reqwest::blocking::Client,
    access_token: String,
    default_path: String,
    api_url: String,
}

impl DropboxChannel {
    /// Create a new Dropbox channel.
    pub fn new(config: DropboxConfig) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap();

        Self {
            client,
            access_token: config.access_token,
            default_path: config.default_path.unwrap_or_else(|| "/".to_string()),
            api_url: config.api_url.unwrap_or_else(|| "https://api.dropboxapi.com/2".to_string()),
        }
    }

    /// Make authenticated API request.
    fn api_request<T: serde::Serialize>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&T>,
    ) -> Result<serde_json::Value, BindingError> {
        let url = format!("{}/{}", self.api_url.trim_end_matches('/'), path);

        let mut req = self
            .client
            .request(method, &url)
            .header("Authorization", format!("Bearer {}", self.access_token))
            .header("Content-Type", "application/json");

        if let Some(b) = body {
            req = req.json(b);
        }

        let response = req.send()
            .map_err(|e| BindingError::WasmtimeError(format!("HTTP error: {}", e)))?;

        if response.status() == 200 || response.status() == 201 {
            response.json().map_err(|e| BindingError::WasmtimeError(format!("JSON error: {}", e)))
        } else {
            let err = response.text().unwrap_or_else(|_| "Unknown error".to_string());
            Err(BindingError::WasmtimeError(format!("Dropbox API error: {}", err)))
        }
    }

    /// List files in a folder.
    fn list_files(&self, path: &str) -> Result<DeliveryResult, BindingError> {
        let body = serde_json::json!({
            "path": if path == "/" { "" } else { path },
            "recursive": false,
            "include_media_info": false
        });

        let result = self.api_request(reqwest::Method::POST, "files/list_folder", Some(&body))?;

        let entries = result["entries"].as_array()
            .map(|arr| {
                arr.iter().map(|e| {
                    let is_folder = e[".tag"].as_str().unwrap_or("") == "folder";
                    if is_folder {
                        format!("[DIR] {}", e["name"].as_str().unwrap_or("Unknown"))
                    } else {
                        format!("[FILE] {}", e["name"].as_str().unwrap_or("Unknown"))
                    }
                }).collect::<Vec<_>>().join("\n")
            })
            .unwrap_or_else(|| "No files found".to_string());

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(entries),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(path.to_string()),
            poll_id: None,
        })
    }

    /// Get file metadata.
    fn get_metadata(&self, path: &str) -> Result<DeliveryResult, BindingError> {
        let body = serde_json::json!({
            "path": path,
            "include_media_info": false
        });

        let meta = self.api_request(reqwest::Method::POST, "files/get_metadata", Some(&body))?;

        let name = meta["name"].as_str().unwrap_or("Unknown");
        let size = meta["size"].as_u64().map(|s| format!("{} bytes", s)).unwrap_or_else(|| "N/A".to_string());
        let path_display = meta["path_display"].as_str().unwrap_or("");

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!("{}\nSize: {}\nPath: {}", name, size, path_display)),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(path.to_string()),
            poll_id: None,
        })
    }
}

impl ChannelPluginInstance for DropboxChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "dropbox".to_string(),
            label: "Dropbox".to_string(),
            selection_label: "Dropbox Integration".to_string(),
            docs_path: "".to_string(),
            blurb: "Browse and manage Dropbox files".to_string(),
            order: 23,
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
        let path = if !ctx.to.is_empty() { &ctx.to } else { &self.default_path };

        let current_path = if path.is_empty() { "/" } else { path };

        let parts: Vec<&str> = text.splitn(2, ' ').collect();
        match parts[0] {
            "list" | "ls" | "files" => self.list_files(current_path),
            "info" | "get" | "stat" if parts.len() > 1 => {
                let file_path = if parts[1].starts_with('/') {
                    parts[1]
                } else {
                    // Relative path
                    if current_path == "/" {
                        format!("/{}", parts[1])
                    } else {
                        format!("{}/{}", current_path, parts[1])
                    }.as_str()
                };
                self.get_metadata(file_path)
            }
            "help" | _ => Ok(DeliveryResult {
                ok: true,
                message_id: Some("Commands:\n  list - List files in current folder\n  info <path> - Get file details".to_string()),
                error: None,
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            }),
        }
    }

    fn send_media(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        if let Some(url) = &ctx.media_url {
            Ok(DeliveryResult {
                ok: true,
                message_id: Some(format!("Dropbox link: {}", url)),
                error: None,
                retryable: false,
                conversation_id: None,
                to_jid: Some(ctx.to),
                poll_id: None,
            })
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
        let dropbox = DropboxChannel::new(DropboxConfig {
            access_token: "test_token".to_string(),
            default_path: Some("/".to_string()),
            api_url: None,
        });
        let info = dropbox.get_info().unwrap();
        assert_eq!(info.id, "dropbox");
        assert_eq!(info.label, "Dropbox");
    }
}
