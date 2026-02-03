//! Sandbox configuration types

use std::path::PathBuf;

// Import constants from the same module
use crate::sandbox::constants::{
    APPARMOR_SANDBOX_PROFILE_NAME, DEFAULT_SANDBOX_BROWSER_AUTOSTART_TIMEOUT_MS,
    DEFAULT_SANDBOX_BROWSER_CDP_PORT, DEFAULT_SANDBOX_BROWSER_IMAGE,
    DEFAULT_SANDBOX_BROWSER_NOVNC_PORT, DEFAULT_SANDBOX_BROWSER_PREFIX,
    DEFAULT_SANDBOX_BROWSER_VNC_PORT, DEFAULT_SANDBOX_CONTAINER_PREFIX, DEFAULT_SANDBOX_IDLE_HOURS,
    DEFAULT_SANDBOX_IMAGE, DEFAULT_SANDBOX_MAX_AGE_DAYS, DEFAULT_SANDBOX_WORKDIR,
    DEFAULT_SANDBOX_WORKSPACE_ROOT, SANDBOX_AGENT_WORKSPACE_MOUNT, SANDBOX_STATE_DIR,
};

/// Sandbox mode - controls when sandboxing is applied
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SandboxMode {
    /// No sandboxing - tools run on host
    #[default]
    Off,
    /// Sandbox only non-main sessions
    NonMain,
    /// Every session runs in a sandbox
    All,
}

impl SandboxMode {
    /// Check if sandboxing is enabled for this mode
    pub fn is_enabled(&self) -> bool {
        matches!(self, SandboxMode::NonMain | SandboxMode::All)
    }

    /// Check if this session should be sandboxed
    pub fn should_sandbox(&self, session_key: &str, main_key: &str) -> bool {
        match self {
            SandboxMode::Off => false,
            SandboxMode::NonMain => session_key.trim() != main_key.trim(),
            SandboxMode::All => true,
        }
    }
}

impl std::str::FromStr for SandboxMode {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "off" => Ok(SandboxMode::Off),
            "non-main" | "non_main" => Ok(SandboxMode::NonMain),
            "all" => Ok(SandboxMode::All),
            _ => Err("Invalid sandbox mode. Use 'off', 'non-main', or 'all'"),
        }
    }
}

impl std::fmt::Display for SandboxMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SandboxMode::Off => write!(f, "off"),
            SandboxMode::NonMain => write!(f, "non-main"),
            SandboxMode::All => write!(f, "all"),
        }
    }
}

/// Sandbox scope - controls how many containers are created
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SandboxScope {
    /// One container per session
    #[default]
    Session,
    /// One container per agent
    Agent,
    /// One container shared by all sandboxed sessions
    Shared,
}

impl std::str::FromStr for SandboxScope {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "session" => Ok(SandboxScope::Session),
            "agent" => Ok(SandboxScope::Agent),
            "shared" => Ok(SandboxScope::Shared),
            _ => Err("Invalid sandbox scope. Use 'session', 'agent', or 'shared'"),
        }
    }
}

impl std::fmt::Display for SandboxScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SandboxScope::Session => write!(f, "session"),
            SandboxScope::Agent => write!(f, "agent"),
            SandboxScope::Shared => write!(f, "shared"),
        }
    }
}

/// Workspace access level for sandbox
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SandboxWorkspaceAccess {
    /// Tools see a sandbox workspace (default)
    #[default]
    None,
    /// Mount agent workspace read-only at /agent (disables write/edit/apply_patch)
    ReadOnly,
    /// Mount agent workspace read/write at /workspace
    ReadWrite,
}

impl std::str::FromStr for SandboxWorkspaceAccess {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "none" => Ok(SandboxWorkspaceAccess::None),
            "ro" => Ok(SandboxWorkspaceAccess::ReadOnly),
            "rw" => Ok(SandboxWorkspaceAccess::ReadWrite),
            _ => Err("Invalid workspace access. Use 'none', 'ro', or 'rw'"),
        }
    }
}

impl std::fmt::Display for SandboxWorkspaceAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SandboxWorkspaceAccess::None => write!(f, "none"),
            SandboxWorkspaceAccess::ReadOnly => write!(f, "ro"),
            SandboxWorkspaceAccess::ReadWrite => write!(f, "rw"),
        }
    }
}

/// Docker configuration for sandbox containers
#[derive(Debug, Clone, PartialEq)]
pub struct SandboxDockerConfig {
    /// Docker image to use
    pub image: String,
    /// Container name prefix
    pub container_prefix: String,
    /// Working directory inside container
    pub workdir: String,
    /// Make root filesystem read-only
    pub read_only_root: bool,
    /// Tmpfs mounts
    pub tmpfs: Vec<String>,
    /// Network mode (default: "none")
    pub network: String,
    /// User:group to run as (format: "uid:gid")
    pub user: Option<String>,
    /// Capabilities to drop
    pub cap_drop: Vec<String>,
    /// Environment variables
    pub env: Vec<(String, String)>,
    /// One-time setup command (runs after container creation)
    pub setup_command: Option<String>,
    /// Process ID limit
    pub pids_limit: Option<i64>,
    /// Memory limit (e.g., "512m", "1g")
    pub memory: Option<String>,
    /// Memory swap limit
    pub memory_swap: Option<String>,
    /// CPU limit (number of CPUs)
    pub cpus: Option<f64>,
    /// Ulimits
    pub ulimits: Vec<String>,
    /// Seccomp profile path
    pub seccomp_profile: Option<String>,
    /// AppArmor profile name
    pub apparmor_profile: Option<String>,
    /// DNS servers
    pub dns: Vec<String>,
    /// Extra hosts entries
    pub extra_hosts: Vec<String>,
    /// Bind mounts (format: "host:container:mode")
    pub binds: Vec<String>,
}

impl SandboxDockerConfig {
    /// Create a new SandboxDockerConfig with defaults
    pub fn new() -> Self {
        Self {
            image: DEFAULT_SANDBOX_IMAGE.to_string(),
            container_prefix: DEFAULT_SANDBOX_CONTAINER_PREFIX.to_string(),
            workdir: DEFAULT_SANDBOX_WORKDIR.to_string(),
            read_only_root: true,
            tmpfs: vec!["/tmp".to_string(), "/var/tmp".to_string(), "/run".to_string()],
            network: "none".to_string(),
            user: None,
            cap_drop: vec!["ALL".to_string()],
            env: vec![("LANG".to_string(), "C.UTF-8".to_string())],
            setup_command: None,
            pids_limit: Some(128),
            memory: Some("1g".to_string()),
            memory_swap: Some("1g".to_string()),
            cpus: Some(1.0),
            ulimits: vec![],
            seccomp_profile: None,
            apparmor_profile: Some(APPARMOR_SANDBOX_PROFILE_NAME.to_string()),
            dns: vec![],
            extra_hosts: vec![],
            binds: vec![],
        }
    }
}

impl Default for SandboxDockerConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// Browser configuration for sandboxed browser
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxBrowserConfig {
    /// Enable sandboxed browser
    pub enabled: bool,
    /// Docker image for browser container
    pub image: String,
    /// Container name prefix
    pub container_prefix: String,
    /// CDP port
    pub cdp_port: u16,
    /// VNC port
    pub vnc_port: u16,
    /// noVNC port
    pub no_vnc_port: u16,
    /// Run headless
    pub headless: bool,
    /// Enable noVNC web interface
    pub enable_no_vnc: bool,
    /// Allow host browser control
    pub allow_host_control: bool,
    /// Auto-start browser when needed
    pub auto_start: bool,
    /// Auto-start timeout in milliseconds
    pub auto_start_timeout_ms: u64,
}

impl SandboxBrowserConfig {
    /// Create a new SandboxBrowserConfig with defaults
    pub fn new() -> Self {
        Self {
            enabled: false,
            image: DEFAULT_SANDBOX_BROWSER_IMAGE.to_string(),
            container_prefix: DEFAULT_SANDBOX_BROWSER_PREFIX.to_string(),
            cdp_port: DEFAULT_SANDBOX_BROWSER_CDP_PORT,
            vnc_port: DEFAULT_SANDBOX_BROWSER_VNC_PORT,
            no_vnc_port: DEFAULT_SANDBOX_BROWSER_NOVNC_PORT,
            headless: false,
            enable_no_vnc: true,
            allow_host_control: false,
            auto_start: true,
            auto_start_timeout_ms: DEFAULT_SANDBOX_BROWSER_AUTOSTART_TIMEOUT_MS,
        }
    }
}

impl Default for SandboxBrowserConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// Prune configuration for automatic cleanup
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxPruneConfig {
    /// Idle hours before pruning
    pub idle_hours: u64,
    /// Maximum age in days
    pub max_age_days: u64,
}

impl SandboxPruneConfig {
    /// Create a new SandboxPruneConfig with defaults
    pub fn new() -> Self {
        Self {
            idle_hours: DEFAULT_SANDBOX_IDLE_HOURS,
            max_age_days: DEFAULT_SANDBOX_MAX_AGE_DAYS,
        }
    }
}

impl Default for SandboxPruneConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// Tool policy for sandbox
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SandboxToolPolicy {
    /// Tools explicitly allowed
    pub allow: Vec<String>,
    /// Tools explicitly denied
    pub deny: Vec<String>,
}

/// Sandbox container configuration
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxConfig {
    /// Sandbox mode
    pub mode: SandboxMode,
    /// Sandbox scope
    pub scope: SandboxScope,
    /// Workspace access level
    pub workspace_access: SandboxWorkspaceAccess,
    /// Workspace root directory
    pub workspace_root: String,
    /// Docker configuration
    pub docker: SandboxDockerConfig,
    /// Browser configuration
    pub browser: SandboxBrowserConfig,
    /// Tool policy
    pub tools: SandboxToolPolicy,
    /// Prune configuration
    pub prune: SandboxPruneConfig,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            mode: SandboxMode::default(),
            scope: SandboxScope::default(),
            workspace_access: SandboxWorkspaceAccess::default(),
            workspace_root: DEFAULT_SANDBOX_WORKSPACE_ROOT.to_string(),
            docker: SandboxDockerConfig::new(),
            browser: SandboxBrowserConfig::new(),
            tools: SandboxToolPolicy::default(),
            prune: SandboxPruneConfig::new(),
        }
    }
}

/// Sandbox browser context
#[derive(Debug, Clone)]
pub struct SandboxBrowserContext {
    /// Bridge URL for CDP connection
    pub bridge_url: String,
    /// noVNC URL for VNC access
    pub no_vnc_url: Option<String>,
    /// Container name
    pub container_name: String,
}

/// Sandbox execution context
#[derive(Debug, Clone)]
pub struct SandboxContext {
    /// Whether sandbox is enabled
    pub enabled: bool,
    /// Session key
    pub session_key: String,
    /// Workspace directory
    pub workspace_dir: PathBuf,
    /// Agent workspace directory
    pub agent_workspace_dir: PathBuf,
    /// Workspace access level
    pub workspace_access: SandboxWorkspaceAccess,
    /// Container name
    pub container_name: String,
    /// Container working directory
    pub container_workdir: String,
    /// Docker configuration
    pub docker: SandboxDockerConfig,
    /// Tool policy
    pub tools: SandboxToolPolicy,
    /// Browser allow host control
    pub browser_allow_host_control: bool,
    /// Browser context
    pub browser: Option<SandboxBrowserContext>,
}

/// Workspace info for sandbox
#[derive(Debug, Clone)]
pub struct SandboxWorkspaceInfo {
    /// Workspace directory
    pub workspace_dir: PathBuf,
    /// Container working directory
    pub container_workdir: String,
}
