//! ClawHub integration for remote skill registry.
//!
//! ClawHub is a central registry for OpenClaw skills.
//! This module provides a client for searching and installing skills.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Errors that can occur during ClawHub operations
#[derive(Debug, Error)]
pub enum ClawHubError {
    #[error("Network error: {0}")]
    Network(#[from] reqwest::Error),

    #[error("API error: {0}")]
    Api(String),

    #[error("Skill not found: {0}")]
    NotFound(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Invalid response: {0}")]
    InvalidResponse(String),

    #[error("Download error: {0}")]
    Download(String),
}

/// A skill available on ClawHub
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClawHubSkill {
    /// Unique identifier
    pub id: String,

    /// Human-readable name
    pub name: String,

    /// Description
    pub description: String,

    /// Author/publisher
    pub author: String,

    /// Number of downloads
    #[serde(default)]
    pub downloads: u64,

    /// Latest version
    #[serde(default)]
    pub version: String,

    /// Tags for discovery
    #[serde(default)]
    pub tags: Vec<String>,

    /// GitHub repository URL (optional)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,

    /// Homepage URL (optional)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,

    /// License (optional)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,

    /// Rating (0-5, optional)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<f32>,

    /// When the skill was published
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,

    /// When the skill was last updated
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

/// Search query for ClawHub
#[derive(Debug, Clone, Default)]
pub struct ClawHubSearchQuery {
    /// Text search query
    pub query: String,

    /// Filter by author
    pub author: Option<String>,

    /// Filter by tags
    pub tags: Vec<String>,

    /// Sort order
    pub sort_by: SortBy,

    /// Pagination: page number (1-based)
    pub page: u32,

    /// Pagination: items per page
    pub per_page: u32,
}

/// Sort options for search
#[derive(Debug, Clone, Default)]
pub enum SortBy {
    #[default]
    Relevance,
    Downloads,
    Rating,
    RecentlyUpdated,
    RecentlyAdded,
}

impl SortBy {
    fn as_str(&self) -> &'static str {
        match self {
            SortBy::Relevance => "relevance",
            SortBy::Downloads => "downloads",
            SortBy::Rating => "rating",
            SortBy::RecentlyUpdated => "updated",
            SortBy::RecentlyAdded => "created",
        }
    }
}

/// Search results from ClawHub
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClawHubSearchResults {
    /// List of skills matching the query
    pub skills: Vec<ClawHubSkill>,

    /// Total number of matches
    pub total: u64,

    /// Current page
    pub page: u32,

    /// Items per page
    pub per_page: u32,

    /// Total number of pages
    pub total_pages: u32,
}

/// Client for the ClawHub API
#[derive(Debug, Clone)]
pub struct ClawHubClient {
    base_url: String,
    client: reqwest::Client,
}

impl ClawHubClient {
    /// Create a new ClawHub client with default URL
    pub fn new() -> Self {
        Self::with_base_url("https://clawhub.io/api/v1".to_string())
    }

    /// Create a new ClawHub client with custom base URL
    pub fn with_base_url(base_url: String) -> Self {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap_or_default();

        Self { base_url, client }
    }

    /// Search for skills on ClawHub
    pub async fn search(&self, query: &str) -> Result<Vec<ClawHubSkill>, ClawHubError> {
        let search_query = ClawHubSearchQuery {
            query: query.to_string(),
            ..Default::default()
        };
        self.search_advanced(search_query).await.map(|r| r.skills)
    }

    /// Advanced search with filters
    pub async fn search_advanced(
        &self,
        query: ClawHubSearchQuery,
    ) -> Result<ClawHubSearchResults, ClawHubError> {
        let mut url = format!("{}/skills/search", self.base_url);

        // Build query parameters
        let mut params = Vec::new();
        if !query.query.is_empty() {
            params.push(("q", query.query));
        }
        if let Some(author) = query.author {
            params.push(("author", author));
        }
        for tag in query.tags {
            params.push(("tag", tag));
        }
        params.push(("sort", query.sort_by.as_str().to_string()));
        params.push(("page", query.page.to_string()));
        params.push(("per_page", query.per_page.to_string()));

        if !params.is_empty() {
            url.push('?');
            url.push_str(
                &params
                    .iter()
                    .map(|(k, v)| format!("{}={}", k, urlencoding::encode(v)))
                    .collect::<Vec<_>>()
                    .join("&"),
            );
        }

        // For now, return empty results since ClawHub is not yet implemented
        // This is a stub implementation
        tracing::debug!("ClawHub search (stub): {}", url);

        Ok(ClawHubSearchResults {
            skills: Vec::new(),
            total: 0,
            page: query.page,
            per_page: query.per_page,
            total_pages: 0,
        })
    }

    /// Get a skill by ID
    pub async fn get_skill(&self, skill_id: &str) -> Result<ClawHubSkill, ClawHubError> {
        let url = format!("{}/skills/{}", self.base_url, skill_id);

        tracing::debug!("ClawHub get skill (stub): {}", url);

        Err(ClawHubError::NotFound(skill_id.to_string()))
    }

    /// Install a skill from ClawHub
    ///
    /// Downloads and extracts the skill to the specified directory.
    pub async fn install(&self, skill_id: &str) -> Result<PathBuf, ClawHubError> {
        self.install_to(skill_id, None).await
    }

    /// Install a skill to a specific directory
    pub async fn install_to(
        &self,
        skill_id: &str,
        _target_dir: Option<&Path>,
    ) -> Result<PathBuf, ClawHubError> {
        let url = format!("{}/skills/{}/download", self.base_url, skill_id);

        tracing::debug!("ClawHub install (stub): {}", url);

        // For now, return an error since ClawHub is not yet implemented
        // This is a stub implementation
        Err(ClawHubError::Api(
            "ClawHub is not yet available".to_string(),
        ))
    }

    /// Get the latest version of a skill
    pub async fn get_latest_version(&self, skill_id: &str) -> Result<String, ClawHubError> {
        let skill = self.get_skill(skill_id).await?;
        if skill.version.is_empty() {
            Err(ClawHubError::InvalidResponse(
                "Skill has no version".to_string(),
            ))
        } else {
            Ok(skill.version)
        }
    }

    /// Check if a skill update is available
    pub async fn check_update(
        &self,
        skill_id: &str,
        current_version: &str,
    ) -> Result<Option<String>, ClawHubError> {
        let latest = self.get_latest_version(skill_id).await?;

        // Simple version comparison (assumes semantic versioning)
        if latest != current_version {
            Ok(Some(latest))
        } else {
            Ok(None)
        }
    }

    /// List popular skills
    pub async fn list_popular(&self, limit: u32) -> Result<Vec<ClawHubSkill>, ClawHubError> {
        let query = ClawHubSearchQuery {
            sort_by: SortBy::Downloads,
            per_page: limit,
            ..Default::default()
        };
        self.search_advanced(query).await.map(|r| r.skills)
    }

    /// List recently updated skills
    pub async fn list_recent(&self, limit: u32) -> Result<Vec<ClawHubSkill>, ClawHubError> {
        let query = ClawHubSearchQuery {
            sort_by: SortBy::RecentlyUpdated,
            per_page: limit,
            ..Default::default()
        };
        self.search_advanced(query).await.map(|r| r.skills)
    }
}

impl Default for ClawHubClient {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_claw_hub_client_new() {
        let client = ClawHubClient::new();
        assert_eq!(client.base_url, "https://clawhub.io/api/v1");
    }

    #[test]
    fn test_claw_hub_client_custom_url() {
        let client = ClawHubClient::with_base_url("http://localhost:3000/api".to_string());
        assert_eq!(client.base_url, "http://localhost:3000/api");
    }

    #[test]
    fn test_sort_by_as_str() {
        assert_eq!(SortBy::Relevance.as_str(), "relevance");
        assert_eq!(SortBy::Downloads.as_str(), "downloads");
        assert_eq!(SortBy::Rating.as_str(), "rating");
        assert_eq!(SortBy::RecentlyUpdated.as_str(), "updated");
        assert_eq!(SortBy::RecentlyAdded.as_str(), "created");
    }

    #[tokio::test]
    async fn test_search_returns_empty_stub() {
        let client = ClawHubClient::new();
        let results = client.search("weather").await.unwrap();
        assert!(results.is_empty());
    }

    #[tokio::test]
    async fn test_get_skill_returns_not_found() {
        let client = ClawHubClient::new();
        let result = client.get_skill("some-skill").await;
        assert!(matches!(result, Err(ClawHubError::NotFound(_))));
    }

    #[tokio::test]
    async fn test_install_returns_stub_error() {
        let client = ClawHubClient::new();
        let result = client.install("some-skill").await;
        assert!(matches!(result, Err(ClawHubError::Api(_))));
    }
}
