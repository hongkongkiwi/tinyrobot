//! Ralph Loop - Agentic Coding Patterns
//!
//! Implements agentic coding patterns similar to Claude Code's task execution:
//! - Task planning and decomposition
//! - Self-contained task execution
//! - Progress tracking and reporting
//! - Error recovery and retry
//! - Ralph Loop mode for iterative code refinement
//!
//! # Ralph Loop Mode
//!
//! The Ralph Loop enables agents to iteratively improve their outputs through
//! a feedback-driven refinement process:
//! - Plan: Agent creates a plan for the task
//! - Execute: Agent executes the plan, producing code/output
//! - Review: Agent reviews its own output for quality/issues
//! - Refine: Agent iteratively refines based on review feedback
//! - Complete: Output meets quality criteria

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};
use tokio::sync::mpsc;
use tracing::{debug, error, info};

/// Ralph Loop mode - enables iterative agent behavior
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RalphLoopMode {
    /// Standard single-pass agent execution
    Disabled,
    /// Iterative refinement mode with automatic self-review
    AutoRefine,
    /// Manual mode - requires explicit continue signals
    Manual,
    /// Planning mode - agent creates plans, waits for approval
    Planning,
}

impl Default for RalphLoopMode {
    fn default() -> Self {
        Self::Disabled
    }
}

/// Task status
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// Task is pending
    Pending,
    /// Task is being planned
    Planning,
    /// Task is in progress
    InProgress,
    /// Task is waiting for input
    Waiting,
    /// Task completed successfully
    Completed,
    /// Task failed
    Failed,
    /// Task was cancelled
    Cancelled,
}

/// Task priority
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Eq, Hash, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum TaskPriority {
    Lowest,
    Low,
    Normal,
    High,
    Highest,
}

/// Task definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    /// Unique task ID
    pub id: String,
    /// Human-readable name
    pub name: String,
    /// Task description
    pub description: String,
    /// Current status
    pub status: TaskStatus,
    /// Priority
    pub priority: TaskPriority,
    /// Parent task ID (for subtasks)
    pub parent_id: Option<String>,
    /// Subtask IDs
    pub subtasks: Vec<String>,
    /// Assigned agent ID
    pub agent_id: Option<String>,
    /// Task input data
    pub input: HashMap<String, serde_json::Value>,
    /// Task output data
    pub output: Option<serde_json::Value>,
    /// Error if failed
    pub error: Option<String>,
    /// Created timestamp
    pub created_at: i64,
    /// Started timestamp
    pub started_at: Option<i64>,
    /// Completed timestamp
    pub completed_at: Option<i64>,
    /// Progress percentage (0-100)
    pub progress: u8,
    /// Metadata
    pub metadata: HashMap<String, serde_json::Value>,
}

impl Task {
    /// Create a new task
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        description: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            status: TaskStatus::Pending,
            priority: TaskPriority::Normal,
            parent_id: None,
            subtasks: Vec::new(),
            agent_id: None,
            input: HashMap::new(),
            output: None,
            error: None,
            created_at: chrono::Utc::now().timestamp_millis(),
            started_at: None,
            completed_at: None,
            progress: 0,
            metadata: HashMap::new(),
        }
    }

    /// Mark as in progress
    pub fn start(&mut self) {
        self.status = TaskStatus::InProgress;
        self.started_at = Some(chrono::Utc::now().timestamp_millis());
    }

    /// Mark as completed
    pub fn complete(&mut self, output: serde_json::Value) {
        self.status = TaskStatus::Completed;
        self.output = Some(output);
        self.completed_at = Some(chrono::Utc::now().timestamp_millis());
        self.progress = 100;
    }

    /// Mark as failed
    pub fn fail(&mut self, error: impl Into<String>) {
        self.status = TaskStatus::Failed;
        self.error = Some(error.into());
        self.completed_at = Some(chrono::Utc::now().timestamp_millis());
    }

    /// Add a subtask
    pub fn add_subtask(&mut self, subtask_id: &str) {
        self.subtasks.push(subtask_id.to_string());
    }
}

/// Task plan
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskPlan {
    /// Original task
    pub task_id: String,
    /// Planned steps
    pub steps: Vec<PlanStep>,
    /// Dependencies between steps
    pub dependencies: HashMap<String, Vec<String>>,
    /// Estimated total duration
    pub estimated_duration_ms: u64,
}

/// Plan step
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanStep {
    /// Step ID
    pub id: String,
    /// Step description
    pub description: String,
    /// Tool to use
    pub tool: String,
    /// Tool arguments
    pub arguments: HashMap<String, serde_json::Value>,
    /// Expected outcome
    pub expected_outcome: String,
    /// Rollback plan if fails
    pub rollback: Option<Box<PlanStep>>,
}

/// Ralph Loop executor
#[derive(Debug)]
pub struct RalphLoop {
    /// Task registry
    tasks: RwLock<HashMap<String, Arc<RwLock<Task>>>>,
    /// Task queue (by priority)
    queue: RwLock<HashMap<TaskPriority, Vec<String>>>,
    /// Active tasks
    active_tasks: RwLock<HashMap<String, Arc<RwLock<Task>>>>,
    /// Event sender
    event_tx: mpsc::Sender<TaskEvent>,
    /// Configuration
    config: RalphConfig,
}

/// Ralph Loop configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RalphConfig {
    /// Maximum concurrent tasks
    pub max_concurrent: usize,
    /// Default timeout per task (ms)
    pub task_timeout_ms: u64,
    /// Enable automatic planning
    pub auto_plan: bool,
    /// Enable retry on failure
    pub retry_on_failure: bool,
    /// Maximum retries per task
    pub max_retries: u32,
    /// Planning model
    pub planning_model: String,
    /// Execution model
    pub execution_model: String,
}

impl Default for RalphConfig {
    fn default() -> Self {
        Self {
            max_concurrent: 5,
            task_timeout_ms: 300000, // 5 minutes
            auto_plan: true,
            retry_on_failure: true,
            max_retries: 3,
            planning_model: "claude-sonnet-4-20250514".to_string(),
            execution_model: "claude-sonnet-4-20250514".to_string(),
        }
    }
}

/// Ralph Loop Mode configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RalphLoopConfig {
    /// The mode of operation
    pub mode: RalphLoopMode,
    /// Maximum refinement iterations
    pub max_iterations: u32,
    /// Minimum quality score to consider complete (0-100)
    pub min_quality_score: u8,
    /// Enable automatic review after each iteration
    pub auto_review: bool,
    /// Enable self-correction on errors
    pub auto_correct: bool,
    /// Timeout per refinement iteration (ms)
    pub iteration_timeout_ms: u64,
    /// Whether to pause after planning for user approval
    pub pause_on_plan: bool,
    /// Custom review criteria
    pub review_criteria: Vec<ReviewCriterion>,
}

impl Default for RalphLoopConfig {
    fn default() -> Self {
        Self {
            mode: RalphLoopMode::Disabled,
            max_iterations: 5,
            min_quality_score: 80,
            auto_review: true,
            auto_correct: true,
            iteration_timeout_ms: 180000, // 3 minutes
            pause_on_plan: false,
            review_criteria: vec![
                ReviewCriterion::CodeQuality,
                ReviewCriterion::Security,
                ReviewCriterion::Performance,
                ReviewCriterion::Correctness,
                ReviewCriterion::TestCoverage,
            ],
        }
    }
}

/// Review criterion for code review feedback
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewCriterion {
    CodeQuality,
    Security,
    Performance,
    Correctness,
    TestCoverage,
    Documentation,
    Style,
    Complexity,
    Maintainability,
}

/// A review finding from self-review
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewFinding {
    /// Unique finding ID
    pub id: String,
    /// The criterion this finding relates to
    pub criterion: ReviewCriterion,
    /// Severity level
    pub severity: FindingSeverity,
    /// Description of the issue
    pub description: String,
    /// Location in code (file, line range)
    pub location: Option<CodeLocation>,
    /// Suggested fix
    pub suggestion: Option<String>,
    /// Whether this finding is blocking
    pub blocking: bool,
}

/// Severity of a review finding
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverity {
    Info,
    Warning,
    Error,
    Critical,
}

/// Code location for findings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeLocation {
    /// File path
    pub file: String,
    /// Start line number (1-indexed)
    pub start_line: u32,
    /// End line number (1-indexed, inclusive)
    pub end_line: u32,
    /// Optional column info
    pub start_column: Option<u32>,
    pub end_column: Option<u32>,
}

/// Review result from self-review
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewResult {
    /// Iteration number
    pub iteration: u32,
    /// Overall quality score (0-100)
    pub quality_score: u8,
    /// All findings from the review
    pub findings: Vec<ReviewFinding>,
    /// Summary of the review
    pub summary: String,
    /// Whether the output meets quality criteria
    pub passed: bool,
    /// Time taken for review (ms)
    pub review_time_ms: u64,
}

/// A single refinement iteration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefinementIteration {
    /// Iteration number
    pub iteration: u32,
    /// The input/code at start of iteration
    pub input: String,
    /// Review findings addressed
    pub findings_addressed: Vec<String>,
    /// Changes made
    pub changes: Vec<RefinementChange>,
    /// Resulting quality score
    pub quality_score: u8,
    /// Whether this iteration improved the output
    pub improved: bool,
    /// Timestamp
    pub timestamp: i64,
}

/// A change made during refinement
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefinementChange {
    /// Type of change
    pub change_type: ChangeType,
    /// Description of the change
    pub description: String,
    /// File affected (if applicable)
    pub file: Option<String>,
    /// Lines affected
    pub lines: Option<(u32, u32)>,
    /// The diff/content before
    pub before: Option<String>,
    /// The diff/content after
    pub after: Option<String>,
}

/// Type of refinement change
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeType {
    Add,
    Modify,
    Delete,
    Refactor,
    Optimize,
    Fix,
    Test,
    Docs,
}

/// Ralph Loop session state
#[derive(Debug, Clone)]
pub struct RalphLoopSession {
    /// Session ID
    pub id: String,
    /// Associated run ID
    pub run_id: String,
    /// Configuration for this session
    pub config: RalphLoopConfig,
    /// Current iteration number
    pub current_iteration: u32,
    /// Current phase
    pub phase: RalphLoopPhase,
    /// Task plan (if in planning mode)
    pub task_plan: Option<TaskPlan>,
    /// Review results history
    pub review_history: Vec<ReviewResult>,
    /// Refinement iterations
    pub refinement_history: Vec<RefinementIteration>,
    /// Current review being performed
    pub current_review: Option<ReviewResult>,
    /// Whether the loop is paused waiting for input
    pub paused: bool,
    /// Pause reason
    pub pause_reason: Option<String>,
    /// Created timestamp
    pub created_at: i64,
    /// Last activity timestamp
    pub last_activity: i64,
}

impl RalphLoopSession {
    /// Create a new Ralph Loop session
    pub fn new(run_id: String, config: Option<RalphLoopConfig>) -> Self {
        let config = config.unwrap_or_default();
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            run_id,
            config,
            current_iteration: 0,
            phase: RalphLoopPhase::Idle,
            task_plan: None,
            review_history: Vec::new(),
            refinement_history: Vec::new(),
            current_review: None,
            paused: false,
            pause_reason: None,
            created_at: chrono::Utc::now().timestamp_millis(),
            last_activity: chrono::Utc::now().timestamp_millis(),
        }
    }

    /// Check if the loop should continue
    pub fn should_continue(&self) -> bool {
        if self.config.mode == RalphLoopMode::Disabled {
            return false;
        }
        if self.current_iteration >= self.config.max_iterations {
            return false;
        }
        if let Some(last_review) = self.review_history.last() {
            if last_review.passed && last_review.quality_score >= self.config.min_quality_score {
                return false;
            }
        }
        true
    }

    /// Check if paused
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Check if in planning mode
    pub fn is_planning_mode(&self) -> bool {
        self.config.mode == RalphLoopMode::Planning
    }
}

/// Phase of Ralph Loop execution
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RalphLoopPhase {
    /// Not started
    Idle,
    /// Planning phase
    Planning,
    /// Executing the plan
    Executing,
    /// Reviewing output
    Reviewing,
    /// Refining based on feedback
    Refining,
    /// Waiting for user approval
    WaitingApproval,
    /// Completed
    Completed,
    /// Failed
    Failed,
}

/// Ralph Loop executor for managing iterative refinement
#[derive(Debug)]
pub struct RalphLoopExecutor {
    /// Ralph Loop instance
    ralph_loop: Arc<RalphLoop>,
    /// Active sessions
    sessions: RwLock<HashMap<String, Arc<RwLock<RalphLoopSession>>>>,
    /// Event broadcast sender
    event_tx: mpsc::Sender<RalphLoopEvent>,
}

impl RalphLoopExecutor {
    /// Create a new Ralph Loop executor
    pub fn new(ralph_loop: Arc<RalphLoop>) -> Self {
        let (event_tx, _) = mpsc::channel(100);
        Self {
            ralph_loop,
            sessions: RwLock::new(HashMap::new()),
            event_tx,
        }
    }

    /// Create a new Ralph Loop session
    pub fn create_session(&self, run_id: String, config: Option<RalphLoopConfig>) -> String {
        let session = RalphLoopSession::new(run_id, config);
        let session_id = session.id.clone();
        self.sessions
            .write()
            .unwrap()
            .insert(session_id.clone(), Arc::new(RwLock::new(session)));
        session_id
    }

    /// Get a session by ID
    pub fn get_session(&self, session_id: &str) -> Option<Arc<RwLock<RalphLoopSession>>> {
        self.sessions.read().unwrap().get(session_id).cloned()
    }

    /// Get session by run ID
    pub fn get_session_by_run_id(&self, run_id: &str) -> Option<Arc<RwLock<RalphLoopSession>>> {
        self.sessions
            .read()
            .unwrap()
            .values()
            .find(|s| s.read().unwrap().run_id == run_id)
            .cloned()
    }

    /// Update session phase
    pub fn set_phase(&self, session_id: &str, phase: RalphLoopPhase) {
        if let Some(session) = self.sessions.read().unwrap().get(session_id) {
            let mut session_write = session.write().unwrap();
            session_write.phase = phase;
            session_write.last_activity = chrono::Utc::now().timestamp_millis();

            let _ = self.event_tx.blocking_send(RalphLoopEvent::PhaseChange {
                session_id: session_id.to_string(),
                phase,
            });
        }
    }

    /// Add a review result
    pub fn add_review(&self, session_id: &str, review: ReviewResult) {
        if let Some(session) = self.sessions.read().unwrap().get(session_id) {
            let mut session_write = session.write().unwrap();
            let quality_score = review.quality_score;
            let passed = review.passed;
            session_write.review_history.push(review.clone());
            session_write.current_review = Some(review);
            session_write.last_activity = chrono::Utc::now().timestamp_millis();

            let _ = self.event_tx.blocking_send(RalphLoopEvent::ReviewComplete {
                session_id: session_id.to_string(),
                quality_score,
                passed,
            });
        }
    }

    /// Add a refinement iteration
    pub fn add_refinement(&self, session_id: &str, refinement: RefinementIteration) {
        if let Some(session) = self.sessions.read().unwrap().get(session_id) {
            let mut session_write = session.write().unwrap();
            session_write.refinement_history.push(refinement.clone());
            session_write.current_iteration = refinement.iteration;
            session_write.last_activity = chrono::Utc::now().timestamp_millis();

            let _ = self
                .event_tx
                .blocking_send(RalphLoopEvent::IterationComplete {
                    session_id: session_id.to_string(),
                    iteration: refinement.iteration,
                    improved: refinement.improved,
                    quality_score: refinement.quality_score,
                });
        }
    }

    /// Pause the session
    pub fn pause(&self, session_id: &str, reason: String) {
        if let Some(session) = self.sessions.read().unwrap().get(session_id) {
            let mut session_write = session.write().unwrap();
            session_write.paused = true;
            session_write.pause_reason = Some(reason.clone());

            let _ = self.event_tx.blocking_send(RalphLoopEvent::Paused {
                session_id: session_id.to_string(),
                reason,
            });
        }
    }

    /// Resume a paused session
    pub fn resume(&self, session_id: &str) {
        if let Some(session) = self.sessions.read().unwrap().get(session_id) {
            let mut session_write = session.write().unwrap();
            session_write.paused = false;
            session_write.pause_reason = None;
            session_write.last_activity = chrono::Utc::now().timestamp_millis();

            let _ = self.event_tx.blocking_send(RalphLoopEvent::Resumed {
                session_id: session_id.to_string(),
            });
        }
    }

    /// Check if session should continue iterating
    pub fn should_continue(&self, session_id: &str) -> bool {
        if let Some(session) = self.sessions.read().unwrap().get(session_id) {
            session.read().unwrap().should_continue()
        } else {
            false
        }
    }

    /// Get event receiver
    pub fn event_receiver(&self) -> mpsc::Receiver<RalphLoopEvent> {
        let (tx, rx) = mpsc::channel(100);
        let _ = tx;
        rx
    }

    /// Get statistics
    pub fn get_stats(&self) -> RalphLoopExecutorStats {
        let sessions = self.sessions.read().unwrap();
        let mut stats = RalphLoopExecutorStats::default();
        stats.total_sessions = sessions.len();

        for session in sessions.values() {
            let s = session.read().unwrap();
            match s.phase {
                RalphLoopPhase::Idle => stats.idle += 1,
                RalphLoopPhase::Planning => stats.planning += 1,
                RalphLoopPhase::Executing => stats.executing += 1,
                RalphLoopPhase::Reviewing => stats.reviewing += 1,
                RalphLoopPhase::Refining => stats.refining += 1,
                RalphLoopPhase::WaitingApproval => stats.waiting_approval += 1,
                RalphLoopPhase::Completed => stats.completed += 1,
                RalphLoopPhase::Failed => stats.failed += 1,
            }

            stats.total_iterations += s.current_iteration;
            stats.total_reviews += s.review_history.len();
        }

        stats
    }

    /// Clean up old sessions (older than 1 hour)
    pub fn cleanup_old_sessions(&self) {
        let cutoff = chrono::Utc::now().timestamp_millis() - 3600000;
        let mut sessions = self.sessions.write().unwrap();
        sessions.retain(|_, session| session.read().unwrap().last_activity > cutoff);
    }
}

/// Ralph Loop executor statistics
#[derive(Debug, Default, Clone)]
pub struct RalphLoopExecutorStats {
    pub total_sessions: usize,
    pub idle: usize,
    pub planning: usize,
    pub executing: usize,
    pub reviewing: usize,
    pub refining: usize,
    pub waiting_approval: usize,
    pub completed: usize,
    pub failed: usize,
    pub total_iterations: u32,
    pub total_reviews: usize,
}

/// Events from Ralph Loop executor
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event")]
pub enum RalphLoopEvent {
    /// Phase changed
    PhaseChange {
        session_id: String,
        phase: RalphLoopPhase,
    },
    /// Review completed
    ReviewComplete {
        session_id: String,
        quality_score: u8,
        passed: bool,
    },
    /// Iteration completed
    IterationComplete {
        session_id: String,
        iteration: u32,
        improved: bool,
        quality_score: u8,
    },
    /// Session paused
    Paused { session_id: String, reason: String },
    /// Session resumed
    Resumed { session_id: String },
    /// Planning complete
    PlanningComplete { session_id: String, plan_id: String },
    /// Approval required
    ApprovalRequired {
        session_id: String,
        plan_id: String,
        message: String,
    },
}

/// Global Ralph Loop executor
pub static RALPH_LOOP_EXECUTOR: LazyLock<RwLock<Option<Arc<RalphLoopExecutor>>>> =
    LazyLock::new(|| RwLock::new(None));

/// Initialize the global Ralph Loop executor
pub fn init_ralph_loop_executor() -> Arc<RalphLoopExecutor> {
    let mut global = RALPH_LOOP_EXECUTOR.write().unwrap();
    if let Some(existing) = (*global).as_ref() {
        return existing.clone();
    }

    let ralph_loop = RalphLoop::new(None);
    let executor = Arc::new(RalphLoopExecutor::new(ralph_loop));
    *global = Some(executor.clone());
    executor
}

/// Get or create the global Ralph Loop executor
pub fn get_ralph_loop_executor() -> Arc<RalphLoopExecutor> {
    let global = RALPH_LOOP_EXECUTOR.read().unwrap();
    if let Some(executor) = (*global).as_ref() {
        return executor.clone();
    }
    drop(global);
    init_ralph_loop_executor()
}

/// Task event
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event")]
pub enum TaskEvent {
    /// Task created
    Created { task_id: String },
    /// Task started
    Started { task_id: String },
    /// Task progress
    Progress {
        task_id: String,
        progress: u8,
        message: String,
    },
    /// Task completed
    Completed {
        task_id: String,
        output: serde_json::Value,
    },
    /// Task failed
    Failed { task_id: String, error: String },
    /// Task cancelled
    Cancelled { task_id: String, reason: String },
    /// Subtask completed
    SubtaskCompleted {
        parent_id: String,
        subtask_id: String,
    },
    // Subtask failed { parent_id: String, subtask_id: String, error: String },
}

impl RalphLoop {
    /// Create a new Ralph Loop executor
    pub fn new(config: Option<RalphConfig>) -> Arc<Self> {
        let (event_tx, _) = mpsc::channel(100);
        Arc::new(Self {
            tasks: RwLock::new(HashMap::new()),
            queue: RwLock::new(HashMap::new()),
            active_tasks: RwLock::new(HashMap::new()),
            event_tx,
            config: config.unwrap_or_default(),
        })
    }

    /// Create a new task
    pub fn create_task(&self, task: Task) -> String {
        let task_id = task.id.clone();
        let priority = task.priority;
        let mut tasks = self.tasks.write().unwrap();
        tasks.insert(task_id.clone(), Arc::new(RwLock::new(task)));

        // Add to queue based on priority
        let mut queue = self.queue.write().unwrap();
        queue.entry(priority).or_default().push(task_id.clone());

        let _ = self.event_tx.blocking_send(TaskEvent::Created {
            task_id: task_id.clone(),
        });
        task_id
    }

    /// Get a task
    pub fn get_task(&self, task_id: &str) -> Option<Arc<RwLock<Task>>> {
        self.tasks.read().unwrap().get(task_id).cloned()
    }

    /// List tasks by status
    pub fn list_tasks(&self, status: Option<TaskStatus>) -> Vec<Arc<RwLock<Task>>> {
        let tasks = self.tasks.read().unwrap();
        if let Some(status) = status {
            tasks
                .values()
                .filter(|t| t.read().unwrap().status == status)
                .cloned()
                .collect()
        } else {
            tasks.values().cloned().collect()
        }
    }

    /// Start a task
    pub fn start_task(&self, task_id: &str) -> Result<(), String> {
        let tasks = self.tasks.read().unwrap();
        let task = tasks
            .get(task_id)
            .ok_or_else(|| "Task not found".to_string())?
            .clone();

        let mut task_write = task.write().unwrap();
        if task_write.status != TaskStatus::Pending {
            return Err("Task is not pending".to_string());
        }

        task_write.start();
        drop(task_write);

        // Move to active tasks
        let mut active = self.active_tasks.write().unwrap();
        active.insert(task_id.to_string(), task);

        let _ = self.event_tx.blocking_send(TaskEvent::Started {
            task_id: task_id.to_string(),
        });
        Ok(())
    }

    /// Update task progress
    pub fn update_progress(&self, task_id: &str, progress: u8, message: String) {
        if let Some(task) = self.tasks.read().unwrap().get(task_id) {
            let mut task_write = task.write().unwrap();
            task_write.progress = progress;
            task_write.status = TaskStatus::InProgress;

            let _ = self.event_tx.blocking_send(TaskEvent::Progress {
                task_id: task_id.to_string(),
                progress,
                message,
            });
        }
    }

    /// Complete a task
    pub fn complete_task(&self, task_id: &str, output: serde_json::Value) {
        if let Some(task) = self.tasks.read().unwrap().get(task_id) {
            let mut task_write = task.write().unwrap();
            task_write.complete(output.clone());

            let _ = self.event_tx.blocking_send(TaskEvent::Completed {
                task_id: task_id.to_string(),
                output,
            });

            // Remove from active
            let mut active = self.active_tasks.write().unwrap();
            active.remove(task_id);
        }
    }

    /// Fail a task
    pub fn fail_task(&self, task_id: &str, error: String) {
        if let Some(task) = self.tasks.read().unwrap().get(task_id) {
            let mut task_write = task.write().unwrap();
            task_write.fail(error.clone());

            let _ = self.event_tx.blocking_send(TaskEvent::Failed {
                task_id: task_id.to_string(),
                error,
            });

            // Remove from active
            let mut active = self.active_tasks.write().unwrap();
            active.remove(task_id);
        }
    }

    /// Cancel a task
    pub fn cancel_task(&self, task_id: &str, reason: String) {
        if let Some(task) = self.tasks.read().unwrap().get(task_id) {
            let mut task_write = task.write().unwrap();
            task_write.status = TaskStatus::Cancelled;
            task_write.completed_at = Some(chrono::Utc::now().timestamp_millis());
            task_write.error = Some(format!("Cancelled: {}", reason));

            let _ = self.event_tx.blocking_send(TaskEvent::Cancelled {
                task_id: task_id.to_string(),
                reason,
            });

            // Remove from active
            let mut active = self.active_tasks.write().unwrap();
            active.remove(task_id);
        }
    }

    /// Get event receiver (creates a new subscription)
    pub fn event_receiver(&self) -> mpsc::Receiver<TaskEvent> {
        let (tx, rx) = mpsc::channel(100);
        // Note: This is a simplified version. For real subscription support,
        // you'd need to store receivers and forward to all of them.
        // The sender is just dropped here.
        let _ = tx;
        rx
    }

    /// Get statistics
    pub fn get_stats(&self) -> RalphStats {
        let tasks = self.tasks.read().unwrap();
        let active = self.active_tasks.read().unwrap();

        let mut stats = RalphStats::default();
        stats.total_tasks = tasks.len();
        stats.active_tasks = active.len();

        for task in tasks.values() {
            let t = task.read().unwrap();
            match t.status {
                TaskStatus::Pending => stats.pending += 1,
                TaskStatus::InProgress => stats.in_progress += 1,
                TaskStatus::Completed => stats.completed += 1,
                TaskStatus::Failed => stats.failed += 1,
                TaskStatus::Cancelled => stats.cancelled += 1,
                _ => {}
            }
        }

        stats
    }
}

/// Ralph Loop statistics
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct RalphStats {
    pub total_tasks: usize,
    pub active_tasks: usize,
    pub pending: usize,
    pub in_progress: usize,
    pub completed: usize,
    pub failed: usize,
    pub cancelled: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_task_creation() {
        let task = Task::new("task-1", "Test Task", "A test task");
        assert_eq!(task.id, "task-1");
        assert_eq!(task.status, TaskStatus::Pending);
    }

    #[test]
    fn test_task_lifecycle() {
        let mut task = Task::new("task-1", "Test Task", "A test task");
        assert_eq!(task.status, TaskStatus::Pending);

        task.start();
        assert_eq!(task.status, TaskStatus::InProgress);
        assert!(task.started_at.is_some());

        task.complete(serde_json::json!({"result": "ok"}));
        assert_eq!(task.status, TaskStatus::Completed);
        assert!(task.completed_at.is_some());
        assert_eq!(task.progress, 100);
    }

    #[test]
    fn test_task_failure() {
        let mut task = Task::new("task-1", "Test Task", "A test task");
        task.start();
        task.fail("Something went wrong");
        assert_eq!(task.status, TaskStatus::Failed);
        assert!(task.error.is_some());
    }
}
