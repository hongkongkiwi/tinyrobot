//! Session Registry for inter-session communication
//!
//! Provides a central registry for session-to-session messaging,
//! mailbox management, and sub-agent spawning/coordination.

use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::comms::{
    SessionCommsStatus, SessionError, SessionInfo, SessionMailbox, SessionMessage,
    SessionMessageType, SessionResult,
};
use super::store::{ChatMessage, SessionStore};

/// Maximum number of messages per mailbox before dropping old ones
const MAX_MAILBOX_MESSAGES: usize = 1000;

/// Session registry for inter-session communication
#[derive(Debug)]
pub struct SessionRegistry {
    /// Mailboxes by session key
    mailboxes: RwLock<HashMap<String, SessionMailbox>>,
    /// Real-time subscribers by session key
    subscribers: RwLock<HashMap<String, Vec<mpsc::UnboundedSender<SessionMessage>>>>,
    /// Sub-agent metadata (session_key -> parent info)
    subagent_info: RwLock<HashMap<String, SubagentInfo>>,
    /// Session store reference for history access
    pub session_store: Arc<SessionStore>,
}

/// Information about a sub-agent session
#[derive(Debug, Clone)]
struct SubagentInfo {
    /// Parent session key
    parent_session: String,
    /// Task description
    task: String,
    /// Spawn timestamp
    spawned_at: u64,
}

impl SessionRegistry {
    /// Create a new session registry
    pub fn new(session_store: Arc<SessionStore>) -> Self {
        Self {
            mailboxes: RwLock::new(HashMap::new()),
            subscribers: RwLock::new(HashMap::new()),
            subagent_info: RwLock::new(HashMap::new()),
            session_store,
        }
    }

    /// Create a new session registry with the default session store
    pub fn with_default_store() -> Self {
        Self::new(Arc::new(SessionStore::new()))
    }

    // =======================================================================
    // Message Operations
    // =======================================================================

    /// Send a message from one session to another
    pub fn send(&self, msg: SessionMessage) -> SessionResult<()> {
        // Validate message
        if msg.from_session.is_empty() || msg.to_session.is_empty() {
            return Err(SessionError::InvalidMessage(
                "from_session and to_session are required".to_string(),
            ));
        }

        let to_session = msg.to_session.clone();

        // Store in recipient's mailbox
        {
            let mut mailboxes = self.mailboxes.write();
            let mailbox = mailboxes
                .entry(to_session.clone())
                .or_insert_with(|| SessionMailbox::new(&to_session));

            // Prune old messages if mailbox is full
            if mailbox.messages.len() >= MAX_MAILBOX_MESSAGES {
                let to_remove = mailbox.messages.len() - MAX_MAILBOX_MESSAGES + 1;
                mailbox.messages.drain(0..to_remove);
            }

            mailbox.add_message(msg.clone());
        }

        // Notify real-time subscribers
        {
            let subscribers = self.subscribers.read();
            if let Some(subs) = subscribers.get(&to_session) {
                for tx in subs {
                    let _ = tx.send(msg.clone());
                }
            }
        }

        debug!(
            from = %msg.from_session,
            to = %msg.to_session,
            msg_type = %msg.message_type,
            "session message sent"
        );

        Ok(())
    }

    /// Send a message and wait for a reply (blocking with timeout)
    pub async fn send_and_wait(
        &self,
        msg: SessionMessage,
        timeout_secs: u64,
    ) -> SessionResult<SessionMessage> {
        let reply_to = msg.id.clone();
        let from_session = msg.from_session.clone();
        let to_session = msg.to_session.clone();

        // Send the message
        self.send(msg)?;

        // Wait for reply
        let deadline = tokio::time::Instant::now() + tokio::time::Duration::from_secs(timeout_secs);

        loop {
            // Check for reply
            let mailboxes = self.mailboxes.read();
            if let Some(mailbox) = mailboxes.get(&from_session) {
                for msg in mailbox.messages.iter().rev() {
                    if msg.reply_to.as_ref() == Some(&reply_to) && msg.from_session == to_session {
                        return Ok(msg.clone());
                    }
                }
            }
            drop(mailboxes);

            // Check timeout
            if tokio::time::Instant::now() >= deadline {
                return Err(SessionError::Timeout(to_session));
            }

            // Wait a bit before checking again
            tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        }
    }

    /// Get mailbox for a session (creates if not exists)
    pub fn get_mailbox(&self, session_key: &str) -> SessionMailbox {
        let mut mailboxes = self.mailboxes.write();
        mailboxes
            .entry(session_key.to_string())
            .or_insert_with(|| SessionMailbox::new(session_key))
            .clone()
    }

    /// Get or create mailbox for a session
    pub fn get_or_create_mailbox(&self, session_key: &str) -> SessionMailbox {
        self.get_mailbox(session_key)
    }

    /// Check if a mailbox exists
    pub fn has_mailbox(&self, session_key: &str) -> bool {
        let mailboxes = self.mailboxes.read();
        mailboxes.contains_key(session_key)
    }

    /// Clear a session's mailbox
    pub fn clear_mailbox(&self, session_key: &str) -> SessionResult<()> {
        let mut mailboxes = self.mailboxes.write();
        if let Some(mailbox) = mailboxes.get_mut(session_key) {
            mailbox.clear();
            Ok(())
        } else {
            Err(SessionError::NotFound(session_key.to_string()))
        }
    }

    /// Delete a session's mailbox
    pub fn delete_mailbox(&self, session_key: &str) -> bool {
        let mut mailboxes = self.mailboxes.write();
        mailboxes.remove(session_key).is_some()
    }

    // =======================================================================
    // Subscription Operations
    // =======================================================================

    /// Subscribe to messages for a session
    pub fn subscribe(&self, session_key: &str, tx: mpsc::UnboundedSender<SessionMessage>) {
        let mut subscribers = self.subscribers.write();
        subscribers
            .entry(session_key.to_string())
            .or_default()
            .push(tx);
    }

    /// Unsubscribe all senders for a session (typically called on disconnect)
    pub fn unsubscribe_session(&self, session_key: &str) {
        let mut subscribers = self.subscribers.write();
        subscribers.remove(session_key);
    }

    /// Create a subscription channel for a session
    pub fn create_subscription(
        &self,
        session_key: &str,
    ) -> mpsc::UnboundedReceiver<SessionMessage> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.subscribe(session_key, tx);
        rx
    }

    // =======================================================================
    // Session Listing and Info
    // =======================================================================

    /// List active sessions with metadata
    pub fn list_sessions(&self) -> SessionResult<Vec<SessionInfo>> {
        let mailboxes = self.mailboxes.read();
        let subagent_info = self.subagent_info.read();

        let mut sessions: Vec<SessionInfo> = mailboxes
            .iter()
            .map(|(key, mailbox)| {
                let is_subagent = subagent_info.contains_key(key);
                let (parent, task) = subagent_info.get(key).map_or((None, None), |info| {
                    (Some(info.parent_session.clone()), Some(info.task.clone()))
                });

                SessionInfo {
                    key: key.clone(),
                    agent_id: None, // Could be populated from session_store
                    created_at: mailbox.created_at,
                    last_active: mailbox.last_activity_at,
                    message_count: mailbox.messages.len(),
                    is_subagent,
                    parent_session: parent,
                    task,
                    status: SessionCommsStatus::Active,
                }
            })
            .collect();

        // Sort by last activity descending
        sessions.sort_by(|a, b| b.last_active.cmp(&a.last_active));

        Ok(sessions)
    }

    /// Get session info for a specific session
    pub fn get_session_info(&self, session_key: &str) -> SessionResult<SessionInfo> {
        let mailboxes = self.mailboxes.read();
        let subagent_info = self.subagent_info.read();

        if let Some(mailbox) = mailboxes.get(session_key) {
            let is_subagent = subagent_info.contains_key(session_key);
            let (parent, task) = subagent_info.get(session_key).map_or((None, None), |info| {
                (Some(info.parent_session.clone()), Some(info.task.clone()))
            });

            Ok(SessionInfo {
                key: session_key.to_string(),
                agent_id: None,
                created_at: mailbox.created_at,
                last_active: mailbox.last_activity_at,
                message_count: mailbox.messages.len(),
                is_subagent,
                parent_session: parent,
                task,
                status: SessionCommsStatus::Active,
            })
        } else {
            Err(SessionError::NotFound(session_key.to_string()))
        }
    }

    /// Get unread message count for a session
    pub fn get_unread_count(&self, session_key: &str) -> usize {
        let mailboxes = self.mailboxes.read();
        mailboxes
            .get(session_key)
            .map(|m| m.unread_count)
            .unwrap_or(0)
    }

    /// Mark messages as read for a session
    pub fn mark_read(&self, session_key: &str) -> SessionResult<()> {
        let mut mailboxes = self.mailboxes.write();
        if let Some(mailbox) = mailboxes.get_mut(session_key) {
            mailbox.mark_read();
            Ok(())
        } else {
            Err(SessionError::NotFound(session_key.to_string()))
        }
    }

    // =======================================================================
    // History/Transcript Access
    // =======================================================================

    /// Get session history from the session store
    pub fn get_history(&self, session_key: &str, limit: usize) -> SessionResult<Vec<ChatMessage>> {
        // Try to get session from store
        match self.session_store.get_session_by_key(session_key) {
            Ok(session) => {
                let history = self
                    .session_store
                    .get_history(&session.id, Some(limit), None)
                    .map_err(|e| SessionError::Communication(e.to_string()))?;
                Ok(history)
            }
            Err(_) => {
                // Session might not exist in store yet - that's ok
                Ok(Vec::new())
            }
        }
    }

    /// Get communication history (inter-session messages) for a session
    pub fn get_communication_history(
        &self,
        session_key: &str,
        limit: Option<usize>,
    ) -> SessionResult<Vec<SessionMessage>> {
        let mailboxes = self.mailboxes.read();
        if let Some(mailbox) = mailboxes.get(session_key) {
            let messages: Vec<SessionMessage> = match limit {
                Some(lim) => mailbox
                    .messages
                    .iter()
                    .rev()
                    .take(lim)
                    .rev()
                    .cloned()
                    .collect(),
                None => mailbox.messages.clone(),
            };
            Ok(messages)
        } else {
            Err(SessionError::NotFound(session_key.to_string()))
        }
    }

    // =======================================================================
    // Sub-agent Operations
    // =======================================================================

    /// Spawn a sub-agent session
    pub fn spawn_subagent(
        &self,
        parent_key: &str,
        task: String,
        subagent_session_key: Option<String>,
    ) -> SessionResult<String> {
        // Validate parent exists
        let parent_exists = {
            let mailboxes = self.mailboxes.read();
            mailboxes.contains_key(parent_key)
        };

        if !parent_exists {
            // Parent doesn't have a mailbox yet - create one
            let mut mailboxes = self.mailboxes.write();
            mailboxes.insert(parent_key.to_string(), SessionMailbox::new(parent_key));
        }

        // Generate sub-agent session key if not provided
        let subagent_key = subagent_session_key
            .unwrap_or_else(|| format!("{}:subagent:{}", parent_key, uuid::Uuid::new_v4()));

        // Create sub-agent mailbox
        {
            let mut mailboxes = self.mailboxes.write();
            mailboxes.insert(subagent_key.clone(), SessionMailbox::new(&subagent_key));
        }

        // Record sub-agent info
        {
            let mut subagent_info = self.subagent_info.write();
            subagent_info.insert(
                subagent_key.clone(),
                SubagentInfo {
                    parent_session: parent_key.to_string(),
                    task: task.clone(),
                    spawned_at: now_millis(),
                },
            );
        }

        // Send announcement to parent
        let announce = SessionMessage::announce(
            &subagent_key,
            parent_key,
            serde_json::json!({
                "event": "spawned",
                "task": task,
                "session_key": &subagent_key
            })
            .to_string(),
        );
        let _ = self.send(announce);

        debug!(
            parent = %parent_key,
            subagent = %subagent_key,
            task = %task,
            "sub-agent spawned"
        );

        Ok(subagent_key)
    }

    /// Get parent session for a sub-agent
    pub fn get_parent_session(&self, subagent_key: &str) -> Option<String> {
        let subagent_info = self.subagent_info.read();
        subagent_info
            .get(subagent_key)
            .map(|info| info.parent_session.clone())
    }

    /// Check if a session is a sub-agent
    pub fn is_subagent(&self, session_key: &str) -> bool {
        let subagent_info = self.subagent_info.read();
        subagent_info.contains_key(session_key)
    }

    /// Get sub-agents for a parent session
    pub fn get_subagents(&self, parent_key: &str) -> Vec<String> {
        let subagent_info = self.subagent_info.read();
        subagent_info
            .iter()
            .filter(|(_, info)| info.parent_session == parent_key)
            .map(|(key, _)| key.clone())
            .collect()
    }

    /// Terminate a sub-agent session
    pub fn terminate_subagent(&self, subagent_key: &str) -> SessionResult<()> {
        // Check if this is actually a sub-agent
        let parent = {
            let subagent_info = self.subagent_info.read();
            subagent_info
                .get(subagent_key)
                .map(|info| info.parent_session.clone())
        };

        if let Some(parent_key) = parent {
            // Notify parent of termination
            let complete = SessionMessage::complete(
                subagent_key,
                &parent_key,
                serde_json::json!({"event": "terminated"}).to_string(),
            );
            let _ = self.send(complete);

            // Clean up
            self.delete_mailbox(subagent_key);

            let mut subagent_info = self.subagent_info.write();
            subagent_info.remove(subagent_key);

            debug!(
                subagent = %subagent_key,
                parent = %parent_key,
                "sub-agent terminated"
            );

            Ok(())
        } else {
            Err(SessionError::InvalidMessage(
                "Session is not a sub-agent".to_string(),
            ))
        }
    }

    /// Report sub-agent completion to parent
    pub fn report_completion(&self, subagent_key: &str, result: String) -> SessionResult<()> {
        let parent = self.get_parent_session(subagent_key).ok_or_else(|| {
            SessionError::InvalidMessage("Session is not a sub-agent".to_string())
        })?;

        let complete = SessionMessage::complete(subagent_key, &parent, result);
        self.send(complete)
    }

    /// Report sub-agent status update to parent
    pub fn report_status(
        &self,
        subagent_key: &str,
        status: String,
        progress: Option<u8>,
    ) -> SessionResult<()> {
        let parent = self.get_parent_session(subagent_key).ok_or_else(|| {
            SessionError::InvalidMessage("Session is not a sub-agent".to_string())
        })?;

        let status_msg = SessionMessage::status(subagent_key, &parent, status, progress);
        self.send(status_msg)
    }

    // =======================================================================
    // Cleanup Operations
    // =======================================================================

    /// Clean up old sessions (inactive for specified duration)
    pub fn cleanup_inactive(&self, inactive_millis: u64) -> usize {
        let now = now_millis();
        let cutoff = now.saturating_sub(inactive_millis);

        let to_remove: Vec<String> = {
            let mailboxes = self.mailboxes.read();
            mailboxes
                .iter()
                .filter(|(_, mailbox)| mailbox.last_activity_at < cutoff)
                .filter(|(key, _)| !self.is_subagent(key)) // Don't auto-cleanup subagents
                .map(|(key, _)| key.clone())
                .collect()
        };

        let count = to_remove.len();
        for key in to_remove {
            self.delete_mailbox(&key);

            let mut subagent_info = self.subagent_info.write();
            subagent_info.remove(&key);
        }

        if count > 0 {
            debug!(removed = count, "cleaned up inactive session mailboxes");
        }

        count
    }

    /// Get statistics about the registry
    pub fn stats(&self) -> RegistryStats {
        let mailboxes = self.mailboxes.read();
        let subagent_info = self.subagent_info.read();

        let total_messages: usize = mailboxes.values().map(|m| m.messages.len()).sum();
        let subagent_count = subagent_info.len();

        RegistryStats {
            session_count: mailboxes.len(),
            subagent_count,
            total_messages,
            subscriber_count: self.subscribers.read().len(),
        }
    }
}

/// Statistics about the session registry
#[derive(Debug, Clone)]
pub struct RegistryStats {
    /// Total number of sessions
    pub session_count: usize,
    /// Number of sub-agents
    pub subagent_count: usize,
    /// Total messages across all mailboxes
    pub total_messages: usize,
    /// Number of active subscriptions
    pub subscriber_count: usize,
}

/// Create a new session registry
pub fn create_registry(session_store: Arc<SessionStore>) -> Arc<SessionRegistry> {
    Arc::new(SessionRegistry::new(session_store))
}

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
    use tempfile::TempDir;

    fn create_test_registry() -> (SessionRegistry, TempDir) {
        let temp_dir = TempDir::new().unwrap();
        let store = Arc::new(SessionStore::with_base_path(temp_dir.path().to_path_buf()));
        (SessionRegistry::new(store), temp_dir)
    }

    #[test]
    fn test_send_and_receive() {
        let (registry, _tmp) = create_test_registry();

        let msg = SessionMessage::text("session-a", "session-b", "Hello!");
        registry.send(msg.clone()).unwrap();

        let mailbox = registry.get_mailbox("session-b");
        assert_eq!(mailbox.messages.len(), 1);
        assert_eq!(mailbox.messages[0].content, "Hello!");
    }

    #[test]
    fn test_subscribe() {
        let (registry, _tmp) = create_test_registry();

        let rx = registry.create_subscription("session-b");
        drop(rx); // Just testing creation

        let msg = SessionMessage::text("session-a", "session-b", "Test");
        registry.send(msg).unwrap();

        // Mailbox should still have the message
        let mailbox = registry.get_mailbox("session-b");
        assert_eq!(mailbox.messages.len(), 1);
    }

    #[test]
    fn test_spawn_subagent() {
        let (registry, _tmp) = create_test_registry();

        // Create parent mailbox
        registry.get_or_create_mailbox("parent-session");

        let subagent_key = registry
            .spawn_subagent("parent-session", "Research task".to_string(), None)
            .unwrap();

        assert!(subagent_key.contains("parent-session"));
        assert!(registry.is_subagent(&subagent_key));
        assert_eq!(
            registry.get_parent_session(&subagent_key),
            Some("parent-session".to_string())
        );

        // Parent should have announcement
        let parent_mailbox = registry.get_mailbox("parent-session");
        assert_eq!(parent_mailbox.messages.len(), 1);
    }

    #[test]
    fn test_get_subagents() {
        let (registry, _tmp) = create_test_registry();

        registry.get_or_create_mailbox("parent");
        registry
            .spawn_subagent("parent", "Task 1".to_string(), None)
            .unwrap();
        registry
            .spawn_subagent("parent", "Task 2".to_string(), None)
            .unwrap();

        let subagents = registry.get_subagents("parent");
        assert_eq!(subagents.len(), 2);
    }

    #[test]
    fn test_report_completion() {
        let (registry, _tmp) = create_test_registry();

        registry.get_or_create_mailbox("parent");
        let subagent = registry
            .spawn_subagent("parent", "Task".to_string(), None)
            .unwrap();

        registry
            .report_completion(&subagent, "Done!".to_string())
            .unwrap();

        let parent_mailbox = registry.get_mailbox("parent");
        assert_eq!(parent_mailbox.messages.len(), 2); // announce + complete
    }

    #[test]
    fn test_list_sessions() {
        let (registry, _tmp) = create_test_registry();

        registry.get_or_create_mailbox("session-a");
        registry.get_or_create_mailbox("session-b");

        let sessions = registry.list_sessions().unwrap();
        assert_eq!(sessions.len(), 2);
    }

    #[test]
    fn test_cleanup_inactive() {
        let (registry, _tmp) = create_test_registry();

        registry.get_or_create_mailbox("active");

        // Create an old session by manipulating the mailbox
        {
            let mut mailboxes = registry.mailboxes.write();
            let mut old_mailbox = SessionMailbox::new("old");
            old_mailbox.last_activity_at = 0; // Very old
            mailboxes.insert("old".to_string(), old_mailbox);
        }

        let removed = registry.cleanup_inactive(1000); // 1 second threshold
        assert_eq!(removed, 1);

        let remaining = registry.list_sessions().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].key, "active");
    }

    #[test]
    fn test_stats() {
        let (registry, _tmp) = create_test_registry();

        registry.get_or_create_mailbox("a");
        registry.get_or_create_mailbox("b");

        let msg = SessionMessage::text("a", "b", "Hello");
        registry.send(msg).unwrap();

        let stats = registry.stats();
        assert_eq!(stats.session_count, 2);
        assert_eq!(stats.total_messages, 1);
    }
}
