use std::path::PathBuf;

/// Default sandbox workspace root directory
pub const DEFAULT_SANDBOX_WORKSPACE_ROOT: &str = "~/.carapace/sandboxes";

/// Default Docker image for sandbox containers
pub const DEFAULT_SANDBOX_IMAGE: &str = "carapace-sandbox:bookworm-slim";

/// Default Docker image for sandbox browser containers
pub const DEFAULT_SANDBOX_BROWSER_IMAGE: &str = "carapace-sandbox-browser:bookworm-slim";

/// Common utilities image
pub const DEFAULT_SANDBOX_COMMON_IMAGE: &str = "carapace-sandbox-common:bookworm-slim";

/// Container name prefix for sandbox containers
pub const DEFAULT_SANDBOX_CONTAINER_PREFIX: &str = "carapace-sbx-";

/// Container name prefix for sandbox browser containers
pub const DEFAULT_SANDBOX_BROWSER_PREFIX: &str = "carapace-sbx-browser-";

/// Default working directory inside sandbox containers
pub const DEFAULT_SANDBOX_WORKDIR: &str = "/workspace";

/// Default idle hours before sandbox pruning
pub const DEFAULT_SANDBOX_IDLE_HOURS: u64 = 24;

/// Default maximum age in days before sandbox pruning
pub const DEFAULT_SANDBOX_MAX_AGE_DAYS: u64 = 7;

/// Default CDP port for sandbox browser
pub const DEFAULT_SANDBOX_BROWSER_CDP_PORT: u16 = 9222;

/// Default VNC port for sandbox browser
pub const DEFAULT_SANDBOX_BROWSER_VNC_PORT: u16 = 5900;

/// Default noVNC port for sandbox browser
pub const DEFAULT_SANDBOX_BROWSER_NOVNC_PORT: u16 = 6080;

/// Browser auto-start timeout in milliseconds
pub const DEFAULT_SANDBOX_BROWSER_AUTOSTART_TIMEOUT_MS: u64 = 12000;

/// Agent workspace mount path inside sandbox
pub const SANDBOX_AGENT_WORKSPACE_MOUNT: &str = "/agent";

/// State directory for sandbox data
pub const SANDBOX_STATE_DIR: &str = "~/.carapace/sandbox";

/// Registry file for container tracking
pub const SANDBOX_REGISTRY_PATH: &str = "~/.carapace/sandbox/containers.json";

/// Registry file for browser tracking
pub const SANDBOX_BROWSER_REGISTRY_PATH: &str = "~/.carapace/sandbox/browsers.json";

/// Default tools allowed in sandbox mode
pub const DEFAULT_TOOL_ALLOW: &[&str] = &[
    "exec",
    "process",
    "read",
    "write",
    "edit",
    "apply_patch",
    "image",
    "web_fetch",
    "web_search",
];

/// Default tools denied in sandbox mode
pub const DEFAULT_TOOL_DENY: &[&str] = &["browser", "canvas", "nodes", "cron", "gateway"];

/// Hot container window in milliseconds (5 minutes)
pub const HOT_CONTAINER_WINDOW_MS: u64 = 5 * 60 * 1000;

/// AppArmor profile name for carapace sandbox
pub const APPARMOR_SANDBOX_PROFILE_NAME: &str = "docker-carapace-sandbox";

/// Resolve the sandbox state directory path
pub fn resolve_sandbox_state_dir() -> PathBuf {
    shellexpand::tilde(SANDBOX_STATE_DIR).parse().unwrap()
}

/// Resolve the sandbox registry path
pub fn resolve_sandbox_registry_path() -> PathBuf {
    shellexpand::tilde(SANDBOX_REGISTRY_PATH).parse().unwrap()
}

/// Resolve the sandbox browser registry path
pub fn resolve_sandbox_browser_registry_path() -> PathBuf {
    shellexpand::tilde(SANDBOX_BROWSER_REGISTRY_PATH).parse().unwrap()
}

/// Resolve the sandbox workspace root path
pub fn resolve_sandbox_workspace_root() -> PathBuf {
    shellexpand::tilde(DEFAULT_SANDBOX_WORKSPACE_ROOT)
        .parse()
        .unwrap()
}
