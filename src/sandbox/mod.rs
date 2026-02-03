//!
//! Docker Sandbox per Agent Module
//!
//! Provides agent isolation using Docker containers with Apparmor profiles
//! for enhanced security. Sandboxing limits filesystem, process, and network
//! access when agents execute tools.
//!
//! # Features
//!
//! - Agent-specific Docker container management
//! - Apparmor sandbox profile generation
//! - Browser isolation setup
//! - Resource limits (memory, CPU, network)
//! - Container lifecycle management
//!
//! # Configuration
//!
//! Sandboxing is controlled via configuration:
//! - `sandbox.mode`: "off", "non-main", or "all"
//! - `sandbox.scope`: "session", "agent", or "shared"
//! - `sandbox.workspace_access`: "none", "ro", or "rw"
//!
//! # Example
//!
//! ```ignore
//! use sandbox::{SandboxConfig, SandboxDockerConfig};
//!
//! let config = SandboxConfig {
//!     mode: SandboxMode::NonMain,
//!     scope: SandboxScope::Session,
//!     workspace_access: WorkspaceAccess::None,
//!     docker: SandboxDockerConfig::default(),
//!     // ...
//! };
//! ```

#[cfg(feature = "sandbox")]
pub mod constants;

#[cfg(feature = "sandbox")]
pub mod docker;

#[cfg(feature = "sandbox")]
pub mod profile;

#[cfg(feature = "sandbox")]
pub mod registry;

#[cfg(feature = "sandbox")]
pub mod types;

#[cfg(feature = "sandbox")]
pub use constants::{
    DEFAULT_SANDBOX_BROWSER_CDP_PORT, DEFAULT_SANDBOX_BROWSER_IMAGE,
    DEFAULT_SANDBOX_BROWSER_NOVNC_PORT, DEFAULT_SANDBOX_BROWSER_PREFIX,
    DEFAULT_SANDBOX_BROWSER_VNC_PORT, DEFAULT_SANDBOX_CONTAINER_PREFIX, DEFAULT_SANDBOX_IDLE_HOURS,
    DEFAULT_SANDBOX_IMAGE, DEFAULT_SANDBOX_MAX_AGE_DAYS, DEFAULT_SANDBOX_WORKDIR,
    DEFAULT_SANDBOX_WORKSPACE_ROOT, SANDBOX_AGENT_WORKSPACE_MOUNT, SANDBOX_STATE_DIR,
};

#[cfg(feature = "sandbox")]
pub use docker::{build_sandbox_create_args, ensure_sandbox_container, exec_docker};

#[cfg(feature = "sandbox")]
pub use profile::{generate_apparmor_profile, APPARMOR_SANDBOX_PROFILE_NAME};

#[cfg(feature = "sandbox")]
pub use registry::{
    read_browser_registry, read_registry, remove_browser_registry_entry, remove_registry_entry,
    update_browser_registry, update_registry, BrowserRegistryEntry, RegistryEntry,
};

#[cfg(feature = "sandbox")]
pub use types::{
    SandboxBrowserConfig, SandboxBrowserContext, SandboxConfig, SandboxContext,
    SandboxDockerConfig, SandboxMode, SandboxPruneConfig, SandboxScope, SandboxToolPolicy,
    SandboxWorkspaceAccess, SandboxWorkspaceInfo,
};
