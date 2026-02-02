//! File operation tools for agent use
//!
//! Provides secure file read/write/list/search operations with:
//! - Path traversal protection
//! - Configurable allowlists
//! - Size limits
//! - Binary file detection
//! - Approval workflow integration

use crate::config;
use crate::tools::{BoxFuture, Tool, ToolError, ToolOutput};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde_json::json;
use std::fs;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};

/// Maximum default file size for reads (1MB)
const DEFAULT_MAX_READ_SIZE: usize = 1_048_576;
/// Maximum default file size for writes (1MB)
const DEFAULT_MAX_WRITE_SIZE: usize = 1_048_576;
/// Maximum number of directory entries to return
const MAX_DIRECTORY_ENTRIES: usize = 1000;
/// Maximum search results to return
const MAX_SEARCH_RESULTS: usize = 100;

/// File tools configuration
#[derive(Debug, Clone)]
pub struct FileToolsConfig {
    /// Whether file tools are enabled
    pub enabled: bool,
    /// Allowed paths (empty = all paths allowed if require_approval is false)
    pub allowed_paths: Vec<PathBuf>,
    /// Maximum read size in bytes
    pub max_read_size: usize,
    /// Maximum write size in bytes
    pub max_write_size: usize,
    /// Whether to require approval for writes outside allowed paths
    pub require_approval: bool,
}

impl Default for FileToolsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            allowed_paths: Vec::new(),
            max_read_size: DEFAULT_MAX_READ_SIZE,
            max_write_size: DEFAULT_MAX_WRITE_SIZE,
            require_approval: true,
        }
    }
}

impl FileToolsConfig {
    /// Load configuration from the global config
    pub fn from_global_config() -> Self {
        let config = config::load_config().unwrap_or_else(|_| json!({}));

        let enabled = config::get_bool(&config, "tools.files.enabled").unwrap_or(true);
        let require_approval =
            config::get_bool(&config, "tools.files.require_approval").unwrap_or(true);
        let max_read_size = config::get_i64(&config, "tools.files.max_read_size")
            .map(|v| v as usize)
            .unwrap_or(DEFAULT_MAX_READ_SIZE);
        let max_write_size = config::get_i64(&config, "tools.files.max_write_size")
            .map(|v| v as usize)
            .unwrap_or(DEFAULT_MAX_WRITE_SIZE);

        let allowed_paths: Vec<PathBuf> =
            config::get_string_array(&config, "tools.files.allowed_paths")
                .unwrap_or_default()
                .into_iter()
                .map(PathBuf::from)
                .collect();

        Self {
            enabled,
            allowed_paths,
            max_read_size,
            max_write_size,
            require_approval,
        }
    }

    /// Check if a path is within allowed paths
    pub fn is_path_allowed(&self, path: &Path) -> bool {
        if self.allowed_paths.is_empty() {
            return true;
        }

        let canonical = match fs::canonicalize(path) {
            Ok(p) => p,
            Err(_) => path.to_path_buf(),
        };

        self.allowed_paths.iter().any(|allowed| {
            let allowed_canonical = match fs::canonicalize(allowed) {
                Ok(p) => p,
                Err(_) => allowed.clone(),
            };
            canonical.starts_with(&allowed_canonical)
        })
    }
}

/// Validates and sanitizes a file path to prevent path traversal attacks
///
/// # Arguments
/// * `path` - The path to validate
///
/// # Returns
/// * `Ok(PathBuf)` - The sanitized path
/// * `Err(String)` - Error message if path is invalid
pub fn validate_path(path: &str) -> Result<PathBuf, String> {
    if path.is_empty() {
        return Err("Path cannot be empty".to_string());
    }

    // Check for null bytes
    if path.contains('\0') {
        return Err("Path contains null bytes".to_string());
    }

    let path = Path::new(path);

    // Check for path traversal attempts
    for component in path.components() {
        match component {
            Component::ParentDir => {
                return Err("Path traversal (..) not allowed".to_string());
            }
            Component::RootDir => {
                // Absolute paths are allowed but logged
            }
            Component::Normal(_) | Component::CurDir | Component::Prefix(_) => {}
        }
    }

    Ok(path.to_path_buf())
}

/// Resolves a path relative to a base directory
///
/// # Arguments
/// * `path` - The path to resolve
/// * `base_dir` - The base directory to resolve against
///
/// # Returns
/// * `Ok(PathBuf)` - The resolved absolute path
/// * `Err(String)` - Error message if path is invalid
pub fn resolve_path(path: &str, base_dir: Option<&Path>) -> Result<PathBuf, String> {
    let path = validate_path(path)?;

    if path.is_absolute() {
        Ok(path)
    } else if let Some(base) = base_dir {
        Ok(base.join(path))
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .map_err(|e| format!("Failed to get current directory: {}", e))
    }
}

/// Detects if content is binary
///
/// Uses a heuristic: checks for null bytes and high ratio of non-printable characters
pub fn is_binary_content(content: &[u8]) -> bool {
    if content.is_empty() {
        return false;
    }

    // Check for null bytes in first 8KB
    let sample_size = content.len().min(8192);
    let sample = &content[..sample_size];

    // If contains null byte, it's binary
    if sample.contains(&0) {
        return true;
    }

    // Count non-printable characters (excluding common whitespace)
    let non_printable: usize = sample
        .iter()
        .filter(|&&b| {
            // Allow printable ASCII, tab, newline, carriage return
            !(b >= 32 && b <= 126 || b == 9 || b == 10 || b == 13)
        })
        .count();

    // If more than 30% non-printable, consider it binary
    let ratio = non_printable as f64 / sample.len() as f64;
    ratio > 0.3
}

/// Format file size for display
fn format_file_size(size: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB"];
    let mut size = size as f64;
    let mut unit_idx = 0;

    while size >= 1024.0 && unit_idx < UNITS.len() - 1 {
        size /= 1024.0;
        unit_idx += 1;
    }

    format!("{:.1} {}", size, UNITS[unit_idx])
}

/// Get file metadata as JSON
fn get_file_metadata(path: &Path) -> Result<serde_json::Value, String> {
    let metadata = fs::metadata(path).map_err(|e| format!("Failed to get metadata: {}", e))?;

    let file_type = if metadata.is_file() {
        "file"
    } else if metadata.is_dir() {
        "directory"
    } else if metadata.is_symlink() {
        "symlink"
    } else {
        "other"
    };

    Ok(json!({
        "size": metadata.len(),
        "size_formatted": format_file_size(metadata.len()),
        "type": file_type,
        "readonly": metadata.permissions().readonly(),
        "modified": metadata.modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs()),
        "accessed": metadata.accessed()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs()),
        "created": metadata.created()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs()),
    }))
}

/// Read file tool - reads file content with support for text and binary files
pub struct ReadFileTool;

impl Tool for ReadFileTool {
    fn name(&self) -> &str {
        "read_file"
    }

    fn description(&self) -> &str {
        "Read the contents of a file. Supports text and binary files (returned as base64). Use offset and limit for large files."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path to the file to read"
                },
                "offset": {
                    "type": "integer",
                    "description": "Byte offset to start reading from (for large files)",
                    "default": 0
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of bytes to read",
                    "default": 1048576
                }
            },
            "required": ["path"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = FileToolsConfig::from_global_config();

            if !config.enabled {
                return Err(ToolError::Disabled("File tools are disabled".to_string()));
            }

            let path_str = params.get("path").and_then(|v| v.as_str()).ok_or_else(|| {
                ToolError::InvalidParameters("Missing required parameter: path".to_string())
            })?;

            let offset = params.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let limit = params
                .get("limit")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
                .unwrap_or(config.max_read_size);

            // Validate path
            let path = resolve_path(path_str, None).map_err(|e| ToolError::InvalidParameters(e))?;

            // Check if path is allowed
            if !config.is_path_allowed(&path) {
                return Err(ToolError::ExecutionError(format!(
                    "Path '{}' is outside allowed directories",
                    path.display()
                )));
            }

            // Check if file exists
            if !path.exists() {
                return Err(ToolError::ExecutionError(format!(
                    "File not found: {}",
                    path.display()
                )));
            }

            // Check if it's a file
            if !path.is_file() {
                return Err(ToolError::ExecutionError(format!(
                    "'{}' is not a file",
                    path.display()
                )));
            }

            // Get file metadata
            let metadata = get_file_metadata(&path).map_err(|e| ToolError::ExecutionError(e))?;

            // Read file content
            let content = fs::read(&path)
                .map_err(|e| ToolError::ExecutionError(format!("Failed to read file: {}", e)))?;

            // Check size limit
            if content.len() > config.max_read_size && offset == 0 && limit >= config.max_read_size
            {
                return Err(ToolError::ExecutionError(format!(
                    "File size ({} bytes) exceeds maximum read size ({} bytes). Use offset and limit parameters to read in chunks.",
                    content.len(),
                    config.max_read_size
                )));
            }

            // Apply offset and limit
            let start = offset.min(content.len());
            let end = (offset + limit).min(content.len());
            let content_slice = &content[start..end];

            // Detect if binary
            let is_binary = is_binary_content(content_slice);

            let result = if is_binary {
                json!({
                    "path": path.display().to_string(),
                    "content": BASE64.encode(content_slice),
                    "encoding": "base64",
                    "is_binary": true,
                    "metadata": metadata,
                    "offset": offset,
                    "total_size": content.len(),
                    "read_size": content_slice.len(),
                    "truncated": end < content.len(),
                })
            } else {
                // Try to convert to UTF-8
                match String::from_utf8(content_slice.to_vec()) {
                    Ok(text) => json!({
                        "path": path.display().to_string(),
                        "content": text,
                        "encoding": "utf-8",
                        "is_binary": false,
                        "metadata": metadata,
                        "offset": offset,
                        "total_size": content.len(),
                        "read_size": content_slice.len(),
                        "truncated": end < content.len(),
                    }),
                    Err(_) => json!({
                        "path": path.display().to_string(),
                        "content": BASE64.encode(content_slice),
                        "encoding": "base64",
                        "is_binary": true,
                        "metadata": metadata,
                        "offset": offset,
                        "total_size": content.len(),
                        "read_size": content_slice.len(),
                        "truncated": end < content.len(),
                        "note": "File contains invalid UTF-8, returned as base64",
                    }),
                }
            };

            Ok(ToolOutput::success(result.to_string()))
        })
    }
}

/// Write file tool - writes content to a file
pub struct WriteFileTool;

impl Tool for WriteFileTool {
    fn name(&self) -> &str {
        "write_file"
    }

    fn description(&self) -> &str {
        "Write content to a file. Can create new files or overwrite existing ones. Supports base64 encoding for binary content."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path to the file to write"
                },
                "content": {
                    "type": "string",
                    "description": "Content to write to the file"
                },
                "encoding": {
                    "type": "string",
                    "description": "Content encoding (utf-8 or base64)",
                    "enum": ["utf-8", "base64"],
                    "default": "utf-8"
                },
                "append": {
                    "type": "boolean",
                    "description": "Append to existing file instead of overwriting",
                    "default": false
                },
                "create_dirs": {
                    "type": "boolean",
                    "description": "Create parent directories if they don't exist",
                    "default": false
                }
            },
            "required": ["path", "content"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = FileToolsConfig::from_global_config();

            if !config.enabled {
                return Err(ToolError::Disabled("File tools are disabled".to_string()));
            }

            let path_str = params.get("path").and_then(|v| v.as_str()).ok_or_else(|| {
                ToolError::InvalidParameters("Missing required parameter: path".to_string())
            })?;

            let content = params
                .get("content")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    ToolError::InvalidParameters("Missing required parameter: content".to_string())
                })?;

            let encoding = params
                .get("encoding")
                .and_then(|v| v.as_str())
                .unwrap_or("utf-8");
            let append = params
                .get("append")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let create_dirs = params
                .get("create_dirs")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            // Validate path
            let path = resolve_path(path_str, None).map_err(|e| ToolError::InvalidParameters(e))?;

            // Check if path is allowed
            let is_allowed = config.is_path_allowed(&path);
            if !is_allowed && config.require_approval {
                return Err(ToolError::ApprovalDenied);
            }

            // Decode content if base64
            let content_bytes = if encoding == "base64" {
                BASE64
                    .decode(content)
                    .map_err(|e| ToolError::InvalidParameters(format!("Invalid base64: {}", e)))?
            } else {
                content.as_bytes().to_vec()
            };

            // Check size limit
            if content_bytes.len() > config.max_write_size {
                return Err(ToolError::ExecutionError(format!(
                    "Content size ({} bytes) exceeds maximum write size ({} bytes)",
                    content_bytes.len(),
                    config.max_write_size
                )));
            }

            // Create parent directories if requested
            if create_dirs {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).map_err(|e| {
                        ToolError::ExecutionError(format!("Failed to create directories: {}", e))
                    })?;
                }
            }

            // Write file
            let write_result = if append && path.exists() {
                fs::OpenOptions::new()
                    .append(true)
                    .open(&path)
                    .and_then(|mut file| file.write_all(&content_bytes))
            } else {
                fs::write(&path, &content_bytes)
            };

            match write_result {
                Ok(_) => {
                    let metadata = get_file_metadata(&path).unwrap_or(json!({}));

                    Ok(ToolOutput::success(
                        json!({
                            "path": path.display().to_string(),
                            "bytes_written": content_bytes.len(),
                            "append": append,
                            "metadata": metadata,
                        })
                        .to_string(),
                    ))
                }
                Err(e) => Err(ToolError::ExecutionError(format!(
                    "Failed to write file: {}",
                    e
                ))),
            }
        })
    }
}

/// List directory tool - lists directory contents
pub struct ListDirectoryTool;

impl Tool for ListDirectoryTool {
    fn name(&self) -> &str {
        "list_directory"
    }

    fn description(&self) -> &str {
        "List the contents of a directory. Returns files and subdirectories with metadata. Supports recursive listing and pattern matching."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path to the directory to list",
                    "default": "."
                },
                "recursive": {
                    "type": "boolean",
                    "description": "List contents recursively",
                    "default": false
                },
                "pattern": {
                    "type": "string",
                    "description": "Glob pattern to filter entries (e.g., '*.rs', '*.txt')"
                }
            }
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = FileToolsConfig::from_global_config();

            if !config.enabled {
                return Err(ToolError::Disabled("File tools are disabled".to_string()));
            }

            let path_str = params.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let recursive = params
                .get("recursive")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let pattern = params.get("pattern").and_then(|v| v.as_str());

            // Validate path
            let path = resolve_path(path_str, None).map_err(|e| ToolError::InvalidParameters(e))?;

            // Check if path is allowed
            if !config.is_path_allowed(&path) {
                return Err(ToolError::ExecutionError(format!(
                    "Path '{}' is outside allowed directories",
                    path.display()
                )));
            }

            // Check if directory exists
            if !path.exists() {
                return Err(ToolError::ExecutionError(format!(
                    "Directory not found: {}",
                    path.display()
                )));
            }

            // Check if it's a directory
            if !path.is_dir() {
                return Err(ToolError::ExecutionError(format!(
                    "'{}' is not a directory",
                    path.display()
                )));
            }

            // Read directory entries
            let entries = fs::read_dir(&path).map_err(|e| {
                ToolError::ExecutionError(format!("Failed to read directory: {}", e))
            })?;

            let mut files = Vec::new();
            let mut directories = Vec::new();
            let mut total_count = 0;

            for entry_result in entries {
                if total_count >= MAX_DIRECTORY_ENTRIES {
                    break;
                }

                let entry = match entry_result {
                    Ok(e) => e,
                    Err(_) => continue,
                };

                let name = entry.file_name().to_string_lossy().to_string();

                // Apply pattern filter if specified
                if let Some(pat) = pattern {
                    if !glob::Pattern::new(pat)
                        .map(|p| p.matches(&name))
                        .unwrap_or(true)
                    {
                        continue;
                    }
                }

                let entry_path = entry.path();
                let metadata = match get_file_metadata(&entry_path) {
                    Ok(m) => m,
                    Err(_) => continue,
                };

                let entry_info = json!({
                    "name": name,
                    "path": entry_path.display().to_string(),
                    "metadata": metadata,
                });

                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    directories.push(entry_info);

                    // Handle recursive listing
                    if recursive && total_count < MAX_DIRECTORY_ENTRIES {
                        if let Ok(sub_entries) = list_directory_recursive(&entry_path, pattern) {
                            for sub_entry in sub_entries {
                                if total_count >= MAX_DIRECTORY_ENTRIES {
                                    break;
                                }
                                if sub_entry["metadata"]["type"] == "directory" {
                                    directories.push(sub_entry);
                                } else {
                                    files.push(sub_entry);
                                }
                                total_count += 1;
                            }
                        }
                    }
                } else {
                    files.push(entry_info);
                }

                total_count += 1;
            }

            Ok(ToolOutput::success(
                json!({
                    "path": path.display().to_string(),
                    "directories": directories,
                    "files": files,
                    "total_count": total_count,
                    "truncated": total_count >= MAX_DIRECTORY_ENTRIES,
                })
                .to_string(),
            ))
        })
    }
}

/// Helper function for recursive directory listing
fn list_directory_recursive(
    path: &Path,
    pattern: Option<&str>,
) -> Result<Vec<serde_json::Value>, String> {
    let mut results = Vec::new();

    let entries = fs::read_dir(path).map_err(|e| e.to_string())?;

    for entry_result in entries {
        let entry = match entry_result {
            Ok(e) => e,
            Err(_) => continue,
        };

        let name = entry.file_name().to_string_lossy().to_string();

        // Apply pattern filter if specified
        if let Some(pat) = pattern {
            if !glob::Pattern::new(pat)
                .map(|p| p.matches(&name))
                .unwrap_or(true)
            {
                continue;
            }
        }

        let entry_path = entry.path();
        let metadata = match get_file_metadata(&entry_path) {
            Ok(m) => m,
            Err(_) => continue,
        };

        let entry_info = json!({
            "name": name,
            "path": entry_path.display().to_string(),
            "metadata": metadata,
        });

        results.push(entry_info);

        // Recurse into subdirectories
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            if let Ok(sub_entries) = list_directory_recursive(&entry_path, pattern) {
                results.extend(sub_entries);
            }
        }
    }

    Ok(results)
}

/// Search files tool - searches file contents
pub struct SearchFilesTool;

impl Tool for SearchFilesTool {
    fn name(&self) -> &str {
        "search_files"
    }

    fn description(&self) -> &str {
        "Search for text content within files. Searches recursively through directories. Supports glob patterns and case sensitivity options."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path to search in (file or directory)",
                    "default": "."
                },
                "query": {
                    "type": "string",
                    "description": "Text to search for"
                },
                "glob": {
                    "type": "string",
                    "description": "Glob pattern to filter files (e.g., '*.rs', '*.js')"
                },
                "case_sensitive": {
                    "type": "boolean",
                    "description": "Perform case-sensitive search",
                    "default": false
                }
            },
            "required": ["query"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = FileToolsConfig::from_global_config();

            if !config.enabled {
                return Err(ToolError::Disabled("File tools are disabled".to_string()));
            }

            let path_str = params.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let query = params
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    ToolError::InvalidParameters("Missing required parameter: query".to_string())
                })?;

            let glob_pattern = params.get("glob").and_then(|v| v.as_str());
            let case_sensitive = params
                .get("case_sensitive")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            // Validate path
            let path = resolve_path(path_str, None).map_err(|e| ToolError::InvalidParameters(e))?;

            // Check if path is allowed
            if !config.is_path_allowed(&path) {
                return Err(ToolError::ExecutionError(format!(
                    "Path '{}' is outside allowed directories",
                    path.display()
                )));
            }

            // Check if directory exists
            if !path.exists() {
                return Err(ToolError::ExecutionError(format!(
                    "Path not found: {}",
                    path.display()
                )));
            }

            let mut results = Vec::new();
            let mut files_searched = 0;

            // Walk directory and search files
            search_directory(
                &path,
                query,
                glob_pattern,
                case_sensitive,
                &mut results,
                &mut files_searched,
                &config,
            )
            .map_err(|e| ToolError::ExecutionError(e))?;

            Ok(ToolOutput::success(
                json!({
                    "path": path.display().to_string(),
                    "query": query,
                    "files_searched": files_searched,
                    "matches": results,
                    "total_matches": results.len(),
                    "truncated": results.len() >= MAX_SEARCH_RESULTS,
                })
                .to_string(),
            ))
        })
    }
}

/// Search a directory for files containing the query
fn search_directory(
    path: &Path,
    query: &str,
    glob_pattern: Option<&str>,
    case_sensitive: bool,
    results: &mut Vec<serde_json::Value>,
    files_searched: &mut usize,
    config: &FileToolsConfig,
) -> Result<(), String> {
    if !path.is_dir() {
        // Search a single file
        if let Some(file_results) = search_file(path, query, case_sensitive, config.max_read_size) {
            *files_searched += 1;
            if !file_results.is_empty() {
                results.push(json!({
                    "path": path.display().to_string(),
                    "matches": file_results,
                }));
            }
        }
        return Ok(());
    }

    let entries = fs::read_dir(path).map_err(|e| e.to_string())?;

    for entry_result in entries {
        if results.len() >= MAX_SEARCH_RESULTS {
            break;
        }

        let entry = match entry_result {
            Ok(e) => e,
            Err(_) => continue,
        };

        let entry_path = entry.path();

        // Check if path is allowed
        if !config.is_path_allowed(&entry_path) {
            continue;
        }

        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            // Recurse into subdirectories
            if let Err(e) = search_directory(
                &entry_path,
                query,
                glob_pattern,
                case_sensitive,
                results,
                files_searched,
                config,
            ) {
                tracing::warn!("Error searching directory {}: {}", entry_path.display(), e);
            }
        } else {
            // Apply glob pattern filter
            if let Some(pat) = glob_pattern {
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                if !glob::Pattern::new(pat)
                    .map(|p| p.matches(&name_str))
                    .unwrap_or(true)
                {
                    continue;
                }
            }

            // Search file
            if let Some(file_results) =
                search_file(&entry_path, query, case_sensitive, config.max_read_size)
            {
                *files_searched += 1;
                if !file_results.is_empty() {
                    results.push(json!({
                        "path": entry_path.display().to_string(),
                        "matches": file_results,
                    }));
                }
            }
        }
    }

    Ok(())
}

/// Search a single file for the query string
fn search_file(
    path: &Path,
    query: &str,
    case_sensitive: bool,
    max_size: usize,
) -> Option<Vec<serde_json::Value>> {
    // Skip binary files and files that are too large
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > max_size as u64 {
        return None;
    }

    let content = fs::read(path).ok()?;

    // Skip binary files
    if is_binary_content(&content) {
        return None;
    }

    let text = String::from_utf8(content).ok()?;
    let search_query = if case_sensitive {
        query.to_string()
    } else {
        query.to_lowercase()
    };

    let mut matches = Vec::new();

    for (line_num, line) in text.lines().enumerate() {
        let search_line = if case_sensitive {
            line.to_string()
        } else {
            line.to_lowercase()
        };

        if search_line.contains(&search_query) {
            matches.push(json!({
                "line": line_num + 1,
                "content": line,
            }));

            // Limit matches per file
            if matches.len() >= 100 {
                break;
            }
        }
    }

    if matches.is_empty() {
        None
    } else {
        Some(matches)
    }
}

/// Apply patch tool - applies a simple string replacement patch
pub struct ApplyPatchTool;

impl Tool for ApplyPatchTool {
    fn name(&self) -> &str {
        "apply_patch"
    }

    fn description(&self) -> &str {
        "Apply a simple string replacement patch to a file. Replaces the first occurrence of old_string with new_string. The old_string must be unique in the file."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path to the file to patch"
                },
                "old_string": {
                    "type": "string",
                    "description": "String to replace (must be unique in file)"
                },
                "new_string": {
                    "type": "string",
                    "description": "Replacement string"
                }
            },
            "required": ["path", "old_string", "new_string"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let config = FileToolsConfig::from_global_config();

            if !config.enabled {
                return Err(ToolError::Disabled("File tools are disabled".to_string()));
            }

            let path_str = params.get("path").and_then(|v| v.as_str()).ok_or_else(|| {
                ToolError::InvalidParameters("Missing required parameter: path".to_string())
            })?;

            let old_string = params
                .get("old_string")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    ToolError::InvalidParameters(
                        "Missing required parameter: old_string".to_string(),
                    )
                })?;

            let new_string = params
                .get("new_string")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    ToolError::InvalidParameters(
                        "Missing required parameter: new_string".to_string(),
                    )
                })?;

            // Validate path
            let path = resolve_path(path_str, None).map_err(|e| ToolError::InvalidParameters(e))?;

            // Check if path is allowed
            let is_allowed = config.is_path_allowed(&path);
            if !is_allowed && config.require_approval {
                return Err(ToolError::ApprovalDenied);
            }

            // Check if file exists
            if !path.exists() {
                return Err(ToolError::ExecutionError(format!(
                    "File not found: {}",
                    path.display()
                )));
            }

            // Read file content
            let content = fs::read_to_string(&path).map_err(|e| {
                if e.kind() == std::io::ErrorKind::InvalidData {
                    ToolError::ExecutionError("File appears to be binary, cannot patch".to_string())
                } else {
                    ToolError::ExecutionError(format!("Failed to read file: {}", e))
                }
            })?;

            // Count occurrences
            let count = content.matches(old_string).count();

            if count == 0 {
                return Err(ToolError::ExecutionError(format!(
                    "String to replace not found in file: '{}'",
                    old_string.chars().take(50).collect::<String>()
                )));
            }

            if count > 1 {
                return Err(ToolError::ExecutionError(format!(
                    "String to replace found {} times in file. Must be unique for replacement.",
                    count
                )));
            }

            // Apply the patch
            let new_content = content.replacen(old_string, new_string, 1);

            // Write back
            match fs::write(&path, new_content) {
                Ok(_) => Ok(ToolOutput::success(
                    json!({
                        "path": path.display().to_string(),
                        "replacements": 1,
                        "bytes_changed": new_string.len() as i64 - old_string.len() as i64,
                    })
                    .to_string(),
                )),
                Err(e) => Err(ToolError::ExecutionError(format!(
                    "Failed to write file: {}",
                    e
                ))),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_validate_path_valid() {
        assert!(validate_path("file.txt").is_ok());
        assert!(validate_path("/absolute/path/file.txt").is_ok());
        assert!(validate_path("./relative/path/file.txt").is_ok());
        assert!(validate_path("dir/file.txt").is_ok());
    }

    #[test]
    fn test_validate_path_traversal() {
        assert!(validate_path("../file.txt").is_err());
        assert!(validate_path("dir/../../file.txt").is_err());
        assert!(validate_path("./../file.txt").is_err());
    }

    #[test]
    fn test_validate_path_null_bytes() {
        assert!(validate_path("file\0.txt").is_err());
    }

    #[test]
    fn test_is_binary_content() {
        // Text content
        assert!(!is_binary_content(b"Hello, World!"));
        assert!(!is_binary_content("Hello, 世界!".as_bytes()));

        // Binary content with null bytes
        assert!(is_binary_content(b"Hello\0World"));

        // Binary-like content (high non-printable ratio)
        let binary: Vec<u8> = (0..100).map(|i| (i % 256) as u8).collect();
        assert!(is_binary_content(&binary));
    }

    #[test]
    fn test_format_file_size() {
        assert_eq!(format_file_size(0), "0.0 B");
        assert_eq!(format_file_size(512), "512.0 B");
        assert_eq!(format_file_size(1024), "1.0 KB");
        assert_eq!(format_file_size(1536), "1.5 KB");
        assert_eq!(format_file_size(1024 * 1024), "1.0 MB");
        assert_eq!(format_file_size(1024 * 1024 * 1024), "1.0 GB");
    }

    #[test]
    fn test_file_tools_config_default() {
        let config = FileToolsConfig::default();
        assert!(config.enabled);
        assert!(config.allowed_paths.is_empty());
        assert_eq!(config.max_read_size, DEFAULT_MAX_READ_SIZE);
        assert_eq!(config.max_write_size, DEFAULT_MAX_WRITE_SIZE);
        assert!(config.require_approval);
    }

    #[tokio::test]
    async fn test_read_file_tool() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.txt");
        fs::write(&file_path, "Hello, World!").unwrap();

        let tool = ReadFileTool;
        let params = json!({
            "path": file_path.to_str().unwrap(),
        });

        let result = tool.execute(params).await;
        assert!(result.is_ok());

        let output = result.unwrap();
        assert!(output.success);
        assert!(output.content.contains("Hello, World!"));
    }

    #[tokio::test]
    async fn test_write_file_tool() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("write_test.txt");

        let tool = WriteFileTool;
        let params = json!({
            "path": file_path.to_str().unwrap(),
            "content": "Test content",
        });

        let result = tool.execute(params).await;
        assert!(result.is_ok());

        let content = fs::read_to_string(&file_path).unwrap();
        assert_eq!(content, "Test content");
    }

    #[tokio::test]
    async fn test_list_directory_tool() {
        let temp_dir = TempDir::new().unwrap();
        fs::create_dir(temp_dir.path().join("subdir")).unwrap();
        fs::write(temp_dir.path().join("file1.txt"), "content1").unwrap();
        fs::write(temp_dir.path().join("file2.txt"), "content2").unwrap();

        let tool = ListDirectoryTool;
        let params = json!({
            "path": temp_dir.path().to_str().unwrap(),
        });

        let result = tool.execute(params).await;
        assert!(result.is_ok());

        let output = result.unwrap();
        assert!(output.content.contains("file1.txt"));
        assert!(output.content.contains("file2.txt"));
        assert!(output.content.contains("subdir"));
    }

    #[tokio::test]
    async fn test_search_files_tool() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(
            temp_dir.path().join("search.txt"),
            "Hello World\nHello Rust",
        )
        .unwrap();

        let tool = SearchFilesTool;
        let params = json!({
            "path": temp_dir.path().to_str().unwrap(),
            "query": "Hello",
        });

        let result = tool.execute(params).await;
        assert!(result.is_ok());

        let output = result.unwrap();
        assert!(output.content.contains("search.txt"));
    }

    #[tokio::test]
    async fn test_apply_patch_tool() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("patch.txt");
        fs::write(&file_path, "Hello World").unwrap();

        let tool = ApplyPatchTool;
        let params = json!({
            "path": file_path.to_str().unwrap(),
            "old_string": "World",
            "new_string": "Rust",
        });

        let result = tool.execute(params).await;
        assert!(result.is_ok());

        let content = fs::read_to_string(&file_path).unwrap();
        assert_eq!(content, "Hello Rust");
    }

    #[tokio::test]
    async fn test_apply_patch_non_unique() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("patch.txt");
        fs::write(&file_path, "Hello World World").unwrap();

        let tool = ApplyPatchTool;
        let params = json!({
            "path": file_path.to_str().unwrap(),
            "old_string": "World",
            "new_string": "Rust",
        });

        let result = tool.execute(params).await;
        assert!(result.is_err());
    }
}
