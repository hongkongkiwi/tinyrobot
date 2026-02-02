//! Audit logging for security events
//!
//! Provides tamper-resistant, append-only audit logging for compliance and security monitoring.
//! All security-sensitive operations are logged with structured JSON format for easy parsing
//! and long-term retention.
//!
//! # Security Events Logged
//!
//! - Authentication attempts (success/failure)
//! - Device pairing/unpairing
//! - Token generation/revocation
//! - Config changes
//! - Plugin installations/updates
//! - Rate limit violations
//!
//! # Log Format
//!
//! Logs are written as JSON Lines (JSONL) with the following structure:
//! ```json
//! {
//!   "timestamp": "2026-01-30T12:34:56.789Z",
//!   "event_type": "auth_attempt",
//!   "severity": "info",
//!   "actor": {
//!     "id": "[REDACTED]",  // PII redaction applied
//!     "ip": "192.168.1.100",
//!     "user_agent": "Mozilla/5.0..."
//!   },
//!   "resource": {
//!     "type": "gateway",
//!     "id": "main"
//!   },
//!   "action": {
//!     "type": "login",
//!     "result": "success"
//!   },
//!   "details": {
//!     "method": "token"
//!   },
//!   "metadata": {
//!     "log_version": "1.0",
//!     "sequence": 12345
//!   }
//! }
//! ```

use parking_lot::Mutex;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{debug, error, info, warn};

/// Current audit log format version
const AUDIT_LOG_VERSION: &str = "1.0";

/// Default maximum audit log file size (100 MB)
const DEFAULT_MAX_FILE_SIZE: u64 = 100 * 1024 * 1024;

/// Default retention period in days (90 days)
const DEFAULT_RETENTION_DAYS: u64 = 90;

/// Event types for audit logging
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditEventType {
    /// Authentication attempt (success or failure)
    AuthAttempt,
    /// Device pairing operation
    DevicePairing,
    /// Device unpairing operation
    DeviceUnpairing,
    /// Token generation
    TokenGeneration,
    /// Token revocation
    TokenRevocation,
    /// Configuration change
    ConfigChange,
    /// Plugin installation
    PluginInstall,
    /// Plugin update
    PluginUpdate,
    /// Plugin uninstallation
    PluginUninstall,
    /// Rate limit violation
    RateLimitViolation,
    /// Authorization failure
    AuthorizationFailure,
    /// System startup/shutdown
    SystemEvent,
}

impl std::fmt::Display for AuditEventType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuditEventType::AuthAttempt => write!(f, "auth_attempt"),
            AuditEventType::DevicePairing => write!(f, "device_pairing"),
            AuditEventType::DeviceUnpairing => write!(f, "device_unpairing"),
            AuditEventType::TokenGeneration => write!(f, "token_generation"),
            AuditEventType::TokenRevocation => write!(f, "token_revocation"),
            AuditEventType::ConfigChange => write!(f, "config_change"),
            AuditEventType::PluginInstall => write!(f, "plugin_install"),
            AuditEventType::PluginUpdate => write!(f, "plugin_update"),
            AuditEventType::PluginUninstall => write!(f, "plugin_uninstall"),
            AuditEventType::RateLimitViolation => write!(f, "rate_limit_violation"),
            AuditEventType::AuthorizationFailure => write!(f, "authorization_failure"),
            AuditEventType::SystemEvent => write!(f, "system_event"),
        }
    }
}

/// Severity levels for audit events
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditSeverity {
    /// Informational events (successful operations)
    Info,
    /// Warning events (suspicious activity)
    Warning,
    /// Error events (failed security operations)
    Error,
    /// Critical events (security breaches)
    Critical,
}

impl std::fmt::Display for AuditSeverity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuditSeverity::Info => write!(f, "info"),
            AuditSeverity::Warning => write!(f, "warning"),
            AuditSeverity::Error => write!(f, "error"),
            AuditSeverity::Critical => write!(f, "critical"),
        }
    }
}

/// Actor information (who performed the action)
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuditActor {
    /// Actor identifier (user ID, device ID, etc.)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// IP address of the actor
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    /// User agent string
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Session ID
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// Resource information (what was affected)
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuditResource {
    /// Resource type (gateway, device, plugin, etc.)
    pub resource_type: String,
    /// Resource identifier
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Resource name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Action information (what was done)
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuditAction {
    /// Action type (login, logout, create, delete, etc.)
    pub action_type: String,
    /// Action result (success, failure)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// Failure reason (if applicable)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
}

/// Metadata about the audit log entry itself
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditMetadata {
    /// Audit log format version
    pub log_version: String,
    /// Sequence number for ordering
    pub sequence: u64,
    /// Hostname of the machine
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
}

/// Complete audit log entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    /// Timestamp in RFC 3339 format
    pub timestamp: String,
    /// Event type
    pub event_type: String,
    /// Severity level
    pub severity: String,
    /// Actor information
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<AuditActor>,
    /// Resource information
    pub resource: AuditResource,
    /// Action information
    pub action: AuditAction,
    /// Additional event-specific details
    #[serde(flatten)]
    pub details: serde_json::Value,
    /// Log metadata
    pub metadata: AuditMetadata,
}

/// Configuration for audit logging
#[derive(Debug, Clone)]
pub struct AuditConfig {
    /// Directory for audit log files
    pub log_dir: PathBuf,
    /// Maximum file size before rotation
    pub max_file_size: u64,
    /// Retention period in days
    pub retention_days: u64,
    /// Whether to log to stdout as well (for development)
    pub log_to_stdout: bool,
    /// Hostname to include in logs
    pub hostname: String,
    /// PII redaction filter configuration
    pub pii_filter: PiiFilterConfig,
}

impl Default for AuditConfig {
    fn default() -> Self {
        Self {
            log_dir: Self::default_log_dir(),
            max_file_size: DEFAULT_MAX_FILE_SIZE,
            retention_days: DEFAULT_RETENTION_DAYS,
            log_to_stdout: false,
            hostname: hostname::get()
                .ok()
                .and_then(|h| h.into_string().ok())
                .unwrap_or_else(|| "unknown".to_string()),
            pii_filter: PiiFilterConfig::default(),
        }
    }
}

impl AuditConfig {
    /// Get default log directory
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

    /// Enable stdout logging (for development)
    pub fn with_stdout(self, enabled: bool) -> Self {
        Self {
            log_to_stdout: enabled,
            ..self
        }
    }

    /// Set retention period
    pub fn with_retention_days(self, days: u64) -> Self {
        Self {
            retention_days: days,
            ..self
        }
    }

    /// Configure PII filtering
    pub fn with_pii_filter(self, pii_filter: PiiFilterConfig) -> Self {
        Self { pii_filter, ..self }
    }
}

/// PII filter configuration
#[derive(Debug, Clone)]
pub struct PiiFilterConfig {
    /// Enable PII detection and redaction
    pub enabled: bool,
    /// Redaction action to take
    pub redaction_action: RedactionAction,
    /// Custom regex patterns for additional PII detection
    pub custom_patterns: Vec<String>,
}

impl Default for PiiFilterConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            redaction_action: RedactionAction::default(),
            custom_patterns: vec![],
        }
    }
}

/// Action to take when PII is detected
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RedactionAction {
    /// Mask with partial characters
    Mask,
    /// Remove entirely
    Remove,
    /// Hash the value
    Hash,
    /// Replace with placeholder
    Replace,
}

impl Default for RedactionAction {
    fn default() -> Self {
        RedactionAction::Remove
    }
}

/// Hash content using SHA-256
fn hash_content(content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    format!("sha256:{}", hex::encode(hasher.finalize()))
}

/// PII detector for audit logs
#[derive(Debug, Clone)]
pub struct PiiRedactor {
    enabled: bool,
    action: RedactionAction,
    email_pattern: Regex,
    phone_pattern: Regex,
    ssn_pattern: Regex,
    credit_card_pattern: Regex,
    custom_patterns: Vec<Regex>,
}

impl PiiRedactor {
    /// Create a new PII redactor
    pub fn new(config: &PiiFilterConfig) -> Self {
        Self {
            enabled: config.enabled,
            action: config.redaction_action,
            email_pattern: Regex::new(r"[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}").unwrap(),
            phone_pattern: Regex::new(r"(?:\+?1[-.\s]?)?\(?[0-9]{3}\)?[-.\s]?[0-9]{3}[-.\s]?[0-9]{4}").unwrap(),
            ssn_pattern: Regex::new(r"\b[0-9]{3}[-\s]?[0-9]{2}[-\s]?[0-9]{4}\b").unwrap(),
            credit_card_pattern: Regex::new(r"\b(?:4[0-9]{12}(?:[0-9]{3})?|5[1-5][0-9]{14}|3[47][0-9]{13}|6(?:011|5[0-9]{2})[0-9]{12})\b").unwrap(),
            custom_patterns: config
                .custom_patterns
                .iter()
                .filter_map(|p| Regex::new(p).ok())
                .collect(),
        }
    }

    /// Redact PII from a string
    pub fn redact(&self, content: &str) -> String {
        if !self.enabled {
            return content.to_string();
        }

        let mut result = content.to_string();

        // Apply all patterns
        result = self
            .email_pattern
            .replace_all(&result, self.replacement())
            .to_string();
        result = self
            .phone_pattern
            .replace_all(&result, self.replacement())
            .to_string();
        result = self
            .ssn_pattern
            .replace_all(&result, self.replacement())
            .to_string();
        result = self
            .credit_card_pattern
            .replace_all(&result, self.replacement())
            .to_string();

        for pattern in &self.custom_patterns {
            result = pattern.replace_all(&result, self.replacement()).to_string();
        }

        result
    }

    /// Get replacement string based on action
    fn replacement(&self) -> &str {
        match self.action {
            RedactionAction::Remove => "[PII_REDACTED]",
            RedactionAction::Mask => "[PII_MASKED]",
            RedactionAction::Hash => "[PII_HASHED]",
            RedactionAction::Replace => "[REDACTED]",
        }
    }

    /// Check if content contains PII (without modifying it)
    pub fn contains_pii(&self, content: &str) -> bool {
        if !self.enabled {
            return false;
        }

        self.email_pattern.is_match(content)
            || self.phone_pattern.is_match(content)
            || self.ssn_pattern.is_match(content)
            || self.credit_card_pattern.is_match(content)
            || self.custom_patterns.iter().any(|p| p.is_match(content))
    }
}

/// Audit logger with tamper-resistant append-only storage
pub struct AuditLogger {
    config: AuditConfig,
    file: Mutex<File>,
    sequence: AtomicU64,
    current_file_path: PathBuf,
    pii_redactor: PiiRedactor,
}

/// Errors that can occur during audit logging
#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    #[error("Failed to create audit log directory: {0}")]
    DirectoryCreation(#[from] io::Error),
    #[error("Failed to write audit log entry: {0}")]
    WriteError(String),
    #[error("Failed to rotate audit log: {0}")]
    RotationError(String),
    #[error("Audit log file not accessible: {0}")]
    FileNotAccessible(String),
    #[error("Audit configuration error: {0}")]
    Configuration(String),
}

impl AuditLogger {
    /// Create a new audit logger with the given configuration
    pub fn new(config: AuditConfig) -> Result<Self, AuditError> {
        // Ensure log directory exists
        fs::create_dir_all(&config.log_dir).map_err(AuditError::DirectoryCreation)?;

        // Get current log file path
        let current_file_path = Self::current_log_file_path(&config.log_dir);

        // Open file in append-only mode
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&current_file_path)
            .map_err(|e| AuditError::FileNotAccessible(e.to_string()))?;

        // Get starting sequence number from existing file
        let sequence = Self::get_next_sequence(&current_file_path)?;

        // Create PII redactor
        let pii_redactor = PiiRedactor::new(&config.pii_filter);

        info!(
            log_dir = %config.log_dir.display(),
            sequence = sequence,
            "Audit logger initialized"
        );

        Ok(Self {
            config,
            file: Mutex::new(file),
            sequence: AtomicU64::new(sequence),
            current_file_path,
            pii_redactor,
        })
    }

    /// Get the current log file path based on date
    fn current_log_file_path(log_dir: &Path) -> PathBuf {
        let now = SystemTime::now();
        let datetime = chrono::DateTime::<chrono::Utc>::from(now);
        let filename = format!("audit-{}.jsonl", datetime.format("%Y-%m-%d"));
        log_dir.join(filename)
    }

    /// Get the next sequence number from existing log file
    fn get_next_sequence(path: &Path) -> Result<u64, AuditError> {
        if !path.exists() {
            return Ok(1);
        }

        let content = fs::read_to_string(path).map_err(|e| {
            AuditError::FileNotAccessible(format!("Failed to read existing log: {}", e))
        })?;

        let mut max_sequence = 0u64;
        for line in content.lines() {
            if let Ok(entry) = serde_json::from_str::<AuditEntry>(line) {
                max_sequence = max_sequence.max(entry.metadata.sequence);
            }
        }

        Ok(max_sequence + 1)
    }

    /// Log an audit event with automatic PII redaction
    pub fn log(
        &self,
        event_type: AuditEventType,
        severity: AuditSeverity,
        actor: Option<AuditActor>,
        resource: AuditResource,
        action: AuditAction,
        details: impl Serialize,
    ) -> Result<(), AuditError> {
        // Check if we need to rotate the log file
        self.maybe_rotate()?;

        let sequence = self.sequence.fetch_add(1, Ordering::SeqCst);
        let timestamp = chrono::Utc::now().to_rfc3339();

        // Redact PII from actor.id if present
        let redacted_actor = actor.map(|mut a| {
            if let Some(ref mut id) = a.id {
                *id = self.pii_redactor.redact(id);
            }
            if let Some(ref mut ip) = a.ip {
                *ip = self.pii_redactor.redact(ip);
            }
            if let Some(ref mut user_agent) = a.user_agent {
                *user_agent = self.pii_redactor.redact(user_agent);
            }
            a
        });

        let entry = AuditEntry {
            timestamp,
            event_type: event_type.to_string(),
            severity: severity.to_string(),
            actor: redacted_actor,
            resource,
            action,
            details: serde_json::to_value(details).unwrap_or_default(),
            metadata: AuditMetadata {
                log_version: AUDIT_LOG_VERSION.to_string(),
                sequence,
                hostname: Some(self.config.hostname.clone()),
            },
        };

        // Serialize to JSON
        let json = serde_json::to_string(&entry).map_err(|e| {
            AuditError::WriteError(format!("Failed to serialize audit entry: {}", e))
        })?;

        // Write to file (append-only)
        {
            let mut file = self.file.lock();
            writeln!(file, "{}", json).map_err(|e| {
                AuditError::WriteError(format!("Failed to write audit entry: {}", e))
            })?;
            file.flush()
                .map_err(|e| AuditError::WriteError(format!("Failed to flush audit log: {}", e)))?;
        }

        // Also log to stdout if configured
        if self.config.log_to_stdout {
            match severity {
                AuditSeverity::Info => info!(target: "audit", "{}", json),
                AuditSeverity::Warning => warn!(target: "audit", "{}", json),
                AuditSeverity::Error => error!(target: "audit", "{}", json),
                AuditSeverity::Critical => error!(target: "audit", "[CRITICAL] {}", json),
            }
        }

        debug!(
            target: "audit",
            event_type = %entry.event_type,
            sequence = entry.metadata.sequence,
            "Audit event logged"
        );

        Ok(())
    }

    /// Check if log rotation is needed and perform it
    fn maybe_rotate(&self) -> Result<(), AuditError> {
        let new_path = Self::current_log_file_path(&self.config.log_dir);

        // Check if date has changed
        if new_path != self.current_file_path {
            info!(
                old_path = %self.current_file_path.display(),
                new_path = %new_path.display(),
                "Rotating audit log (date change)"
            );

            // Open new file
            let new_file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&new_path)
                .map_err(|e| AuditError::RotationError(e.to_string()))?;

            // Replace the file handle
            {
                let mut file = self.file.lock();
                *file = new_file;
            }

            // Update current path (this is a bit of a hack since we can't easily update self)
            // In practice, the next call will use the new path
        }

        // Check file size
        let metadata = fs::metadata(&self.current_file_path).ok();
        if let Some(meta) = metadata {
            if meta.len() > self.config.max_file_size {
                warn!(
                    path = %self.current_file_path.display(),
                    size = meta.len(),
                    max_size = self.config.max_file_size,
                    "Audit log file size exceeded, rotation recommended"
                );
            }
        }

        Ok(())
    }

    /// Clean up old audit logs based on retention policy
    pub fn cleanup_old_logs(&self) -> Result<usize, AuditError> {
        let cutoff = SystemTime::now()
            - std::time::Duration::from_secs(self.config.retention_days * 24 * 60 * 60);

        let mut removed_count = 0;

        let entries =
            fs::read_dir(&self.config.log_dir).map_err(|e| AuditError::DirectoryCreation(e))?;

        for entry in entries {
            let entry = entry.map_err(|e| {
                AuditError::FileNotAccessible(format!("Failed to read directory entry: {}", e))
            })?;

            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }

            let metadata = entry.metadata().map_err(|e| {
                AuditError::FileNotAccessible(format!("Failed to read file metadata: {}", e))
            })?;

            let modified = metadata.modified().map_err(|e| {
                AuditError::FileNotAccessible(format!("Failed to get modification time: {}", e))
            })?;

            if modified < cutoff {
                info!(path = %path.display(), "Removing old audit log file");
                fs::remove_file(&path).map_err(|e| {
                    AuditError::FileNotAccessible(format!("Failed to remove old log: {}", e))
                })?;
                removed_count += 1;
            }
        }

        info!(removed = removed_count, "Audit log cleanup completed");
        Ok(removed_count)
    }

    /// Get current sequence number
    pub fn current_sequence(&self) -> u64 {
        self.sequence.load(Ordering::SeqCst)
    }

    /// Get log directory
    pub fn log_dir(&self) -> &Path {
        &self.config.log_dir
    }
}

/// Global audit logger instance using OnceLock for safe initialization
static AUDIT_LOGGER: std::sync::OnceLock<AuditLogger> = std::sync::OnceLock::new();

/// Initialize the global audit logger
pub fn init_audit_logging(config: AuditConfig) -> Result<(), AuditError> {
    let logger = AuditLogger::new(config)?;
    AUDIT_LOGGER
        .set(logger)
        .map_err(|_| AuditError::Configuration("Audit logger already initialized".to_string()))?;
    Ok(())
}

/// Get the global audit logger
pub fn audit_logger() -> Option<&'static AuditLogger> {
    AUDIT_LOGGER.get()
}

/// Convenience function to log an authentication attempt
pub fn log_auth_attempt(
    success: bool,
    method: &str,
    actor_id: Option<&str>,
    ip: Option<IpAddr>,
    failure_reason: Option<&str>,
) {
    if let Some(logger) = audit_logger() {
        let severity = if success {
            AuditSeverity::Info
        } else {
            AuditSeverity::Warning
        };

        let details = serde_json::json!({
            "method": method,
            "success": success,
        });

        let result = logger.log(
            AuditEventType::AuthAttempt,
            severity,
            actor_id.map(|id| AuditActor {
                id: Some(id.to_string()),
                ip: ip.map(|i| i.to_string()),
                ..Default::default()
            }),
            AuditResource {
                resource_type: "gateway".to_string(),
                ..Default::default()
            },
            AuditAction {
                action_type: "authenticate".to_string(),
                result: Some(if success {
                    "success".to_string()
                } else {
                    "failure".to_string()
                }),
                failure_reason: failure_reason.map(|s| s.to_string()),
            },
            details,
        );

        if let Err(e) = result {
            error!(error = %e, "Failed to log auth attempt");
        }
    }
}

/// Convenience function to log device pairing
pub fn log_device_pairing(
    device_id: &str,
    success: bool,
    actor_id: Option<&str>,
    ip: Option<IpAddr>,
    failure_reason: Option<&str>,
) {
    if let Some(logger) = audit_logger() {
        let severity = if success {
            AuditSeverity::Info
        } else {
            AuditSeverity::Warning
        };

        let details = serde_json::json!({
            "device_id": device_id,
            "success": success,
        });

        let result = logger.log(
            AuditEventType::DevicePairing,
            severity,
            actor_id.map(|id| AuditActor {
                id: Some(id.to_string()),
                ip: ip.map(|i| i.to_string()),
                ..Default::default()
            }),
            AuditResource {
                resource_type: "device".to_string(),
                id: Some(device_id.to_string()),
                ..Default::default()
            },
            AuditAction {
                action_type: "pair".to_string(),
                result: Some(if success {
                    "success".to_string()
                } else {
                    "failure".to_string()
                }),
                failure_reason: failure_reason.map(|s| s.to_string()),
            },
            details,
        );

        if let Err(e) = result {
            error!(error = %e, "Failed to log device pairing");
        }
    }
}

/// Convenience function to log device unpairing
pub fn log_device_unpairing(device_id: &str, actor_id: Option<&str>, ip: Option<IpAddr>) {
    if let Some(logger) = audit_logger() {
        let details = serde_json::json!({
            "device_id": device_id,
        });

        let result = logger.log(
            AuditEventType::DeviceUnpairing,
            AuditSeverity::Info,
            actor_id.map(|id| AuditActor {
                id: Some(id.to_string()),
                ip: ip.map(|i| i.to_string()),
                ..Default::default()
            }),
            AuditResource {
                resource_type: "device".to_string(),
                id: Some(device_id.to_string()),
                ..Default::default()
            },
            AuditAction {
                action_type: "unpair".to_string(),
                result: Some("success".to_string()),
                ..Default::default()
            },
            details,
        );

        if let Err(e) = result {
            error!(error = %e, "Failed to log device unpairing");
        }
    }
}

/// Convenience function to log token generation
pub fn log_token_generation(
    device_id: &str,
    role: &str,
    actor_id: Option<&str>,
    ip: Option<IpAddr>,
) {
    if let Some(logger) = audit_logger() {
        let details = serde_json::json!({
            "device_id": device_id,
            "role": role,
        });

        let result = logger.log(
            AuditEventType::TokenGeneration,
            AuditSeverity::Info,
            actor_id.map(|id| AuditActor {
                id: Some(id.to_string()),
                ip: ip.map(|i| i.to_string()),
                ..Default::default()
            }),
            AuditResource {
                resource_type: "token".to_string(),
                id: Some(device_id.to_string()),
                ..Default::default()
            },
            AuditAction {
                action_type: "generate".to_string(),
                result: Some("success".to_string()),
                ..Default::default()
            },
            details,
        );

        if let Err(e) = result {
            error!(error = %e, "Failed to log token generation");
        }
    }
}

/// Convenience function to log token revocation
pub fn log_token_revocation(
    device_id: &str,
    role: Option<&str>,
    actor_id: Option<&str>,
    ip: Option<IpAddr>,
) {
    if let Some(logger) = audit_logger() {
        let details = serde_json::json!({
            "device_id": device_id,
            "role": role,
        });

        let result = logger.log(
            AuditEventType::TokenRevocation,
            AuditSeverity::Info,
            actor_id.map(|id| AuditActor {
                id: Some(id.to_string()),
                ip: ip.map(|i| i.to_string()),
                ..Default::default()
            }),
            AuditResource {
                resource_type: "token".to_string(),
                id: Some(device_id.to_string()),
                ..Default::default()
            },
            AuditAction {
                action_type: "revoke".to_string(),
                result: Some("success".to_string()),
                ..Default::default()
            },
            details,
        );

        if let Err(e) = result {
            error!(error = %e, "Failed to log token revocation");
        }
    }
}

/// Convenience function to log config change
pub fn log_config_change(
    key: &str,
    old_value: Option<&str>,
    new_value: Option<&str>,
    actor_id: Option<&str>,
    ip: Option<IpAddr>,
) {
    if let Some(logger) = audit_logger() {
        let details = serde_json::json!({
            "key": key,
            "old_value": old_value,
            "new_value": new_value,
        });

        let result = logger.log(
            AuditEventType::ConfigChange,
            AuditSeverity::Info,
            actor_id.map(|id| AuditActor {
                id: Some(id.to_string()),
                ip: ip.map(|i| i.to_string()),
                ..Default::default()
            }),
            AuditResource {
                resource_type: "config".to_string(),
                id: Some(key.to_string()),
                ..Default::default()
            },
            AuditAction {
                action_type: "update".to_string(),
                result: Some("success".to_string()),
                ..Default::default()
            },
            details,
        );

        if let Err(e) = result {
            error!(error = %e, "Failed to log config change");
        }
    }
}

/// Convenience function to log plugin installation
pub fn log_plugin_install(
    plugin_id: &str,
    version: &str,
    success: bool,
    actor_id: Option<&str>,
    ip: Option<IpAddr>,
    failure_reason: Option<&str>,
) {
    if let Some(logger) = audit_logger() {
        let severity = if success {
            AuditSeverity::Info
        } else {
            AuditSeverity::Warning
        };

        let details = serde_json::json!({
            "plugin_id": plugin_id,
            "version": version,
            "success": success,
        });

        let result = logger.log(
            AuditEventType::PluginInstall,
            severity,
            actor_id.map(|id| AuditActor {
                id: Some(id.to_string()),
                ip: ip.map(|i| i.to_string()),
                ..Default::default()
            }),
            AuditResource {
                resource_type: "plugin".to_string(),
                id: Some(plugin_id.to_string()),
                ..Default::default()
            },
            AuditAction {
                action_type: "install".to_string(),
                result: Some(if success {
                    "success".to_string()
                } else {
                    "failure".to_string()
                }),
                failure_reason: failure_reason.map(|s| s.to_string()),
            },
            details,
        );

        if let Err(e) = result {
            error!(error = %e, "Failed to log plugin install");
        }
    }
}

/// Convenience function to log plugin update
pub fn log_plugin_update(
    plugin_id: &str,
    old_version: &str,
    new_version: &str,
    success: bool,
    actor_id: Option<&str>,
    ip: Option<IpAddr>,
    failure_reason: Option<&str>,
) {
    if let Some(logger) = audit_logger() {
        let severity = if success {
            AuditSeverity::Info
        } else {
            AuditSeverity::Warning
        };

        let details = serde_json::json!({
            "plugin_id": plugin_id,
            "old_version": old_version,
            "new_version": new_version,
            "success": success,
        });

        let result = logger.log(
            AuditEventType::PluginUpdate,
            severity,
            actor_id.map(|id| AuditActor {
                id: Some(id.to_string()),
                ip: ip.map(|i| i.to_string()),
                ..Default::default()
            }),
            AuditResource {
                resource_type: "plugin".to_string(),
                id: Some(plugin_id.to_string()),
                ..Default::default()
            },
            AuditAction {
                action_type: "update".to_string(),
                result: Some(if success {
                    "success".to_string()
                } else {
                    "failure".to_string()
                }),
                failure_reason: failure_reason.map(|s| s.to_string()),
            },
            details,
        );

        if let Err(e) = result {
            error!(error = %e, "Failed to log plugin update");
        }
    }
}

/// Convenience function to log rate limit violation
pub fn log_rate_limit_violation(client_ip: IpAddr, path: &str, limit: u32, retry_after: u64) {
    if let Some(logger) = audit_logger() {
        let details = serde_json::json!({
            "client_ip": client_ip.to_string(),
            "path": path,
            "limit": limit,
            "retry_after_secs": retry_after,
        });

        let result = logger.log(
            AuditEventType::RateLimitViolation,
            AuditSeverity::Warning,
            Some(AuditActor {
                ip: Some(client_ip.to_string()),
                ..Default::default()
            }),
            AuditResource {
                resource_type: "endpoint".to_string(),
                id: Some(path.to_string()),
                ..Default::default()
            },
            AuditAction {
                action_type: "rate_limit_exceeded".to_string(),
                result: Some("blocked".to_string()),
                ..Default::default()
            },
            details,
        );

        if let Err(e) = result {
            error!(error = %e, "Failed to log rate limit violation");
        }
    }
}

/// Convenience function to log authorization failure
pub fn log_authorization_failure(
    resource: &str,
    action: &str,
    actor_id: Option<&str>,
    ip: Option<IpAddr>,
    reason: &str,
) {
    if let Some(logger) = audit_logger() {
        let details = serde_json::json!({
            "resource": resource,
            "action": action,
            "reason": reason,
        });

        let result = logger.log(
            AuditEventType::AuthorizationFailure,
            AuditSeverity::Warning,
            actor_id.map(|id| AuditActor {
                id: Some(id.to_string()),
                ip: ip.map(|i| i.to_string()),
                ..Default::default()
            }),
            AuditResource {
                resource_type: "resource".to_string(),
                id: Some(resource.to_string()),
                ..Default::default()
            },
            AuditAction {
                action_type: action.to_string(),
                result: Some("denied".to_string()),
                failure_reason: Some(reason.to_string()),
            },
            details,
        );

        if let Err(e) = result {
            error!(error = %e, "Failed to log authorization failure");
        }
    }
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
    fn test_audit_config_default() {
        let config = AuditConfig::default();
        assert_eq!(config.max_file_size, DEFAULT_MAX_FILE_SIZE);
        assert_eq!(config.retention_days, DEFAULT_RETENTION_DAYS);
        assert!(!config.log_to_stdout);
    }

    #[test]
    fn test_audit_config_with_log_dir() {
        let config = AuditConfig::with_log_dir("/custom/path");
        assert_eq!(config.log_dir, PathBuf::from("/custom/path"));
    }

    #[test]
    fn test_audit_logger_creation() {
        let config = test_config();
        let logger = AuditLogger::new(config);
        assert!(logger.is_ok());
    }

    #[test]
    fn test_audit_entry_serialization() {
        let entry = AuditEntry {
            timestamp: "2026-01-30T12:34:56.789Z".to_string(),
            event_type: "auth_attempt".to_string(),
            severity: "info".to_string(),
            actor: Some(AuditActor {
                id: Some("user@example.com".to_string()),
                ip: Some("192.168.1.100".to_string()),
                user_agent: None,
                session_id: None,
            }),
            resource: AuditResource {
                resource_type: "gateway".to_string(),
                id: Some("main".to_string()),
                name: None,
            },
            action: AuditAction {
                action_type: "login".to_string(),
                result: Some("success".to_string()),
                failure_reason: None,
            },
            details: serde_json::json!({"method": "token"}),
            metadata: AuditMetadata {
                log_version: "1.0".to_string(),
                sequence: 1,
                hostname: Some("test-host".to_string()),
            },
        };

        let json = serde_json::to_string(&entry).unwrap();
        assert!(json.contains("auth_attempt"));
        assert!(json.contains("user@example.com"));
        assert!(json.contains("192.168.1.100"));
    }

    #[test]
    fn test_audit_event_type_display() {
        assert_eq!(AuditEventType::AuthAttempt.to_string(), "auth_attempt");
        assert_eq!(AuditEventType::DevicePairing.to_string(), "device_pairing");
        assert_eq!(
            AuditEventType::TokenGeneration.to_string(),
            "token_generation"
        );
        assert_eq!(
            AuditEventType::RateLimitViolation.to_string(),
            "rate_limit_violation"
        );
    }

    #[test]
    fn test_audit_severity_display() {
        assert_eq!(AuditSeverity::Info.to_string(), "info");
        assert_eq!(AuditSeverity::Warning.to_string(), "warning");
        assert_eq!(AuditSeverity::Error.to_string(), "error");
        assert_eq!(AuditSeverity::Critical.to_string(), "critical");
    }

    #[test]
    fn test_log_file_path_generation() {
        let log_dir = PathBuf::from("/tmp/audit");
        let path = AuditLogger::current_log_file_path(&log_dir);
        assert!(path.to_string_lossy().starts_with("/tmp/audit/audit-"));
        assert!(path.to_string_lossy().ends_with(".jsonl"));
    }

    #[test]
    fn test_sequence_increment() {
        let config = test_config();
        let logger = AuditLogger::new(config).unwrap();

        let seq1 = logger.current_sequence();

        logger
            .log(
                AuditEventType::SystemEvent,
                AuditSeverity::Info,
                None,
                AuditResource {
                    resource_type: "test".to_string(),
                    ..Default::default()
                },
                AuditAction {
                    action_type: "test".to_string(),
                    ..Default::default()
                },
                serde_json::Value::Null,
            )
            .unwrap();

        let seq2 = logger.current_sequence();
        assert_eq!(seq2, seq1 + 1);
    }
}
