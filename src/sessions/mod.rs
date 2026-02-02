//! Session and storage layer
//!
//! Provides persistence for sessions and chat history with compaction support.
//! Sessions are stored in `~/.tinyrobot/sessions/` using JSONL format for
//! append-friendly history operations.
//!
//! ## Agent-to-Agent Communication
//!
//! The `comms` and `registry` modules provide inter-session messaging:
//! - `SessionMessage`: Messages between sessions (text, tool requests, replies)
//! - `SessionRegistry`: Central registry for mailbox management and sub-agent coordination
//! - `SessionMailbox`: Per-session message storage with unread tracking

mod comms;
mod handoff;
mod integrity;
mod registry;
mod retention;
mod store;

pub use comms::{
    SessionCommsStatus, SessionError, SessionInfo, SessionMailbox, SessionMessage,
    SessionMessageType, SessionResult,
};
pub use handoff::{ChannelPreferences, HandoffEvent, HandoffReason, SessionHandoffService};
pub use integrity::{IntegrityError, SessionIntegrity};
pub use registry::{create_registry, RegistryStats, SessionRegistry};
pub use retention::{CleanupResult, RetentionPolicy, SessionRetention};
pub use store::{
    ArchiveResult, ArchivedSession, ChatMessage, CompactionMetadata, MessageRole, RestoreResult,
    Session, SessionFilter, SessionMetadata, SessionStatus, SessionStore, SessionStoreError,
};

/// Create a new session store with default settings
pub fn create_store() -> SessionStore {
    SessionStore::new()
}

/// Create a session store with a custom base path
pub fn create_store_with_path(base_path: std::path::PathBuf) -> SessionStore {
    SessionStore::with_base_path(base_path)
}

/// Create a new session handoff service
pub fn create_handoff_service() -> std::sync::Arc<SessionHandoffService> {
    std::sync::Arc::new(SessionHandoffService::new())
}
