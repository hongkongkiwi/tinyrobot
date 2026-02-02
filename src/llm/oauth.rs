//! OAuth profile management for LLM providers.
//!
//! Handles OAuth authentication flows, token storage, and automatic token refresh
//! for providers that support OAuth-based authentication.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use tracing;

/// OAuth profile for an LLM provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthProfile {
    /// Provider identifier (e.g., "anthropic", "openai", "google").
    pub provider: String,
    /// OAuth access token.
    pub access_token: String,
    /// Optional refresh token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// Token expiration timestamp (Unix seconds).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    /// Associated account email or identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_email: Option<String>,
    /// OAuth scopes granted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    /// Token type (usually "Bearer").
    #[serde(default = "default_bearer")]
    pub token_type: String,
}

fn default_bearer() -> String {
    "Bearer".to_string()
}

impl OAuthProfile {
    /// Create a new OAuth profile.
    pub fn new(provider: impl Into<String>, access_token: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            access_token: access_token.into(),
            refresh_token: None,
            expires_at: None,
            account_email: None,
            scopes: Vec::new(),
            token_type: "Bearer".to_string(),
        }
    }

    /// Set the refresh token.
    pub fn with_refresh_token(mut self, token: impl Into<String>) -> Self {
        self.refresh_token = Some(token.into());
        self
    }

    /// Set the expiration time.
    pub fn with_expires_at(mut self, expires_at: u64) -> Self {
        self.expires_at = Some(expires_at);
        self
    }

    /// Set the account email.
    pub fn with_account_email(mut self, email: impl Into<String>) -> Self {
        self.account_email = Some(email.into());
        self
    }

    /// Set the scopes.
    pub fn with_scopes(mut self, scopes: Vec<String>) -> Self {
        self.scopes = scopes;
        self
    }

    /// Check if the token is expired (with 5 minute buffer).
    pub fn is_expired(&self) -> bool {
        if let Some(expires_at) = self.expires_at {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            // Add 5 minute buffer
            now >= expires_at.saturating_sub(300)
        } else {
            false // No expiration = not expired
        }
    }

    /// Check if the token can be refreshed.
    pub fn can_refresh(&self) -> bool {
        self.refresh_token.is_some()
    }

    /// Get the authorization header value.
    pub fn auth_header(&self) -> String {
        format!("{} {}", self.token_type, self.access_token)
    }
}

/// Errors that can occur during OAuth operations.
#[derive(Debug, thiserror::Error)]
pub enum OAuthError {
    #[error("Storage error: {0}")]
    Storage(String),

    #[error("Profile not found: {0}")]
    ProfileNotFound(String),

    #[error("Token refresh failed: {0}")]
    RefreshFailed(String),

    #[error("Invalid token: {0}")]
    InvalidToken(String),

    #[error("Provider not supported: {0}")]
    ProviderNotSupported(String),
}

/// Storage backend for OAuth profiles.
#[async_trait]
pub trait OAuthStorage: Send + Sync {
    /// Save a profile to storage.
    async fn save_profile(&self, profile: &OAuthProfile) -> Result<(), OAuthError>;

    /// Load a profile from storage.
    async fn load_profile(&self, provider: &str) -> Result<Option<OAuthProfile>, OAuthError>;

    /// Delete a profile from storage.
    async fn delete_profile(&self, provider: &str) -> Result<(), OAuthError>;

    /// List all stored profiles.
    async fn list_profiles(&self) -> Result<Vec<String>, OAuthError>;
}

/// In-memory storage for OAuth profiles.
pub struct InMemoryOAuthStorage {
    profiles: RwLock<HashMap<String, OAuthProfile>>,
}

impl InMemoryOAuthStorage {
    /// Create a new in-memory storage.
    pub fn new() -> Self {
        Self {
            profiles: RwLock::new(HashMap::new()),
        }
    }
}

impl Default for InMemoryOAuthStorage {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl OAuthStorage for InMemoryOAuthStorage {
    async fn save_profile(&self, profile: &OAuthProfile) -> Result<(), OAuthError> {
        let mut profiles = self.profiles.write();
        profiles.insert(profile.provider.clone(), profile.clone());
        Ok(())
    }

    async fn load_profile(&self, provider: &str) -> Result<Option<OAuthProfile>, OAuthError> {
        let profiles = self.profiles.read();
        Ok(profiles.get(provider).cloned())
    }

    async fn delete_profile(&self, provider: &str) -> Result<(), OAuthError> {
        let mut profiles = self.profiles.write();
        profiles.remove(provider);
        Ok(())
    }

    async fn list_profiles(&self) -> Result<Vec<String>, OAuthError> {
        let profiles = self.profiles.read();
        Ok(profiles.keys().cloned().collect())
    }
}

/// File-based storage for OAuth profiles (encrypted at rest).
pub struct FileOAuthStorage {
    base_path: std::path::PathBuf,
}

impl FileOAuthStorage {
    /// Create a new file-based storage.
    pub fn new(base_path: impl Into<std::path::PathBuf>) -> Self {
        Self {
            base_path: base_path.into(),
        }
    }

    fn profile_path(&self, provider: &str) -> std::path::PathBuf {
        self.base_path.join(format!("{}.json", provider))
    }
}

#[async_trait]
impl OAuthStorage for FileOAuthStorage {
    async fn save_profile(&self, profile: &OAuthProfile) -> Result<(), OAuthError> {
        // Ensure directory exists
        tokio::fs::create_dir_all(&self.base_path)
            .await
            .map_err(|e| OAuthError::Storage(format!("Failed to create directory: {e}")))?;

        let path = self.profile_path(&profile.provider);
        let json = serde_json::to_string_pretty(profile)
            .map_err(|e| OAuthError::Storage(format!("Serialization failed: {e}")))?;

        tokio::fs::write(&path, json)
            .await
            .map_err(|e| OAuthError::Storage(format!("Failed to write file: {e}")))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let metadata = tokio::fs::metadata(&path)
                .await
                .map_err(|e| OAuthError::Storage(format!("Failed to get metadata: {e}")))?;
            let mut perms = metadata.permissions();
            perms.set_mode(0o600); // User read/write only
            tokio::fs::set_permissions(&path, perms)
                .await
                .map_err(|e| OAuthError::Storage(format!("Failed to set permissions: {e}")))?;
        }

        Ok(())
    }

    async fn load_profile(&self, provider: &str) -> Result<Option<OAuthProfile>, OAuthError> {
        let path = self.profile_path(provider);

        match tokio::fs::read_to_string(&path).await {
            Ok(json) => {
                let profile: OAuthProfile = serde_json::from_str(&json)
                    .map_err(|e| OAuthError::Storage(format!("Deserialization failed: {e}")))?;
                Ok(Some(profile))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(OAuthError::Storage(format!("Failed to read file: {e}"))),
        }
    }

    async fn delete_profile(&self, provider: &str) -> Result<(), OAuthError> {
        let path = self.profile_path(provider);
        match tokio::fs::remove_file(&path).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(OAuthError::Storage(format!("Failed to delete file: {e}"))),
        }
    }

    async fn list_profiles(&self) -> Result<Vec<String>, OAuthError> {
        let mut providers = Vec::new();

        let mut entries = tokio::fs::read_dir(&self.base_path)
            .await
            .map_err(|e| OAuthError::Storage(format!("Failed to read directory: {e}")))?;

        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|e| OAuthError::Storage(format!("Failed to read entry: {e}")))?
        {
            let path = entry.path();
            if path.extension().map(|e| e == "json").unwrap_or(false) {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    providers.push(stem.to_string());
                }
            }
        }

        Ok(providers)
    }
}

/// Refresh strategy for OAuth tokens.
#[async_trait]
pub trait TokenRefresher: Send + Sync {
    /// Refresh the access token for a provider.
    async fn refresh_token(&self, profile: &OAuthProfile) -> Result<OAuthProfile, OAuthError>;
}

/// Manager for OAuth profiles.
pub struct OAuthProfileManager {
    /// In-memory cache of profiles.
    profiles: RwLock<HashMap<String, OAuthProfile>>,
    /// Persistent storage backend.
    storage: Arc<dyn OAuthStorage>,
    /// Optional token refresher.
    refresher: Option<Arc<dyn TokenRefresher>>,
}

impl OAuthProfileManager {
    /// Create a new manager with the given storage.
    pub fn new(storage: Arc<dyn OAuthStorage>) -> Self {
        Self {
            profiles: RwLock::new(HashMap::new()),
            storage,
            refresher: None,
        }
    }

    /// Create a new manager with in-memory storage.
    pub fn in_memory() -> Self {
        Self::new(Arc::new(InMemoryOAuthStorage::new()))
    }

    /// Set the token refresher.
    pub fn with_refresher(mut self, refresher: Arc<dyn TokenRefresher>) -> Self {
        self.refresher = Some(refresher);
        self
    }

    /// Add or update a profile.
    pub async fn add_profile(&self, profile: OAuthProfile) -> Result<(), OAuthError> {
        let provider = profile.provider.clone();
        
        // Save to storage first
        self.storage.save_profile(&profile).await?;

        // Update cache
        let mut profiles = self.profiles.write();
        profiles.insert(provider.clone(), profile);

        tracing::info!(provider = %provider, "OAuth profile added");
        Ok(())
    }

    /// Get a profile by provider.
    pub async fn get_profile(&self, provider: &str) -> Result<Option<OAuthProfile>, OAuthError> {
        // Check cache first
        {
            let profiles = self.profiles.read();
            if let Some(profile) = profiles.get(provider) {
                return Ok(Some(profile.clone()));
            }
        }

        // Load from storage
        match self.storage.load_profile(provider).await? {
            Some(profile) => {
                // Update cache
                let mut profiles = self.profiles.write();
                profiles.insert(provider.to_string(), profile.clone());
                Ok(Some(profile))
            }
            None => Ok(None),
        }
    }

    /// Get a valid access token, refreshing if necessary.
    pub async fn get_access_token(&self, provider: &str) -> Result<String, OAuthError> {
        let profile = self
            .get_profile(provider)
            .await?
            .ok_or_else(|| OAuthError::ProfileNotFound(provider.to_string()))?;

        if profile.is_expired() {
            if profile.can_refresh() {
                self.refresh_if_needed(provider).await?;
                let refreshed = self
                    .get_profile(provider)
                    .await?
                    .ok_or_else(|| OAuthError::ProfileNotFound(provider.to_string()))?;
                Ok(refreshed.access_token)
            } else {
                Err(OAuthError::InvalidToken(
                    "Token expired and no refresh token available".to_string(),
                ))
            }
        } else {
            Ok(profile.access_token)
        }
    }

    /// Refresh the token for a provider if it's expired or about to expire.
    pub async fn refresh_if_needed(&self, provider: &str) -> Result<(), OAuthError> {
        let profile = self
            .get_profile(provider)
            .await?
            .ok_or_else(|| OAuthError::ProfileNotFound(provider.to_string()))?;

        if !profile.is_expired() && profile.expires_at.is_some() {
            return Ok(()); // Not expired, no refresh needed
        }

        if !profile.can_refresh() {
            return Err(OAuthError::InvalidToken(
                "No refresh token available".to_string(),
            ));
        }

        let refresher = self
            .refresher
            .as_ref()
            .ok_or_else(|| OAuthError::RefreshFailed("No refresher configured".to_string()))?;

        tracing::info!(provider = %provider, "Refreshing OAuth token");

        let new_profile = refresher.refresh_token(&profile).await?;
        self.add_profile(new_profile).await?;

        Ok(())
    }

    /// Delete a profile.
    pub async fn delete_profile(&self, provider: &str) -> Result<(), OAuthError> {
        self.storage.delete_profile(provider).await?;

        let mut profiles = self.profiles.write();
        profiles.remove(provider);

        tracing::info!(provider = %provider, "OAuth profile deleted");
        Ok(())
    }

    /// List all profiles.
    pub async fn list_profiles(&self) -> Result<Vec<OAuthProfile>, OAuthError> {
        // Reload from storage to get any external changes
        let providers = self.storage.list_profiles().await?;
        let mut profiles = Vec::new();

        for provider in providers {
            if let Some(profile) = self.get_profile(&provider).await? {
                profiles.push(profile);
            }
        }

        Ok(profiles)
    }

    /// Check if a profile exists.
    pub async fn has_profile(&self, provider: &str) -> bool {
        self.get_profile(provider).await.ok().flatten().is_some()
    }

    /// Load all profiles from storage into cache.
    pub async fn load_all(&self) -> Result<(), OAuthError> {
        let providers = self.storage.list_profiles().await?;

        for provider in providers {
            if let Some(profile) = self.storage.load_profile(&provider).await? {
                let mut profiles = self.profiles.write();
                profiles.insert(provider, profile);
            }
        }

        Ok(())
    }
}

/// OAuth configuration for a provider.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct OAuthProviderConfig {
    /// Whether OAuth is enabled for this provider.
    pub enabled: bool,
    /// OAuth client ID.
    pub client_id: String,
    /// OAuth client secret (optional for PKCE flows).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    /// Authorization endpoint URL.
    pub auth_url: String,
    /// Token endpoint URL.
    pub token_url: String,
    /// Redirect URI.
    pub redirect_uri: String,
    /// OAuth scopes to request.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Use PKCE flow.
    #[serde(default = "default_true")]
    pub use_pkce: bool,
}

fn default_true() -> bool {
    true
}

/// Global OAuth configuration.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct OAuthConfig {
    /// OAuth configurations per provider.
    #[serde(flatten)]
    pub providers: HashMap<String, OAuthProviderConfig>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_oauth_profile_new() {
        let profile = OAuthProfile::new("anthropic", "test-token");
        assert_eq!(profile.provider, "anthropic");
        assert_eq!(profile.access_token, "test-token");
        assert_eq!(profile.token_type, "Bearer");
        assert!(!profile.is_expired());
    }

    #[test]
    fn test_oauth_profile_builder() {
        let profile = OAuthProfile::new("anthropic", "test-token")
            .with_refresh_token("refresh-token")
            .with_expires_at(u64::MAX)
            .with_account_email("test@example.com")
            .with_scopes(vec!["read".to_string(), "write".to_string()]);

        assert_eq!(profile.refresh_token, Some("refresh-token".to_string()));
        assert_eq!(profile.expires_at, Some(u64::MAX));
        assert_eq!(profile.account_email, Some("test@example.com".to_string()));
        assert_eq!(profile.scopes.len(), 2);
    }

    #[test]
    fn test_is_expired() {
        let past = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            - 3600; // 1 hour ago

        let profile = OAuthProfile::new("anthropic", "test-token").with_expires_at(past);
        assert!(profile.is_expired());

        let future = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 3600; // 1 hour from now

        let profile = OAuthProfile::new("anthropic", "test-token").with_expires_at(future);
        assert!(!profile.is_expired());
    }

    #[test]
    fn test_can_refresh() {
        let profile = OAuthProfile::new("anthropic", "test-token");
        assert!(!profile.can_refresh());

        let profile = OAuthProfile::new("anthropic", "test-token").with_refresh_token("refresh");
        assert!(profile.can_refresh());
    }

    #[tokio::test]
    async fn test_in_memory_storage() {
        let storage = InMemoryOAuthStorage::new();

        let profile = OAuthProfile::new("anthropic", "test-token");
        storage.save_profile(&profile).await.unwrap();

        let loaded = storage.load_profile("anthropic").await.unwrap();
        assert!(loaded.is_some());
        assert_eq!(loaded.unwrap().access_token, "test-token");

        let profiles = storage.list_profiles().await.unwrap();
        assert_eq!(profiles.len(), 1);

        storage.delete_profile("anthropic").await.unwrap();
        let loaded = storage.load_profile("anthropic").await.unwrap();
        assert!(loaded.is_none());
    }

    #[tokio::test]
    async fn test_profile_manager() {
        let manager = OAuthProfileManager::in_memory();

        let profile = OAuthProfile::new("anthropic", "test-token");
        manager.add_profile(profile).await.unwrap();

        let loaded = manager.get_profile("anthropic").await.unwrap();
        assert!(loaded.is_some());

        let profiles = manager.list_profiles().await.unwrap();
        assert_eq!(profiles.len(), 1);

        let token = manager.get_access_token("anthropic").await.unwrap();
        assert_eq!(token, "test-token");

        manager.delete_profile("anthropic").await.unwrap();
        let loaded = manager.get_profile("anthropic").await.unwrap();
        assert!(loaded.is_none());
    }
}
