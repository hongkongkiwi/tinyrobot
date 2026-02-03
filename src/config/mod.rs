//! Configuration parsing module
//!
//! Handles JSON5 configuration with includes, environment variable substitution,
//! and caching.

pub mod hierarchy;
pub mod hot_reload;
pub mod watcher;

use parking_lot::RwLock;
use regex::Regex;
use serde_json::Value;
use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::runtime::Handle;

use crate::logging::log_config_change;

/// Maximum depth for $include directives to prevent infinite recursion
const MAX_INCLUDE_DEPTH: usize = 10;

/// Default config cache TTL in milliseconds
const DEFAULT_CACHE_TTL_MS: u64 = 200;

/// Configuration errors
#[derive(Error, Debug)]
pub enum ConfigError {
    #[error("Failed to parse JSON5 at {path}: {message}")]
    ParseError { path: String, message: String },

    #[error("Circular include detected: {path}")]
    CircularInclude { path: String },

    #[error("Include depth exceeded (max {max}): {path}")]
    IncludeDepthExceeded { path: String, max: usize },

    #[error("Failed to read config file {path}: {message}")]
    ReadError { path: String, message: String },

    #[error("Missing environment variable: {var}")]
    MissingEnvVar { var: String },

    #[error("Include file not found: {path}")]
    IncludeNotFound { path: String },

    #[error("Include directive must be a string or array of strings at {path}")]
    InvalidIncludeDirective { path: String },

    #[error("Included file must be an object when merged with sibling keys at {path}")]
    IncludeMustBeObject { path: String },

    #[error("Validation error at {path}: {message}")]
    ValidationError { path: String, message: String },
}

/// Cached configuration entry
struct CachedConfig {
    value: Value,
    loaded_at: Instant,
}

/// Global config cache
static CONFIG_CACHE: LazyLock<RwLock<Option<CachedConfig>>> = LazyLock::new(|| RwLock::new(None));

/// Get the config file path.
/// Priority: TINYROBOT_CONFIG_PATH > TINYROBOT_STATE_DIR/tinyrobot.json5 > ~/.tinyrobot/tinyrobot.json5
/// Falls back to .json extension if the .json5 file doesn't exist.
pub fn get_config_path() -> PathBuf {
    if let Ok(path) = env::var("TINYROBOT_CONFIG_PATH") {
        return PathBuf::from(path);
    }

    if let Ok(state_dir) = env::var("TINYROBOT_STATE_DIR") {
        let dir = PathBuf::from(state_dir);
        let json5 = dir.join("tinyrobot.json5");
        if json5.exists() {
            return json5;
        }
        return dir.join("tinyrobot.json");
    }

    let base = dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".tinyrobot");
    let json5 = base.join("tinyrobot.json5");
    if json5.exists() {
        return json5;
    }
    base.join("tinyrobot.json")
}

/// Get the cache TTL duration
fn get_cache_ttl() -> Option<Duration> {
    // Check if caching is disabled
    if env::var("TINYROBOT_DISABLE_CONFIG_CACHE").is_ok() {
        return None;
    }

    let ms = env::var("TINYROBOT_CONFIG_CACHE_MS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(DEFAULT_CACHE_TTL_MS);

    Some(Duration::from_millis(ms))
}

/// Load and parse the configuration file with caching.
/// Returns empty object `{}` if file doesn't exist.
pub fn load_config() -> Result<Value, ConfigError> {
    let path = get_config_path();

    // Check cache first
    if let Some(ttl) = get_cache_ttl() {
        let cache = CONFIG_CACHE.read();
        if let Some(cached) = cache.as_ref() {
            if cached.loaded_at.elapsed() < ttl {
                return Ok(cached.value.clone());
            }
        }
    }

    // Load fresh config
    let config = load_config_uncached(&path)?;

    // Update cache if caching is enabled
    if get_cache_ttl().is_some() {
        let mut cache = CONFIG_CACHE.write();
        *cache = Some(CachedConfig {
            value: config.clone(),
            loaded_at: Instant::now(),
        });
    }

    Ok(config)
}

/// Load config without using the cache
pub fn load_config_uncached(path: &Path) -> Result<Value, ConfigError> {
    // Return empty object if file doesn't exist
    if !path.exists() {
        return Ok(Value::Object(serde_json::Map::new()));
    }

    // Read and parse the config file
    let content = fs::read_to_string(path).map_err(|e| ConfigError::ReadError {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;

    let mut value = parse_json5(&content, path)?;

    // Check if config contains encrypted values and decrypt them
    if encryption::has_encrypted_values(&value) {
        tracing::debug!("Config contains encrypted values, decrypting...");
        match encryption::get_or_create_master_key() {
            Ok(master_key) => {
                match encryption::decrypt_config(&value, &master_key) {
                    Ok(decrypted) => {
                        value = decrypted;
                        tracing::debug!("Config decrypted successfully");
                    }
                    Err(e) => {
                        tracing::error!("Failed to decrypt config: {}", e);
                        // Return the encrypted config as-is, the user will need to fix this
                    }
                }
            }
            Err(e) => {
                tracing::error!("Failed to get master key for decryption: {}", e);
            }
        }
    }

    // Resolve $include directives
    let mut visited = HashSet::new();
    visited.insert(path.canonicalize().unwrap_or_else(|_| path.to_path_buf()));
    resolve_includes(&mut value, path, &mut visited, 0)?;

    // Apply environment variable substitution
    substitute_env_vars(&mut value)?;

    Ok(value)
}

/// Parse JSON5 content
fn parse_json5(content: &str, path: &Path) -> Result<Value, ConfigError> {
    json5::from_str(content).map_err(|e| ConfigError::ParseError {
        path: path.display().to_string(),
        message: e.to_string(),
    })
}

/// Recursively resolve $include directives
fn resolve_includes(
    value: &mut Value,
    parent_path: &Path,
    visited: &mut HashSet<PathBuf>,
    depth: usize,
) -> Result<(), ConfigError> {
    if depth > MAX_INCLUDE_DEPTH {
        return Err(ConfigError::IncludeDepthExceeded {
            path: parent_path.display().to_string(),
            max: MAX_INCLUDE_DEPTH,
        });
    }

    if let Value::Object(obj) = value {
        // Check for $include directive
        if let Some(include_value) = obj.remove("$include") {
            let parent_dir = parent_path.parent().unwrap_or(Path::new("."));
            let include_paths = get_include_paths(&include_value, parent_path)?;

            // Load and merge all included files
            let mut merged = Value::Object(serde_json::Map::new());
            for include_path in include_paths {
                let resolved_path = parent_dir.join(&include_path);
                let canonical = resolved_path
                    .canonicalize()
                    .unwrap_or_else(|_| resolved_path.clone());

                // Check for circular includes
                if visited.contains(&canonical) {
                    return Err(ConfigError::CircularInclude {
                        path: resolved_path.display().to_string(),
                    });
                }

                // Check if file exists
                if !resolved_path.exists() {
                    return Err(ConfigError::IncludeNotFound {
                        path: resolved_path.display().to_string(),
                    });
                }

                visited.insert(canonical);

                let content =
                    fs::read_to_string(&resolved_path).map_err(|e| ConfigError::ReadError {
                        path: resolved_path.display().to_string(),
                        message: e.to_string(),
                    })?;

                let mut included = parse_json5(&content, &resolved_path)?;

                // Recursively resolve includes in the included file
                resolve_includes(&mut included, &resolved_path, visited, depth + 1)?;

                // Merge included content
                deep_merge(&mut merged, included);
            }

            // If there are sibling keys, merge them on top of included content
            if obj.is_empty() {
                // Only $include was present, replace value with merged content
                *value = merged;
            } else {
                // Sibling keys present - included content must be an object
                if !merged.is_object() {
                    return Err(ConfigError::IncludeMustBeObject {
                        path: parent_path.display().to_string(),
                    });
                }

                // First merge included content into merged, then merge siblings on top
                let siblings = Value::Object(std::mem::take(obj));
                deep_merge(&mut merged, siblings);
                *value = merged;
            }
        }

        // Recursively process nested objects
        if let Value::Object(obj) = value {
            for (_, v) in obj.iter_mut() {
                resolve_includes(v, parent_path, visited, depth)?;
            }
        }
    }

    // Also process arrays
    if let Value::Array(arr) = value {
        for item in arr.iter_mut() {
            resolve_includes(item, parent_path, visited, depth)?;
        }
    }

    Ok(())
}

/// Extract include paths from the $include value (string or array)
fn get_include_paths(value: &Value, parent_path: &Path) -> Result<Vec<String>, ConfigError> {
    match value {
        Value::String(s) => Ok(vec![s.clone()]),
        Value::Array(arr) => {
            let mut paths = Vec::new();
            for item in arr {
                match item {
                    Value::String(s) => paths.push(s.clone()),
                    _ => {
                        return Err(ConfigError::InvalidIncludeDirective {
                            path: parent_path.display().to_string(),
                        })
                    }
                }
            }
            Ok(paths)
        }
        _ => Err(ConfigError::InvalidIncludeDirective {
            path: parent_path.display().to_string(),
        }),
    }
}

/// Deep merge two JSON values.
/// Rules: objects merge recursively, arrays concatenate, primitives override.
fn deep_merge(base: &mut Value, overlay: Value) {
    match (base, overlay) {
        (Value::Object(base_obj), Value::Object(overlay_obj)) => {
            for (key, overlay_value) in overlay_obj {
                match base_obj.get_mut(&key) {
                    Some(base_value) => deep_merge(base_value, overlay_value),
                    None => {
                        base_obj.insert(key, overlay_value);
                    }
                }
            }
        }
        (Value::Array(base_arr), Value::Array(overlay_arr)) => {
            // Arrays concatenate
            base_arr.extend(overlay_arr);
        }
        (base, overlay) => {
            // Primitives override
            *base = overlay;
        }
    }
}

/// Substitute environment variables in string values.
/// Pattern: ${VAR} where VAR matches [A-Z_][A-Z0-9_]*
/// Escape with $${VAR} to get literal ${VAR}
fn substitute_env_vars(value: &mut Value) -> Result<(), ConfigError> {
    match value {
        Value::String(s) => {
            *s = substitute_env_in_string(s)?;
        }
        Value::Object(obj) => {
            for (_, v) in obj.iter_mut() {
                substitute_env_vars(v)?;
            }
        }
        Value::Array(arr) => {
            for item in arr.iter_mut() {
                substitute_env_vars(item)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Substitute environment variables in a single string
fn substitute_env_in_string(s: &str) -> Result<String, ConfigError> {
    // Regex pattern for env vars: ${VAR} where VAR is uppercase with underscores and digits
    static ENV_VAR_PATTERN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\$\$?\{([A-Z_][A-Z0-9_]*)\}").unwrap());

    let mut result = String::with_capacity(s.len());
    let mut last_end = 0;

    for caps in ENV_VAR_PATTERN.captures_iter(s) {
        let full_match = caps.get(0).unwrap();
        let var_name = caps.get(1).unwrap().as_str();

        // Add text before this match
        result.push_str(&s[last_end..full_match.start()]);

        // Check if this is an escaped pattern ($${ instead of ${)
        let match_str = full_match.as_str();
        if match_str.starts_with("$$") {
            // Escaped - output literal ${VAR}
            result.push_str(&format!("${{{}}}", var_name));
        } else {
            // Not escaped - substitute with env var value
            let value = env::var(var_name).map_err(|_| ConfigError::MissingEnvVar {
                var: var_name.to_string(),
            })?;
            result.push_str(&value);
        }

        last_end = full_match.end();
    }

    // Add remaining text
    result.push_str(&s[last_end..]);

    Ok(result)
}

/// Clear the config cache (useful for testing or forced reload)
pub fn clear_cache() {
    let mut cache = CONFIG_CACHE.write();
    *cache = None;
}

/// Get a string config value by dot-separated key path.
/// Returns None if the key doesn't exist or has wrong type.
pub fn get_string(config: &serde_json::Value, key: &str) -> Option<String> {
    let keys: Vec<&str> = key.split('.').collect();
    let mut value = config;

    for (i, k) in keys.iter().enumerate() {
        match value {
            serde_json::Value::Object(obj) => {
                if let Some(v) = obj.get(*k) {
                    value = v;
                } else {
                    return None;
                }
            }
            _ => {
                if i == keys.len() - 1 {
                    // Last key - try to convert
                    if let Some(s) = value.as_str() {
                        return Some(s.to_string());
                    }
                }
                return None;
            }
        }
    }

    value.as_str().map(|s| s.to_string())
}

/// Get a boolean config value by dot-separated key path.
/// Returns None if the key doesn't exist or has wrong type.
pub fn get_bool(config: &serde_json::Value, key: &str) -> Option<bool> {
    let keys: Vec<&str> = key.split('.').collect();
    let mut value = config;

    for (i, k) in keys.iter().enumerate() {
        match value {
            serde_json::Value::Object(obj) => {
                if let Some(v) = obj.get(*k) {
                    value = v;
                } else {
                    return None;
                }
            }
            _ => {
                if i == keys.len() - 1 {
                    return value.as_bool();
                }
                return None;
            }
        }
    }

    value.as_bool()
}

/// Get an integer config value by dot-separated key path.
/// Returns None if the key doesn't exist or has wrong type.
pub fn get_i64(config: &serde_json::Value, key: &str) -> Option<i64> {
    let keys: Vec<&str> = key.split('.').collect();
    let mut value = config;

    for (i, k) in keys.iter().enumerate() {
        match value {
            serde_json::Value::Object(obj) => {
                if let Some(v) = obj.get(*k) {
                    value = v;
                } else {
                    return None;
                }
            }
            _ => {
                if i == keys.len() - 1 {
                    return value.as_i64();
                }
                return None;
            }
        }
    }

    value.as_i64()
}

/// Get a string array config value by dot-separated key path.
/// Returns None if the key doesn't exist or has wrong type.
pub fn get_string_array(config: &serde_json::Value, key: &str) -> Option<Vec<String>> {
    let keys: Vec<&str> = key.split('.').collect();
    let mut value = config;

    for (i, k) in keys.iter().enumerate() {
        match value {
            serde_json::Value::Object(obj) => {
                if let Some(v) = obj.get(*k) {
                    value = v;
                } else {
                    return None;
                }
            }
            _ => {
                if i == keys.len() - 1 {
                    if let Some(arr) = value.as_array() {
                        return Some(
                            arr.iter()
                                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                                .collect(),
                        );
                    }
                }
                return None;
            }
        }
    }

    if let Some(arr) = value.as_array() {
        Some(
            arr.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect(),
        )
    } else {
        None
    }
}

/// Validation error with path context
#[derive(Debug)]
pub struct ValidationIssue {
    pub path: String,
    pub message: String,
}

/// Validate a config value against basic structural expectations.
/// Returns a list of validation issues (empty if valid).
pub fn validate_config(config: &Value) -> Vec<ValidationIssue> {
    let mut issues = Vec::new();

    if let Value::Object(obj) = config {
        // Check for unknown top-level keys
        let known_keys = [
            "meta",
            "env",
            "wizard",
            "diagnostics",
            "logging",
            "update",
            "browser",
            "ui",
            "auth",
            "models",
            "nodeHost",
            "agents",
            "tools",
            "bindings",
            "broadcast",
            "audio",
            "media",
            "messages",
            "commands",
            "approvals",
            "session",
            "cron",
            "hooks",
            "web",
            "channels",
            "discovery",
            "canvasHost",
            "talk",
            "gateway",
            "skills",
            "plugins",
            "anthropic",
            "sessions",
        ];

        for key in obj.keys() {
            if !known_keys.contains(&key.as_str()) {
                issues.push(ValidationIssue {
                    path: format!(".{}", key),
                    message: format!("Unknown configuration key: {}", key),
                });
            }
        }

        // Validate gateway section if present
        if let Some(Value::Object(gateway)) = obj.get("gateway") {
            if let Some(port) = gateway.get("port") {
                if !port.is_number() {
                    issues.push(ValidationIssue {
                        path: ".gateway.port".to_string(),
                        message: "port must be a number".to_string(),
                    });
                }
            }
        }

        // Validate hooks section if present
        if let Some(Value::Object(hooks)) = obj.get("hooks") {
            if let Some(max_bytes) = hooks.get("maxBodyBytes") {
                if !max_bytes.is_number() {
                    issues.push(ValidationIssue {
                        path: ".hooks.maxBodyBytes".to_string(),
                        message: "maxBodyBytes must be a number".to_string(),
                    });
                }
            }
        }
    } else if !config.is_object() {
        issues.push(ValidationIssue {
            path: ".".to_string(),
            message: "Config root must be an object".to_string(),
        });
    }

    issues
}

/// Configuration encryption at rest
pub mod encryption;

/// JSON Schema generation for configuration
pub mod schema;

/// Generate JSON schema for tinyrobot configuration
pub fn generate_config_schema() -> serde_json::Value {
    schema::generate_config_schema()
}

/// Get JSON schema as a string
pub fn get_config_schema_string() -> String {
    serde_json::to_string_pretty(&generate_config_schema()).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use std::sync::Mutex;
    use tempfile::TempDir;

    /// Mutex to serialize tests that modify environment variables
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    /// Helper to create a temp config file
    fn create_temp_config(dir: &TempDir, name: &str, content: &str) -> PathBuf {
        let path = dir.path().join(name);
        let mut file = File::create(&path).unwrap();
        file.write_all(content.as_bytes()).unwrap();
        path
    }

    #[test]
    fn test_parse_json5_basic() {
        let content = r#"{
            // This is a comment
            "key": "value",
            "number": 42,
            trailing: "comma",
        }"#;

        let path = Path::new("test.json5");
        let result = parse_json5(content, path).unwrap();

        assert_eq!(result["key"], "value");
        assert_eq!(result["number"], 42);
        assert_eq!(result["trailing"], "comma");
    }

    #[test]
    fn test_parse_json5_unquoted_keys() {
        let content = r#"{
            unquotedKey: "value",
            "quotedKey": "value2"
        }"#;

        let path = Path::new("test.json5");
        let result = parse_json5(content, path).unwrap();

        assert_eq!(result["unquotedKey"], "value");
        assert_eq!(result["quotedKey"], "value2");
    }

    #[test]
    fn test_parse_json5_error() {
        let content = r#"{ invalid json }"#;
        let path = Path::new("test.json5");
        let result = parse_json5(content, path);

        assert!(matches!(result, Err(ConfigError::ParseError { .. })));
    }

    #[test]
    fn test_env_var_substitution() {
        let _lock = ENV_LOCK.lock().unwrap();
        env::set_var("TEST_VAR_ONE", "hello");
        env::set_var("TEST_VAR_TWO", "world");

        let result = substitute_env_in_string("${TEST_VAR_ONE} ${TEST_VAR_TWO}!").unwrap();
        assert_eq!(result, "hello world!");

        env::remove_var("TEST_VAR_ONE");
        env::remove_var("TEST_VAR_TWO");
    }

    #[test]
    fn test_env_var_escaped() {
        let result = substitute_env_in_string("$${ESCAPED_VAR}").unwrap();
        assert_eq!(result, "${ESCAPED_VAR}");
    }

    #[test]
    fn test_env_var_missing() {
        let _lock = ENV_LOCK.lock().unwrap();
        env::remove_var("NONEXISTENT_VAR_12345");
        let result = substitute_env_in_string("${NONEXISTENT_VAR_12345}");

        assert!(
            matches!(result, Err(ConfigError::MissingEnvVar { var }) if var == "NONEXISTENT_VAR_12345")
        );
    }

    #[test]
    fn test_env_var_partial_string() {
        let _lock = ENV_LOCK.lock().unwrap();
        env::set_var("TEST_API_KEY", "sk-secret");

        let result = substitute_env_in_string("Bearer ${TEST_API_KEY}").unwrap();
        assert_eq!(result, "Bearer sk-secret");

        env::remove_var("TEST_API_KEY");
    }

    #[test]
    fn test_deep_merge_objects() {
        let mut base = serde_json::json!({
            "a": 1,
            "b": {
                "c": 2,
                "d": 3
            }
        });

        let overlay = serde_json::json!({
            "b": {
                "d": 4,
                "e": 5
            },
            "f": 6
        });

        deep_merge(&mut base, overlay);

        assert_eq!(base["a"], 1);
        assert_eq!(base["b"]["c"], 2);
        assert_eq!(base["b"]["d"], 4); // Overridden
        assert_eq!(base["b"]["e"], 5); // Added
        assert_eq!(base["f"], 6); // Added
    }

    #[test]
    fn test_deep_merge_arrays_concatenate() {
        let mut base = serde_json::json!({
            "arr": [1, 2]
        });

        let overlay = serde_json::json!({
            "arr": [3, 4]
        });

        deep_merge(&mut base, overlay);

        let arr = base["arr"].as_array().unwrap();
        assert_eq!(arr.len(), 4);
        assert_eq!(arr, &vec![1, 2, 3, 4]);
    }

    #[test]
    fn test_include_single_file() {
        let dir = TempDir::new().unwrap();

        create_temp_config(&dir, "base.json5", r#"{ "baseKey": "baseValue" }"#);
        let main_path = create_temp_config(
            &dir,
            "main.json5",
            r#"{
                "$include": "./base.json5",
                "mainKey": "mainValue"
            }"#,
        );

        let config = load_config_uncached(&main_path).unwrap();

        assert_eq!(config["baseKey"], "baseValue");
        assert_eq!(config["mainKey"], "mainValue");
    }

    #[test]
    fn test_include_multiple_files() {
        let dir = TempDir::new().unwrap();

        create_temp_config(&dir, "a.json5", r#"{ "a": 1 }"#);
        create_temp_config(&dir, "b.json5", r#"{ "b": 2 }"#);
        let main_path = create_temp_config(
            &dir,
            "main.json5",
            r#"{
                "$include": ["./a.json5", "./b.json5"],
                "main": 3
            }"#,
        );

        let config = load_config_uncached(&main_path).unwrap();

        assert_eq!(config["a"], 1);
        assert_eq!(config["b"], 2);
        assert_eq!(config["main"], 3);
    }

    #[test]
    fn test_include_only() {
        let dir = TempDir::new().unwrap();

        create_temp_config(&dir, "base.json5", r#"{ "imported": true }"#);
        let main_path = create_temp_config(
            &dir,
            "main.json5",
            r#"{
                "$include": "./base.json5"
            }"#,
        );

        let config = load_config_uncached(&main_path).unwrap();

        assert_eq!(config["imported"], true);
    }

    #[test]
    fn test_circular_include_detection() {
        let dir = TempDir::new().unwrap();

        create_temp_config(&dir, "a.json5", r#"{ "$include": "./b.json5", "a": 1 }"#);
        create_temp_config(&dir, "b.json5", r#"{ "$include": "./a.json5", "b": 2 }"#);
        let main_path = dir.path().join("a.json5");

        let result = load_config_uncached(&main_path);

        assert!(matches!(result, Err(ConfigError::CircularInclude { .. })));
    }

    #[test]
    fn test_include_not_found() {
        let dir = TempDir::new().unwrap();

        let main_path = create_temp_config(
            &dir,
            "main.json5",
            r#"{ "$include": "./nonexistent.json5" }"#,
        );

        let result = load_config_uncached(&main_path);

        assert!(matches!(result, Err(ConfigError::IncludeNotFound { .. })));
    }

    #[test]
    fn test_config_not_exists_returns_empty() {
        let path = PathBuf::from("/nonexistent/path/config.json");
        let result = load_config_uncached(&path).unwrap();

        assert!(result.is_object());
        assert!(result.as_object().unwrap().is_empty());
    }

    #[test]
    fn test_validation_unknown_key() {
        let config = serde_json::json!({
            "gateway": { "port": 18789 },
            "unknownKey": "value"
        });

        let issues = validate_config(&config);

        assert_eq!(issues.len(), 1);
        assert!(issues[0].path.contains("unknownKey"));
    }

    #[test]
    fn test_validation_known_keys_pass() {
        let config = serde_json::json!({
            "gateway": { "port": 18789 },
            "hooks": { "enabled": true },
            "logging": { "level": "debug" }
        });

        let issues = validate_config(&config);

        assert!(issues.is_empty());
    }

    #[test]
    fn test_validation_invalid_port_type() {
        let config = serde_json::json!({
            "gateway": { "port": "not-a-number" }
        });

        let issues = validate_config(&config);

        assert_eq!(issues.len(), 1);
        assert!(issues[0].message.contains("port must be a number"));
    }

    #[test]
    fn test_config_cache_ttl_default() {
        let _lock = ENV_LOCK.lock().unwrap();
        env::remove_var("TINYROBOT_CONFIG_CACHE_MS");
        env::remove_var("TINYROBOT_DISABLE_CONFIG_CACHE");

        let ttl = get_cache_ttl();
        assert_eq!(ttl, Some(Duration::from_millis(200)));
    }

    #[test]
    fn test_config_cache_ttl_custom() {
        let _lock = ENV_LOCK.lock().unwrap();
        // Ensure disabled cache env var is not set
        env::remove_var("TINYROBOT_DISABLE_CONFIG_CACHE");
        env::set_var("TINYROBOT_CONFIG_CACHE_MS", "500");

        let ttl = get_cache_ttl();
        assert_eq!(ttl, Some(Duration::from_millis(500)));

        env::remove_var("TINYROBOT_CONFIG_CACHE_MS");
    }

    #[test]
    fn test_config_cache_disabled() {
        let _lock = ENV_LOCK.lock().unwrap();
        env::set_var("TINYROBOT_DISABLE_CONFIG_CACHE", "1");

        let ttl = get_cache_ttl();
        assert!(ttl.is_none());

        env::remove_var("TINYROBOT_DISABLE_CONFIG_CACHE");
    }

    #[test]
    fn test_get_config_path_default() {
        let _lock = ENV_LOCK.lock().unwrap();
        env::remove_var("TINYROBOT_CONFIG_PATH");
        env::remove_var("TINYROBOT_STATE_DIR");

        let path = get_config_path();
        // Falls back to .json when .json5 doesn't exist on disk
        assert!(path.ends_with(".tinyrobot/tinyrobot.json"));
    }

    #[test]
    fn test_get_config_path_override() {
        let _lock = ENV_LOCK.lock().unwrap();
        env::remove_var("TINYROBOT_STATE_DIR");
        env::set_var("TINYROBOT_CONFIG_PATH", "/custom/path/config.json");

        let path = get_config_path();
        assert_eq!(path, PathBuf::from("/custom/path/config.json"));

        env::remove_var("TINYROBOT_CONFIG_PATH");
    }

    #[test]
    fn test_get_config_path_state_dir() {
        let _lock = ENV_LOCK.lock().unwrap();
        env::remove_var("TINYROBOT_CONFIG_PATH");
        env::set_var("TINYROBOT_STATE_DIR", "/custom/state");

        let path = get_config_path();
        // Falls back to .json when .json5 doesn't exist on disk
        assert_eq!(path, PathBuf::from("/custom/state/tinyrobot.json"));

        env::remove_var("TINYROBOT_STATE_DIR");
    }

    #[test]
    fn test_env_substitution_in_nested_config() {
        let _lock = ENV_LOCK.lock().unwrap();
        env::set_var("TEST_OPENAI_KEY", "sk-test-key");

        let dir = TempDir::new().unwrap();
        let main_path = create_temp_config(
            &dir,
            "config.json5",
            r#"{
                "models": {
                    "providers": {
                        "openai": { "apiKey": "${TEST_OPENAI_KEY}" }
                    }
                }
            }"#,
        );

        let config = load_config_uncached(&main_path).unwrap();

        assert_eq!(
            config["models"]["providers"]["openai"]["apiKey"],
            "sk-test-key"
        );

        env::remove_var("TEST_OPENAI_KEY");
    }

    #[test]
    fn test_include_depth_limit() {
        let dir = TempDir::new().unwrap();

        // Create a chain of includes that exceeds the limit
        for i in 0..12 {
            let next = if i < 11 {
                format!(r#"{{ "$include": "./{}.json5", "level": {} }}"#, i + 1, i)
            } else {
                format!(r#"{{ "level": {} }}"#, i)
            };
            create_temp_config(&dir, &format!("{}.json5", i), &next);
        }

        let main_path = dir.path().join("0.json5");
        let result = load_config_uncached(&main_path);

        assert!(matches!(
            result,
            Err(ConfigError::IncludeDepthExceeded { .. })
        ));
    }

    #[test]
    fn test_clear_cache() {
        // Just verify it doesn't panic
        clear_cache();
    }

    #[test]
    fn test_nested_include_in_array() {
        let dir = TempDir::new().unwrap();

        create_temp_config(&dir, "item.json5", r#"{ "name": "item1" }"#);
        let main_path = create_temp_config(
            &dir,
            "main.json5",
            r#"{
                "items": [
                    { "$include": "./item.json5" }
                ]
            }"#,
        );

        let config = load_config_uncached(&main_path).unwrap();

        assert_eq!(config["items"][0]["name"], "item1");
    }
}

// =============================================================================
// Hierarchical Config Integration
// =============================================================================

/// Re-export hierarchical config types for convenience
pub use hierarchy::{
    ConfigScope, HierarchicalConfig, HierarchyConfigError, ProjectConfig, Secret, UserConfig,
};

/// Re-export hot-reload types
pub use hot_reload::{
    global, init_global, init_global_from_env, start_global, stop_global, ConfigChangeCallback,
    ConfigChangeEvent, ConfigHotReload, FileChangeDetector, HotReloadConfig, HotReloadError,
};

/// Re-export watcher types
pub use watcher::{
    ConfigEvent, ConfigWatcher, ReloadMode, ReloadResult,
};

/// Load the hierarchical configuration (user + project).
///
/// This is the recommended way to load configuration in most cases.
/// It combines user-level and project-level configs with proper precedence.
///
/// # Example
///
/// ```ignore
/// use crate::config::{load_hierarchical_config, HierarchicalConfig};
///
/// #[tokio::main]
/// async fn main() -> Result<(), Box<dyn std::error::Error>> {
///     let config = load_hierarchical_config().await?;
///
///     // Get values with proper precedence
///     let api_key = config.get("api_keys.openai");
///     let project_name = config.get("name");
///
///     Ok(())
/// }
/// ```
pub async fn load_hierarchical_config(
) -> Result<HierarchicalConfig, hierarchy::HierarchyConfigError> {
    hierarchy::load_hierarchical_config().await
}

/// Get the user config file path (~/.tinyrobot/user.json5)
pub fn get_user_config_path() -> PathBuf {
    hierarchy::get_user_config_path()
}

/// Get the user config directory (~/.tinyrobot)
pub fn get_user_config_dir() -> PathBuf {
    hierarchy::get_user_config_dir()
}

/// Search for project config file (.tinyrobot/config.json5 or .tinyrobot.json)
pub fn find_project_config_path() -> Option<PathBuf> {
    hierarchy::find_project_config_path()
}

/// Save user configuration to ~/.tinyrobot/user.json5
pub async fn save_user_config(
    config: &hierarchy::UserConfig,
) -> Result<(), hierarchy::HierarchyConfigError> {
    hierarchy::save_user_config(config).await
}

/// Save project configuration to the project config path
pub async fn save_project_config(
    config: &hierarchy::ProjectConfig,
    path: Option<PathBuf>,
) -> Result<(), hierarchy::HierarchyConfigError> {
    hierarchy::save_project_config(config, path).await
}

/// Get a config value by scope and dot-separated key path.
///
/// This provides backward compatibility with the single-file config approach
/// while supporting the new hierarchical config.
///
/// # Arguments
///
/// * `scope` - The configuration scope to search in
/// * `key` - Dot-separated key path (e.g., "models.providers.openai.apiKey")
///
/// # Returns
///
/// The value if found, None otherwise.
pub fn get_by_scope(scope: &ConfigScope, key: &str) -> Option<Value> {
    let handle = Handle::current();
    match scope {
        ConfigScope::User => {
            let user_config = handle.block_on(hierarchy::load_user_config()).ok()?;
            get_nested_value(&user_config, key)
        }
        ConfigScope::Project(path) => {
            let project_config = load_config_uncached(path).ok()?;
            get_nested_value_from_value(&project_config, key)
        }
        ConfigScope::System => {
            // Return system defaults
            let system_config = hierarchy::SystemConfig::default();
            get_nested_value(&system_config, key)
        }
    }
}

/// Set a config value by scope.
///
/// For User scope, this modifies the user config in memory.
/// For Project scope, this modifies the project config in memory.
/// For System scope, this is not supported (returns error).
///
/// Note: Call `save_user_config` or `save_project_config` to persist changes.
pub fn set_by_scope(
    scope: &ConfigScope,
    key: &str,
    value: Value,
) -> Result<(), hierarchy::HierarchyConfigError> {
    let handle = Handle::current();
    match scope {
        ConfigScope::User => {
            let mut user_config = handle.block_on(hierarchy::load_user_config())?;
            set_nested_value(&mut user_config, key, value);
            handle.block_on(hierarchy::save_user_config(&user_config))?;
            Ok(())
        }
        ConfigScope::Project(path) => {
            let json_value = load_config_uncached(path).map_err(|e| {
                hierarchy::HierarchyConfigError::ReadError {
                    path: path.display().to_string(),
                    message: e.to_string(),
                }
            })?;
            let mut project_config: hierarchy::ProjectConfig = serde_json::from_value(json_value)
                .map_err(|_e| {
                hierarchy::HierarchyConfigError::ParseError {
                    path: path.display().to_string(),
                    message: "Failed to parse project config".to_string(),
                }
            })?;
            set_nested_value(&mut project_config, key, value);
            handle.block_on(hierarchy::save_project_config(
                &project_config,
                Some(path.clone()),
            ))?;
            Ok(())
        }
        ConfigScope::System => Err(hierarchy::HierarchyConfigError::WriteError {
            path: "system".to_string(),
            message: "Cannot modify system config".to_string(),
        }),
    }
}

/// Get a nested value from a serializable struct using dot notation
fn get_nested_value<T: serde::Serialize>(value: &T, key: &str) -> Option<Value> {
    let json = serde_json::to_value(value).ok()?;
    get_nested_value_from_value(&json, key)
}

/// Get a nested value from a JSON Value using dot notation
fn get_nested_value_from_value(value: &Value, key: &str) -> Option<Value> {
    let keys: Vec<&str> = key.split('.').collect();
    let mut current = value;

    for (i, k) in keys.iter().enumerate() {
        match current {
            Value::Object(map) => {
                if let Some(v) = map.get(*k) {
                    current = v;
                } else {
                    return None;
                }
            }
            _ => {
                if i == keys.len() - 1 {
                    return Some(current.clone());
                }
                return None;
            }
        }
    }

    Some(current.clone())
}

/// Set a nested value in a serializable struct using dot notation
fn set_nested_value<T: serde::Serialize + for<'de> serde::Deserialize<'de>>(
    value: &mut T,
    key: &str,
    new_value: Value,
) {
    // Clone the current value to avoid borrow conflicts
    let current_json = serde_json::to_value(&*value)
        .ok()
        .unwrap_or(Value::Object(serde_json::Map::new()));
    let mut json_mut = current_json;
    set_nested_value_in_value(&mut json_mut, key, new_value);
    // Deserialize back - this may fail for some types but that's okay for our use case
    if let Ok(deserialized) = serde_json::from_value(json_mut) {
        *value = deserialized;
    }
}

/// Set a nested value in a JSON Value using dot notation
fn set_nested_value_in_value(value: &mut Value, key: &str, new_value: Value) {
    let keys: Vec<&str> = key.split('.').collect();
    if keys.is_empty() {
        return;
    }

    set_nested_value_recursive(value, &keys, new_value);
}

fn set_nested_value_recursive(value: &mut Value, keys: &[&str], new_value: Value) {
    if keys.is_empty() {
        return;
    }

    if keys.len() == 1 {
        if let Value::Object(map) = value {
            map.insert(keys[0].to_string(), new_value);
        }
        return;
    }

    match value {
        Value::Object(map) => {
            let first_key = keys[0];
            let remaining_keys = &keys[1..];

            if let Some(v) = map.get_mut(first_key) {
                if v.is_null() || !v.is_object() {
                    *v = Value::Object(serde_json::Map::new());
                }
                set_nested_value_recursive(v, remaining_keys, new_value);
            } else {
                // Create the path
                let mut current_obj = new_value;
                for nested_k in remaining_keys.iter().rev() {
                    let mut new_obj = serde_json::Map::new();
                    new_obj.insert(nested_k.to_string(), current_obj);
                    current_obj = Value::Object(new_obj);
                }
                map.insert(first_key.to_string(), current_obj);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod hierarchical_tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_get_user_config_path() {
        let path = get_user_config_path();
        assert!(path.ends_with(".tinyrobot/user.json5"));
    }

    #[test]
    fn test_get_user_config_dir() {
        let dir = get_user_config_dir();
        assert!(dir.ends_with(".tinyrobot"));
    }

    #[test]
    fn test_find_project_config_path() {
        let dir = TempDir::new().unwrap();
        std::fs::create_dir_all(dir.path().join(".tinyrobot")).unwrap();
        std::fs::write(
            dir.path().join(".tinyrobot/config.json5"),
            r#"{ "name": "test" }"#,
        )
        .unwrap();

        let _guard = std::env::set_current_dir(dir.path());
        let found = find_project_config_path();
        assert!(found.is_some());
    }

    #[test]
    fn test_get_by_scope_user() {
        let dir = TempDir::new().unwrap();
        let user_config_path = dir.path().join(".tinyrobot/user.json5");
        std::fs::create_dir_all(user_config_path.parent().unwrap()).unwrap();
        std::fs::write(&user_config_path, r#"{ "personal": { "theme": "dark" } }"#).unwrap();

        let _guard = std::env::set_var(
            "TINYROBOT_CONFIG_DIR",
            dir.path().to_string_lossy().to_string(),
        );
        let value = get_by_scope(&ConfigScope::User, "personal.theme");
        assert_eq!(value, Some(serde_json::json!("dark")));
    }

    #[test]
    fn test_get_nested_value_from_value() {
        let json = serde_json::json!({
            "models": {
                "providers": {
                    "openai": {
                        "apiKey": "sk-test"
                    }
                }
            }
        });

        let value = get_nested_value_from_value(&json, "models.providers.openai.apiKey");
        assert_eq!(value, Some(serde_json::json!("sk-test")));
    }

    #[test]
    fn test_get_nested_value_missing_key() {
        let json = serde_json::json!({
            "models": {
                "providers": {}
            }
        });

        let value = get_nested_value_from_value(&json, "models.providers.openai.apiKey");
        assert!(value.is_none());
    }

    #[test]
    fn test_set_nested_value_in_value() {
        let mut json = serde_json::json!({
            "models": {
                "providers": {}
            }
        });

        set_nested_value_in_value(
            &mut json,
            "models.providers.openai.apiKey",
            serde_json::json!("sk-new"),
        );

        assert_eq!(
            json["models"]["providers"]["openai"]["apiKey"],
            serde_json::json!("sk-new")
        );
    }

    #[test]
    fn test_set_nested_value_creates_path() {
        let mut json = serde_json::json!({});

        set_nested_value_in_value(&mut json, "deep.nested.value", serde_json::json!("found"));

        assert_eq!(json["deep"]["nested"]["value"], serde_json::json!("found"));
    }
}
