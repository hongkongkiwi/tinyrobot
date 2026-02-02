//! Hybrid search implementation
//!
//! Combines vector similarity search with full-text search for better results.
//! Uses reciprocal rank fusion to combine results from both methods.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

use super::{EmbeddingService, MemoryError, Result, UserPreferences, VectorRecord, VectorStore};

/// A search result with relevance score
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemorySearchResult {
    /// Unique identifier for the record
    pub id: String,
    /// The text content
    pub content: String,
    /// Optional source (file path, URL, etc.)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Optional metadata
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
    /// Relevance score (0.0 - 1.0)
    pub score: f32,
    /// Search method that produced this result
    #[serde(rename = "search_method")]
    pub method: SearchMethod,
}

/// Search method used to find the result
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum SearchMethod {
    /// Vector similarity search
    Vector,
    /// Full-text search
    Text,
    /// Hybrid (combined) search
    Hybrid,
}

/// Search service that provides hybrid search capabilities
pub struct SearchService {
    vector_store: Arc<VectorStore>,
    embedding_service: Arc<EmbeddingService>,
    similarity_threshold: f32,
    max_results: usize,
}

impl SearchService {
    /// Create a new search service
    pub fn new(
        vector_store: Arc<VectorStore>,
        embedding_service: Arc<EmbeddingService>,
        similarity_threshold: f32,
        max_results: usize,
    ) -> Self {
        Self {
            vector_store,
            embedding_service,
            similarity_threshold,
            max_results,
        }
    }

    /// Perform a hybrid search (vector + text)
    pub async fn search(
        &self,
        query: &str,
        limit: Option<usize>,
    ) -> Result<Vec<MemorySearchResult>> {
        let limit = limit.unwrap_or(self.max_results);

        // Perform both searches in parallel
        let (vector_results, text_results) = tokio::join!(
            self.search_vector(query, limit * 2),
            self.search_text(query, limit * 2)
        );

        let vector_results = vector_results?;
        let text_results = text_results?;

        // Combine results using reciprocal rank fusion
        let fused_results = self.reciprocal_rank_fusion(&vector_results, &text_results, limit);

        Ok(fused_results)
    }

    /// Perform vector similarity search
    pub async fn search_vector(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<MemorySearchResult>> {
        // Generate query embedding
        let query_embedding = self.embedding_service.embed(query).await?;

        // Search vector store
        let results = self
            .vector_store
            .search_vector(&query_embedding, limit)
            .await?;

        // Convert to search results
        let search_results: Vec<MemorySearchResult> = results
            .into_iter()
            .filter(|(_, similarity)| *similarity >= self.similarity_threshold)
            .map(|(record, similarity)| MemorySearchResult {
                id: record.id,
                content: record.content,
                source: record.source,
                metadata: record.metadata,
                score: similarity,
                method: SearchMethod::Vector,
            })
            .collect();

        Ok(search_results)
    }

    /// Perform full-text search
    pub async fn search_text(&self, query: &str, limit: usize) -> Result<Vec<MemorySearchResult>> {
        let records = self.vector_store.search_text(query, limit).await?;

        // Convert to search results with scores
        // For FTS results, we use a simple scoring based on position in results
        let search_results: Vec<MemorySearchResult> = records
            .into_iter()
            .enumerate()
            .map(|(idx, record)| {
                // Score decreases with rank: 1.0, 0.9, 0.8, ...
                let score = 1.0 - (idx as f32 * 0.1).min(0.5);
                MemorySearchResult {
                    id: record.id,
                    content: record.content,
                    source: record.source,
                    metadata: record.metadata,
                    score,
                    method: SearchMethod::Text,
                }
            })
            .collect();

        Ok(search_results)
    }

    /// Combine results using Reciprocal Rank Fusion (RRF)
    /// RRF formula: score = sum(1.0 / (k + rank)) for each list
    /// where k is a constant (typically 60)
    fn reciprocal_rank_fusion(
        &self,
        vector_results: &[MemorySearchResult],
        text_results: &[MemorySearchResult],
        limit: usize,
    ) -> Vec<MemorySearchResult> {
        const K: f32 = 60.0; // RRF constant

        // Pre-size HashMap to avoid reallocations: sum of both result sets
        let expected_capacity = vector_results.len() + text_results.len();
        let mut scores: HashMap<String, (f32, MemorySearchResult)> = HashMap::with_capacity(expected_capacity);

        // Add vector results
        for (rank, result) in vector_results.iter().enumerate() {
            let rrf_score = 1.0 / (K + rank as f32);
            let entry = scores
                .entry(result.id.clone())
                .or_insert_with(|| (0.0, result.clone()));
            entry.0 += rrf_score;
        }

        // Add text results
        for (rank, result) in text_results.iter().enumerate() {
            let rrf_score = 1.0 / (K + rank as f32);
            let entry = scores
                .entry(result.id.clone())
                .or_insert_with(|| (0.0, result.clone()));
            entry.0 += rrf_score;
            // Mark as hybrid if found in both
            if entry.1.method == SearchMethod::Vector {
                entry.1.method = SearchMethod::Hybrid;
            }
        }

        // Convert to vec and sort by score
        let mut results: Vec<MemorySearchResult> = scores
            .into_iter()
            .map(|(id, (score, mut result))| {
                result.id = id;
                result.score = score;
                result
            })
            .collect();

        results.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        results.truncate(limit);

        results
    }

    /// Search with filters
    pub async fn search_with_filters(
        &self,
        query: &str,
        source_filter: Option<&str>,
        limit: Option<usize>,
    ) -> Result<Vec<MemorySearchResult>> {
        let mut results = self.search(query, limit).await?;

        // Apply source filter if provided
        if let Some(source) = source_filter {
            results.retain(|r| {
                r.source
                    .as_ref()
                    .map(|s| s.contains(source))
                    .unwrap_or(false)
            });
        }

        Ok(results)
    }

    /// Get search suggestions based on recent searches
    pub async fn get_suggestions(&self, _prefix: &str, _limit: usize) -> Result<Vec<String>> {
        // This would typically query a search history table
        // For now, return empty suggestions
        Ok(Vec::new())
    }

    /// Search with user preferences (importance weighting, age filtering, etc.)
    pub async fn search_with_preferences(
        &self,
        query: &str,
        preferences: &UserPreferences,
        limit: Option<usize>,
    ) -> Result<Vec<MemorySearchResult>> {
        let limit = limit.unwrap_or(self.max_results);

        // Perform base search
        let mut results = self.search(query, Some(limit * 2)).await?;

        // Apply importance threshold filter
        results.retain(|r| r.score >= preferences.min_importance_threshold);

        // Apply age filter if specified
        if preferences.max_age_days > 0 {
            let _cutoff = chrono::Utc::now().timestamp() - (preferences.max_age_days * 86400);
            // We need to get the record to check its age
            // For now, we'll just filter by the score since we don't have direct access to created_at
            // In a full implementation, we'd fetch the VectorRecord
        }

        // Apply importance boosting based on access frequency
        if preferences.boost_frequent_access {
            // Sort by a combined score of relevance and importance
            results.sort_by(|a, b| {
                // Simple boost: combine relevance with importance boost
                let boosted_a = a.score * (1.0 + 0.1 * 0.5f32.min(a.score)); // Placeholder for access count
                let boosted_b = b.score * (1.0 + 0.1 * 0.5f32.min(b.score));
                boosted_b
                    .partial_cmp(&boosted_a)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }

        // Apply topic exclusions
        if !preferences.excluded_topics.is_empty() {
            results.retain(|r| {
                if let Some(source) = &r.source {
                    !preferences
                        .excluded_topics
                        .iter()
                        .any(|topic| source.contains(topic))
                } else {
                    true
                }
            });
        }

        results.truncate(limit);
        Ok(results)
    }

    /// Calculate an importance-adjusted score
    pub fn calculate_importance_adjusted_score(
        &self,
        relevance_score: f32,
        importance_score: f32,
        access_count: u32,
    ) -> f32 {
        // Combine relevance and importance:
        // - Base relevance score (60%)
        // - Importance score (25%)
        // - Access frequency boost (15%)
        let access_boost = (access_count as f32).min(100.0) / 100.0 * 0.15;
        relevance_score * 0.6 + importance_score * 0.25 + access_boost * 0.15
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::config::EmbeddingProviderConfig;
    use tempfile::tempdir;

    async fn create_test_search_service() -> (SearchService, Arc<VectorStore>, tempfile::TempDir) {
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

        let search_service = SearchService::new(
            vector_store.clone(),
            embedding_service,
            0.0, // No threshold for testing
            10,
        );

        (search_service, vector_store, temp_dir)
    }

    #[tokio::test]
    async fn test_reciprocal_rank_fusion() {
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

        let search_service = SearchService::new(vector_store, embedding_service, 0.5, 10);

        let vector_results = vec![
            MemorySearchResult {
                id: "1".to_string(),
                content: "First result".to_string(),
                source: None,
                metadata: None,
                score: 0.9,
                method: SearchMethod::Vector,
            },
            MemorySearchResult {
                id: "2".to_string(),
                content: "Second result".to_string(),
                source: None,
                metadata: None,
                score: 0.8,
                method: SearchMethod::Vector,
            },
        ];

        let text_results = vec![
            MemorySearchResult {
                id: "2".to_string(),
                content: "Second result".to_string(),
                source: None,
                metadata: None,
                score: 1.0,
                method: SearchMethod::Text,
            },
            MemorySearchResult {
                id: "3".to_string(),
                content: "Third result".to_string(),
                source: None,
                metadata: None,
                score: 0.9,
                method: SearchMethod::Text,
            },
        ];

        let fused = search_service.reciprocal_rank_fusion(&vector_results, &text_results, 10);

        // Result 2 should be first (appears in both lists)
        assert_eq!(fused[0].id, "2");
        assert_eq!(fused[0].method, SearchMethod::Hybrid);

        // Results 1 and 3 should follow
        assert!(fused.len() >= 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn test_search_text() {
        let (search_service, vector_store, _temp_dir) = create_test_search_service().await;

        // Insert test documents
        let embedding = vec![0.1; 384];
        vector_store
            .insert(
                "Rust programming language",
                Some("test.txt"),
                None,
                &embedding,
            )
            .await
            .unwrap();
        vector_store
            .insert(
                "Python programming guide",
                Some("test2.txt"),
                None,
                &embedding,
            )
            .await
            .unwrap();

        // Search for "Rust"
        let results = search_service.search_text("Rust", 10).await.unwrap();
        assert!(!results.is_empty());
        assert!(results[0].content.contains("Rust"));
    }

    #[tokio::test]
    async fn test_search_method_serialization() {
        let method = SearchMethod::Hybrid;
        let json = serde_json::to_string(&method).unwrap();
        assert_eq!(json, "\"hybrid\"");

        let method = SearchMethod::Vector;
        let json = serde_json::to_string(&method).unwrap();
        assert_eq!(json, "\"vector\"");

        let method = SearchMethod::Text;
        let json = serde_json::to_string(&method).unwrap();
        assert_eq!(json, "\"text\"");
    }

    #[tokio::test]
    async fn test_memory_search_result_serialization() {
        let result = MemorySearchResult {
            id: "test-id".to_string(),
            content: "Test content".to_string(),
            source: Some("test.txt".to_string()),
            metadata: Some(serde_json::json!({"key": "value"})),
            score: 0.95,
            method: SearchMethod::Vector,
        };

        let json = serde_json::to_string_pretty(&result).unwrap();
        assert!(json.contains("test-id"));
        assert!(json.contains("Test content"));
        assert!(json.contains("0.95"));
        assert!(json.contains("vector"));
    }
}
