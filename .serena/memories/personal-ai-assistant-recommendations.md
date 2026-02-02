# Personal AI Assistant Recommendations for Carapace

## Core Philosophy
A personal AI assistant needs: **automation**, **memory**, **privacy**, and **continuity** - not code generation tools.

---

## HIGH Priority Additions

### 1. **MCP Client Integration**
MCP has pre-built servers for many personal services:
- **Notion** - Personal knowledge base
- **Google Calendar** - Scheduling
- **Gmail/Email** - Communication
- **Todoist/Things** - Task management
- **Home Assistant** - Smart home
- **Obsidian** - Personal notes

**Why**: Don't build integrations from scratch. MCP ecosystem is mature.

```rust
// Carapace should accept mcpServers in config
interface McpConfig {
  servers: {
    [name: string]: {
      command: string;
      args: string[];
      env?: Record<string, string>;
    };
  };
}
```

---

### 2. **Enhanced Context/Memory System**
Claude Code's context truncation is basic. Personal assistants need:

```rust
// Memory types for personal use
pub enum MemoryItem {
    Fact { key: String, value: String, confidence: f64 },
    Preference { key: String, value: String, category: String },
    Relationship { person: String, context: String, metadata: Json },
    LongTerm { content: String, embedding: Vec<f32>, tags: Vec<String> },
}

pub struct PersonalContext {
    pub memories: Vec<MemoryItem>,
    pub recent_conversations: Vec<SessionId>,
    pub current_projects: Vec<Project>,
    pub active_reminders: Vec<Reminder>,
}
```

**Key features:**
- **RAG-based memory** - Query past conversations
- **Importance scoring** - Not all context is equal
- **User preferences** - Remember how user likes things done
- **Relationship tracking** - "Andy prefers email over Slack"

---

### 3. **TodoWrite with Dependencies**
Structured task tracking is essential for personal use:

```rust
pub struct Task {
    pub id: String,
    pub title: String,
    pub status: TaskStatus,  // pending, in_progress, completed, blocked
    pub active_form: String,  // "Filing taxes" not "File taxes"
    pub due_date: Option<DateTime>,
    pub priority: u8,  // 1-5
    pub depends_on: Vec<TaskId>,  // Blocked by
    pub blocks: Vec<TaskId>,  // This task blocks others
    pub project: Option<String>,
    pub tags: Vec<String>,
    pub recurring: Option<Recurrence>,
}

pub enum Recurrence {
    Daily { until: Option<DateTime> },
    Weekly { days: Vec<Weekday>, until: Option<DateTime> },
    Monthly { day: u8, until: Option<DateTime> },
    Cron(String),
}
```

---

### 4. **Reminders with Smart Triggers**
Better than cron - reminders that understand context:

```rust
pub enum ReminderTrigger {
    Time(DateTime),
    Relative(Duration),
    Location { lat: f64, lon: f64, radius_meters: f32 },
    Context { condition: ContextCondition },
    BeforeEvent { event_id: String, minutes_before: i32 },
    AfterConversation { session_id: String },
}

pub struct Reminder {
    pub id: String,
    pub message: String,
    pub trigger: ReminderTrigger,
    pub repeat: Option<Recurrence>,
    pub snooze: Option<Duration>,
    pub priority: u8,
    pub channels: Vec<Channel>,  // push, email, webhook, sms
    pub enabled: bool,
}
```

**Smart examples:**
- "Remind me to buy milk when I'm near a grocery store"
- "Follow up with John tomorrow if I haven't heard back"
- "Show my flight details 2 hours before"

---

### 5. **Two-Level Configuration (User + Project)**
Claude Code does this well. For personal use:

```json5
// ~/.carapace/user.json5 (user-level - gitignored)
{
    api_keys: {
        openai: "${OPENAI_API_KEY}",
        anthropic: "${ANTHROPIC_API_KEY}",
    },
    personal: {
        name: "Andy",
        timezone: "Asia/Hong_Kong",
        working_hours: { start: "09:00", end: "18:00" },
    },
    defaults: {
        model: "claude-sonnet-4-20250514",
        max_turns: 50,
    },
    hooks: { /* personal automation hooks */ },
    mcpServers: { /* personal MCP servers */ },
}

// ~/.carapace/projects/work.json5 (project-level - can be in git)
{
    name: "Work",
    system_prompt: "You are Andy's work assistant...",
    allowed_tools: ["email", "calendar", "documents"],
    context_rules: [ /* work-specific context */ ],
}
```

---

### 6. **Persistent Background Jobs**
Carapace's cron is in-memory. For a personal assistant, jobs must survive restart:

```rust
pub struct JobStore {
    pub jobs: Vec<ScheduledJob>,
    pub run_history: Vec<JobRun>,
    pub last_run: Option<DateTime>,
    pub next_run: Option<DateTime>,
}

pub struct ScheduledJob {
    pub id: String,
    pub name: String,
    pub schedule: CronSchedule,
    pub payload: JobPayload,
    pub enabled: bool,
    pub max_retries: u8,
    pub retry_delay: Duration,
    pub notification_on_failure: bool,
}

pub enum JobPayload {
    AgentTurn { agent_id: String, prompt: String },
    Reminder { message: String, channels: Vec<Channel> },
    Webhook { url: String, method: String, body: Option<Json> },
    ContextUpdate { operation: ContextOperation },
}
```

**Persistence:** SQLite or JSONL journal file.

---

## MEDIUM Priority Additions

### 7. **Session Resume with Transcript IDs**
Continue conversations across days:

```rust
pub struct Session {
    pub id: SessionId,
    pub title: String,
    pub created_at: DateTime,
    pub updated_at: DateTime,
    pub messages: Vec<Message>,
    pub context_snapshot: ContextSnapshot,
    pub metadata: SessionMetadata,
}

pub struct SessionMetadata {
    pub project: Option<String>,
    pub tags: Vec<String>,
    pub summary: Option<String>,  // AI-generated summary
    pub importance: u8,  // 1-5, for cleanup decisions
    pub access_count: u32,
    pub last_accessed: DateTime,
}
```

**Resume patterns:**
- "Continue where we left off yesterday"
- "What was I working on with the carapace project?"
- "Show me the last 3 conversations about taxes"

---

### 8. **Notification Routing**
Personal assistant needs to reach you:

```rust
pub enum NotificationChannel {
    Push { device_token: String },  // Mobile push
    Email { address: String },
    Webhook { url: String },
    Sms { phone: String },
    WebSocket { connection_id: String },
    Browser { session_id: String },
}

pub struct Notification {
    pub id: String,
    pub title: String,
    pub body: String,
    pub priority: NotificationPriority,
    pub channels: Vec<NotificationChannel>,
    pub actions: Vec<NotificationAction>,  // Quick replies, snooze, etc.
    pub ttl: Option<Duration>,
}

pub enum NotificationPriority {
    Low,      // Batched, quiet hours respected
    Normal,   // Standard notification
    High,     // Breaking through quiet hours
    Urgent,   // Persistent until acknowledged
}
```

---

### 9. **Quiet Hours & Do Not Disturb**
Personal assistants shouldn't be annoying:

```rust
pub struct DnDSchedule {
    pub enabled: bool,
    pub default_priority: NotificationPriority,
    pub windows: Vec<DnDWindow>,
    pub exception_contacts: Vec<String>,  // Always through
    pub exception_keywords: Vec<String>,  // "urgent", "emergency"
}

pub struct DnDWindow {
    pub start_time: Time,  // e.g., "22:00"
    pub end_time: Time,    // e.g., "07:00"
    pub days: Vec<Weekday>,  // Which days apply
    pub enhanced_priority: NotificationPriority,  // Priority during DND
}

pub struct QuietHours {
    pub schedule: DnDSchedule,
    pub smart_dnD: Option<SmartDnD>,  // AI-powered DND
    pub nap_mode: bool,  // Short duration DND
}
```

---

### 10. **Privacy Controls**
Personal data needs protection:

```rust
pub struct PrivacySettings {
    pub local_only: bool,  // No external API calls
    pub encrypt_at_rest: bool,
    pub auto_redact: AutoRedactSettings,
    pub data_retention: DataRetention,
    pub sharing: SharingSettings,
}

pub struct AutoRedactSettings {
    pub enabled: bool,
    pub patterns: Vec<RedactPattern>,  // SSN, credit cards, etc.
    pub default_action: RedactAction,  // mask, remove, hash
}

pub struct DataRetention {
    pub sessions_keep_days: u32,  // 0 = forever
    pub memory_keep_days: u32,
    pub job_history_keep_days: u32,
    pub auto_archive_before_delete: bool,
}
```

---

### 11. **Webhook Hooks (Extend)**
Carapace already has webhooks. Add personal automation triggers:

```typescript
// Personal automation hook types
type PersonalHookType =
  | PreReminder        // Before sending reminder
  | PostReminder       // After reminder sent
  | PreNotification    // Before notification
  | DailySummary       // Daily time trigger
  | WeeklyReview       // Weekly time trigger
  | LocationChange     // User location changed
  | CalendarEvent      // Calendar event occurred
  | HighPriorityMessage;  // Urgent message detected
```

---

## LOWER Priority (Maybe Later)

### 12. **Voice/Audio Input/Output**
- STT (speech-to-text) integration
- TTS (text-to-speech) for responses
- Voice commands

### 13. **Calendar Intelligence**
- Meeting preparation summaries
- Conflict detection and resolution
- Time blocking suggestions

### 14. **Email Management**
- Email summarization
- Draft responses
- Filter and categorize

### 15. **Multi-Modal Context**
- Image understanding
- Document parsing
- Screen/context capture

---

## What NOT to Add (From Claude Code)

| Claude Code Feature | Why Not for Personal Assistant |
|---------------------|-------------------------------|
| `bypassPermissions` | Personal use doesn't need sandbox |
| `dangerouslyDisableSandbox` | Security risk, not needed |
| `run_in_background` for bash | Not a coding tool |
| Web search tools | Replace with MCP web search |
| Glob/Grep tools | File tools suffice |
| `acceptEdits` mode | Not applicable |

---

## Suggested Implementation Order

1. **MCP Client** - Leverage existing ecosystem
2. **TodoWrite + Tasks** - Immediate practical value
3. **Enhanced Memory** - What makes it "personal"
4. **Session Resume** - Continuity across days
5. **Persistent Jobs** - Reminders that survive restart
6. **Notifications** - Cross-device reachability
7. **Privacy Controls** - Trust building
8. **Two-Level Config** - Project/personal separation

---

## Summary

A personal AI assistant differs from Claude Code:
- **Memory > Code** - Remember user preferences, not write code
- **Automation > Execution** - Trigger actions based on context
- **Continuity > Sessions** - Days/weeks of conversation history
- **Privacy > Power** - User controls their data
- **Notifications > Terminal** - Multi-channel communication

The goal: An assistant that **knows you**, **remembers everything**, **automates intelligently**, and **respects your privacy**.
