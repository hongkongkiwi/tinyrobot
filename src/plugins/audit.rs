//! Plugin Audit Logging
//!
//! Records all plugin operations for security, compliance, and debugging.
//! Provides structured logging of plugin lifecycle, capability usage, and errors.

use chrono::{DateTime, Utc};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::fmt::Debug;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use thiserror::Error;

/// Audit event severity levels
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditSeverity {
    /// Informational events
    #[default]
    Info,
    /// Warning conditions
    Warning,
    /// Error conditions
    Error,
    /// Security-related events
    Security,
}

/// Types of audit events
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditEventType {
    /// Plugin was installed
    #[default]
    Install,
    /// Plugin was uninstalled
    Uninstall,
    /// Plugin was loaded
    Load,
    /// Plugin was unloaded
    Unload,
    /// Plugin was reloaded
    Reload,
    /// Plugin signature verified
    SignatureVerified,
    /// Plugin signature verification failed
    SignatureVerificationFailed,
    /// Capability was used
    CapabilityUsed,
    /// Capability access denied
    CapabilityDenied,
    /// HTTP request made by plugin
    HttpRequest,
    /// Credential was accessed
    CredentialAccess,
    /// Credential access denied
    CredentialDenied,
    /// Configuration was read
    ConfigRead,
    /// Configuration write attempted
    ConfigWrite,
    /// File operation performed
    FileOperation,
    /// File operation denied
    FileOperationDenied,
    /// Database operation performed
    DatabaseOperation,
    /// Database operation denied
    DatabaseOperationDenied,
    /// Process was spawned
    ProcessSpawn,
    /// Process spawn denied
    ProcessSpawnDenied,
    /// Error occurred in plugin
    PluginError,
    /// Rate limit exceeded
    RateLimitExceeded,
    /// Resource limit exceeded
    ResourceLimitExceeded,
    /// Custom event from plugin
    Custom,
}

/// Audit event structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    /// Unique event ID
    pub id: String,
    /// Timestamp of the event
    pub timestamp: DateTime<Utc>,
    /// Plugin ID that triggered the event
    pub plugin_id: String,
    /// Type of event
    pub event_type: AuditEventType,
    /// Severity level
    pub severity: AuditSeverity,
    /// Human-readable message
    pub message: String,
    /// Additional details (JSON)
    pub details: Option<serde_json::Value>,
    /// Source IP if applicable
    pub source_ip: Option<String>,
    /// Request ID if applicable
    pub request_id: Option<String>,
    /// Duration in milliseconds if applicable
    pub duration_ms: Option<u64>,
    /// Success/failure status
    pub success: bool,
    /// Error message if applicable
    pub error_message: Option<String>,
}

/// Audit event builder
#[derive(Debug, Default)]
pub struct AuditEventBuilder {
    plugin_id: String,
    event_type: AuditEventType,
    severity: AuditSeverity,
    message: String,
    details: Option<serde_json::Value>,
    source_ip: Option<String>,
    request_id: Option<String>,
    duration_ms: Option<u64>,
    success: bool,
    error_message: Option<String>,
}

impl AuditEventBuilder {
    pub fn new(plugin_id: &str, event_type: AuditEventType) -> Self {
        Self {
            plugin_id: plugin_id.to_string(),
            event_type,
            severity: AuditSeverity::Info,
            message: String::new(),
            details: None,
            source_ip: None,
            request_id: None,
            duration_ms: None,
            success: true,
            error_message: None,
        }
    }

    pub fn severity(mut self, severity: AuditSeverity) -> Self {
        self.severity = severity;
        self
    }

    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = message.into();
        self
    }

    pub fn details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }

    pub fn source_ip(mut self, ip: &str) -> Self {
        self.source_ip = Some(ip.to_string());
        self
    }

    pub fn request_id(mut self, id: &str) -> Self {
        self.request_id = Some(id.to_string());
        self
    }

    pub fn duration(mut self, ms: u64) -> Self {
        self.duration_ms = Some(ms);
        self
    }

    pub fn success(mut self, success: bool) -> Self {
        self.success = success;
        self
    }

    pub fn error(mut self, error: &str) -> Self {
        self.error_message = Some(error.to_string());
        self.success = false;
        self.severity = AuditSeverity::Error;
        self
    }

    pub fn build(self) -> AuditEvent {
        AuditEvent {
            id: uuid::Uuid::new_v4().to_string(),
            timestamp: Utc::now(),
            plugin_id: self.plugin_id,
            event_type: self.event_type,
            severity: self.severity,
            message: self.message,
            details: self.details,
            source_ip: self.source_ip,
            request_id: self.request_id,
            duration_ms: self.duration_ms,
            success: self.success,
            error_message: self.error_message,
        }
    }
}

/// Audit logging configuration
#[derive(Debug, Clone)]
pub struct AuditConfig {
    /// Enable audit logging
    pub enabled: bool,
    /// Log directory
    pub log_dir: PathBuf,
    /// Maximum log file size in bytes
    pub max_file_size: u64,
    /// Maximum number of log files to retain
    pub retention_count: u32,
    /// Events to exclude from logging
    pub excluded_events: Vec<AuditEventType>,
    /// Minimum severity to log
    pub min_severity: AuditSeverity,
}

impl Default for AuditConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            log_dir: PathBuf::from("logs/audit"),
            max_file_size: 10 * 1024 * 1024, // 10MB
            retention_count: 10,
            excluded_events: vec![], // Log everything by default
            min_severity: AuditSeverity::Info,
        }
    }
}

/// Audit logging errors
#[derive(Error, Debug)]
pub enum AuditError {
    #[error("Failed to create log directory: {0}")]
    LogDirectoryError(String),

    #[error("Failed to write audit log: {0}")]
    WriteError(String),

    #[error("Log file rotation failed: {0}")]
    RotationError(String),
}

/// Audit logger for plugins
pub struct AuditLogger {
    /// Configuration
    config: RwLock<AuditConfig>,
    /// In-memory event buffer
    events: RwLock<Vec<Arc<AuditEvent>>>,
    /// Event subscribers
    subscribers: RwLock<Vec<Arc<dyn AuditSubscriber + Send + Sync>>>,
    /// Current log file path
    current_log_file: RwLock<PathBuf>,
    /// Current log file size
    current_log_size: AtomicU64,
}

impl std::fmt::Debug for AuditLogger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuditLogger")
            .field("config", &self.config)
            .field("events_count", &self.events.read().len())
            .field("subscribers_count", &self.subscribers.read().len())
            .finish()
    }
}

impl AuditLogger {
    /// Create a new audit logger
    pub fn new(config: AuditConfig) -> Result<Self, AuditError> {
        // Ensure log directory exists
        if config.enabled && !config.log_dir.exists() {
            std::fs::create_dir_all(&config.log_dir)
                .map_err(|e| AuditError::LogDirectoryError(e.to_string()))?;
        }

        Ok(Self {
            config: RwLock::new(config),
            events: RwLock::new(Vec::new()),
            subscribers: RwLock::new(Vec::new()),
            current_log_file: RwLock::new(PathBuf::new()),
            current_log_size: AtomicU64::new(0),
        })
    }

    /// Log an audit event
    pub fn log(&self, event: AuditEvent) {
        let config = self.config.read();

        // Check if logging is enabled
        if !config.enabled {
            return;
        }

        // Check if event type is excluded
        if config.excluded_events.contains(&event.event_type) {
            return;
        }

        // Check severity threshold
        if event.severity < config.min_severity {
            return;
        }

        let arc_event = Arc::new(event);

        // Store in memory buffer
        {
            let mut events = self.events.write();
            events.push(arc_event.clone());

            // Keep buffer limited (last 1000 events)
            if events.len() > 1000 {
                let to_remove = events.len() - 1000;
                events.drain(0..to_remove);
            }
        }

        // Write to log file
        if !config.log_dir.as_os_str().is_empty() {
            self.write_to_file(&arc_event);
        }

        // Notify subscribers
        self.notify_subscribers(&arc_event);
    }

    /// Create an audit event and log it
    pub fn log_event<F>(&self, f: F)
    where
        F: FnOnce(AuditEventBuilder) -> AuditEventBuilder,
    {
        let builder = f(AuditEventBuilder::new("", AuditEventType::Custom));
        self.log(builder.build());
    }

    /// Log plugin installation
    pub fn log_install(&self, plugin_id: &str, version: &str, success: bool, error: Option<&str>) {
        let event = AuditEventBuilder::new(plugin_id, AuditEventType::Install)
            .message(format!("Plugin installed: {} v{}", plugin_id, version))
            .success(success)
            .error(error.unwrap_or(""))
            .build();
        self.log(event);
    }

    /// Log plugin load
    pub fn log_load(&self, plugin_id: &str, version: &str) {
        let event = AuditEventBuilder::new(plugin_id, AuditEventType::Load)
            .message(format!("Plugin loaded: {} v{}", plugin_id, version))
            .build();
        self.log(event);
    }

    /// Log plugin unload
    pub fn log_unload(&self, plugin_id: &str, reason: &str) {
        let event = AuditEventBuilder::new(plugin_id, AuditEventType::Unload)
            .message(format!("Plugin unloaded: {} ({})", plugin_id, reason))
            .build();
        self.log(event);
    }

    /// Log capability usage
    pub fn log_capability(&self, plugin_id: &str, capability: &str, success: bool) {
        let event = AuditEventBuilder::new(plugin_id, AuditEventType::CapabilityUsed)
            .message(format!("Capability used: {}", capability))
            .details(json!({ "capability": capability }))
            .success(success)
            .build();
        self.log(event);
    }

    /// Log capability denial
    pub fn log_capability_denied(&self, plugin_id: &str, capability: &str, reason: &str) {
        let event = AuditEventBuilder::new(plugin_id, AuditEventType::CapabilityDenied)
            .severity(AuditSeverity::Security)
            .message(format!("Capability denied: {} - {}", capability, reason))
            .details(json!({
                "capability": capability,
                "reason": reason
            }))
            .success(false)
            .error(reason)
            .build();
        self.log(event);
    }

    /// Log HTTP request
    pub fn log_http_request(
        &self,
        plugin_id: &str,
        method: &str,
        url: &str,
        status_code: u16,
        duration_ms: u64,
    ) {
        let success = status_code < 400;
        let event = AuditEventBuilder::new(plugin_id, AuditEventType::HttpRequest)
            .message(format!("HTTP {} {} -> {}", method, url, status_code))
            .details(json!({
                "method": method,
                "url": url,
                "status_code": status_code
            }))
            .duration(duration_ms)
            .success(success)
            .build();
        self.log(event);
    }

    /// Log credential access
    pub fn log_credential_access(&self, plugin_id: &str, key: &str, success: bool) {
        let event = AuditEventBuilder::new(plugin_id, AuditEventType::CredentialAccess)
            .message(if success {
                format!("Credential accessed: {}", key)
            } else {
                format!("Credential access denied: {}", key)
            })
            .details(json!({ "key_prefix": format!("{}:", plugin_id) }))
            .success(success)
            .build();
        self.log(event);
    }

    /// Log error
    pub fn log_error(&self, plugin_id: &str, error: &str, context: &str) {
        let event = AuditEventBuilder::new(plugin_id, AuditEventType::PluginError)
            .severity(AuditSeverity::Error)
            .message(format!("Plugin error: {} - {}", context, error))
            .details(json!({ "context": context, "error": error }))
            .success(false)
            .error(error)
            .build();
        self.log(event);
    }

    /// Log rate limit exceeded
    pub fn log_rate_limit(&self, plugin_id: &str, limit_type: &str, current: u64, max: u64) {
        let event = AuditEventBuilder::new(plugin_id, AuditEventType::RateLimitExceeded)
            .severity(AuditSeverity::Warning)
            .message(format!(
                "Rate limit exceeded: {} ({}/min)",
                limit_type, current
            ))
            .details(json!({
                "limit_type": limit_type,
                "current": current,
                "maximum": max
            }))
            .success(false)
            .build();
        self.log(event);
    }

    /// Write event to log file
    fn write_to_file(&self, event: &AuditEvent) {
        // Simple JSON line format
        let line = serde_json::to_string(&event).unwrap_or_default();
        let line = line + "\n";

        let mut size = self.current_log_size.load(Ordering::SeqCst);

        let file_path = {
            let current = self.current_log_file.read();
            current.clone()
        };

        // Check if we need to rotate
        if size >= self.config.read().max_file_size || file_path.as_os_str().is_empty() {
            if let Err(e) = self.rotate_log_file() {
                tracing::error!("Failed to rotate audit log: {}", e);
                return;
            }
            size = 0;
        }

        // Write to file
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file_path)
        {
            if let Ok(_) = file.write_all(line.as_bytes()) {
                size += line.len() as u64;
                self.current_log_size.store(size, Ordering::SeqCst);
            }
        }
    }

    /// Rotate log file
    fn rotate_log_file(&self) -> Result<(), AuditError> {
        let config = self.config.read();

        // Generate new log file path with timestamp
        let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S");
        let new_path = config.log_dir.join(format!("audit_{}.log", timestamp));

        // Close current file (implicit when we open new one)
        self.current_log_file.write().clone_from(&new_path);
        self.current_log_size.store(0, Ordering::SeqCst);

        // Clean up old log files
        if let Ok(entries) = std::fs::read_dir(&config.log_dir) {
            let mut files: Vec<(PathBuf, std::time::SystemTime)> = entries
                .filter_map(|e| e.ok())
                .filter(|e| {
                    e.path()
                        .extension()
                        .map(|ext| ext == "log")
                        .unwrap_or(false)
                })
                .filter_map(|e| {
                    e.metadata().ok().map(|m| {
                        (
                            e.path(),
                            m.modified()
                                .unwrap_or_else(|_| std::time::SystemTime::UNIX_EPOCH),
                        )
                    })
                })
                .collect();

            files.sort_by_key(|(_, t)| std::cmp::Reverse(*t));

            // Remove old files beyond retention count
            for (path, _) in files.into_iter().skip(config.retention_count as usize) {
                let _ = std::fs::remove_file(&path);
            }
        }

        Ok(())
    }

    /// Subscribe to audit events
    pub fn subscribe(&self, subscriber: Arc<dyn AuditSubscriber + Send + Sync>) {
        self.subscribers.write().push(subscriber);
    }

    /// Notify all subscribers
    fn notify_subscribers(&self, event: &Arc<AuditEvent>) {
        let subscribers = self.subscribers.read();
        for subscriber in subscribers.iter() {
            subscriber.on_audit_event(event);
        }
    }

    /// Get recent events
    pub fn get_recent_events(&self, limit: usize) -> Vec<Arc<AuditEvent>> {
        let events = self.events.read();
        events.iter().rev().take(limit).cloned().collect()
    }

    /// Get events for a specific plugin
    pub fn get_events_for_plugin(&self, plugin_id: &str, limit: usize) -> Vec<Arc<AuditEvent>> {
        let events = self.events.read();
        events
            .iter()
            .filter(|e| e.plugin_id == plugin_id)
            .rev()
            .take(limit)
            .cloned()
            .collect()
    }

    /// Query events by type
    pub fn get_events_by_type(
        &self,
        event_type: AuditEventType,
        limit: usize,
    ) -> Vec<Arc<AuditEvent>> {
        let events = self.events.read();
        events
            .iter()
            .filter(|e| e.event_type == event_type)
            .rev()
            .take(limit)
            .cloned()
            .collect()
    }

    /// Get event statistics
    pub fn get_stats(&self) -> AuditStats {
        let events = self.events.read();
        let mut stats = AuditStats::default();

        for event in events.iter() {
            match event.event_type {
                AuditEventType::Install => stats.installs += 1,
                AuditEventType::Uninstall => stats.uninstalls += 1,
                AuditEventType::Load => stats.loads += 1,
                AuditEventType::Unload => stats.unloads += 1,
                AuditEventType::Reload => stats.reloads += 1,
                AuditEventType::PluginError => stats.errors += 1,
                AuditEventType::RateLimitExceeded => stats.rate_limits += 1,
                AuditEventType::CapabilityDenied => stats.capability_denials += 1,
                AuditEventType::CredentialDenied => stats.credential_denials += 1,
                _ => stats.other += 1,
            }

            if !event.success {
                stats.failures += 1;
            }
        }

        stats
    }
}

/// Trait for audit event subscribers
pub trait AuditSubscriber {
    fn on_audit_event(&self, event: &Arc<AuditEvent>);
}

/// Audit statistics
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct AuditStats {
    pub installs: u64,
    pub uninstalls: u64,
    pub loads: u64,
    pub unloads: u64,
    pub reloads: u64,
    pub errors: u64,
    pub rate_limits: u64,
    pub capability_denials: u64,
    pub credential_denials: u64,
    pub other: u64,
    pub failures: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_audit_event_builder() {
        let event = AuditEventBuilder::new("test-plugin", AuditEventType::Load)
            .message("Test message")
            .severity(AuditSeverity::Warning)
            .success(false)
            .error("Test error")
            .build();

        assert_eq!(event.plugin_id, "test-plugin");
        assert_eq!(event.event_type, AuditEventType::Load);
        assert_eq!(event.severity, AuditSeverity::Warning);
        assert!(!event.success);
        assert!(event.error_message.is_some());
    }

    #[test]
    fn test_audit_logger() {
        let temp_dir = tempdir().unwrap();
        let config = AuditConfig {
            log_dir: temp_dir.path().to_path_buf(),
            enabled: true,
            ..Default::default()
        };

        let logger = AuditLogger::new(config).unwrap();

        logger.log_load("test-plugin", "1.0.0");
        logger.log_error("test-plugin", "Test error", "context");

        let events = logger.get_recent_events(10);
        assert!(events.len() >= 2);
        assert!(events.iter().any(|e| e.event_type == AuditEventType::Load));
        assert!(events
            .iter()
            .any(|e| e.event_type == AuditEventType::PluginError));
    }

    #[test]
    fn test_get_events_for_plugin() {
        let temp_dir = tempdir().unwrap();
        let config = AuditConfig {
            log_dir: temp_dir.path().to_path_buf(),
            enabled: true,
            ..Default::default()
        };

        let logger = AuditLogger::new(config).unwrap();

        logger.log_load("plugin-a", "1.0.0");
        logger.log_load("plugin-b", "1.0.0");
        logger.log_error("plugin-a", "error", "context");

        let events = logger.get_events_for_plugin("plugin-a", 10);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn test_audit_stats() {
        let temp_dir = tempdir().unwrap();
        let config = AuditConfig {
            log_dir: temp_dir.path().to_path_buf(),
            enabled: true,
            ..Default::default()
        };

        let logger = AuditLogger::new(config).unwrap();

        logger.log_load("plugin-a", "1.0.0");
        logger.log_load("plugin-b", "1.0.0");
        logger.log_error("plugin-a", "error", "context");

        let stats = logger.get_stats();
        assert_eq!(stats.loads, 2);
        assert_eq!(stats.errors, 1);
    }
}
