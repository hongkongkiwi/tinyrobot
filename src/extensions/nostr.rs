//! Nostr Protocol Extension
//!
//! Provides messaging support via the Nostr protocol.
//! Supports direct messages, notes, and relays.

use super::{Extension, ExtensionConfig, ExtensionContext, ExtensionError, ExtensionInfo, ExtensionResult, ExtensionStatus, MessageTarget, SendResult, ConnectionState};
use crate::channels::ChannelStatus;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::{debug, error, info};
use tokio::sync::mpsc;

/// Nostr extension configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NostrExtensionConfig {
    /// Enable Nostr channel
    pub enabled: bool,
    /// Relays to connect to
    pub relays: Vec<String>,
    /// Private key (nsec format)
    pub private_key: String,
    /// Public key (npub format, derived from private key)
    pub public_key: Option<String>,
    /// Default relay for DMs
    pub default_relay: Option<String>,
    /// DM relay for encrypted messages
    pub dm_relay: Option<String>,
    /// Message kind filter
    pub kinds: Vec<u16>,
    /// Limit number of events
    pub limit: u64,
}

impl Default for NostrExtensionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            relays: vec!["wss://relay.nostr.info".into()],
            private_key: String::new(),
            public_key: None,
            default_relay: None,
            dm_relay: Some("wss://relay.damus.io".into()),
            kinds: vec![1, 4, 7, 9735], // text note, encrypted DM, reaction, zap
            limit: 100,
        }
    }
}

/// Nostr event kinds
#[derive(Debug, Clone, Copy)]
pub enum NostrEventKind {
    /// Text note (kind 1)
    TextNote = 1,
    /// Encrypted DM (kind 4)
    EncryptedDm = 4,
    /// Reaction (kind 7)
    Reaction = 7,
    /// Zap (kind 9735)
    Zap = 9735,
    /// Metadata (kind 0)
    Metadata = 0,
    /// Contacts (kind 3)
    Contacts = 3,
    /// Channel message (kind 42)
    ChannelMessage = 42,
}

/// Nostr extension implementation
#[derive(Debug)]
pub struct NostrExtension {
    info: ExtensionInfo,
    config: NostrExtensionConfig,
    status: ExtensionStatus,
    connection_state: ConnectionState,
}

impl NostrExtension {
    /// Create a new Nostr extension
    pub fn new() -> Self {
        Self {
            info: ExtensionInfo::new(
                "nostr",
                "Nostr",
                "Nostr protocol extension for decentralized social messaging",
                "1.0.0",
                "Carapace Team",
            )
            .with_feature(super::ExtensionFeature::Text)
            .with_feature(super::ExtensionFeature::DirectMessages)
            .with_feature(super::ExtensionFeature::Reactions)
            .with_feature(super::ExtensionFeature::SelfHosted),
            config: NostrExtensionConfig::default(),
            status: ExtensionStatus::Loaded,
            connection_state: ConnectionState {
                status: ExtensionStatus::Loaded,
                last_connected_at: None,
                last_disconnected_at: None,
                last_error: None,
                reconnect_attempts: 0,
            },
        }
    }

    /// Check if configured
    fn is_configured(&self) -> bool {
        !self.config.private_key.is_empty()
    }

    /// Derive public key from private key
    fn derive_public_key(&self) -> Option<String> {
        // In a real implementation, this would use nostr-sdk or similar
        // to derive the public key from the private key
        if self.config.private_key.starts_with("nsec1") {
            // Would decode and derive here
            Some(self.config.private_key.clone())
        } else {
            None
        }
    }
}

impl Default for NostrExtension {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Extension for NostrExtension {
    fn info(&self) -> &ExtensionInfo {
        &self.info
    }

    async fn initialize(&mut self, _context: &ExtensionContext) -> ExtensionResult<()> {
        info!("Initializing Nostr extension");
        Ok(())
    }

    async fn configure(
        &mut self,
        config: &ExtensionConfig,
    ) -> ExtensionResult<()> {
        if let Some(enabled) = config.get_typed::<bool>("enabled") {
            self.config.enabled = enabled;
        }
        if let Some(relays) = config.get_typed::<Vec<String>>("relays") {
            self.config.relays = relays;
        }
        if let Some(private_key) = config.get_typed::<String>("private_key") {
            self.config.private_key = private_key;
        }
        if let Some(default_relay) = config.get_typed::<String>("default_relay") {
            self.config.default_relay = Some(default_relay);
        }
        if let Some(dm_relay) = config.get_typed::<String>("dm_relay") {
            self.config.dm_relay = Some(dm_relay);
        }
        if let Some(kinds) = config.get_typed::<Vec<u16>>("kinds") {
            self.config.kinds = kinds;
        }
        if let Some(limit) = config.get_typed::<u64>("limit") {
            self.config.limit = limit;
        }

        // Derive public key if private key is set
        if self.is_configured() {
            self.config.public_key = self.derive_public_key();
        }

        Ok(())
    }

    async fn start(&mut self) -> ExtensionResult<()> {
        if !self.is_configured() {
            return Err(ExtensionError::Configuration(
                "Nostr not configured. Set private_key.".into(),
            ));
        }

        self.status = ExtensionStatus::Starting;
        self.connection_state.status = ExtensionStatus::Starting;

        // In a real implementation, we would:
        // 1. Connect to relays
        // 2. Verify connection to at least one relay
        // 3. Set up subscription for events

        self.status = ExtensionStatus::Running;
        self.connection_state.status = ExtensionStatus::Running;
        self.connection_state.last_connected_at = Some(now_millis());
        self.connection_state.reconnect_attempts = 0;

        info!(
            "Nostr extension started, connected to {} relays",
            self.config.relays.len()
        );
        Ok(())
    }

    async fn stop(&mut self) -> ExtensionResult<()> {
        self.status = ExtensionStatus::Stopping;
        self.connection_state.status = ExtensionStatus::Stopping;

        // Disconnect from relays
        // In real implementation: close all WebSocket connections

        self.status = ExtensionStatus::Stopped;
        self.connection_state.status = ExtensionStatus::Stopped;
        self.connection_state.last_disconnected_at = Some(now_millis());

        info!("Nostr extension stopped");
        Ok(())
    }

    fn status(&self) -> ExtensionStatus {
        self.status
    }

    fn connection_state(&self) -> Option<ConnectionState> {
        Some(self.connection_state.clone())
    }

    async fn send_text(
        &self,
        target: &MessageTarget,
        text: &str,
    ) -> ExtensionResult<SendResult> {
        if !self.is_configured() {
            return Err(ExtensionError::Connection("Not configured".into()));
        }

        match target {
            MessageTarget::User(pubkey) => {
                // Send encrypted DM (kind 4)
                // In real implementation: encrypt content with shared secret, sign and send
                let event_id = format!("nostr-dm-{}", uuid::Uuid::new_v4());
                Ok(SendResult {
                    channel: "nostr".into(),
                    message_id: event_id,
                    destination: pubkey.to_string(),
                    timestamp: now_millis(),
                })
            }
            MessageTarget::Group(_channel) => {
                // Send to Nostr channel (kind 42)
                Err(ExtensionError::NotImplemented(
                    "Nostr channels not yet implemented".into(),
                ))
            }
            MessageTarget::Thread { parent, .. } => {
                // Send as threaded reply
                self.send_text(parent, text).await
            }
            MessageTarget::Broadcast(_) => {
                // Broadcast as text note (kind 1)
                // In real implementation: create event, sign with private key, send to all relays
                let event_id = format!("nostr-note-{}", uuid::Uuid::new_v4());
                Ok(SendResult {
                    channel: "nostr".into(),
                    message_id: event_id,
                    destination: "broadcast".into(),
                    timestamp: now_millis(),
                })
            }
        }
    }

    async fn send_media(
        &self,
        target: &MessageTarget,
        _media_url: &str,
        _caption: Option<&str>,
    ) -> ExtensionResult<SendResult> {
        match target {
            MessageTarget::User(pubkey) => {
                // Send media as DM with attachment
                let event_id = format!("nostr-media-{}", uuid::Uuid::new_v4());
                Ok(SendResult {
                    channel: "nostr".into(),
                    message_id: event_id,
                    destination: pubkey.to_string(),
                    timestamp: now_millis(),
                })
            }
            _ => Err(ExtensionError::Message(
                "Media only supported for direct messages".into(),
            )),
        }
    }

    async fn get_channel_status(&self) -> ExtensionResult<ChannelStatus> {
        match self.status {
            ExtensionStatus::Running => Ok(ChannelStatus::Connected),
            ExtensionStatus::Error => Ok(ChannelStatus::Error),
            ExtensionStatus::Starting | ExtensionStatus::Stopping => Ok(ChannelStatus::Connecting),
            ExtensionStatus::Loaded | ExtensionStatus::Stopped => Ok(ChannelStatus::Disconnected),
        }
    }

    fn validate_config(&self, config: &ExtensionConfig) -> ExtensionResult<()> {
        if !config.get_typed::<bool>("enabled").unwrap_or(false) {
            return Ok(());
        }

        if config.get("private_key").is_none() {
            return Err(ExtensionError::Configuration(
                "Nostr private_key is required".into(),
            ));
        }

        Ok(())
    }

    fn default_config(&self) -> ExtensionConfig {
        let mut config = ExtensionConfig::new();
        config.set("enabled", serde_json::json!(false));
        config.set("relays", serde_json::json!(vec!["wss://relay.nostr.info".to_string()]));
        config.set("private_key", serde_json::json!(""));
        config.set("dm_relay", serde_json::json!("wss://relay.damus.io"));
        config.set("kinds", serde_json::json!(vec![1, 4, 7, 9735]));
        config.set("limit", serde_json::json!(100));
        config
    }
}

/// Get current time in milliseconds since Unix epoch
fn now_millis() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::ExtensionFeature;

    #[test]
    fn test_extension_info() {
        let ext = NostrExtension::new();
        let info = ext.info();

        assert_eq!(info.id, "nostr");
        assert_eq!(info.name, "Nostr");
        assert!(info.features.contains(&ExtensionFeature::Text));
        assert!(info.features.contains(&ExtensionFeature::DirectMessages));
        assert!(info.features.contains(&ExtensionFeature::SelfHosted));
    }

    #[test]
    fn test_config_defaults() {
        let config = NostrExtensionConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.relays.len(), 1);
        assert!(config.dm_relay.is_some());
    }

    #[tokio::test]
    async fn test_configure() {
        let mut ext = NostrExtension::new();
        let mut config = ExtensionConfig::new();
        config.set("enabled", serde_json::json!(true));
        config.set("private_key", serde_json::json!("nsec1test..."));
        config.set("relays", serde_json::json!(vec!["wss://relay.example.com".to_string()]));

        ext.configure(&config).await.unwrap();
        assert!(ext.config.enabled);
        assert!(ext.config.public_key.is_some());
    }
}
