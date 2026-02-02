//! Twilio SMS/Voice channel plugin.
//!
//! Connects to Twilio for SMS and voice calls.

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};

/// Twilio channel configuration
#[derive(Debug, Clone)]
pub struct TwilioConfig {
    /// Account SID
    pub account_sid: String,
    /// Auth token
    pub auth_token: String,
    /// From phone number
    pub from_number: String,
    /// Twilio API URL
    pub api_url: Option<String>,
}

/// A channel plugin for Twilio SMS/Voice.
pub struct TwilioChannel {
    client: reqwest::blocking::Client,
    credentials: String,
    from_number: String,
    api_url: String,
}

impl TwilioChannel {
    /// Create a new Twilio channel.
    pub fn new(config: TwilioConfig) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap();

        let credentials = base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            format!("{}:{}", config.account_sid, config.auth_token),
        );

        Self {
            client,
            credentials,
            from_number: config.from_number,
            api_url: config.api_url.unwrap_or_else(|| {
                format!(
                    "https://api.twilio.com/2010-04-01/Accounts/{}",
                    config.account_sid
                )
            }),
        }
    }

    /// Make authenticated request.
    fn api_request(
        &self,
        method: reqwest::Method,
        path: &str,
        params: Vec<(&str, &str)>,
    ) -> Result<serde_json::Value, BindingError> {
        let url = format!("{}/{}", self.api_url.trim_end_matches('/'), path);

        let response = self
            .client
            .request(method, &url)
            .header("Authorization", format!("Basic {}", self.credentials))
            .form(&params)
            .send()
            .map_err(|e| BindingError::WasmtimeError(format!("HTTP error: {}", e)))?;

        if response.status() == 201 || response.status() == 200 {
            response
                .json()
                .map_err(|e| BindingError::WasmtimeError(format!("JSON error: {}", e)))
        } else {
            let err_text = response.text().map_err(|e| {
                BindingError::WasmtimeError(format!("Error reading response: {}", e))
            })?;
            Err(BindingError::WasmtimeError(format!(
                "Twilio error: {}",
                err_text
            )))
        }
    }

    /// Send SMS.
    fn send_sms(&self, to: &str, body: &str) -> Result<DeliveryResult, BindingError> {
        let result = self.api_request(
            reqwest::Method::POST,
            "Messages.json",
            vec![("To", to), ("From", &self.from_number), ("Body", body)],
        )?;

        let sid = result["sid"].as_str().unwrap_or("");
        Ok(DeliveryResult {
            ok: true,
            message_id: Some(sid.to_string()),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: Some(to.to_string()),
            poll_id: None,
        })
    }
}

impl ChannelPluginInstance for TwilioChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "twilio".to_string(),
            label: "Twilio".to_string(),
            selection_label: "Twilio SMS/Voice".to_string(),
            docs_path: "".to_string(),
            blurb: "Send SMS via Twilio".to_string(),
            order: 40,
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
        let to = ctx.to.trim();

        if to.is_empty() {
            return Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("Missing recipient phone number".to_string()),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            });
        }

        self.send_sms(to, text)
    }

    fn send_media(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        let to = ctx.to.trim();
        let media_url = ctx.media_url.as_deref().unwrap_or("");

        if to.is_empty() {
            return Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("Missing recipient phone number".to_string()),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            });
        }

        if !media_url.is_empty() {
            let result = self.api_request(
                reqwest::Method::POST,
                "Messages.json",
                vec![
                    ("To", to),
                    ("From", &self.from_number),
                    ("Body", &ctx.text),
                    ("MediaUrl", media_url),
                ],
            )?;

            if result.get("sid").is_some() {
                Ok(DeliveryResult {
                    ok: true,
                    message_id: None,
                    error: None,
                    retryable: false,
                    conversation_id: None,
                    to_jid: Some(to.to_string()),
                    poll_id: None,
                })
            } else {
                Ok(DeliveryResult {
                    ok: false,
                    message_id: None,
                    error: Some("Failed to send MMS".to_string()),
                    retryable: true,
                    conversation_id: None,
                    to_jid: Some(to.to_string()),
                    poll_id: None,
                })
            }
        } else {
            self.send_sms(to, &ctx.text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_channel_get_info() {
        let twilio = TwilioChannel::new(TwilioConfig {
            account_sid: "ACtest".to_string(),
            auth_token: "test_token".to_string(),
            from_number: "+1234567890".to_string(),
            api_url: None,
        });
        let info = twilio.get_info().unwrap();
        assert_eq!(info.id, "twilio");
        assert_eq!(info.label, "Twilio");
    }
}
