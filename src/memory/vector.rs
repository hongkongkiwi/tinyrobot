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

/// Vector store configuration
#[derive(Debug, Clone, Default)]
pub struct VectorStoreConfig {
    /// Path to sqlite-vec extension (optional, auto-detected if not provided)
    pub extension_path: Option<String>,
    /// Enable vector search (disable for fallback mode)
    pub enabled: bool,
}

impl VectorStoreConfig {
    /// Create default configuration
    pub fn new() -> Self {
        Self::default()
    }

    /// Enable/disable vector search
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Set sqlite-vec extension path
    pub fn with_extension_path(mut self, path: String) -> Self {
        self.extension_path = Some(path);
        self
    }
}

/// Vector store using sqlite-vec
pub struct VectorStore {
    /// SQLite connection pool
    db: Arc<Mutex<rusqlite::Connection>>,
    /// Dimension of embeddings
    embedding_dim: usize,
    /// Vector search availability status
    vector_available: Arc<Mutex<bool>>,
    /// Vector search load error (if any)
    vector_error: Arc<Mutex<Option<String>>>,
    /// Configuration
    config: VectorStoreConfig,
}

impl VectorStore {
    /// Create a new vector store at the given path
    pub async fn new(path: &Path) -> Result<Self> {
        Self::new_with_config(path, VectorStoreConfig::new()).await
    }

    /// Create a new vector store with custom configuration
    pub async fn new_with_config(path: &Path, config: VectorStoreConfig) -> Result<Self> {
        let path = path.to_path_buf();
        // Clone extension_path to avoid moving config
        let extension_path = config.extension_path.clone();

        // Use spawn_blocking for synchronous SQLite operations
        let (db, embedding_dim, vector_available, vector_error) = tokio::task::spawn_blocking(
            move || -> Result<(rusqlite::Connection, usize, bool, Option<String>)> {
                let conn = rusqlite::Connection::open(&path)
                    .map_err(|e| MemoryError::Database(format!("Failed to open database: {}", e)))?;

                // Enable foreign keys for better concurrency
                conn.execute("PRAGMA foreign_keys = ON", [])
                    .map_err(|e| MemoryError::Database(e.to_string()))?;

                // Enable load extension
                conn.execute("PRAGMA load_extension = ON", [])
                    .map_err(|e| MemoryError::Database(e.to_string()))?;

                // Try to load sqlite-vec extension
                let mut vector_available = false;
                let mut vector_error = None;

                if config.enabled {
                    match load_sqlite_vec_extension(&conn, extension_path.as_deref()) {
                        Ok(_) => {
                            vector_available = true;
                            tracing::info!("sqlite-vec extension loaded successfully");
                        }
                        Err(e) => {
                            vector_error = Some(e.to_string());
                            tracing::warn!(
                                "sqlite-vec extension not available, using fallback BLOB storage: {}",
                                e
                            );
                        }
                    }
                }

                // Get embedding dimension from config or detect from existing tables
                let embedding_dim = detect_embedding_dimension(&conn).unwrap_or(384);

                Ok((conn, embedding_dim, vector_available, vector_error))
            },
        )
        .await
        .map_err(|e| MemoryError::Database(format!("Task failed: {}", e)))??;

        let db = Arc::new(Mutex::new(db));
        let store = Self {
            db,
            embedding_dim,
            vector_available: Arc::new(Mutex::new(vector_available)),
            vector_error: Arc::new(Mutex::new(vector_error)),
            config,
        };

        // Initialize schema
        store.init_schema().await?;

        Ok(store)
    }

    /// Check if vector search is available
    pub async fn is_vector_available(&self) -> bool {
        *self.vector_available.lock().await
    }

    /// Get vector search error if any
    pub async fn vector_error(&self) -> Option<String> {
        self.vector_error.lock().await.clone()
    }

    /// Get the embedding dimension
    pub fn embedding_dim(&self) -> usize {
        self.embedding_dim
    }

    /// Set the embedding dimension
    pub fn set_embedding_dim(&mut self, dim: usize) {
        self.embedding_dim = dim;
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
        // We'll create a virtual table for sqlite-vec if available
        let vector_available = *self.vector_available.lock().await;

        if vector_available {
            // Create sqlite-vec virtual table using vec0
            // Format: FLOAT[dimension] for fixed-size vectors
            let create_table_sql = format!(
                "CREATE VIRTUAL TABLE IF NOT EXISTS embeddings_vec USING vec0(
                    id TEXT PRIMARY KEY,
                    embedding FLOAT[{}]
                )",
                self.embedding_dim
            );

            match db.execute(&create_table_sql, []) {
                Ok(_) => {
                    tracing::info!(
                        "Created sqlite-vec virtual table with dimension {}",
                        self.embedding_dim
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        "Failed to create vec0 table, falling back to BLOB storage: {}",
                        e
                    );
                    let mut guard = self.vector_available.lock().await;
                    *guard = false;
                }
            }
        }

        // Create fallback BLOB embeddings table (always available)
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
        let count: i64 = db
            .query_row(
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

        // Store embedding using sqlite-vec if available, otherwise fallback to BLOB
        let vector_available = *self.vector_available.lock().await;

        if vector_available {
            // Try to use sqlite-vec virtual table
            let embedding_bytes = serialize_embedding_to_blob(embedding);
            let insert_sql = format!(
                "INSERT INTO embeddings_vec (id, embedding) VALUES (?, ?)",
            );

            match db.execute(&insert_sql, rusqlite::params![&id, &embedding_bytes]) {
                Ok(_) => {
                    tracing::debug!("Inserted embedding into sqlite-vec table");
                }
                Err(e) => {
                    tracing::warn!(
                        "Failed to insert into vec0 table, using BLOB fallback: {}",
                        e
                    );
                    // Fallback to BLOB storage
                    let blob_bytes = serialize_embedding(embedding);
                    db.execute(
                        "INSERT INTO embeddings (id, document_id, vector) VALUES (?1, ?2, ?3)",
                        rusqlite::params![&id, &id, &blob_bytes],
                    )
                    .map_err(|e| {
                        MemoryError::Database(format!("Failed to insert embedding: {}", e))
                    })?;
                }
            }
        } else {
            // Use BLOB storage as fallback
            let blob_bytes = serialize_embedding(embedding);
            db.execute(
                "INSERT INTO embeddings (id, document_id, vector) VALUES (?1, ?2, ?3)",
                rusqlite::params![&id, &id, &blob_bytes],
            )
            .map_err(|e| MemoryError::Database(format!("Failed to insert embedding: {}", e)))?;
        }

        Ok(id)
    }

    /// Delete a document by ID
    pub async fn delete(&self, id: &str) -> Result<()> {
        let db = self.db.lock().await;

        // Delete from sqlite-vec table if available
        let vector_available = *self.vector_available.lock().await;

        if vector_available {
            if let Err(e) = db.execute("DELETE FROM embeddings_vec WHERE id = ?1", [id]) {
                tracing::debug!("Failed to delete from vec0 table: {}", e);
            }
        }

        // Delete from BLOB table
        if let Err(e) = db.execute("DELETE FROM embeddings WHERE document_id = ?1", [id]) {
            tracing::debug!("Failed to delete from blob table: {}", e);
        }

        // Delete from documents table (cascades to FTS via trigger)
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
                    )
                    .map_err(|e| MemoryError::Database(e.to_string()))?;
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

    /// Search documents by vector similarity using sqlite-vec
    pub async fn search_vector(
        &self,
        query_embedding: &[f32],
        limit: usize,
    ) -> Result<Vec<(VectorRecord, f32)>> {
        let vector_available = *self.vector_available.lock().await;

        if vector_available {
            self.search_vector_with_sqlite_vec(query_embedding, limit).await
        } else {
            self.search_vector_fallback(query_embedding, limit).await
        }
    }

    /// Search using sqlite-vec extension (vec0 virtual table)
    async fn search_vector_with_sqlite_vec(
        &self,
        query_embedding: &[f32],
        limit: usize,
    ) -> Result<Vec<(VectorRecord, f32)>> {
        let db = self.db.lock().await;

        // Serialize query embedding to blob format
        let query_blob = serialize_embedding_to_blob(query_embedding);

        // Use sqlite-vec KNN search with L2 distance
        // vec0 supports similarity search with k-nearest neighbors
        let search_sql = format!(
            "SELECT
                ev.id,
                ev.distance,
                d.id as doc_id,
                d.content,
                d.source,
                d.metadata,
                d.created_at,
                d.importance_score,
                d.access_count,
                d.last_accessed
             FROM embeddings_vec ev
             JOIN documents d ON ev.id = d.id
             WHERE embedding MATCH ?
             ORDER BY ev.distance ASC
             LIMIT ?"
        );

        let mut stmt = db
            .prepare(&search_sql)
            .map_err(|e| MemoryError::Database(format!("Failed to prepare vector search: {}", e)))?;

        // Convert distance to similarity score (L2 distance -> similarity)
        // Lower distance = higher similarity
        let records: Result<Vec<(VectorRecord, f32)>> = stmt
            .query_map(rusqlite::params![&query_blob, limit as i64], |row| {
                let distance: f32 = row.get(1)?;
                let metadata_str: String = row.get(5)?;
                let metadata = serde_json::from_str(&metadata_str).ok();
                let last_accessed: Option<i64> = row.get(9).ok();

                // Convert L2 distance to similarity score (approximate)
                // Similarity = 1 / (1 + distance), then normalized to [0, 1]
                let max_dist = 100.0; // Approximate max distance for normalization
                let similarity = (1.0 - (distance / max_dist).min(1.0)).max(0.0);

                let record = VectorRecord {
                    id: row.get(2)?,
                    content: row.get(3)?,
                    source: row.get(4)?,
                    metadata,
                    embedding: None,
                    created_at: row.get(6)?,
                    importance_score: row.get(7)?,
                    access_count: row.get(8)?,
                    last_accessed,
                };

                Ok((record, similarity))
            })
            .map_err(|e| MemoryError::Database(e.to_string()))?
            .map(|r| r.map_err(|e| MemoryError::Database(e.to_string())))
            .collect();

        records
    }

    /// Fallback vector search using brute-force cosine similarity
    async fn search_vector_fallback(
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

            // Try sqlite-vec table first
            let mut stmt = db
                .prepare("SELECT id, embedding FROM embeddings_vec")
                .ok();

            let mut results: Vec<(String, Vec<f32>)> = Vec::new();

            if let Some(ref mut stmt) = stmt {
                results = stmt
                    .query_map([], |row| {
                        let id: String = row.get(0)?;
                        let embedding_bytes: Vec<u8> = row.get(1)?;
                        let vector = deserialize_embedding_from_blob(&embedding_bytes);
                        Ok((id, vector))
                    })
                    .map_err(|e| MemoryError::Database(e.to_string()))?
                    .filter_map(|r| r.ok())
                    .collect();
            }

            // If sqlite-vec table is empty or failed, use BLOB table
            if results.is_empty() {
                let mut stmt = db
                    .prepare("SELECT id, document_id, vector FROM embeddings")
                    .map_err(|e| MemoryError::Database(e.to_string()))?;

                results = stmt
                    .query_map([], |row| {
                        let id: String = row.get(0)?;
                        let _doc_id: String = row.get(1)?;
                        let vector_bytes: Vec<u8> = row.get(2)?;
                        let vector = deserialize_embedding(&vector_bytes);
                        Ok((id, vector))
                    })
                    .map_err(|e| MemoryError::Database(e.to_string()))?
                    .filter_map(|r| r.ok())
                    .collect();
            }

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
            similarities.sort_by(|a, b| {
                b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal)
            });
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
            .query_row(
                "SELECT COUNT(*) FROM documents WHERE importance_score >= 0.3 AND importance_score < 0.7",
                [],
                |row| row.get(0),
            )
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

        db.execute("DELETE FROM embeddings_vec", [])
            .ok(); // Table may not exist

        db.execute("DELETE FROM embeddings", [])
            .map_err(|e| MemoryError::Database(format!("Failed to clear embeddings: {}", e)))?;

        Ok(())
    }
}

/// Load sqlite-vec extension
fn load_sqlite_vec_extension(
    conn: &rusqlite::Connection,
    extension_path: Option<&str>,
) -> std::result::Result<(), String> {
    // Try to load the sqlite-vec extension
    // First, try loading from the auto-detected path or npm package location
    if let Some(path) = extension_path {
        unsafe {
            conn.load_extension_enable()
                .map_err(|e| format!("Failed to enable extension: {}", e))?;
            conn.load_extension(path, None)
                .map_err(|e| format!("Failed to load extension: {}", e))
        }
    } else {
        // Try common locations for sqlite-vec
        let possible_paths: Vec<&str> = vec![
            // macOS Homebrew
            "/opt/homebrew/lib/libsqlite-vec.dylib",
            // Linux
            "/usr/lib/libsqlite-vec.so",
        ];

        for path in possible_paths {
            unsafe {
                conn.load_extension_enable()
                    .map_err(|e| format!("Failed to enable extension: {}", e))?;
                if conn.load_extension(path, None).is_ok() {
                    return Ok(());
                }
            }
        }

        // Try using the sqlx approach with raw_load_extension
        // sqlite-vec is bundled with some packages
        Err("Could not find sqlite-vec extension".to_string())
    }
}

/// Detect embedding dimension from existing data
fn detect_embedding_dimension(conn: &rusqlite::Connection) -> Option<usize> {
    // Check if we have existing embeddings in sqlite-vec table
    if let Ok(mut stmt) = conn.prepare("SELECT embedding FROM embeddings_vec LIMIT 1") {
        if let Ok(mut rows) = stmt.query_map([], |row| {
            row.get::<_, Vec<u8>>(0)
        }) {
            if let Some(Ok(embedding)) = rows.next() {
                // Estimate dimension from blob size (4 bytes per float)
                let dim = embedding.len() / 4;
                if dim > 0 {
                    return Some(dim);
                }
            }
        }
    }

    // Check BLOB table
    if let Ok(mut stmt) = conn.prepare("SELECT vector FROM embeddings LIMIT 1") {
        if let Ok(mut rows) = stmt.query_map([], |row| {
            row.get::<_, Vec<u8>>(0)
        }) {
            if let Some(Ok(vector)) = rows.next() {
                let dim = vector.len() / 4;
                if dim > 0 {
                    return Some(dim);
                }
            }
        }
    }

    None
}

/// Serialize a float vector to bytes (for BLOB storage)
fn serialize_embedding(embedding: &[f32]) -> Vec<u8> {
    embedding.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// Serialize a float vector to sqlite-vec blob format
fn serialize_embedding_to_blob(embedding: &[f32]) -> Vec<u8> {
    // sqlite-vec expects raw float bytes
    embedding.iter().flat_map(|f| f.to_le_bytes()).collect()
}

/// Deserialize bytes to a float vector (from BLOB storage)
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

/// Deserialize bytes to a float vector (from sqlite-vec blob)
fn deserialize_embedding_from_blob(bytes: &[u8]) -> Vec<f32> {
    deserialize_embedding(bytes)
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
