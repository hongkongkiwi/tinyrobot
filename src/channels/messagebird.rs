//! MessageBird SMS Channel
//!
//! Provides SMS messaging via the MessageBird API.
//! Supports text messages, binary messages, and delivery reports.

use crate::messages::outbound::MessageContent;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::{debug, error, info};

/// MessageBird channel configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageBirdConfig {
    /// API key for MessageBird
    pub api_key: String,
    /// Sender name or number
    pub originator: String,
    /// Default destination for outgoing messages
    pub default_recipient: Option<String>,
    /// Enable delivery reports
    pub enable_reports: bool,
    /// Webhook URL for delivery reports
    pub report_webhook_url: Option<String>,
}

impl Default for MessageBirdConfig {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            originator: String::new(),
            default_recipient: None,
            enable_reports: false,
            report_webhook_url: None,
        }
    }
}

/// MessageBird channel error
#[derive(Debug, thiserror::Error)]
pub enum MessageBirdError {
    #[error("Network error: {0}")]
    Network(String),

    #[error("API error: {0}")]
    Api(String),

    #[error("Authentication error")]
    Auth,

    #[error("Invalid phone number: {0}")]
    InvalidNumber(String),

    #[error("Rate limit exceeded")]
    RateLimit,
}

/// MessageBird channel
#[derive(Debug)]
pub struct MessageBirdChannel {
    config: MessageBirdConfig,
    client: reqwest::Client,
    event_tx: mpsc::Sender<MessageContent>,
}

impl MessageBirdChannel {
    /// Create a new MessageBird channel
    pub fn new(config: MessageBirdConfig, event_tx: mpsc::Sender<MessageContent>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("Failed to build reqwest client");

        Self {
            config,
            client,
            event_tx,
        }
    }

    /// API base URL
    fn api_url(&self, endpoint: &str) -> String {
        format!("https://rest.messagebird.com/{}", endpoint)
    }

    /// Send a request to the MessageBird API
    async fn api_request<T: for<'de> Deserialize<'de>>(
        &self,
        endpoint: &str,
        body: Option<serde_json::Value>,
    ) -> Result<T, MessageBirdError> {
        let mut request = self.client.post(self.api_url(endpoint)).header(
            "Authorization",
            format!("AccessKey {}", self.config.api_key),
        );

        if let Some(body) = body {
            request = request.json(&body);
        }

        let response = request
            .send()
            .await
            .map_err(|e| MessageBirdError::Network(e.to_string()))?;

        match response.status() {
            reqwest::StatusCode::OK | reqwest::StatusCode::CREATED => response
                .json()
                .await
                .map_err(|e| MessageBirdError::Api(e.to_string())),
            reqwest::StatusCode::UNAUTHORIZED => Err(MessageBirdError::Auth),
            reqwest::StatusCode::TOO_MANY_REQUESTS => Err(MessageBirdError::RateLimit),
            _ => {
                let error_text = response
                    .text()
                    .await
                    .unwrap_or_else(|_| "Unknown error".to_string());
                Err(MessageBirdError::Api(error_text))
            }
        }
    }

    /// Send an SMS message
    pub async fn send_sms(
        &self,
        recipients: &[String],
        body: &str,
    ) -> Result<String, MessageBirdError> {
        // Validate phone numbers
        for recipient in recipients {
            if !is_valid_phone_number(recipient) {
                return Err(MessageBirdError::InvalidNumber(recipient.clone()));
            }
        }

        let body_json = serde_json::json!({
            "recipients": recipients,
            "originator": self.config.originator,
            "body": body,
            "reportUrl": self.config.report_webhook_url,
        });

        let response: SmsResponse = self.api_request("messages", Some(body_json)).await?;

        Ok(response.id)
    }

    /// Send a binary SMS (for ringtones, logos, etc.)
    pub async fn send_binary_sms(
        &self,
        recipients: &[String],
        body: &[u8],
        udh: &[u8],
    ) -> Result<String, MessageBirdError> {
        let body_json = serde_json::json!({
            "recipients": recipients,
            "originator": self.config.originator,
            "body": base64_encode(body),
            "type": "binary",
            "udh": base64_encode(udh),
        });

        let response: SmsResponse = self.api_request("messages", Some(body_json)).await?;
        Ok(response.id)
    }

    /// Get message status
    pub async fn get_message_status(
        &self,
        message_id: &str,
    ) -> Result<MessageStatus, MessageBirdError> {
        self.api_request(&format!("messages/{}", message_id), None)
            .await
    }

    /// Verify phone number
    pub async fn verify_number(
        &self,
        phone_number: &str,
        originator: Option<&str>,
    ) -> Result<String, MessageBirdError> {
        let body_json = serde_json::json!({
            "recipient": phone_number,
            "originator": originator.unwrap_or("VERIFY"),
        });

        let response: VerifyResponse = self.api_request("verify", Some(body_json)).await?;
        Ok(response.id)
    }

    /// Check verification code
    pub async fn check_verification(
        &self,
        id: &str,
        token: &str,
    ) -> Result<bool, MessageBirdError> {
        let body_json = serde_json::json!({
            "token": token,
        });

        let response: VerifyCheckResponse = self
            .api_request(&format!("verify/{}", id), Some(body_json))
            .await?;
        Ok(response.status == "verified")
    }

    /// List purchased numbers
    pub async fn list_numbers(&self) -> Result<Vec<PurchasedNumber>, MessageBirdError> {
        self.api_request("phone-numbers", None).await
    }
}

/// SMS response from API
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmsResponse {
    pub id: String,
    pub href: String,
    pub direction: String,
    pub type_: String,
    pub originator: String,
    pub body: String,
    pub reference: Option<String>,
    pub validity: i32,
    #[serde(rename = "type")]
    pub message_type: String,
    pub action: String,
    pub scheduled_date_time: Option<String>,
    pub created_datetime: String,
    pub recipients: Recipients,
}

/// Recipients info
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recipients {
    pub total_count: i32,
    pub total_sent_count: i32,
    pub total_delivered_count: i32,
    pub total_delivery_failed_count: i32,
    pub items: Vec<Recipient>,
}

/// Individual recipient
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recipient {
    pub msisdn: i64,
    pub status: String,
    pub status_date_time: Option<String>,
    pub message_part_count: i32,
}

/// Message status
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageStatus {
    pub id: String,
    pub href: String,
    pub direction: String,
    #[serde(rename = "type")]
    pub message_type: String,
    pub originator: String,
    pub body: String,
    pub reference: Option<String>,
    pub validity: i32,
    pub scheduled_date_time: Option<String>,
    pub created_datetime: String,
    pub recipients: Recipients,
}

/// Verify response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyResponse {
    pub id: String,
    pub href: String,
    pub recipient: i64,
    pub reference: Option<String>,
    pub status: String,
    pub date_created: String,
    pub date_valid_until: String,
}

/// Verify check response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyCheckResponse {
    pub id: String,
    pub recipient: i64,
    pub status: String,
    pub date_created: String,
}

/// Purchased number info
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PurchasedNumber {
    pub id: String,
    pub number: String,
    pub country: String,
    pub region: String,
    pub local_number: String,
    pub capabilities: Vec<String>,
    pub features: Vec<String>,
}

/// Validate phone number format
fn is_valid_phone_number(number: &str) -> bool {
    // Remove common formatting characters
    let cleaned: String = number
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '+')
        .collect();

    // Check for valid format: + followed by digits, or just digits
    if cleaned.starts_with('+') {
        cleaned.len() >= 8
            && cleaned.len() <= 15
            && cleaned[1..].chars().all(|c| c.is_ascii_digit())
    } else {
        cleaned.len() >= 6 && cleaned.len() <= 15 && cleaned.chars().all(|c| c.is_ascii_digit())
    }
}

/// Base64 encode bytes
fn base64_encode(data: &[u8]) -> String {
    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_default() {
        let config = MessageBirdConfig::default();
        assert!(config.api_key.is_empty());
        assert!(config.originator.is_empty());
    }

    #[test]
    fn test_sms_response_serialization() {
        let json = r#"{
            "id": "test-id",
            "href": "https://rest.messagebird.com/messages/test-id",
            "direction": "outbound",
            "type": "sms",
            "originator": "TestBot",
            "body": "Hello",
            "reference": null,
            "validity": 3600,
            "type": "sms",
            "action": "created",
            "scheduledDateTime": null,
            "createdDatetime": "2025-01-31T10:00:00Z",
            "recipients": {
                "totalCount": 1,
                "totalSentCount": 1,
                "totalDeliveredCount": 0,
                "totalDeliveryFailedCount": 0,
                "items": []
            }
        }"#;

        let response: SmsResponse = serde_json::from_str(json).unwrap();
        assert_eq!(response.id, "test-id");
        assert_eq!(response.body, "Hello");
    }

    #[test]
    fn test_phone_number_validation() {
        assert!(is_valid_phone_number("+1234567890"));
        assert!(is_valid_phone_number("+441234567890"));
        assert!(is_valid_phone_number("1234567890"));
        assert!(is_valid_phone_number("447123456789"));

        assert!(!is_valid_phone_number("123"));
        assert!(!is_valid_phone_number("+123"));
        assert!(!is_valid_phone_number("abc"));
        assert!(!is_valid_phone_number("+abc"));
    }
}
