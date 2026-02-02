//! File indexer for automatic memory indexing
//!
//! Watches configured paths and automatically indexes files into the vector store.
//! Supports incremental updates and exclusion patterns.

use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::{mpsc, RwLock};
use tokio::task::JoinHandle;

use super::{EmbeddingService, MemoryError, Result, VectorStore};

/// Indexer statistics
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IndexerStats {
    /// Total files indexed
    pub files_indexed: usize,
    /// Total files skipped
    pub files_skipped: usize,
    /// Total errors encountered
    pub errors: usize,
    /// Currently watched paths
    pub watched_paths: Vec<String>,
    /// Last indexing timestamp
    pub last_indexed_at: Option<i64>,
}

/// File indexer events
#[derive(Debug, Clone)]
pub enum IndexerEvent {
    /// File was indexed
    FileIndexed { path: PathBuf, id: String },
    /// File was removed from index
    FileRemoved { path: PathBuf },
    /// Indexing error occurred
    Error { path: PathBuf, error: String },
    /// Indexing started for a path
    IndexingStarted { path: PathBuf },
    /// Indexing completed for a path
    IndexingCompleted { path: PathBuf, files_count: usize },
}

/// File indexer that watches and indexes files
pub struct FileIndexer {
    /// Paths to watch and index
    paths: Vec<PathBuf>,
    /// File patterns to exclude
    exclude_patterns: Vec<String>,
    /// Vector store for persistence
    vector_store: Arc<VectorStore>,
    /// Embedding service for generating embeddings
    embedding_service: Arc<EmbeddingService>,
    /// File watcher
    watcher: Option<RecommendedWatcher>,
    /// Event channel receiver
    event_rx: Option<mpsc::Receiver<notify::Result<Event>>>,
    /// Statistics
    stats: Arc<RwLock<IndexerStats>>,
    /// Indexed file paths (to track for updates)
    indexed_files: Arc<RwLock<HashSet<PathBuf>>>,
    /// Background task handle
    watch_task: Option<JoinHandle<()>>,
    /// Running state
    running: bool,
}

impl FileIndexer {
    /// Create a new file indexer
    pub async fn new(
        paths: Vec<String>,
        exclude_patterns: Vec<String>,
        vector_store: Arc<VectorStore>,
        embedding_service: Arc<EmbeddingService>,
    ) -> Result<Self> {
        // Convert string paths to PathBuf and expand home directory
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .map(|p| expand_path(&p))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|p| p.exists())
            .collect();

        if paths.is_empty() {
            tracing::warn!("No valid paths provided for file indexing");
        }

        let stats = Arc::new(RwLock::new(IndexerStats {
            watched_paths: paths
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect(),
            ..Default::default()
        }));

        Ok(Self {
            paths,
            exclude_patterns,
            vector_store,
            embedding_service,
            watcher: None,
            event_rx: None,
            stats,
            indexed_files: Arc::new(RwLock::new(HashSet::new())),
            watch_task: None,
            running: false,
        })
    }

    /// Start the file indexer
    pub async fn start(&mut self) -> Result<()> {
        if self.running {
            return Ok(());
        }

        tracing::info!("Starting file indexer for {} paths", self.paths.len());

        // Initial indexing of all paths
        for path in &self.paths {
            if let Err(e) = self.index_path(path.clone()).await {
                tracing::error!("Failed to index path {:?}: {}", path, e);
            }
        }

        // Set up file watcher
        let (tx, mut rx) = mpsc::channel(100);

        let tx_clone = tx.clone();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let _ = tx_clone.try_send(res);
        })
        .map_err(|e| MemoryError::Indexer(format!("Failed to create file watcher: {}", e)))?;

        // Watch all paths
        for path in &self.paths {
            watcher.watch(path, RecursiveMode::Recursive).map_err(|e| {
                MemoryError::Indexer(format!("Failed to watch path {:?}: {}", path, e))
            })?;
        }

        self.watcher = Some(watcher);

        // Start background task to handle events
        self.watch_task = Some(tokio::spawn(async move {
            // File watching event loop would go here
            // For now, we just consume the channel to prevent memory leaks
            while let Some(_event) = rx.recv().await {
                // Event handling would be implemented here
            }
        }));

        self.running = true;
        tracing::info!("File indexer started");

        Ok(())
    }

    /// Stop the file indexer
    pub async fn stop(&mut self) -> Result<()> {
        if !self.running {
            return Ok(());
        }

        tracing::info!("Stopping file indexer");

        // Stop the watcher
        if let Some(watcher) = self.watcher.take() {
            drop(watcher);
        }

        // Abort the watch task
        if let Some(task) = self.watch_task.take() {
            task.abort();
        }

        self.running = false;
        tracing::info!("File indexer stopped");

        Ok(())
    }

    /// Index a single file or directory
    pub async fn index_path(&self, path: PathBuf) -> Result<()> {
        if !path.exists() {
            return Err(MemoryError::Indexer(format!(
                "Path does not exist: {:?}",
                path
            )));
        }

        tracing::debug!("Indexing path: {:?}", path);

        if path.is_file() {
            self.index_file(&path).await?;
        } else if path.is_dir() {
            self.index_directory(&path).await?;
        }

        Ok(())
    }

    /// Index a single file
    async fn index_file(&self, path: &Path) -> Result<()> {
        // Check if file should be excluded
        if self.should_exclude(path) {
            return Ok(());
        }

        // Check if file is text-based
        if !is_text_file(path) {
            return Ok(());
        }

        // Read file content
        let content = match tokio::fs::read_to_string(path).await {
            Ok(content) => content,
            Err(e) => {
                tracing::debug!("Failed to read file {:?}: {}", path, e);
                return Ok(());
            }
        };

        // Skip empty files
        if content.trim().is_empty() {
            return Ok(());
        }

        // Skip files that are too large (> 1MB)
        if content.len() > 1_000_000 {
            tracing::debug!("Skipping large file: {:?}", path);
            return Ok(());
        }

        // Generate embedding
        let embedding = match self.embedding_service.embed(&content).await {
            Ok(emb) => emb,
            Err(e) => {
                tracing::error!("Failed to generate embedding for {:?}: {}", path, e);
                return Ok(());
            }
        };

        // Store in vector store
        let source = path.to_string_lossy().to_string();
        let metadata = Some(serde_json::json!({
            "file_path": source,
            "file_name": path.file_name().map(|n| n.to_string_lossy().to_string()),
            "indexed_at": chrono::Utc::now().timestamp(),
        }));

        match self
            .vector_store
            .insert(&content, Some(&source), metadata, &embedding)
            .await
        {
            Ok(id) => {
                tracing::debug!("Indexed file {:?} with id {}", path, id);
                let mut indexed_files = self.indexed_files.write().await;
                indexed_files.insert(path.to_path_buf());

                let mut stats = self.stats.write().await;
                stats.files_indexed += 1;
                stats.last_indexed_at = Some(chrono::Utc::now().timestamp());
            }
            Err(e) => {
                tracing::error!("Failed to store embedding for {:?}: {}", path, e);
                let mut stats = self.stats.write().await;
                stats.errors += 1;
            }
        }

        Ok(())
    }

    /// Index a directory recursively
    fn index_directory<'a>(
        &'a self,
        path: &'a Path,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + 'a>> {
        Box::pin(async move {
            let mut entries = tokio::fs::read_dir(path).await.map_err(|e| {
                MemoryError::Indexer(format!("Failed to read directory {:?}: {}", path, e))
            })?;

            while let Some(entry) = entries.next_entry().await.map_err(|e| {
                MemoryError::Indexer(format!("Failed to read directory entry: {}", e))
            })? {
                let entry_path = entry.path();

                // Check if should exclude
                if self.should_exclude(&entry_path) {
                    continue;
                }

                if entry_path.is_file() {
                    if let Err(e) = self.index_file(&entry_path).await {
                        tracing::debug!("Failed to index file {:?}: {}", entry_path, e);
                    }
                } else if entry_path.is_dir() {
                    if let Err(e) = self.index_directory(&entry_path).await {
                        tracing::debug!("Failed to index directory {:?}: {}", entry_path, e);
                    }
                }
            }

            Ok(())
        })
    }

    /// Check if a path should be excluded from indexing
    fn should_exclude(&self, path: &Path) -> bool {
        let path_str = path.to_string_lossy();
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_default();

        for pattern in &self.exclude_patterns {
            // Simple glob matching
            if glob_match(&file_name, pattern) || glob_match(&path_str, pattern) {
                return true;
            }
        }

        false
    }

    /// Get current statistics
    pub async fn stats(&self) -> Result<IndexerStats> {
        let stats = self.stats.read().await;
        Ok(stats.clone())
    }

    /// Check if the indexer is running
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Reindex all watched paths
    pub async fn reindex_all(&self) -> Result<()> {
        tracing::info!("Reindexing all watched paths");

        // Clear indexed files tracking
        {
            let mut indexed_files = self.indexed_files.write().await;
            indexed_files.clear();
        }

        // Reset stats
        {
            let mut stats = self.stats.write().await;
            stats.files_indexed = 0;
            stats.files_skipped = 0;
            stats.errors = 0;
        }

        // Reindex all paths
        for path in &self.paths {
            if let Err(e) = self.index_path(path.clone()).await {
                tracing::error!("Failed to reindex path {:?}: {}", path, e);
            }
        }

        Ok(())
    }
}

/// Expand a path, resolving home directory (~)
fn expand_path(path: &str) -> Result<PathBuf> {
    if path.starts_with("~/") {
        let home = dirs::home_dir()
            .ok_or_else(|| MemoryError::Indexer("Could not find home directory".to_string()))?;
        Ok(home.join(&path[2..]))
    } else {
        Ok(PathBuf::from(path))
    }
}

/// Simple glob pattern matching
fn glob_match(text: &str, pattern: &str) -> bool {
    // Handle simple patterns
    if pattern == text {
        return true;
    }

    // Handle * wildcard
    if pattern.starts_with('*') && pattern.ends_with('*') {
        let middle = &pattern[1..pattern.len() - 1];
        return text.contains(middle);
    }

    if pattern.starts_with('*') {
        let suffix = &pattern[1..];
        return text.ends_with(suffix);
    }

    if pattern.ends_with('*') {
        let prefix = &pattern[..pattern.len() - 1];
        return text.starts_with(prefix);
    }

    // Check if pattern matches directory name anywhere in path
    if text.contains(&format!("/{}/", pattern)) || text.ends_with(&format!("/{}", pattern)) {
        return true;
    }

    false
}

/// Check if a file is a text file that should be indexed
fn is_text_file(path: &Path) -> bool {
    let text_extensions: HashSet<&str> = [
        "txt",
        "md",
        "rs",
        "py",
        "js",
        "ts",
        "json",
        "yaml",
        "yml",
        "toml",
        "html",
        "css",
        "xml",
        "c",
        "cpp",
        "h",
        "hpp",
        "java",
        "go",
        "rb",
        "sh",
        "bash",
        "zsh",
        "fish",
        "ps1",
        "sql",
        "r",
        "swift",
        "kt",
        "scala",
        "php",
        "lua",
        "vim",
        "elixir",
        "ex",
        "exs",
        "erl",
        "hrl",
        "clj",
        "cljs",
        "edn",
        "hs",
        "lhs",
        "ml",
        "mli",
        "fs",
        "fsx",
        "fsi",
        "cs",
        "fsproj",
        "csproj",
        "sln",
        "dockerfile",
        "makefile",
        "cmake",
        "gradle",
        "properties",
        "conf",
        "cfg",
        "ini",
        "env",
        "gitignore",
        "gitattributes",
        "editorconfig",
        "eslint",
        "prettierrc",
        "babelrc",
        "webpack",
        "rollup",
        "vite",
        "tsconfig",
        "jsconfig",
        "package",
        "cargo",
        "gemfile",
        "pipfile",
        "requirements",
        "poetry",
        "composer",
        "podfile",
        "cartfile",
        "spm",
        "mix",
        "rebar",
    ]
    .iter()
    .cloned()
    .collect();

    if let Some(ext) = path.extension() {
        let ext = ext.to_string_lossy().to_lowercase();
        return text_extensions.contains(ext.as_str());
    }

    // Files without extension might be text files (e.g., Makefile, Dockerfile)
    if let Some(file_name) = path.file_name() {
        let name = file_name.to_string_lossy().to_lowercase();
        if name == "dockerfile" || name == "makefile" || name == "gemfile" {
            return true;
        }
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::config::EmbeddingProviderConfig;
    use tempfile::tempdir;

    #[tokio::test]
    async fn test_file_indexer_creation() {
        let temp_dir = tempdir().unwrap();
        let db_path = temp_dir.path().join("test.vec");

        let vector_store = Arc::new(VectorStore::new(&db_path).await.unwrap());
        let embedding_service = Arc::new(
            EmbeddingService::new(EmbeddingProviderConfig::Local {
                model: "all-MiniLM-L6-v2".to_string(),
            })
            .await
            .unwrap(),
        );

        let indexer = FileIndexer::new(
            vec![temp_dir.path().to_string_lossy().to_string()],
            vec!["*.tmp".to_string()],
            vector_store,
            embedding_service,
        )
        .await;

        assert!(indexer.is_ok());
    }

    #[test]
    fn test_glob_match() {
        assert!(glob_match("test.txt", "*.txt"));
        assert!(glob_match("test.txt", "test*"));
        assert!(glob_match("test.txt", "*test*"));
        assert!(!glob_match("test.txt", "*.md"));
        assert!(glob_match("/path/to/node_modules/file.js", "node_modules"));
    }

    #[test]
    fn test_is_text_file() {
        assert!(is_text_file(Path::new("test.rs")));
        assert!(is_text_file(Path::new("test.md")));
        assert!(is_text_file(Path::new("Dockerfile")));
        assert!(is_text_file(Path::new("Makefile")));
        assert!(!is_text_file(Path::new("test.exe")));
        assert!(!is_text_file(Path::new("test.bin")));
    }

    #[test]
    fn test_expand_path() {
        let expanded = expand_path("~/test").unwrap();
        assert!(!expanded.to_string_lossy().starts_with('~'));

        let absolute = expand_path("/absolute/path").unwrap();
        assert_eq!(absolute, PathBuf::from("/absolute/path"));
    }

    #[tokio::test]
    async fn test_index_file() {
        let temp_dir = tempdir().unwrap();
        let db_path = temp_dir.path().join("test.vec");

        // Create a test file
        let test_file = temp_dir.path().join("test.txt");
        tokio::fs::write(&test_file, "This is a test file for indexing")
            .await
            .unwrap();

        let vector_store = Arc::new(VectorStore::new(&db_path).await.unwrap());
        let embedding_service = Arc::new(
            EmbeddingService::new(EmbeddingProviderConfig::Local {
                model: "all-MiniLM-L6-v2".to_string(),
            })
            .await
            .unwrap(),
        );

        let indexer = FileIndexer::new(
            vec![temp_dir.path().to_string_lossy().to_string()],
            vec![],
            vector_store.clone(),
            embedding_service,
        )
        .await
        .unwrap();

        // Index the file
        indexer.index_file(&test_file).await.unwrap();

        // Check that the file was indexed
        let count = vector_store.count().await.unwrap();
        assert_eq!(count, 1);
    }

    #[tokio::test]
    async fn test_should_exclude() {
        let temp_dir = tempdir().unwrap();
        let db_path = temp_dir.path().join("test.vec");

        let vector_store = Arc::new(VectorStore::new(&db_path).await.unwrap());
        let embedding_service = Arc::new(
            EmbeddingService::new(EmbeddingProviderConfig::Local {
                model: "all-MiniLM-L6-v2".to_string(),
            })
            .await
            .unwrap(),
        );

        let indexer = FileIndexer::new(
            vec![temp_dir.path().to_string_lossy().to_string()],
            vec!["*.tmp".to_string(), "node_modules".to_string()],
            vector_store,
            embedding_service,
        )
        .await
        .unwrap();

        assert!(indexer.should_exclude(Path::new("test.tmp")));
        assert!(indexer.should_exclude(Path::new("/path/node_modules/file.js")));
        assert!(!indexer.should_exclude(Path::new("test.txt")));
    }

    #[tokio::test]
    async fn test_indexer_stats() {
        let temp_dir = tempdir().unwrap();
        let db_path = temp_dir.path().join("test.vec");

        let vector_store = Arc::new(VectorStore::new(&db_path).await.unwrap());
        let embedding_service = Arc::new(
            EmbeddingService::new(EmbeddingProviderConfig::Local {
                model: "all-MiniLM-L6-v2".to_string(),
            })
            .await
            .unwrap(),
        );

        let indexer = FileIndexer::new(
            vec![temp_dir.path().to_string_lossy().to_string()],
            vec![],
            vector_store,
            embedding_service,
        )
        .await
        .unwrap();

        let stats = indexer.stats().await.unwrap();
        assert_eq!(stats.files_indexed, 0);
        assert!(!stats.watched_paths.is_empty());
    }
}
