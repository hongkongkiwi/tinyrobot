//! Session retention — automatic cleanup of expired sessions.
//!
//! Manages session lifecycle with configurable retention policies including
//! max age, max count per user, and optional archiving before deletion.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime};

/// Retention policy configuration.
#[derive(Debug, Clone)]
pub struct RetentionPolicy {
    /// Maximum age of sessions in days (0 = no limit).
    pub max_age_days: u32,
    /// Maximum number of sessions per user (0 = no limit).
    pub max_sessions_per_user: u32,
    /// Whether to archive sessions before deletion.
    pub archive_before_delete: bool,
    /// Path to archive directory (if archiving enabled).
    pub archive_path: Option<std::path::PathBuf>,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            max_age_days: 30,
            max_sessions_per_user: 100,
            archive_before_delete: false,
            archive_path: None,
        }
    }
}

/// Session retention manager.
pub struct SessionRetention {
    policy: RetentionPolicy,
}

/// Information about a cleanup run.
#[derive(Debug, Clone)]
pub struct CleanupResult {
    /// Number of sessions deleted.
    pub deleted: usize,
    /// Number of sessions archived.
    pub archived: usize,
    /// Number of sessions that failed to process.
    pub errors: usize,
}

impl SessionRetention {
    /// Create a new retention manager with the given policy.
    pub fn new(policy: RetentionPolicy) -> Self {
        Self { policy }
    }

    /// Get the current policy.
    pub fn policy(&self) -> &RetentionPolicy {
        &self.policy
    }

    /// Check if a session should be retained based on age.
    pub fn should_retain_by_age(&self, created_at: SystemTime) -> bool {
        if self.policy.max_age_days == 0 {
            return true;
        }
        let max_age = Duration::from_secs(self.policy.max_age_days as u64 * 24 * 60 * 60);
        let now = SystemTime::now();
        now.duration_since(created_at)
            .map(|age| age <= max_age)
            .unwrap_or(true) // If clock skew, retain
    }

    /// Calculate which sessions to keep when exceeding max per user.
    pub fn select_sessions_to_keep(
        &self,
        sessions: &[(String, SystemTime)], // (id, created_at)
    ) -> Vec<String> {
        if self.policy.max_sessions_per_user == 0 {
            return sessions.iter().map(|(id, _)| id.clone()).collect();
        }

        let max = self.policy.max_sessions_per_user as usize;
        if sessions.len() <= max {
            return sessions.iter().map(|(id, _)| id.clone()).collect();
        }

        // Sort by creation time (newest first) and take the max allowed
        let mut sorted: Vec<_> = sessions.to_vec();
        sorted.sort_by(|a, b| b.1.cmp(&a.1));
        sorted.into_iter().take(max).map(|(id, _)| id).collect()
    }

    /// Clean up expired sessions from the given directory.
    pub async fn cleanup_sessions(
        &self,
        sessions_dir: &Path,
    ) -> Result<CleanupResult, std::io::Error> {
        let mut result = CleanupResult {
            deleted: 0,
            archived: 0,
            errors: 0,
        };

        if !sessions_dir.exists() {
            return Ok(result);
        }

        let mut entries = tokio::fs::read_dir(sessions_dir).await?;

        while let Some(entry) = entries.next_entry().await? {
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }

            // Get file metadata
            let metadata = match entry.metadata().await {
                Ok(m) => m,
                Err(_) => {
                    result.errors += 1;
                    continue;
                }
            };

            let created_at = metadata.created().unwrap_or_else(|_| SystemTime::now());

            if !self.should_retain_by_age(created_at) {
                // Archive if enabled
                if self.policy.archive_before_delete {
                    if let Some(archive_dir) = &self.policy.archive_path {
                        if let Err(e) = self.archive_session(&path, archive_dir).await {
                            tracing::warn!(error = %e, path = %path.display(), "Failed to archive session");
                            result.errors += 1;
                            continue;
                        }
                        result.archived += 1;
                    }
                }

                // Delete the session
                if let Err(e) = tokio::fs::remove_file(&path).await {
                    tracing::warn!(error = %e, path = %path.display(), "Failed to delete session");
                    result.errors += 1;
                } else {
                    result.deleted += 1;
                }
            }
        }

        Ok(result)
    }

    /// Archive a session to the archive directory.
    async fn archive_session(
        &self,
        session_path: &Path,
        archive_dir: &Path,
    ) -> Result<(), std::io::Error> {
        // Create archive directory if it doesn't exist
        tokio::fs::create_dir_all(archive_dir).await?;

        let filename = session_path.file_name().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid session path")
        })?;

        let archive_path = archive_dir.join(filename);
        tokio::fs::copy(session_path, archive_path).await?;
        Ok(())
    }

    /// Start a periodic cleanup task.
    ///
    /// Runs cleanup at the specified interval. Returns a handle that can be
    /// used to stop the task.
    pub fn start_periodic_cleanup(
        self,
        sessions_dir: std::path::PathBuf,
        interval: Duration,
    ) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(interval);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                interval.tick().await;
                match self.cleanup_sessions(&sessions_dir).await {
                    Ok(result) => {
                        tracing::info!(
                            deleted = result.deleted,
                            archived = result.archived,
                            errors = result.errors,
                            "Session cleanup completed"
                        );
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "Session cleanup failed");
                    }
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn test_should_retain_by_age_no_limit() {
        let policy = RetentionPolicy {
            max_age_days: 0,
            ..Default::default()
        };
        let retention = SessionRetention::new(policy);
        let old_time = SystemTime::UNIX_EPOCH;
        assert!(retention.should_retain_by_age(old_time));
    }

    #[test]
    fn test_should_retain_by_age_with_limit() {
        let policy = RetentionPolicy {
            max_age_days: 7,
            ..Default::default()
        };
        let retention = SessionRetention::new(policy);

        // Recent session should be retained
        let recent = SystemTime::now() - Duration::from_secs(24 * 60 * 60); // 1 day ago
        assert!(retention.should_retain_by_age(recent));

        // Old session should not be retained
        let old = SystemTime::now() - Duration::from_secs(30 * 24 * 60 * 60); // 30 days ago
        assert!(!retention.should_retain_by_age(old));
    }

    #[test]
    fn test_select_sessions_to_keep_no_limit() {
        let policy = RetentionPolicy {
            max_sessions_per_user: 0,
            ..Default::default()
        };
        let retention = SessionRetention::new(policy);
        let sessions: Vec<(String, SystemTime)> = (0..100)
            .map(|i| (format!("session_{}", i), SystemTime::now()))
            .collect();
        let kept = retention.select_sessions_to_keep(&sessions);
        assert_eq!(kept.len(), 100);
    }

    #[test]
    fn test_select_sessions_to_keep_with_limit() {
        let policy = RetentionPolicy {
            max_sessions_per_user: 5,
            ..Default::default()
        };
        let retention = SessionRetention::new(policy);

        let now = SystemTime::now();
        let sessions: Vec<(String, SystemTime)> = (0..10)
            .map(|i| {
                (
                    format!("session_{}", i),
                    now - Duration::from_secs(i as u64),
                )
            })
            .collect();

        let kept = retention.select_sessions_to_keep(&sessions);
        assert_eq!(kept.len(), 5);
        // Should keep the most recent ones (session_0 through session_4)
        assert!(kept.contains(&"session_0".to_string()));
        assert!(kept.contains(&"session_4".to_string()));
        assert!(!kept.contains(&"session_9".to_string()));
    }

    #[test]
    fn test_default_policy() {
        let policy = RetentionPolicy::default();
        assert_eq!(policy.max_age_days, 30);
        assert_eq!(policy.max_sessions_per_user, 100);
        assert!(!policy.archive_before_delete);
        assert!(policy.archive_path.is_none());
    }
}
