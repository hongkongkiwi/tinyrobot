//! Home Assistant channel plugin.
//!
//! Connects to Home Assistant instance for home automation control.
//! Supports sending commands to devices, scenes, and automations.

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};

/// Home Assistant channel configuration
#[derive(Debug, Clone)]
pub struct HomeAssistantConfig {
    /// Home Assistant URL (e.g., "http://homeassistant.local:8123")
    pub url: String,
    /// Long-lived access token
    pub token: String,
    /// Default entity ID prefix for targeting devices
    pub default_domain: Option<String>,
}

/// A channel plugin for Home Assistant smart home control.
pub struct HomeAssistantChannel {
    client: reqwest::blocking::Client,
    url: String,
    token: String,
    default_domain: Option<String>,
}

impl HomeAssistantChannel {
    /// Create a new Home Assistant channel.
    pub fn new(config: HomeAssistantConfig) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap();

        Self {
            client,
            url: config.url.trim_end_matches('/').to_string(),
            token: config.token,
            default_domain: config.default_domain,
        }
    }

    /// Call a Home Assistant service.
    fn call_service(
        &self,
        domain: &str,
        service: &str,
        entity_id: Option<&str>,
        data: Option<serde_json::Value>,
    ) -> Result<DeliveryResult, BindingError> {
        let mut payload = serde_json::json!({});
        if let Some(id) = entity_id {
            payload["entity_id"] = serde_json::json!(id);
        }
        if let Some(extra) = data {
            if let Some(obj) = extra.as_object() {
                for (k, v) in obj {
                    payload[k] = v.clone();
                }
            }
        }

        let url = format!("{}/api/services/{}/{}", self.url, domain, service);

        let response = self
            .client
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .json(&payload)
            .send()
            .map_err(|e| BindingError::WasmtimeError(format!("HTTP error: {}", e)))?;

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
                error: Some(format!("HA API error: {}", response.status())),
                retryable: response.status().is_server_error(),
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            })
        }
    }

    /// Turn on a light or switch.
    fn turn_on(
        &self,
        entity_id: &str,
        attributes: Option<serde_json::Value>,
    ) -> Result<DeliveryResult, BindingError> {
        self.call_service("light", "turn_on", Some(entity_id), attributes)
    }

    /// Turn off a light or switch.
    fn turn_off(&self, entity_id: &str) -> Result<DeliveryResult, BindingError> {
        self.call_service("light", "turn_off", Some(entity_id), None)
    }

    /// Toggle a state.
    fn toggle(&self, entity_id: &str) -> Result<DeliveryResult, BindingError> {
        self.call_service("homeassistant", "toggle", Some(entity_id), None)
    }
}

impl ChannelPluginInstance for HomeAssistantChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "homeassistant".to_string(),
            label: "Home Assistant".to_string(),
            selection_label: "Home Assistant Smart Home".to_string(),
            docs_path: "".to_string(),
            blurb: "Control smart home devices via Home Assistant".to_string(),
            order: 60,
        })
    }

    fn get_capabilities(&self) -> Result<ChannelCapabilities, BindingError> {
        Ok(ChannelCapabilities {
            media: false,
            ..Default::default()
        })
    }

    fn send_text(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        let text = ctx.text.trim();

        if text.starts_with("turn on ") || text.starts_with("turn_on ") {
            let entity = text
                .trim_start_matches("turn on ")
                .trim_start_matches("turn_on ")
                .trim();
            return self.turn_on(entity, None);
        }

        if text.starts_with("turn off ") || text.starts_with("turn_off ") {
            let entity = text
                .trim_start_matches("turn off ")
                .trim_start_matches("turn_off ")
                .trim();
            return self.turn_off(entity);
        }

        if text.starts_with("toggle ") {
            let entity = text.trim_start_matches("toggle ").trim();
            return self.toggle(entity);
        }

        let parts: Vec<&str> = text.split_whitespace().collect();
        if parts.len() >= 2 {
            let domain_service = parts[0];
            let entity = parts[1];
            let extra = if parts.len() > 2 {
                Some(serde_json::json!(parts[2..].join(" ")))
            } else {
                None
            };

            if let Some((domain, service)) = domain_service.split_once('.') {
                return self.call_service(domain, service, Some(entity), extra);
            }
        }

        Ok(DeliveryResult {
            ok: false,
            message_id: None,
            error: Some("Unknown command. Try: turn on <entity>, turn off <entity>, toggle <entity>, or <domain>.<service> <entity>".to_string()),
            retryable: false,
            conversation_id: None,
            to_jid: None,
            poll_id: None,
        })
    }

    fn send_media(&self, _ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        Ok(DeliveryResult {
            ok: false,
            message_id: None,
            error: Some("Media not supported for Home Assistant".to_string()),
            retryable: false,
            conversation_id: None,
            to_jid: None,
            poll_id: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_channel_get_info() {
        let ha = HomeAssistantChannel::new(HomeAssistantConfig {
            url: "http://localhost:8123".to_string(),
            token: "test_token".to_string(),
            default_domain: None,
        });
        let info = ha.get_info().unwrap();
        assert_eq!(info.id, "homeassistant");
        assert_eq!(info.label, "Home Assistant");
    }
}
