//! Skill discovery system.
//!
//! Discovers skills from multiple sources:
//! - Builtin skills (bundled with tinyrobot)
//! - Workspace skills (in the workspace directory)
//! - ClawHub (remote skill registry)

use super::skill_md::{parse_skill_md_file, SkillMdError, SkillMdManifest};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Errors that can occur during skill discovery
#[derive(Debug, Error)]
pub enum DiscoveryError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Skill MD parse error: {0}")]
    SkillMd(#[from] SkillMdError),

    #[error("Invalid skill source: {0}")]
    InvalidSource(String),
}

/// Source of a discovered skill
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SkillSource {
    /// Built-in skill bundled with tinyrobot
    Builtin,
    /// Skill in the workspace directory
    Workspace,
    /// Skill from ClawHub registry
    ClawHub,
}

impl std::fmt::Display for SkillSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SkillSource::Builtin => write!(f, "builtin"),
            SkillSource::Workspace => write!(f, "workspace"),
            SkillSource::ClawHub => write!(f, "clawhub"),
        }
    }
}

/// A discovered skill (not yet installed)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SkillDiscovery {
    /// Unique identifier for this skill
    pub id: String,

    /// Human-readable name
    pub name: String,

    /// Description
    pub description: String,

    /// Source of the skill
    pub source: SkillSource,

    /// Path to the skill directory or file
    pub path: PathBuf,

    /// Parsed SKILL.md manifest (if present)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manifest: Option<SkillMdManifest>,

    /// Whether the skill is installed
    #[serde(default)]
    pub installed: bool,

    /// Installation ID (if installed)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_id: Option<String>,
}

/// Discover skills in a workspace directory
///
/// Looks for SKILL.md files in the workspace and its subdirectories.
/// Also checks for skills/ subdirectory which is the conventional location.
pub async fn discover_workspace_skills(workspace_path: &Path) -> Vec<SkillDiscovery> {
    let mut discoveries = Vec::new();

    // Check for skills/ subdirectory
    let skills_dir = workspace_path.join("skills");
    if skills_dir.exists() && skills_dir.is_dir() {
        if let Ok(entries) = tokio::fs::read_dir(&skills_dir).await {
            let mut entries = entries;
            while let Ok(Some(entry)) = entries.next_entry().await {
                let path = entry.path();
                if path.is_dir() {
                    if let Some(discovery) =
                        discover_skill_in_dir(&path, SkillSource::Workspace).await
                    {
                        discoveries.push(discovery);
                    }
                }
            }
        }
    }

    // Check for SKILL.md files in the workspace root
    let skill_md_path = workspace_path.join("SKILL.md");
    if skill_md_path.exists() {
        if let Ok(manifest) = parse_skill_md_file(&skill_md_path).await {
            discoveries.push(SkillDiscovery {
                id: format!("workspace/{}", manifest.name),
                name: manifest.name.clone(),
                description: manifest.description.clone(),
                source: SkillSource::Workspace,
                path: skill_md_path
                    .parent()
                    .unwrap_or(workspace_path)
                    .to_path_buf(),
                manifest: Some(manifest),
                installed: false,
                install_id: None,
            });
        }
    }

    discoveries
}

/// Discover builtin skills
///
/// Builtin skills are bundled with tinyrobot and located in the
/// installation's skills directory.
pub async fn discover_builtin_skills() -> Vec<SkillDiscovery> {
    let mut discoveries = Vec::new();

    // Get the builtin skills directory
    let builtin_dir = resolve_builtin_skills_dir();

    if builtin_dir.exists() && builtin_dir.is_dir() {
        if let Ok(entries) = tokio::fs::read_dir(&builtin_dir).await {
            let mut entries = entries;
            while let Ok(Some(entry)) = entries.next_entry().await {
                let path = entry.path();
                if path.is_dir() {
                    if let Some(discovery) =
                        discover_skill_in_dir(&path, SkillSource::Builtin).await
                    {
                        discoveries.push(discovery);
                    }
                }
            }
        }
    }

    discoveries
}

/// Discover a skill in a directory
///
/// Checks for SKILL.md, skill.yaml, or CLAUDE.md to identify a skill directory.
async fn discover_skill_in_dir(path: &Path, source: SkillSource) -> Option<SkillDiscovery> {
    // Try SKILL.md first (new OpenClaw format)
    let skill_md_path = path.join("SKILL.md");
    if skill_md_path.exists() {
        match parse_skill_md_file(&skill_md_path).await {
            Ok(manifest) => {
                return Some(SkillDiscovery {
                    id: format!("{}/{}", source, manifest.name),
                    name: manifest.name.clone(),
                    description: manifest.description.clone(),
                    source: source.clone(),
                    path: path.to_path_buf(),
                    manifest: Some(manifest),
                    installed: false,
                    install_id: None,
                });
            }
            Err(e) => {
                tracing::warn!(
                    "Failed to parse SKILL.md at {}: {}",
                    skill_md_path.display(),
                    e
                );
            }
        }
    }

    // Try skill.yaml (tinyrobot native format)
    let skill_yaml_path = path.join("skill.yaml");
    if skill_yaml_path.exists() {
        // Parse skill.yaml to get basic info
        match tokio::fs::read_to_string(&skill_yaml_path).await {
            Ok(content) => {
                if let Ok(yaml) = serde_yaml::from_str::<serde_yaml::Value>(&content) {
                    let name = yaml
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown")
                        .to_string();
                    let description = yaml
                        .get("description")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();

                    return Some(SkillDiscovery {
                        id: format!("{}/{}", source, name),
                        name,
                        description,
                        source: source.clone(),
                        path: path.to_path_buf(),
                        manifest: None,
                        installed: false,
                        install_id: None,
                    });
                }
            }
            Err(e) => {
                tracing::warn!(
                    "Failed to read skill.yaml at {}: {}",
                    skill_yaml_path.display(),
                    e
                );
            }
        }
    }

    // Try CLAUDE.md (Claude Code format)
    let claude_md_path = path.join("CLAUDE.md");
    if claude_md_path.exists() {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();

        return Some(SkillDiscovery {
            id: format!("claude-code/{}", name),
            name: name.clone(),
            description: format!("Claude Code skill: {}", name),
            source: SkillSource::Workspace,
            path: path.to_path_buf(),
            manifest: None,
            installed: false,
            install_id: None,
        });
    }

    None
}

/// Resolve the builtin skills directory
fn resolve_builtin_skills_dir() -> PathBuf {
    // First check environment variable
    if let Ok(dir) = std::env::var("TINYROBOT_BUILTIN_SKILLS_DIR") {
        return PathBuf::from(dir);
    }

    // Check relative to executable
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let builtin = exe_dir.join("skills");
            if builtin.exists() {
                return builtin;
            }
        }
    }

    // Default to a relative path for development
    PathBuf::from("skills")
}

/// Find a skill by ID in a list of discoveries
pub fn find_skill_by_id<'a>(
    discoveries: &'a [SkillDiscovery],
    id: &str,
) -> Option<&'a SkillDiscovery> {
    discoveries.iter().find(|d| d.id == id)
}

/// Filter skills by source
pub fn filter_by_source(
    discoveries: &[SkillDiscovery],
    source: SkillSource,
) -> Vec<SkillDiscovery> {
    discoveries
        .iter()
        .filter(|d| d.source == source)
        .cloned()
        .collect()
}

/// Search skills by name or description
pub fn search_skills(discoveries: &[SkillDiscovery], query: &str) -> Vec<SkillDiscovery> {
    let query = query.to_lowercase();
    discoveries
        .iter()
        .filter(|d| {
            d.name.to_lowercase().contains(&query)
                || d.description.to_lowercase().contains(&query)
                || d.id.to_lowercase().contains(&query)
        })
        .cloned()
        .collect()
}

use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_discover_skill_in_dir_skill_md() {
        let dir = TempDir::new().unwrap();
        let skill_dir = dir.path().join("test-skill");
        tokio::fs::create_dir(&skill_dir).await.unwrap();

        let content = r#"---
name: test-skill
description: A test skill
tools: [test.tool]
version: 1.0.0
---

# Test Skill
"#;
        tokio::fs::write(skill_dir.join("SKILL.md"), content)
            .await
            .unwrap();

        let discovery = discover_skill_in_dir(&skill_dir, SkillSource::Workspace)
            .await
            .unwrap();

        assert_eq!(discovery.name, "test-skill");
        assert_eq!(discovery.description, "A test skill");
        assert_eq!(discovery.source, SkillSource::Workspace);
        assert!(discovery.manifest.is_some());
    }

    #[tokio::test]
    async fn test_discover_skill_in_dir_skill_yaml() {
        let dir = TempDir::new().unwrap();
        let skill_dir = dir.path().join("yaml-skill");
        tokio::fs::create_dir(&skill_dir).await.unwrap();

        let yaml = r#"
name: yaml-skill
description: A YAML skill
version: 1.0.0
"#;
        tokio::fs::write(skill_dir.join("skill.yaml"), yaml)
            .await
            .unwrap();

        let discovery = discover_skill_in_dir(&skill_dir, SkillSource::Builtin)
            .await
            .unwrap();

        assert_eq!(discovery.name, "yaml-skill");
        assert_eq!(discovery.source, SkillSource::Builtin);
        assert!(discovery.manifest.is_none());
    }

    #[tokio::test]
    async fn test_discover_workspace_skills() {
        let dir = TempDir::new().unwrap();
        let skills_dir = dir.path().join("skills");
        tokio::fs::create_dir(&skills_dir).await.unwrap();

        let skill1_dir = skills_dir.join("skill1");
        tokio::fs::create_dir(&skill1_dir).await.unwrap();

        let content = r#"---
name: skill1
description: First skill
---

# Skill 1
"#;
        tokio::fs::write(skill1_dir.join("SKILL.md"), content)
            .await
            .unwrap();

        let discoveries = discover_workspace_skills(dir.path()).await;

        assert_eq!(discoveries.len(), 1);
        assert_eq!(discoveries[0].name, "skill1");
    }

    #[test]
    fn test_find_skill_by_id() {
        let discoveries = vec![
            SkillDiscovery {
                id: "workspace/skill1".to_string(),
                name: "skill1".to_string(),
                description: "First".to_string(),
                source: SkillSource::Workspace,
                path: PathBuf::from("/ws/skill1"),
                manifest: None,
                installed: false,
                install_id: None,
            },
            SkillDiscovery {
                id: "builtin/skill2".to_string(),
                name: "skill2".to_string(),
                description: "Second".to_string(),
                source: SkillSource::Builtin,
                path: PathBuf::from("/builtin/skill2"),
                manifest: None,
                installed: false,
                install_id: None,
            },
        ];

        let found = find_skill_by_id(&discoveries, "builtin/skill2");
        assert!(found.is_some());
        assert_eq!(found.unwrap().name, "skill2");

        let not_found = find_skill_by_id(&discoveries, "workspace/unknown");
        assert!(not_found.is_none());
    }

    #[test]
    fn test_filter_by_source() {
        let discoveries = vec![
            SkillDiscovery {
                id: "workspace/ws1".to_string(),
                name: "ws1".to_string(),
                description: "Workspace 1".to_string(),
                source: SkillSource::Workspace,
                path: PathBuf::from("/ws/ws1"),
                manifest: None,
                installed: false,
                install_id: None,
            },
            SkillDiscovery {
                id: "builtin/b1".to_string(),
                name: "b1".to_string(),
                description: "Builtin 1".to_string(),
                source: SkillSource::Builtin,
                path: PathBuf::from("/builtin/b1"),
                manifest: None,
                installed: false,
                install_id: None,
            },
            SkillDiscovery {
                id: "workspace/ws2".to_string(),
                name: "ws2".to_string(),
                description: "Workspace 2".to_string(),
                source: SkillSource::Workspace,
                path: PathBuf::from("/ws/ws2"),
                manifest: None,
                installed: false,
                install_id: None,
            },
        ];

        let workspace_skills = filter_by_source(&discoveries, SkillSource::Workspace);
        assert_eq!(workspace_skills.len(), 2);

        let builtin_skills = filter_by_source(&discoveries, SkillSource::Builtin);
        assert_eq!(builtin_skills.len(), 1);
    }

    #[test]
    fn test_search_skills() {
        let discoveries = vec![
            SkillDiscovery {
                id: "workspace/weather".to_string(),
                name: "weather".to_string(),
                description: "Get weather forecasts".to_string(),
                source: SkillSource::Workspace,
                path: PathBuf::from("/ws/weather"),
                manifest: None,
                installed: false,
                install_id: None,
            },
            SkillDiscovery {
                id: "builtin/calendar".to_string(),
                name: "calendar".to_string(),
                description: "Manage your calendar".to_string(),
                source: SkillSource::Builtin,
                path: PathBuf::from("/builtin/calendar"),
                manifest: None,
                installed: false,
                install_id: None,
            },
        ];

        let results = search_skills(&discoveries, "weather");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "weather");

        let results = search_skills(&discoveries, "calendar");
        assert_eq!(results.len(), 1);

        let results = search_skills(&discoveries, "skill");
        assert_eq!(results.len(), 0);
    }
}
