//! Google Drive channel plugin.
//!
//! Provides integration with Google Drive for file operations.

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};

/// Google Drive channel configuration
#[derive(Debug, Clone)]
pub struct GoogleDriveConfig {
    /// OAuth2 access token
    pub access_token: String,
    /// Default folder ID (root or specific folder)
    pub default_folder_id: Option<String>,
    /// Google API base URL
    pub api_url: Option<String>,
}

/// A channel plugin for Google Drive operations.
pub struct GoogleDriveChannel {
    client: reqwest::blocking::Client,
    access_token: String,
    default_folder_id: String,
    api_url: String,
}

impl GoogleDriveChannel {
    /// Create a new Google Drive channel.
    pub fn new(config: GoogleDriveConfig) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap();

        Self {
            client,
            access_token: config.access_token,
            default_folder_id: config.default_folder_id.unwrap_or_default(),
            api_url: config
                .api_url
                .unwrap_or_else(|| "https://www.googleapis.com/drive/v3".to_string()),
        }
    }

    /// Make authenticated API request.
    fn api_request(
        &self,
        method: reqwest::Method,
        path: &str,
        query: Option<&str>,
    ) -> Result<serde_json::Value, BindingError> {
        let url = if let Some(q) = query {
            format!("{}/{}?{}", self.api_url.trim_end_matches('/'), path, q)
        } else {
            format!("{}/{}", self.api_url.trim_end_matches('/'), path)
        };

        let response = self
            .client
            .request(method, &url)
            .header("Authorization", format!("Bearer {}", self.access_token))
            .send()
            .map_err(|e| BindingError::WasmtimeError(format!("HTTP error: {}", e)))?;

        if response.status() == 200 || response.status() == 201 {
            response
                .json()
                .map_err(|e| BindingError::WasmtimeError(format!("JSON error: {}", e)))
        } else {
            let err = response
                .text()
                .unwrap_or_else(|_| "Unknown error".to_string());
            Err(BindingError::WasmtimeError(format!(
                "Google Drive API error: {}",
                err
            )))
        }
    }

    /// List files in a folder.
    fn list_files(&self, folder_id: &str, page_size: i32) -> Result<DeliveryResult, BindingError> {
        let query = format!(
            "files?q='{}' in parents and trashed=false&pageSize={}&fields=files(id,name,mimeType,size,modifiedTime)",
            folder_id,
            page_size
        );

        let result = self.api_request(reqwest::Method::GET, "files", Some(&query))?;

        let files = result["files"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|f| {
                        let name = f["name"].as_str().unwrap_or("Unknown");
                        let mime = f["mimeType"].as_str().unwrap_or("");
                        let is_folder = mime == "application/vnd.google-apps.folder";
                        format!("{} [{}]", name, if is_folder { "folder" } else { "file" })
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_else(|| "No files found".to_string());

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(files),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(folder_id.to_string()),
            poll_id: None,
        })
    }

    /// Get file metadata.
    fn get_file(&self, file_id: &str) -> Result<DeliveryResult, BindingError> {
        let file = self.api_request(
            reqwest::Method::GET,
            &format!("files/{}", file_id),
            Some("fields=id,name,mimeType,size,modifiedTime,webViewLink"),
        )?;

        let name = file["name"].as_str().unwrap_or("Unknown");
        let mime = file["mimeType"].as_str().unwrap_or("");
        let size = file["size"]
            .as_u64()
            .map(|s| format!("{} bytes", s))
            .unwrap_or_else(|| "N/A".to_string());
        let link = file["webViewLink"].as_str().unwrap_or("");

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!(
                "{}\nType: {}\nSize: {}\nLink: {}",
                name, mime, size, link
            )),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(file_id.to_string()),
            poll_id: None,
        })
    }
}

impl ChannelPluginInstance for GoogleDriveChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "googledrive".to_string(),
            label: "Google Drive".to_string(),
            selection_label: "Google Drive Integration".to_string(),
            docs_path: "".to_string(),
            blurb: "Browse and manage Google Drive files".to_string(),
            order: 24,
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
        let folder_id = if !ctx.to.is_empty() {
            &ctx.to
        } else {
            &self.default_folder_id
        };

        let folder = if folder_id.is_empty() {
            "root"
        } else {
            folder_id
        };

        let parts: Vec<&str> = text.splitn(2, ' ').collect();
        match parts[0] {
            "list" | "ls" | "files" => self.list_files(folder, 20),
            "info" | "get" if parts.len() > 1 => self.get_file(parts[1]),
            "help" | _ => Ok(DeliveryResult {
                ok: true,
                message_id: Some("Commands:\n  list - List files in current folder\n  info <file_id> - Get file details".to_string()),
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
            // Share the media URL as a link
            Ok(DeliveryResult {
                ok: true,
                message_id: Some(format!("Shared: {}", url)),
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
        let drive = GoogleDriveChannel::new(GoogleDriveConfig {
            access_token: "test_token".to_string(),
            default_folder_id: Some("folder123".to_string()),
            api_url: None,
        });
        let info = drive.get_info().unwrap();
        assert_eq!(info.id, "googledrive");
        assert_eq!(info.label, "Google Drive");
    }
}
