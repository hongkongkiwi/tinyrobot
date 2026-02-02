//! Skill management system.
//!
//! Supports importing and managing skills from:
//! - Tinyrobot native skills (skill.yaml)
//! - Claude Code skills (CLAUDE.md)
//! - GitHub Actions (action.yml)
//! - OpenClaw skills (SKILL.md)

pub mod clawhub;
pub mod discovery;
pub mod import;
pub mod install;
pub mod manifest;
pub mod registry;
pub mod skill_md;

pub use clawhub::*;
pub use discovery::*;
pub use import::*;
pub use install::*;
pub use manifest::*;
pub use registry::*;
pub use skill_md::*;

/// Skill installation result
#[derive(Debug, Clone)]
pub enum InstallResult {
    Installed {
        skill_id: String,
        path: std::path::PathBuf,
        components: Vec<String>,
    },
    Updated {
        skill_id: String,
        path: std::path::PathBuf,
        previous_version: String,
        new_version: String,
        changes: Vec<String>,
    },
    AlreadyInstalled {
        skill_id: String,
        path: std::path::PathBuf,
    },
}

/// Skill removal result
#[derive(Debug, Clone)]
pub enum RemoveResult {
    Removed {
        skill_id: String,
        backup_path: Option<std::path::PathBuf>,
    },
    NotFound {
        skill_id: String,
    },
}

/// Import source
#[derive(Debug, Clone, PartialEq)]
pub enum ImportSource {
    /// From GitHub (gh:owner/repo or https://github.com/owner/repo)
    GitHub { owner: String, repo: String },

    /// From a local directory
    Local { path: std::path::PathBuf },

    /// From a URL
    Url { url: String },

    /// From a marketplace index
    Marketplace { id: String },

    /// From ClawHub
    ClawHub { skill_id: String },

    /// From SKILL.md manifest
    SkillMd { path: std::path::PathBuf },
}

/// Skill ID type alias for clarity
pub type SkillId = String;

/// Errors that can occur during skill operations
#[derive(Debug, thiserror::Error)]
pub enum SkillError {
    #[error("Skill not found: {0}")]
    NotFound(String),

    #[error("Skill already installed: {0}")]
    AlreadyInstalled(String),

    #[error("Install error: {0}")]
    InstallError(String),

    #[error("Registry error: {0}")]
    RegistryError(String),

    #[error("Discovery error: {0}")]
    DiscoveryError(String),

    #[error("Manifest error: {0}")]
    ManifestError(String),

    #[error("Invalid skill ID: {0}")]
    InvalidSkillId(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}
