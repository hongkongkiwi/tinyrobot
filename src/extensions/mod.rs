//! Extensions System
//!
//! Provides a plugin-based extension framework for adding new channel protocols
//! to the carapace messaging system. Extensions are modular components that
//! implement the [Extension] trait to provide channel-specific functionality.
//!
//! # Overview
//!
//! The extension system allows adding support for new messaging protocols
//! without modifying core carapace code. Each extension is a self-contained
//! module that implements the [Extension] trait, providing:
//!
//! - Channel initialization and configuration
//! - Message sending and receiving
//! - Authentication and credential management
//! - Connection lifecycle management
//!
//! # Example
//!
//! ```rust
//! use crate::extensions::{Extension, ExtensionRegistry, ExtensionInfo};
//!
//! // Register a new extension
//! registry.register(MyExtension::new());
//! ```
//!
//! # Architecture
//!
//! - [Extension] - Core trait all extensions must implement
//! - [ExtensionRegistry] - Thread-safe registry for managing extensions
//! - [ExtensionInfo] - Metadata about an extension
//! - [ExtensionContext] - Runtime context provided to extensions

pub mod matrix;
pub mod nostr;
pub mod twitch;
pub mod mattermost;
pub mod google_chat;
pub mod line;

use crate::channels::ChannelStatus;
use crate::messages::outbound::MessageContent;
use async_trait::async_trait;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use tokio::sync::mpsc;

/// Information about an extension
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionInfo {
    /// Unique extension identifier
    pub id: String,
    /// Human-readable name
    pub name: String,
    /// Extension description
    pub description: String,
    /// Version string
    pub version: String,
    /// Author name
    pub author: String,
    /// Supported features
    pub features: Vec<ExtensionFeature>,
    /// Minimum carapace version required
    pub min_version: String,
}

impl ExtensionInfo {
    /// Create a new extension info
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        description: impl Into<String>,
        version: impl Into<String>,
        author: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            version: version.into(),
            author: author.into(),
            features: Vec::new(),
            min_version: "0.1.0".into(),
        }
    }

    /// Add a feature
    pub fn with_feature(mut self, feature: ExtensionFeature) -> Self {
        self.features.push(feature);
        self
    }

    /// Set the minimum carapace version
    pub fn with_min_version(mut self, version: impl Into<String>) -> Self {
        self.min_version = version.into();
        self
    }
}

/// Features supported by an extension
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionFeature {
    /// Supports text messages
    Text,
    /// Supports media attachments
    Media,
    /// Supports direct messages
    DirectMessages,
    /// Supports group/room messages
    GroupMessages,
    /// Supports threads
    Threads,
    /// Supports reactions
    Reactions,
    /// Supports message editing
    Edit,
    /// Supports message deletion
    Delete,
    /// Supports presence status
    Presence,
    /// Supports typing indicators
    TypingIndicator,
    /// Supports read receipts
    ReadReceipts,
    /// Supports push notifications
    PushNotifications,
    /// Supports webhooks
    Webhooks,
    /// Supports bots
    Bot,
    /// Supports E2E encryption
    Encryption,
    /// Supports OAuth authentication
    OAuth,
    /// Supports self-hosted deployment
    SelfHosted,
}

/// Extension configuration placeholder
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExtensionConfig {
    /// Extension-specific configuration
    #[serde(flatten)]
    pub inner: HashMap<String, serde_json::Value>,
}

impl ExtensionConfig {
    /// Create a new empty config
    pub fn new() -> Self {
        Self {
            inner: HashMap::new(),
        }
    }

    /// Set a configuration value
    pub fn set(&mut self, key: impl Into<String>, value: serde_json::Value) {
        self.inner.insert(key.into(), value);
    }

    /// Get a configuration value
    pub fn get(&self, key: &str) -> Option<&serde_json::Value> {
        self.inner.get(key)
    }

    /// Get a configuration value as a specific type
    pub fn get_typed<T>(&self, key: &str) -> Option<T>
    where
        T: serde::de::DeserializeOwned,
    {
        self.inner.get(key).and_then(|v| serde_json::from_value(v.clone()).ok())
    }
}

/// Result of an extension operation
pub type ExtensionResult<T> = Result<T, ExtensionError>;

/// Errors that can occur in extension operations
#[derive(Debug, thiserror::Error)]
pub enum ExtensionError {
    #[error("initialization error: {0}")]
    Initialization(String),

    #[error("configuration error: {0}")]
    Configuration(String),

    #[error("connection error: {0}")]
    Connection(String),

    #[error("network error: {0}")]
    Network(String),

    #[error("authentication error: {0}")]
    Authentication(String),

    #[error("message error: {0}")]
    Message(String),

    #[error("runtime error: {0}")]
    Runtime(String),

    #[error("not implemented: {0}")]
    NotImplemented(String),

    #[error("extension not found: {0}")]
    NotFound(String),

    #[error("extension already registered: {0}")]
    AlreadyRegistered(String),

    #[error("unsupported feature: {0}")]
    UnsupportedFeature(String),

    #[error("timeout: {0}")]
    Timeout(String),

    #[error("parse error: {0}")]
    Parse(String),

    #[error("aborted")]
    Aborted,
}

/// Status of an extension
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionStatus {
    /// Extension is loaded but not started
    Loaded,
    /// Extension is starting
    Starting,
    /// Extension is running
    Running,
    /// Extension is stopping
    Stopping,
    /// Extension is stopped
    Stopped,
    /// Extension encountered an error
    Error,
}

/// Runtime context provided to extensions
#[derive(Debug)]
pub struct ExtensionContext {
    /// Extension configuration (JSON value)
    pub config: Value,
    /// Sender for outbound messages
    pub message_tx: mpsc::Sender<MessageContent>,
    /// Extension-specific state
    pub state: RwLock<HashMap<String, Value>>,
}

impl ExtensionContext {
    /// Create a new context
    pub fn new(config: Value, message_tx: mpsc::Sender<MessageContent>) -> Self {
        Self {
            config,
            message_tx,
            state: RwLock::new(HashMap::new()),
        }
    }

    /// Get a state value
    pub fn get_state<T>(&self, key: &str) -> Option<T>
    where
        T: serde::de::DeserializeOwned,
    {
        self.state
            .read()
            .get(key)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    /// Set a state value
    pub fn set_state<T>(&self, key: impl Into<String>, value: T)
    where
        T: serde::Serialize,
    {
        let key = key.into();
        if let Ok(json) = serde_json::to_value(value) {
            self.state.write().insert(key, json);
        }
    }
}

/// Result of a message send operation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendResult {
    /// Channel identifier
    pub channel: String,
    /// Message ID assigned by the channel
    pub message_id: String,
    /// Destination identifier (user, room, etc.)
    pub destination: String,
    /// Timestamp when message was sent
    pub timestamp: i64,
}

/// Connection state for an extension
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionState {
    /// Current connection status
    pub status: ExtensionStatus,
    /// Last successful connection timestamp
    pub last_connected_at: Option<i64>,
    /// Last disconnection timestamp
    pub last_disconnected_at: Option<i64>,
    /// Last error message
    pub last_error: Option<String>,
    /// Number of reconnection attempts
    pub reconnect_attempts: u32,
}

/// Input target for message routing
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MessageTarget {
    /// Direct message to a user
    User(String),
    /// Message to a group/room/channel
    Group(String),
    /// Message to a thread
    Thread {
        /// Parent destination
        parent: Box<MessageTarget>,
        /// Thread ID
        thread_id: String,
    },
    /// Broadcast to multiple targets
    Broadcast(Vec<MessageTarget>),
}

/// Extension trait - all channel extensions must implement this
#[async_trait]
pub trait Extension: Send + Sync {
    /// Get extension information
    fn info(&self) -> &ExtensionInfo;

    /// Initialize the extension
    ///
    /// Called once when the extension is registered.
    /// Perform one-time setup here.
    async fn initialize(&mut self, _context: &ExtensionContext) -> ExtensionResult<()> {
        Ok(())
    }

    /// Configure the extension
    ///
    /// Called when configuration is updated.
    async fn configure(
        &mut self,
        _config: &ExtensionConfig,
    ) -> ExtensionResult<()> {
        Ok(())
    }

    /// Start the extension
    ///
    /// Called to begin the extension's operation.
    async fn start(&mut self) -> ExtensionResult<()> {
        Ok(())
    }

    /// Stop the extension
    ///
    /// Called to gracefully shut down the extension.
    async fn stop(&mut self) -> ExtensionResult<()> {
        Ok(())
    }

    /// Get the current status
    fn status(&self) -> ExtensionStatus;

    /// Get the connection state
    fn connection_state(&self) -> Option<ConnectionState>;

    /// Send a text message
    async fn send_text(
        &self,
        target: &MessageTarget,
        text: &str,
    ) -> ExtensionResult<SendResult>;

    /// Send a media message
    async fn send_media(
        &self,
        _target: &MessageTarget,
        _media_url: &str,
        _caption: Option<&str>,
    ) -> ExtensionResult<SendResult> {
        Err(ExtensionError::NotImplemented(
            "send_media not implemented".into(),
        ))
    }

    /// Get the channel status
    async fn get_channel_status(&self) -> ExtensionResult<ChannelStatus> {
        Ok(match self.status() {
            ExtensionStatus::Running => ChannelStatus::Connected,
            ExtensionStatus::Error => ChannelStatus::Error,
            ExtensionStatus::Starting | ExtensionStatus::Stopping => {
                ChannelStatus::Connecting
            }
            ExtensionStatus::Loaded | ExtensionStatus::Stopped => {
                ChannelStatus::Disconnected
            }
        })
    }

    /// Validate the extension configuration
    fn validate_config(&self, _config: &ExtensionConfig) -> ExtensionResult<()> {
        Ok(())
    }

    /// Get the default configuration
    fn default_config(&self) -> ExtensionConfig {
        ExtensionConfig::new()
    }
}

/// Display implementation for ExtensionInfo
impl fmt::Display for ExtensionInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} v{} - {}",
            self.name, self.version, self.description
        )
    }
}

/// Display implementation for ExtensionStatus
impl fmt::Display for ExtensionStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loaded => write!(f, "loaded"),
            Self::Starting => write!(f, "starting"),
            Self::Running => write!(f, "running"),
            Self::Stopping => write!(f, "stopping"),
            Self::Stopped => write!(f, "stopped"),
            Self::Error => write!(f, "error"),
        }
    }
}

/// Thread-safe registry for extensions
#[derive(Default)]
pub struct ExtensionRegistry {
    extensions: RwLock<HashMap<String, RegisteredExtension>>,
}

impl fmt::Debug for ExtensionRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let extensions = self.extensions.read();
        f.debug_struct("ExtensionRegistry")
            .field("count", &extensions.len())
            .finish_non_exhaustive()
    }
}

impl ExtensionRegistry {
    /// Create a new empty registry
    pub fn new() -> Self {
        Self {
            extensions: RwLock::new(HashMap::new()),
        }
    }

    /// Register an extension
    ///
    /// Returns an error if an extension with the same ID is already registered.
    pub fn register<E: 'static + Extension>(&self, extension: E) -> ExtensionResult<()> {
        let info = extension.info().clone();
        let id = info.id.clone();

        let boxed_extension: Box<dyn Extension> = Box::new(extension);

        let mut extensions = self.extensions.write();
        if extensions.contains_key(&id) {
            return Err(ExtensionError::AlreadyRegistered(id));
        }

        extensions.insert(
            id,
            RegisteredExtension {
                info,
                extension: Arc::new(RwLock::new(Some(boxed_extension))),
            },
        );

        Ok(())
    }

    /// Unregister an extension
    ///
    /// Returns the unregistered extension if it existed.
    pub fn unregister(&self, id: &str) -> Option<Box<dyn Extension>> {
        let mut extensions = self.extensions.write();
        extensions.remove(id).map(|reg| {
            let mut inner = reg.extension.write();
            inner.take().expect("Extension was locked during unregister")
        })
    }

    /// Get an extension by ID
    pub fn get(&self, id: &str) -> Option<ExtensionRef> {
        let extensions = self.extensions.read();
        extensions.get(id).map(|reg| ExtensionRef {
            id: reg.info.id.clone(),
            extension_arc: reg.extension.clone(),
        })
    }

    /// Check if an extension is registered
    pub fn contains(&self, id: &str) -> bool {
        self.extensions.read().contains_key(id)
    }

    /// List all registered extensions
    pub fn list(&self) -> Vec<ExtensionInfo> {
        self.extensions
            .read()
            .values()
            .map(|reg| reg.info.clone())
            .collect()
    }

    /// Get count of registered extensions
    pub fn len(&self) -> usize {
        self.extensions.read().len()
    }

    /// Check if registry is empty
    pub fn is_empty(&self) -> bool {
        self.extensions.read().is_empty()
    }

    /// Get extensions by feature
    pub fn with_feature(&self, feature: ExtensionFeature) -> Vec<ExtensionInfo> {
        self.extensions
            .read()
            .values()
            .filter(|reg| reg.info.features.contains(&feature))
            .map(|reg| reg.info.clone())
            .collect()
    }

    /// Initialize all registered extensions
    pub async fn initialize_all(
        &self,
        context: &ExtensionContext,
    ) -> ExtensionResult<()> {
        let extensions = self.extensions.read();
        let mut failures = Vec::new();

        for reg in extensions.values() {
            let mut ext = reg.extension.write();
            if let Some(extension) = ext.as_mut() {
                if let Err(e) = extension.initialize(context).await {
                    failures.push((extension.info().id.clone(), e));
                }
            }
        }

        if failures.is_empty() {
            Ok(())
        } else {
            let errors: Vec<String> = failures
                .into_iter()
                .map(|(id, e)| format!("{}: {}", id, e))
                .collect();
            Err(ExtensionError::Initialization(errors.join("; ")))
        }
    }

    /// Start all registered extensions
    pub async fn start_all(&self) -> ExtensionResult<()> {
        let extensions = self.extensions.read();
        let mut failures = Vec::new();

        for reg in extensions.values() {
            let mut ext = reg.extension.write();
            if let Some(extension) = ext.as_mut() {
                if let Err(e) = extension.start().await {
                    failures.push((extension.info().id.clone(), e));
                }
            }
        }

        if failures.is_empty() {
            Ok(())
        } else {
            let errors: Vec<String> = failures
                .into_iter()
                .map(|(id, e)| format!("{}: {}", id, e))
                .collect();
            Err(ExtensionError::Runtime(errors.join("; ")))
        }
    }

    /// Stop all registered extensions
    pub async fn stop_all(&self) -> ExtensionResult<()> {
        let extensions = self.extensions.read();
        let mut failures = Vec::new();

        for reg in extensions.values() {
            let mut ext = reg.extension.write();
            if let Some(extension) = ext.as_mut() {
                if let Err(e) = extension.stop().await {
                    failures.push((extension.info().id.clone(), e));
                }
            }
        }

        if failures.is_empty() {
            Ok(())
        } else {
            let errors: Vec<String> = failures
                .into_iter()
                .map(|(id, e)| format!("{}: {}", id, e))
                .collect();
            Err(ExtensionError::Runtime(errors.join("; ")))
        }
    }
}

/// A registered extension with its info and boxed instance
struct RegisteredExtension {
    info: ExtensionInfo,
    extension: Arc<RwLock<Option<Box<dyn Extension>>>>,
}

/// A reference to a registered extension
#[derive(Clone)]
pub struct ExtensionRef {
    id: String,
    // Store the Arc reference to allow cloning
    extension_arc: Arc<RwLock<Option<Box<dyn Extension>>>>,
}

impl ExtensionRef {
    /// Get the extension ID
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Get the current status
    pub fn status(&self) -> ExtensionStatus {
        let ext = self.extension_arc.read();
        ext.as_ref().map(|e| e.status()).unwrap_or(ExtensionStatus::Loaded)
    }

    /// Get the connection state
    pub fn connection_state(&self) -> Option<ConnectionState> {
        let ext = self.extension_arc.read();
        ext.as_ref().and_then(|e| e.connection_state())
    }
}

/// Create a shared extension registry
pub fn create_registry() -> Arc<ExtensionRegistry> {
    Arc::new(ExtensionRegistry::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    #[derive(Debug)]
    struct TestExtension;

    #[async_trait]
    impl Extension for TestExtension {
        fn info(&self) -> &ExtensionInfo {
            static INFO: OnceLock<ExtensionInfo> = OnceLock::new();
            INFO.get_or_init(|| {
                ExtensionInfo::new(
                    "test",
                    "Test Extension",
                    "A test extension",
                    "1.0.0",
                    "Test Author",
                )
            })
        }

        fn status(&self) -> ExtensionStatus {
            ExtensionStatus::Loaded
        }

        fn connection_state(&self) -> Option<ConnectionState> {
            None
        }

        async fn send_text(
            &self,
            _target: &MessageTarget,
            _text: &str,
        ) -> ExtensionResult<SendResult> {
            Ok(SendResult {
                channel: "test".into(),
                message_id: "test-123".into(),
                destination: "test-dest".into(),
                timestamp: 1234567890,
            })
        }
    }

    #[tokio::test]
    async fn test_registry_register() {
        let registry = ExtensionRegistry::new();
        let ext = TestExtension;

        assert!(registry.register(ext).is_ok());
        assert!(registry.contains("test"));
        assert_eq!(registry.len(), 1);
    }

    #[tokio::test]
    async fn test_registry_duplicate_registration() {
        let registry = ExtensionRegistry::new();
        let ext1 = TestExtension;
        let ext2 = TestExtension;

        registry.register(ext1).unwrap();
        assert!(matches!(
            registry.register(ext2),
            Err(ExtensionError::AlreadyRegistered(_))
        ));
    }

    #[tokio::test]
    async fn test_registry_list() {
        let registry = ExtensionRegistry::new();
        let ext = TestExtension;

        registry.register(ext).unwrap();
        let list = registry.list();

        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "test");
    }

    #[tokio::test]
    async fn test_registry_unregister() {
        let registry = ExtensionRegistry::new();
        let ext = TestExtension;

        registry.register(ext).unwrap();
        let unreg = registry.unregister("test");

        assert!(unreg.is_some());
        assert!(!registry.contains("test"));
        assert!(registry.is_empty());
    }

    #[test]
    fn test_extension_info_display() {
        let info = ExtensionInfo::new("test", "Test", "Description", "1.0.0", "Author");
        assert_eq!(info.to_string(), "Test v1.0.0 - Description");
    }

    #[test]
    fn test_extension_config() {
        let mut config = ExtensionConfig::new();
        config.set("key1", serde_json::json!("value1"));
        config.set("key2", serde_json::json!(42));

        assert_eq!(config.get("key1"), Some(&serde_json::json!("value1")));
        assert_eq!(config.get_typed::<String>("key1"), Some("value1".into()));
        assert_eq!(config.get_typed::<i32>("key2"), Some(42));
    }
}
