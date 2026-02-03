//! Memory system configuration

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Memory system configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryConfig {
    /// Whether the memory system is enabled
    #[serde(default = "default_enabled")]
    pub enabled: bool,

    /// Path to the vector store database
    #[serde(default = "default_vector_store_path")]
    pub vector_store_path: String,

    /// Embedding provider configuration
    #[serde(default)]
    pub embedding_provider: EmbeddingProviderConfig,

    /// Auto-indexing configuration
    #[serde(default)]
    pub auto_index: AutoIndexConfig,

    /// Maximum number of search results to return
    #[serde(default = "default_max_results")]
    pub max_results: usize,

    /// Minimum similarity threshold for search results (0.0 - 1.0)
    #[serde(default = "default_similarity_threshold")]
    pub similarity_threshold: f32,

    /// Storage limits for memory management
    #[serde(default)]
    pub storage_limits: StorageLimitConfig,

    /// Data retention configuration
    #[serde(default)]
    pub retention: RetentionConfig,

    /// Privacy configuration
    #[serde(default)]
    pub privacy: PrivacyConfig,

    /// sqlite-vec vector search configuration
    #[serde(default)]
    pub vector_search: VectorSearchConfig,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        Self {
            enabled: default_enabled(),
            vector_store_path: default_vector_store_path(),
            embedding_provider: EmbeddingProviderConfig::default(),
            auto_index: AutoIndexConfig::default(),
            max_results: default_max_results(),
            similarity_threshold: default_similarity_threshold(),
            storage_limits: StorageLimitConfig::default(),
            retention: RetentionConfig::default(),
            privacy: PrivacyConfig::default(),
            vector_search: VectorSearchConfig::default(),
        }
    }
}

impl MemoryConfig {
    /// Load configuration from environment variables and default paths
    pub fn from_env() -> Self {
        // Check for TINYROBOT_MEMORY_CONFIG or load from main config
        if let Ok(config_json) = std::env::var("TINYROBOT_MEMORY_CONFIG") {
            if let Ok(config) = serde_json::from_str(&config_json) {
                return config;
            }
        }

        // Try to load from config file via the config module
        if let Ok(config) = crate::config::load_config() {
            if let Some(memory_config) = config.get("memory") {
                if let Ok(config) = serde_json::from_value(memory_config.clone()) {
                    return config;
                }
            }
        }

        Self::default()
    }

    /// Get the vector store path as a PathBuf
    pub fn vector_store_path(&self) -> crate::memory::Result<PathBuf> {
        let path = if self.vector_store_path.starts_with("~/") {
            let home = dirs::home_dir().ok_or_else(|| {
                crate::memory::MemoryError::Config("Could not find home directory".to_string())
            })?;
            home.join(&self.vector_store_path[2..])
        } else {
            PathBuf::from(&self.vector_store_path)
        };

        Ok(path)
    }
}

/// Embedding provider configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "provider")]
pub enum EmbeddingProviderConfig {
    /// OpenAI embedding provider
    #[serde(rename = "openai")]
    OpenAI {
        /// API key (optional, falls back to OPENAI_API_KEY env var)
        #[serde(skip_serializing_if = "Option::is_none")]
        api_key: Option<String>,
        /// Model to use
        #[serde(default = "default_openai_model")]
        model: String,
        /// API base URL (optional, for custom endpoints)
        #[serde(skip_serializing_if = "Option::is_none")]
        base_url: Option<String>,
    },
    /// Local embedding provider using fastembed-rs
    #[serde(rename = "local")]
    Local {
        /// Model name or path
        #[serde(default = "default_local_model")]
        model: String,
    },
    /// Ollama embedding provider
    #[serde(rename = "ollama")]
    Ollama {
        /// Ollama server URL
        #[serde(default = "default_ollama_url")]
        url: String,
        /// Model to use
        #[serde(default = "default_ollama_model")]
        model: String,
    },
}

impl Default for EmbeddingProviderConfig {
    fn default() -> Self {
        EmbeddingProviderConfig::Local {
            model: default_local_model(),
        }
    }
}

/// Auto-indexing configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoIndexConfig {
    /// Whether auto-indexing is enabled
    #[serde(default = "default_auto_index_enabled")]
    pub enabled: bool,

    /// Paths to watch and index
    #[serde(default)]
    pub paths: Vec<String>,

    /// File patterns to exclude from indexing
    #[serde(default = "default_exclude_patterns")]
    pub exclude_patterns: Vec<String>,
}

impl Default for AutoIndexConfig {
    fn default() -> Self {
        Self {
            enabled: default_auto_index_enabled(),
            paths: vec![],
            exclude_patterns: default_exclude_patterns(),
        }
    }
}

// Default value functions

fn default_enabled() -> bool {
    true
}

fn default_vector_store_path() -> String {
    "~/.tinyrobot/memory.vec".to_string()
}

fn default_max_results() -> usize {
    10
}

fn default_similarity_threshold() -> f32 {
    0.7
}

fn default_openai_model() -> String {
    "text-embedding-3-small".to_string()
}

fn default_local_model() -> String {
    "all-MiniLM-L6-v2".to_string()
}

fn default_ollama_url() -> String {
    "http://localhost:11434".to_string()
}

fn default_ollama_model() -> String {
    "nomic-embed-text".to_string()
}

fn default_auto_index_enabled() -> bool {
    false
}

fn default_exclude_patterns() -> Vec<String> {
    vec![
        "*.tmp".to_string(),
        "*.log".to_string(),
        "node_modules".to_string(),
        ".git".to_string(),
        "target".to_string(),
        "dist".to_string(),
        "build".to_string(),
        ".env".to_string(),
        "*.lock".to_string(),
    ]
}

/// Storage limit configuration for memory management
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageLimitConfig {
    /// Maximum number of memories to store (0 = unlimited)
    #[serde(default = "default_max_memories")]
    pub max_memories: usize,
    /// Maximum database size in bytes (0 = unlimited)
    #[serde(default = "default_max_size")]
    pub max_size_bytes: u64,
    /// Minimum importance threshold for auto-cleanup (memories below this are candidates for deletion)
    #[serde(default = "default_cleanup_threshold")]
    pub cleanup_importance_threshold: f32,
    /// Whether to automatically cleanup when limits are reached
    #[serde(default = "default_true")]
    pub auto_cleanup: bool,
}

fn default_max_memories() -> usize {
    10000
}

fn default_max_size() -> u64 {
    100 * 1024 * 1024 // 100 MB
}

fn default_cleanup_threshold() -> f32 {
    0.3
}

fn default_true() -> bool {
    true
}

impl Default for StorageLimitConfig {
    fn default() -> Self {
        Self {
            max_memories: default_max_memories(),
            max_size_bytes: default_max_size(),
            cleanup_importance_threshold: default_cleanup_threshold(),
            auto_cleanup: default_true(),
        }
    }
}

/// Data retention configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetentionConfig {
    /// Default retention period in days (0 = keep forever)
    #[serde(default = "default_retention_days")]
    pub default_retention_days: i64,
    /// Whether to automatically delete expired memories
    #[serde(default = "default_true")]
    pub auto_delete_expired: bool,
    /// Cleanup interval in hours
    #[serde(default = "default_cleanup_interval")]
    pub cleanup_interval_hours: u64,
    /// High-priority memories retention override (days, 0 = keep forever)
    #[serde(default = "default_high_priority_retention_days")]
    pub high_priority_retention_days: i64,
}

fn default_retention_days() -> i64 {
    365 // 1 year
}

fn default_cleanup_interval() -> u64 {
    24 // 24 hours
}

fn default_high_priority_retention_days() -> i64 {
    0 // Keep forever
}

impl Default for RetentionConfig {
    fn default() -> Self {
        Self {
            default_retention_days: default_retention_days(),
            auto_delete_expired: default_true(),
            cleanup_interval_hours: default_cleanup_interval(),
            high_priority_retention_days: default_high_priority_retention_days(),
        }
    }
}

/// Privacy configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrivacyConfig {
    /// Whether to enable PII detection in memories
    #[serde(default = "default_pii_detection")]
    pub pii_detection_enabled: bool,
    /// Whether to auto-mask PII in stored memories
    #[serde(default = "default_pii_masking")]
    pub auto_mask_pii: bool,
    /// PII patterns to detect (JSON array of regex patterns)
    #[serde(default)]
    pub pii_patterns: Vec<String>,
    /// Whether to allow data export
    #[serde(default = "default_true")]
    pub allow_export: bool,
    /// Whether to allow data deletion
    #[serde(default = "default_true")]
    pub allow_deletion: bool,
    /// Sensitive topics to exclude from memory storage
    #[serde(default)]
    pub excluded_topics: Vec<String>,
}

fn default_pii_detection() -> bool {
    true
}

fn default_pii_masking() -> bool {
    true
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            pii_detection_enabled: default_pii_detection(),
            auto_mask_pii: default_pii_masking(),
            pii_patterns: vec![
                r"[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}".to_string(), // Email
                r"(?:\+?1[-.\s]?)?\(?[0-9]{3}\)?[-.\s]?[0-9]{3}[-.\s]?[0-9]{4}".to_string(), // Phone
                r"\b[0-9]{3}[-\s]?[0-9]{2}[-\s]?[0-9]{4}\b".to_string(),                     // SSN
            ],
            allow_export: default_true(),
            allow_deletion: default_true(),
            excluded_topics: vec![
                "password".to_string(),
                "secret".to_string(),
                "api_key".to_string(),
            ],
        }
    }
}

/// sqlite-vec vector search configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorSearchConfig {
    /// Enable sqlite-vec vector search (disable to use fallback BLOB storage)
    #[serde(default = "default_vector_search_enabled")]
    pub enabled: bool,
    /// Path to sqlite-vec extension library (auto-detected if not provided)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension_path: Option<String>,
    /// Embedding dimension (auto-detected from provider if not provided)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub embedding_dimension: Option<usize>,
}

fn default_vector_search_enabled() -> bool {
    true
}

impl Default for VectorSearchConfig {
    fn default() -> Self {
        Self {
            enabled: default_vector_search_enabled(),
            extension_path: None,
            embedding_dimension: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = MemoryConfig::default();
        assert!(config.enabled);
        assert_eq!(config.max_results, 10);
        assert_eq!(config.similarity_threshold, 0.7);
    }

    #[test]
    fn test_vector_store_path_expansion() {
        let config = MemoryConfig {
            vector_store_path: "~/.tinyrobot/test.vec".to_string(),
            ..Default::default()
        };

        let path = config.vector_store_path().unwrap();
        assert!(!path.to_string_lossy().starts_with('~'));
    }

    #[test]
    fn test_embedding_provider_config_serialization() {
        let config = EmbeddingProviderConfig::OpenAI {
            api_key: Some("test-key".to_string()),
            model: "text-embedding-3-small".to_string(),
            base_url: None,
        };

        let json = serde_json::to_string(&config).unwrap();
        assert!(json.contains("openai"));
        assert!(json.contains("text-embedding-3-small"));
    }

    #[test]
    fn test_embedding_provider_config_deserialization() {
        let json = r#"{
            "provider": "openai",
            "model": "text-embedding-3-large"
        }"#;

        let config: EmbeddingProviderConfig = serde_json::from_str(json).unwrap();
        match config {
            EmbeddingProviderConfig::OpenAI { model, .. } => {
                assert_eq!(model, "text-embedding-3-large");
            }
            _ => panic!("Expected OpenAI provider"),
        }
    }

    #[test]
    fn test_auto_index_config_default() {
        let config = AutoIndexConfig::default();
        assert!(!config.enabled);
        assert!(config.paths.is_empty());
        assert!(!config.exclude_patterns.is_empty());
    }

    #[test]
    fn test_vector_search_config_default() {
        let config = VectorSearchConfig::default();
        assert!(config.enabled);
        assert!(config.extension_path.is_none());
        assert!(config.embedding_dimension.is_none());
    }

    #[test]
    fn test_vector_search_config_serialization() {
        let config = VectorSearchConfig {
            enabled: true,
            extension_path: Some("/path/to/extension.so".to_string()),
            embedding_dimension: Some(384),
        };

        let json = serde_json::to_string(&config).unwrap();
        assert!(json.contains("enabled"));
        assert!(json.contains("extension_path"));
        assert!(json.contains("embedding_dimension"));
    }

    #[test]
    fn test_vector_search_config_deserialization() {
        let json = r#"{
            "enabled": true,
            "extension_path": "/custom/path/libsqlite-vec.dylib",
            "embedding_dimension": 768
        }"#;

        let config: VectorSearchConfig = serde_json::from_str(json).unwrap();
        assert!(config.enabled);
        assert_eq!(config.extension_path, Some("/custom/path/libsqlite-vec.dylib".to_string()));
        assert_eq!(config.embedding_dimension, Some(768));
    }

    #[test]
    fn test_memory_config_with_vector_search() {
        let config = MemoryConfig {
            vector_search: VectorSearchConfig {
                enabled: true,
                extension_path: Some("/opt/homebrew/lib/libsqlite-vec.dylib".to_string()),
                embedding_dimension: Some(768),
            },
            ..Default::default()
        };

        assert!(config.vector_search.enabled);
        assert!(config.vector_search.extension_path.is_some());
        assert_eq!(config.vector_search.embedding_dimension, Some(768));
    }
}
