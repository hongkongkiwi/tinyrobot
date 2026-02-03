//! OAuth profile management for LLM providers with auth rotation support.
//!
//! Handles OAuth authentication flows, token storage, automatic token refresh,
//! and profile rotation for providers that support OAuth-based authentication.
//!
//! Based on OpenClaw auth-profiles implementation with support for:
//! - Multiple OAuth profiles per provider
//! - Automatic token refresh and rotation
//! - Profile switching for rate limit handling
//! - Secure credential storage

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tracing;

/// OAuth profile identifier (e.g., "anthropic/default", "anthropic/work").
pub type ProfileId = String;

/// OAuth profile for an LLM provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthProfile {
    /// Unique profile identifier.
    pub id: ProfileId,
    /// Provider identifier (e.g., "anthropic", "openai").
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
    /// Client ID used for OAuth.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// Priority for profile selection (lower = higher priority).
    #[serde(default = "default_priority")]
    pub priority: u32,
    /// Whether this profile is currently active/enabled.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_bearer() -> String {
    "Bearer".to_string()
}

fn default_priority() -> u32 {
    0
}

fn default_enabled() -> bool {
    true
}

impl OAuthProfile {
    /// Create a new OAuth profile.
    pub fn new(id: impl Into<ProfileId>, provider: impl Into<String>, access_token: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            provider: provider.into(),
            access_token: access_token.into(),
            refresh_token: None,
            expires_at: None,
            account_email: None,
            scopes: Vec::new(),
            token_type: "Bearer".to_string(),
            client_id: None,
            priority: 0,
            enabled: true,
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

    /// Set the client ID.
    pub fn with_client_id(mut self, client_id: impl Into<String>) -> Self {
        self.client_id = Some(client_id.into());
        self
    }

    /// Set the priority.
    pub fn with_priority(mut self, priority: u32) -> Self {
        self.priority = priority;
        self
    }

    /// Check if the token is expired (with 5 minute buffer).
    pub fn is_expired(&self) -> bool {
        if let Some(expires_at) = self.expires_at {
            let now = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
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

    /// Get time until expiration in seconds.
    pub fn seconds_until_expiry(&self) -> Option<i64> {
        self.expires_at.map(|expires_at| {
            let now = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            expires_at.saturating_sub(now) as i64
        })
    }
}

/// Failure reasons for auth profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum AuthFailureReason {
    /// Authentication error (invalid token, etc.)
    Auth,
    /// Invalid format.
    Format,
    /// Rate limit exceeded.
    RateLimit,
    /// Billing/credits issue.
    Billing,
    /// Request timeout.
    Timeout,
    /// Unknown error.
    Unknown,
}

/// Per-profile usage statistics for round-robin and cooldown tracking.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProfileUsageStats {
    /// Last time this profile was used (Unix ms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_used: Option<i64>,
    /// Cooldown until timestamp (Unix ms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cooldown_until: Option<i64>,
    /// Disabled until timestamp (Unix ms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_until: Option<i64>,
    /// Reason why the profile is disabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<AuthFailureReason>,
    /// Error count.
    #[serde(default)]
    pub error_count: u32,
    /// Per-reason failure counts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_counts: Option<HashMap<AuthFailureReason, u32>>,
    /// Last failure timestamp (Unix ms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_failure_at: Option<i64>,
}

/// Errors that can occur during OAuth operations.
#[derive(Debug, thiserror::Error)]
pub enum OAuthError {
    #[error("Storage error: {0}")]
    Storage(String),

    #[error("Profile not found: {0}")]
    ProfileNotFound(ProfileId),

    #[error("No available profile for provider: {0}")]
    NoAvailableProfile(String),

    #[error("Token refresh failed: {0}")]
    RefreshFailed(String),

    #[error("Invalid token: {0}")]
    InvalidToken(String),

    #[error("Provider not supported: {0}")]
    ProviderNotSupported(String),

    #[error("Profile in cooldown until {0}")]
    ProfileInCooldown(i64),

    #[error("All profiles exhausted for provider: {0}")]
    AllProfilesExhausted(String),
}

/// Storage backend for OAuth profiles.
#[async_trait]
pub trait OAuthStorage: Send + Sync {
    /// Save a profile to storage.
    async fn save_profile(&self, profile: &OAuthProfile) -> Result<(), OAuthError>;

    /// Load a profile from storage.
    async fn load_profile(&self, profile_id: &ProfileId) -> Result<Option<OAuthProfile>, OAuthError>;

    /// Delete a profile from storage.
    async fn delete_profile(&self, profile_id: &ProfileId) -> Result<(), OAuthError>;

    /// List all stored profile IDs.
    async fn list_profiles(&self) -> Result<Vec<ProfileId>, OAuthError>;

    /// Save usage stats for a profile.
    async fn save_usage_stats(&self, profile_id: &ProfileId, stats: &ProfileUsageStats) -> Result<(), OAuthError>;

    /// Load usage stats for a profile.
    async fn load_usage_stats(&self, profile_id: &ProfileId) -> Result<Option<ProfileUsageStats>, OAuthError>;
}

/// In-memory storage for OAuth profiles.
pub struct InMemoryOAuthStorage {
    profiles: RwLock<HashMap<ProfileId, OAuthProfile>>,
    usage_stats: RwLock<HashMap<ProfileId, ProfileUsageStats>>,
}

impl InMemoryOAuthStorage {
    /// Create a new in-memory storage.
    pub fn new() -> Self {
        Self {
            profiles: RwLock::new(HashMap::new()),
            usage_stats: RwLock::new(HashMap::new()),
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
        profiles.insert(profile.id.clone(), profile.clone());
        Ok(())
    }

    async fn load_profile(&self, profile_id: &ProfileId) -> Result<Option<OAuthProfile>, OAuthError> {
        let profiles = self.profiles.read();
        Ok(profiles.get(profile_id).cloned())
    }

    async fn delete_profile(&self, profile_id: &ProfileId) -> Result<(), OAuthError> {
        let mut profiles = self.profiles.write();
        profiles.remove(profile_id);
        Ok(())
    }

    async fn list_profiles(&self) -> Result<Vec<ProfileId>, OAuthError> {
        let profiles = self.profiles.read();
        Ok(profiles.keys().cloned().collect())
    }

    async fn save_usage_stats(&self, profile_id: &ProfileId, stats: &ProfileUsageStats) -> Result<(), OAuthError> {
        let mut usage_stats = self.usage_stats.write();
        usage_stats.insert(profile_id.clone(), stats.clone());
        Ok(())
    }

    async fn load_usage_stats(&self, profile_id: &ProfileId) -> Result<Option<ProfileUsageStats>, OAuthError> {
        let usage_stats = self.usage_stats.read();
        Ok(usage_stats.get(profile_id).cloned())
    }
}

/// File-based storage for OAuth profiles.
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

    fn profile_path(&self, profile_id: &ProfileId) -> std::path::PathBuf {
        // Escape special characters in profile ID for filesystem safety
        let safe_id = profile_id.replace(['/', '\\', ':'], "_");
        self.base_path.join(format!("{}.json", safe_id))
    }

    fn usage_stats_path(&self, profile_id: &ProfileId) -> std::path::PathBuf {
        let safe_id = profile_id.replace(['/', '\\', ':'], "_");
        self.base_path.join(format!("{}.stats.json", safe_id))
    }
}

#[async_trait]
impl OAuthStorage for FileOAuthStorage {
    async fn save_profile(&self, profile: &OAuthProfile) -> Result<(), OAuthError> {
        // Ensure directory exists
        tokio::fs::create_dir_all(&self.base_path)
            .await
            .map_err(|e| OAuthError::Storage(format!("Failed to create directory: {e}")))?;

        let path = self.profile_path(&profile.id);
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

    async fn load_profile(&self, profile_id: &ProfileId) -> Result<Option<OAuthProfile>, OAuthError> {
        let path = self.profile_path(profile_id);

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

    async fn delete_profile(&self, profile_id: &ProfileId) -> Result<(), OAuthError> {
        let path = self.profile_path(profile_id);
        let stats_path = self.usage_stats_path(profile_id);

        // Delete profile file
        match tokio::fs::remove_file(&path).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(OAuthError::Storage(format!("Failed to delete profile: {e}"))),
        }

        // Delete stats file
        match tokio::fs::remove_file(&stats_path).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(OAuthError::Storage(format!("Failed to delete stats: {e}"))),
        }

        Ok(())
    }

    async fn list_profiles(&self) -> Result<Vec<ProfileId>, OAuthError> {
        let mut profiles = Vec::new();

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
                // Extract profile ID from filename (remove .json and reverse escaping)
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    let profile_id = stem.replace("_", "/");
                    profiles.push(profile_id);
                }
            }
        }

        Ok(profiles)
    }

    async fn save_usage_stats(&self, profile_id: &ProfileId, stats: &ProfileUsageStats) -> Result<(), OAuthError> {
        let path = self.usage_stats_path(profile_id);
        let json = serde_json::to_string_pretty(stats)
            .map_err(|e| OAuthError::Storage(format!("Serialization failed: {e}")))?;

        tokio::fs::write(&path, json)
            .await
            .map_err(|e| OAuthError::Storage(format!("Failed to write stats: {e}")))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let metadata = tokio::fs::metadata(&path)
                .await
                .map_err(|e| OAuthError::Storage(format!("Failed to get metadata: {e}")))?;
            let mut perms = metadata.permissions();
            perms.set_mode(0o600);
            tokio::fs::set_permissions(&path, perms)
                .await
                .map_err(|e| OAuthError::Storage(format!("Failed to set permissions: {e}")))?;
        }

        Ok(())
    }

    async fn load_usage_stats(&self, profile_id: &ProfileId) -> Result<Option<ProfileUsageStats>, OAuthError> {
        let path = self.usage_stats_path(profile_id);

        match tokio::fs::read_to_string(&path).await {
            Ok(json) => {
                let stats: ProfileUsageStats = serde_json::from_str(&json)
                    .map_err(|e| OAuthError::Storage(format!("Deserialization failed: {e}")))?;
                Ok(Some(stats))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(OAuthError::Storage(format!("Failed to read stats: {e}"))),
        }
    }
}

/// Cooldown configuration for auth profiles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CooldownConfig {
    /// Base billing backoff in hours.
    #[serde(default = "default_billing_backoff_hours")]
    pub billing_backoff_hours: u64,
    /// Cap for billing backoff in hours.
    #[serde(default = "default_billing_max_hours")]
    pub billing_max_hours: u64,
    /// Failure window in hours.
    #[serde(default = "default_failure_window_hours")]
    pub failure_window_hours: u64,
    /// Per-provider billing backoff overrides.
    #[serde(default)]
    pub billing_backoff_hours_by_provider: HashMap<String, u64>,
}

fn default_billing_backoff_hours() -> u64 {
    5
}

fn default_billing_max_hours() -> u64 {
    24
}

fn default_failure_window_hours() -> u64 {
    24
}

impl Default for CooldownConfig {
    fn default() -> Self {
        Self {
            billing_backoff_hours: default_billing_backoff_hours(),
            billing_max_hours: default_billing_max_hours(),
            failure_window_hours: default_failure_window_hours(),
            billing_backoff_hours_by_provider: HashMap::new(),
        }
    }
}

impl CooldownConfig {
    /// Get billing backoff hours for a provider.
    pub fn billing_backoff_hours_for_provider(&self, provider: &str) -> u64 {
        self.billing_backoff_hours_by_provider
            .get(provider)
            .copied()
            .unwrap_or(self.billing_backoff_hours)
    }

    /// Get billing backoff duration for a provider.
    pub fn billing_backoff(&self, provider: &str) -> Duration {
        Duration::from_secs(self.billing_backoff_hours_for_provider(provider) * 3600)
    }

    /// Get billing max duration for a provider.
    pub fn billing_max(&self, _provider: &str) -> Duration {
        Duration::from_secs(self.billing_max_hours * 3600)
    }

    /// Get failure window duration.
    pub fn failure_window(&self) -> Duration {
        Duration::from_secs(self.failure_window_hours * 3600)
    }
}

/// Refresh strategy for OAuth tokens.
#[async_trait]
pub trait TokenRefresher: Send + Sync {
    /// Refresh the access token for a profile.
    async fn refresh_token(&self, profile: &OAuthProfile) -> Result<OAuthProfile, OAuthError>;
}

/// Manager for OAuth profiles with rotation support.
pub struct OAuthProfileManager {
    /// In-memory cache of profiles.
    profiles: RwLock<HashMap<ProfileId, OAuthProfile>>,
    /// Usage statistics cache.
    usage_stats: RwLock<HashMap<ProfileId, ProfileUsageStats>>,
    /// Persistent storage backend.
    storage: Arc<dyn OAuthStorage>,
    /// Optional token refresher.
    refresher: Option<Arc<dyn TokenRefresher>>,
    /// Cooldown configuration.
    cooldown_config: RwLock<CooldownConfig>,
    /// Event sender for profile rotation events.
    event_sender: Option<mpsc::Sender<AuthProfileEvent>>,
}

impl OAuthProfileManager {
    /// Create a new manager with the given storage.
    pub fn new(storage: Arc<dyn OAuthStorage>) -> Self {
        Self {
            profiles: RwLock::new(HashMap::new()),
            usage_stats: RwLock::new(HashMap::new()),
            storage,
            refresher: None,
            cooldown_config: RwLock::new(CooldownConfig::default()),
            event_sender: None,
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

    /// Set the cooldown configuration.
    pub fn with_cooldown_config(mut self, config: CooldownConfig) -> Self {
        self.cooldown_config = RwLock::new(config);
        self
    }

    /// Set the event sender for profile rotation events.
    pub fn with_event_sender(mut self, sender: mpsc::Sender<AuthProfileEvent>) -> Self {
        self.event_sender = Some(sender);
        self
    }

    /// Add or update a profile.
    pub async fn add_profile(&self, profile: OAuthProfile) -> Result<(), OAuthError> {
        let profile_id = profile.id.clone();
        let provider = profile.provider.clone();

        // Save to storage first
        self.storage.save_profile(&profile).await?;

        // Update cache
        let mut profiles = self.profiles.write();
        profiles.insert(profile_id.clone(), profile);

        tracing::info!(profile_id = %profile_id, provider = %provider, "OAuth profile added");

        Ok(())
    }

    /// Get a profile by ID.
    pub async fn get_profile(&self, profile_id: &ProfileId) -> Result<Option<OAuthProfile>, OAuthError> {
        // Check cache first
        {
            let profiles = self.profiles.read();
            if let Some(profile) = profiles.get(profile_id) {
                return Ok(Some(profile.clone()));
            }
        }

        // Load from storage
        match self.storage.load_profile(profile_id).await? {
            Some(profile) => {
                // Update cache
                let mut profiles = self.profiles.write();
                profiles.insert(profile_id.clone(), profile.clone());
                Ok(Some(profile))
            }
            None => Ok(None),
        }
    }

    /// Get a valid access token for a profile, refreshing if necessary.
    pub async fn get_access_token(&self, profile_id: &ProfileId) -> Result<String, OAuthError> {
        let profile = self
            .get_profile(profile_id)
            .await?
            .ok_or_else(|| OAuthError::ProfileNotFound(profile_id.clone()))?;

        if profile.is_expired() {
            if profile.can_refresh() {
                self.refresh_if_needed(profile_id).await?;
                let refreshed = self
                    .get_profile(profile_id)
                    .await?
                    .ok_or_else(|| OAuthError::ProfileNotFound(profile_id.clone()))?;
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

    /// Refresh the token for a profile if it's expired or about to expire.
    pub async fn refresh_if_needed(&self, profile_id: &ProfileId) -> Result<(), OAuthError> {
        let profile = self
            .get_profile(profile_id)
            .await?
            .ok_or_else(|| OAuthError::ProfileNotFound(profile_id.clone()))?;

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

        tracing::info!(profile_id = %profile_id, "Refreshing OAuth token");

        let new_profile = refresher.refresh_token(&profile).await?;
        self.add_profile(new_profile).await?;

        Ok(())
    }

    /// Delete a profile.
    pub async fn delete_profile(&self, profile_id: &ProfileId) -> Result<(), OAuthError> {
        self.storage.delete_profile(profile_id).await?;

        let mut profiles = self.profiles.write();
        profiles.remove(profile_id);

        let mut usage_stats = self.usage_stats.write();
        usage_stats.remove(profile_id);

        tracing::info!(profile_id = %profile_id, "OAuth profile deleted");

        Ok(())
    }

    /// List all profiles for a provider.
    pub async fn list_profiles_for_provider(&self, provider: &str) -> Result<Vec<OAuthProfile>, OAuthError> {
        let profile_ids = self.storage.list_profiles().await?;
        let mut profiles = Vec::new();

        for profile_id in profile_ids {
            if let Some(profile) = self.get_profile(&profile_id).await? {
                if profile.provider == provider && profile.enabled {
                    profiles.push(profile);
                }
            }
        }

        // Pre-fetch usage stats for all profiles
        let mut profiles_with_stats: Vec<_> = futures_util::future::join_all(
            profiles.into_iter().map(|p| async {
                let stats = self.get_usage_stats(&p.id).await;
                (p, stats)
            })
        ).await;

        // Sort by priority (lower = higher priority), then by last used
        profiles_with_stats.sort_by(|(a, stats_a), (b, stats_b)| {
            a.priority.cmp(&b.priority).then_with(|| {
                let get_last_used = |res: &Result<Option<ProfileUsageStats>, OAuthError>| {
                    match res {
                        Ok(Some(stats)) => stats.last_used,
                        _ => None,
                    }
                };
                let last_a = get_last_used(stats_a);
                let last_b = get_last_used(stats_b);
                match (last_a, last_b) {
                    (Some(a), Some(b)) => b.cmp(&a),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                }
            })
        });

        Ok(profiles_with_stats.into_iter().map(|(p, _)| p).collect())
    }

    /// Get the next available profile for a provider (considering cooldowns).
    pub async fn get_next_available_profile(
        &self,
        provider: &str,
    ) -> Result<Option<OAuthProfile>, OAuthError> {
        let profiles = self.list_profiles_for_provider(provider).await?;

        let now = chrono::Utc::now().timestamp_millis();

        for profile in profiles {
            if let Some(stats) = self.get_usage_stats(&profile.id).await? {
                // Check if in cooldown
                if let Some(cooldown_until) = stats.cooldown_until {
                    if now < cooldown_until {
                        continue; // Skip profiles in cooldown
                    }
                }
                // Check if disabled
                if let Some(disabled_until) = stats.disabled_until {
                    if now < disabled_until {
                        continue; // Skip disabled profiles
                    }
                }
            }
            return Ok(Some(profile));
        }

        Ok(None)
    }

    /// Mark a profile as successfully used.
    pub async fn mark_profile_used(&self, profile_id: &ProfileId) -> Result<(), OAuthError> {
        let mut stats = self.get_or_create_usage_stats(profile_id).await?;
        stats.last_used = Some(chrono::Utc::now().timestamp_millis());
        stats.error_count = 0;
        stats.cooldown_until = None;
        stats.disabled_until = None;
        stats.disabled_reason = None;

        self.save_usage_stats(profile_id, &stats).await?;

        // Emit event
        if let Some(ref sender) = self.event_sender {
            let _ = sender.send(AuthProfileEvent::ProfileUsed {
                profile_id: profile_id.clone(),
            }).await;
        }

        Ok(())
    }

    /// Mark a profile as failed with a reason.
    pub async fn mark_profile_failure(
        &self,
        profile_id: &ProfileId,
        reason: AuthFailureReason,
    ) -> Result<(), OAuthError> {
        let mut stats = self.get_or_create_usage_stats(profile_id).await?;
        let now = chrono::Utc::now().timestamp_millis();

        stats.last_failure_at = Some(now);
        stats.error_count += 1;
        stats.failure_counts = Some(match stats.failure_counts {
            Some(mut counts) => {
                *counts.entry(reason).or_insert(0) += 1;
                counts
            }
            None => {
                let mut counts = HashMap::new();
                counts.insert(reason, 1);
                counts
            }
        });

        // Calculate cooldown based on reason and error count
        let profile = self.get_profile(profile_id).await?;
        let cooldown_ms = self.calculate_cooldown(reason, stats.error_count, profile.as_ref().map(|p| p.provider.as_str()));

        if cooldown_ms > 0 {
            stats.cooldown_until = Some(now + cooldown_ms as i64);
        }

        // For billing errors, add longer disable period
        if reason == AuthFailureReason::Billing {
            let profile = profile.as_ref().ok_or_else(|| OAuthError::ProfileNotFound(profile_id.clone()))?;
            let config = self.cooldown_config.read();
            let billing_ms = self.calculate_billing_disable(
                stats.failure_counts.as_ref().and_then(|c| c.get(&reason)).copied().unwrap_or(1),
                config.billing_backoff(&profile.provider),
                config.billing_max(&profile.provider),
            );
            stats.disabled_until = Some(now + billing_ms as i64);
            stats.disabled_reason = Some(reason);
        }

        self.save_usage_stats(profile_id, &stats).await?;

        // Emit event
        if let Some(ref sender) = self.event_sender {
            let _ = sender.send(AuthProfileEvent::ProfileFailed {
                profile_id: profile_id.clone(),
                reason,
            }).await;
        }

        Ok(())
    }

    /// Calculate cooldown duration based on failure reason and error count.
    fn calculate_cooldown(&self, reason: AuthFailureReason, error_count: u32, _provider: Option<&str>) -> u64 {
        match reason {
            AuthFailureReason::RateLimit => {
                // Exponential backoff for rate limits
                let base_ms = 60_000; // 1 minute base
                let exponent = std::cmp::min(error_count.saturating_sub(1), 5);
                std::cmp::min(60 * 60 * 1000, base_ms * (2_u64.pow(exponent)))
            }
            AuthFailureReason::Timeout => {
                // Shorter cooldown for timeouts
                30_000 // 30 seconds
            }
            _ => 0, // No cooldown for other reasons
        }
    }

    /// Calculate billing disable duration.
    fn calculate_billing_disable(&self, error_count: u32, base: Duration, max: Duration) -> u64 {
        let normalized = std::cmp::max(1, error_count);
        let base_ms = std::cmp::max(60_000, base.as_millis() as u64);
        let max_ms = std::cmp::max(base_ms, max.as_millis() as u64);
        let exponent = std::cmp::min(normalized.saturating_sub(1), 10);
        let raw = base_ms * (2_u64.pow(exponent));
        std::cmp::min(max_ms, raw)
    }

    /// Check if a profile is in cooldown.
    pub async fn is_profile_in_cooldown(&self, profile_id: &ProfileId) -> Result<bool, OAuthError> {
        if let Some(stats) = self.get_usage_stats(profile_id).await? {
            let now = chrono::Utc::now().timestamp_millis();
            if let Some(cooldown_until) = stats.cooldown_until {
                return Ok(now < cooldown_until);
            }
        }
        Ok(false)
    }

    /// Get usage stats for a profile.
    pub async fn get_usage_stats(&self, profile_id: &ProfileId) -> Result<Option<ProfileUsageStats>, OAuthError> {
        // Check cache first
        {
            let usage_stats = self.usage_stats.read();
            if let Some(stats) = usage_stats.get(profile_id) {
                return Ok(Some(stats.clone()));
            }
        }

        // Load from storage
        match self.storage.load_usage_stats(profile_id).await? {
            Some(stats) => {
                let mut usage_stats = self.usage_stats.write();
                usage_stats.insert(profile_id.clone(), stats.clone());
                Ok(Some(stats))
            }
            None => Ok(None),
        }
    }

    async fn get_or_create_usage_stats(&self, profile_id: &ProfileId) -> Result<ProfileUsageStats, OAuthError> {
        Ok(match self.get_usage_stats(profile_id).await? {
            Some(stats) => stats,
            None => ProfileUsageStats::default(),
        })
    }

    async fn save_usage_stats(&self, profile_id: &ProfileId, stats: &ProfileUsageStats) -> Result<(), OAuthError> {
        self.storage.save_usage_stats(profile_id, stats).await?;

        let mut usage_stats = self.usage_stats.write();
        usage_stats.insert(profile_id.clone(), stats.clone());

        Ok(())
    }

    /// Clear cooldown for a profile.
    pub async fn clear_cooldown(&self, profile_id: &ProfileId) -> Result<(), OAuthError> {
        let mut stats = self.get_or_create_usage_stats(profile_id).await?;
        stats.cooldown_until = None;
        self.save_usage_stats(profile_id, &stats).await?;

        Ok(())
    }

    /// Check if a profile exists.
    pub async fn has_profile(&self, profile_id: &ProfileId) -> bool {
        self.get_profile(profile_id).await.ok().flatten().is_some()
    }

    /// Load all profiles from storage into cache.
    pub async fn load_all(&self) -> Result<(), OAuthError> {
        let profile_ids = self.storage.list_profiles().await?;

        for profile_id in profile_ids {
            if let Some(profile) = self.storage.load_profile(&profile_id).await? {
                let mut profiles = self.profiles.write();
                profiles.insert(profile_id.clone(), profile);
            }
            if let Some(stats) = self.storage.load_usage_stats(&profile_id).await? {
                let mut usage_stats = self.usage_stats.write();
                usage_stats.insert(profile_id.clone(), stats);
            }
        }

        Ok(())
    }

    /// Get the auth header for a profile.
    pub async fn get_auth_header(&self, profile_id: &ProfileId) -> Result<Option<String>, OAuthError> {
        if let Some(profile) = self.get_profile(profile_id).await? {
            Ok(Some(profile.auth_header()))
        } else {
            Ok(None)
        }
    }
}

/// Events emitted by the OAuth profile manager.
#[derive(Debug, Clone)]
pub enum AuthProfileEvent {
    /// Profile was successfully used.
    ProfileUsed { profile_id: ProfileId },
    /// Profile failed with a reason.
    ProfileFailed { profile_id: ProfileId, reason: AuthFailureReason },
    /// Profile was rotated to a different one.
    ProfileRotated {
        from_profile_id: ProfileId,
        to_profile_id: ProfileId,
        reason: String,
    },
    /// Token was refreshed for a profile.
    TokenRefreshed { profile_id: ProfileId },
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
    /// Default cooldown configuration.
    #[serde(default)]
    pub cooldown: CooldownConfig,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_oauth_profile_new() {
        let profile = OAuthProfile::new("anthropic/default", "anthropic", "test-token");
        assert_eq!(profile.id, "anthropic/default");
        assert_eq!(profile.provider, "anthropic");
        assert_eq!(profile.access_token, "test-token");
        assert_eq!(profile.token_type, "Bearer");
        assert!(!profile.is_expired());
    }

    #[test]
    fn test_oauth_profile_builder() {
        let profile = OAuthProfile::new("anthropic/default", "anthropic", "test-token")
            .with_refresh_token("refresh-token")
            .with_expires_at(u64::MAX)
            .with_account_email("test@example.com")
            .with_scopes(vec!["read".to_string(), "write".to_string()])
            .with_priority(1);

        assert_eq!(profile.refresh_token, Some("refresh-token".to_string()));
        assert_eq!(profile.expires_at, Some(u64::MAX));
        assert_eq!(profile.account_email, Some("test@example.com".to_string()));
        assert_eq!(profile.scopes.len(), 2);
        assert_eq!(profile.priority, 1);
    }

    #[test]
    fn test_is_expired() {
        let past = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            - 3600; // 1 hour ago

        let profile = OAuthProfile::new("test", "anthropic", "test-token").with_expires_at(past);
        assert!(profile.is_expired());

        let future = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 3600; // 1 hour from now

        let profile = OAuthProfile::new("test", "anthropic", "test-token").with_expires_at(future);
        assert!(!profile.is_expired());
    }

    #[test]
    fn test_can_refresh() {
        let profile = OAuthProfile::new("test", "anthropic", "test-token");
        assert!(!profile.can_refresh());

        let profile = OAuthProfile::new("test", "anthropic", "test-token")
            .with_refresh_token("refresh");
        assert!(profile.can_refresh());
    }

    #[tokio::test]
    async fn test_in_memory_storage() {
        let storage = Arc::new(InMemoryOAuthStorage::new());

        let profile = OAuthProfile::new("anthropic/default", "anthropic", "test-token");
        storage.save_profile(&profile).await.unwrap();

        let loaded = storage.load_profile(&"anthropic/default".to_string()).await.unwrap();
        assert!(loaded.is_some());
        assert_eq!(loaded.unwrap().access_token, "test-token");

        let profiles = storage.list_profiles().await.unwrap();
        assert_eq!(profiles.len(), 1);

        storage.delete_profile(&"anthropic/default".to_string()).await.unwrap();
        let loaded = storage.load_profile(&"anthropic/default".to_string()).await.unwrap();
        assert!(loaded.is_none());
    }

    #[tokio::test]
    async fn test_profile_manager() {
        let manager = OAuthProfileManager::in_memory();

        let profile = OAuthProfile::new("anthropic/default", "anthropic", "test-token");
        manager.add_profile(profile).await.unwrap();

        let loaded = manager.get_profile(&"anthropic/default".to_string()).await.unwrap();
        assert!(loaded.is_some());

        let profiles = manager.list_profiles_for_provider("anthropic").await.unwrap();
        assert_eq!(profiles.len(), 1);

        let token = manager.get_access_token(&"anthropic/default".to_string()).await.unwrap();
        assert_eq!(token, "test-token");

        manager.delete_profile(&"anthropic/default".to_string()).await.unwrap();
        let loaded = manager.get_profile(&"anthropic/default".to_string()).await.unwrap();
        assert!(loaded.is_none());
    }

    #[tokio::test]
    async fn test_profile_usage_tracking() {
        let manager = OAuthProfileManager::in_memory();

        let profile = OAuthProfile::new("anthropic/default", "anthropic", "test-token");
        manager.add_profile(profile).await.unwrap();

        // Mark as used
        manager.mark_profile_used(&"anthropic/default".to_string()).await.unwrap();
        let stats = manager.get_usage_stats(&"anthropic/default".to_string()).await.unwrap().unwrap();
        assert!(stats.last_used.is_some());
        assert_eq!(stats.error_count, 0);

        // Mark as failed
        manager.mark_profile_failure(&"anthropic/default".to_string(), AuthFailureReason::RateLimit).await.unwrap();
        let stats = manager.get_usage_stats(&"anthropic/default".to_string()).await.unwrap().unwrap();
        assert_eq!(stats.error_count, 1);
        assert!(stats.cooldown_until.is_some());
    }

    #[tokio::test]
    async fn test_profile_rotation() {
        let manager = OAuthProfileManager::in_memory();

        // Add multiple profiles
        let profile1 = OAuthProfile::new("anthropic/profile1", "anthropic", "token1")
            .with_priority(0);
        let profile2 = OAuthProfile::new("anthropic/profile2", "anthropic", "token2")
            .with_priority(1);

        manager.add_profile(profile1).await.unwrap();
        manager.add_profile(profile2).await.unwrap();

        // Mark profile1 as rate limited
        manager.mark_profile_failure("anthropic/profile1", AuthFailureReason::RateLimit).await.unwrap();

        // Should get profile2 (next available)
        let next = manager.get_next_available_profile("anthropic").await.unwrap();
        assert!(next.is_some());
        assert_eq!(next.unwrap().id, "anthropic/profile2");
    }
}
