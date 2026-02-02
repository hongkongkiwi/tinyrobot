//! Vector storage using sqlite-vec
//!
//! Provides efficient vector storage and similarity search using SQLite with
//! the sqlite-vec extension for vector operations.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Mutex;

use super::{MemoryError, Result};

/// A vector record stored in the database
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorRecord {
    /// Unique identifier for the record
    pub id: String,
    /// The text content
    pub content: String,
    /// Optional source (file path, URL, etc.)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Optional metadata
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    /// The embedding vector (not stored in DB, computed on demand)
    #[serde(skip)]
    pub embedding: Option<Vec<f32>>,
    /// Creation timestamp
    pub created_at: i64,
    /// Importance score (0.0 - 1.0), higher = more important
    #[serde(default = "default_importance")]
    pub importance_score: f32,
    /// Number of times this memory has been accessed
    #[serde(default)]
    pub access_count: u32,
    /// Last time this memory was accessed
    #[serde(default)]
    pub last_accessed: Option<i64>,
}

fn default_importance() -> f32 {
    0.5 // Default medium importance
}

/// Vector store using sqlite-vec
pub struct VectorStore {
    /// SQLite connection pool
    db: Arc<Mutex<rusqlite::Connection>>,
    /// Dimension of embeddings
    embedding_dim: usize,
}

impl VectorStore {
    /// Create a new vector store at the given path
    pub async fn new(path: &Path) -> Result<Self> {
        let path = path.to_path_buf();

        // Use spawn_blocking for synchronous SQLite operations
        let db = tokio::task::spawn_blocking(move || {
            let conn = rusqlite::Connection::open(&path)
                .map_err(|e| MemoryError::Database(format!("Failed to open database: {}", e)))?;

            // Enable foreign keys for better concurrency
            conn.execute("PRAGMA foreign_keys = ON", [])
                .map_err(|e| MemoryError::Database(e.to_string()))?;

            Ok::<_, MemoryError>(conn)
        })
        .await
        .map_err(|e| MemoryError::Database(format!("Task failed: {}", e)))??;

        let db = Arc::new(Mutex::new(db));
        let store = Self {
            db,
            embedding_dim: 384, // Default for all-MiniLM-L6-v2
        };

        // Initialize schema
        store.init_schema().await?;

        Ok(store)
    }

    /// Initialize the database schema
    async fn init_schema(&self) -> Result<()> {
        let db = self.db.lock().await;

        // Create the main documents table
        db.execute(
            "CREATE TABLE IF NOT EXISTS documents (
                id TEXT PRIMARY KEY,
                content TEXT NOT NULL,
                source TEXT,
                metadata TEXT,
                created_at INTEGER NOT NULL,
                importance_score REAL DEFAULT 0.5,
                access_count INTEGER DEFAULT 0,
                last_accessed INTEGER
            )",
            [],
        )
        .map_err(|e| MemoryError::Database(format!("Failed to create documents table: {}", e)))?;

        // Create the embeddings table with vector support
        // Using BLOB storage for vectors as a fallback since sqlite-vec might not be available
        db.execute(
            "CREATE TABLE IF NOT EXISTS embeddings (
                id TEXT PRIMARY KEY,
                document_id TEXT NOT NULL UNIQUE,
                vector BLOB NOT NULL,
                FOREIGN KEY (document_id) REFERENCES documents(id) ON DELETE CASCADE
            )",
            [],
        )
        .map_err(|e| MemoryError::Database(format!("Failed to create embeddings table: {}", e)))?;

        // Create indexes for better query performance
        db.execute(
            "CREATE INDEX IF NOT EXISTS idx_documents_source ON documents(source)",
            [],
        )
        .map_err(|e| MemoryError::Database(e.to_string()))?;

        db.execute(
            "CREATE INDEX IF NOT EXISTS idx_documents_created ON documents(created_at)",
            [],
        )
        .map_err(|e| MemoryError::Database(e.to_string()))?;

        // Create indexes for importance scoring and access tracking
        db.execute(
            "CREATE INDEX IF NOT EXISTS idx_documents_importance ON documents(importance_score)",
            [],
        )
        .map_err(|e| MemoryError::Database(e.to_string()))?;

        db.execute(
            "CREATE INDEX IF NOT EXISTS idx_documents_accessed ON documents(last_accessed)",
            [],
        )
        .map_err(|e| MemoryError::Database(e.to_string()))?;

        // Run migration to add new columns if they don't exist
        self.migrate_schema().await?;

        // Create FTS5 table for full-text search
        db.execute(
            "CREATE VIRTUAL TABLE IF NOT EXISTS documents_fts USING fts5(
                content,
                content='documents',
                content_rowid='rowid'
            )",
            [],
        )
        .map_err(|e| MemoryError::Database(format!("Failed to create FTS table: {}", e)))?;

        // Create triggers to keep FTS index in sync
        db.execute(
            "CREATE TRIGGER IF NOT EXISTS documents_ai AFTER INSERT ON documents BEGIN
                INSERT INTO documents_fts(rowid, content) VALUES (new.rowid, new.content);
            END",
            [],
        )
        .map_err(|e| MemoryError::Database(e.to_string()))?;

        db.execute(
            "CREATE TRIGGER IF NOT EXISTS documents_ad AFTER DELETE ON documents BEGIN
                INSERT INTO documents_fts(documents_fts, rowid, content) VALUES ('delete', old.rowid, old.content);
            END",
            [],
        )
        .map_err(|e| MemoryError::Database(e.to_string()))?;

        db.execute(
            "CREATE TRIGGER IF NOT EXISTS documents_au AFTER UPDATE ON documents BEGIN
                INSERT INTO documents_fts(documents_fts, rowid, content) VALUES ('delete', old.rowid, old.content);
                INSERT INTO documents_fts(rowid, content) VALUES (new.rowid, new.content);
            END",
            [],
        )
        .map_err(|e| MemoryError::Database(e.to_string()))?;

        Ok(())
    }

    /// Migrate schema to add new columns if they don't exist
    async fn migrate_schema(&self) -> Result<()> {
        let db = self.db.lock().await;

        // Check if importance_score column exists
        let count: i64 = db.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('documents') WHERE name = 'importance_score'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);

        if count == 0 {
            // Add new columns for existing databases
            db.execute(
                "ALTER TABLE documents ADD COLUMN importance_score REAL DEFAULT 0.5",
                [],
            )
            .map_err(|e| {
                MemoryError::Database(format!("Failed to add importance_score column: {}", e))
            })?;

            db.execute(
                "ALTER TABLE documents ADD COLUMN access_count INTEGER DEFAULT 0",
                [],
            )
            .map_err(|e| {
                MemoryError::Database(format!("Failed to add access_count column: {}", e))
            })?;

            db.execute("ALTER TABLE documents ADD COLUMN last_accessed INTEGER", [])
                .map_err(|e| {
                    MemoryError::Database(format!("Failed to add last_accessed column: {}", e))
                })?;
        }

        Ok(())
    }

    /// Insert a new document with its embedding
    pub async fn insert(
        &self,
        content: &str,
        source: Option<&str>,
        metadata: Option<Value>,
        embedding: &[f32],
    ) -> Result<String> {
        self.insert_with_importance(content, source, metadata, embedding, 0.5)
            .await
    }

    /// Insert a new document with custom importance score
    pub async fn insert_with_importance(
        &self,
        content: &str,
        source: Option<&str>,
        metadata: Option<Value>,
        embedding: &[f32],
        importance_score: f32,
    ) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        let created_at = chrono::Utc::now().timestamp();

        let metadata_json = metadata.map(|m| m.to_string());

        let db = self.db.lock().await;

        // Insert document with importance score
        db.execute(
            "INSERT INTO documents (id, content, source, metadata, created_at, importance_score) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                &id,
                content,
                source.unwrap_or(""),
                metadata_json.as_deref().unwrap_or("{}"),
                created_at,
                importance_score,
            ],
        )
        .map_err(|e| MemoryError::Database(format!("Failed to insert document: {}", e)))?;

        // Serialize embedding to bytes
        let embedding_bytes = serialize_embedding(embedding);

        // Insert embedding with BLOB data
        db.execute(
            "INSERT INTO embeddings (id, document_id, vector) VALUES (?1, ?2, ?3)",
            rusqlite::params![&id, &id, &embedding_bytes],
        )
        .map_err(|e| MemoryError::Database(format!("Failed to insert embedding: {}", e)))?;

        Ok(id)
    }

    /// Delete a document by ID
    pub async fn delete(&self, id: &str) -> Result<()> {
        let db = self.db.lock().await;

        db.execute("DELETE FROM documents WHERE id = ?1", [id])
            .map_err(|e| MemoryError::Database(format!("Failed to delete document: {}", e)))?;

        Ok(())
    }

    /// Get a document by ID and optionally update access count
    pub async fn get(&self, id: &str, update_access: bool) -> Result<Option<VectorRecord>> {
        let db = self.db.lock().await;

        let mut stmt = db
            .prepare(
                "SELECT id, content, source, metadata, created_at, importance_score, access_count, last_accessed FROM documents WHERE id = ?1",
            )
            .map_err(|e| MemoryError::Database(e.to_string()))?;

        let result = stmt.query_row([id], |row| {
            let metadata_str: String = row.get(3)?;
            let metadata = serde_json::from_str(&metadata_str).ok();
            let last_accessed: Option<i64> = row.get(7).ok();

            Ok(VectorRecord {
                id: row.get(0)?,
                content: row.get(1)?,
                source: row.get(2)?,
                metadata,
                embedding: None,
                created_at: row.get(4)?,
                importance_score: row.get(5)?,
                access_count: row.get(6)?,
                last_accessed,
            })
        });

        match result {
            Ok(mut record) => {
                // Update access count if requested
                if update_access {
                    let now = chrono::Utc::now().timestamp();
                    db.execute(
                        "UPDATE documents SET access_count = access_count + 1, last_accessed = ?1 WHERE id = ?2",
                        rusqlite::params![now, id],
                    ).map_err(|e| MemoryError::Database(e.to_string()))?;
                    record.access_count += 1;
                    record.last_accessed = Some(now);
                }
                Ok(Some(record))
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(MemoryError::Database(e.to_string())),
        }
    }

    /// Get a document by ID without updating access count
    pub async fn get_by_id(&self, id: &str) -> Result<Option<VectorRecord>> {
        self.get(id, false).await
    }

    /// Search documents using full-text search
    pub async fn search_text(&self, query: &str, limit: usize) -> Result<Vec<VectorRecord>> {
        let db = self.db.lock().await;

        let mut stmt = db
            .prepare(
                "SELECT d.id, d.content, d.source, d.metadata, d.created_at, d.importance_score, d.access_count, d.last_accessed
                 FROM documents d
                 JOIN documents_fts fts ON d.rowid = fts.rowid
                 WHERE documents_fts MATCH ?1
                 ORDER BY rank
                 LIMIT ?2",
            )
            .map_err(|e| MemoryError::Database(e.to_string()))?;

        let records: Result<Vec<_>> = stmt
            .query_map(rusqlite::params![query, limit as i64], |row| {
                let metadata_str: String = row.get(3)?;
                let metadata = serde_json::from_str(&metadata_str).ok();
                let last_accessed: Option<i64> = row.get(7).ok();

                Ok(VectorRecord {
                    id: row.get(0)?,
                    content: row.get(1)?,
                    source: row.get(2)?,
                    metadata,
                    embedding: None,
                    created_at: row.get(4)?,
                    importance_score: row.get(5)?,
                    access_count: row.get(6)?,
                    last_accessed,
                })
            })
            .map_err(|e| MemoryError::Database(e.to_string()))?
            .map(|r| r.map_err(|e| MemoryError::Database(e.to_string())))
            .collect();

        records
    }

    /// Search documents by vector similarity
    pub async fn search_vector(
        &self,
        query_embedding: &[f32],
        limit: usize,
    ) -> Result<Vec<(VectorRecord, f32)>> {
        // Clone what we need for the blocking task
        let db = self.db.clone();
        let query_embedding = query_embedding.to_vec();

        // Perform database operations in a blocking task
        let similarities = tokio::task::spawn_blocking(move || {
            let db = db.blocking_lock();

            let mut stmt = db
                .prepare("SELECT id, document_id, vector FROM embeddings")
                .map_err(|e| MemoryError::Database(e.to_string()))?;

            let results: Vec<(String, Vec<f32>)> = stmt
                .query_map([], |row| {
                    let id: String = row.get(0)?;
                    let vector_bytes: Vec<u8> = row.get(2)?;
                    let vector = deserialize_embedding(&vector_bytes);
                    Ok((id, vector))
                })
                .map_err(|e| MemoryError::Database(e.to_string()))?
                .filter_map(|r| r.ok())
                .collect();

            drop(stmt);

            // Calculate similarities
            let mut similarities: Vec<(String, f32)> = results
                .into_iter()
                .filter_map(|(id, vector)| {
                    if vector.len() != query_embedding.len() {
                        return None;
                    }
                    let similarity = cosine_similarity(&query_embedding, &vector);
                    Some((id, similarity))
                })
                .collect();

            // Sort by similarity (descending)
            similarities.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            similarities.truncate(limit);

            Ok::<Vec<(String, f32)>, MemoryError>(similarities)
        })
        .await
        .map_err(|e| MemoryError::Database(format!("Task failed: {}", e)))??;

        // Fetch full records asynchronously
        let mut records = Vec::new();
        for (id, similarity) in similarities {
            if let Some(record) = self.get_by_id(&id).await? {
                records.push((record, similarity));
            }
        }

        Ok(records)
    }

    /// Get all documents (for debugging/migration)
    pub async fn get_all(&self, limit: Option<usize>) -> Result<Vec<VectorRecord>> {
        let db = self.db.lock().await;

        let limit_clause = limit.map(|l| format!("LIMIT {}", l)).unwrap_or_default();
        let query = format!(
            "SELECT id, content, source, metadata, created_at, importance_score, access_count, last_accessed FROM documents ORDER BY created_at DESC {}",
            limit_clause
        );

        let mut stmt = db
            .prepare(&query)
            .map_err(|e| MemoryError::Database(e.to_string()))?;

        let records: Result<Vec<_>> = stmt
            .query_map([], |row| {
                let metadata_str: String = row.get(3)?;
                let metadata = serde_json::from_str(&metadata_str).ok();
                let last_accessed: Option<i64> = row.get(7).ok();

                Ok(VectorRecord {
                    id: row.get(0)?,
                    content: row.get(1)?,
                    source: row.get(2)?,
                    metadata,
                    embedding: None,
                    created_at: row.get(4)?,
                    importance_score: row.get(5)?,
                    access_count: row.get(6)?,
                    last_accessed,
                })
            })
            .map_err(|e| MemoryError::Database(e.to_string()))?
            .map(|r| r.map_err(|e| MemoryError::Database(e.to_string())))
            .collect();

        records
    }

    /// Update the importance score of a document
    pub async fn update_importance(&self, id: &str, score: f32) -> Result<()> {
        let db = self.db.lock().await;

        db.execute(
            "UPDATE documents SET importance_score = ?1 WHERE id = ?2",
            rusqlite::params![score, id],
        )
        .map_err(|e| MemoryError::Database(format!("Failed to update importance: {}", e)))?;

        Ok(())
    }

    /// Get low-importance memories for cleanup
    pub async fn get_low_importance_memories(
        &self,
        max_count: usize,
        min_importance: f32,
    ) -> Result<Vec<VectorRecord>> {
        let db = self.db.lock().await;

        let mut stmt = db
            .prepare(
                "SELECT id, content, source, metadata, created_at, importance_score, access_count, last_accessed
                 FROM documents
                 WHERE importance_score < ?1
                 ORDER BY importance_score ASC, last_accessed ASC
                 LIMIT ?2",
            )
            .map_err(|e| MemoryError::Database(e.to_string()))?;

        let records: Result<Vec<_>> = stmt
            .query_map(rusqlite::params![min_importance, max_count as i64], |row| {
                let metadata_str: String = row.get(3)?;
                let metadata = serde_json::from_str(&metadata_str).ok();
                let last_accessed: Option<i64> = row.get(7).ok();

                Ok(VectorRecord {
                    id: row.get(0)?,
                    content: row.get(1)?,
                    source: row.get(2)?,
                    metadata,
                    embedding: None,
                    created_at: row.get(4)?,
                    importance_score: row.get(5)?,
                    access_count: row.get(6)?,
                    last_accessed,
                })
            })
            .map_err(|e| MemoryError::Database(e.to_string()))?
            .map(|r| r.map_err(|e| MemoryError::Database(e.to_string())))
            .collect();

        records
    }

    /// Delete low-importance memories to free up space
    pub async fn cleanup_low_importance(
        &self,
        max_to_delete: usize,
        min_importance: f32,
    ) -> Result<usize> {
        let low_importance = self
            .get_low_importance_memories(max_to_delete, min_importance)
            .await?;

        let mut deleted_count = 0;
        for record in &low_importance {
            self.delete(&record.id).await?;
            deleted_count += 1;
        }

        Ok(deleted_count)
    }

    /// Delete old memories based on age
    pub async fn cleanup_old_memories(
        &self,
        max_age_days: i64,
        max_to_delete: usize,
    ) -> Result<usize> {
        let cutoff = chrono::Utc::now().timestamp() - (max_age_days * 24 * 60 * 60);
        let db = self.db.lock().await;

        // First get IDs of old documents
        let mut stmt = db
            .prepare(
                "SELECT id FROM documents
                 WHERE created_at < ?1 AND importance_score < 0.7
                 ORDER BY created_at ASC
                 LIMIT ?2",
            )
            .map_err(|e| MemoryError::Database(e.to_string()))?;

        let ids: Vec<String> = stmt
            .query_map(rusqlite::params![cutoff, max_to_delete as i64], |row| {
                row.get(0)
            })
            .map_err(|e| MemoryError::Database(e.to_string()))?
            .filter_map(|r| r.ok())
            .collect();

        let mut deleted_count = 0;

        drop(stmt);

        for id in &ids {
            self.delete(id).await?;
            deleted_count += 1;
        }

        Ok(deleted_count)
    }

    /// Get memory statistics including importance distribution
    pub async fn get_memory_stats(&self) -> Result<super::ExtendedMemoryStats> {
        let total_count = self.count().await?;

        let db = self.db.lock().await;

        // Get average importance
        let avg_importance: f32 = db
            .query_row("SELECT AVG(importance_score) FROM documents", [], |row| {
                row.get(0)
            })
            .unwrap_or(0.0);

        // Get count by importance level
        let low_count: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM documents WHERE importance_score < 0.3",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);

        let medium_count: i64 = db
            .query_row("SELECT COUNT(*) FROM documents WHERE importance_score >= 0.3 AND importance_score < 0.7", [], |row| row.get(0))
            .unwrap_or(0);

        let high_count: i64 = db
            .query_row(
                "SELECT COUNT(*) FROM documents WHERE importance_score >= 0.7",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);

        Ok(super::ExtendedMemoryStats {
            total_count,
            avg_importance,
            low_importance_count: low_count as usize,
            medium_importance_count: medium_count as usize,
            high_importance_count: high_count as usize,
        })
    }

    /// Count total documents
    pub async fn count(&self) -> Result<usize> {
        let db = self.db.lock().await;

        let count: i64 = db
            .query_row("SELECT COUNT(*) FROM documents", [], |row| row.get(0))
            .map_err(|e| MemoryError::Database(e.to_string()))?;

        Ok(count as usize)
    }

    /// Clear all documents
    pub async fn clear(&self) -> Result<()> {
        let db = self.db.lock().await;

        db.execute("DELETE FROM documents", [])
            .map_err(|e| MemoryError::Database(format!("Failed to clear documents: {}", e)))?;

        db.execute("DELETE FROM embeddings", [])
            .map_err(|e| MemoryError::Database(format!("Failed to clear embeddings: {}", e)))?;

        Ok(())
    }

    /// Update the embedding dimension
    pub fn set_embedding_dim(&mut self, dim: usize) {
        self.embedding_dim = dim;
    }
}

/// Serialize a float vector to bytes
fn serialize_embedding(embedding: &[f32]) -> Vec<u8> {
    embedding.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// Deserialize bytes to a float vector
fn deserialize_embedding(bytes: &[u8]) -> Vec<f32> {
    bytes
        .chunks_exact(4)
        .map(|chunk| {
            let mut buf = [0u8; 4];
            buf.copy_from_slice(chunk);
            f32::from_le_bytes(buf)
        })
        .collect()
}

/// Calculate cosine similarity between two vectors
fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }

    let dot_product: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let norm_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let norm_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();

    if norm_a == 0.0 || norm_b == 0.0 {
        return 0.0;
    }

    dot_product / (norm_a * norm_b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_vector_store_creation() {
        let temp_dir = tempdir().unwrap();
        let db_path = temp_dir.path().join("test.vec");

        let store = VectorStore::new(&db_path).await;
        if let Err(ref e) = store {
            eprintln!("Error creating VectorStore: {:?}", e);
        }
        assert!(store.is_ok());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_insert_and_get() {
        let temp_dir = tempdir().unwrap();
        let db_path = temp_dir.path().join("test.vec");

        let store = VectorStore::new(&db_path).await.unwrap();

        let embedding = vec![0.1, 0.2, 0.3, 0.4];
        let id = store
            .insert("Test content", Some("test.txt"), None, &embedding)
            .await
            .unwrap();

        let record = store.get_by_id(&id).await.unwrap();
        assert!(record.is_some());
        let record = record.unwrap();
        assert_eq!(record.content, "Test content");
        assert_eq!(record.source, Some("test.txt".to_string()));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_delete() {
        let temp_dir = tempdir().unwrap();
        let db_path = temp_dir.path().join("test.vec");

        let store = VectorStore::new(&db_path).await.unwrap();

        let embedding = vec![0.1, 0.2, 0.3, 0.4];
        let id = store
            .insert("Test content", None, None, &embedding)
            .await
            .unwrap();

        store.delete(&id).await.unwrap();

        let record = store.get_by_id(&id).await.unwrap();
        assert!(record.is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_count() {
        let temp_dir = tempdir().unwrap();
        let db_path = temp_dir.path().join("test.vec");

        let store = VectorStore::new(&db_path).await.unwrap();

        assert_eq!(store.count().await.unwrap(), 0);

        let embedding = vec![0.1, 0.2, 0.3, 0.4];
        store
            .insert("Test 1", None, None, &embedding)
            .await
            .unwrap();
        store
            .insert("Test 2", None, None, &embedding)
            .await
            .unwrap();

        assert_eq!(store.count().await.unwrap(), 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_text_search() {
        let temp_dir = tempdir().unwrap();
        let db_path = temp_dir.path().join("test.vec");

        let store = VectorStore::new(&db_path).await.unwrap();

        let embedding = vec![0.1, 0.2, 0.3, 0.4];
        store
            .insert("Hello world from Rust", None, None, &embedding)
            .await
            .unwrap();
        store
            .insert("Python programming guide", None, None, &embedding)
            .await
            .unwrap();

        let results = store.search_text("Rust", 10).await.unwrap();
        assert_eq!(results.len(), 1);
        assert!(results[0].content.contains("Rust"));
    }

    #[test]
    fn test_cosine_similarity() {
        let a = vec![1.0, 0.0, 0.0];
        let b = vec![1.0, 0.0, 0.0];
        assert_eq!(cosine_similarity(&a, &b), 1.0);

        let c = vec![0.0, 1.0, 0.0];
        assert_eq!(cosine_similarity(&a, &c), 0.0);

        let d = vec![1.0, 1.0, 0.0];
        let similarity = cosine_similarity(&a, &d);
        assert!(similarity > 0.7 && similarity < 0.8);
    }

    #[test]
    fn test_embedding_serialization() {
        let original = vec![1.5, 2.5, 3.5, 4.5];
        let bytes = serialize_embedding(&original);
        let deserialized = deserialize_embedding(&bytes);
        assert_eq!(original, deserialized);
    }
}
