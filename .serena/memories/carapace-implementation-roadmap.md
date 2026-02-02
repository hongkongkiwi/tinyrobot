# Carapace Implementation Roadmap: Non-Interactive AI Assistant

## Current State Analysis

### What Carapace Has (Working Well)
| Component | Location | Status |
|-----------|----------|--------|
| Agent execution loop | `src/agent/executor.rs` | ✅ Streaming, panic recovery |
| LLM provider abstraction | `src/agent/provider.rs` | ✅ Multiple providers |
| Tool registry | `src/plugins/tools.rs` | ✅ Built-in + plugins |
| Session persistence | `src/sessions/store.rs` | ✅ JSONL, compaction |
| Context engine | `src/context/mod.rs` | ✅ Rule-based injection |
| Webhook hooks | `src/hooks/` | ✅ Wake, Agent actions |
| Cron scheduler | `src/cron/mod.rs` | ✅ In-memory only |
| Config system | `src/config/mod.rs` | ✅ JSON5, validation |
| Memory/RAG | `src/memory/` | ✅ Vector storage |

### Critical Gaps for Non-Interactive Voice/WhatsApp
| Gap | Impact | Priority |
|-----|--------|----------|
| Cron jobs in-memory only | Lost on restart | HIGH |
| Token-unaware truncation | Context bloat | HIGH |
| No conversation summarization | Memory leak | HIGH |
| No streaming handlers for channels | Voice latency | HIGH |
| No error recovery strategies | Fragile | MEDIUM |
| No MCP integration | No external services | MEDIUM |
| No enhanced audit logging | No compliance | LOW |

---

## Task List by Priority

### P0: Foundation (Must Have)

#### 1. Token-Aware Context Truncation
**File**: `src/context/mod.rs`
**Current**: Simple `items.truncate()` by count
**Need**:
```rust
pub struct TruncationConfig {
    pub max_tokens: usize,
    pub preserve_recent: usize,  // Keep N recent messages
    pub min_importance: f64,      // Drop below threshold
    pub summarize_below: usize,   // Summarize if under this
}

impl ContextEngine {
    pub async fn truncate_token_aware(
        &self,
        messages: &[ChatMessage],
        config: &TruncationConfig,
    ) -> (Vec<ChatMessage>, Option<String>) {
        // Calculate token counts
        // Score by importance (recency, tool calls, user feedback)
        // Keep recent, summarize middle, drop old
    }
}
```

#### 2. Conversation Summarization
**File**: `src/sessions/` new `summarizer.rs`
**Need**:
```rust
pub struct ConversationSummarizer {
    llm: Arc<dyn LlmProvider>,
    summary_prompt: String,
}

impl ConversationSummarizer {
    pub async fn summarize(
        &self,
        messages: &[ChatMessage],
    ) -> Result<ConversationSummary> {
        // Extract key topics
        // Identify decisions made
        // Note outstanding tasks
        // Preserve important facts
    }
}

pub struct ConversationSummary {
    pub topics: Vec<String>,
    pub decisions: Vec<String>,
    pub tasks: Vec<String>,
    pub facts: Vec<String>,
    pub narrative: String,  // 2-3 sentence summary
}
```

#### 3. Persist Cron Jobs to Disk
**File**: `src/cron/mod.rs`
**Current**: In-memory `HashMap`
**Need**:
```rust
pub struct CronStore {
    path: PathBuf,
    db: Option<SqliteConnection>,  // or JSONL
}

impl CronStore {
    pub async fn save_job(&self, job: &CronJob) -> Result<()>;
    pub async fn load_jobs(&self) -> Result<Vec<CronJob>>;
    pub async fn save_run(&self, run: &CronRun) -> Result<()>;
    pub async fn get_run_history(&self, job_id: &str) -> Result<Vec<CronRun>>;
}
```

#### 4. Streaming Handlers for Channels
**File**: `src/agent/` new `streaming.rs`
**Need**:
```rust
pub enum ChannelStreamHandler {
    Voice(VoiceHandler),
    WhatsApp(WhatsAppHandler),
    Webhook(WebhookHandler),
}

pub struct VoiceHandler {
    tts: Arc<dyn TtsProvider>,
    min_chunk_size: usize,  // Don't send single chars
    flush_interval: Duration,
}

pub struct WhatsAppHandler {
    buffer: String,
    max_buffer_size: usize,
    punctuation_boundaries: &'static str,
}

impl ChannelStreamHandler {
    pub async fn handle_token(&mut self, token: &str) {
        match self {
            ChannelStreamHandler::Voice(h) => h.handle_token(token).await,
            ChannelStreamHandler::WhatsApp(h) => h.handle_token(token).await,
        }
    }
}
```

### P1: Reliability

#### 5. Error Recovery Strategies
**File**: `src/agent/error.rs` new
**Need**:
```rust
#[derive(Debug, thiserror::Error)]
pub enum RecoveryAction {
    RetryWithBackoff { max_attempts: u8, backoff_ms: u64 },
    RetryWithFallbackProvider,
    SkipToolContinue,
    QueueForApproval { message: String },
    NotifyUser { channel: Channel, priority: Priority },
    DegradeFunctionality { description: String },
    RestartSession,
}

pub struct ErrorHandler {
    providers: Vec<Arc<dyn LlmProvider>>,
    notification_channel: Channel,
    max_retries: u8,
}

impl ErrorHandler {
    pub async fn handle(&self, error: &AgentError) -> RecoveryAction;
}
```

#### 6. Checkpoint/Recovery
**File**: `src/agent/` new `checkpoint.rs`
**Need**:
```rust
pub struct AgentCheckpoint {
    pub run_id: String,
    pub session_id: String,
    pub turn_number: u32,
    pub messages: Vec<ChatMessage>,
    pub token_usage: TokenUsage,
    pub timestamp: DateTime<Utc>,
}

pub struct CheckpointManager {
    checkpoint_dir: PathBuf,
    interval_turns: u32,
    interval_minutes: u64,
}

impl CheckpointManager {
    pub async fn save(&self, checkpoint: &AgentCheckpoint) -> Result<()>;
    pub async fn load(&self, run_id: &str) -> Result<Option<AgentCheckpoint>>;
    pub async fn recover(&self, run_id: &str) -> Result<AgentState>;
}
```

### P2: Features

#### 7. MCP Client Integration
**File**: `src/mcp/` new
**Need**:
```rust
pub struct McpClient {
    name: String,
    transport: Box<dyn McpTransport>,  // stdio, websocket
    request_id: AtomicU64,
    handlers: McpHandlers,
}

pub struct McpConfig {
    pub servers: HashMap<String, McpServerConfig>,
}

pub struct McpServerConfig {
    pub command: String,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
}

impl McpClient {
    pub async fn list_tools(&self) -> Result<Vec<McpTool>>;
    pub async fn call_tool(&self, name: &str, args: Value) -> Result<Value>;
    pub async fn list_resources(&self) -> Result<Vec<McpResource>>;
    pub async fn read_resource(&self, uri: &str) -> Result<Value>;
}
```

#### 8. TodoWrite Tool with Dependencies
**File**: `src/tools/builtins/todo.rs` new
**Need**:
```rust
pub struct TodoTool {
    store: Arc<dyn TaskStore>,
}

pub struct Task {
    pub id: TaskId,
    pub title: String,
    pub status: TaskStatus,  // pending, in_progress, completed, blocked
    pub active_form: String,  // "Filing taxes" not "File taxes"
    pub description: Option<String>,
    pub due_date: Option<DateTime<Utc>>,
    pub priority: u8,  // 1-5
    pub depends_on: Vec<TaskId>,
    pub blocks: Vec<TaskId>,
    pub project: Option<String>,
    pub tags: Vec<String>,
    pub recurring: Option<RecurrenceRule>,
}

pub struct RecurrenceRule {
    pub frequency: RecurrenceFrequency,  // daily, weekly, monthly
    pub interval: u32,
    pub until: Option<DateTime<Utc>>,
    pub count: Option<u32>,
}
```

#### 9. Enhanced Memory System
**File**: `src/memory/` enhance
**Need**:
```rust
pub enum MemoryItem {
    Fact {
        key: String,
        value: String,
        confidence: f64,
        source: MemorySource,
    },
    Preference {
        category: String,
        key: String,
        value: String,
        confidence: f64,
    },
    Relationship {
        person: String,
        context: String,
        metadata: Value,
    },
    LongTerm {
        content: String,
        embedding: Vec<f32>,
        tags: Vec<String>,
        importance: f64,
    },
}

pub struct ImportanceScorer {
    recency_weight: f64,
    tool_call_weight: f64,
    user_feedback_weight: f64,
    keyword_boost: HashSet<String>,
}

impl ImportanceScorer {
    pub fn score(&self, message: &ChatMessage) -> f64;
}
```

### P3: UX Improvements

#### 10. Session Handoff Between Channels
**File**: `src/sessions/` enhance
**Need**:
```rust
pub struct Session {
    pub id: SessionId,
    pub channel: Channel,  // Current channel
    pub channel_history: Vec<ChannelTransition>,  // Voice <-> WhatsApp
    pub user_id: UserId,
    // ... existing fields
}

pub struct ChannelTransition {
    pub from_channel: Channel,
    pub to_channel: Channel,
    pub timestamp: DateTime<Utc>,
    pub reason: TransitionReason,
}

impl SessionManager {
    pub async fn handoff(
        &self,
        session_id: &SessionId,
        new_channel: Channel,
    ) -> Result<SessionHandoff> {
        // Load current session
        // Preserve all context
        // Update channel
        // Return handoff with context summary
    }
}
```

#### 11. Notification Routing
**File**: `src/notifications/` new
**Need**:
```rust
pub enum NotificationChannel {
    Push { device_token: String },
    WhatsApp { phone: String },
    Email { address: String },
    Webhook { url: String },
    VoiceCall { phone: String },
}

pub struct NotificationRouter {
    channels: HashMap<String, Arc<dyn NotificationSender>>,
    dnd_schedule: Option<DnDSchedule>,
}

pub struct Notification {
    pub id: NotificationId,
    pub title: String,
    pub body: String,
    pub priority: NotificationPriority,
    pub channels: Vec<NotificationChannel>,
    pub actions: Vec<NotificationAction>,
    pub ttl: Option<Duration>,
}

impl NotificationRouter {
    pub async fn send(&self, notification: &Notification) -> Result<Vec<SendResult>>;
}
```

#### 12. Quiet Hours / Do Not Disturb
**File**: `src/dnd/` new
**Need**:
```rust
pub struct DnDSchedule {
    pub enabled: bool,
    pub default_priority: NotificationPriority,
    pub windows: Vec<DnDWindow>,
    pub exception_contacts: Vec<String>,
    pub exception_keywords: Vec<String>,
}

pub struct DnDWindow {
    pub start_time: NaiveTime,
    pub end_time: NaiveTime,
    pub days: Vec<Weekday>,
    pub enhanced_priority: NotificationPriority,
}

pub struct SmartDnD {
    pub learning_window: Duration,  // Learn from user behavior
    pub quiet_keywords: Vec<String>,
    pub urgent_keywords: Vec<String>,
}

impl DnDSchedule {
    pub fn is_quiet(&self, now: DateTime<Utc>) -> bool;
    pub fn get_enhanced_priority(&self, base: NotificationPriority) -> NotificationPriority;
}
```

#### 13. Two-Level Configuration
**File**: `src/config/` enhance
**Need**:
```rust
pub struct ConfigManager {
    user_config_dir: PathBuf,
    project_config_paths: Vec<PathBuf>,
    cache: RwLock<ConfigCache>,
}

impl ConfigManager {
    pub async fn load_user_config(&self) -> Result<UserConfig>;
    pub async fn load_project_config(&self, project_path: &Path) -> Result<ProjectConfig>;
    pub async fn get(&self, key: &str) -> Result<Option<Value>>;
    pub async fn set(&self, key: &str, value: Value, scope: ConfigScope) -> Result<()>;
}

pub struct UserConfig {
    pub api_keys: HashMap<String, Secret<String>>,
    pub personal: PersonalSettings,
    pub defaults: DefaultSettings,
    pub hooks: UserHooks,
    pub mcp_servers: HashMap<String, McpServerConfig>,
    pub notifications: NotificationSettings,
}

pub struct ProjectConfig {
    pub name: String,
    pub system_prompt: Option<String>,
    pub allowed_tools: Vec<String>,
    pub context_rules: Vec<ContextRule>,
    pub project_settings: Value,
}
```

### P4: Internal Improvements

#### 14. In-Process Hooks System
**File**: `src/hooks/` enhance
**Need**:
```rust
pub enum HookType {
    PreToolUse { tool_name: String },
    PostToolUse { tool_name: String, success: bool },
    PostToolUseFailure { tool_name: String, error: String },
    PreExecution,
    PostExecution,
    SessionStart { source: SessionStartSource },
    SessionEnd,
    PreContextBuild,
    PostContextBuild,
    Error { phase: ErrorPhase },
}

pub struct InProcessHook {
    pub hook_type: HookType,
    pub matcher: HookMatcher,
    pub action: HookAction,
}

pub enum HookAction {
    Continue,
    Block { reason: String },
    Modify { transformer: Box<dyn MessageTransformer> },
    Run { command: String, args: Vec<String> },
}

pub struct HookMatcher {
    pub tool_names: Option<Vec<String>>,
    pub channels: Option<Vec<Channel>>,
    pub session_patterns: Option<Vec<String>>,
}
```

#### 15. Enhanced Audit Logging
**File**: `src/audit/` new
**Need**:
```rust
pub struct AuditLog {
    storage: Arc<dyn AuditStorage>,
    sensitive_filter: SensitiveFilter,
    retention_days: u32,
}

pub struct AuditEntry {
    pub timestamp: DateTime<Utc>,
    pub session_id: SessionId,
    pub user_id: UserId,
    pub channel: Channel,
    pub input_hash: String,  // For privacy
    pub output_hash: String,
    pub tools_executed: Vec<ToolExecutionRecord>,
    pub token_usage: TokenUsage,
    pub duration_ms: u32,
    pub errors: Vec<AuditError>,
}

pub struct SensitiveFilter {
    pub patterns: Vec<RedactionPattern>,
    pub default_action: RedactionAction,
}

impl AuditLog {
    pub async fn log(&self, entry: &AuditEntry) -> Result<()>;
    pub async fn search(&self, query: AuditQuery) -> Result<Vec<AuditEntry>>;
    pub async fn redact(&self, text: &str) -> String;
}
```

#### 16. Parallel Tool Execution
**File**: `src/agent/tools.rs` enhance
**Need**:
```rust
pub struct ParallelExecutor {
    registry: ToolsRegistry,
    max_parallel: usize,
    dependency_graph: ToolDependencyGraph,
}

impl ParallelExecutor {
    pub async fn execute_parallel(
        &self,
        tool_calls: &[ToolCall],
    ) -> Vec<Result<ToolOutput>> {
        // Build dependency graph
        // Identify independent tool calls
        // Execute in batches
        // Preserve order of results
    }
}

pub struct ToolDependencyGraph {
    implicit_dependencies: HashMap<String, HashSet<String>>,
    explicit_dependencies: HashMap<String, Vec<String>>,
}

impl ToolDependencyGraph {
    pub fn can_run_parallel(&self, a: &ToolCall, b: &ToolCall) -> bool;
    pub fn get_execution_groups(&self, calls: &[ToolCall]) -> Vec<Vec<ToolCall>>;
}
```

#### 17. Smart Reminder System
**File**: `src/reminders/` new
**Need**:
```rust
pub enum ReminderTrigger {
    Time(DateTime<Utc>),
    Relative(Duration),
    Location { lat: f64, lon: f64, radius_m: f32 },
    CalendarEvent { event_id: String, before_minutes: i32 },
    ConversationCondition { session_id: String, condition: String },
    AfterResponse { session_id: String, message_pattern: String },
}

pub struct Reminder {
    pub id: ReminderId,
    pub user_id: UserId,
    pub message: String,
    pub trigger: ReminderTrigger,
    pub repeat: Option<RecurrenceRule>,
    pub channels: Vec<NotificationChannel>,
    pub priority: u8,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
    pub last_triggered: Option<DateTime<Utc>>,
}

impl ReminderScheduler {
    pub async fn schedule(&self, reminder: &Reminder) -> Result<()>;
    pub async fn check_triggers(&self) -> Vec<TriggeredReminder>;
}
```

#### 18. Privacy Controls
**File**: `src/privacy/` new
**Need**:
```rust
pub struct PrivacySettings {
    pub local_only: bool,  // No external API calls
    pub encrypt_at_rest: bool,
    pub auto_redact: AutoRedactConfig,
    pub data_retention: DataRetentionPolicy,
    pub sharing: SharingPolicy,
}

pub struct AutoRedactConfig {
    pub enabled: bool,
    pub patterns: Vec<RedactionPattern>,
    pub default_action: RedactionAction,
}

pub struct DataRetentionPolicy {
    pub session_retention_days: u32,
    pub memory_retention_days: u32,
    pub audit_retention_days: u32,
    pub auto_archive_before_delete: bool,
    pub archive_after_days: u32,
}

impl PrivacyManager {
    pub async fn redact_text(&self, text: &str) -> String;
    pub async fn encrypt_value(&self, value: &str) -> Result<String>;
    pub async fn apply_retention_policy(&self) -> Result<RetentionResult>;
}
```

---

## Implementation Order

### Phase 1: Foundation (Week 1-2)
1. Token-aware context truncation
2. Conversation summarization
3. Persist cron jobs to disk
4. Streaming handlers for channels

### Phase 2: Reliability (Week 2-3)
5. Error recovery strategies
6. Checkpoint/crash recovery

### Phase 3: Features (Week 3-5)
7. MCP client integration
8. TodoWrite tool with dependencies
9. Enhanced memory system

### Phase 4: UX (Week 5-7)
10. Session handoff between channels
11. Notification routing
12. Quiet hours / DND
13. Two-level configuration

### Phase 5: Internal (Week 7-8)
14. In-process hooks system
15. Enhanced audit logging
16. Parallel tool execution
17. Smart reminder system
18. Privacy controls

---

## Dependencies Between Tasks

```
Token-Aware Truncation ──────┐
                              │
Conversation Summarization ──┼──► Error Recovery ──► Checkpoint/Recovery
                              │
Cron Persistence ────────────┘

Streaming Handlers ─────────► MCP Integration ──► Session Handoff
                                                         │
TodoWrite ──────────────────► Notifications ────────────┘
                                  │
Memory Enhancement ──────────────┤
                                  │
Two-Level Config ────────────────┤
                                  │
Privacy Controls ────────────────┘
```

---

## Key Files to Modify/Create

| Task | File | Type |
|------|------|------|
| Token-Aware Truncation | `src/context/mod.rs` | Modify |
| Summarization | `src/sessions/summarizer.rs` | New |
| Cron Persistence | `src/cron/store.rs` | New |
| Streaming Handlers | `src/agent/streaming.rs` | New |
| Error Recovery | `src/agent/error.rs` | New |
| Checkpoint | `src/agent/checkpoint.rs` | New |
| MCP Client | `src/mcp/mod.rs` | New |
| TodoWrite | `src/tools/builtins/todo.rs` | New |
| Memory Enhancement | `src/memory/mod.rs` | Modify |
| Session Handoff | `src/sessions/handoff.rs` | New |
| Notifications | `src/notifications/mod.rs` | New |
| Quiet Hours | `src/dnd/mod.rs` | New |
| Two-Level Config | `src/config/mod.rs` | Modify |
| In-Process Hooks | `src/hooks/mod.rs` | Modify |
| Audit Logging | `src/audit/mod.rs` | New |
| Parallel Tools | `src/agent/tools.rs` | Modify |
| Reminders | `src/reminders/mod.rs` | New |
| Privacy | `src/privacy/mod.rs` | New |
