//! UI components for skill management
//!
//! Provides basic UI components for displaying and managing skills.
//! Full Leptos integration is planned for future releases.

use serde::{Deserialize, Serialize};

/// Skill card for UI display
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillCard {
    /// Skill ID
    pub id: String,
    /// Display name
    pub name: String,
    /// Description
    pub description: String,
    /// Version
    pub version: String,
    /// Whether the skill is installed
    pub installed: bool,
    /// Whether the skill is enabled
    pub enabled: bool,
    /// Source (GitHub, local, etc.)
    pub source: String,
    /// Icon URL or emoji
    pub icon: Option<String>,
    /// Tags/categories
    pub tags: Vec<String>,
}

/// Skill list component
#[derive(Debug, Clone, Default)]
pub struct SkillList {
    skills: Vec<SkillCard>,
}

impl SkillList {
    /// Create a new empty skill list
    pub fn new() -> Self {
        Self { skills: Vec::new() }
    }

    /// Add a skill to the list
    pub fn add(&mut self, skill: SkillCard) {
        self.skills.push(skill);
    }

    /// Get all skills
    pub fn skills(&self) -> &[SkillCard] {
        &self.skills
    }

    /// Filter skills by tag
    pub fn filter_by_tag(&self, tag: &str) -> Vec<&SkillCard> {
        self.skills
            .iter()
            .filter(|s| s.tags.contains(&tag.to_string()))
            .collect()
    }

    /// Filter skills by source
    pub fn filter_by_source(&self, source: &str) -> Vec<&SkillCard> {
        self.skills.iter().filter(|s| s.source == source).collect()
    }

    /// Get installed skills
    pub fn installed(&self) -> Vec<&SkillCard> {
        self.skills.iter().filter(|s| s.installed).collect()
    }

    /// Get enabled skills
    pub fn enabled(&self) -> Vec<&SkillCard> {
        self.skills.iter().filter(|s| s.enabled).collect()
    }
}

/// Skill detail view
#[derive(Debug, Clone)]
pub struct SkillDetail {
    /// The skill card
    pub card: SkillCard,
    /// Full README content
    pub readme: Option<String>,
    /// Available actions
    pub actions: Vec<SkillAction>,
}

/// Available skill actions
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillAction {
    Install,
    Update,
    Remove,
    Enable,
    Disable,
    Configure,
}

impl SkillAction {
    /// Get the action label
    pub fn label(&self) -> &'static str {
        match self {
            SkillAction::Install => "Install",
            SkillAction::Update => "Update",
            SkillAction::Remove => "Remove",
            SkillAction::Enable => "Enable",
            SkillAction::Disable => "Disable",
            SkillAction::Configure => "Configure",
        }
    }

    /// Get the action icon (emoji)
    pub fn icon(&self) -> &'static str {
        match self {
            SkillAction::Install => "⬇️",
            SkillAction::Update => "🔄",
            SkillAction::Remove => "🗑️",
            SkillAction::Enable => "✅",
            SkillAction::Disable => "⏸️",
            SkillAction::Configure => "⚙️",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_skill(id: &str, name: &str, installed: bool) -> SkillCard {
        SkillCard {
            id: id.to_string(),
            name: name.to_string(),
            description: format!("Test skill: {}", name),
            version: "1.0.0".to_string(),
            installed,
            enabled: installed,
            source: "github".to_string(),
            icon: Some("🤖".to_string()),
            tags: vec!["test".to_string()],
        }
    }

    #[test]
    fn test_skill_list() {
        let mut list = SkillList::new();
        list.add(create_test_skill("skill1", "Skill 1", true));
        list.add(create_test_skill("skill2", "Skill 2", false));

        assert_eq!(list.skills().len(), 2);
        assert_eq!(list.installed().len(), 1);
        assert_eq!(list.enabled().len(), 1);
    }

    #[test]
    fn test_skill_filter_by_tag() {
        let mut list = SkillList::new();
        let mut skill1 = create_test_skill("skill1", "Skill 1", true);
        skill1.tags = vec!["test".to_string(), "ai".to_string()];
        list.add(skill1);
        list.add(create_test_skill("skill2", "Skill 2", false));

        let ai_skills = list.filter_by_tag("ai");
        assert_eq!(ai_skills.len(), 1);
        assert_eq!(ai_skills[0].id, "skill1");
    }

    #[test]
    fn test_skill_action_labels() {
        assert_eq!(SkillAction::Install.label(), "Install");
        assert_eq!(SkillAction::Update.label(), "Update");
        assert_eq!(SkillAction::Remove.icon(), "🗑️");
    }
}
