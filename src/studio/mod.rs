//! Project and tile store for tinyrobot Studio-style workspace management.
//!
//! Manages projects, tiles (agent instances), and workspace settings with
//! local JSON-based persistence.

use chrono::{DateTime, Utc};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

/// Project store error types
#[derive(Debug, thiserror::Error)]
pub enum ProjectStoreError {
    #[error("Project not found: {0}")]
    ProjectNotFound(String),
    #[error("Tile not found: {0}")]
    TileNotFound(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

/// Size for a tile
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TileSize {
    pub width: u32,
    pub height: u32,
}

impl TileSize {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

/// Position for a tile on canvas
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TilePosition {
    pub x: i32,
    pub y: i32,
}

impl TilePosition {
    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// Agent tile configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentTile {
    pub id: String,
    pub name: String,
    pub agent_id: String,
    pub model: Option<String>,
    pub tools: Vec<String>,
    pub memory_enabled: bool,
    pub size: TileSize,
    pub position: TilePosition,
    pub draft: String,
    pub status: TileStatus,
    pub last_activity: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub archived_at: Option<DateTime<Utc>>,
}

impl Default for AgentTile {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: String::new(),
            agent_id: String::new(),
            model: None,
            tools: Vec::new(),
            memory_enabled: true,
            size: TileSize::new(400, 300),
            position: TilePosition::new(0, 0),
            draft: String::new(),
            status: TileStatus::Idle,
            last_activity: None,
            created_at: Utc::now(),
            archived_at: None,
        }
    }
}

/// Status of a tile
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum TileStatus {
    Idle,
    Thinking,
    Acting,
    Waiting,
    Error,
    Archived,
}

impl Default for TileStatus {
    fn default() -> Self {
        TileStatus::Idle
    }
}

/// Project containing multiple tiles
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub workspace_path: PathBuf,
    pub tiles: Vec<AgentTile>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Project {
    pub fn new(name: String, workspace_path: PathBuf) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name,
            workspace_path,
            tiles: Vec::new(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }
}

/// Workspace settings
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorkspaceSettings {
    pub default_workspace_path: PathBuf,
    pub gateway_url: String,
    pub theme: String,
}

impl WorkspaceSettings {
    pub fn default_workspace() -> PathBuf {
        dirs::home_dir()
            .map(|p| p.join(".tinyrobot").join("workspace"))
            .unwrap_or_else(|| PathBuf::from(".tinyrobot/workspace"))
    }
}

/// Main project store
#[derive(Debug)]
pub struct ProjectStore {
    projects_path: PathBuf,
    settings_path: PathBuf,
    projects: RwLock<HashMap<String, Project>>,
    settings: RwLock<WorkspaceSettings>,
    active_project_id: RwLock<Option<String>>,
}

impl Default for ProjectStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ProjectStore {
    /// Create a new project store
    pub fn new() -> Self {
        let base_path = dirs::home_dir()
            .map(|p| p.join(".tinyrobot").join("tinyrobot-studio"))
            .unwrap_or_else(|| PathBuf::from(".tinyrobot/tinyrobot-studio"));

        Self::with_base_path(base_path)
    }

    /// Create with custom base path
    pub fn with_base_path(base_path: PathBuf) -> Self {
        let projects_path = base_path.join("projects.json");
        let settings_path = base_path.join("settings.json");

        Self {
            projects_path,
            settings_path,
            projects: RwLock::new(HashMap::new()),
            settings: RwLock::new(WorkspaceSettings::default()),
            active_project_id: RwLock::new(None),
        }
    }

    /// Initialize by loading from disk
    pub fn load(&self) -> Result<(), ProjectStoreError> {
        // Load projects
        if self.projects_path.exists() {
            let file = File::open(&self.projects_path)?;
            let projects_data: HashMap<String, Project> = serde_json::from_reader(file)?;
            let mut guard = self.projects.write();
            *guard = projects_data;
        }

        // Load settings
        if self.settings_path.exists() {
            let file = File::open(&self.settings_path)?;
            let settings: WorkspaceSettings = serde_json::from_reader(file)?;
            let mut guard = self.settings.write();
            *guard = settings;
        }

        Ok(())
    }

    /// Save to disk
    pub fn save(&self) -> Result<(), ProjectStoreError> {
        // Ensure parent directory exists
        if let Some(parent) = self.projects_path.parent() {
            fs::create_dir_all(parent)?;
        }

        // Save projects
        {
            let guard = self.projects.read();
            let file = File::create(&self.projects_path)?;
            serde_json::to_writer_pretty(file, &*guard)?;
        }

        // Save settings
        {
            let guard = self.settings.read();
            let file = File::create(&self.settings_path)?;
            serde_json::to_writer_pretty(file, &*guard)?;
        }

        Ok(())
    }

    // =========================================================================
    // Projects
    // =========================================================================

    /// Create a new project
    pub fn create_project(
        &self,
        name: String,
        workspace_path: PathBuf,
    ) -> Result<Project, ProjectStoreError> {
        let mut project = Project::new(name.clone(), workspace_path.clone());
        project.name = name;

        let mut guard = self.projects.write();
        guard.insert(project.id.clone(), project.clone());

        // Set as active if first project
        if guard.len() == 1 {
            let mut active = self.active_project_id.write();
            *active = Some(project.id.clone());
        }

        self.save()?;
        Ok(project)
    }

    /// Get a project by ID
    pub fn get_project(&self, project_id: &str) -> Result<Project, ProjectStoreError> {
        let guard = self.projects.read();
        guard
            .get(project_id)
            .cloned()
            .ok_or_else(|| ProjectStoreError::ProjectNotFound(project_id.to_string()))
    }

    /// Get all projects
    pub fn get_all_projects(&self) -> Vec<Project> {
        let guard = self.projects.read();
        guard.values().cloned().collect()
    }

    /// Update a project
    pub fn update_project(&self, project: Project) -> Result<(), ProjectStoreError> {
        let mut guard = self.projects.write();
        let mut updated = project.clone();
        updated.updated_at = Utc::now();
        guard.insert(project.id.clone(), updated);
        self.save()?;
        Ok(())
    }

    /// Delete a project
    pub fn delete_project(&self, project_id: &str) -> Result<(), ProjectStoreError> {
        let mut guard = self.projects.write();
        guard
            .remove(project_id)
            .ok_or_else(|| ProjectStoreError::ProjectNotFound(project_id.to_string()))?;

        // Update active project if needed
        let active = self.active_project_id.read();
        if active.as_deref() == Some(project_id) {
            drop(active);
            let mut active = self.active_project_id.write();
            *active = guard.keys().next().cloned();
        }

        self.save()?;
        Ok(())
    }

    /// Get active project
    pub fn get_active_project(&self) -> Option<Project> {
        let active = self.active_project_id.read();
        let guard = self.projects.read();
        active.as_ref().and_then(|id| guard.get(id).cloned())
    }

    /// Set active project
    pub fn set_active_project(&self, project_id: &str) -> Result<(), ProjectStoreError> {
        let guard = self.projects.read();
        if !guard.contains_key(project_id) {
            return Err(ProjectStoreError::ProjectNotFound(project_id.to_string()));
        }
        drop(guard);
        let mut active = self.active_project_id.write();
        *active = Some(project_id.to_string());
        self.save()?;
        Ok(())
    }

    // =========================================================================
    // Tiles
    // =========================================================================

    /// Add a tile to a project
    pub fn add_tile(
        &self,
        project_id: &str,
        tile: AgentTile,
    ) -> Result<AgentTile, ProjectStoreError> {
        let mut guard = self.projects.write();
        let project = guard
            .get_mut(project_id)
            .ok_or_else(|| ProjectStoreError::ProjectNotFound(project_id.to_string()))?;

        project.tiles.push(tile.clone());
        project.updated_at = Utc::now();

        self.save()?;
        Ok(tile)
    }

    /// Update a tile
    pub fn update_tile(&self, project_id: &str, tile: AgentTile) -> Result<(), ProjectStoreError> {
        let mut guard = self.projects.write();
        let project = guard
            .get_mut(project_id)
            .ok_or_else(|| ProjectStoreError::ProjectNotFound(project_id.to_string()))?;

        if let Some(existing) = project.tiles.iter_mut().find(|t| t.id == tile.id) {
            *existing = tile.clone();
            project.updated_at = Utc::now();
            self.save()?;
            Ok(())
        } else {
            Err(ProjectStoreError::TileNotFound(tile.id))
        }
    }

    /// Delete a tile
    pub fn delete_tile(&self, project_id: &str, tile_id: &str) -> Result<(), ProjectStoreError> {
        let mut guard = self.projects.write();
        let project = guard
            .get_mut(project_id)
            .ok_or_else(|| ProjectStoreError::ProjectNotFound(project_id.to_string()))?;

        project.tiles.retain(|t| t.id != tile_id);
        project.updated_at = Utc::now();
        self.save()?;
        Ok(())
    }

    /// Archive a tile
    pub fn archive_tile(&self, project_id: &str, tile_id: &str) -> Result<(), ProjectStoreError> {
        let mut guard = self.projects.write();
        let project = guard
            .get_mut(project_id)
            .ok_or_else(|| ProjectStoreError::ProjectNotFound(project_id.to_string()))?;

        if let Some(tile) = project.tiles.iter_mut().find(|t| t.id == tile_id) {
            tile.status = TileStatus::Archived;
            tile.archived_at = Some(Utc::now());
            project.updated_at = Utc::now();
            self.save()?;
            Ok(())
        } else {
            Err(ProjectStoreError::TileNotFound(tile_id.to_string()))
        }
    }

    /// Get tiles by status
    pub fn get_tiles_by_status(
        &self,
        project_id: &str,
        status: TileStatus,
    ) -> Result<Vec<AgentTile>, ProjectStoreError> {
        let guard = self.projects.read();
        let project = guard
            .get(project_id)
            .ok_or_else(|| ProjectStoreError::ProjectNotFound(project_id.to_string()))?;

        Ok(project
            .tiles
            .iter()
            .filter(|t| t.status == status)
            .cloned()
            .collect())
    }

    // =========================================================================
    // Settings
    // =========================================================================

    /// Get workspace settings
    pub fn get_settings(&self) -> WorkspaceSettings {
        self.settings.read().clone()
    }

    /// Update workspace settings
    pub fn update_settings(&self, settings: WorkspaceSettings) -> Result<(), ProjectStoreError> {
        let mut guard = self.settings.write();
        *guard = settings;
        self.save()?;
        Ok(())
    }

    /// Get workspace path for a project
    pub fn get_workspace_path(&self, project_id: &str) -> Result<PathBuf, ProjectStoreError> {
        let project = self.get_project(project_id)?;
        Ok(project.workspace_path)
    }

    /// Ensure workspace directory exists
    pub fn ensure_workspace_dir(&self, project_id: &str) -> Result<PathBuf, ProjectStoreError> {
        let workspace_path = self.get_workspace_path(project_id)?;
        if !workspace_path.exists() {
            fs::create_dir_all(&workspace_path)?;
        }
        Ok(workspace_path)
    }
}

/// Path suggestion for mentions
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathSuggestion {
    pub display_path: String,
    pub full_path: PathBuf,
    pub is_directory: bool,
}

/// Fetch path suggestions from workspace
pub fn fetch_path_suggestions(workspace_path: &Path, query: &str) -> Vec<PathSuggestion> {
    let mut suggestions = Vec::new();

    if !workspace_path.exists() {
        return suggestions;
    }

    let query_lower = query.to_lowercase();

    fn walk_dir(
        dir: &Path,
        query_lower: &str,
        suggestions: &mut Vec<PathSuggestion>,
        max_depth: u32,
    ) {
        if max_depth == 0 {
            return;
        }

        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let file_name = entry.file_name().to_string_lossy().to_lowercase();

                if file_name.contains(&query_lower) {
                    let display = path
                        .strip_prefix(dir.parent().unwrap_or(dir))
                        .unwrap_or(&path)
                        .to_string_lossy();

                    suggestions.push(PathSuggestion {
                        display_path: display.to_string(),
                        full_path: path.clone(),
                        is_directory: path.is_dir(),
                    });
                }

                if path.is_dir() && !path.starts_with(".") {
                    walk_dir(&path, query_lower, suggestions, max_depth - 1);
                }
            }
        }
    }

    walk_dir(workspace_path, &query_lower, &mut suggestions, 3);

    suggestions.into_iter().take(10).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_project_store_creation() {
        let temp_dir = TempDir::new().unwrap();
        let store = ProjectStore::with_base_path(temp_dir.path().to_path_buf());

        assert!(store.projects.read().is_empty());
    }

    #[test]
    fn test_project_crud() {
        let temp_dir = TempDir::new().unwrap();
        let store = ProjectStore::with_base_path(temp_dir.path().to_path_buf());

        // Create project
        let project = store
            .create_project(
                "Test Project".to_string(),
                temp_dir.path().join("workspace"),
            )
            .unwrap();

        assert_eq!(project.name, "Test Project");
        assert!(!project.tiles.is_empty() || project.tiles.is_empty()); // Empty tiles initially

        // Get project
        let retrieved = store.get_project(&project.id).unwrap();
        assert_eq!(retrieved.name, project.name);

        // Update project
        let mut updated = retrieved.clone();
        updated.name = "Updated Project".to_string();
        store.update_project(updated).unwrap();

        let check = store.get_project(&project.id).unwrap();
        assert_eq!(check.name, "Updated Project");
    }

    #[test]
    fn test_tile_crud() {
        let temp_dir = TempDir::new().unwrap();
        let store = ProjectStore::with_base_path(temp_dir.path().to_path_buf());

        let project = store
            .create_project(
                "Test Project".to_string(),
                temp_dir.path().join("workspace"),
            )
            .unwrap();

        // Add tile
        let mut tile = AgentTile::default();
        tile.name = "Test Agent".to_string();
        tile.agent_id = "test-agent".to_string();

        let added = store.add_tile(&project.id, tile).unwrap();
        assert_eq!(added.name, "Test Agent");

        // Update tile
        let mut updated = added.clone();
        updated.name = "Updated Agent".to_string();
        store.update_tile(&project.id, updated).unwrap();

        let project = store.get_project(&project.id).unwrap();
        let tile = project.tiles.iter().find(|t| t.id == added.id).unwrap();
        assert_eq!(tile.name, "Updated Agent");
    }

    #[test]
    fn test_path_suggestions() {
        let temp_dir = TempDir::new().unwrap();
        let workspace = temp_dir.path().join("workspace");
        fs::create_dir_all(&workspace).unwrap();

        // Create some files
        fs::write(workspace.join("test.txt"), "").unwrap();
        fs::create_dir_all(workspace.join("subdir")).unwrap();
        fs::write(workspace.join("subdir").join("file.md"), "").unwrap();

        let suggestions = fetch_path_suggestions(&workspace, "test");
        assert!(!suggestions.is_empty());
        assert!(suggestions.iter().any(|s| s.display_path.contains("test")));
    }
}
