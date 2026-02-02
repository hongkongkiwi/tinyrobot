//! Enhanced audit logging for non-interactive sessions with PII redaction.
//!
//! This module provides comprehensive audit logging for agent sessions,
//! including privacy-preserving content hashing, PII detection and redaction,
//! tool execution tracking, and searchable audit queries.
//!
//! # Features
//!
//! - **Privacy-preserving logging**: All inputs/outputs are hashed, not stored
//! - **PII redaction**: Auto-detect and redact email, phone, SSN, credit cards
//! - **Tool execution tracking**: Log all tool calls with full details
//! - **Configurable retention**: Auto-cleanup of old audit entries
//! - **Searchable queries**: Query audit logs by session, user, tool, etc.
//! - **JSON export**: Export for compliance and analysis
//!
//! # Examples
//!
//! ```no_run
//! use tinyrobot::audit::{AuditLog, AuditConfig, SensitiveFilter};
//!
//! // Initialize audit logging
//! let config = AuditConfig::default();
//! let audit_log = AuditLog::new(config).unwrap();
//!
//! // Log an agent turn
//! audit_log.log_turn(&turn_data).await;
//! ```

use parking_lot::Mutex;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use thiserror::Error;
use tokio::sync::mpsc;
use tokio::time::interval;
use tracing::{debug, error, info, warn};
use uuid::Uuid;

pub mod storage;

// Re-export storage types
pub use storage::{AuditStorage, JsonlAuditStorage};

/// Default retention period in days (365 days = 1 year)
const DEFAULT_RETENTION_DAYS: u32 = 365;

/// Default maximum audit file size (50 MB)
const DEFAULT_MAX_FILE_SIZE: u64 = 50 * 1024 * 1024;

/// Default cleanup interval (24 hours)
const DEFAULT_CLEANUP_INTERVAL_HOURS: u64 = 24;

/// Channel size for async log sending
const LOG_CHANNEL_SIZE: usize = 1000;

/// Session identifier type
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SessionId(pub String);

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// User identifier type
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UserId(pub String);

impl std::fmt::Display for UserId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Channel identifier type
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub type_: String,
    pub id: String,
    pub name: Option<String>,
}

/// Token usage tracking
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
}

/// Tool execution record
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolExecutionRecord {
    pub tool_name: String,
    pub input_hash: String,
    pub output_hash: String,
    pub duration_ms: u64,
    pub success: bool,
    pub error_message: Option<String>,
}

/// Audit error information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditError {
    pub error_type: String,
    pub message: String,
    pub recoverable: bool,
}

/// Additional metadata for audit entries
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuditMetadata {
    pub run_id: Option<String>,
    pub model: Option<String>,
    pub turn_number: u32,
    pub client_ip: Option<String>,
    pub user_agent: Option<String>,
    pub custom: HashMap<String, serde_json::Value>,
}

/// Complete audit entry for a single turn
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    /// Timestamp of the entry
    pub timestamp: chrono::DateTime<chrono::Utc>,
    /// Unique session identifier
    pub session_id: SessionId,
    /// User identifier
    pub user_id: Option<UserId>,
    /// Channel information
    pub channel: Option<Channel>,
    /// Hash of the input content (privacy-preserving)
    pub input_hash: String,
    /// Hash of the output content (privacy-preserving)
    pub output_hash: String,
    /// Length of original input (for volume tracking)
    pub input_length: u32,
    /// Length of original output (for volume tracking)
    pub output_length: u32,
    /// Tools executed during this turn
    pub tools_executed: Vec<ToolExecutionRecord>,
    /// Token usage for this turn
    pub token_usage: TokenUsage,
    /// Duration of the turn in milliseconds
    pub duration_ms: u32,
    /// Any errors that occurred
    pub errors: Vec<AuditError>,
    /// Additional metadata
    pub metadata: AuditMetadata,
    /// Sequence number for ordering
    pub sequence: u64,
}

/// Sensitive data filter with PII detection patterns
#[derive(Debug, Clone)]
pub struct SensitiveFilter {
    /// Redaction patterns to apply
    pub patterns: Vec<RedactionPattern>,
    /// Default action when no pattern matches
    pub default_action: RedactionAction,
}

impl Default for SensitiveFilter {
    fn default() -> Self {
        Self::standard()
    }
}

impl SensitiveFilter {
    /// Create a standard filter with common PII patterns
    pub fn standard() -> Self {
        Self {
            patterns: vec![
                RedactionPattern::Email,
                RedactionPattern::Phone,
                RedactionPattern::Ssn,
                RedactionPattern::CreditCard,
                RedactionPattern::ApiKey {
                    pattern: r"(sk-ant-|sk-|key-)[A-Za-z0-9_-]{10,}".to_string(),
                },
            ],
            default_action: RedactionAction::Mask,
        }
    }

    /// Create a strict filter (removes all matched content)
    pub fn strict() -> Self {
        Self {
            patterns: vec![
                RedactionPattern::Email,
                RedactionPattern::Phone,
                RedactionPattern::Ssn,
                RedactionPattern::CreditCard,
                RedactionPattern::ApiKey {
                    pattern: r"(sk-ant-|sk-|key-)[A-Za-z0-9_-]{10,}".to_string(),
                },
            ],
            default_action: RedactionAction::Remove,
        }
    }

    /// Filter content, returning the redacted version and hash
    pub fn filter(&self, content: &str) -> (String, String) {
        let mut redacted = content.to_string();

        for pattern in &self.patterns {
            redacted = pattern.apply(&redacted, &self.default_action);
        }

        let hash = Self::hash_content(content);
        (redacted, hash)
    }

    /// Hash content using SHA-256
    pub fn hash_content(content: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(content.as_bytes());
        format!("sha256:{}", hex::encode(hasher.finalize()))
    }

    /// Check if content contains potential PII (without modifying it)
    pub fn contains_pii(&self, content: &str) -> bool {
        for pattern in &self.patterns {
            if pattern.matches(content) {
                return true;
            }
        }
        false
    }
}

/// Redaction pattern types
#[derive(Debug, Clone)]
pub enum RedactionPattern {
    /// Email addresses
    Email,
    /// Phone numbers
    Phone,
    /// Social Security Numbers
    Ssn,
    /// Credit card numbers
    CreditCard,
    /// API keys with custom pattern
    ApiKey { pattern: String },
    /// Custom regex pattern
    Custom { regex: String, replacement: String },
}

impl RedactionPattern {
    /// Check if content matches this pattern
    pub fn matches(&self, content: &str) -> bool {
        self.regex().is_match(content)
    }

    /// Get the compiled regex for this pattern
    fn regex(&self) -> Regex {
        match self {
            RedactionPattern::Email => {
                Regex::new(r"[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}").unwrap()
            }
            RedactionPattern::Phone => {
                Regex::new(r"(?:\+?1[-.\s]?)?\(?[0-9]{3}\)?[-.\s]?[0-9]{3}[-.\s]?[0-9]{4}").unwrap()
            }
            RedactionPattern::Ssn => {
                Regex::new(r"\b[0-9]{3}[-\s]?[0-9]{2}[-\s]?[0-9]{4}\b").unwrap()
            }
            RedactionPattern::CreditCard => {
                Regex::new(r"\b(?:4[0-9]{12}(?:[0-9]{3})?|5[1-5][0-9]{14}|3[47][0-9]{13}|6(?:011|5[0-9]{2})[0-9]{12})\b").unwrap()
            }
            RedactionPattern::ApiKey { pattern } => Regex::new(pattern).unwrap(),
            RedactionPattern::Custom { regex, .. } => Regex::new(regex).unwrap(),
        }
    }

    /// Apply this pattern to content
    fn apply(&self, content: &str, default_action: &RedactionAction) -> String {
        let re = self.regex();
        let replacement = self.replacement_string(default_action);
        re.replace_all(content, replacement).to_string()
    }

    /// Get the replacement string for this pattern
    fn replacement_string(&self, _default_action: &RedactionAction) -> String {
        match self {
            RedactionPattern::Email => "[EMAIL]".to_string(),
            RedactionPattern::Phone => "[PHONE]".to_string(),
            RedactionPattern::Ssn => "[SSN]".to_string(),
            RedactionPattern::CreditCard => "[CREDIT_CARD]".to_string(),
            RedactionPattern::ApiKey { .. } => "[API_KEY]".to_string(),
            RedactionPattern::Custom { replacement, .. } => replacement.clone(),
        }
    }
}

/// Action to take when sensitive data is detected
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedactionAction {
    /// Mask with partial characters: j******@gmail.com
    Mask,
    /// Remove entirely: [REDACTED]
    Remove,
    /// Hash the value: sha256:...
    Hash,
    /// Custom replacement string
    Replace(String),
}

impl RedactionAction {
    /// Apply this action to a matched value
    fn apply(&self, matched: &str) -> String {
        match self {
            RedactionAction::Mask => Self::mask_value(matched),
            RedactionAction::Remove => "[REDACTED]".to_string(),
            RedactionAction::Hash => SensitiveFilter::hash_content(matched),
            RedactionAction::Replace(s) => s.clone(),
        }
    }

    /// Mask a value showing first and last character
    fn mask_value(value: &str) -> String {
        if value.len() <= 2 {
            return "*".repeat(value.len());
        }
        let first = value.chars().next().unwrap();
        let last = value.chars().last().unwrap();
        let _masked_len = value.len().saturating_sub(2);
        format!("{}*{}", first, last)
    }
}

/// Configuration for audit logging
#[derive(Debug, Clone)]
pub struct AuditConfig {
    /// Directory for audit log files
    pub log_dir: PathBuf,
    /// Retention period in days
    pub retention_days: u32,
    /// Maximum file size before rotation
    pub max_file_size: u64,
    /// Whether to enable async logging
    pub async_logging: bool,
    /// Cleanup interval in hours
    pub cleanup_interval_hours: u64,
    /// Sensitive data filter configuration
    pub sensitive_filter: SensitiveFilter,
    /// Whether to log to stdout as well
    pub log_to_stdout: bool,
}

impl Default for AuditConfig {
    fn default() -> Self {
        Self {
            log_dir: Self::default_log_dir(),
            retention_days: DEFAULT_RETENTION_DAYS,
            max_file_size: DEFAULT_MAX_FILE_SIZE,
            async_logging: true,
            cleanup_interval_hours: DEFAULT_CLEANUP_INTERVAL_HOURS,
            sensitive_filter: SensitiveFilter::standard(),
            log_to_stdout: false,
        }
    }
}

impl AuditConfig {
    /// Get the default log directory
    fn default_log_dir() -> PathBuf {
        if let Ok(state_dir) = std::env::var("TINYROBOT_STATE_DIR") {
            PathBuf::from(state_dir).join("audit")
        } else {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".tinyrobot")
                .join("audit")
        }
    }

    /// Create configuration with custom log directory
    pub fn with_log_dir(log_dir: impl Into<PathBuf>) -> Self {
        Self {
            log_dir: log_dir.into(),
            ..Default::default()
        }
    }

    /// Set retention period
    pub fn with_retention_days(self, days: u32) -> Self {
        Self {
            retention_days: days,
            ..self
        }
    }

    /// Enable/disable async logging
    pub fn with_async_logging(self, enabled: bool) -> Self {
        Self {
            async_logging: enabled,
            ..self
        }
    }
}

/// Errors for audit logging operations
#[derive(Debug, Error)]
pub enum AuditLogError {
    #[error("Failed to create audit log directory: {0}")]
    DirectoryCreation(#[from] io::Error),

    #[error("Failed to write audit log entry: {0}")]
    WriteError(String),

    #[error("Failed to read audit log: {0}")]
    ReadError(String),

    #[error("Failed to serialize audit entry: {0}")]
    SerializationError(String),

    #[error("Failed to rotate audit log: {0}")]
    RotationError(String),

    #[error("Audit log file not found: {0}")]
    FileNotFound(String),

    #[error("Invalid audit log entry: {0}")]
    InvalidEntry(String),

    #[error("Cleanup error: {0}")]
    CleanupError(String),

    #[error("Query error: {0}")]
    QueryError(String),
}

/// Audit log query parameters
#[derive(Debug, Clone, Default)]
pub struct AuditQuery {
    /// Filter by session ID
    pub session_id: Option<SessionId>,
    /// Filter by user ID
    pub user_id: Option<UserId>,
    /// Filter by channel type
    pub channel_type: Option<String>,
    /// Filter by tool name
    pub tool_name: Option<String>,
    /// Filter by minimum timestamp
    pub start_time: Option<chrono::DateTime<chrono::Utc>>,
    /// Filter by maximum timestamp
    pub end_time: Option<chrono::DateTime<chrono::Utc>>,
    /// Filter by errors only
    pub errors_only: bool,
    /// Filter by success only
    pub success_only: bool,
    /// Maximum number of results
    pub limit: Option<usize>,
    /// Offset for pagination
    pub offset: Option<usize>,
}

/// Audit log with storage backend
pub struct AuditLog {
    config: AuditConfig,
    storage: Mutex<Box<dyn AuditStorage>>,
    sensitive_filter: SensitiveFilter,
    sequence: AtomicU64,
    // For async logging
    log_tx: Option<mpsc::Sender<AuditEntry>>,
    _cleanup_task: Option<tokio::task::JoinHandle<()>>,
}

impl AuditLog {
    /// Create a new audit log with the given configuration
    pub fn new(config: AuditConfig) -> Result<Self, AuditLogError> {
        // Ensure log directory exists
        fs::create_dir_all(&config.log_dir).map_err(AuditLogError::DirectoryCreation)?;

        // Create storage backend
        let storage = JsonlAuditStorage::new(&config.log_dir)?;

        let sequence = Self::get_next_sequence(&config.log_dir)?;

        let log_tx = if config.async_logging {
            let (tx, rx) = mpsc::channel(LOG_CHANNEL_SIZE);
            let log_dir = config.log_dir.clone();
            let cleanup_interval = config.cleanup_interval_hours;

            // Spawn background task for async logging
            tokio::spawn(async move {
                Self::async_log_worker(rx, log_dir, cleanup_interval).await;
            });

            Some(tx)
        } else {
            None
        };

        // Start cleanup task
        let cleanup_task = Some(tokio::spawn(Self::cleanup_worker(
            config.log_dir.clone(),
            config.retention_days,
            config.cleanup_interval_hours,
        )));

        info!(
            log_dir = %config.log_dir.display(),
            sequence = sequence,
            "Audit log initialized"
        );

        let sensitive_filter = config.sensitive_filter.clone();

        Ok(Self {
            config,
            storage: Mutex::new(Box::new(storage)),
            sensitive_filter,
            sequence: AtomicU64::new(sequence),
            log_tx,
            _cleanup_task: cleanup_task,
        })
    }

    /// Get the next sequence number from existing log files
    fn get_next_sequence(log_dir: &Path) -> Result<u64, AuditLogError> {
        let mut max_sequence = 0u64;

        let entries = fs::read_dir(log_dir).map_err(|e| {
            AuditLogError::ReadError(format!("Failed to read log directory: {}", e))
        })?;

        for entry in entries {
            let entry = entry.map_err(|e| {
                AuditLogError::ReadError(format!("Failed to read directory entry: {}", e))
            })?;

            if entry.path().extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }

            let file = File::open(&entry.path())
                .map_err(|e| AuditLogError::ReadError(format!("Failed to open log file: {}", e)))?;

            let reader = BufReader::new(file);
            for line in reader.lines() {
                if let Ok(line) = line {
                    if let Ok(entry) = serde_json::from_str::<serde_json::Value>(&line) {
                        if let Some(seq) = entry.get("sequence").and_then(|s| s.as_u64()) {
                            max_sequence = max_sequence.max(seq);
                        }
                    }
                }
            }
        }

        Ok(max_sequence + 1)
    }

    /// Async logging worker
    async fn async_log_worker(
        mut rx: mpsc::Receiver<AuditEntry>,
        log_dir: PathBuf,
        _cleanup_interval_hours: u64,
    ) {
        let _current_file: Option<File> = None;
        let _current_date = chrono::Utc::now().date_naive();

        while let Some(entry) = rx.recv().await {
            let storage = JsonlAuditStorage::new(&log_dir);
            if let Err(e) = storage.and_then(|mut s| s.append(&entry)) {
                error!(error = %e, "Failed to async log audit entry");
            }
        }
    }

    /// Background cleanup worker
    async fn cleanup_worker(log_dir: PathBuf, retention_days: u32, interval_hours: u64) {
        let mut interval = interval(Duration::from_secs(interval_hours * 3600));

        loop {
            interval.tick().await;
            if let Err(e) = Self::cleanup_old_logs(&log_dir, retention_days) {
                error!(error = %e, "Failed to cleanup old audit logs");
            }
        }
    }

    /// Clean up old audit logs based on retention policy
    fn cleanup_old_logs(log_dir: &Path, retention_days: u32) -> Result<usize, AuditLogError> {
        let cutoff = SystemTime::now() - Duration::from_secs(retention_days as u64 * 24 * 60 * 60);

        let mut removed_count = 0;

        let entries = fs::read_dir(log_dir).map_err(|e| {
            AuditLogError::CleanupError(format!("Failed to read log directory: {}", e))
        })?;

        for entry in entries {
            let entry = entry.map_err(|e| {
                AuditLogError::CleanupError(format!("Failed to read directory entry: {}", e))
            })?;

            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }

            let metadata = entry.metadata().map_err(|e| {
                AuditLogError::CleanupError(format!("Failed to read file metadata: {}", e))
            })?;

            let modified = metadata.modified().map_err(|e| {
                AuditLogError::CleanupError(format!("Failed to get modification time: {}", e))
            })?;

            if modified < cutoff {
                debug!(path = %path.display(), "Removing old audit log file");
                fs::remove_file(&path).map_err(|e| {
                    AuditLogError::CleanupError(format!("Failed to remove old log: {}", e))
                })?;
                removed_count += 1;
            }
        }

        info!(removed = removed_count, "Audit log cleanup completed");
        Ok(removed_count)
    }

    /// Log an audit entry
    pub async fn log(&self, entry: AuditEntry) -> Result<(), AuditLogError> {
        let sequence = self.sequence.fetch_add(1, Ordering::SeqCst);

        let session_id = entry.session_id.clone();

        let entry_with_seq = AuditEntry { sequence, ..entry };

        if let Some(ref tx) = self.log_tx {
            tx.send(entry_with_seq.clone())
                .await
                .map_err(|e| AuditLogError::WriteError(format!("Async channel error: {}", e)))?;
        }

        self.storage.lock().append(&entry_with_seq)?;

        if self.config.log_to_stdout {
            let json = serde_json::to_string(&entry_with_seq)
                .map_err(|e| AuditLogError::SerializationError(e.to_string()))?;
            info!(target: "audit", "{}", json);
        }

        debug!(
            session_id = %session_id,
            sequence = sequence,
            "Audit entry logged"
        );

        Ok(())
    }

    /// Log an agent turn with automatic hashing and PII redaction
    pub async fn log_turn(
        &self,
        session_id: SessionId,
        input: &str,
        output: &str,
        user_id: Option<UserId>,
        channel: Option<Channel>,
        tools: Vec<ToolExecutionRecord>,
        token_usage: TokenUsage,
        duration_ms: u32,
        errors: Vec<AuditError>,
        metadata: AuditMetadata,
    ) -> Result<(), AuditLogError> {
        // Filter and hash input/output
        let (_input_redacted, input_hash) = self.sensitive_filter.filter(input);
        let (_output_redacted, output_hash) = self.sensitive_filter.filter(output);

        let entry = AuditEntry {
            timestamp: chrono::Utc::now(),
            session_id,
            user_id,
            channel,
            input_hash,
            output_hash,
            input_length: input.len() as u32,
            output_length: output.len() as u32,
            tools_executed: tools,
            token_usage,
            duration_ms,
            errors,
            metadata,
            sequence: 0, // Will be set in log()
        };

        self.log(entry).await
    }

    /// Log a tool execution
    pub async fn log_tool_execution(
        &self,
        _session_id: &SessionId,
        tool_name: &str,
        input: &str,
        output: &str,
        duration_ms: u64,
        success: bool,
        error_message: Option<String>,
    ) -> Result<ToolExecutionRecord, AuditLogError> {
        let (_input_redacted, input_hash) = self.sensitive_filter.filter(input);
        let (_output_redacted, output_hash) = self.sensitive_filter.filter(output);

        let record = ToolExecutionRecord {
            tool_name: tool_name.to_string(),
            input_hash,
            output_hash,
            duration_ms,
            success,
            error_message,
        };

        Ok(record)
    }

    /// Query audit logs
    pub fn query(&self, query: AuditQuery) -> Result<Vec<AuditEntry>, AuditLogError> {
        let mut entries: Vec<AuditEntry> = Vec::new();

        let entries_iter = fs::read_dir(&self.config.log_dir).map_err(|e| {
            AuditLogError::QueryError(format!("Failed to read log directory: {}", e))
        })?;

        for entry in entries_iter {
            let entry = entry.map_err(|e| {
                AuditLogError::QueryError(format!("Failed to read directory entry: {}", e))
            })?;

            if entry.path().extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }

            let file = File::open(&entry.path()).map_err(|e| {
                AuditLogError::QueryError(format!("Failed to open log file: {}", e))
            })?;

            let reader = BufReader::new(file);
            for line in reader.lines() {
                let line = line.map_err(|e| {
                    AuditLogError::QueryError(format!("Failed to read line: {}", e))
                })?;

                let audit_entry: AuditEntry = serde_json::from_str(&line).map_err(|e| {
                    AuditLogError::InvalidEntry(format!("Failed to parse entry: {}", e))
                })?;

                if self.matches_query(&audit_entry, &query) {
                    entries.push(audit_entry);
                }
            }
        }

        // Apply sorting (newest first)
        entries.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));

        // Apply pagination
        let offset = query.offset.unwrap_or(0);
        let limit = query.limit.unwrap_or(usize::MAX);
        let end = (offset + limit).min(entries.len());
        Ok(entries[offset..end].to_vec())
    }

    /// Check if an entry matches the query
    fn matches_query(&self, entry: &AuditEntry, query: &AuditQuery) -> bool {
        if let Some(ref session_id) = query.session_id {
            if &entry.session_id != session_id {
                return false;
            }
        }

        if let Some(ref user_id) = query.user_id {
            if entry.user_id.as_ref() != Some(user_id) {
                return false;
            }
        }

        if let Some(ref channel_type) = query.channel_type {
            if entry.channel.as_ref().map(|c| &c.type_) != Some(channel_type) {
                return false;
            }
        }

        if let Some(ref tool_name) = query.tool_name {
            if !entry
                .tools_executed
                .iter()
                .any(|t| &t.tool_name == tool_name)
            {
                return false;
            }
        }

        if let Some(ref start_time) = query.start_time {
            if entry.timestamp < *start_time {
                return false;
            }
        }

        if let Some(ref end_time) = query.end_time {
            if entry.timestamp > *end_time {
                return false;
            }
        }

        if query.errors_only && entry.errors.is_empty() {
            return false;
        }

        if query.success_only && !entry.errors.is_empty() {
            return false;
        }

        true
    }

    /// Export audit logs to JSON format
    pub fn export(&self, query: AuditQuery, format: ExportFormat) -> Result<String, AuditLogError> {
        let entries = self.query(query)?;

        match format {
            ExportFormat::Json => {
                let json = serde_json::to_string_pretty(&entries)
                    .map_err(|e| AuditLogError::SerializationError(e.to_string()))?;
                Ok(json)
            }
            ExportFormat::Jsonl => {
                let lines: Result<String, AuditLogError> = entries
                    .iter()
                    .map(|e| {
                        serde_json::to_string(e)
                            .map_err(|e| AuditLogError::SerializationError(e.to_string()))
                    })
                    .collect();
                Ok(lines?.lines().collect::<Vec<_>>().join("\n"))
            }
            ExportFormat::Csv => self.export_to_csv(&entries),
        }
    }

    /// Export entries to CSV format
    fn export_to_csv(&self, entries: &[AuditEntry]) -> Result<String, AuditLogError> {
        let mut buffer = Vec::new();
        let mut wtr = csv::Writer::from_writer(&mut buffer);

        // Write header
        wtr.write_record([
            "timestamp",
            "session_id",
            "user_id",
            "channel_type",
            "input_hash",
            "output_hash",
            "input_length",
            "output_length",
            "tool_count",
            "input_tokens",
            "output_tokens",
            "duration_ms",
            "error_count",
        ])
        .map_err(|e| AuditLogError::SerializationError(e.to_string()))?;

        for entry in entries {
            wtr.write_record([
                entry.timestamp.to_rfc3339(),
                entry.session_id.0.clone(),
                entry
                    .user_id
                    .as_ref()
                    .map(|u| u.0.clone())
                    .unwrap_or_default(),
                entry
                    .channel
                    .as_ref()
                    .map(|c| c.type_.clone())
                    .unwrap_or_default(),
                entry.input_hash.clone(),
                entry.output_hash.clone(),
                entry.input_length.to_string(),
                entry.output_length.to_string(),
                entry.tools_executed.len().to_string(),
                entry.token_usage.input_tokens.to_string(),
                entry.token_usage.output_tokens.to_string(),
                entry.duration_ms.to_string(),
                entry.errors.len().to_string(),
            ])
            .map_err(|e| AuditLogError::SerializationError(e.to_string()))?;
        }

        wtr.flush()
            .map_err(|e| AuditLogError::SerializationError(e.to_string()))?;

        drop(wtr);

        String::from_utf8(buffer).map_err(|e| AuditLogError::SerializationError(e.to_string()))
    }

    /// Get statistics about audit logs
    pub fn get_stats(&self) -> Result<AuditStats, AuditLogError> {
        let mut total_entries = 0u64;
        let mut total_sessions = std::collections::HashSet::new();
        let mut total_tools = std::collections::HashMap::new();
        let mut total_errors = 0u64;
        let mut total_input_bytes = 0u64;
        let mut total_output_bytes = 0u64;
        let mut first_timestamp = None;
        let mut last_timestamp = None;

        let entries_iter = fs::read_dir(&self.config.log_dir).map_err(|e| {
            AuditLogError::ReadError(format!("Failed to read log directory: {}", e))
        })?;

        for entry in entries_iter {
            let entry = entry.map_err(|e| {
                AuditLogError::ReadError(format!("Failed to read directory entry: {}", e))
            })?;

            if entry.path().extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }

            let file = File::open(&entry.path())
                .map_err(|e| AuditLogError::ReadError(format!("Failed to open log file: {}", e)))?;

            let reader = BufReader::new(file);
            for line in reader.lines() {
                let line = line
                    .map_err(|e| AuditLogError::ReadError(format!("Failed to read line: {}", e)))?;

                let audit_entry: AuditEntry = serde_json::from_str(&line).map_err(|e| {
                    AuditLogError::InvalidEntry(format!("Failed to parse entry: {}", e))
                })?;

                total_entries += 1;
                total_sessions.insert(audit_entry.session_id.clone());
                total_errors += audit_entry.errors.len() as u64;
                total_input_bytes += audit_entry.input_length as u64;
                total_output_bytes += audit_entry.output_length as u64;

                for tool in &audit_entry.tools_executed {
                    *total_tools.entry(tool.tool_name.clone()).or_insert(0u64) += 1;
                }

                if first_timestamp.is_none() || audit_entry.timestamp < first_timestamp.unwrap() {
                    first_timestamp = Some(audit_entry.timestamp);
                }
                if last_timestamp.is_none() || audit_entry.timestamp > last_timestamp.unwrap() {
                    last_timestamp = Some(audit_entry.timestamp);
                }
            }
        }

        Ok(AuditStats {
            total_entries,
            total_sessions: total_sessions.len(),
            total_tools,
            total_errors,
            total_input_bytes,
            total_output_bytes,
            first_timestamp,
            last_timestamp,
        })
    }

    /// Get the log directory
    pub fn log_dir(&self) -> &Path {
        &self.config.log_dir
    }

    /// Manually trigger cleanup
    pub async fn trigger_cleanup(&self) -> Result<usize, AuditLogError> {
        Self::cleanup_old_logs(&self.config.log_dir, self.config.retention_days)
    }
}

/// Export format options
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// Pretty-printed JSON
    Json,
    /// JSON Lines (one entry per line)
    Jsonl,
    /// CSV format
    Csv,
}

/// Audit statistics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditStats {
    pub total_entries: u64,
    pub total_sessions: usize,
    pub total_tools: std::collections::HashMap<String, u64>,
    pub total_errors: u64,
    pub total_input_bytes: u64,
    pub total_output_bytes: u64,
    pub first_timestamp: Option<chrono::DateTime<chrono::Utc>>,
    pub last_timestamp: Option<chrono::DateTime<chrono::Utc>>,
}

/// Global audit log instance
static AUDIT_LOG: std::sync::OnceLock<Arc<AuditLog>> = std::sync::OnceLock::new();

/// Initialize the global audit log
pub fn init_audit_log(config: AuditConfig) -> Result<(), AuditLogError> {
    let audit_log = Arc::new(AuditLog::new(config)?);
    AUDIT_LOG
        .set(audit_log)
        .map_err(|_| AuditLogError::WriteError("Audit log already initialized".to_string()))?;
    Ok(())
}

/// Get the global audit log
pub fn audit_log() -> Option<&'static Arc<AuditLog>> {
    AUDIT_LOG.get()
}

/// Convenience function to hash content
pub fn hash_content(content: &str) -> String {
    SensitiveFilter::hash_content(content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn test_config() -> AuditConfig {
        let temp_dir = TempDir::new().unwrap();
        AuditConfig::with_log_dir(temp_dir.path())
    }

    #[test]
    fn test_sensitive_filter_email() {
        let filter = SensitiveFilter::standard();
        let (redacted, hash) = filter.filter("Contact me at test@example.com please");
        assert!(!redacted.contains("test@example.com"));
        assert!(redacted.contains("[EMAIL]"));
        assert!(hash.starts_with("sha256:"));
    }

    #[test]
    fn test_sensitive_filter_phone() {
        let filter = SensitiveFilter::standard();
        let (redacted, hash) = filter.filter("Call me at 555-123-4567");
        assert!(!redacted.contains("555-123-4567"));
        assert!(redacted.contains("[PHONE]"));
        assert!(hash.starts_with("sha256:"));
    }

    #[test]
    fn test_sensitive_filter_ssn() {
        let filter = SensitiveFilter::standard();
        let (redacted, hash) = filter.filter("My SSN is 123-45-6789");
        assert!(!redacted.contains("123-45-6789"));
        assert!(redacted.contains("[SSN]"));
        assert!(hash.starts_with("sha256:"));
    }

    #[test]
    fn test_sensitive_filter_credit_card() {
        let filter = SensitiveFilter::standard();
        let (redacted, hash) = filter.filter("Card: 4111111111111111");
        assert!(!redacted.contains("4111111111111111"));
        assert!(redacted.contains("[CREDIT_CARD]"));
        assert!(hash.starts_with("sha256:"));
    }

    #[test]
    fn test_sensitive_filter_api_key() {
        let filter = SensitiveFilter::standard();
        let (redacted, hash) = filter.filter("Key: sk-ant-api03-abcdefghij1234567890");
        assert!(!redacted.contains("sk-ant-api03-abcdefghij1234567890"));
        assert!(redacted.contains("[API_KEY]"));
        assert!(hash.starts_with("sha256:"));
    }

    #[test]
    fn test_sensitive_filter_no_pii() {
        let filter = SensitiveFilter::standard();
        let content = "Hello world, this is a test message";
        let (redacted, hash) = filter.filter(content);
        assert_eq!(redacted, content);
        assert!(hash.starts_with("sha256:"));
    }

    #[test]
    fn test_sensitive_filter_contains_pii() {
        let filter = SensitiveFilter::standard();
        assert!(filter.contains_pii("test@example.com"));
        assert!(filter.contains_pii("555-123-4567"));
        assert!(!filter.contains_pii("hello world"));
    }

    #[test]
    fn test_hash_content() {
        let hash1 = hash_content("test");
        let hash2 = hash_content("test");
        let hash3 = hash_content("different");

        assert_eq!(hash1, hash2);
        assert_ne!(hash1, hash3);
        assert!(hash1.starts_with("sha256:"));
    }

    #[test]
    fn test_redaction_action_mask() {
        let action = RedactionAction::Mask;
        assert_eq!(action.apply("john@example.com"), "j*l.com");
        assert_eq!(action.apply("12345"), "1*5");
        assert_eq!(action.apply("A"), "*");
    }

    #[test]
    fn test_redaction_action_remove() {
        let action = RedactionAction::Remove;
        assert_eq!(action.apply("sensitive"), "[REDACTED]");
    }

    #[test]
    fn test_redaction_action_hash() {
        let action = RedactionAction::Hash;
        let result = action.apply("test");
        assert!(result.starts_with("sha256:"));
    }

    #[test]
    fn test_redaction_action_replace() {
        let action = RedactionAction::Replace("CUSTOM".to_string());
        assert_eq!(action.apply("anything"), "CUSTOM");
    }

    #[test]
    fn test_audit_config_defaults() {
        let config = AuditConfig::default();
        assert_eq!(config.retention_days, DEFAULT_RETENTION_DAYS);
        assert_eq!(config.max_file_size, DEFAULT_MAX_FILE_SIZE);
        assert!(config.async_logging);
    }

    #[test]
    fn test_audit_config_builder() {
        let config = AuditConfig::with_log_dir("/test/path")
            .with_retention_days(30)
            .with_async_logging(false);

        assert_eq!(config.log_dir, PathBuf::from("/test/path"));
        assert_eq!(config.retention_days, 30);
        assert!(!config.async_logging);
    }

    #[tokio::test]
    async fn test_audit_log_creation() {
        let config = test_config();
        let audit_log = AuditLog::new(config);
        assert!(audit_log.is_ok());
    }

    #[tokio::test]
    async fn test_audit_log_turn() {
        let config = test_config();
        let audit_log = AuditLog::new(config).unwrap();

        let entry = AuditEntry {
            timestamp: chrono::Utc::now(),
            session_id: SessionId("test-session-123".to_string()),
            user_id: Some(UserId("user-456".to_string())),
            channel: Some(Channel {
                type_: "webchat".to_string(),
                id: "channel-789".to_string(),
                name: Some("Test Channel".to_string()),
            }),
            input_hash: "sha256:abc123".to_string(),
            output_hash: "sha256:def456".to_string(),
            input_length: 100,
            output_length: 200,
            tools_executed: vec![],
            token_usage: TokenUsage {
                input_tokens: 50,
                output_tokens: 100,
                total_tokens: 150,
            },
            duration_ms: 1500,
            errors: vec![],
            metadata: AuditMetadata::default(),
            sequence: 0,
        };

        let result = audit_log.log(entry).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_audit_log_query() {
        let config = test_config();
        let audit_log = AuditLog::new(config).unwrap();

        // Log a few entries
        for i in 0..3 {
            let entry = AuditEntry {
                timestamp: chrono::Utc::now(),
                session_id: SessionId(format!("session-{}", i)),
                user_id: None,
                channel: None,
                input_hash: format!("sha256:hash{}", i),
                output_hash: format!("sha256:output{}", i),
                input_length: 10,
                output_length: 20,
                tools_executed: vec![],
                token_usage: TokenUsage::default(),
                duration_ms: 100,
                errors: vec![],
                metadata: AuditMetadata::default(),
                sequence: 0,
            };
            audit_log.log(entry).await.unwrap();
        }

        // Query all entries
        let query = AuditQuery::default();
        let results = audit_log.query(query).unwrap();
        assert_eq!(results.len(), 3);

        // Query by session
        let query = AuditQuery {
            session_id: Some(SessionId("session-1".to_string())),
            ..Default::default()
        };
        let results = audit_log.query(query).unwrap();
        assert_eq!(results.len(), 1);
    }

    #[test]
    fn test_audit_entry_serialization() {
        let entry = AuditEntry {
            timestamp: chrono::DateTime::parse_from_rfc3339("2026-01-30T12:34:56Z")
                .unwrap()
                .with_timezone(&chrono::Utc),
            session_id: SessionId("test-session".to_string()),
            user_id: Some(UserId("test-user".to_string())),
            channel: Some(Channel {
                type_: "test".to_string(),
                id: "123".to_string(),
                name: None,
            }),
            input_hash: "sha256:abc".to_string(),
            output_hash: "sha256:def".to_string(),
            input_length: 50,
            output_length: 100,
            tools_executed: vec![ToolExecutionRecord {
                tool_name: "test_tool".to_string(),
                input_hash: "sha256:toolinput".to_string(),
                output_hash: "sha256:tooloutput".to_string(),
                duration_ms: 100,
                success: true,
                error_message: None,
            }],
            token_usage: TokenUsage {
                input_tokens: 10,
                output_tokens: 20,
                total_tokens: 30,
            },
            duration_ms: 500,
            errors: vec![],
            metadata: AuditMetadata::default(),
            sequence: 1,
        };

        let json = serde_json::to_string(&entry).unwrap();
        let parsed: AuditEntry = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed.session_id, entry.session_id);
        assert_eq!(parsed.input_hash, entry.input_hash);
    }

    #[tokio::test]
    async fn test_audit_log_export() {
        let config = test_config();
        let audit_log = AuditLog::new(config).unwrap();

        // Log some entries
        for i in 0..2 {
            let entry = AuditEntry {
                timestamp: chrono::Utc::now(),
                session_id: SessionId(format!("session-{}", i)),
                user_id: None,
                channel: None,
                input_hash: format!("sha256:hash{}", i),
                output_hash: format!("sha256:output{}", i),
                input_length: 10,
                output_length: 20,
                tools_executed: vec![],
                token_usage: TokenUsage::default(),
                duration_ms: 100,
                errors: vec![],
                metadata: AuditMetadata::default(),
                sequence: 0,
            };
            audit_log.log(entry).await.unwrap();
        }

        // Export as JSON
        let json = audit_log
            .export(AuditQuery::default(), ExportFormat::Json)
            .unwrap();
        assert!(json.contains("session-0"));
        assert!(json.contains("session-1"));

        // Export as JSONL
        let jsonl = audit_log
            .export(AuditQuery::default(), ExportFormat::Jsonl)
            .unwrap();
        let lines: Vec<&str> = jsonl.lines().collect();
        assert_eq!(lines.len(), 2);

        // Export as CSV
        let csv = audit_log
            .export(AuditQuery::default(), ExportFormat::Csv)
            .unwrap();
        assert!(csv.contains("session_id"));
        assert!(csv.contains("session-0"));
    }

    #[tokio::test]
    async fn test_audit_stats() {
        let config = test_config();
        let audit_log = AuditLog::new(config).unwrap();

        // Log some entries
        for i in 0..3 {
            let entry = AuditEntry {
                timestamp: chrono::Utc::now(),
                session_id: SessionId(format!("session-{}", i % 2)), // 2 unique sessions
                user_id: None,
                channel: None,
                input_hash: format!("sha256:hash{}", i),
                output_hash: format!("sha256:output{}", i),
                input_length: 10,
                output_length: 20,
                tools_executed: vec![],
                token_usage: TokenUsage::default(),
                duration_ms: 100,
                errors: if i == 1 {
                    vec![AuditError {
                        error_type: "test".to_string(),
                        message: "error".to_string(),
                        recoverable: true,
                    }]
                } else {
                    vec![]
                },
                metadata: AuditMetadata::default(),
                sequence: 0,
            };
            audit_log.log(entry).await.unwrap();
        }

        let stats = audit_log.get_stats().unwrap();
        assert_eq!(stats.total_entries, 3);
        assert_eq!(stats.total_sessions, 2);
        assert_eq!(stats.total_errors, 1);
    }
}
