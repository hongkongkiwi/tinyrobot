//! Storage backend for audit logs.
//!
//! Provides different storage implementations for audit entries,
//! including JSONL file storage.

use super::{AuditEntry, AuditLogError};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

/// Trait for audit storage backends.
pub trait AuditStorage: Send + Sync {
    /// Append an audit entry to storage.
    fn append(&mut self, entry: &AuditEntry) -> Result<(), AuditLogError>;

    /// Read all entries from storage.
    fn read_all(&self) -> Result<Vec<AuditEntry>, AuditLogError>;

    /// Read entries matching a filter.
    fn query(
        &self,
        filter: Box<dyn Fn(&AuditEntry) -> bool + Send + Sync>,
    ) -> Result<Vec<AuditEntry>, AuditLogError>;

    /// Get the count of entries.
    fn len(&self) -> Result<u64, AuditLogError>;

    /// Check if storage is empty.
    fn is_empty(&self) -> Result<bool, AuditLogError>;
}

/// JSONL (JSON Lines) file-based audit storage.
///
/// Entries are stored one per line in a JSONL format,
/// which is append-friendly and easy to parse.
pub struct JsonlAuditStorage {
    current_file: PathBuf,
    file: Option<File>,
    current_date: chrono::NaiveDate,
}

impl JsonlAuditStorage {
    /// Create a new JSONL storage backend.
    pub fn new(log_dir: &Path) -> Result<Self, AuditLogError> {
        let current_date = chrono::Utc::now().date_naive();
        let current_file = Self::current_log_file_path(log_dir, current_date);

        // Ensure parent directory exists
        if let Some(parent) = current_file.parent() {
            fs::create_dir_all(parent).map_err(AuditLogError::DirectoryCreation)?;
        }

        // Open file in append mode (create if not exists)
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&current_file)
            .map_err(|e| AuditLogError::WriteError(e.to_string()))?;

        Ok(Self {
            current_file,
            file: Some(file),
            current_date,
        })
    }

    /// Get the log file path for a given date.
    fn current_log_file_path(log_dir: &Path, date: chrono::NaiveDate) -> PathBuf {
        let filename = format!("audit-{}.jsonl", date.format("%Y-%m-%d"));
        log_dir.join(filename)
    }

    /// Check if we need to rotate to a new file.
    fn check_rotation(&mut self, log_dir: &Path) -> Result<(), AuditLogError> {
        let today = chrono::Utc::now().date_naive();

        if today != self.current_date {
            // Open new file for the new date
            let new_file_path = Self::current_log_file_path(log_dir, today);

            let new_file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&new_file_path)
                .map_err(|e| AuditLogError::RotationError(e.to_string()))?;

            self.file = Some(new_file);
            self.current_file = new_file_path;
            self.current_date = today;
        }

        Ok(())
    }
}

impl AuditStorage for JsonlAuditStorage {
    fn append(&mut self, entry: &AuditEntry) -> Result<(), AuditLogError> {
        // Check for date-based rotation
        let log_dir = self
            .current_file
            .parent()
            .unwrap_or(Path::new("."))
            .to_path_buf();
        self.check_rotation(&log_dir)?;

        // Serialize entry to JSON
        let json =
            serde_json::to_string(entry).map_err(|e| AuditLogError::WriteError(e.to_string()))?;

        // Write to file
        if let Some(ref mut file) = self.file {
            writeln!(file, "{}", json).map_err(|e| AuditLogError::WriteError(e.to_string()))?;
            file.flush()
                .map_err(|e| AuditLogError::WriteError(e.to_string()))?;
        }

        Ok(())
    }

    fn read_all(&self) -> Result<Vec<AuditEntry>, AuditLogError> {
        let mut entries = Vec::new();

        if !self.current_file.exists() {
            return Ok(entries);
        }

        let file =
            File::open(&self.current_file).map_err(|e| AuditLogError::ReadError(e.to_string()))?;
        let reader = BufReader::new(file);

        for line in reader.lines() {
            let line = line.map_err(|e| AuditLogError::ReadError(e.to_string()))?;
            let entry: AuditEntry = serde_json::from_str(&line)
                .map_err(|e| AuditLogError::InvalidEntry(e.to_string()))?;
            entries.push(entry);
        }

        Ok(entries)
    }

    fn query(
        &self,
        filter: Box<dyn Fn(&AuditEntry) -> bool + Send + Sync>,
    ) -> Result<Vec<AuditEntry>, AuditLogError> {
        let all = self.read_all()?;
        Ok(all.into_iter().filter(|e| filter(e)).collect())
    }

    fn len(&self) -> Result<u64, AuditLogError> {
        let all = self.read_all()?;
        Ok(all.len() as u64)
    }

    fn is_empty(&self) -> Result<bool, AuditLogError> {
        Ok(self.len()? == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{AuditEntry, SessionId, TokenUsage, UserId};
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_jsonl_storage_creation() {
        let temp_dir = TempDir::new().unwrap();
        let storage = JsonlAuditStorage::new(temp_dir.path());
        assert!(storage.is_ok());
    }

    #[test]
    fn test_jsonl_storage_append() {
        let temp_dir = TempDir::new().unwrap();
        let mut storage = JsonlAuditStorage::new(temp_dir.path()).unwrap();

        let entry = AuditEntry {
            timestamp: chrono::Utc::now(),
            session_id: SessionId("test-session".to_string()),
            user_id: Some(UserId("test-user".to_string())),
            channel: None,
            input_hash: "sha256:test".to_string(),
            output_hash: "sha256:test".to_string(),
            input_length: 10,
            output_length: 20,
            tools_executed: vec![],
            token_usage: TokenUsage::default(),
            duration_ms: 100,
            errors: vec![],
            metadata: super::super::AuditMetadata::default(),
            sequence: 1,
        };

        let result = storage.append(&entry);
        assert!(result.is_ok());
    }

    #[test]
    fn test_jsonl_storage_read_all() {
        let temp_dir = TempDir::new().unwrap();
        let mut storage = JsonlAuditStorage::new(temp_dir.path()).unwrap();

        // Append some entries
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
                metadata: super::super::AuditMetadata::default(),
                sequence: i as u64,
            };
            storage.append(&entry).unwrap();
        }

        let entries = storage.read_all().unwrap();
        assert_eq!(entries.len(), 3);
    }

    #[test]
    fn test_jsonl_storage_query() {
        let temp_dir = TempDir::new().unwrap();
        let mut storage = JsonlAuditStorage::new(temp_dir.path()).unwrap();

        // Append entries with different session IDs
        for i in 0..5 {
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
                errors: vec![],
                metadata: super::super::AuditMetadata::default(),
                sequence: i as u64,
            };
            storage.append(&entry).unwrap();
        }

        // Query for session-0
        let entries = storage
            .query(Box::new(|e| e.session_id.0 == "session-0"))
            .unwrap();
        assert_eq!(entries.len(), 3);
    }

    #[test]
    fn test_jsonl_storage_len() {
        let temp_dir = TempDir::new().unwrap();
        let mut storage = JsonlAuditStorage::new(temp_dir.path()).unwrap();

        assert_eq!(storage.len().unwrap(), 0);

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
                metadata: super::super::AuditMetadata::default(),
                sequence: i as u64,
            };
            storage.append(&entry).unwrap();
        }

        assert_eq!(storage.len().unwrap(), 3);
    }

    #[test]
    fn test_jsonl_storage_is_empty() {
        let temp_dir = TempDir::new().unwrap();
        let storage = JsonlAuditStorage::new(temp_dir.path()).unwrap();

        assert!(storage.is_empty().unwrap());

        let mut storage = JsonlAuditStorage::new(temp_dir.path()).unwrap();
        let entry = AuditEntry {
            timestamp: chrono::Utc::now(),
            session_id: SessionId("test".to_string()),
            user_id: None,
            channel: None,
            input_hash: "sha256:test".to_string(),
            output_hash: "sha256:test".to_string(),
            input_length: 10,
            output_length: 20,
            tools_executed: vec![],
            token_usage: TokenUsage::default(),
            duration_ms: 100,
            errors: vec![],
            metadata: super::super::AuditMetadata::default(),
            sequence: 1,
        };
        storage.append(&entry).unwrap();

        assert!(!storage.is_empty().unwrap());
    }
}
