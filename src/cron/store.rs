//! Cron job persistence layer.
//!
//! Provides disk persistence for cron jobs and run history.
//! Jobs and run logs are stored in separate files for better organization.
//!
//! File structure:
//! - <store_path>/cron.json - Job definitions
//! - <store_path>/cron_runs.json - Run history

use crate::cron::{CronJob, CronJobState, CronRunLogEntry, CronSchedule, CronStoreFile};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tracing::info;

/// Store file format for persisting cron run history.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CronStoreFileRuns {
    pub version: u32,
    pub runs: Vec<CronRunLogEntry>,
    /// Timestamp of last cleanup
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_cleanup_ts: Option<u64>,
}

impl Default for CronStoreFileRuns {
    fn default() -> Self {
        Self {
            version: 1,
            runs: Vec::new(),
            last_cleanup_ts: None,
        }
    }
}

/// Persistence errors.
#[derive(Debug, thiserror::Error)]
pub enum CronStoreError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Serialize(#[from] serde_json::Error),

    #[error("Store directory error: {0}")]
    StoreDir(String),
}

/// The cron persistence layer.
#[derive(Debug)]
pub struct CronStore {
    /// Base directory for storing cron data.
    store_dir: PathBuf,
    /// Cached jobs in memory.
    jobs: RwLock<Vec<CronJob>>,
    /// Cached run history in memory.
    runs: RwLock<Vec<CronRunLogEntry>>,
    /// Whether to automatically persist changes.
    auto_persist: bool,
    /// Maximum number of run history entries to keep.
    max_runs: usize,
}

impl CronStore {
    /// Create a new cron store.
    ///
    /// # Arguments
    /// * `store_dir` - Directory to store cron data files.
    /// * `auto_persist` - Whether to automatically persist on changes.
    /// * `max_runs` - Maximum number of run history entries to keep.
    pub fn new(store_dir: PathBuf, auto_persist: bool, max_runs: usize) -> Self {
        Self {
            store_dir,
            jobs: RwLock::new(Vec::new()),
            runs: RwLock::new(Vec::new()),
            auto_persist,
            max_runs: max_runs.max(100), // Minimum 100 entries
        }
    }

    /// Initialize the store, creating directories and loading persisted data.
    pub fn initialize(&self) -> Result<(), CronStoreError> {
        // Create store directory if it doesn't exist
        if let Err(e) = fs::create_dir_all(&self.store_dir) {
            return Err(CronStoreError::StoreDir(format!(
                "Failed to create store directory: {}",
                e
            )));
        }

        // Load persisted jobs
        self.load_jobs()?;

        // Load persisted runs
        self.load_runs()?;

        info!(
            store_dir = %self.store_dir.display(),
            job_count = self.jobs.read().len(),
            run_count = self.runs.read().len(),
            "Cron store initialized"
        );

        Ok(())
    }

    /// Load jobs from disk.
    fn load_jobs(&self) -> Result<(), CronStoreError> {
        let jobs_path = self.store_dir.join("cron.json");

        if !jobs_path.exists() {
            return Ok(());
        }

        let content = fs::read_to_string(&jobs_path)?;
        let store_file: CronStoreFile = serde_json::from_str(&content)?;

        let mut jobs = self.jobs.write();
        *jobs = store_file.jobs;

        Ok(())
    }

    /// Load run history from disk.
    fn load_runs(&self) -> Result<(), CronStoreError> {
        let runs_path = self.store_dir.join("cron_runs.json");

        if !runs_path.exists() {
            return Ok(());
        }

        let content = fs::read_to_string(&runs_path)?;
        let store_file: CronStoreFileRuns = serde_json::from_str(&content)?;

        let mut runs = self.runs.write();
        *runs = store_file.runs;

        Ok(())
    }

    /// Persist jobs to disk.
    pub fn persist_jobs(&self) -> Result<(), CronStoreError> {
        let jobs_path = self.store_dir.join("cron.json");

        let jobs = self.jobs.read();
        let store_file = CronStoreFile {
            version: 1,
            jobs: jobs.clone(),
        };

        let content = serde_json::to_string_pretty(&store_file)?;
        fs::write(&jobs_path, content)?;

        Ok(())
    }

    /// Persist run history to disk.
    pub fn persist_runs(&self) -> Result<(), CronStoreError> {
        let runs_path = self.store_dir.join("cron_runs.json");

        let runs = self.runs.read();
        let store_file = CronStoreFileRuns {
            version: 1,
            runs: runs.clone(),
            last_cleanup_ts: None,
        };

        let content = serde_json::to_string_pretty(&store_file)?;
        fs::write(&runs_path, content)?;

        Ok(())
    }

    /// Add a job and persist.
    pub fn add_job(&self, job: CronJob) -> Result<(), CronStoreError> {
        {
            let mut jobs = self.jobs.write();
            jobs.push(job.clone());
        }

        if self.auto_persist {
            self.persist_jobs()?;
        }

        Ok(())
    }

    /// Update a job and persist.
    pub fn update_job(&self, job: &CronJob) -> Result<(), CronStoreError> {
        let mut jobs = self.jobs.write();

        if let Some(existing) = jobs.iter_mut().find(|j| j.id == job.id) {
            *existing = job.clone();
            drop(jobs);

            if self.auto_persist {
                self.persist_jobs()?;
            }
            return Ok(());
        }

        Err(CronStoreError::StoreDir(format!(
            "Job not found: {}",
            job.id
        )))
    }

    /// Remove a job and persist.
    pub fn remove_job(&self, job_id: &str) -> Result<bool, CronStoreError> {
        let mut jobs = self.jobs.write();
        let before_len = jobs.len();
        jobs.retain(|j| j.id != job_id);
        let removed = jobs.len() != before_len;
        drop(jobs);

        if removed && self.auto_persist {
            self.persist_jobs()?;
        }

        Ok(removed)
    }

    /// Get all jobs.
    pub fn get_jobs(&self) -> Vec<CronJob> {
        self.jobs.read().clone()
    }

    /// Get a job by ID.
    pub fn get_job(&self, job_id: &str) -> Option<CronJob> {
        self.jobs.read().iter().find(|j| j.id == job_id).cloned()
    }

    /// Add a run log entry and persist.
    pub fn add_run(&self, run: CronRunLogEntry) -> Result<(), CronStoreError> {
        let mut runs = self.runs.write();

        // Check if we need to trim old entries
        if runs.len() >= self.max_runs {
            let trim_count = runs.len() - self.max_runs + 1;
            if trim_count > 0 {
                runs.drain(0..trim_count);
            }
        }

        runs.push(run.clone());
        drop(runs);

        if self.auto_persist {
            self.persist_runs()?;
        }

        Ok(())
    }

    /// Get runs for a job (or all runs if no job_id).
    pub fn get_runs(&self, job_id: Option<&str>, limit: Option<usize>) -> Vec<CronRunLogEntry> {
        let runs = self.runs.read();
        let limit = limit.unwrap_or(self.max_runs);

        let filtered: Vec<CronRunLogEntry> = if let Some(id) = job_id {
            runs.iter().filter(|r| r.job_id == id).cloned().collect()
        } else {
            runs.clone()
        };

        if filtered.len() > limit {
            filtered[filtered.len() - limit..].to_vec()
        } else {
            filtered
        }
    }

    /// Clean up old run history entries.
    pub fn cleanup_old_runs(&self, keep_last: usize) -> Result<usize, CronStoreError> {
        let mut runs = self.runs.write();

        if runs.len() <= keep_last {
            return Ok(0);
        }

        let trim_count = runs.len() - keep_last;
        runs.drain(0..trim_count);

        drop(runs);

        if self.auto_persist {
            self.persist_runs()?;
        }

        Ok(trim_count)
    }

    /// Get statistics.
    pub fn stats(&self) -> CronStoreStats {
        let jobs = self.jobs.read();
        let runs = self.runs.read();

        CronStoreStats {
            job_count: jobs.len(),
            enabled_job_count: jobs.iter().filter(|j| j.enabled).count(),
            run_count: runs.len(),
            store_dir: self.store_dir.to_string_lossy().to_string(),
        }
    }
}

/// Statistics for the cron store.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CronStoreStats {
    pub job_count: usize,
    pub enabled_job_count: usize,
    pub run_count: usize,
    pub store_dir: String,
}

/// Create a new cron store.
pub fn create_cron_store(store_dir: PathBuf, auto_persist: bool) -> std::sync::Arc<CronStore> {
    std::sync::Arc::new(CronStore::new(store_dir, auto_persist, 1000))
}

/// Helper to create a jobs file path.
pub fn jobs_file_path(store_dir: &Path) -> PathBuf {
    store_dir.join("cron.json")
}

/// Helper to create a runs file path.
pub fn runs_file_path(store_dir: &Path) -> PathBuf {
    store_dir.join("cron_runs.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cron::{
        CronJob, CronJobCreate, CronJobState, CronPayload, CronSchedule, CronSessionTarget,
        CronWakeMode,
    };
    use tempfile::tempdir;

    #[test]
    fn test_cron_store_new() {
        let tmp = tempdir().unwrap();
        let store = CronStore::new(tmp.path().to_path_buf(), false, 100);
        store.initialize().unwrap();
        assert_eq!(store.get_jobs().len(), 0);
        assert_eq!(store.get_runs(None, None).len(), 0);
    }

    #[test]
    fn test_cron_store_add_job() {
        let tmp = tempdir().unwrap();
        let store = std::sync::Arc::new(CronStore::new(tmp.path().to_path_buf(), true, 100));
        store.initialize().unwrap();

        let job = CronJob {
            id: "test-job-1".to_string(),
            agent_id: None,
            name: "Test Job".to_string(),
            description: None,
            enabled: true,
            delete_after_run: None,
            created_at_ms: 1000,
            updated_at_ms: 1000,
            schedule: CronSchedule::Every {
                every_ms: 60_000,
                anchor_ms: None,
            },
            session_target: CronSessionTarget::Main,
            wake_mode: CronWakeMode::Now,
            payload: CronPayload::SystemEvent {
                text: "test".to_string(),
            },
            isolation: None,
            state: CronJobState::default(),
        };

        store.add_job(job).unwrap();
        assert_eq!(store.get_jobs().len(), 1);

        // Verify persistence
        let loaded_store = CronStore::new(tmp.path().to_path_buf(), false, 100);
        loaded_store.initialize().unwrap();
        assert_eq!(loaded_store.get_jobs().len(), 1);
    }

    #[test]
    fn test_cron_store_remove_job() {
        let tmp = tempdir().unwrap();
        let store = std::sync::Arc::new(CronStore::new(tmp.path().to_path_buf(), true, 100));
        store.initialize().unwrap();

        let job = create_test_job("remove-me");
        store.add_job(job.clone()).unwrap();
        assert_eq!(store.get_jobs().len(), 1);

        let removed = store.remove_job(&job.id).unwrap();
        assert!(removed);
        assert_eq!(store.get_jobs().len(), 0);
    }

    #[test]
    fn test_cron_store_add_run() {
        let tmp = tempdir().unwrap();
        let store = std::sync::Arc::new(CronStore::new(tmp.path().to_path_buf(), true, 100));
        store.initialize().unwrap();

        let run = CronRunLogEntry {
            ts: 1000,
            job_id: "test-job".to_string(),
            action: "finished".to_string(),
            status: Some(crate::cron::CronJobStatus::Ok),
            error: None,
            summary: None,
            run_at_ms: Some(1000),
            duration_ms: Some(100),
            next_run_at_ms: Some(2000),
        };

        store.add_run(run).unwrap();
        assert_eq!(store.get_runs(None, None).len(), 1);

        // Verify persistence
        let loaded_store = CronStore::new(tmp.path().to_path_buf(), false, 100);
        loaded_store.initialize().unwrap();
        assert_eq!(loaded_store.get_runs(None, None).len(), 1);
    }

    #[test]
    fn test_cron_store_get_runs_by_job() {
        let tmp = tempdir().unwrap();
        let store = std::sync::Arc::new(CronStore::new(tmp.path().to_path_buf(), true, 100));
        store.initialize().unwrap();

        for i in 0..3 {
            let run = CronRunLogEntry {
                ts: 1000 + i,
                job_id: "job-1".to_string(),
                action: "finished".to_string(),
                status: Some(crate::cron::CronJobStatus::Ok),
                error: None,
                summary: None,
                run_at_ms: Some(1000 + i),
                duration_ms: Some(10),
                next_run_at_ms: Some(2000 + i),
            };
            store.add_run(run).unwrap();
        }

        // Add runs for a different job
        let run = CronRunLogEntry {
            ts: 1000,
            job_id: "job-2".to_string(),
            action: "finished".to_string(),
            status: Some(crate::cron::CronJobStatus::Ok),
            error: None,
            summary: None,
            run_at_ms: Some(1000),
            duration_ms: Some(10),
            next_run_at_ms: Some(2000),
        };
        store.add_run(run).unwrap();

        let runs_job1 = store.get_runs(Some("job-1"), None);
        assert_eq!(runs_job1.len(), 3);

        let runs_job2 = store.get_runs(Some("job-2"), None);
        assert_eq!(runs_job2.len(), 1);

        let all_runs = store.get_runs(None, None);
        assert_eq!(all_runs.len(), 4);
    }

    #[test]
    fn test_cron_store_cleanup() {
        let tmp = tempdir().unwrap();
        let store = std::sync::Arc::new(CronStore::new(tmp.path().to_path_buf(), true, 100));
        store.initialize().unwrap();

        // Add 150 runs
        for i in 0..150 {
            let run = CronRunLogEntry {
                ts: 1000 + i,
                job_id: "job-1".to_string(),
                action: "finished".to_string(),
                status: Some(crate::cron::CronJobStatus::Ok),
                error: None,
                summary: None,
                run_at_ms: Some(1000 + i),
                duration_ms: Some(10),
                next_run_at_ms: Some(2000 + i),
            };
            store.add_run(run).unwrap();
        }

        assert_eq!(store.get_runs(None, None).len(), 150);

        // Cleanup keeping last 100
        let removed = store.cleanup_old_runs(100).unwrap();
        assert_eq!(removed, 50);

        assert_eq!(store.get_runs(None, None).len(), 100);
    }

    #[test]
    fn test_cron_store_update_job() {
        let tmp = tempdir().unwrap();
        let store = std::sync::Arc::new(CronStore::new(tmp.path().to_path_buf(), true, 100));
        store.initialize().unwrap();

        let job = create_test_job("update-me");
        store.add_job(job.clone()).unwrap();

        let mut updated = job.clone();
        updated.name = "Updated Name".to_string();
        store.update_job(&updated).unwrap();

        let fetched = store.get_job(&job.id).unwrap();
        assert_eq!(fetched.name, "Updated Name");
    }

    fn create_test_job(id: &str) -> CronJob {
        CronJob {
            id: id.to_string(),
            agent_id: None,
            name: format!("Test Job {}", id),
            description: None,
            enabled: true,
            delete_after_run: None,
            created_at_ms: 1000,
            updated_at_ms: 1000,
            schedule: CronSchedule::Every {
                every_ms: 60_000,
                anchor_ms: None,
            },
            session_target: CronSessionTarget::Main,
            wake_mode: CronWakeMode::Now,
            payload: CronPayload::SystemEvent {
                text: "test".to_string(),
            },
            isolation: None,
            state: CronJobState::default(),
        }
    }
}
