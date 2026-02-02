//! Google Docs channel plugin.
//!
//! Provides integration with Google Docs for document operations.

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};

/// Google Docs channel configuration
#[derive(Debug, Clone)]
pub struct GoogleDocsConfig {
    /// OAuth2 access token
    pub access_token: String,
    /// Default document ID
    pub default_doc_id: Option<String>,
    /// Google API base URL
    pub api_url: Option<String>,
}

/// A channel plugin for Google Docs operations.
pub struct GoogleDocsChannel {
    client: reqwest::blocking::Client,
    access_token: String,
    default_doc_id: String,
    api_url: String,
}

impl GoogleDocsChannel {
    /// Create a new Google Docs channel.
    pub fn new(config: GoogleDocsConfig) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap();

        Self {
            client,
            access_token: config.access_token,
            default_doc_id: config.default_doc_id.unwrap_or_default(),
            api_url: config
                .api_url
                .unwrap_or_else(|| "https://docs.googleapis.com/v1".to_string()),
        }
    }

    /// Make authenticated API request.
    fn api_request(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, BindingError> {
        let url = format!("{}/{}", self.api_url.trim_end_matches('/'), path);

        let mut req = self
            .client
            .request(method, &url)
            .header("Authorization", format!("Bearer {}", self.access_token));

        if let Some(b) = body {
            req = req.json(&b);
        }

        let response = req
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
                "Google Docs API error: {}",
                err
            )))
        }
    }

    /// Get document content.
    fn get_document(&self, doc_id: &str) -> Result<DeliveryResult, BindingError> {
        let doc = self.api_request(reqwest::Method::GET, &format!("documents/{}", doc_id), None)?;

        let title = doc["title"].as_str().unwrap_or("Untitled");
        let content = doc["body"]["content"]
            .as_array()
            .and_then(|arr| arr.last())
            .and_then(|el| el["paragraph"]["elements"].as_array())
            .map(|els| {
                els.iter()
                    .filter_map(|e| e["textRun"]["content"].as_str())
                    .collect::<String>()
            })
            .unwrap_or_else(|| "No content".to_string());

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(format!("Document: {}\n\n{}", title, content)),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(doc_id.to_string()),
            poll_id: None,
        })
    }

    /// Append text to document.
    fn append_text(&self, doc_id: &str, text: &str) -> Result<DeliveryResult, BindingError> {
        let requests = serde_json::json!([{
            "insertText": {
                "location": { "index": 1 },
                "text": text
            }
        }]);

        self.api_request(
            reqwest::Method::POST,
            &format!("documents/{}:batchUpdate", doc_id),
            Some(serde_json::json!({ "requests": requests })),
        )?;

        Ok(DeliveryResult {
            ok: true,
            message_id: Some("Text appended successfully".to_string()),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(doc_id.to_string()),
            poll_id: None,
        })
    }
}

impl ChannelPluginInstance for GoogleDocsChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "googledocs".to_string(),
            label: "Google Docs".to_string(),
            selection_label: "Google Docs Integration".to_string(),
            docs_path: "".to_string(),
            blurb: "Read and write Google Docs documents".to_string(),
            order: 25,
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
        let doc_id = if !ctx.to.is_empty() {
            &ctx.to
        } else {
            &self.default_doc_id
        };

        if doc_id.is_empty() {
            return Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("No document ID specified".to_string()),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            });
        }

        // Check for special commands
        if text.starts_with("read") || text == "get" {
            self.get_document(doc_id)
        } else if text.starts_with("append ") {
            let content = text.trim_start_matches("append ").trim();
            self.append_text(doc_id, content)
        } else {
            // Default: append text
            self.append_text(doc_id, text)
        }
    }

    fn send_media(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        let doc_id = if !ctx.to.is_empty() {
            &ctx.to
        } else {
            &self.default_doc_id
        };

        if doc_id.is_empty() {
            return Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("No document ID specified".to_string()),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            });
        }

        if let Some(url) = &ctx.media_url {
            // Append media URL as link
            self.append_text(doc_id, &format!("\n[Media: {}]", url))
        } else {
            self.append_text(doc_id, &ctx.text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_channel_get_info() {
        let docs = GoogleDocsChannel::new(GoogleDocsConfig {
            access_token: "test_token".to_string(),
            default_doc_id: Some("doc123".to_string()),
            api_url: None,
        });
        let info = docs.get_info().unwrap();
        assert_eq!(info.id, "googledocs");
        assert_eq!(info.label, "Google Docs");
    }
}
