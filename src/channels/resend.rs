//! Resend email connector channel plugin.
//!
//! Sends transactional emails via Resend API.

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};

/// Resend channel configuration
#[derive(Debug, Clone)]
pub struct ResendConfig {
    /// Resend API key
    pub api_key: String,
    /// Default from email address
    pub from_email: String,
    /// Default from name (optional)
    pub from_name: Option<String>,
    /// Reply-to address (optional)
    pub reply_to: Option<String>,
}

/// A channel plugin for sending emails via Resend.
pub struct ResendChannel {
    client: reqwest::blocking::Client,
    api_key: String,
    from_header: String,
    reply_to: Option<String>,
    api_url: String,
}

impl ResendChannel {
    /// Create a new Resend channel.
    pub fn new(config: ResendConfig) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap();

        let from_header = if let Some(name) = &config.from_name {
            format!("{} <{}>", name, config.from_email)
        } else {
            config.from_email.clone()
        };

        Self {
            client,
            api_key: config.api_key,
            from_header,
            reply_to: config.reply_to,
            api_url: "https://api.resend.com/emails".to_string(),
        }
    }

    /// Send email.
    fn do_send(
        &self,
        to: &str,
        subject: &str,
        body: &str,
        html_body: Option<&str>,
    ) -> Result<DeliveryResult, BindingError> {
        let mut payload = serde_json::json!({
            "to": [to],
            "from": self.from_header,
            "subject": subject,
            "text": body,
        });

        if let Some(html) = html_body {
            payload["html"] = serde_json::json!(html);
        }

        if let Some(reply) = &self.reply_to {
            payload["reply_to"] = serde_json::json!(reply);
        }

        let response = self
            .client
            .post(&self.api_url)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&payload)
            .send()
            .map_err(|e| BindingError::WasmtimeError(format!("HTTP error: {}", e)))?;

        let status = response.status();

        if status == 200 || status == 201 {
            let result: serde_json::Value = response
                .json()
                .map_err(|e| BindingError::WasmtimeError(format!("JSON error: {}", e)))?;
            let id = result["id"].as_str().unwrap_or("").to_string();
            Ok(DeliveryResult {
                ok: true,
                message_id: Some(id),
                error: None,
                retryable: false,
                conversation_id: None,
                to_jid: Some(to.to_string()),
                poll_id: None,
            })
        } else {
            let err_text = response
                .text()
                .unwrap_or_else(|_| "Unknown error".to_string());
            Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some(format!("Resend error: {}", err_text)),
                retryable: status.is_server_error(),
                conversation_id: None,
                to_jid: Some(to.to_string()),
                poll_id: None,
            })
        }
    }
}

impl ChannelPluginInstance for ResendChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "resend".to_string(),
            label: "Resend".to_string(),
            selection_label: "Resend Email".to_string(),
            docs_path: "".to_string(),
            blurb: "Send transactional emails via Resend API".to_string(),
            order: 35,
        })
    }

    fn get_capabilities(&self) -> Result<ChannelCapabilities, BindingError> {
        Ok(ChannelCapabilities {
            media: true,
            ..Default::default()
        })
    }

    fn send_text(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        let to = ctx.to.trim();
        let text = ctx.text.trim();

        if to.is_empty() {
            return Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("Missing recipient email address".to_string()),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            });
        }

        let (subject, body) = if let Some(idx) = text.find(':') {
            let (sub, b) = text.split_at(idx);
            (sub.trim(), b.trim_start_matches(':').trim())
        } else {
            ("Message from Tinyrobot", text)
        };

        let html_body = format!("<p>{}</p>", body.replace('\n', "<br/>"));
        self.do_send(to, subject, body, Some(&html_body))
    }

    fn send_media(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        let to = ctx.to.trim();
        let text = ctx.text.trim();

        if to.is_empty() {
            return Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("Missing recipient email address".to_string()),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            });
        }

        let subject = if text.is_empty() {
            "Media from Tinyrobot"
        } else {
            text
        };
        self.do_send(to, subject, "", None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_channel_get_info() {
        let resend = ResendChannel::new(ResendConfig {
            api_key: "re_test".to_string(),
            from_email: "noreply@example.com".to_string(),
            from_name: Some("Tinyrobot".to_string()),
            reply_to: None,
        });
        let info = resend.get_info().unwrap();
        assert_eq!(info.id, "resend");
        assert_eq!(info.label, "Resend");
    }
}
