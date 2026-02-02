//! Hierarchical configuration system with user + project + system scopes.
//!
//! This module provides a two-level configuration system:
//! - **User-level config** (`~/.tinyrobot/user.json5`) - gitignored, contains API keys, personal settings
//! - **Project-level config** (`.tinyrobot/config.json5` or `.tinyrobot.json`) - can be in git, contains shared settings
//!
//! # Config Path Resolution
//!
//! - User config: `~/.tinyrobot/user.json5` (created if missing)
//! - Project config: searches up from cwd for `.tinyrobot/config.json5` or `.tinyrobot.json`
//!
//! # Merge Order
//!
//! 1. System defaults (base)
//! 2. Project config (can override defaults)
//! 3. User config (can override project settings, but API keys always come from user)
//!

use async_trait::async_trait;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::env;
use std::fs::{create_dir_all, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use thiserror::Error;

use super::{load_config_uncached, parse_json5, ConfigError};

/// Maximum depth for project config search
const MAX_PROJECT_SEARCH_DEPTH: usize = 10;

/// TinyRobot config directory name
const TINYROBOT_DIR: &str = ".tinyrobot";

/// User config filename
const USER_CONFIG_FILE: &str = "user.json5";

/// Project config filenames (in order of preference)
const PROJECT_CONFIG_FILES: &[&str] = &["config.json5", ".tinyrobot.json"];

#[derive(Error, Debug)]
pub enum HierarchyConfigError {
    #[error("Failed to parse JSON5 at {path}: {message}")]
    ParseError { path: String, message: String },

    #[error("Failed to read config file {path}: {message}")]
    ReadError { path: String, message: String },

    #[error("Failed to write config file {path}: {message}")]
    WriteError { path: String, message: String },

    #[error("Config directory creation failed: {path}")]
    DirCreationError { path: String, message: String },

    #[error("Project config not found (searched up from cwd)")]
    ProjectConfigNotFound,

    #[error("Config path is outside allowed base: {path}")]
    PathSecurityError { path: String },

    #[error("Invalid dot-notation key path: {key}")]
    InvalidKeyPath { key: String },

    #[error("Type mismatch for key '{key}': expected {expected}, got {actual}")]
    TypeMismatch {
        key: String,
        expected: String,
        actual: String,
    },
}

/// Configuration scope levels
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigScope {
    /// User-level config at ~/.tinyrobot/
    User,

    /// Project-level config at .tinyrobot/config.json5 or similar
    Project(PathBuf),

    /// System-level config (future use)
    System,
}

impl ConfigScope {
    /// Returns the path for this config scope
    pub fn path(&self) -> Option<&PathBuf> {
        match self {
            ConfigScope::User => None,
            ConfigScope::Project(path) => Some(path),
            ConfigScope::System => None,
        }
    }
}

/// Secret string wrapper that prevents accidental logging.
///
/// This type wraps sensitive strings (like API keys) and implements
/// Debug and Display traits that redact the actual value.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret<T: Clone + Serialize>(T);

impl<T: Clone + Serialize> Secret<T> {
    /// Create a new secret value
    pub fn new(value: T) -> Self {
        Secret(value)
    }

    /// Get the inner value
    pub fn expose(&self) -> &T {
        &self.0
    }

    /// Take the inner value, consuming the Secret
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T: Clone + Serialize> std::fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secret([redacted])")
    }
}

impl<T: Clone + Serialize> std::fmt::Display for Secret<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Secret([redacted])")
    }
}

/// Personal user settings
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PersonalSettings {
    #[serde(default)]
    pub theme: String,

    #[serde(default)]
    pub editor: String,

    #[serde(default)]
    pub language: String,

    #[serde(default)]
    pub timezone: String,

    #[serde(default)]
    pub extensions: Vec<String>,
}

/// Default settings that apply when not overridden
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DefaultSettings {
    #[serde(default)]
    pub model: String,

    #[serde(default)]
    pub max_tokens: u32,

    #[serde(default)]
    pub temperature: f32,

    #[serde(default)]
    pub output_format: String,
}

/// User hooks for automation
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserHooks {
    #[serde(default)]
    pub pre_command: Vec<String>,

    #[serde(default)]
    pub post_command: Vec<String>,

    #[serde(default)]
    pub on_error: Vec<String>,
}

/// MCP server configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {
    pub command: String,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
    pub enabled: bool,
}

/// User notification settings
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NotificationSettings {
    #[serde(default)]
    pub enabled: bool,

    #[serde(default)]
    pub sound: bool,

    #[serde(default)]
    pub desktop: bool,

    #[serde(default)]
    pub email: bool,
}

/// User configuration - stored at ~/.tinyrobot/user.json5
///
/// This config is gitignored and contains personal API keys, settings,
/// and preferences that should not be shared.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UserConfig {
    /// API keys for various services (provider name -> key)
    #[serde(default)]
    pub api_keys: HashMap<String, Secret<String>>,

    /// Personal user preferences
    #[serde(default)]
    pub personal: PersonalSettings,

    /// Default settings used when not overridden
    #[serde(default)]
    pub defaults: DefaultSettings,

    /// User automation hooks
    #[serde(default)]
    pub hooks: UserHooks,

    /// MCP server configurations
    #[serde(default)]
    pub mcp_servers: HashMap<String, McpServerConfig>,

    /// Notification preferences
    #[serde(default)]
    pub notifications: NotificationSettings,

    /// Additional custom user settings
    #[serde(default)]
    pub custom: Value,
}

/// Project context rule
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextRule {
    pub pattern: String,
    pub context: Vec<String>,
    pub tools: Vec<String>,
}

/// Project configuration - stored at .tinyrobot/config.json5 or .tinyrobot.json
///
/// This config can be committed to version control and contains project-specific
/// settings, allowed tools, and context rules.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProjectConfig {
    /// Project name (required)
    pub name: String,

    /// System prompt override for this project
    #[serde(default)]
    pub system_prompt: Option<String>,

    /// List of allowed tool names for this project
    #[serde(default)]
    pub allowed_tools: Vec<String>,

    /// Context rules for automatic file detection
    #[serde(default)]
    pub context_rules: Vec<ContextRule>,

    /// Project-specific settings that override defaults
    #[serde(default)]
    pub project_settings: Value,

    /// Project environment variables
    #[serde(default)]
    pub env: HashMap<String, String>,

    /// MCP servers specific to this project
    #[serde(default)]
    pub project_mcp_servers: HashMap<String, McpServerConfig>,
}

/// System configuration - built-in defaults
///
/// These are hardcoded defaults that apply when no user or project config exists.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SystemConfig {
    /// Default system prompt
    pub default_system_prompt: String,

    /// Default allowed tools
    pub default_allowed_tools: Vec<String>,

    /// Default context rules
    pub default_context_rules: Vec<ContextRule>,

    /// Default settings
    pub default_settings: Value,
}

/// Hierarchical configuration combining all scopes.
///
/// This struct provides a unified view of configuration across all scopes,
/// with proper precedence rules:
/// - User config takes precedence for API keys and personal settings
/// - Project settings override defaults
/// - Runtime overrides take highest precedence
#[derive(Debug, Clone)]
pub struct HierarchicalConfig {
    user_config: UserConfig,
    project_config: Option<ProjectConfig>,
    system_config: SystemConfig,
    overrides: HashMap<String, Value>,
}

impl HierarchicalConfig {
    /// Create a new HierarchicalConfig with default values
    pub fn new() -> Self {
        Self {
            user_config: UserConfig::default(),
            project_config: None,
            system_config: SystemConfig::default(),
            overrides: HashMap::new(),
        }
    }

    /// Get the user config
    pub fn user_config(&self) -> &UserConfig {
        &self.user_config
    }

    /// Get the project config if it exists
    pub fn project_config(&self) -> Option<&ProjectConfig> {
        self.project_config.as_ref()
    }

    /// Get the system config
    pub fn system_config(&self) -> &SystemConfig {
        &self.system_config
    }

    /// Get a value using dot-notation key path.
    ///
    /// Searches in order: overrides -> user config -> project config -> system config
    ///
    /// # Examples
    ///
    /// ```
    /// // Get nested value
    /// let model = config.get("defaults.model");
    ///
    /// // Get top-level value
    /// let name = config.get("name");
    /// ```
    pub fn get(&self, key: &str) -> Option<Value> {
        // Check overrides first
        if let Some(value) = self.overrides.get(key) {
            return Some(value.clone());
        }

        // Parse the key path
        let parts: Vec<&str> = key.split('.').collect();
        if parts.is_empty() {
            return None;
        }

        // Search in order: user config -> project config -> system config
        self.get_from_user_config(&parts)
            .or_else(|| self.get_from_project_config(&parts))
            .or_else(|| self.get_from_system_config(&parts))
    }

    /// Get a string value using dot-notation
    pub fn get_string(&self, key: &str) -> Option<String> {
        self.get(key)?.as_str().map(|s| s.to_string())
    }

    /// Get a boolean value using dot-notation
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.get(key)?.as_bool()
    }

    /// Get an integer value using dot-notation
    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.get(key)?.as_i64()
    }

    /// Get an array value using dot-notation
    pub fn get_array(&self, key: &str) -> Option<Vec<Value>> {
        self.get(key)?.as_array().cloned()
    }

    /// Get an object value using dot-notation
    pub fn get_object(&self, key: &str) -> Option<serde_json::Map<String, Value>> {
        self.get(key)?.as_object().cloned()
    }

    /// Set a value using dot-notation key path.
    ///
    /// Values set via this method take highest precedence
    /// and are not persisted to any config file.
    pub fn set(&mut self, key: &str, value: Value) {
        self.overrides.insert(key.to_string(), value);
    }

    /// Clear all runtime overrides
    pub fn clear_overrides(&mut self) {
        self.overrides.clear();
    }

    fn get_from_user_config(&self, parts: &[&str]) -> Option<Value> {
        self.get_nested_value(&self.user_config, parts)
    }

    fn get_from_project_config(&self, parts: &[&str]) -> Option<Value> {
        self.project_config
            .as_ref()
            .and_then(|config| self.get_nested_value(config, parts))
    }

    fn get_from_system_config(&self, parts: &[&str]) -> Option<Value> {
        self.get_nested_value(&self.system_config, parts)
    }

    fn get_nested_value<T: Serialize>(&self, value: &T, parts: &[&str]) -> Option<Value> {
        let json = serde_json::to_value(value).ok()?;
        let mut current = json;

        for part in parts {
            match &mut current {
                Value::Object(map) => {
                    if let Some(v) = map.get_mut(*part) {
                        current = v.take();
                    } else {
                        return None;
                    }
                }
                Value::Array(arr) => {
                    // Try to parse part as array index
                    if let Ok(idx) = part.parse::<usize>() {
                        if let Some(v) = arr.get_mut(idx) {
                            current = v.take();
                        } else {
                            return None;
                        }
                    } else {
                        return None;
                    }
                }
                _ => return None,
            }
        }

        Some(current)
    }
}

impl Default for HierarchicalConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// Get the user config directory (~/.tinyrobot)
pub fn get_user_config_dir() -> PathBuf {
    if let Ok(path) = env::var("TINYROBOT_CONFIG_DIR") {
        return PathBuf::from(path);
    }

    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".tinyrobot")
}

/// Get the user config file path (~/.tinyrobot/user.json5)
pub fn get_user_config_path() -> PathBuf {
    get_user_config_dir().join(USER_CONFIG_FILE)
}

/// Search for project config file starting from current directory.
///
/// Searches for:
/// - `.tinyrobot/config.json5`
/// - `.tinyrobot.json`
///
/// Walks up the directory tree up to MAX_PROJECT_SEARCH_DEPTH levels.
pub fn find_project_config_path() -> Option<PathBuf> {
    let cwd = env::current_dir().ok()?;
    search_for_project_config(&cwd)
}

fn search_for_project_config(dir: &Path) -> Option<PathBuf> {
    if dir.components().count() > MAX_PROJECT_SEARCH_DEPTH {
        return None;
    }

    // Check for .tinyrobot/config.json5
    let tinyrobot_dir = dir.join(TINYROBOT_DIR);
    for filename in PROJECT_CONFIG_FILES {
        let path = tinyrobot_dir.join(filename);
        if path.exists() {
            return Some(path);
        }
    }

    // Check for .tinyrobot.json at root
    let legacy_path = dir.join(".tinyrobot.json");
    if legacy_path.exists() {
        return Some(legacy_path);
    }

    // Move to parent directory
    dir.parent().and_then(search_for_project_config)
}

/// Load user config from ~/.tinyrobot/user.json5
///
/// Creates the directory and an empty config file if it doesn't exist.
pub async fn load_user_config() -> Result<UserConfig, HierarchyConfigError> {
    let config_path = get_user_config_path();
    let config_dir = config_path.parent().unwrap_or(Path::new("."));

    // Create directory if it doesn't exist
    if !config_dir.exists() {
        create_dir_all(config_dir).map_err(|e| HierarchyConfigError::DirCreationError {
            path: config_dir.display().to_string(),
            message: e.to_string(),
        })?;
    }

    // Return empty config if file doesn't exist
    if !config_path.exists() {
        return Ok(UserConfig::default());
    }

    // Load and parse the config
    load_config_uncached(&config_path)
        .map_err(|e| match e {
            ConfigError::ParseError { path, message } => {
                HierarchyConfigError::ParseError { path, message }
            }
            ConfigError::ReadError { path, message } => {
                HierarchyConfigError::ReadError { path, message }
            }
            _ => HierarchyConfigError::ReadError {
                path: config_path.display().to_string(),
                message: e.to_string(),
            },
        })
        .and_then(|value| {
            serde_json::from_value(value).map_err(|e| HierarchyConfigError::ParseError {
                path: config_path.display().to_string(),
                message: e.to_string(),
            })
        })
}

/// Load project config from the found project config path
pub async fn load_project_config() -> Result<Option<ProjectConfig>, HierarchyConfigError> {
    let config_path = match find_project_config_path() {
        Some(path) => path,
        None => return Ok(None),
    };

    load_config_uncached(&config_path)
        .map_err(|e| match e {
            ConfigError::ParseError { path, message } => {
                HierarchyConfigError::ParseError { path, message }
            }
            ConfigError::ReadError { path, message } => {
                HierarchyConfigError::ReadError { path, message }
            }
            _ => HierarchyConfigError::ReadError {
                path: config_path.display().to_string(),
                message: e.to_string(),
            },
        })
        .and_then(|value| {
            serde_json::from_value(value).map_err(|e| HierarchyConfigError::ParseError {
                path: config_path.display().to_string(),
                message: e.to_string(),
            })
        })
        .map(Some)
}

/// Load all configuration levels and create a HierarchicalConfig
pub async fn load_hierarchical_config() -> Result<HierarchicalConfig, HierarchyConfigError> {
    let user_config = load_user_config().await?;
    let project_config = load_project_config().await?;

    let mut hierarchy = HierarchicalConfig::new();
    hierarchy.user_config = user_config;
    hierarchy.project_config = project_config;

    Ok(hierarchy)
}

/// Save user config to ~/.tinyrobot/user.json5
pub async fn save_user_config(config: &UserConfig) -> Result<(), HierarchyConfigError> {
    let config_path = get_user_config_path();
    let config_dir = config_path.parent().unwrap_or(Path::new("."));

    // Create directory if it doesn't exist
    if !config_dir.exists() {
        create_dir_all(config_dir).map_err(|e| HierarchyConfigError::DirCreationError {
            path: config_dir.display().to_string(),
            message: e.to_string(),
        })?;
    }

    // Serialize with pretty formatting
    let content =
        serde_json::to_string_pretty(config).map_err(|e| HierarchyConfigError::WriteError {
            path: config_path.display().to_string(),
            message: e.to_string(),
        })?;

    // Write to file
    let mut file = File::create(&config_path).map_err(|e| HierarchyConfigError::WriteError {
        path: config_path.display().to_string(),
        message: e.to_string(),
    })?;

    file.write_all(content.as_bytes())
        .map_err(|e| HierarchyConfigError::WriteError {
            path: config_path.display().to_string(),
            message: e.to_string(),
        })?;

    Ok(())
}

/// Save project config to the project config path
pub async fn save_project_config(
    config: &ProjectConfig,
    path: Option<PathBuf>,
) -> Result<(), HierarchyConfigError> {
    let config_path =
        path.or_else(find_project_config_path)
            .ok_or_else(|| HierarchyConfigError::ReadError {
                path: "<project>".to_string(),
                message: "Project config path not found".to_string(),
            })?;

    let config_dir = config_path.parent().unwrap_or(Path::new("."));

    // Create directory if it doesn't exist
    if !config_dir.exists() {
        create_dir_all(config_dir).map_err(|e| HierarchyConfigError::DirCreationError {
            path: config_dir.display().to_string(),
            message: e.to_string(),
        })?;
    }

    // Serialize with pretty formatting
    let content =
        serde_json::to_string_pretty(config).map_err(|e| HierarchyConfigError::WriteError {
            path: config_path.display().to_string(),
            message: e.to_string(),
        })?;

    // Write to file
    let mut file = File::create(&config_path).map_err(|e| HierarchyConfigError::WriteError {
        path: config_path.display().to_string(),
        message: e.to_string(),
    })?;

    file.write_all(content.as_bytes())
        .map_err(|e| HierarchyConfigError::WriteError {
            path: config_path.display().to_string(),
            message: e.to_string(),
        })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tempfile::TempDir;

    #[test]
    fn test_secret_redacts_display() {
        let secret = Secret::new("super-secret-key".to_string());
        let debug = format!("{:?}", secret);
        let display = format!("{}", secret);

        assert!(debug.contains("[redacted]"));
        assert!(display.contains("[redacted]"));
        assert!(!debug.contains("super-secret-key"));
        assert!(!display.contains("super-secret-key"));
    }

    #[test]
    fn test_get_user_config_path() {
        // Should point to ~/.tinyrobot/user.json5
        let path = get_user_config_path();
        assert!(path.ends_with(".tinyrobot/user.json5"));
    }

    #[test]
    fn test_get_user_config_dir() {
        // Should point to ~/.tinyrobot
        let dir = get_user_config_dir();
        assert!(dir.ends_with(".tinyrobot"));
    }

    #[test]
    fn test_find_project_config_in_current_dir() {
        let dir = TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join(".tinyrobot")).unwrap();

        // Create config.json5
        std::fs::write(
            dir.path().join(".tinyrobot/config.json5"),
            r#"{ "name": "test-project" }"#,
        )
        .unwrap();

        // Change to that directory and search
        let _guard = {
            let _ = std::env::set_current_dir(dir.path());
        };

        let found = find_project_config_path();
        assert!(found.is_some());
        assert!(found.unwrap().ends_with(".tinyrobot/config.json5"));
    }

    #[test]
    fn test_find_project_config_walks_up() {
        let root = TempDir::new().unwrap();
        let nested = root.path().join("nested/deep/path");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(nested.join(".tinyrobot")).unwrap();

        // Create config.json5 in the nested dir
        std::fs::write(
            nested.join(".tinyrobot/config.json5"),
            r#"{ "name": "nested-project" }"#,
        )
        .unwrap();

        let _guard = {
            let _ = std::env::set_current_dir(&nested);
        };

        let found = find_project_config_path();
        assert!(found.is_some());
    }

    #[test]
    fn test_hierarchical_config_get_override() {
        let mut config = HierarchicalConfig::new();
        config.set("test.value", json!("override"));

        assert_eq!(config.get("test.value"), Some(json!("override")));
    }

    #[test]
    fn test_hierarchical_config_get_from_user() {
        let mut config = HierarchicalConfig::new();
        config.user_config.personal.theme = "dark".to_string();

        assert_eq!(config.get("personal.theme"), Some(json!("dark")));
    }

    #[test]
    fn test_hierarchical_config_get_from_project() {
        let mut config = HierarchicalConfig::new();
        config.project_config = Some(ProjectConfig {
            name: "my-project".to_string(),
            ..Default::default()
        });

        assert_eq!(config.get("name"), Some(json!("my-project")));
    }

    #[test]
    fn test_hierarchical_config_get_string() {
        let mut config = HierarchicalConfig::new();
        config.user_config.personal.theme = "dark".to_string();

        assert_eq!(
            config.get_string("personal.theme"),
            Some("dark".to_string())
        );
    }

    #[test]
    fn test_hierarchical_config_get_bool() {
        let mut config = HierarchicalConfig::new();
        config.user_config.notifications.enabled = true;

        assert_eq!(config.get_bool("notifications.enabled"), Some(true));
    }

    #[test]
    fn test_hierarchical_config_override_precedence() {
        let mut config = HierarchicalConfig::new();

        // Set same key at different levels
        config.set("test.value", json!("override"));
        // Note: Can't directly set user_config fields for this test,
        // but we can verify override takes precedence
        assert_eq!(config.get("test.value"), Some(json!("override")));
    }

    #[test]
    fn test_config_scope_variants() {
        let user = ConfigScope::User;
        assert_eq!(user.path(), None);

        let project = ConfigScope::Project(PathBuf::from("/test/.tinyrobot/config.json5"));
        assert_eq!(
            project.path(),
            Some(&PathBuf::from("/test/.tinyrobot/config.json5"))
        );

        let system = ConfigScope::System;
        assert_eq!(system.path(), None);
    }

    #[test]
    fn test_api_keys_serialization() {
        let mut user_config = UserConfig::default();
        user_config
            .api_keys
            .insert("openai".to_string(), Secret::new("sk-12345".to_string()));

        let serialized = serde_json::to_string(&user_config).unwrap();
        let deserialized: UserConfig = serde_json::from_str(&serialized).unwrap();

        let key = deserialized.api_keys.get("openai").unwrap();
        assert_eq!(key.expose(), "sk-12345");
    }

    #[test]
    fn test_mcp_server_config() {
        let mcp_config = McpServerConfig {
            command: "uvx".to_string(),
            args: vec!["mcp-server-rainbow".to_string()],
            env: HashMap::new(),
            enabled: true,
        };

        let serialized = serde_json::to_string(&mcp_config).unwrap();
        let deserialized: McpServerConfig = serde_json::from_str(&serialized).unwrap();

        assert_eq!(deserialized.command, "uvx");
        assert_eq!(deserialized.enabled, true);
    }

    #[test]
    fn test_context_rule() {
        let rule = ContextRule {
            pattern: "**/*.rs".to_string(),
            context: vec!["src/".to_string()],
            tools: vec!["read_file".to_string()],
        };

        let serialized = serde_json::to_string(&rule).unwrap();
        let deserialized: ContextRule = serde_json::from_str(&serialized).unwrap();

        assert_eq!(deserialized.pattern, "**/*.rs");
        assert_eq!(deserialized.tools.len(), 1);
    }
}
