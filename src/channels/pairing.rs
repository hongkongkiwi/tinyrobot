//! Pairing-Aware Channel Wrapper
//!
//! Wraps channels with pairing checks to enforce DM policies.

use crate::messages::outbound::MessageContent;
use crate::pairing::{PairingCheckResult, PairingMiddleware};
use std::sync::Arc;

/// Information about an incoming channel message
#[derive(Debug, Clone)]
pub struct ChannelMessage {
    /// Channel identifier (e.g., "telegram", "discord")
    pub channel: String,
    /// Sender ID on the channel
    pub sender_id: String,
    /// Optional sender name/display name
    pub sender_name: Option<String>,
    /// Message text content
    pub text: String,
    /// Whether this is a direct message (vs group chat)
    pub is_dm: bool,
    /// Whether the message mentions the bot
    pub is_mention: bool,
    /// Raw message data for channel-specific handling
    pub raw: Option<serde_json::Value>,
}

impl ChannelMessage {
    /// Create a new channel message
    pub fn new(
        channel: impl Into<String>,
        sender_id: impl Into<String>,
        text: impl Into<String>,
        is_dm: bool,
    ) -> Self {
        Self {
            channel: channel.into(),
            sender_id: sender_id.into(),
            sender_name: None,
            text: text.into(),
            is_dm,
            is_mention: false,
            raw: None,
        }
    }

    /// Set sender name
    pub fn with_sender_name(mut self, name: impl Into<String>) -> Self {
        self.sender_name = Some(name.into());
        self
    }

    /// Set mention flag
    pub fn with_mention(mut self, is_mention: bool) -> Self {
        self.is_mention = is_mention;
        self
    }

    /// Set raw data
    pub fn with_raw(mut self, raw: serde_json::Value) -> Self {
        self.raw = Some(raw);
        self
    }
}

/// Result of processing a message through pairing checks
#[derive(Debug, Clone)]
pub enum PairingMessageResult {
    /// Allow the message to proceed
    Allow(ChannelMessage),
    /// Block the message silently
    Block,
    /// Send a blocked response
    SendBlockedResponse {
        response: String,
    },
    /// Send a pairing request response
    SendPairingResponse {
        request_id: String,
        response: String,
    },
    /// Send a pending response (pairing already requested)
    SendPendingResponse {
        request_id: String,
        response: String,
    },
}

/// Helper to process an incoming message through pairing checks
pub fn process_incoming_message(
    message: ChannelMessage,
    middleware: &PairingMiddleware,
    policy: &crate::channels::config::DmPolicyConfig,
) -> PairingMessageResult {
    // Check if this is a group chat that requires mentions
    if !message.is_dm && policy.require_mention_in_groups && !message.is_mention {
        // Not a mention in a group chat - ignore silently
        return PairingMessageResult::Block;
    }

    // Run pairing check
    let check = middleware.check_message(
        &message.channel,
        &message.sender_id,
        message.sender_name.as_deref(),
        message.is_dm,
        policy,
    );

    match check {
        PairingCheckResult::Allow => PairingMessageResult::Allow(message),
        PairingCheckResult::Block => {
            // Policy is closed - send blocked response
            PairingMessageResult::SendBlockedResponse {
                response: generate_blocked_response(),
            }
        }
        PairingCheckResult::NeedPairing(request) => {
            // Create new pairing request and send response
            let response = middleware.generate_pairing_message(&request);
            PairingMessageResult::SendPairingResponse {
                request_id: request.id,
                response,
            }
        }
        PairingCheckResult::Pending(request_id) => {
            // Already have a pending request
            let response = middleware.generate_pending_message(&request_id);
            PairingMessageResult::SendPendingResponse {
                request_id,
                response,
            }
        }
    }
}

/// Generate a blocked response message
fn generate_blocked_response() -> String {
    "🔒 Direct messages are currently disabled.".to_string()
}

/// Generate a pairing-aware text response for channels with limited formatting
pub fn generate_simple_pairing_response(code: &str, channel: &str) -> String {
    format!(
        "Please complete pairing. Code: {}. Use 'pairing.approve {} {}' to approve.",
        code, channel, code
    )
}

/// Generate a pending response message
pub fn generate_simple_pending_response(code: &str) -> String {
    format!(
        "Pairing request pending. Code: {}. Please wait for approval.",
        code
    )
}

/// Pairing-aware message handler trait
#[async_trait::async_trait]
pub trait PairingAwareHandler: Send + Sync {
    /// Handle a message that passed pairing checks
    async fn handle_allowed_message(&self, message: ChannelMessage);

    /// Send a response to the user
    async fn send_response(&self, sender_id: &str, content: MessageContent);
}

/// Process message with automatic response handling
pub async fn process_with_handler<H: PairingAwareHandler>(
    message: ChannelMessage,
    middleware: &PairingMiddleware,
    policy: &crate::channels::config::DmPolicyConfig,
    handler: &H,
) {
    let sender_id = message.sender_id.clone();
    let result = process_incoming_message(message, middleware, policy);

    match result {
        PairingMessageResult::Allow(msg) => {
            handler.handle_allowed_message(msg).await;
        }
        PairingMessageResult::Block => {
            // Silent block - do nothing
        }
        PairingMessageResult::SendBlockedResponse { response } => {
            handler
                .send_response(
                    &sender_id,
                    MessageContent::text(response),
                )
                .await;
        }
        PairingMessageResult::SendPairingResponse {
            request_id: _,
            response,
        } => {
            handler
                .send_response(
                    &sender_id,
                    MessageContent::text(response),
                )
                .await;
        }
        PairingMessageResult::SendPendingResponse {
            request_id: _,
            response,
        } => {
            handler
                .send_response(
                    &sender_id,
                    MessageContent::text(response),
                )
                .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::config::{DmPolicy, DmPolicyConfig};
    use crate::pairing::PairingRegistry;
    use std::time::Duration;

    fn create_test_middleware() -> PairingMiddleware {
        let registry = Arc::new(PairingRegistry::new(Duration::from_secs(3600)));
        PairingMiddleware::new(registry)
    }

    fn create_test_message() -> ChannelMessage {
        ChannelMessage::new("telegram", "user123", "Hello", true)
    }

    #[test]
    fn test_process_open_policy() {
        let middleware = create_test_middleware();
        let msg = create_test_message();
        let policy = DmPolicyConfig::open();

        let result = process_incoming_message(msg, &middleware, &policy);
        assert!(matches!(result, PairingMessageResult::Allow(_)));
    }

    #[test]
    fn test_process_closed_policy() {
        let middleware = create_test_middleware();
        let msg = create_test_message();
        let policy = DmPolicyConfig::closed();

        let result = process_incoming_message(msg, &middleware, &policy);
        assert!(matches!(result, PairingMessageResult::SendBlockedResponse { .. }));
    }

    #[test]
    fn test_process_pairing_policy() {
        let middleware = create_test_middleware();
        let msg = create_test_message();
        let policy = DmPolicyConfig::pairing();

        let result = process_incoming_message(msg, &middleware, &policy);
        // Should need pairing since sender is not approved
        assert!(matches!(result, PairingMessageResult::SendPairingResponse { .. }));
    }

    #[test]
    fn test_process_group_without_mention() {
        let middleware = create_test_middleware();
        let msg = ChannelMessage::new("telegram", "user123", "Hello", false) // is_dm = false
            .with_mention(false);
        
        let policy = DmPolicyConfig {
            require_mention_in_groups: true,
            ..DmPolicyConfig::open()
        };

        let result = process_incoming_message(msg, &middleware, &policy);
        assert!(matches!(result, PairingMessageResult::Block));
    }

    #[test]
    fn test_generate_simple_pairing_response() {
        let response = generate_simple_pairing_response("ABC123", "telegram");
        assert!(response.contains("ABC123"));
        assert!(response.contains("telegram"));
        assert!(response.contains("pairing.approve"));
    }

    #[test]
    fn test_channel_message_builder() {
        let msg = ChannelMessage::new("discord", "user456", "Test", true)
            .with_sender_name("John")
            .with_mention(true);

        assert_eq!(msg.channel, "discord");
        assert_eq!(msg.sender_id, "user456");
        assert_eq!(msg.sender_name, Some("John".to_string()));
        assert!(msg.is_mention);
    }
}
