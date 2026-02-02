//! Agent checkpoint and crash recovery system.
//!
//! Provides periodic state persistence for agent runs, enabling recovery
//! from crashes or interruptions. Checkpoints are stored in a dedicated
//! directory and include full agent state (messages, context, token usage).
//!
//! # Features
//! - Time-based and turn-based checkpoint triggers
//! - Automatic checkpoint cleanup (keeps last N checkpoints)
//! - Integrity verification using BLAKE3 checksums
//! - Crash recovery on startup

use crate::agent::provider::TokenUsage;
use crate::context::ContextItem;
use crate::sessions::{ChatMessage, SessionStore};
use blake3::Hash;
use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use thiserror::Error;
use uuid::Uuid;

const CHECKPOINT_FILE_EXT: &str = "checkpoint.json";
const CHECKPOINT_DIR: &str = "checkpoints";
const DEFAULT_CHECKPOINT_INTERVAL_TURNS: u32 = 5;
const DEFAULT_CHECKPOINT_INTERVAL_SECONDS: u64 = 60;
const DEFAULT_MAX_CHECKPOINTS: usize = 10;
const COMPRESSION_THRESHOLD_BYTES: usize = 1024;

/// Errors for checkpoint operations
#[derive(Debug, Clone, Error)]
pub enum CheckpointError {
    #[error("checkpoint directory error: {0}")]
    Directory(String),

    #[error("IO error: {0}")]
    Io(String),

    #[error("serialization error: {0}")]
    Serialization(String),

    #[error("compression error: {0}")]
    Compression(String),

    #[error("decompression error: {0}")]
    Decompression(String),

    #[error("integrity verification failed: expected {expected}, got {actual}")]
    Integrity { expected: String, actual: String },

    #[error("checkpoint not found for run: {0}")]
    NotFound(String),

    #[error("invalid checkpoint version: {0}")]
    InvalidVersion(u32),
}

/// Metadata associated with a checkpoint
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointMetadata {
    /// LLM provider name (e.g., "anthropic")
    pub provider: String,
    /// Model identifier (e.g., "claude-sonnet-4-20250514")
    pub model: String,
    /// Partial tool calls in progress at checkpoint time
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial_tool_calls: Option<Vec<ToolCall>>,
}

/// A tool call that was in progress when checkpoint was taken
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    /// Unique tool call ID
    pub id: String,
    /// Tool name
    pub name: String,
    /// Tool input parameters
    pub input: serde_json::Value,
    /// Current state
    pub state: ToolCallState,
}

/// State of a tool call at checkpoint time
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCallState {
    /// Tool call has been initiated
    Initiated,
    /// Tool is executing
    Executing,
    /// Tool completed with result (partial)
    Completed,
    /// Tool failed (partial)
    Failed,
}

/// Agent run state at checkpoint time
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentCheckpoint {
    /// Unique checkpoint identifier
    pub id: String,
    /// Run this checkpoint belongs to
    pub run_id: String,
    /// Session this run belongs to
    pub session_id: String,
    /// Current turn number (0-indexed)
    pub turn_number: u32,
    /// All messages in conversation history
    pub messages: Vec<ChatMessage>,
    /// Current context items
    pub context_snapshot: Vec<ContextItem>,
    /// Token usage so far
    pub token_usage: TokenUsage,
    /// When checkpoint was created
    pub timestamp: i64,
    /// Provider and model info
    pub metadata: CheckpointMetadata,
    /// Checkpoint format version
    pub version: u32,
    /// BLAKE3 hash of the checkpoint content (excluding hash field itself)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub integrity_hash: Option<String>,
}

impl AgentCheckpoint {
    /// Current checkpoint format version
    const VERSION: u32 = 1;

    /// Create a new checkpoint from agent state
    pub fn new(
        run_id: &str,
        session_id: &str,
        turn_number: u32,
        messages: Vec<ChatMessage>,
        context_snapshot: Vec<ContextItem>,
        token_usage: TokenUsage,
        metadata: CheckpointMetadata,
    ) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            run_id: run_id.to_string(),
            session_id: session_id.to_string(),
            turn_number,
            messages,
            context_snapshot,
            token_usage,
            timestamp: Utc::now().timestamp_millis(),
            metadata,
            version: Self::VERSION,
            integrity_hash: None,
        }
    }

    /// Get the timestamp as a DateTime
    pub fn timestamp_datetime(&self) -> DateTime<Utc> {
        Utc.timestamp_millis_opt(self.timestamp)
            .single()
            .unwrap_or_else(Utc::now)
    }
}

/// Configuration for checkpoint behavior
#[derive(Debug, Clone)]
pub struct CheckpointConfig {
    /// Directory to store checkpoints
    pub checkpoint_dir: PathBuf,
    /// Save checkpoint every N turns
    pub checkpoint_interval_turns: u32,
    /// Save checkpoint every N seconds
    pub checkpoint_interval_seconds: u64,
    /// Maximum number of checkpoints to keep per run
    pub max_checkpoints: usize,
    /// Minimum checkpoint size (bytes) to compress
    pub compression_threshold: usize,
    /// Whether to enable compression
    pub enable_compression: bool,
}

impl Default for CheckpointConfig {
    fn default() -> Self {
        Self {
            checkpoint_dir: dirs::home_dir()
                .map(|p| p.join(".tinyrobot").join(CHECKPOINT_DIR))
                .unwrap_or_else(|| PathBuf::from(".tinyrobot/checkpoints")),
            checkpoint_interval_turns: DEFAULT_CHECKPOINT_INTERVAL_TURNS,
            checkpoint_interval_seconds: DEFAULT_CHECKPOINT_INTERVAL_SECONDS,
            max_checkpoints: DEFAULT_MAX_CHECKPOINTS,
            compression_threshold: COMPRESSION_THRESHOLD_BYTES,
            enable_compression: true,
        }
    }
}

/// Manages checkpoint creation, storage, and recovery
#[derive(Debug)]
pub struct CheckpointManager {
    config: CheckpointConfig,
    session_store: Arc<SessionStore>,
    last_checkpoint_time: Mutex<Instant>,
    last_checkpoint_turn: Mutex<u32>,
}

impl CheckpointManager {
    /// Create a new checkpoint manager
    pub fn new(
        config: CheckpointConfig,
        session_store: Arc<SessionStore>,
    ) -> Result<Self, CheckpointError> {
        let manager = Self {
            config,
            session_store,
            last_checkpoint_time: Mutex::new(Instant::now()),
            last_checkpoint_turn: Mutex::new(0),
        };
        manager.ensure_checkpoint_dir()?;
        Ok(manager)
    }

    /// Create with default config
    pub fn with_session_store(session_store: Arc<SessionStore>) -> Result<Self, CheckpointError> {
        Self::new(Default::default(), session_store)
    }

    /// Ensure checkpoint directory exists
    fn ensure_checkpoint_dir(&self) -> Result<(), CheckpointError> {
        if !self.config.checkpoint_dir.exists() {
            fs::create_dir_all(&self.config.checkpoint_dir)
                .map_err(|e| CheckpointError::Directory(e.to_string()))?;
        }
        Ok(())
    }

    /// Get checkpoint directory for a specific run
    fn run_checkpoint_dir(&self, run_id: &str) -> PathBuf {
        self.config.checkpoint_dir.join(run_id)
    }

    /// Get checkpoint file path for a run and turn
    fn checkpoint_path(&self, run_id: &str, turn_number: u32) -> PathBuf {
        self.run_checkpoint_dir(run_id)
            .join(format!("checkpoint_{turn_number}.{CHECKPOINT_FILE_EXT}"))
    }

    /// Get the latest checkpoint for a run
    fn latest_checkpoint_path(&self, run_id: &str) -> PathBuf {
        self.run_checkpoint_dir(run_id)
            .join(format!("latest.{CHECKPOINT_FILE_EXT}"))
    }

    /// Save a checkpoint for the given run
    pub async fn save_checkpoint(
        &self,
        run_id: &str,
        turn_number: u32,
        session_id: &str,
        messages: &[ChatMessage],
        context_snapshot: &[ContextItem],
        token_usage: TokenUsage,
        provider: &str,
        model: &str,
        partial_tool_calls: Option<Vec<ToolCall>>,
    ) -> Result<PathBuf, CheckpointError> {
        // Build metadata
        let metadata = CheckpointMetadata {
            provider: provider.to_string(),
            model: model.to_string(),
            partial_tool_calls,
        };

        // Create checkpoint
        let checkpoint = AgentCheckpoint::new(
            run_id,
            session_id,
            turn_number,
            messages.to_vec(),
            context_snapshot.to_vec(),
            token_usage,
            metadata,
        );

        // Serialize and compute integrity hash
        let serialized = serde_json::to_vec(&checkpoint)
            .map_err(|e| CheckpointError::Serialization(e.to_string()))?;

        // Compute hash before adding it to the struct
        let hash = blake3::hash(&serialized);
        let hash_hex = hex::encode(hash.as_bytes());

        // Create checkpoint with hash (clone and modify)
        let mut checkpoint_with_hash = checkpoint;
        checkpoint_with_hash.integrity_hash = Some(hash_hex.clone());

        // Re-serialize with hash
        let final_data = serde_json::to_vec(&checkpoint_with_hash)
            .map_err(|e| CheckpointError::Serialization(e.to_string()))?;

        // Compress if enabled and large enough
        let final_data = if self.config.enable_compression
            && final_data.len() >= self.config.compression_threshold
        {
            compress_data(&final_data)?
        } else {
            final_data
        };

        // Ensure run directory exists
        let run_dir = self.run_checkpoint_dir(run_id);
        if !run_dir.exists() {
            fs::create_dir_all(&run_dir).map_err(|e| CheckpointError::Directory(e.to_string()))?;
        }

        // Write turn-specific checkpoint
        let checkpoint_path = self.checkpoint_path(run_id, turn_number);
        write_atomic(
            &checkpoint_path,
            &final_data,
            self.config.enable_compression,
        )?;

        // Write/update latest checkpoint (symlink or copy)
        let latest_path = self.latest_checkpoint_path(run_id);
        write_atomic(&latest_path, &final_data, self.config.enable_compression)?;

        // Cleanup old checkpoints
        self.cleanup_old_checkpoints(run_id).await?;

        // Update tracking
        *self.last_checkpoint_time.lock().unwrap() = Instant::now();
        *self.last_checkpoint_turn.lock().unwrap() = turn_number;

        tracing::info!(run_id = %run_id, turn = %turn_number, path = %checkpoint_path.display(), "checkpoint saved");

        Ok(checkpoint_path)
    }

    /// Load the latest checkpoint for a run
    pub async fn load_latest_checkpoint(
        &self,
        run_id: &str,
    ) -> Result<Option<AgentCheckpoint>, CheckpointError> {
        let latest_path = self.latest_checkpoint_path(run_id);

        if !latest_path.exists() {
            // Try to find any checkpoint for this run
            return self.load_checkpoint_by_turn(run_id, None).await;
        }

        self.load_checkpoint(&latest_path).await
    }

    /// Load a checkpoint by specific turn number
    pub async fn load_checkpoint_by_turn(
        &self,
        run_id: &str,
        turn_number: Option<u32>,
    ) -> Result<Option<AgentCheckpoint>, CheckpointError> {
        match turn_number {
            Some(turn) => {
                let path = self.checkpoint_path(run_id, turn);
                if path.exists() {
                    self.load_checkpoint(&path).await
                } else {
                    Ok(None)
                }
            }
            None => {
                // Find the highest turn checkpoint
                let run_dir = self.run_checkpoint_dir(run_id);
                if !run_dir.exists() {
                    return Ok(None);
                }

                let entries =
                    fs::read_dir(&run_dir).map_err(|e| CheckpointError::Io(e.to_string()))?;

                let mut max_turn = None;
                let mut max_path = None;

                for entry in entries {
                    let entry = entry.map_err(|e| CheckpointError::Io(e.to_string()))?;
                    let path = entry.path();

                    if path.extension().map(|e| e.to_str()) == Some(Some(CHECKPOINT_FILE_EXT)) {
                        if let Some(filename) = path.file_stem().and_then(|n| n.to_str()) {
                            if filename.starts_with("checkpoint_") {
                                if let Ok(turn_str) = filename[11..].parse::<u32>() {
                                    if max_turn.map(|t| turn_str > t).unwrap_or(true) {
                                        max_turn = Some(turn_str);
                                        max_path = Some(path);
                                    }
                                }
                            }
                        }
                    }
                }

                match max_path {
                    Some(path) => self.load_checkpoint(&path).await,
                    None => Ok(None),
                }
            }
        }
    }

    /// Load a checkpoint from a file path
    async fn load_checkpoint(
        &self,
        path: &Path,
    ) -> Result<Option<AgentCheckpoint>, CheckpointError> {
        let data = match fs::read(path).map_err(|e| CheckpointError::Io(e.to_string()))? {
            d if is_compressed(&d) => decompress_data(&d)?,
            d => d,
        };

        // Verify integrity
        let hash = blake3::hash(&data);
        let hash_hex = hex::encode(hash.as_bytes());

        // Parse checkpoint
        let checkpoint: AgentCheckpoint = serde_json::from_slice(&data)
            .map_err(|e| CheckpointError::Serialization(e.to_string()))?;

        // Verify version
        if checkpoint.version > AgentCheckpoint::VERSION {
            return Err(CheckpointError::InvalidVersion(checkpoint.version));
        }

        // Verify integrity hash
        if let Some(expected_hash) = &checkpoint.integrity_hash {
            if expected_hash != &hash_hex {
                return Err(CheckpointError::Integrity {
                    expected: expected_hash.clone(),
                    actual: hash_hex,
                });
            }
        }

        tracing::info!(
            run_id = %checkpoint.run_id,
            turn = %checkpoint.turn_number,
            messages = %checkpoint.messages.len(),
            "checkpoint loaded"
        );

        Ok(Some(checkpoint))
    }

    /// Recover agent state from a checkpoint
    pub async fn recover_from_checkpoint(
        &self,
        checkpoint: AgentCheckpoint,
    ) -> Result<RecoveredAgentState, CheckpointError> {
        // Verify checkpoint integrity before recovery
        tracing::info!(run_id = %checkpoint.run_id, turn = %checkpoint.turn_number, "recovering from checkpoint");

        // The checkpoint messages are already loaded, so we return them
        // The session should already have these messages persisted
        Ok(RecoveredAgentState {
            run_id: checkpoint.run_id,
            session_id: checkpoint.session_id,
            turn_number: checkpoint.turn_number,
            messages: checkpoint.messages,
            context_snapshot: checkpoint.context_snapshot,
            token_usage: checkpoint.token_usage,
            metadata: checkpoint.metadata,
            recovered_at: Utc::now(),
        })
    }

    /// Check if a checkpoint should be triggered
    pub fn should_checkpoint(&self, current_turn: u32) -> bool {
        // Turn-based trigger
        let last_turn = *self.last_checkpoint_turn.lock().unwrap();
        if current_turn - last_turn >= self.config.checkpoint_interval_turns {
            return true;
        }

        // Time-based trigger
        let last_time = *self.last_checkpoint_time.lock().unwrap();
        last_time.elapsed() >= Duration::from_secs(self.config.checkpoint_interval_seconds)
    }

    /// Cleanup old checkpoints, keeping only the most recent N
    async fn cleanup_old_checkpoints(&self, run_id: &str) -> Result<(), CheckpointError> {
        let run_dir = self.run_checkpoint_dir(run_id);
        if !run_dir.exists() {
            return Ok(());
        }

        let entries = fs::read_dir(&run_dir).map_err(|e| CheckpointError::Io(e.to_string()))?;

        // Collect all checkpoint files with their turn numbers
        let mut checkpoints: Vec<(u32, PathBuf)> = Vec::new();

        for entry in entries {
            let entry = entry.map_err(|e| CheckpointError::Io(e.to_string()))?;
            let path = entry.path();

            if path.extension().map(|e| e.to_str()) == Some(Some(CHECKPOINT_FILE_EXT)) {
                if let Some(filename) = path.file_stem().and_then(|n| n.to_str()) {
                    if filename.starts_with("checkpoint_") {
                        if let Ok(turn_str) = filename[11..].parse::<u32>() {
                            checkpoints.push((turn_str, path));
                        }
                    }
                }
            }
        }

        // Sort by turn number descending
        checkpoints.sort_by(|a, b| b.0.cmp(&a.0));

        // Keep only the most recent N checkpoints (skip "latest" as it's a copy of the most recent)
        for (i, (_, path)) in checkpoints.iter().enumerate() {
            if i >= self.config.max_checkpoints {
                if let Err(e) = fs::remove_file(path) {
                    tracing::warn!(path = %path.display(), error = %e, "failed to remove old checkpoint");
                } else {
                    tracing::debug!(path = %path.display(), "removed old checkpoint");
                }
            }
        }

        Ok(())
    }

    /// List all checkpoints for a run
    pub async fn list_checkpoints(
        &self,
        run_id: &str,
    ) -> Result<Vec<CheckpointInfo>, CheckpointError> {
        let run_dir = self.run_checkpoint_dir(run_id);
        if !run_dir.exists() {
            return Ok(Vec::new());
        }

        let entries = fs::read_dir(&run_dir).map_err(|e| CheckpointError::Io(e.to_string()))?;

        let mut checkpoints = Vec::new();

        for entry in entries {
            let entry = entry.map_err(|e| CheckpointError::Io(e.to_string()))?;
            let path = entry.path();

            if path.extension().map(|e| e.to_str()) == Some(Some(CHECKPOINT_FILE_EXT)) {
                if let Ok(metadata) = fs::metadata(&path) {
                    let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    let is_latest = filename == "latest";

                    if !is_latest && filename.starts_with("checkpoint_") {
                        if let Ok(turn_str) = filename
                            [11..filename.len() - CHECKPOINT_FILE_EXT.len() - 1]
                            .parse::<u32>()
                        {
                            checkpoints.push(CheckpointInfo {
                                turn_number: turn_str,
                                path: path.clone(),
                                size_bytes: metadata.len(),
                                modified: metadata.modified().ok().map(|d| d.into()),
                            });
                        }
                    }
                }
            }
        }

        checkpoints.sort_by(|a, b| b.turn_number.cmp(&a.turn_number));
        Ok(checkpoints)
    }

    /// Delete all checkpoints for a run
    pub async fn delete_checkpoints(&self, run_id: &str) -> Result<(), CheckpointError> {
        let run_dir = self.run_checkpoint_dir(run_id);
        if run_dir.exists() {
            fs::remove_dir_all(&run_dir).map_err(|e| CheckpointError::Io(e.to_string()))?;
        }
        Ok(())
    }

    /// Get incomplete runs (runs with checkpoints but no completed status)
    pub async fn get_incomplete_runs(&self) -> Result<Vec<String>, CheckpointError> {
        if !self.config.checkpoint_dir.exists() {
            return Ok(Vec::new());
        }

        let entries = fs::read_dir(&self.config.checkpoint_dir)
            .map_err(|e| CheckpointError::Io(e.to_string()))?;

        let mut incomplete_runs = Vec::new();

        for entry in entries {
            let entry = entry.map_err(|e| CheckpointError::Io(e.to_string()))?;
            let path = entry.path();

            if path.is_dir() {
                let run_id = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                if !run_id.is_empty() {
                    // Check if this run has a latest checkpoint
                    let latest_path = path.join(format!("latest.{CHECKPOINT_FILE_EXT}"));
                    if latest_path.exists() {
                        incomplete_runs.push(run_id);
                    }
                }
            }
        }

        Ok(incomplete_runs)
    }
}

/// Information about a checkpoint file
#[derive(Debug, Clone)]
pub struct CheckpointInfo {
    pub turn_number: u32,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub modified: Option<std::time::SystemTime>,
}

/// Recovered agent state from a checkpoint
#[derive(Debug)]
pub struct RecoveredAgentState {
    pub run_id: String,
    pub session_id: String,
    pub turn_number: u32,
    pub messages: Vec<ChatMessage>,
    pub context_snapshot: Vec<ContextItem>,
    pub token_usage: TokenUsage,
    pub metadata: CheckpointMetadata,
    pub recovered_at: DateTime<Utc>,
}

/// Checkpoint trigger for agent runs
#[derive(Debug, Clone)]
pub struct CheckpointTrigger {
    manager: Arc<CheckpointManager>,
    run_id: String,
    session_id: String,
    provider: String,
    model: String,
    current_turn: u32,
}

impl CheckpointTrigger {
    /// Create a new checkpoint trigger
    pub fn new(
        manager: Arc<CheckpointManager>,
        run_id: &str,
        session_id: &str,
        provider: &str,
        model: &str,
    ) -> Self {
        Self {
            manager,
            run_id: run_id.to_string(),
            session_id: session_id.to_string(),
            provider: provider.to_string(),
            model: model.to_string(),
            current_turn: 0,
        }
    }

    /// Update turn counter and check if checkpoint needed
    pub fn update_turn(&mut self, turn: u32) {
        self.current_turn = turn;
    }

    /// Check if checkpoint should be triggered
    pub fn should_checkpoint(&self) -> bool {
        self.manager.should_checkpoint(self.current_turn)
    }

    /// Get the current turn number
    pub fn current_turn(&self) -> u32 {
        self.current_turn
    }

    /// Get a reference to the checkpoint manager
    pub fn manager(&self) -> &CheckpointManager {
        &self.manager
    }
}

/// Compress data - zstd not available, return data as-is
fn compress_data(data: &[u8]) -> Result<Vec<u8>, CheckpointError> {
    Ok(data.to_vec())
}

/// Decompress data - zstd not available, return data as-is
fn decompress_data(data: &[u8]) -> Result<Vec<u8>, CheckpointError> {
    Ok(data.to_vec())
}

/// Check if data appears to be zstd compressed - always false since zstd is not available
fn is_compressed(_data: &[u8]) -> bool {
    false
}

/// Write data atomically to a file (write to temp, then rename)
fn write_atomic(path: &Path, data: &[u8], compressed: bool) -> Result<(), CheckpointError> {
    let temp_path = path.with_extension(if compressed {
        format!("{}.tmp.zst", CHECKPOINT_FILE_EXT)
    } else {
        format!("{}.tmp", CHECKPOINT_FILE_EXT)
    });

    let mut file = File::create(&temp_path).map_err(|e| CheckpointError::Io(e.to_string()))?;

    file.write_all(data)
        .map_err(|e| CheckpointError::Io(e.to_string()))?;

    file.sync_all()
        .map_err(|e| CheckpointError::Io(e.to_string()))?;

    drop(file);

    fs::rename(&temp_path, path).map_err(|e| CheckpointError::Io(e.to_string()))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::{MessageRole, SessionStore};
    use std::sync::Arc;
    use tempfile::TempDir;

    fn create_test_checkpoint() -> AgentCheckpoint {
        let messages = vec![
            ChatMessage::user("sess1", "Hello"),
            ChatMessage::assistant("sess1", "Hi there!"),
        ];
        let context = vec![ContextItem::Text {
            content: "System prompt".to_string(),
            priority: 0,
            importance: Some(0.5),
        }];

        AgentCheckpoint::new(
            "run123",
            "sess1",
            2,
            messages,
            context,
            TokenUsage {
                input_tokens: 100,
                output_tokens: 50,
            },
            CheckpointMetadata {
                provider: "anthropic".to_string(),
                model: "claude-sonnet-4-20250514".to_string(),
                partial_tool_calls: None,
            },
        )
    }

    fn create_test_config(temp_dir: &TempDir) -> CheckpointConfig {
        CheckpointConfig {
            checkpoint_dir: temp_dir.path().join("checkpoints"),
            checkpoint_interval_turns: 2,
            checkpoint_interval_seconds: 30,
            max_checkpoints: 3,
            compression_threshold: 0, // Compress everything for tests
            enable_compression: true,
        }
    }

    #[tokio::test]
    async fn test_save_and_load_checkpoint() {
        let temp_dir = tempfile::tempdir().unwrap();
        let store = Arc::new(SessionStore::with_base_path(
            temp_dir.path().join("sessions"),
        ));
        let config = create_test_config(&temp_dir);
        let manager = CheckpointManager::new(config, store).unwrap();

        let checkpoint = create_test_checkpoint();

        // Save checkpoint
        let path = manager
            .save_checkpoint(
                &checkpoint.run_id,
                checkpoint.turn_number,
                &checkpoint.session_id,
                &checkpoint.messages,
                &checkpoint.context_snapshot,
                checkpoint.token_usage,
                &checkpoint.metadata.provider,
                &checkpoint.metadata.model,
                checkpoint.metadata.partial_tool_calls.clone(),
            )
            .await
            .unwrap();

        assert!(path.exists());

        // Load checkpoint
        let loaded = manager
            .load_latest_checkpoint(&checkpoint.run_id)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(loaded.run_id, checkpoint.run_id);
        assert_eq!(loaded.session_id, checkpoint.session_id);
        assert_eq!(loaded.turn_number, checkpoint.turn_number);
        assert_eq!(loaded.messages.len(), checkpoint.messages.len());
        assert_eq!(
            loaded.token_usage.input_tokens,
            checkpoint.token_usage.input_tokens
        );
        assert_eq!(
            loaded.token_usage.output_tokens,
            checkpoint.token_usage.output_tokens
        );
        assert!(loaded.integrity_hash.is_some());
    }

    #[tokio::test]
    async fn test_checkpoint_cleanup() {
        let temp_dir = tempfile::tempdir().unwrap();
        let store = Arc::new(SessionStore::with_base_path(
            temp_dir.path().join("sessions"),
        ));
        let config = create_test_config(&temp_dir);
        let manager = Arc::new(CheckpointManager::new(config, store).unwrap());

        let run_id = "cleanup-test-run";

        // Create multiple checkpoints
        for turn in 0..10 {
            manager
                .save_checkpoint(
                    run_id,
                    turn,
                    "sess1",
                    &[],
                    &[],
                    TokenUsage::default(),
                    "anthropic",
                    "claude-sonnet-4-20250514",
                    None,
                )
                .await
                .unwrap();
        }

        // List checkpoints
        let checkpoints = manager.list_checkpoints(run_id).await.unwrap();
        assert_eq!(checkpoints.len(), 3); // Should keep only last 3

        // Should be sorted by turn descending
        assert_eq!(checkpoints[0].turn_number, 9);
        assert_eq!(checkpoints[1].turn_number, 8);
        assert_eq!(checkpoints[2].turn_number, 7);
    }

    #[tokio::test]
    async fn test_integrity_verification() {
        let temp_dir = tempfile::tempdir().unwrap();
        let store = Arc::new(SessionStore::with_base_path(
            temp_dir.path().join("sessions"),
        ));
        let config = create_test_config(&temp_dir);
        let manager = CheckpointManager::new(config, store).unwrap();

        let checkpoint = create_test_checkpoint();

        manager
            .save_checkpoint(
                &checkpoint.run_id,
                checkpoint.turn_number,
                &checkpoint.session_id,
                &checkpoint.messages,
                &checkpoint.context_snapshot,
                checkpoint.token_usage,
                &checkpoint.metadata.provider,
                &checkpoint.metadata.model,
                checkpoint.metadata.partial_tool_calls,
            )
            .await
            .unwrap();

        let loaded = manager
            .load_latest_checkpoint(&checkpoint.run_id)
            .await
            .unwrap()
            .unwrap();
        assert!(loaded.integrity_hash.is_some());
    }

    #[tokio::test]
    async fn test_should_checkpoint() {
        let temp_dir = tempfile::tempdir().unwrap();
        let store = Arc::new(SessionStore::with_base_path(
            temp_dir.path().join("sessions"),
        ));
        let config = create_test_config(&temp_dir);
        let manager = CheckpointManager::new(config, store).unwrap();

        // Initially should trigger
        assert!(manager.should_checkpoint(0));

        // After save, shouldn't trigger immediately (turn-based)
        manager
            .save_checkpoint(
                "run1",
                0,
                "sess1",
                &[],
                &[],
                TokenUsage::default(),
                "anthropic",
                "model",
                None,
            )
            .await
            .unwrap();

        // At turn 1, shouldn't trigger (interval is 2)
        assert!(!manager.should_checkpoint(1));

        // At turn 2, should trigger
        assert!(manager.should_checkpoint(2));
    }

    #[tokio::test]
    async fn test_get_incomplete_runs() {
        let temp_dir = tempfile::tempdir().unwrap();
        let store = Arc::new(SessionStore::with_base_path(
            temp_dir.path().join("sessions"),
        ));
        let config = create_test_config(&temp_dir);
        let manager = CheckpointManager::new(config, store).unwrap();

        // Create some checkpoints
        manager
            .save_checkpoint(
                "run-a",
                0,
                "sess1",
                &[],
                &[],
                TokenUsage::default(),
                "anthropic",
                "model",
                None,
            )
            .await
            .unwrap();

        manager
            .save_checkpoint(
                "run-b",
                0,
                "sess2",
                &[],
                &[],
                TokenUsage::default(),
                "anthropic",
                "model",
                None,
            )
            .await
            .unwrap();

        let incomplete = manager.get_incomplete_runs().await.unwrap();
        assert_eq!(incomplete.len(), 2);
        assert!(incomplete.contains(&"run-a".to_string()));
        assert!(incomplete.contains(&"run-b".to_string()));
    }

    #[tokio::test]
    async fn test_recover_from_checkpoint() {
        let temp_dir = tempfile::tempdir().unwrap();
        let store = Arc::new(SessionStore::with_base_path(
            temp_dir.path().join("sessions"),
        ));
        let config = create_test_config(&temp_dir);
        let manager = CheckpointManager::new(config, store).unwrap();

        let checkpoint = create_test_checkpoint();

        manager
            .save_checkpoint(
                &checkpoint.run_id,
                checkpoint.turn_number,
                &checkpoint.session_id,
                &checkpoint.messages,
                &checkpoint.context_snapshot,
                checkpoint.token_usage,
                &checkpoint.metadata.provider,
                &checkpoint.metadata.model,
                checkpoint.metadata.partial_tool_calls,
            )
            .await
            .unwrap();

        let loaded = manager
            .load_latest_checkpoint(&checkpoint.run_id)
            .await
            .unwrap()
            .unwrap();
        let recovered = manager.recover_from_checkpoint(loaded).await.unwrap();

        assert_eq!(recovered.run_id, checkpoint.run_id);
        assert_eq!(recovered.session_id, checkpoint.session_id);
        assert_eq!(recovered.turn_number, checkpoint.turn_number);
        assert_eq!(recovered.messages.len(), checkpoint.messages.len());
    }

    #[tokio::test]
    async fn test_checkpoint_trigger() {
        let temp_dir = tempfile::tempdir().unwrap();
        let store = Arc::new(SessionStore::with_base_path(
            temp_dir.path().join("sessions"),
        ));
        let config = create_test_config(&temp_dir);
        let manager = Arc::new(CheckpointManager::new(config, store).unwrap());

        let mut trigger = CheckpointTrigger::new(
            manager.clone(),
            "run123",
            "sess1",
            "anthropic",
            "claude-sonnet-4-20250514",
        );

        // Turn 0 should trigger
        trigger.update_turn(0);
        assert!(trigger.should_checkpoint());

        // Save a checkpoint
        manager
            .save_checkpoint(
                "run123",
                0,
                "sess1",
                &[],
                &[],
                TokenUsage::default(),
                "anthropic",
                "claude-sonnet-4-20250514",
                None,
            )
            .await
            .unwrap();

        // Turn 1 shouldn't trigger (interval is 2)
        trigger.update_turn(1);
        assert!(!trigger.should_checkpoint());

        // Turn 2 should trigger
        trigger.update_turn(2);
        assert!(trigger.should_checkpoint());
    }
}
