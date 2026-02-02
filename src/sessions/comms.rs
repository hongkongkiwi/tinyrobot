//! Session-to-session communication types
//!
//! Provides message types for inter-session communication between agents,
//! enabling agent-to-agent messaging, tool requests/responses, and sub-agent coordination.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Type of session message
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionMessageType {
    /// Plain text message
    Text,
    /// Tool execution request
    ToolRequest,
    /// Tool execution response
    ToolResponse,
    /// Announce presence to another session
    Announce,
    /// Reply from a sub-agent
    Reply,
    /// Status update from sub-agent
    Status,
    /// Completion notification
    Complete,
}

impl std::fmt::Display for SessionMessageType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text => write!(f, "text"),
            Self::ToolRequest => write!(f, "tool_request"),
            Self::ToolResponse => write!(f, "tool_response"),
            Self::Announce => write!(f, "announce"),
            Self::Reply => write!(f, "reply"),
            Self::Status => write!(f, "status"),
            Self::Complete => write!(f, "complete"),
        }
    }
}

/// A message sent between sessions
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionMessage {
    /// Unique message ID
    pub id: String,
    /// Source session key
    pub from_session: String,
    /// Destination session key
    pub to_session: String,
    /// Message content
    pub content: String,
    /// Message type
    pub message_type: SessionMessageType,
    /// Timestamp (Unix milliseconds)
    pub timestamp: u64,
    /// ID of message this is replying to (if any)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    /// Additional metadata
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<HashMap<String, serde_json::Value>>,
}

impl SessionMessage {
    /// Create a new session message
    pub fn new(
        from_session: impl Into<String>,
        to_session: impl Into<String>,
        content: impl Into<String>,
        message_type: SessionMessageType,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            from_session: from_session.into(),
            to_session: to_session.into(),
            content: content.into(),
            message_type,
            timestamp: now_millis(),
            reply_to: None,
            metadata: None,
        }
    }

    /// Create a text message
    pub fn text(
        from: impl Into<String>,
        to: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self::new(from, to, content, SessionMessageType::Text)
    }

    /// Create an announcement message
    pub fn announce(
        from: impl Into<String>,
        to: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self::new(from, to, content, SessionMessageType::Announce)
    }

    /// Create a reply message
    pub fn reply(
        from: impl Into<String>,
        to: impl Into<String>,
        content: impl Into<String>,
        reply_to: impl Into<String>,
    ) -> Self {
        let mut msg = Self::new(from, to, content, SessionMessageType::Reply);
        msg.reply_to = Some(reply_to.into());
        msg
    }

    /// Create a tool request message
    pub fn tool_request(
        from: impl Into<String>,
        to: impl Into<String>,
        tool_name: impl Into<String>,
        params: serde_json::Value,
    ) -> Self {
        let content = serde_json::json!({
            "tool": tool_name.into(),
            "params": params
        })
        .to_string();
        Self::new(from, to, content, SessionMessageType::ToolRequest)
    }

    /// Create a tool response message
    pub fn tool_response(
        from: impl Into<String>,
        to: impl Into<String>,
        result: serde_json::Value,
        reply_to: impl Into<String>,
    ) -> Self {
        let mut msg = Self::new(
            from,
            to,
            result.to_string(),
            SessionMessageType::ToolResponse,
        );
        msg.reply_to = Some(reply_to.into());
        msg
    }

    /// Create a status update message
    pub fn status(
        from: impl Into<String>,
        to: impl Into<String>,
        status: impl Into<String>,
        progress: Option<u8>,
    ) -> Self {
        let content = serde_json::json!({
            "status": status.into(),
            "progress": progress
        })
        .to_string();
        Self::new(from, to, content, SessionMessageType::Status)
    }

    /// Create a completion message
    pub fn complete(
        from: impl Into<String>,
        to: impl Into<String>,
        result: impl Into<String>,
    ) -> Self {
        Self::new(from, to, result.into(), SessionMessageType::Complete)
    }

    /// Set metadata
    pub fn with_metadata(mut self, metadata: HashMap<String, serde_json::Value>) -> Self {
        self.metadata = Some(metadata);
        self
    }

    /// Parse content as JSON
    pub fn parse_content<T: for<'de> Deserialize<'de>>(&self) -> Result<T, serde_json::Error> {
        serde_json::from_str(&self.content)
    }
}

/// Mailbox for a session - stores incoming messages
#[derive(Debug, Clone)]
pub struct SessionMailbox {
    /// Session key this mailbox belongs to
    pub session_key: String,
    /// Messages in the mailbox
    pub messages: Vec<SessionMessage>,
    /// Number of unread messages
    pub unread_count: usize,
    /// When the mailbox was created
    pub created_at: u64,
    /// Last activity timestamp
    pub last_activity_at: u64,
}

impl SessionMailbox {
    /// Create a new mailbox for a session
    pub fn new(session_key: impl Into<String>) -> Self {
        let now = now_millis();
        Self {
            session_key: session_key.into(),
            messages: Vec::new(),
            unread_count: 0,
            created_at: now,
            last_activity_at: now,
        }
    }

    /// Add a message to the mailbox
    pub fn add_message(&mut self, message: SessionMessage) {
        self.messages.push(message);
        self.unread_count += 1;
        self.last_activity_at = now_millis();
    }

    /// Mark all messages as read
    pub fn mark_read(&mut self) {
        self.unread_count = 0;
    }

    /// Get unread messages
    pub fn unread_messages(&self) -> Vec<&SessionMessage> {
        let start = self.messages.len().saturating_sub(self.unread_count);
        self.messages.iter().skip(start).collect()
    }

    /// Get messages from a specific session
    pub fn messages_from(&self, session_key: &str) -> Vec<&SessionMessage> {
        self.messages
            .iter()
            .filter(|m| m.from_session == session_key)
            .collect()
    }

    /// Get messages of a specific type
    pub fn messages_of_type(&self, msg_type: SessionMessageType) -> Vec<&SessionMessage> {
        self.messages
            .iter()
            .filter(|m| m.message_type == msg_type)
            .collect()
    }

    /// Clear all messages
    pub fn clear(&mut self) {
        self.messages.clear();
        self.unread_count = 0;
    }

    /// Get recent messages with optional limit
    pub fn recent_messages(&self, limit: Option<usize>) -> Vec<&SessionMessage> {
        let limit = limit.unwrap_or(self.messages.len());
        self.messages.iter().rev().take(limit).rev().collect()
    }
}

/// Information about a session for listing
#[derive(Debug, Clone, Serialize)]
pub struct SessionInfo {
    /// Session key
    pub key: String,
    /// Agent ID if assigned
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// When the session was created
    pub created_at: u64,
    /// Last activity timestamp
    pub last_active: u64,
    /// Total message count in mailbox
    pub message_count: usize,
    /// Whether this is a sub-agent session
    pub is_subagent: bool,
    /// Parent session key if this is a sub-agent
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_session: Option<String>,
    /// Current task description (if sub-agent)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// Current status
    pub status: SessionCommsStatus,
}

/// Status of a session in the communication system
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionCommsStatus {
    /// Active and ready
    Active,
    /// Busy processing
    Busy,
    /// Waiting for response
    Waiting,
    /// Completed task
    Completed,
    /// Error state
    Error,
}

impl std::fmt::Display for SessionCommsStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Active => write!(f, "active"),
            Self::Busy => write!(f, "busy"),
            Self::Waiting => write!(f, "waiting"),
            Self::Completed => write!(f, "completed"),
            Self::Error => write!(f, "error"),
        }
    }
}

impl Default for SessionCommsStatus {
    fn default() -> Self {
        Self::Active
    }
}

/// Errors that can occur during session communication
#[derive(Debug, Clone, thiserror::Error)]
pub enum SessionError {
    #[error("Session not found: {0}")]
    NotFound(String),
    #[error("Session is not active: {0}")]
    NotActive(String),
    #[error("Mailbox is full for session: {0}")]
    MailboxFull(String),
    #[error("Invalid message: {0}")]
    InvalidMessage(String),
    #[error("Communication error: {0}")]
    Communication(String),
    #[error("Sub-agent spawn failed: {0}")]
    SpawnFailed(String),
    #[error("Timeout waiting for response from: {0}")]
    Timeout(String),
}

/// Result type for session operations
pub type SessionResult<T> = Result<T, SessionError>;

/// Get current time in milliseconds since Unix epoch
fn now_millis() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_session_message_creation() {
        let msg = SessionMessage::text("session-a", "session-b", "Hello!");
        assert_eq!(msg.from_session, "session-a");
        assert_eq!(msg.to_session, "session-b");
        assert_eq!(msg.content, "Hello!");
        assert_eq!(msg.message_type, SessionMessageType::Text);
        assert!(msg.timestamp > 0);
    }

    #[test]
    fn test_session_message_reply() {
        let original = SessionMessage::text("a", "b", "Original");
        let reply = SessionMessage::reply("b", "a", "Reply content", &original.id);

        assert_eq!(reply.reply_to, Some(original.id));
        assert_eq!(reply.message_type, SessionMessageType::Reply);
    }

    #[test]
    fn test_mailbox_operations() {
        let mut mailbox = SessionMailbox::new("test-session");
        assert_eq!(mailbox.unread_count, 0);

        mailbox.add_message(SessionMessage::text("a", "test-session", "Hello"));
        assert_eq!(mailbox.unread_count, 1);
        assert_eq!(mailbox.messages.len(), 1);

        mailbox.add_message(SessionMessage::text("b", "test-session", "World"));
        assert_eq!(mailbox.unread_count, 2);

        let unread = mailbox.unread_messages();
        assert_eq!(unread.len(), 2);

        mailbox.mark_read();
        assert_eq!(mailbox.unread_count, 0);
    }

    #[test]
    fn test_mailbox_messages_from() {
        let mut mailbox = SessionMailbox::new("test");
        mailbox.add_message(SessionMessage::text("alice", "test", "Hi"));
        mailbox.add_message(SessionMessage::text("bob", "test", "Hey"));
        mailbox.add_message(SessionMessage::text("alice", "test", "Again"));

        let from_alice = mailbox.messages_from("alice");
        assert_eq!(from_alice.len(), 2);

        let from_bob = mailbox.messages_from("bob");
        assert_eq!(from_bob.len(), 1);
    }

    #[test]
    fn test_tool_request_response() {
        let request = SessionMessage::tool_request(
            "session-a",
            "session-b",
            "search",
            serde_json::json!({"query": "rust"}),
        );

        assert_eq!(request.message_type, SessionMessageType::ToolRequest);
        let parsed: serde_json::Value = request.parse_content().unwrap();
        assert_eq!(parsed["tool"], "search");

        let response = SessionMessage::tool_response(
            "session-b",
            "session-a",
            serde_json::json!({"results": ["a", "b"]}),
            &request.id,
        );

        assert_eq!(response.message_type, SessionMessageType::ToolResponse);
        assert_eq!(response.reply_to, Some(request.id));
    }

    #[test]
    fn test_session_status_display() {
        assert_eq!(SessionCommsStatus::Active.to_string(), "active");
        assert_eq!(SessionCommsStatus::Busy.to_string(), "busy");
        assert_eq!(SessionCommsStatus::Completed.to_string(), "completed");
    }
}
