//! WhatsApp Business Voice/Video Calling Plugin
//!
//! Provides voice and video call capabilities via WhatsApp Business API.
//! Supports making calls, receiving calls, and call management.
//!
//! Note: WhatsApp Business calling requires:
//! - WhatsApp Business Account
//! - Cloud API access with voice/video permissions
//! - Meta Developer App with WhatsApp Business API access

use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::{mpsc, RwLock};
use tracing::{debug, error, info};

/// WhatsApp Business Call configuration
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WhatsAppCallConfig {
    /// WhatsApp Business Phone Number ID
    pub phone_number_id: String,
    /// WhatsApp Business Account ID
    pub business_account_id: String,
    /// Meta Access Token
    pub access_token: String,
    /// Webhook URL for call events
    pub webhook_url: String,
    /// Callback URL for call status updates
    pub callback_url: Option<String>,
    /// Default voice settings
    pub voice_config: CallVoiceConfig,
    /// Video call settings
    pub video_config: CallVideoConfig,
}

/// Voice configuration for calls
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CallVoiceConfig {
    /// Recording enabled
    pub recording_enabled: bool,
    /// Recording format (mp3, wav, ogg)
    pub recording_format: String,
    /// Transcription enabled
    pub transcription_enabled: bool,
    /// Transcription language
    pub transcription_language: String,
    /// Silence detection (ms)
    pub silence_detection_ms: u32,
    /// Maximum call duration (seconds)
    pub max_duration_secs: u32,
}

/// Video configuration for calls
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallVideoConfig {
    /// Video recording enabled
    pub recording_enabled: bool,
    /// Recording format (mp4)
    pub recording_format: String,
    /// Video quality (720p, 1080p, 4k)
    pub quality: VideoQuality,
    /// Maximum call duration (seconds)
    pub max_duration_secs: u32,
}

impl Default for CallVideoConfig {
    fn default() -> Self {
        Self {
            recording_enabled: false,
            recording_format: "mp4".to_string(),
            quality: VideoQuality::Hd720p,
            max_duration_secs: 1800, // 30 minutes
        }
    }
}

/// Video quality settings
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoQuality {
    Sd480p,
    Hd720p,
    FullHd1080p,
    Uhd4k,
}

/// Call status
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum CallStatus {
    /// Call is being initiated
    Initiating,
    /// Call is ringing
    Ringing,
    /// Call is in progress
    InProgress,
    /// Call was answered
    Answered,
    /// Call ended
    Ended,
    /// Call was busy
    Busy,
    /// Call was not answered
    NoAnswer,
    /// Call failed
    Failed,
    /// Call was rejected
    Rejected,
}

/// Call type
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallType {
    /// Voice call
    Voice,
    /// Video call
    Video,
}

/// Call direction
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallDirection {
    /// Outgoing call
    Outgoing,
    /// Incoming call
    Incoming,
}

/// Call record
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallRecord {
    /// Unique call ID
    pub call_id: String,
    /// WhatsApp message ID
    pub message_id: String,
    /// From phone number
    pub from: String,
    /// To phone number
    pub to: String,
    /// Call type
    pub call_type: CallType,
    /// Call direction
    pub direction: CallDirection,
    /// Call status
    pub status: CallStatus,
    /// Call duration in seconds
    pub duration_secs: u32,
    /// Recording URL (if recording enabled)
    pub recording_url: Option<String>,
    /// Transcription URL (if transcription enabled)
    pub transcription_url: Option<String>,
    /// Error message if failed
    pub error_message: Option<String>,
    /// Start timestamp
    pub started_at: i64,
    /// End timestamp
    pub ended_at: Option<i64>,
}

/// Call request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallRequest {
    /// Recipient phone number (with country code, e.g., +1234567890)
    pub to: String,
    /// Call type
    pub call_type: CallType,
    /// Optional custom caller ID
    pub from: Option<String>,
    /// Pre-call message (played before connecting)
    pub pre_call_message: Option<String>,
    /// Post-call action
    pub post_call_action: Option<PostCallAction>,
}

/// Post-call action
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum PostCallAction {
    /// Leave a voicemail
    Voicemail { message: String },
    /// Send a message
    SendMessage { message: String },
    /// Schedule a callback
    ScheduleCallback { at: i64 },
}

/// Call response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallResponse {
    /// Call ID
    pub call_id: String,
    /// Status
    pub status: CallStatus,
    /// Message
    pub message: String,
}

/// Webhook event types
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event_type")]
pub enum CallWebhookEvent {
    /// Incoming call
    Incoming {
        call_id: String,
        from: String,
        call_type: CallType,
        timestamp: i64,
    },
    /// Call answered
    Answered { call_id: String, timestamp: i64 },
    /// Call ended
    Ended {
        call_id: String,
        duration_secs: u32,
        recording_url: Option<String>,
        timestamp: i64,
    },
    /// Call failed
    Failed {
        call_id: String,
        error: String,
        timestamp: i64,
    },
    /// Recording ready
    RecordingReady {
        call_id: String,
        recording_url: String,
        duration_secs: u32,
    },
}

/// WhatsApp Business Call Manager
#[derive(Debug)]
pub struct WhatsAppCallManager {
    config: Arc<WhatsAppCallConfig>,
    client: reqwest::Client,
    /// Active calls
    active_calls: RwLock<HashMap<String, CallRecord>>,
    /// Call event receiver
    event_rx: mpsc::Receiver<CallWebhookEvent>,
    /// Call event sender
    event_tx: mpsc::Sender<CallWebhookEvent>,
}

impl WhatsAppCallManager {
    /// Create a new WhatsApp Call Manager
    pub fn new(config: WhatsAppCallConfig) -> Arc<Self> {
        let (event_tx, event_rx) = mpsc::channel(100);

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .expect("Failed to build reqwest client");

        Arc::new(Self {
            config: Arc::new(config),
            client,
            active_calls: RwLock::new(HashMap::new()),
            event_rx,
            event_tx,
        })
    }

    /// Get the event receiver
    pub fn event_receiver(&mut self) -> &mut mpsc::Receiver<CallWebhookEvent> {
        &mut self.event_rx
    }

    /// Initiate a call
    pub async fn initiate_call(&self, request: CallRequest) -> Result<CallResponse, CallError> {
        let call_id = format!("call_{}", uuid::Uuid::new_v4());
        let from_phone = request
            .from
            .clone()
            .unwrap_or_else(|| self.config.phone_number_id.clone());

        // Prepare the call payload
        let payload = serde_json::json!({
            "messaging_product": "whatsapp",
            "to": request.to.replace("whatsapp:", ""),
            "type": "call",
            "call": {
                "id": call_id,
                "type": match request.call_type {
                    CallType::Voice => "voice",
                    CallType::Video => "video",
                },
                "from": from_phone,
            }
        });

        // For WhatsApp Business Cloud API, we use the POST messages endpoint
        // The actual call is initiated through a call button or interactive message
        // This is a simplified implementation - actual WhatsApp Business API
        // requires specific setup for voice/video calls

        let url = format!(
            "https://graph.facebook.com/v18.0/{}/messages",
            self.config.business_account_id
        );

        let response = self
            .client
            .post(&url)
            .header(
                "Authorization",
                format!("Bearer {}", self.config.access_token),
            )
            .header("Content-Type", "application/json")
            .json(&payload)
            .send()
            .await
            .map_err(|e| CallError::Network(e.to_string()))?;

        if response.status().is_success() {
            // Store the call record
            let call_record = CallRecord {
                call_id: call_id.clone(),
                message_id: format!("msg_{}", uuid::Uuid::new_v4()),
                from: from_phone,
                to: request.to.replace("whatsapp:", ""),
                call_type: request.call_type,
                direction: CallDirection::Outgoing,
                status: CallStatus::Initiating,
                duration_secs: 0,
                recording_url: None,
                transcription_url: None,
                error_message: None,
                started_at: chrono::Utc::now().timestamp_millis(),
                ended_at: None,
            };

            self.active_calls
                .write()
                .await
                .insert(call_id.clone(), call_record);

            Ok(CallResponse {
                call_id,
                status: CallStatus::Initiating,
                message: "Call initiated successfully".to_string(),
            })
        } else {
            let error_text = response.text().await.unwrap_or_default();
            Err(CallError::Api(format!(
                "Failed to initiate call: {}",
                error_text
            )))
        }
    }

    /// End an active call
    pub async fn end_call(&self, call_id: &str) -> Result<(), CallError> {
        let mut calls = self.active_calls.write().await;

        if let Some(call) = calls.get_mut(call_id) {
            call.status = CallStatus::Ended;
            call.ended_at = Some(chrono::Utc::now().timestamp_millis());
            call.duration_secs = ((call.ended_at.unwrap() - call.started_at) / 1000) as u32;

            // Notify via WhatsApp API that call has ended
            let payload = serde_json::json!({
                "messaging_product": "whatsapp",
                "to": call.to,
                "type": "text",
                "text": {
                    "body": format!("Call ended. Duration: {} seconds", call.duration_secs)
                }
            });

            let url = format!(
                "https://graph.facebook.com/v18.0/{}/messages",
                self.config.business_account_id
            );

            let _ = self
                .client
                .post(&url)
                .header(
                    "Authorization",
                    format!("Bearer {}", self.config.access_token),
                )
                .header("Content-Type", "application/json")
                .json(&payload)
                .send()
                .await;

            Ok(())
        } else {
            Err(CallError::NotFound(format!("Call {} not found", call_id)))
        }
    }

    /// Get call status
    pub async fn get_call_status(&self, call_id: &str) -> Option<CallRecord> {
        self.active_calls.read().await.get(call_id).cloned()
    }

    /// List active calls
    pub async fn list_active_calls(&self) -> Vec<CallRecord> {
        self.active_calls
            .read()
            .await
            .values()
            .filter(|c| c.status == CallStatus::InProgress || c.status == CallStatus::Ringing)
            .cloned()
            .collect()
    }

    /// List recent calls
    pub async fn list_recent_calls(&self, limit: u32) -> Vec<CallRecord> {
        let calls: Vec<CallRecord> = self.active_calls.read().await.values().cloned().collect();
        let mut sorted_calls = calls;
        sorted_calls.sort_by(|a, b| b.started_at.cmp(&a.started_at));
        sorted_calls.into_iter().take(limit as usize).collect()
    }

    /// Process incoming webhook event
    pub async fn process_webhook(&self, event: CallWebhookEvent) {
        let _ = self.event_tx.send(event).await;
    }

    /// Send call notification
    pub async fn send_call_notification(
        &self,
        to: &str,
        call_type: CallType,
    ) -> Result<(), CallError> {
        let payload = serde_json::json!({
            "messaging_product": "whatsapp",
            "to": to.replace("whatsapp:", ""),
            "type": "template",
            "template": {
                "name": "call_notification",
                "language": {
                    "code": "en"
                },
                "components": [
                    {
                        "type": "button",
                        "sub_type": "url",
                        "index": 0,
                        "parameters": [
                            {
                                "type": "call_type",
                                "call_type": match call_type {
                                    CallType::Voice => "voice",
                                    CallType::Video => "video",
                                }
                            }
                        ]
                    }
                ]
            }
        });

        let url = format!(
            "https://graph.facebook.com/v18.0/{}/messages",
            self.config.business_account_id
        );

        let response = self
            .client
            .post(&url)
            .header(
                "Authorization",
                format!("Bearer {}", self.config.access_token),
            )
            .header("Content-Type", "application/json")
            .json(&payload)
            .send()
            .await
            .map_err(|e| CallError::Network(e.to_string()))?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(CallError::Api(error_text));
        }

        Ok(())
    }
}

/// Call errors
#[derive(Debug, thiserror::Error)]
pub enum CallError {
    #[error("Network error: {0}")]
    Network(String),

    #[error("API error: {0}")]
    Api(String),

    #[error("Call not found: {0}")]
    NotFound(String),

    #[error("Invalid phone number: {0}")]
    InvalidPhoneNumber(String),

    #[error("Authentication error: {0}")]
    Authentication(String),
}

/// Utility functions
impl WhatsAppCallManager {
    /// Validate phone number format
    pub fn validate_phone_number(phone: &str) -> bool {
        phone.starts_with('+') && phone.chars().skip(1).all(|c| c.is_ascii_digit())
    }

    /// Format phone number for WhatsApp
    pub fn format_for_whatsapp(phone: &str) -> String {
        let clean: String = phone.chars().filter(|c| c.is_ascii_digit()).collect();
        format!("whatsapp:+{}", clean)
    }
}

use std::collections::HashMap;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_phone_number() {
        assert!(WhatsAppCallManager::validate_phone_number("+1234567890"));
        assert!(WhatsAppCallManager::validate_phone_number("+441234567890"));
        assert!(!WhatsAppCallManager::validate_phone_number("1234567890"));
        assert!(!WhatsAppCallManager::validate_phone_number("abc"));
    }

    #[test]
    fn test_format_for_whatsapp() {
        assert_eq!(
            WhatsAppCallManager::format_for_whatsapp("+1234567890"),
            "whatsapp:+1234567890"
        );
        assert_eq!(
            WhatsAppCallManager::format_for_whatsapp("1234567890"),
            "whatsapp:+1234567890"
        );
    }

    #[test]
    fn test_call_config_default() {
        let config = WhatsAppCallConfig::default();
        assert!(config.phone_number_id.is_empty());
        assert!(config.access_token.is_empty());
    }
}
