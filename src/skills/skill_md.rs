//! SKILL.md manifest parser for OpenClaw-style skill manifests.
//!
//! Supports parsing SKILL.md files with YAML frontmatter and markdown content.

use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

/// Errors that can occur during SKILL.md parsing
#[derive(Debug, Error)]
pub enum SkillMdError {
    #[error("File not found: {0}")]
    FileNotFound(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Invalid YAML frontmatter: {0}")]
    InvalidYaml(#[from] serde_yaml::Error),

    #[error("Missing required field: {0}")]
    MissingField(String),

    #[error("Invalid frontmatter format")]
    InvalidFrontmatter,
}

/// SKILL.md manifest structure
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SkillMdManifest {
    /// Skill name (from frontmatter)
    pub name: String,

    /// Human-readable description
    pub description: String,

    /// Tools provided by this skill
    #[serde(default)]
    pub tools: Vec<String>,

    /// Author information
    #[serde(default)]
    pub author: Option<String>,

    /// Version (semantic versioning)
    #[serde(default)]
    pub version: Option<String>,

    /// Tags for discovery
    #[serde(default)]
    pub tags: Vec<String>,

    /// The markdown content after frontmatter
    #[serde(skip)]
    pub content: String,
}

/// Parse a SKILL.md file from a path
pub async fn parse_skill_md_file(path: &Path) -> Result<SkillMdManifest, SkillMdError> {
    let content = tokio::fs::read_to_string(path).await?;
    parse_skill_md(&content)
}

/// Parse SKILL.md content
///
/// The format is:
/// ```markdown
/// ---
/// name: skill-name
/// description: A description
/// tools: [tool1, tool2]
/// ---
///
/// # Content
/// ```
pub fn parse_skill_md(content: &str) -> Result<SkillMdManifest, SkillMdError> {
    // Check if content starts with frontmatter delimiter
    let trimmed = content.trim_start();
    if !trimmed.starts_with("---") {
        return Err(SkillMdError::InvalidFrontmatter);
    }

    // Find the end of frontmatter
    let after_open = &trimmed[3..]; // Skip first "---"
    let Some(end_idx) = after_open.find("\n---") else {
        return Err(SkillMdError::InvalidFrontmatter);
    };

    // Extract frontmatter and content
    let frontmatter = &after_open[..end_idx].trim();
    let content_start = end_idx + 4; // Skip "\n---"
    let markdown_content = after_open[content_start..].trim_start().to_string();

    // Parse YAML frontmatter
    let mut manifest: SkillMdManifest = serde_yaml::from_str(frontmatter)?;
    manifest.content = markdown_content;

    // Validate required fields
    if manifest.name.is_empty() {
        return Err(SkillMdError::MissingField("name".to_string()));
    }
    if manifest.description.is_empty() {
        return Err(SkillMdError::MissingField("description".to_string()));
    }

    Ok(manifest)
}

/// Generate a SKILL.md from a manifest
pub fn generate_skill_md(manifest: &SkillMdManifest) -> String {
    let mut output = String::new();

    // Frontmatter
    output.push_str("---\n");
    output.push_str(&format!("name: {}\n", manifest.name));
    output.push_str(&format!("description: {}\n", manifest.description));

    if !manifest.tools.is_empty() {
        output.push_str("tools:\n");
        for tool in &manifest.tools {
            output.push_str(&format!("  - {}\n", tool));
        }
    }

    if let Some(author) = &manifest.author {
        output.push_str(&format!("author: {}\n", author));
    }

    if let Some(version) = &manifest.version {
        output.push_str(&format!("version: {}\n", version));
    }

    if !manifest.tags.is_empty() {
        output.push_str("tags:\n");
        for tag in &manifest.tags {
            output.push_str(&format!("  - {}\n", tag));
        }
    }

    output.push_str("---\n\n");

    // Content
    output.push_str(&manifest.content);

    output
}

/// Check if a file is a SKILL.md
pub fn is_skill_md_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case("SKILL.md"))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_parse_skill_md_basic() {
        let content = r#"---
name: weather
description: Get weather forecasts and alerts
tools: [weather.get_forecast, weather.get_alerts]
author: Tinyrobot Team
version: 1.0.0
tags: [weather, forecast, utilities]
---

# Weather Skill

Provides weather information for any location.

## Example Usage

User: "What's the weather in Tokyo?"
Agent: Uses `weather.get_forecast` tool
"#;

        let manifest = parse_skill_md(content).unwrap();

        assert_eq!(manifest.name, "weather");
        assert_eq!(manifest.description, "Get weather forecasts and alerts");
        assert_eq!(
            manifest.tools,
            vec!["weather.get_forecast", "weather.get_alerts"]
        );
        assert_eq!(manifest.author, Some("Tinyrobot Team".to_string()));
        assert_eq!(manifest.version, Some("1.0.0".to_string()));
        assert_eq!(manifest.tags, vec!["weather", "forecast", "utilities"]);
        assert!(manifest.content.contains("# Weather Skill"));
        assert!(manifest.content.contains("## Example Usage"));
    }

    #[test]
    fn test_parse_skill_md_minimal() {
        let content = r#"---
name: simple
description: A simple skill
---

# Simple Skill

This is a simple skill.
"#;

        let manifest = parse_skill_md(content).unwrap();

        assert_eq!(manifest.name, "simple");
        assert_eq!(manifest.description, "A simple skill");
        assert!(manifest.tools.is_empty());
        assert!(manifest.author.is_none());
        assert!(manifest.version.is_none());
        assert!(manifest.tags.is_empty());
    }

    #[test]
    fn test_parse_skill_md_no_frontmatter() {
        let content = r#"# No Frontmatter

This is just markdown.
"#;

        let result = parse_skill_md(content);
        assert!(matches!(result, Err(SkillMdError::InvalidFrontmatter)));
    }

    #[test]
    fn test_parse_skill_md_missing_name() {
        let content = r#"---
description: Missing name field
---

# Content
"#;

        let result = parse_skill_md(content);
        assert!(matches!(result, Err(SkillMdError::MissingField(_))));
    }

    #[test]
    fn test_generate_skill_md() {
        let manifest = SkillMdManifest {
            name: "github".to_string(),
            description: "GitHub integration".to_string(),
            tools: vec![
                "github.search".to_string(),
                "github.create_issue".to_string(),
            ],
            author: Some("Tinyrobot Team".to_string()),
            version: Some("1.0.0".to_string()),
            tags: vec!["github".to_string(), "integration".to_string()],
            content: "# GitHub Skill\n\nUse this skill to interact with GitHub.".to_string(),
        };

        let output = generate_skill_md(&manifest);

        assert!(output.starts_with("---\n"));
        assert!(output.contains("name: github"));
        assert!(output.contains("description: GitHub integration"));
        assert!(output.contains("tools:"));
        assert!(output.contains("github.search"));
        assert!(output.contains("author: Tinyrobot Team"));
        assert!(output.contains("version: 1.0.0"));
        assert!(output.contains("tags:"));
        assert!(output.contains("# GitHub Skill"));
    }

    #[tokio::test]
    async fn test_parse_skill_md_file() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("SKILL.md");

        let content = r#"---
name: test-skill
description: A test skill
tools: [test.tool1]
version: 0.1.0
---

# Test Skill

This is a test.
"#;

        tokio::fs::write(&path, content).await.unwrap();

        let manifest = parse_skill_md_file(&path).await.unwrap();

        assert_eq!(manifest.name, "test-skill");
        assert_eq!(manifest.version, Some("0.1.0".to_string()));
    }

    #[test]
    fn test_is_skill_md_file() {
        assert!(is_skill_md_file(Path::new("/path/to/SKILL.md")));
        assert!(is_skill_md_file(Path::new("SKILL.md")));
        assert!(!is_skill_md_file(Path::new("/path/to/skill.yaml")));
        assert!(!is_skill_md_file(Path::new("/path/to/README.md")));
    }
}
