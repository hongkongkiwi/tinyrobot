//! Memory/RAG (Retrieval-Augmented Generation) System
//!
//! Provides vector storage, embeddings, and search capabilities for AI agents.
//! Features:
//! - Vector storage using sqlite-vec for embeddings
//! - Multiple embedding providers (OpenAI, Local, Ollama)
//! - File auto-indexing with filesystem watching
//! - Hybrid search (vector + text search combined)
//! - Memory search tool for agents

pub mod config;
pub mod embeddings;
pub mod indexer;
pub mod search;
pub mod vector;

pub use config::MemoryConfig;
pub use embeddings::{EmbeddingProvider, EmbeddingService};
pub use indexer::{FileIndexer, IndexerEvent};
pub use search::{MemorySearchResult, SearchService};
pub use vector::{VectorRecord, VectorStore, VectorStoreConfig};

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::RwLock;

/// Memory system errors
#[derive(Error, Debug)]
pub enum MemoryError {
    #[error("Vector store error: {0}")]
    VectorStore(String),

    #[error("Embedding error: {0}")]
    Embedding(String),

    #[error("Search error: {0}")]
    Search(String),

    #[error("Indexer error: {0}")]
    Indexer(String),

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Database error: {0}")]
    Database(String),

    #[error("Provider not available: {0}")]
    ProviderNotAvailable(String),

    #[error("Privacy error: {0}")]
    Privacy(String),

    #[error("Retention error: {0}")]
    Retention(String),
}

/// Result type for memory operations
pub type Result<T> = std::result::Result<T, MemoryError>;

/// Memory manager that coordinates all memory/RAG components
pub struct MemoryManager {
    config: MemoryConfig,
    vector_store: Arc<VectorStore>,
    embedding_service: Arc<EmbeddingService>,
    search_service: Arc<SearchService>,
    indexer: Option<Arc<RwLock<FileIndexer>>>,
}

impl MemoryManager {
    /// Create a new memory manager with the given configuration
    pub async fn new(config: MemoryConfig) -> Result<Self> {
        // Ensure vector store directory exists
        let vector_store_path = config.vector_store_path()?;
        if let Some(parent) = vector_store_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        // Build VectorStoreConfig from MemoryConfig
        let vector_store_config = VectorStoreConfig::new()
            .with_enabled(config.vector_search.enabled)
            .with_extension_path(config.vector_search.extension_path.clone().unwrap_or_default());

        // Initialize vector store with sqlite-vec support
        let vector_store = Arc::new(VectorStore::new_with_config(&vector_store_path, vector_store_config).await?);

        // Initialize embedding service
        let embedding_service =
            Arc::new(EmbeddingService::new(config.embedding_provider.clone()).await?);

        // Initialize search service
        let search_service = Arc::new(SearchService::new(
            vector_store.clone(),
            embedding_service.clone(),
            config.similarity_threshold,
            config.max_results,
        ));

        // Initialize file indexer if auto-index is enabled
        let indexer = if config.auto_index.enabled {
            let indexer = FileIndexer::new(
                config.auto_index.paths.clone(),
                config.auto_index.exclude_patterns.clone(),
                vector_store.clone(),
                embedding_service.clone(),
            )
            .await?;
            Some(Arc::new(RwLock::new(indexer)))
        } else {
            None
        };

        Ok(Self {
            config,
            vector_store,
            embedding_service,
            search_service,
            indexer,
        })
    }

    /// Get the vector store
    pub fn vector_store(&self) -> Arc<VectorStore> {
        self.vector_store.clone()
    }

    /// Get the embedding service
    pub fn embedding_service(&self) -> Arc<EmbeddingService> {
        self.embedding_service.clone()
    }

    /// Get the search service
    pub fn search_service(&self) -> Arc<SearchService> {
        self.search_service.clone()
    }

    /// Get the file indexer (if enabled)
    pub fn indexer(&self) -> Option<Arc<RwLock<FileIndexer>>> {
        self.indexer.clone()
    }

    /// Start the file indexer if enabled
    pub async fn start_indexer(&self) -> Result<()> {
        if let Some(indexer) = &self.indexer {
            let mut indexer_guard = indexer.write().await;
            indexer_guard.start().await?;
        }
        Ok(())
    }

    /// Stop the file indexer if running
    pub async fn stop_indexer(&self) -> Result<()> {
        if let Some(indexer) = &self.indexer {
            let mut indexer_guard = indexer.write().await;
            indexer_guard.stop().await?;
        }
        Ok(())
    }

    /// Index a single file or directory
    pub async fn index_path(&self, path: PathBuf) -> Result<()> {
        if let Some(indexer) = &self.indexer {
            let indexer_guard = indexer.read().await;
            indexer_guard.index_path(path).await?;
        }
        Ok(())
    }

    /// Search memory with a query
    pub async fn search(
        &self,
        query: &str,
        limit: Option<usize>,
    ) -> Result<Vec<MemorySearchResult>> {
        self.search_service.search(query, limit).await
    }

    /// Add a memory entry directly
    pub async fn add_memory(
        &self,
        content: &str,
        source: Option<&str>,
        metadata: Option<serde_json::Value>,
    ) -> Result<String> {
        // Generate embedding
        let embedding = self.embedding_service.embed(content).await?;

        // Store in vector store
        let id = self
            .vector_store
            .insert(content, source, metadata, &embedding)
            .await?;

        Ok(id)
    }

    /// Delete a memory entry by ID
    pub async fn delete_memory(&self, id: &str) -> Result<()> {
        self.vector_store.delete(id).await?;
        Ok(())
    }

    /// Get memory statistics
    pub async fn stats(&self) -> Result<MemoryStats> {
        let vector_count = self.vector_store.count().await?;
        let indexer_stats = if let Some(indexer) = &self.indexer {
            let indexer_guard = indexer.read().await;
            Some(indexer_guard.stats().await?)
        } else {
            None
        };

        Ok(MemoryStats {
            vector_count,
            indexer_stats,
            embedding_provider: format!("{:?}", self.config.embedding_provider),
        })
    }

    /// Add a memory entry with custom importance score
    pub async fn add_memory_with_importance(
        &self,
        content: &str,
        source: Option<&str>,
        metadata: Option<serde_json::Value>,
        importance_score: f32,
    ) -> Result<String> {
        // Check for excluded topics
        if self.contains_excluded_topic(content) {
            tracing::debug!("Skipping memory with excluded topic");
            return Err(MemoryError::Privacy(
                "Content contains excluded topic".to_string(),
            ));
        }

        // Mask PII if enabled
        let processed_content = if self.config.privacy.auto_mask_pii {
            self.mask_pii(content)
        } else {
            content.to_string()
        };

        // Generate embedding
        let embedding = self.embedding_service.embed(&processed_content).await?;

        // Store in vector store with importance
        let id = self
            .vector_store
            .insert_with_importance(
                &processed_content,
                source,
                metadata,
                &embedding,
                importance_score,
            )
            .await?;

        Ok(id)
    }

    /// Search memories with user preferences
    pub async fn search_with_preferences(
        &self,
        query: &str,
        preferences: &UserPreferences,
        limit: Option<usize>,
    ) -> Result<Vec<MemorySearchResult>> {
        self.search_service
            .search_with_preferences(query, preferences, limit)
            .await
    }

    /// Update the importance score of a memory
    pub async fn update_memory_importance(&self, id: &str, score: f32) -> Result<()> {
        self.vector_store.update_importance(id, score).await?;
        Ok(())
    }

    /// Get extended memory statistics including importance distribution
    pub async fn extended_stats(&self) -> Result<ExtendedMemoryStats> {
        self.vector_store.get_memory_stats().await
    }

    /// Cleanup low-importance memories to free up space
    pub async fn cleanup_memories(&self) -> Result<usize> {
        if !self.config.storage_limits.auto_cleanup {
            return Ok(0);
        }

        let deleted = self
            .vector_store
            .cleanup_low_importance(
                100, // Max to delete per cleanup
                self.config.storage_limits.cleanup_importance_threshold,
            )
            .await?;

        tracing::info!("Cleaned up {} low-importance memories", deleted);
        Ok(deleted)
    }

    /// Cleanup old memories based on retention policy
    pub async fn cleanup_expired_memories(&self) -> Result<usize> {
        if self.config.retention.default_retention_days == 0 {
            return Ok(0);
        }

        let deleted = self
            .vector_store
            .cleanup_old_memories(self.config.retention.default_retention_days, 100)
            .await?;

        tracing::info!("Cleaned up {} expired memories", deleted);
        Ok(deleted)
    }

    /// Export all memories (for user data portability)
    pub async fn export_memories(&self) -> Result<serde_json::Value> {
        if !self.config.privacy.allow_export {
            return Err(MemoryError::Privacy("Export not allowed".to_string()));
        }

        let memories = self.vector_store.get_all(None).await?;

        serde_json::to_value(memories).map_err(|e| MemoryError::Database(e.to_string()))
    }

    /// Delete all memories (for user data deletion right)
    pub async fn delete_all_memories(&self) -> Result<usize> {
        if !self.config.privacy.allow_deletion {
            return Err(MemoryError::Privacy("Deletion not allowed".to_string()));
        }

        let count = self.vector_store.count().await?;
        self.vector_store.clear().await?;

        tracing::info!("Deleted all {} memories", count);
        Ok(count)
    }

    /// Delete memories matching a filter (for user data deletion)
    pub async fn delete_memories_by_filter(
        &self,
        filter: impl Fn(&VectorRecord) -> bool,
    ) -> Result<usize> {
        if !self.config.privacy.allow_deletion {
            return Err(MemoryError::Privacy("Deletion not allowed".to_string()));
        }

        let all_memories = self.vector_store.get_all(None).await?;
        let mut deleted = 0;

        for memory in all_memories {
            if filter(&memory) {
                self.vector_store.delete(&memory.id).await?;
                deleted += 1;
            }
        }

        Ok(deleted)
    }

    /// Check if content contains excluded topics
    fn contains_excluded_topic(&self, content: &str) -> bool {
        let content_lower = content.to_lowercase();
        self.config
            .privacy
            .excluded_topics
            .iter()
            .any(|topic| content_lower.contains(&topic.to_lowercase()))
    }

    /// Mask PII in content
    fn mask_pii(&self, content: &str) -> String {
        let mut result = content.to_string();

        for pattern in &self.config.privacy.pii_patterns {
            if let Ok(re) = Regex::new(pattern) {
                result = re.replace_all(&result, "[REDACTED]").to_string();
            }
        }

        result
    }

    /// Check if content contains potential PII
    pub fn contains_pii(&self, content: &str) -> bool {
        for pattern in &self.config.privacy.pii_patterns {
            if let Ok(re) = Regex::new(pattern) {
                if re.is_match(content) {
                    return true;
                }
            }
        }
        false
    }

    /// Get configuration reference
    pub fn config(&self) -> &MemoryConfig {
        &self.config
    }
}

/// Memory system statistics
#[derive(Debug, Clone)]
pub struct MemoryStats {
    pub vector_count: usize,
    pub indexer_stats: Option<indexer::IndexerStats>,
    pub embedding_provider: String,
}

/// Extended memory statistics including importance distribution
#[derive(Debug, Clone, Default)]
pub struct ExtendedMemoryStats {
    pub total_count: usize,
    pub avg_importance: f32,
    pub low_importance_count: usize,
    pub medium_importance_count: usize,
    pub high_importance_count: usize,
}

/// User preferences for memory retrieval
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPreferences {
    /// Preferred importance threshold (memories below this are deprioritized)
    #[serde(default = "default_importance_threshold")]
    pub min_importance_threshold: f32,
    /// Whether to boost frequently accessed memories
    #[serde(default = "default_true")]
    pub boost_frequent_access: bool,
    /// Maximum age in days for memories (0 = no limit)
    #[serde(default = "default_zero")]
    pub max_age_days: i64,
    /// Topics to prioritize (for boosting relevance)
    #[serde(default)]
    pub priority_topics: Vec<String>,
    /// Topics to exclude from memory retrieval
    #[serde(default)]
    pub excluded_topics: Vec<String>,
}

fn default_importance_threshold() -> f32 {
    0.3
}

fn default_true() -> bool {
    true
}

fn default_zero() -> i64 {
    0
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            min_importance_threshold: 0.3,
            boost_frequent_access: true,
            max_age_days: 0,
            priority_topics: vec![],
            excluded_topics: vec![],
        }
    }
}

/// Initialize the memory system from configuration
pub async fn init_memory(config: Option<MemoryConfig>) -> Result<Option<Arc<MemoryManager>>> {
    let config = match config {
        Some(c) => c,
        None => MemoryConfig::from_env(),
    };

    if !config.enabled {
        tracing::info!("Memory system is disabled");
        return Ok(None);
    }

    tracing::info!(
        "Initializing memory system with {:?} provider",
        config.embedding_provider
    );

    let manager = MemoryManager::new(config).await?;

    // Start the indexer if enabled
    manager.start_indexer().await?;

    Ok(Some(Arc::new(manager)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn test_memory_manager_creation() {
        let temp_dir = tempdir().unwrap();
        let config = MemoryConfig {
            enabled: true,
            vector_store_path: temp_dir
                .path()
                .join("memory.vec")
                .to_string_lossy()
                .to_string(),
            embedding_provider: config::EmbeddingProviderConfig::Local {
                model: "all-MiniLM-L6-v2".to_string(),
            },
            auto_index: config::AutoIndexConfig {
                enabled: false,
                paths: vec![],
                exclude_patterns: vec![],
            },
            max_results: 10,
            similarity_threshold: 0.7,
            storage_limits: config::StorageLimitConfig::default(),
            retention: config::RetentionConfig::default(),
            privacy: config::PrivacyConfig::default(),
        };

        let manager = MemoryManager::new(config).await;
        assert!(manager.is_ok());
    }

    #[test]
    fn test_memory_error_display() {
        let err = MemoryError::VectorStore("test error".to_string());
        assert!(err.to_string().contains("Vector store error"));
    }
}
