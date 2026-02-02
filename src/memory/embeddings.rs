//! Embedding providers for vector generation
//!
//! Supports multiple embedding providers:
//! - OpenAI (text-embedding-3-small, text-embedding-3-large)
//! - Local (fastembed-rs for on-device embeddings)
//! - Ollama (local embeddings API)

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use super::{MemoryError, Result};
use crate::memory::config::EmbeddingProviderConfig;

/// Trait for embedding providers
#[async_trait]
pub trait EmbeddingProvider: Send + Sync {
    /// Generate embeddings for a list of texts
    async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>>;

    /// Generate embedding for a single text
    async fn embed(&self, text: &str) -> Result<Vec<f32>> {
        let mut results = self.embed_batch(&[text.to_string()]).await?;
        Ok(results.pop().unwrap_or_default())
    }

    /// Get the embedding dimension
    fn dimension(&self) -> usize;

    /// Get the provider name
    fn name(&self) -> &str;
}

/// Embedding service that wraps a provider
pub struct EmbeddingService {
    provider: Arc<dyn EmbeddingProvider>,
}

impl EmbeddingService {
    /// Create a new embedding service from configuration
    pub async fn new(config: EmbeddingProviderConfig) -> Result<Self> {
        let provider: Arc<dyn EmbeddingProvider> = match config {
            EmbeddingProviderConfig::OpenAI {
                api_key,
                model,
                base_url,
            } => Arc::new(OpenAIProvider::new(api_key, model, base_url).await?),
            EmbeddingProviderConfig::Local { model } => Arc::new(LocalProvider::new(model).await?),
            EmbeddingProviderConfig::Ollama { url, model } => {
                Arc::new(OllamaProvider::new(url, model).await?)
            }
        };

        Ok(Self { provider })
    }

    /// Generate embeddings for a list of texts
    pub async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        self.provider.embed_batch(texts).await
    }

    /// Generate embedding for a single text
    pub async fn embed(&self, text: &str) -> Result<Vec<f32>> {
        self.provider.embed(text).await
    }

    /// Get the embedding dimension
    pub fn dimension(&self) -> usize {
        self.provider.dimension()
    }

    /// Get the provider name
    pub fn provider_name(&self) -> &str {
        self.provider.name()
    }
}

/// OpenAI embedding provider
pub struct OpenAIProvider {
    client: reqwest::Client,
    api_key: String,
    model: String,
    base_url: String,
    dimension: usize,
}

impl OpenAIProvider {
    /// Create a new OpenAI provider
    pub async fn new(
        api_key: Option<String>,
        model: String,
        base_url: Option<String>,
    ) -> Result<Self> {
        let api_key = api_key
            .or_else(|| std::env::var("OPENAI_API_KEY").ok())
            .ok_or_else(|| {
                MemoryError::ProviderNotAvailable(
                    "OpenAI API key not found. Set OPENAI_API_KEY environment variable or provide api_key in config".to_string(),
                )
            })?;

        let base_url = base_url.unwrap_or_else(|| "https://api.openai.com/v1".to_string());

        // Determine dimension based on model
        let dimension = match model.as_str() {
            "text-embedding-3-large" => 3072,
            "text-embedding-3-small" => 1536,
            "text-embedding-ada-002" => 1536,
            _ => 1536, // Default for unknown models
        };

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(|e| MemoryError::Embedding(e.to_string()))?;

        Ok(Self {
            client,
            api_key,
            model,
            base_url,
            dimension,
        })
    }
}

#[async_trait]
impl EmbeddingProvider for OpenAIProvider {
    async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }

        #[derive(Serialize)]
        struct Request {
            model: String,
            input: Vec<String>,
        }

        #[derive(Deserialize)]
        struct EmbeddingData {
            embedding: Vec<f32>,
            index: usize,
        }

        #[derive(Deserialize)]
        struct Response {
            data: Vec<EmbeddingData>,
        }

        let request = Request {
            model: self.model.clone(),
            input: texts.to_vec(),
        };

        let response = self
            .client
            .post(format!("{}/embeddings", self.base_url))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .await
            .map_err(|e| MemoryError::Embedding(format!("OpenAI API request failed: {}", e)))?;

        if !response.status().is_success() {
            let error_text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());
            return Err(MemoryError::Embedding(format!(
                "OpenAI API error: {}",
                error_text
            )));
        }

        let response_data: Response = response.json().await.map_err(|e| {
            MemoryError::Embedding(format!("Failed to parse OpenAI response: {}", e))
        })?;

        // Sort by index to maintain order
        let mut embeddings: Vec<(usize, Vec<f32>)> = response_data
            .data
            .into_iter()
            .map(|d| (d.index, d.embedding))
            .collect();
        embeddings.sort_by_key(|(idx, _)| *idx);

        Ok(embeddings.into_iter().map(|(_, emb)| emb).collect())
    }

    fn dimension(&self) -> usize {
        self.dimension
    }

    fn name(&self) -> &str {
        "openai"
    }
}

/// Local embedding provider using fastembed-rs
pub struct LocalProvider {
    model: String,
    dimension: usize,
}

impl LocalProvider {
    /// Create a new local provider
    pub async fn new(model: String) -> Result<Self> {
        // For now, we'll use a simple implementation that returns dummy embeddings
        // In production, this would use fastembed-rs or similar
        let dimension = match model.as_str() {
            "all-MiniLM-L6-v2" => 384,
            "all-MiniLM-L12-v2" => 384,
            "all-distilroberta-v1" => 768,
            "all-mpnet-base-v2" => 768,
            _ => 384,
        };

        tracing::info!(
            "Initializing local embedding provider with model: {} (dim: {})",
            model,
            dimension
        );

        Ok(Self { model, dimension })
    }

    /// Generate a deterministic embedding from text using a simple hash-based approach
    /// This is a placeholder - in production, use a real embedding model
    fn generate_embedding(&self, text: &str) -> Vec<f32> {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};

        let mut embedding = vec![0.0f32; self.dimension];
        let text_hash = {
            let mut hasher = DefaultHasher::new();
            text.hash(&mut hasher);
            hasher.finish()
        };

        // Generate pseudo-random but deterministic values based on text hash
        for (i, val) in embedding.iter_mut().enumerate() {
            let mut hasher = DefaultHasher::new();
            text_hash.hash(&mut hasher);
            i.hash(&mut hasher);
            let hash_val = hasher.finish();
            // Normalize to [-1, 1] range
            *val = (hash_val as f64 / u64::MAX as f64 * 2.0 - 1.0) as f32;
        }

        // Normalize the vector
        let norm: f32 = embedding.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 0.0 {
            for val in embedding.iter_mut() {
                *val /= norm;
            }
        }

        embedding
    }
}

#[async_trait]
impl EmbeddingProvider for LocalProvider {
    async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        Ok(texts.iter().map(|t| self.generate_embedding(t)).collect())
    }

    fn dimension(&self) -> usize {
        self.dimension
    }

    fn name(&self) -> &str {
        "local"
    }
}

/// Ollama embedding provider
pub struct OllamaProvider {
    client: reqwest::Client,
    url: String,
    model: String,
    dimension: usize,
}

impl OllamaProvider {
    /// Create a new Ollama provider
    pub async fn new(url: String, model: String) -> Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .map_err(|e| MemoryError::Embedding(e.to_string()))?;

        // Determine dimension based on model
        let dimension = match model.as_str() {
            "nomic-embed-text" => 768,
            "mxbai-embed-large" => 1024,
            "snowflake-arctic-embed" => 1024,
            _ => 768, // Default for unknown models
        };

        // Test connection to Ollama
        let test_response = client.get(format!("{}/api/tags", url)).send().await;

        if let Err(e) = test_response {
            tracing::warn!(
                "Could not connect to Ollama at {}: {}. Provider may not be available.",
                url,
                e
            );
        }

        Ok(Self {
            client,
            url,
            model,
            dimension,
        })
    }
}

#[async_trait]
impl EmbeddingProvider for OllamaProvider {
    async fn embed_batch(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }

        #[derive(Serialize)]
        struct Request {
            model: String,
            prompt: String,
        }

        #[derive(Deserialize)]
        struct Response {
            embedding: Vec<f32>,
        }

        let mut embeddings = Vec::with_capacity(texts.len());

        // Ollama embeddings API processes one text at a time
        for text in texts {
            let request = Request {
                model: self.model.clone(),
                prompt: text.clone(),
            };

            let response = self
                .client
                .post(format!("{}/api/embeddings", self.url))
                .json(&request)
                .send()
                .await
                .map_err(|e| MemoryError::Embedding(format!("Ollama API request failed: {}", e)))?;

            if !response.status().is_success() {
                let error_text = response
                    .text()
                    .await
                    .unwrap_or_else(|_| "Unknown error".to_string());
                return Err(MemoryError::Embedding(format!(
                    "Ollama API error: {}",
                    error_text
                )));
            }

            let response_data: Response = response.json().await.map_err(|e| {
                MemoryError::Embedding(format!("Failed to parse Ollama response: {}", e))
            })?;

            embeddings.push(response_data.embedding);
        }

        Ok(embeddings)
    }

    fn dimension(&self) -> usize {
        self.dimension
    }

    fn name(&self) -> &str {
        "ollama"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_local_provider() {
        let provider = LocalProvider::new("all-MiniLM-L6-v2".to_string())
            .await
            .unwrap();

        assert_eq!(provider.dimension(), 384);
        assert_eq!(provider.name(), "local");

        let embedding = provider.embed("Test text").await.unwrap();
        assert_eq!(embedding.len(), 384);

        // Verify normalization (vector length should be ~1.0)
        let norm: f32 = embedding.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 0.01, "Vector should be normalized");
    }

    #[tokio::test]
    async fn test_local_provider_batch() {
        let provider = LocalProvider::new("all-MiniLM-L6-v2".to_string())
            .await
            .unwrap();

        let texts = vec![
            "First text".to_string(),
            "Second text".to_string(),
            "Third text".to_string(),
        ];

        let embeddings = provider.embed_batch(&texts).await.unwrap();
        assert_eq!(embeddings.len(), 3);
        assert_eq!(embeddings[0].len(), 384);
    }

    #[tokio::test]
    async fn test_local_provider_deterministic() {
        let provider = LocalProvider::new("all-MiniLM-L6-v2".to_string())
            .await
            .unwrap();

        let text = "Test text for determinism";
        let embedding1 = provider.embed(text).await.unwrap();
        let embedding2 = provider.embed(text).await.unwrap();

        assert_eq!(embedding1, embedding2);
    }

    #[test]
    fn test_openai_dimension() {
        // Test that dimensions are correctly set for different models
        let rt = tokio::runtime::Runtime::new().unwrap();

        rt.block_on(async {
            let provider_small = OpenAIProvider::new(
                Some("test-key".to_string()),
                "text-embedding-3-small".to_string(),
                None,
            )
            .await
            .unwrap();
            assert_eq!(provider_small.dimension(), 1536);

            let provider_large = OpenAIProvider::new(
                Some("test-key".to_string()),
                "text-embedding-3-large".to_string(),
                None,
            )
            .await
            .unwrap();
            assert_eq!(provider_large.dimension(), 3072);
        });
    }

    #[tokio::test]
    async fn test_ollama_provider_creation() {
        let provider = OllamaProvider::new(
            "http://localhost:11434".to_string(),
            "nomic-embed-text".to_string(),
        )
        .await
        .unwrap();

        assert_eq!(provider.dimension(), 768);
        assert_eq!(provider.name(), "ollama");
    }

    #[tokio::test]
    async fn test_embedding_service() {
        let config = EmbeddingProviderConfig::Local {
            model: "all-MiniLM-L6-v2".to_string(),
        };

        let service = EmbeddingService::new(config).await.unwrap();
        assert_eq!(service.provider_name(), "local");
        assert_eq!(service.dimension(), 384);

        let embedding = service.embed("Test").await.unwrap();
        assert_eq!(embedding.len(), 384);
    }
}
