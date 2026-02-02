//! Tinyrobot skill manifest parsing.

use super::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Tinyrobot skill configuration
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TinyrobotSkillConfig {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub compatibility: Option<Compatibility>,
    #[serde(default)]
    pub tinyrobot: TinyrobotExtension,
    #[serde(default)]
    pub dependencies: Vec<SkillDependency>,
}

/// Compatibility requirements
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Compatibility {
    #[serde(default)]
    pub tinyrobot: String,
}

/// Parse a Tinyrobot skill manifest
pub async fn parse_tinyrobot_skill(path: &Path) -> Result<UnifiedSkillManifest, ManifestError> {
    let manifest_path = path.join("skill.yaml");

    if !manifest_path.exists() {
        return Err(ManifestError::FileNotFound(
            manifest_path.to_string_lossy().to_string(),
        ));
    }

    let content = tokio::fs::read_to_string(&manifest_path)
        .await
        .map_err(|e| ManifestError::FileNotFound(e.to_string()))?;

    let config: TinyrobotSkillConfig = serde_yaml::from_str(&content)?;

    Ok(UnifiedSkillManifest {
        name: config.name,
        description: config.description,
        version: config.version,
        author: config.author,
        license: config.license,
        homepage: config.homepage,
        tags: config.tags,
        source_type: SkillSourceType::TinyrobotSkill,
        tinyrobot_ext: Some(config.tinyrobot),
        claude_code: None,
        github_action: None,
        skill_md: None,
        dependencies: config.dependencies,
    })
}

/// Generate a skill.yaml from a manifest
pub fn generate_skill_yaml(manifest: &UnifiedSkillManifest) -> String {
    let config = TinyrobotSkillConfig {
        name: manifest.name.clone(),
        description: manifest.description.clone(),
        version: manifest.version.clone(),
        author: manifest.author.clone(),
        license: manifest.license.clone(),
        homepage: manifest.homepage.clone(),
        tags: manifest.tags.clone(),
        compatibility: None,
        tinyrobot: manifest.tinyrobot_ext.clone().unwrap_or_default(),
        dependencies: manifest.dependencies.clone(),
    };

    serde_yaml::to_string(&config).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_parse_tinyrobot_skill() {
        let dir = TempDir::new().unwrap();
        let path = dir.path();

        let yaml = r#"
name: my-test-skill
description: A test skill for testing
version: 1.0.0
author: Test Author <test@example.com>
license: MIT

tinyrobot:
  agent: agent.yaml
  tools:
    - tools/*.yaml
  prompts:
    - prompts/*.yaml

tags:
  - test
  - example
"#;

        tokio::fs::write(path.join("skill.yaml"), yaml)
            .await
            .unwrap();

        let manifest = parse_tinyrobot_skill(path).await.unwrap();

        assert_eq!(manifest.name, "my-test-skill");
        assert_eq!(manifest.version, "1.0.0");
        assert_eq!(manifest.source_type, SkillSourceType::TinyrobotSkill);
        assert!(manifest.tinyrobot_ext.is_some());
    }
}
