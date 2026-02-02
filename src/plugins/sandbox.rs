//! Plugin Sandbox Filesystem
//!
//! Provides a secure, isolated filesystem abstraction for WASM plugins.
//! Plugins can only access files within their designated sandbox directory.
//!
//! Security features:
//! - Path canonicalization to prevent path traversal attacks
//! - Read-only mode support for untrusted plugins
//! - Configurable allowed operations (read, write, list, etc.)
//! - Symlink handling with security checks
//! - File size and type restrictions

use async_trait::async_trait;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thiserror::Error;
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Sandbox errors
#[derive(Error, Debug)]
pub enum SandboxError {
    #[error("Path traversal attempt detected: {0}")]
    PathTraversal(String),

    #[error("Access denied to path: {0}")]
    AccessDenied(String),

    #[error("File not found: {0}")]
    NotFound(String),

    #[error("Not a directory: {0}")]
    NotADirectory(String),

    #[error("Operation not permitted: {0}")]
    OperationNotPermitted(String),

    #[error("I/O error: {0}")]
    IoError(String),

    #[error("File too large (max: {max_bytes} bytes)")]
    FileTooLarge { max_bytes: u64 },

    #[error("Symbolic link loop detected")]
    SymlinkLoop,

    #[error("Invalid filename: {0}")]
    InvalidFilename(String),
}

/// Sandbox permissions
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    /// Read files
    Read,
    /// Write files
    Write,
    /// Create new files
    Create,
    /// Delete files
    Delete,
    /// List directory contents
    ListDir,
    /// Create directories
    MakeDir,
    /// Remove directories
    RemoveDir,
    /// Follow symbolic links
    FollowLinks,
    /// Read file metadata
    ReadMetadata,
    /// Write file metadata
    WriteMetadata,
}

impl std::fmt::Display for Permission {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Permission::Read => write!(f, "read"),
            Permission::Write => write!(f, "write"),
            Permission::Create => write!(f, "create"),
            Permission::Delete => write!(f, "delete"),
            Permission::ListDir => write!(f, "list_dir"),
            Permission::MakeDir => write!(f, "make_dir"),
            Permission::RemoveDir => write!(f, "remove_dir"),
            Permission::FollowLinks => write!(f, "follow_links"),
            Permission::ReadMetadata => write!(f, "read_metadata"),
            Permission::WriteMetadata => write!(f, "write_metadata"),
        }
    }
}

/// Sandbox configuration
#[derive(Debug, Clone)]
pub struct SandboxConfig {
    /// Root directory for this sandbox
    pub root_path: PathBuf,
    /// Allowed permissions
    pub permissions: HashSet<Permission>,
    /// Maximum file size in bytes (0 = unlimited)
    pub max_file_size: u64,
    /// Maximum total storage in bytes (0 = unlimited)
    pub max_storage_bytes: u64,
    /// Allowed file extensions (empty = all)
    pub allowed_extensions: HashSet<String>,
    /// Blocked file extensions (takes precedence)
    pub blocked_extensions: HashSet<String>,
    /// Whether to allow symbolic links
    pub allow_symlinks: bool,
    /// Whether this is a read-only sandbox
    pub read_only: bool,
    /// Hidden files pattern (glob style)
    pub hidden_patterns: Vec<String>,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        let mut allowed_extensions = HashSet::new();
        allowed_extensions.insert("txt".to_string());
        allowed_extensions.insert("json".to_string());
        allowed_extensions.insert("yaml".to_string());
        allowed_extensions.insert("yml".to_string());
        allowed_extensions.insert("md".to_string());
        allowed_extensions.insert("log".to_string());
        allowed_extensions.insert("csv".to_string());

        let mut blocked_extensions = HashSet::new();
        blocked_extensions.insert("exe".to_string());
        blocked_extensions.insert("bat".to_string());
        blocked_extensions.insert("sh".to_string());
        blocked_extensions.insert("bin".to_string());
        blocked_extensions.insert("so".to_string());
        blocked_extensions.insert("dll".to_string());

        Self {
            root_path: PathBuf::from("/tmp/tinyrobot-sandbox"),
            permissions: HashSet::new(),
            max_file_size: 10 * 1024 * 1024,      // 10MB
            max_storage_bytes: 100 * 1024 * 1024, // 100MB
            allowed_extensions,
            blocked_extensions,
            allow_symlinks: false,
            read_only: false,
            hidden_patterns: vec![".*".to_string(), "*~".to_string()],
        }
    }
}

impl SandboxConfig {
    /// Create a new sandbox configuration
    pub fn new(root_path: PathBuf) -> Self {
        let mut config = Self::default();
        config.root_path = root_path;
        config
    }

    /// Add a permission
    pub fn add_permission(mut self, permission: Permission) -> Self {
        self.permissions.insert(permission);
        self
    }

    /// Add multiple permissions
    pub fn with_permissions(mut self, permissions: &[Permission]) -> Self {
        self.permissions.extend(permissions.iter().copied());
        self
    }

    /// Allow read-only access
    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    /// Allow all permissions
    pub fn allow_all(self) -> Self {
        self.with_permissions(&[
            Permission::Read,
            Permission::Write,
            Permission::Create,
            Permission::Delete,
            Permission::ListDir,
            Permission::MakeDir,
            Permission::RemoveDir,
            Permission::FollowLinks,
            Permission::ReadMetadata,
            Permission::WriteMetadata,
        ])
    }

    /// Build the sandbox root directory
    pub async fn create_root(&self) -> Result<(), SandboxError> {
        if !self.root_path.exists() {
            fs::create_dir_all(&self.root_path).await.map_err(|e| {
                SandboxError::IoError(format!("Failed to create sandbox root: {}", e))
            })?;
        }
        Ok(())
    }
}

/// A sandboxed file entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub is_directory: bool,
    pub size: u64,
    pub modified: chrono::DateTime<chrono::Utc>,
    pub is_symlink: bool,
    pub symlink_target: Option<String>,
}

/// Sandbox filesystem trait
#[async_trait]
pub trait SandboxFilesystem: Send + Sync {
    /// Check if a path is allowed
    fn is_allowed(&self, path: &Path) -> bool;

    /// Canonicalize a path within the sandbox
    fn canonicalize(&self, path: &Path) -> Result<PathBuf, SandboxError>;

    /// Read a file
    async fn read_file(&self, path: &Path) -> Result<Vec<u8>, SandboxError>;

    /// Write to a file
    async fn write_file(&self, path: &Path, contents: &[u8]) -> Result<(), SandboxError>;

    /// Append to a file
    async fn append_file(&self, path: &Path, contents: &[u8]) -> Result<(), SandboxError>;

    /// Delete a file
    async fn delete_file(&self, path: &Path) -> Result<(), SandboxError>;

    /// List directory contents
    async fn list_dir(&self, path: &Path) -> Result<Vec<FileEntry>, SandboxError>;

    /// Check if path exists
    async fn exists(&self, path: &Path) -> Result<bool, SandboxError>;

    /// Check if path is a directory
    async fn is_directory(&self, path: &Path) -> Result<bool, SandboxError>;

    /// Create a directory
    async fn create_dir(&self, path: &Path) -> Result<(), SandboxError>;

    /// Remove a directory
    async fn remove_dir(&self, path: &Path, recursive: bool) -> Result<(), SandboxError>;

    /// Get file metadata
    async fn metadata(&self, path: &Path) -> Result<FileEntry, SandboxError>;

    /// Copy a file
    async fn copy_file(&self, src: &Path, dst: &Path) -> Result<(), SandboxError>;

    /// Move a file
    async fn move_file(&self, src: &Path, dst: &Path) -> Result<(), SandboxError>;

    /// Check if a permission is allowed
    fn has_permission(&self, permission: Permission) -> bool;

    /// Get used storage
    fn used_storage(&self) -> u64;
}

/// Plugin sandbox implementation
#[derive(Debug)]
pub struct PluginSandbox {
    config: SandboxConfig,
    plugin_id: String,
    used_storage: Arc<RwLock<u64>>,
}

impl PluginSandbox {
    /// Create a new plugin sandbox
    pub fn new(plugin_id: &str, config: SandboxConfig) -> Result<Self, SandboxError> {
        let _plugin_root = config.root_path.join(plugin_id);

        Ok(Self {
            config,
            plugin_id: plugin_id.to_string(),
            used_storage: Arc::new(RwLock::new(0)),
        })
    }

    /// Initialize the sandbox
    pub async fn initialize(&self) -> Result<(), SandboxError> {
        self.config.create_root().await?;
        let plugin_dir = &self.config.root_path.join(&self.plugin_id);

        if !plugin_dir.exists() {
            fs::create_dir_all(plugin_dir).await.map_err(|e| {
                SandboxError::IoError(format!("Failed to create plugin directory: {}", e))
            })?;
        }

        Ok(())
    }

    /// Check if a path is within the sandbox
    fn is_within_sandbox(&self, path: &Path) -> bool {
        // Canonicalize both paths to handle .. and symlinks
        match (path.canonicalize(), self.config.root_path.canonicalize()) {
            (Ok(actual), Ok(root)) => actual.starts_with(&root) || actual == root,
            _ => false,
        }
    }

    /// Validate a path for security
    fn validate_path(&self, path: &Path) -> Result<PathBuf, SandboxError> {
        // Check for empty path
        if path.as_os_str().is_empty() {
            return Err(SandboxError::AccessDenied(
                "Empty path not allowed".to_string(),
            ));
        }

        // Check for path traversal attempts
        let path_str = path.to_string_lossy();
        if path_str.contains("..") {
            return Err(SandboxError::PathTraversal(path_str.to_string()));
        }

        // Check for absolute paths (should be relative to sandbox)
        if path.is_absolute() {
            return Err(SandboxError::AccessDenied(format!(
                "Absolute paths not allowed: {}",
                path_str
            )));
        }

        // Check for null bytes
        if path_str.contains('\0') {
            return Err(SandboxError::InvalidFilename(
                "Null bytes not allowed".to_string(),
            ));
        }

        // Canonicalize the path within the sandbox
        let sandbox_root = &self.config.root_path;
        let full_path = if path == Path::new(".") {
            sandbox_root.to_path_buf()
        } else {
            sandbox_root.join(path)
        };

        // Ensure the resolved path is within the sandbox
        if !self.is_within_sandbox(&full_path) {
            return Err(SandboxError::AccessDenied(format!(
                "Path outside sandbox: {}",
                path_str
            )));
        }

        Ok(full_path)
    }

    /// Check file extension
    fn check_extension(&self, path: &Path) -> Result<(), SandboxError> {
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let ext_lower = ext.to_lowercase();

            // Check blocked extensions first
            if self.config.blocked_extensions.contains(&ext_lower) {
                return Err(SandboxError::AccessDenied(format!(
                    "File extension '{}' is blocked",
                    ext_lower
                )));
            }

            // Check allowed extensions (if any are specified)
            if !self.config.allowed_extensions.is_empty()
                && !self.config.allowed_extensions.contains(&ext_lower)
            {
                return Err(SandboxError::AccessDenied(format!(
                    "File extension '{}' not allowed",
                    ext_lower
                )));
            }
        }

        Ok(())
    }

    /// Check if path is hidden
    fn is_hidden(&self, path: &Path) -> bool {
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

        for pattern in &self.config.hidden_patterns {
            if pattern.starts_with('*') {
                if file_name.ends_with(&pattern[1..]) {
                    return true;
                }
            } else if file_name.starts_with(pattern) {
                return true;
            }
        }

        false
    }

    /// Update used storage counter
    fn update_storage(&self, delta: i64) {
        let mut used = self.used_storage.write();
        if delta < 0 && *used < (-delta) as u64 {
            *used = 0;
        } else {
            let new_value = (*used as i64 + delta) as u64;
            *used = new_value.min(self.config.max_storage_bytes);
        }
    }

    /// Get file metadata synchronously
    fn get_file_metadata(&self, path: &Path) -> Result<std::fs::Metadata, SandboxError> {
        std::fs::metadata(path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                SandboxError::NotFound(path.to_string_lossy().to_string())
            } else {
                SandboxError::IoError(e.to_string())
            }
        })
    }
}

#[async_trait]
impl SandboxFilesystem for PluginSandbox {
    fn is_allowed(&self, path: &Path) -> bool {
        self.validate_path(path).is_ok()
    }

    fn canonicalize(&self, path: &Path) -> Result<PathBuf, SandboxError> {
        self.validate_path(path)
    }

    async fn read_file(&self, path: &Path) -> Result<Vec<u8>, SandboxError> {
        // Check permission
        if !self.has_permission(Permission::Read) {
            return Err(SandboxError::OperationNotPermitted("read".to_string()));
        }

        let full_path = self.validate_path(path)?;

        // Check extension
        self.check_extension(&full_path)?;

        // Check if hidden
        if self.is_hidden(&full_path) {
            return Err(SandboxError::AccessDenied(format!(
                "Hidden file access denied: {}",
                path.display()
            )));
        }

        // Open and read file
        let mut file = File::open(&full_path).await.map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                SandboxError::NotFound(path.to_string_lossy().to_string())
            } else {
                SandboxError::IoError(e.to_string())
            }
        })?;

        let metadata = file
            .metadata()
            .await
            .map_err(|e| SandboxError::IoError(e.to_string()))?;

        // Check file size
        if self.config.max_file_size > 0 && metadata.len() > self.config.max_file_size {
            return Err(SandboxError::FileTooLarge {
                max_bytes: self.config.max_file_size,
            });
        }

        let mut contents = Vec::new();
        file.read_to_end(&mut contents)
            .await
            .map_err(|e| SandboxError::IoError(e.to_string()))?;

        Ok(contents)
    }

    async fn write_file(&self, path: &Path, contents: &[u8]) -> Result<(), SandboxError> {
        // Check permissions
        if self.config.read_only {
            return Err(SandboxError::OperationNotPermitted("write".to_string()));
        }
        if !self.has_permission(Permission::Write) && !self.has_permission(Permission::Create) {
            return Err(SandboxError::OperationNotPermitted("write".to_string()));
        }

        let full_path = self.validate_path(path)?;

        // Check extension
        self.check_extension(&full_path)?;

        // Check file size
        if self.config.max_file_size > 0 && contents.len() as u64 > self.config.max_file_size {
            return Err(SandboxError::FileTooLarge {
                max_bytes: self.config.max_file_size,
            });
        }

        // Check storage limit
        let storage_after = *self.used_storage.read() + contents.len() as u64;
        if self.config.max_storage_bytes > 0 && storage_after > self.config.max_storage_bytes {
            return Err(SandboxError::IoError("Storage quota exceeded".to_string()));
        }

        // Create parent directories if needed
        if let Some(parent) = full_path.parent() {
            if !parent.exists() {
                fs::create_dir_all(parent)
                    .await
                    .map_err(|e| SandboxError::IoError(e.to_string()))?;
            }
        }

        // Write file
        let mut file = File::create(&full_path)
            .await
            .map_err(|e| SandboxError::IoError(e.to_string()))?;
        file.write_all(contents)
            .await
            .map_err(|e| SandboxError::IoError(e.to_string()))?;

        self.update_storage(contents.len() as i64);

        Ok(())
    }

    async fn append_file(&self, path: &Path, contents: &[u8]) -> Result<(), SandboxError> {
        if self.config.read_only {
            return Err(SandboxError::OperationNotPermitted("append".to_string()));
        }
        if !self.has_permission(Permission::Write) && !self.has_permission(Permission::Create) {
            return Err(SandboxError::OperationNotPermitted("append".to_string()));
        }

        let full_path = self.validate_path(path)?;

        // Check extension
        self.check_extension(&full_path)?;

        // Check storage
        let storage_after = *self.used_storage.read() + contents.len() as u64;
        if self.config.max_storage_bytes > 0 && storage_after > self.config.max_storage_bytes {
            return Err(SandboxError::IoError("Storage quota exceeded".to_string()));
        }

        // Open in append mode
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&full_path)
            .await
            .map_err(|e| SandboxError::IoError(e.to_string()))?;

        file.write_all(contents)
            .await
            .map_err(|e| SandboxError::IoError(e.to_string()))?;

        self.update_storage(contents.len() as i64);

        Ok(())
    }

    async fn delete_file(&self, path: &Path) -> Result<(), SandboxError> {
        if self.config.read_only {
            return Err(SandboxError::OperationNotPermitted("delete".to_string()));
        }
        if !self.has_permission(Permission::Delete) {
            return Err(SandboxError::OperationNotPermitted("delete".to_string()));
        }

        let full_path = self.validate_path(path)?;

        // Check if it's a directory
        if full_path.is_dir() {
            return Err(SandboxError::NotADirectory(
                path.to_string_lossy().to_string(),
            ));
        }

        // Get file size before deletion
        let file_size = if full_path.exists() {
            std::fs::metadata(&full_path)
                .ok()
                .map(|m| m.len())
                .unwrap_or(0)
        } else {
            0
        };

        tokio::fs::remove_file(&full_path)
            .await
            .map_err(|e| SandboxError::IoError(e.to_string()))?;

        self.update_storage(-(file_size as i64));

        Ok(())
    }

    async fn list_dir(&self, path: &Path) -> Result<Vec<FileEntry>, SandboxError> {
        if !self.has_permission(Permission::ListDir) {
            return Err(SandboxError::OperationNotPermitted("list_dir".to_string()));
        }

        let full_path = self.validate_path(path)?;

        if !full_path.is_dir() {
            return Err(SandboxError::NotADirectory(
                path.to_string_lossy().to_string(),
            ));
        }

        let mut entries = Vec::new();
        let mut dir = fs::read_dir(&full_path)
            .await
            .map_err(|e| SandboxError::IoError(e.to_string()))?;

        while let Some(entry) = dir
            .next_entry()
            .await
            .map_err(|e| SandboxError::IoError(e.to_string()))?
        {
            let entry_path = entry.path();
            let metadata = entry
                .metadata()
                .await
                .map_err(|e| SandboxError::IoError(e.to_string()))?;

            // Skip hidden files
            if self.is_hidden(&entry_path) {
                continue;
            }

            // Check symlink
            let is_symlink = metadata.file_type().is_symlink();
            let symlink_target = if is_symlink {
                // Use std::fs::read_link since we're in async context but this is sync
                std::fs::read_link(&entry_path)
                    .ok()
                    .map(|p| p.to_string_lossy().to_string())
            } else {
                None
            };

            let modified = match metadata.modified() {
                Ok(t) => chrono::DateTime::from(std::time::SystemTime::from(t)),
                Err(_) => chrono::Utc::now(),
            };

            let entry = FileEntry {
                path: entry.file_name().to_string_lossy().to_string(),
                is_directory: metadata.is_dir(),
                size: metadata.len(),
                modified,
                is_symlink,
                symlink_target,
            };

            entries.push(entry);
        }

        Ok(entries)
    }

    async fn exists(&self, path: &Path) -> Result<bool, SandboxError> {
        let full_path = self.validate_path(path)?;
        Ok(full_path.exists())
    }

    async fn is_directory(&self, path: &Path) -> Result<bool, SandboxError> {
        let full_path = self.validate_path(path)?;
        Ok(full_path.is_dir())
    }

    async fn create_dir(&self, path: &Path) -> Result<(), SandboxError> {
        if self.config.read_only {
            return Err(SandboxError::OperationNotPermitted(
                "create_dir".to_string(),
            ));
        }
        if !self.has_permission(Permission::MakeDir) {
            return Err(SandboxError::OperationNotPermitted(
                "create_dir".to_string(),
            ));
        }

        let full_path = self.validate_path(path)?;

        fs::create_dir_all(&full_path)
            .await
            .map_err(|e| SandboxError::IoError(e.to_string()))?;

        Ok(())
    }

    async fn remove_dir(&self, path: &Path, recursive: bool) -> Result<(), SandboxError> {
        if self.config.read_only {
            return Err(SandboxError::OperationNotPermitted(
                "remove_dir".to_string(),
            ));
        }
        if !self.has_permission(Permission::RemoveDir) {
            return Err(SandboxError::OperationNotPermitted(
                "remove_dir".to_string(),
            ));
        }

        let full_path = self.validate_path(path)?;

        if recursive {
            fs::remove_dir_all(&full_path)
                .await
                .map_err(|e| SandboxError::IoError(e.to_string()))?;
        } else {
            fs::remove_dir(&full_path)
                .await
                .map_err(|e| SandboxError::IoError(e.to_string()))?;
        }

        Ok(())
    }

    async fn metadata(&self, path: &Path) -> Result<FileEntry, SandboxError> {
        if !self.has_permission(Permission::ReadMetadata) {
            return Err(SandboxError::OperationNotPermitted("metadata".to_string()));
        }

        let full_path = self.validate_path(path)?;

        let metadata = self.get_file_metadata(&full_path)?;

        let symlink_target = if metadata.file_type().is_symlink() {
            // Use std::fs::read_link since we're working with std::fs::Metadata
            std::fs::read_link(&full_path)
                .ok()
                .map(|p| p.to_string_lossy().to_string())
        } else {
            None
        };

        let modified = match metadata.modified() {
            Ok(t) => chrono::DateTime::from(std::time::SystemTime::from(t)),
            Err(_) => chrono::Utc::now(),
        };

        Ok(FileEntry {
            path: path.to_string_lossy().to_string(),
            is_directory: metadata.is_dir(),
            size: metadata.len(),
            modified,
            is_symlink: metadata.file_type().is_symlink(),
            symlink_target,
        })
    }

    async fn copy_file(&self, src: &Path, dst: &Path) -> Result<(), SandboxError> {
        if self.config.read_only {
            return Err(SandboxError::OperationNotPermitted("copy".to_string()));
        }
        if !self.has_permission(Permission::Read) || !self.has_permission(Permission::Create) {
            return Err(SandboxError::OperationNotPermitted("copy".to_string()));
        }

        let src_full = self.validate_path(src)?;
        let dst_full = self.validate_path(dst)?;

        // Check extensions
        self.check_extension(&src_full)?;
        self.check_extension(&dst_full)?;

        tokio::fs::copy(&src_full, &dst_full)
            .await
            .map_err(|e| SandboxError::IoError(e.to_string()))?;

        Ok(())
    }

    async fn move_file(&self, src: &Path, dst: &Path) -> Result<(), SandboxError> {
        if self.config.read_only {
            return Err(SandboxError::OperationNotPermitted("move".to_string()));
        }
        if !self.has_permission(Permission::Delete) || !self.has_permission(Permission::Create) {
            return Err(SandboxError::OperationNotPermitted("move".to_string()));
        }

        let src_full = self.validate_path(src)?;
        let dst_full = self.validate_path(dst)?;

        // Check extensions
        self.check_extension(&src_full)?;
        self.check_extension(&dst_full)?;

        tokio::fs::rename(&src_full, &dst_full)
            .await
            .map_err(|e| SandboxError::IoError(e.to_string()))?;

        Ok(())
    }

    fn has_permission(&self, permission: Permission) -> bool {
        self.config.permissions.contains(&permission)
    }

    fn used_storage(&self) -> u64 {
        *self.used_storage.read()
    }
}

/// Sandbox manager for multiple plugin sandboxes
#[derive(Clone)]
pub struct SandboxManager {
    sandboxes: Arc<RwLock<HashMap<String, Arc<dyn SandboxFilesystem>>>>,
    default_config: SandboxConfig,
}

impl SandboxManager {
    /// Create a new sandbox manager
    pub fn new(default_config: SandboxConfig) -> Self {
        Self {
            sandboxes: Arc::new(RwLock::new(HashMap::new())),
            default_config,
        }
    }

    /// Get or create a sandbox for a plugin
    pub async fn get_or_create(
        &self,
        plugin_id: &str,
    ) -> Result<Arc<dyn SandboxFilesystem>, SandboxError> {
        let mut sandboxes = self.sandboxes.write();

        if let Some(existing) = sandboxes.get(plugin_id) {
            return Ok(existing.clone());
        }

        let config = self.default_config.clone();
        let concrete_sandbox = PluginSandbox::new(plugin_id, config)?;
        concrete_sandbox.initialize().await?;
        let sandbox: Arc<dyn SandboxFilesystem> = Arc::new(concrete_sandbox);

        sandboxes.insert(plugin_id.to_string(), sandbox.clone());

        Ok(sandbox)
    }

    /// Remove a sandbox
    pub async fn remove(&self, plugin_id: &str) -> bool {
        let mut sandboxes = self.sandboxes.write();
        if let Some(_sandbox) = sandboxes.remove(plugin_id) {
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn create_test_config(temp_dir: &TempDir) -> SandboxConfig {
        SandboxConfig::new(temp_dir.path().to_path_buf())
            .add_permission(Permission::Read)
            .add_permission(Permission::Write)
            .add_permission(Permission::Create)
            .add_permission(Permission::Delete)
            .add_permission(Permission::ListDir)
            .add_permission(Permission::MakeDir)
            .add_permission(Permission::RemoveDir)
            .add_permission(Permission::ReadMetadata)
    }

    #[tokio::test]
    async fn test_sandbox_file_operations() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let sandbox = PluginSandbox::new("test-plugin", config).unwrap();

        sandbox.initialize().await.unwrap();

        // Test write
        sandbox
            .write_file(Path::new("test.txt"), b"hello world")
            .await
            .unwrap();

        // Test read
        let contents = sandbox.read_file(Path::new("test.txt")).await.unwrap();
        assert_eq!(contents, b"hello world");

        // Test list
        let entries = sandbox.list_dir(Path::new(".")).await.unwrap();
        assert!(entries.iter().any(|e| e.path == "test.txt"));

        // Test delete
        sandbox.delete_file(Path::new("test.txt")).await.unwrap();
        assert!(!sandbox.exists(Path::new("test.txt")).await.unwrap());
    }

    #[tokio::test]
    async fn test_sandbox_path_traversal_prevention() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let sandbox = PluginSandbox::new("test-plugin", config).unwrap();

        sandbox.initialize().await.unwrap();

        // Try path traversal
        assert!(matches!(
            sandbox.read_file(Path::new("../etc/passwd")).await,
            Err(SandboxError::AccessDenied(_))
        ));
    }

    #[tokio::test]
    async fn test_sandbox_file_size_limit() {
        let temp_dir = TempDir::new().unwrap();
        let mut config = create_test_config(&temp_dir);
        config.max_file_size = 10; // 10 bytes max

        let sandbox = PluginSandbox::new("test-plugin", config).unwrap();
        sandbox.initialize().await.unwrap();

        // Write should fail for large file
        assert!(matches!(
            sandbox
                .write_file(Path::new("large.txt"), b"hello world!")
                .await,
            Err(SandboxError::FileTooLarge { .. })
        ));
    }

    #[tokio::test]
    async fn test_sandbox_directory_operations() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let sandbox = PluginSandbox::new("test-plugin", config).unwrap();

        sandbox.initialize().await.unwrap();

        // Create directory
        sandbox.create_dir(Path::new("mydir")).await.unwrap();
        assert!(sandbox.is_directory(Path::new("mydir")).await.unwrap());

        // Write file in directory
        sandbox
            .write_file(Path::new("mydir/file.txt"), b"nested")
            .await
            .unwrap();

        // Remove directory (non-recursive should fail)
        assert!(sandbox.remove_dir(Path::new("mydir"), false).await.is_err());

        // Remove directory (recursive should succeed)
        sandbox.remove_dir(Path::new("mydir"), true).await.unwrap();
        assert!(!sandbox.exists(Path::new("mydir")).await.unwrap());
    }

    #[test]
    fn test_sandbox_extension_filtering() {
        let temp_dir = TempDir::new().unwrap();
        let config = create_test_config(&temp_dir);
        let sandbox = PluginSandbox::new("test-plugin", config).unwrap();

        // Blocked extension should fail
        assert!(matches!(
            sandbox.check_extension(Path::new("evil.exe")),
            Err(SandboxError::AccessDenied(_))
        ));
    }
}
