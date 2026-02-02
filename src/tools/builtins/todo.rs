//! Todo Tool
//!
//! A simple todo list tool with dependency support.

use crate::tools::{BoxFuture, Tool, ToolError, ToolOutput};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::RwLock;
use uuid::Uuid;

/// Maximum priority value
pub const MAX_PRIORITY: u8 = 5;
/// Minimum priority value
pub const MIN_PRIORITY: u8 = 1;

/// Todo status enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    /// Task is pending and not started
    #[default]
    Pending,
    /// Task is currently being worked on
    InProgress,
    /// Task has been completed
    Completed,
    /// Task was cancelled
    Cancelled,
    /// Task is blocked by dependencies
    Blocked,
}

/// Recurrence frequency
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecurrenceFrequency {
    #[default]
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// Recurrence rule for recurring tasks
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RecurrenceRule {
    pub frequency: RecurrenceFrequency,
    pub interval: u32,
    #[serde(default)]
    pub day_of_month: Option<u32>,
    #[serde(default)]
    pub end_date: Option<DateTime<Utc>>,
    #[serde(default)]
    pub count: Option<u32>,
    #[serde(default)]
    pub current_count: u32,
}

/// A todo entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodoEntry {
    /// Unique identifier (UUID or nanoid)
    pub id: String,
    /// Task content/description
    pub content: String,
    /// Current status
    #[serde(default)]
    pub status: TodoStatus,
    /// Priority (1-5, 5 being highest)
    #[serde(default = "default_priority")]
    pub priority: u8,
    /// Dependencies (IDs of tasks that must complete first)
    #[serde(default)]
    pub dependencies: Vec<String>,
    /// Recurrence rule for recurring tasks
    #[serde(default)]
    pub recurrence: Option<RecurrenceRule>,
    /// Due date/time
    #[serde(default)]
    pub due_at: Option<DateTime<Utc>>,
    /// Creation timestamp
    #[serde(default)]
    pub created_at: DateTime<Utc>,
    /// Last update timestamp
    #[serde(default)]
    pub updated_at: DateTime<Utc>,
    /// Completion timestamp
    #[serde(default)]
    pub completed_at: Option<DateTime<Utc>>,
    /// Additional metadata
    #[serde(default)]
    pub metadata: HashMap<String, serde_json::Value>,
}

fn default_priority() -> u8 {
    3
}

impl TodoEntry {
    /// Create a new todo entry
    pub fn new(content: String) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            content,
            status: TodoStatus::Pending,
            priority: 3,
            dependencies: Vec::new(),
            recurrence: None,
            due_at: None,
            created_at: now,
            updated_at: now,
            completed_at: None,
            metadata: HashMap::new(),
        }
    }

    /// Check if the task is ready to start (all deps complete)
    pub fn is_ready(&self, completed_deps: &HashSet<&str>) -> bool {
        self.dependencies
            .iter()
            .all(|dep| completed_deps.contains(dep.as_str()))
    }
}

/// In-memory todo store
#[derive(Debug, Default)]
pub struct InMemoryTodoStore {
    todos: RwLock<HashMap<String, TodoEntry>>,
}

impl InMemoryTodoStore {
    pub fn new() -> Self {
        Self {
            todos: RwLock::new(HashMap::new()),
        }
    }
}

/// Todo store errors
#[derive(Debug, Error)]
pub enum TodoStoreError {
    #[error("Todo not found: {0}")]
    NotFound(String),

    #[error("Invalid dependency: {0}")]
    InvalidDependency(String),

    #[error("Validation error: {0}")]
    Validation(String),
}

/// Trait for todo storage backends
#[async_trait::async_trait]
pub trait TodoStore: Send + Sync {
    async fn create(&self, entry: TodoEntry) -> Result<TodoEntry, TodoStoreError>;
    async fn get(&self, id: &str) -> Result<Option<TodoEntry>, TodoStoreError>;
    async fn update(
        &self,
        id: &str,
        update: HashMap<String, serde_json::Value>,
    ) -> Result<TodoEntry, TodoStoreError>;
    async fn delete(&self, id: &str) -> Result<bool, TodoStoreError>;
    async fn list(&self, filter: Option<TodoFilter>) -> Result<Vec<TodoEntry>, TodoStoreError>;
    async fn complete(&self, id: &str) -> Result<TodoEntry, TodoStoreError>;
}

/// Filter options for listing todos
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TodoFilter {
    /// Filter by status
    #[serde(default)]
    pub status: Option<TodoStatus>,
    /// Filter by priority range
    #[serde(default)]
    pub priority_min: Option<u8>,
    #[serde(default)]
    pub priority_max: Option<u8>,
    /// Filter by due date range
    #[serde(default)]
    pub due_before: Option<DateTime<Utc>>,
    #[serde(default)]
    pub due_after: Option<DateTime<Utc>>,
    /// Search in content
    #[serde(default)]
    pub search: Option<String>,
    /// Include only ready tasks (no pending deps)
    #[serde(default)]
    pub ready_only: bool,
}

#[async_trait::async_trait]
impl TodoStore for InMemoryTodoStore {
    async fn create(&self, entry: TodoEntry) -> Result<TodoEntry, TodoStoreError> {
        let mut todos = self.todos.write().await;
        todos.insert(entry.id.clone(), entry.clone());
        Ok(entry)
    }

    async fn get(&self, id: &str) -> Result<Option<TodoEntry>, TodoStoreError> {
        let todos = self.todos.read().await;
        Ok(todos.get(id).cloned())
    }

    async fn update(
        &self,
        id: &str,
        update: HashMap<String, serde_json::Value>,
    ) -> Result<TodoEntry, TodoStoreError> {
        let mut todos = self.todos.write().await;
        let mut entry = todos
            .get(id)
            .ok_or_else(|| TodoStoreError::NotFound(id.to_string()))?
            .clone();

        if let Some(content) = update.get("content").and_then(|v| v.as_str()) {
            entry.content = content.to_string();
        }
        if let Some(status) = update
            .get("status")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
        {
            entry.status = status;
        }
        if let Some(priority) = update.get("priority").and_then(|v| v.as_u64()) {
            entry.priority = priority as u8;
        }

        entry.updated_at = Utc::now();
        todos.insert(id.to_string(), entry.clone());
        Ok(entry)
    }

    async fn delete(&self, id: &str) -> Result<bool, TodoStoreError> {
        let mut todos = self.todos.write().await;
        Ok(todos.remove(id).is_some())
    }

    async fn list(&self, filter: Option<TodoFilter>) -> Result<Vec<TodoEntry>, TodoStoreError> {
        let todos = self.todos.read().await;
        let mut entries: Vec<TodoEntry> = todos.values().cloned().collect();

        if let Some(filter) = filter {
            if let Some(status) = filter.status {
                entries.retain(|e| e.status == status);
            }
            if let Some(min_prio) = filter.priority_min {
                entries.retain(|e| e.priority >= min_prio);
            }
            if let Some(max_prio) = filter.priority_max {
                entries.retain(|e| e.priority <= max_prio);
            }
            if let Some(search) = filter.search {
                let search_lower = search.to_lowercase();
                entries.retain(|e| e.content.to_lowercase().contains(&search_lower));
            }
        }

        Ok(entries)
    }

    async fn complete(&self, id: &str) -> Result<TodoEntry, TodoStoreError> {
        let mut update = HashMap::new();
        update.insert("status".to_string(), serde_json::json!("completed"));
        self.update(id, update).await
    }
}

/// The TodoWrite tool
pub struct TodoWriteTool {
    store: Arc<InMemoryTodoStore>,
}

impl TodoWriteTool {
    pub fn new(store: Arc<InMemoryTodoStore>) -> Self {
        Self { store }
    }
}

impl Default for TodoWriteTool {
    fn default() -> Self {
        Self::new(Arc::new(InMemoryTodoStore::new()))
    }
}

impl Tool for TodoWriteTool {
    fn name(&self) -> &str {
        "todo_write"
    }

    fn description(&self) -> &str {
        "Create and manage todo items with dependencies and recurrence"
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "enum": ["create", "list", "update", "delete", "complete"],
                    "description": "Action to perform"
                },
                "content": {
                    "type": "string",
                    "description": "Task content (for create)"
                },
                "id": {
                    "type": "string",
                    "description": "Task ID (for update, delete, complete)"
                },
                "status": {
                    "type": "string",
                    "enum": ["pending", "in_progress", "completed", "cancelled", "blocked"],
                    "description": "New status (for update)"
                },
                "priority": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 5,
                    "description": "Priority level (1-5)"
                },
                "dependencies": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Task IDs this task depends on"
                },
                "filter_status": {
                    "type": "string",
                    "enum": ["pending", "in_progress", "completed", "cancelled", "blocked"],
                    "description": "Filter by status (for list)"
                },
                "search": {
                    "type": "string",
                    "description": "Search term (for list)"
                }
            },
            "required": ["action"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let action = params
                .get("action")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("action required".to_string()))?;

            match action {
                "create" => {
                    let content =
                        params
                            .get("content")
                            .and_then(|v| v.as_str())
                            .ok_or_else(|| {
                                ToolError::InvalidParameters("content required".to_string())
                            })?;

                    let mut entry = TodoEntry::new(content.to_string());

                    if let Some(deps) = params.get("dependencies").and_then(|v| v.as_array()) {
                        entry.dependencies = deps
                            .iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect();
                    }
                    if let Some(priority) = params.get("priority").and_then(|v| v.as_u64()) {
                        entry.priority =
                            priority.clamp(MIN_PRIORITY as u64, MAX_PRIORITY as u8 as u64) as u8;
                    }

                    let created = self
                        .store
                        .create(entry)
                        .await
                        .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                    Ok(ToolOutput::success(
                        serde_json::to_string_pretty(&created)
                            .map_err(|e| ToolError::InvalidParameters(e.to_string()))?,
                    ))
                }
                "list" => {
                    let filter = TodoFilter {
                        status: params.get("filter_status").and_then(|v| match v.as_str() {
                            Some("pending") => Some(TodoStatus::Pending),
                            Some("in_progress") => Some(TodoStatus::InProgress),
                            Some("completed") => Some(TodoStatus::Completed),
                            Some("cancelled") => Some(TodoStatus::Cancelled),
                            Some("blocked") => Some(TodoStatus::Blocked),
                            _ => None,
                        }),
                        search: params
                            .get("search")
                            .and_then(|v| v.as_str().map(|s| s.to_string())),
                        ..Default::default()
                    };

                    let entries = self
                        .store
                        .list(Some(filter))
                        .await
                        .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                    Ok(ToolOutput::success(
                        serde_json::to_string_pretty(&entries)
                            .map_err(|e| ToolError::InvalidParameters(e.to_string()))?,
                    ))
                }
                "update" => {
                    let id = params
                        .get("id")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| ToolError::InvalidParameters("id required".to_string()))?;

                    let mut update = HashMap::new();
                    if let Some(status) = params.get("status") {
                        update.insert("status".to_string(), status.clone());
                    }
                    if let Some(priority) = params.get("priority") {
                        update.insert("priority".to_string(), priority.clone());
                    }

                    let updated = self
                        .store
                        .update(id, update)
                        .await
                        .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                    Ok(ToolOutput::success(
                        serde_json::to_string_pretty(&updated)
                            .map_err(|e| ToolError::InvalidParameters(e.to_string()))?,
                    ))
                }
                "delete" => {
                    let id = params
                        .get("id")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| ToolError::InvalidParameters("id required".to_string()))?;

                    let deleted = self
                        .store
                        .delete(id)
                        .await
                        .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                    if deleted {
                        Ok(ToolOutput::success("Task deleted".to_string()))
                    } else {
                        Err(ToolError::ExecutionError(format!("Task {} not found", id)))
                    }
                }
                "complete" => {
                    let id = params
                        .get("id")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| ToolError::InvalidParameters("id required".to_string()))?;

                    let completed = self
                        .store
                        .complete(id)
                        .await
                        .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                    Ok(ToolOutput::success(
                        serde_json::to_string_pretty(&completed)
                            .map_err(|e| ToolError::InvalidParameters(e.to_string()))?,
                    ))
                }
                _ => Err(ToolError::InvalidParameters(format!(
                    "Unknown action: {}",
                    action
                ))),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_todo_creation() {
        let store = Arc::new(InMemoryTodoStore::new());
        let entry = TodoEntry::new("Test task".to_string());

        let created = store.create(entry).await.unwrap();
        assert_eq!(created.content, "Test task");
        assert_eq!(created.status, TodoStatus::Pending);
    }

    #[tokio::test]
    async fn test_todo_list() {
        let store = Arc::new(InMemoryTodoStore::new());
        store
            .create(TodoEntry::new("Task 1".to_string()))
            .await
            .unwrap();
        store
            .create(TodoEntry::new("Task 2".to_string()))
            .await
            .unwrap();

        let entries = store.list(None).await.unwrap();
        assert_eq!(entries.len(), 2);
    }

    #[tokio::test]
    async fn test_todo_complete() {
        let store = Arc::new(InMemoryTodoStore::new());
        let entry = store
            .create(TodoEntry::new("Task to complete".to_string()))
            .await
            .unwrap();

        let completed = store.complete(&entry.id).await.unwrap();
        assert_eq!(completed.status, TodoStatus::Completed);
    }
}
