//! OS-level sandboxing for tool subprocess execution.
//!
//! Provides resource limits and platform-specific process sandboxing.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// Sandbox configuration for tool subprocess execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessSandboxConfig {
    /// Master switch -- when `false`, sandboxing is skipped entirely.
    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Maximum CPU time in seconds per tool invocation.
    #[serde(default = "default_max_cpu_seconds")]
    pub max_cpu_seconds: u64,

    /// Maximum virtual memory in megabytes per tool invocation.
    #[serde(default = "default_max_memory_mb")]
    pub max_memory_mb: u64,

    /// Maximum number of open file descriptors per tool invocation.
    #[serde(default = "default_max_fds")]
    pub max_fds: u64,

    /// Filesystem paths the sandboxed process is allowed to access.
    #[serde(default = "default_allowed_paths")]
    pub allowed_paths: Vec<String>,

    /// Whether the sandboxed process may access the network.
    #[serde(default)]
    pub network_access: bool,
}

fn default_true() -> bool {
    true
}
fn default_max_cpu_seconds() -> u64 {
    30
}
fn default_max_memory_mb() -> u64 {
    512
}
fn default_max_fds() -> u64 {
    256
}
fn default_allowed_paths() -> Vec<String> {
    vec![
        "/tmp".to_string(),
        "/usr/bin".to_string(),
        "/usr/local/bin".to_string(),
        "/bin".to_string(),
    ]
}

impl Default for ProcessSandboxConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_cpu_seconds: default_max_cpu_seconds(),
            max_memory_mb: default_max_memory_mb(),
            max_fds: default_max_fds(),
            allowed_paths: default_allowed_paths(),
            network_access: false,
        }
    }
}

impl ProcessSandboxConfig {
    /// Parse a `ProcessSandboxConfig` from a JSON config value.
    pub fn from_config(value: Option<&Value>) -> Self {
        match value {
            Some(v) => serde_json::from_value(v.clone()).unwrap_or_default(),
            None => Self::default(),
        }
    }

    /// Maximum memory in bytes (derived from `max_memory_mb`).
    pub fn max_memory_bytes(&self) -> u64 {
        self.max_memory_mb.saturating_mul(1024 * 1024)
    }

    /// Return the allowed paths as `PathBuf` values.
    pub fn allowed_path_bufs(&self) -> Vec<PathBuf> {
        self.allowed_paths.iter().map(PathBuf::from).collect()
    }
}

/// Errors that can occur when applying sandbox constraints.
#[derive(Debug, thiserror::Error)]
pub enum SandboxError {
    #[error("failed to set resource limit {resource}: {detail}")]
    ResourceLimit { resource: String, detail: String },

    #[error("platform sandbox error: {0}")]
    Platform(String),

    #[error("sandbox not supported on this platform")]
    Unsupported,
}

/// Apply resource limits (RLIMIT_CPU, RLIMIT_AS, RLIMIT_NOFILE) to the current process.
#[cfg(unix)]
pub fn apply_resource_limits(config: &ProcessSandboxConfig) -> Result<(), SandboxError> {
    set_rlimit(libc::RLIMIT_CPU, config.max_cpu_seconds)?;

    // RLIMIT_AS may not be supported on all platforms
    if let Err(e) = set_rlimit(libc::RLIMIT_AS, config.max_memory_bytes()) {
        tracing::debug!("RLIMIT_AS not supported: {}", e);
    }

    set_rlimit(libc::RLIMIT_NOFILE, config.max_fds)?;
    Ok(())
}

#[cfg(unix)]
fn set_rlimit(resource: libc::c_int, limit: u64) -> Result<(), SandboxError> {
    let mut current = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    let ret = unsafe { libc::getrlimit(resource, &mut current) };
    if ret != 0 {
        let errno = std::io::Error::last_os_error();
        return Err(SandboxError::ResourceLimit {
            resource: rlimit_name(resource).to_string(),
            detail: format!("getrlimit failed: {}", errno),
        });
    }

    let requested = limit as libc::rlim_t;
    let hard = current.rlim_max;

    let rlim = libc::rlimit {
        rlim_cur: if hard == libc::RLIM_INFINITY || requested < hard {
            requested
        } else {
            hard
        },
        rlim_max: hard,
    };

    let ret = unsafe { libc::setrlimit(resource, &rlim) };
    if ret != 0 {
        let errno = std::io::Error::last_os_error();
        return Err(SandboxError::ResourceLimit {
            resource: rlimit_name(resource).to_string(),
            detail: errno.to_string(),
        });
    }
    Ok(())
}

#[cfg(unix)]
fn rlimit_name(resource: libc::c_int) -> &'static str {
    match resource {
        libc::RLIMIT_CPU => "RLIMIT_CPU",
        libc::RLIMIT_AS => "RLIMIT_AS",
        libc::RLIMIT_NOFILE => "RLIMIT_NOFILE",
        _ => "RLIMIT_UNKNOWN",
    }
}

#[cfg(not(unix))]
pub fn apply_resource_limits(_config: &ProcessSandboxConfig) -> Result<(), SandboxError> {
    tracing::warn!("resource limits are not supported on this platform");
    Ok(())
}

/// Apply all available sandbox constraints for the current platform.
pub fn apply_sandbox(config: &ProcessSandboxConfig) -> Result<(), SandboxError> {
    if !config.enabled {
        return Ok(());
    }

    tracing::debug!(
        max_cpu = config.max_cpu_seconds,
        max_memory = config.max_memory_mb,
        max_fds = config.max_fds,
        "applying process sandbox"
    );

    apply_resource_limits(config)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_default_config() {
        let config = ProcessSandboxConfig::default();
        assert!(config.enabled);
        assert_eq!(config.max_cpu_seconds, 30);
        assert_eq!(config.max_memory_mb, 512);
        assert_eq!(config.max_fds, 256);
    }

    #[test]
    fn test_from_config_partial() {
        let val = json!({
            "enabled": false,
            "max_cpu_seconds": 60
        });
        let config = ProcessSandboxConfig::from_config(Some(&val));
        assert!(!config.enabled);
        assert_eq!(config.max_cpu_seconds, 60);
        assert_eq!(config.max_memory_mb, 512); // default
    }

    #[test]
    fn test_max_memory_bytes() {
        let config = ProcessSandboxConfig {
            max_memory_mb: 512,
            ..Default::default()
        };
        assert_eq!(config.max_memory_bytes(), 512 * 1024 * 1024);
    }
}
