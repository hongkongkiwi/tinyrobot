//! Skill manifest parsing and validation.
//!
//! Supports multiple skill formats:
//! - Tinyrobot native skills (skill.yaml)
//! - Claude Code skills (CLAUDE.md + skill.json)
//! - GitHub Actions (action.yml)
//! - OpenClaw skills (SKILL.md)

use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

use super::skill_md::{SkillMdError, SkillMdManifest};

pub mod claude_code;
pub mod github_action;
pub mod tinyrobot_skill;

pub use claude_code::*;
pub use github_action::*;
pub use tinyrobot_skill::*;

/// Errors that can occur during manifest parsing
#[derive(Debug, Error)]
pub enum ManifestError {
    #[error("File not found: {0}")]
    FileNotFound(String),

    #[error("Invalid YAML: {0}")]
    InvalidYaml(#[from] serde_yaml::Error),

    #[error("Invalid JSON: {0}")]
    InvalidJson(#[from] serde_json::Error),

    #[error("Unknown skill format")]
    UnknownFormat,

    #[error("Missing required field: {0}")]
    MissingField(String),

    #[error("Invalid version format: {0}")]
    InvalidVersion(String),

    #[error("Unsupported skill version: {0}")]
    UnsupportedVersion(String),
}

/// The type of skill source
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SkillSourceType {
    #[default]
    TinyrobotSkill,
    ClaudeCodeSkill,
    GitHubAction,
    SkillMd,
}

/// Unified skill manifest that can represent any skill type
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedSkillManifest {
    /// Unique identifier for the skill
    pub name: String,

    /// Human-readable description
    #[serde(default)]
    pub description: String,

    /// Semantic version
    #[serde(default)]
    pub version: String,

    /// Author information
    #[serde(default)]
    pub author: String,

    /// License identifier (SPDX format)
    #[serde(default)]
    pub license: String,

    /// Homepage URL
    #[serde(default)]
    pub homepage: String,

    /// Tags for discovery
    #[serde(default)]
    pub tags: Vec<String>,

    /// Source type detection
    #[serde(skip)]
    pub source_type: SkillSourceType,

    /// Tinyrobot-specific extension
    #[serde(default)]
    pub tinyrobot_ext: Option<TinyrobotExtension>,

    /// Claude Code compatibility
    #[serde(default)]
    pub claude_code: Option<ClaudeCodeCompat>,

    /// GitHub Actions compatibility
    #[serde(default)]
    pub github_action: Option<GitHubActionsCompat>,

    /// Skill.md manifest (OpenClaw format)
    #[serde(default)]
    pub skill_md: Option<SkillMdManifest>,

    /// Skill dependencies
    #[serde(default)]
    pub dependencies: Vec<SkillDependency>,
}

impl Default for UnifiedSkillManifest {
    fn default() -> Self {
        Self {
            name: String::new(),
            description: String::new(),
            version: String::new(),
            author: String::new(),
            license: String::new(),
            homepage: String::new(),
            tags: Vec::new(),
            source_type: SkillSourceType::TinyrobotSkill,
            tinyrobot_ext: None,
            claude_code: None,
            github_action: None,
            skill_md: None,
            dependencies: Vec::new(),
        }
    }
}

/// Extension for Tinyrobot-specific features
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TinyrobotExtension {
    /// Path to agent configuration
    #[serde(default)]
    pub agent: String,

    /// Tool configuration globs
    #[serde(default)]
    pub tools: Vec<String>,

    /// Channel configuration globs
    #[serde(default)]
    pub channels: Vec<String>,

    /// Prompt file globs
    #[serde(default)]
    pub prompts: Vec<String>,
}

/// Dependency on another skill
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SkillDependency {
    /// Skill name or ID
    pub skill: String,

    /// Version constraint (e.g., ">=1.0.0", "~1.5.0")
    #[serde(default)]
    pub version: String,
}

/// Skill metadata (minimal info for listing)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SkillMetadata {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub source_type: String,
    #[serde(default)]
    pub installed_at: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

/// Detect skill type from directory contents
pub async fn detect_skill_type(path: &Path) -> Result<SkillSourceType, ManifestError> {
    // Check for SKILL.md (OpenClaw format) - highest priority
    if path.join("SKILL.md").exists() {
        return Ok(SkillSourceType::SkillMd);
    }

    // Check for Tinyrobot skill
    if path.join("skill.yaml").exists() {
        return Ok(SkillSourceType::TinyrobotSkill);
    }

    // Check for GitHub Action
    if path.join("action.yml").exists() || path.join("action.yaml").exists() {
        return Ok(SkillSourceType::GitHubAction);
    }

    // Check for Claude Code skill
    if path.join("CLAUDE.md").exists() {
        return Ok(SkillSourceType::ClaudeCodeSkill);
    }

    // Check for skill.json (Claude Code alternative)
    if path.join("skill.json").exists() {
        return Ok(SkillSourceType::ClaudeCodeSkill);
    }

    Err(ManifestError::UnknownFormat)
}

/// Parse a skill manifest from a path
pub async fn parse_manifest(path: &Path) -> Result<UnifiedSkillManifest, ManifestError> {
    let source_type = detect_skill_type(path).await?;

    let manifest = match source_type {
        SkillSourceType::TinyrobotSkill => parse_tinyrobot_skill(path).await?,
        SkillSourceType::ClaudeCodeSkill => parse_claude_code_skill(path).await?,
        SkillSourceType::GitHubAction => parse_github_action(path).await?,
        SkillSourceType::SkillMd => parse_skill_md_manifest(path).await?,
    };

    Ok(manifest)
}

/// Parse a SKILL.md manifest
async fn parse_skill_md_manifest(path: &Path) -> Result<UnifiedSkillManifest, ManifestError> {
    let skill_md = crate::skills::skill_md::parse_skill_md_file(path)
        .await
        .map_err(|e| match e {
            SkillMdError::Io(err) => ManifestError::FileNotFound(err.to_string()),
            SkillMdError::InvalidYaml(err) => ManifestError::InvalidYaml(err),
            SkillMdError::MissingField(field) => ManifestError::MissingField(field),
            _ => ManifestError::UnknownFormat,
        })?;

    Ok(UnifiedSkillManifest {
        name: skill_md.name.clone(),
        description: skill_md.description.clone(),
        version: skill_md
            .version
            .clone()
            .unwrap_or_else(|| "1.0.0".to_string()),
        author: skill_md.author.clone().unwrap_or_default(),
        license: String::new(),
        homepage: String::new(),
        tags: skill_md.tags.clone(),
        source_type: SkillSourceType::SkillMd,
        tinyrobot_ext: Some(TinyrobotExtension {
            agent: String::new(),
            tools: skill_md.tools.clone(),
            channels: vec![],
            prompts: vec![],
        }),
        claude_code: None,
        github_action: None,
        skill_md: Some(skill_md),
        dependencies: vec![],
    })
}

/// Validate a skill manifest
pub fn validate_manifest(manifest: &UnifiedSkillManifest) -> Result<(), ManifestError> {
    if manifest.name.is_empty() {
        return Err(ManifestError::MissingField("name".to_string()));
    }

    // Validate name format (lowercase, hyphens only)
    if !manifest
        .name
        .chars()
        .all(|c| c.is_lowercase() || c == '-' || c == '_')
    {
        return Err(ManifestError::InvalidVersion(
            "name must contain only lowercase letters, hyphens, and underscores".to_string(),
        ));
    }

    // Validate version format if present
    if !manifest.version.is_empty() {
        validate_version(&manifest.version)?;
    }

    // At least one component must be specified
    let has_components = manifest.tinyrobot_ext.is_some()
        || manifest.claude_code.is_some()
        || manifest.github_action.is_some()
        || manifest.skill_md.is_some();

    if !has_components {
        return Err(ManifestError::MissingField(
            "No skill components specified".to_string(),
        ));
    }

    Ok(())
}

/// Validate semantic version
fn validate_version(version: &str) -> Result<(), ManifestError> {
    // Simple semantic version check
    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() < 2 {
        return Err(ManifestError::InvalidVersion(
            "version must be at least major.minor".to_string(),
        ));
    }

    // Check major version is numeric
    if parts[0].parse::<u64>().is_err() {
        return Err(ManifestError::InvalidVersion(
            "major version must be numeric".to_string(),
        ));
    }

    Ok(())
}

/// Get the manifest filename for a skill type
pub fn manifest_filename(source_type: &SkillSourceType) -> &'static str {
    match source_type {
        SkillSourceType::TinyrobotSkill => "skill.yaml",
        SkillSourceType::ClaudeCodeSkill => "CLAUDE.md",
        SkillSourceType::GitHubAction => "action.yml",
        SkillSourceType::SkillMd => "SKILL.md",
    }
}

/// Convert SkillMdManifest to UnifiedSkillManifest
pub fn skill_md_to_unified(skill_md: &SkillMdManifest) -> UnifiedSkillManifest {
    UnifiedSkillManifest {
        name: skill_md.name.clone(),
        description: skill_md.description.clone(),
        version: skill_md
            .version
            .clone()
            .unwrap_or_else(|| "1.0.0".to_string()),
        author: skill_md.author.clone().unwrap_or_default(),
        license: String::new(),
        homepage: String::new(),
        tags: skill_md.tags.clone(),
        source_type: SkillSourceType::SkillMd,
        tinyrobot_ext: Some(TinyrobotExtension {
            agent: String::new(),
            tools: skill_md.tools.clone(),
            channels: vec![],
            prompts: vec![],
        }),
        claude_code: None,
        github_action: None,
        skill_md: Some(skill_md.clone()),
        dependencies: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_detect_tinyrobot_skill() {
        let dir = TempDir::new().unwrap();
        let path = dir.path();

        fs::write(
            path.join("skill.yaml"),
            "name: test-skill\ndescription: A test skill",
        )
        .unwrap();

        let result = detect_skill_type(path).await;
        assert_eq!(result.unwrap(), SkillSourceType::TinyrobotSkill);
    }

    #[tokio::test]
    async fn test_detect_github_action() {
        let dir = TempDir::new().unwrap();
        let path = dir.path();

        fs::write(path.join("action.yml"), "name: test-action").unwrap();

        let result = detect_skill_type(path).await;
        assert_eq!(result.unwrap(), SkillSourceType::GitHubAction);
    }

    #[tokio::test]
    async fn test_detect_claude_code_skill() {
        let dir = TempDir::new().unwrap();
        let path = dir.path();

        fs::write(path.join("CLAUDE.md"), "# Test Skill").unwrap();

        let result = detect_skill_type(path).await;
        assert_eq!(result.unwrap(), SkillSourceType::ClaudeCodeSkill);
    }

    #[test]
    fn test_validate_version() {
        assert!(validate_version("1.0.0").is_ok());
        assert!(validate_version("0.1.0").is_ok());
        assert!(validate_version("2.0.0-beta.1").is_ok());

        assert!(validate_version("invalid").is_err());
        assert!(validate_version("v1.0.0").is_err());
    }

    #[test]
    fn test_validate_manifest_name() {
        let mut manifest = UnifiedSkillManifest::default();
        manifest.name = "valid-name".to_string();
        assert!(validate_manifest(&manifest).is_ok());

        manifest.name = "Invalid Name".to_string();
        assert!(validate_manifest(&manifest).is_err());
    }
}
