# Carapace vs Claude Code: Architecture Comparison

## Executive Summary

Carapace is a Rust-based agent system with WASM plugins, JSON5 config, and webhook hooks. Claude Code is a TypeScript CLI with in-process hooks, native MCP, and transcript-based resume. Both solve similar problems with different architectural choices.

---

## Feature-by-Feature Analysis

### 1. EVENT-DRIVEN HOOKS

| Aspect | Carapace | Claude Code |
|--------|----------|-------------|
| **Type** | Webhooks (HTTP callbacks) | In-process hooks (PreToolUse, PostToolUse, etc.) |
| **Location** | `src/hooks/` | Built-in to CLI |
| **Trigger** | `hook.wake` WebSocket message | Event-based (PreToolUse, PostToolUse, SessionStart, etc.) |
| **WakeMode** | `Now` (blocking), `NextHeartbeat` (async) | Exit code semantics (0=continue, 2=block) |

**Carapace Hook Types:**
- `Wake hooks` - Triggered on agent wake
- `Agent action hooks` - Triggered on actions
- `Message sending hooks` - Transform outgoing messages

**Claude Code Hook Types:**
```typescript
type HookType =
  | PreToolUse          // Before tool execution
  | PostToolUse         // After tool execution
  | PostToolUseFailure  // Tool failure
  | PreCompact          // Before context compaction
  | Stop                // Claude stops
  | Notification        // permission_prompt, idle_prompt
  | UserPromptSubmit    // User submits prompt
  | SessionStart        // New session starts
  | SubagentStart       // Subagent starts
  | ReviewPlan;         // Plan review
```

**Relevance: HIGH**
Carapace could adopt Claude Code's in-process hook types (PreToolUse, PostToolUse) alongside existing webhooks. The exit code semantics (0=continue, 2=block) provide clearer behavior contracts than the current `WakeMode` pattern.

---

### 2. AGENT RESUME

| Aspect | Carapace | Claude Code |
|--------|----------|-------------|
| **Persistence** | JSONL session files | Execution transcripts |
| **Location** | `src/sessions/store.rs` | Built-in |
| **Resume mechanism** | Replays history from files | Resumes from transcript ID |
| **State** | Full replay of messages | Transcript-based continuation |

**Carapace Session Structure:**
```rust
pub struct ChatMessage {
    pub id: String,
    pub role: MessageRole,  // User, Assistant, Tool, System
    pub content: String,
    pub timestamp: u64,
    pub tool_calls: Option<Vec<ToolCall>>,
}
```

**Claude Code Resume:**
```typescript
interface AgentInput {
  resume?: string;  // Agent execution transcript ID
}
```

**Relevance: MEDIUM**
Carapace already has session persistence via JSONL. Claude Code's transcript-based resume offers more granular control (resume from specific point). Carapace could add transcript IDs to messages for partial resume capability.

---

### 3. PERMISSION MODES

| Aspect | Carapace | Claude Code |
|--------|----------|-------------|
| **Type** | Role-based (admin/operator/read/write) | Mode-based (plan, bypassPermissions, default) |
| **Granularity** | Method-level (entire methods) | Tool-level (individual tools) |
| **Location** | `src/auth/mod.rs`, `src/server/ws/handlers/mod.rs` | Built-in |
| **Special modes** | None | `plan` (approval), `bypassPermissions` (trusted) |

**Carapace Method-to-Role:**
```rust
const OPERATOR_ADMIN_REQUIRED_METHODS: &[&str] = &[
    "config.get", "config.set", "config.reset",
    "credentials.list", "credentials.delete",
    // ... sensitive methods
];
```

**Claude Code Permission Modes:**
```typescript
mode?: "acceptEdits" | "bypassPermissions" | "default" | "delegate" | "dontAsk" | "plan";
```

**Relevance: HIGH**
Carapace's role-based system is coarser. Claude Code's `plan` mode for approvals and `bypassPermissions` for trusted agents could enhance Carapace's security model, especially for the WASM plugin system.

---

### 4. MCP INTEGRATION

| Aspect | Carapace | Claude Code |
|--------|----------|-------------|
| **MCP Support** | None | Native MCP client |
| **Tool source** | WASM plugins + built-ins | MCP servers + built-ins |
| **Configuration** | N/A | `settings.json` mcpServers |
| **Naming** | N/A | `mcp__<server>__<tool>` |

**Claude Code MCP Pattern:**
```typescript
interface McpInput {
  server: string;
  tool: string;
  // mcp__<server>__<tool-name> naming convention
}
```

**Relevance: MEDIUM**
Carapace has a WASM plugin system instead of MCP. Adding MCP client integration would enable interoperability with the broader MCP ecosystem. The `mcp__<server>__<tool>` naming convention is a good pattern for tool attribution.

---

### 5. BACKGROUND TASK PERSISTENCE

| Aspect | Carapace | Claude Code |
|--------|----------|-------------|
| **Type** | Cron jobs (in-memory) | Background tasks with file output |
| **Location** | `src/cron/mod.rs` | Built-in |
| **Persistence** | None (in-memory only) | File-based output |
| **Control** | Scheduler with `At`, `Every`, `Cron` | TaskOutput, TaskStop tools |

**Carapace Cron:**
```rust
pub struct CronScheduler {
    jobs: HashMap<String, CronJob>,
    run_log: Vec<CronRun>,
    // Max 500 jobs, 1000 run log entries - in-memory only!
}
```

**Claude Code Background Tasks:**
```typescript
interface BashInput {
  run_in_background: boolean;  // Returns output_file
}

interface TaskOutputInput {
  task_id: string;
  block?: boolean;
  timeout?: number;
}

interface TaskStopInput {
  task_id: string;
}
```

**Relevance: HIGH**
Carapace's cron jobs are in-memory only (lost on restart). Claude Code's file-based output for background tasks is more robust. Carapace should add persistence layer for cron jobs.

---

### 6. CONTEXT TRUNCATION

| Aspect | Carapace | Claude Code |
|--------|----------|-------------|
| **Method** | Simple length-based (8192 chars) | Metadata-aware with importance scoring |
| **Location** | `src/context/mod.rs` | Built-in |
| **Metadata** | None | `new_context_truncated`, `new_context_original_length` |
| **Priority** | Priority-sorted rules | Importance-based scoring |

**Carapace Context:**
```rust
pub struct ContextItem {
    pub id: String,
    pub content: String,
    pub priority: u8,  // 0-255
    pub item_type: ContextItemType,
    pub trigger: ContextTrigger,
}
```

**Claude Code Truncation Metadata:**
```typescript
{
  new_context: string;
  new_context_message_count: number;
  new_context_truncated: boolean;
  new_context_original_length: number;
}
```

**Relevance: MEDIUM**
Carapace has rule-based context with priority. Claude Code's truncation metadata provides better UI feedback. Carapace could add `truncated: bool` to context items for UI awareness.

---

### 7. TODO/TRACKING

| Aspect | Carapace | Claude Code |
|--------|----------|-------------|
| **Todo system** | None | TodoWrite with activeForm, dependencies, owners |
| **Task tracking** | N/A | Structured task list |
| **UI feedback** | N/A | `activeForm` (present continuous) |

**Claude Code TodoWrite:**
```typescript
interface TodoWriteInput {
  todos: Array<{
    content: string;
    status: "pending" | "in_progress" | "completed";
    activeForm: string;  // e.g., "Running tests"
    metadata?: {
      blocks?: string[];    // Task IDs this blocks
      blockedBy?: string[]; // Task IDs blocking this
      owner?: string;
    };
  }>;
}
```

**Relevance: MEDIUM**
Carapace has no structured task tracking. Adding TodoWrite would improve multi-step operation UX. The `activeForm` pattern provides better feedback than imperative text.

---

### 8. CONFIGURATION

| Aspect | Carapace | Claude Code |
|--------|----------|-------------|
| **Format** | JSON5 with `$include` | JSON settings |
| **Levels** | Single config file | User + Project level |
| **Location** | `~/.carapace/config.json5` | `~/.claude/settings.json`, `.claude/settings.json` |
| **Validation** | `validate_config()` function | Exits with code 1 on invalid |

**Carapace Config:**
```json5
{
    server: { host, port, tls },
    credentials: { backend, prefix },
    plugins: { directory, signatures_required },
    $include: ["optional-config.json5"],
    ${VAR}: "environment substitution"
}
```

**Claude Code Config:**
```typescript
interface ConfigInput {
  setting: string;  // Dot-notation
  value?: string | boolean | number;
}
```

**Relevance: MEDIUM**
Carapace's JSON5 with includes is more powerful. Claude Code's two-level config (user + project) is simpler for project sharing. Carapace could add project-level config location (`.carapace/config.json5`).

---

### 9. TOOL SYSTEM

| Aspect | Carapace | Claude Code |
|--------|----------|-------------|
| **Type** | Rust trait-based | TypeScript interface-based |
| **Registration** | ToolRegistry | Built-in registration |
| **Namespacing** | Plugin-prefixed tools | MCP-prefixed tools |
| **Approval** | `requires_approval()` trait method | Permission modes |

**Carapace Tool:**
```rust
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn parameters_schema(&self) -> serde_json::Value;
    fn requires_approval(&self) -> bool;
    fn execute(&self, params: serde_json::Value) -> BoxFuture<'_, Result<ToolOutput>>;
}
```

**Claude Code Tool:**
```typescript
interface BashInput {
  command: string;
  timeout?: number;
  description?: string;
  run_in_background?: boolean;
  dangerouslyDisableSandbox?: boolean;
  _simulatedSedEdit?: { filePath: string; newContent: string };
}
```

**Relevance: LOW**
Both systems are well-designed for their languages. Claude Code's `_simulatedSedEdit` preview pattern is a useful addition for tool preview.

---

### 10. ERROR HANDLING

| Aspect | Carapace | Claude Code |
|--------|----------|-------------|
| **Type** | thiserror enum | try/catch with error boundaries |
| **Centralized** | `AgentError` enum | Distributed |
| **Blocking errors** | Not explicit | `blockingError` field |

**Carapace Error:**
```rust
pub enum AgentError {
    Provider(String),
    SessionNotFound(String),
    SessionStore(String),
    ToolExecution(String),
    InvalidApiKey(String),
    InvalidBaseUrl(String),
    Cancelled,
    MaxTurns(u32),
    Stream(String),
}
```

**Claude Code Error Pattern:**
```typescript
function Ux6(A) {
  return `UserPromptSubmit operation blocked by hook:
${A.blockingError}`;
}
```

**Relevance: LOW**
Both handle errors appropriately. Claude Code's explicit blocking error pattern could improve Carapace's user feedback.

---

## Priority Recommendations for Carapace

### HIGH Priority

| # | Improvement | Rationale |
|---|-------------|-----------|
| 1 | **Add in-process hooks (PreToolUse, PostToolUse)** | Claude Code's hook types are more comprehensive than webhooks alone |
| 2 | **Persist cron jobs** | In-memory jobs are lost on restart; file/SQLite persistence needed |
| 3 | **Add permission modes (plan, bypassPermissions)** | Finer-grained control for plugin and tool execution |

### MEDIUM Priority

| # | Improvement | Rationale |
|---|-------------|-----------|
| 4 | **Add MCP client integration** | Interoperability with MCP ecosystem |
| 5 | **Add context truncation metadata** | Better UI feedback for context state |
| 6 | **Add TodoWrite with activeForm** | Structured task tracking for multi-step operations |
| 7 | **Add project-level config location** | `.carapace/config.json5` for project sharing |

### LOW Priority

| # | Improvement | Rationale |
|---|-------------|-----------|
| 8 | **Add transcript IDs for partial resume** | More granular session resume |
| 9 | **Add `_simulatedSedEdit` preview** | Tool preview for AI context |
| 10 | **Add explicit blocking error messages** | Better user feedback |

---

## Architecture Comparison Summary

| Category | Carapace | Claude Code | Verdict |
|----------|----------|-------------|---------|
| **Language** | Rust (performance, safety) | TypeScript (flexibility, ecosystem) | Different trade-offs |
| **Plugins** | WASM-based | MCP-based | Both valid approaches |
| **Hooks** | Webhooks (external) | In-process (internal) | Claude Code more integrated |
| **Config** | JSON5 + includes | JSON (simple) | Carapace more powerful |
| **Persistence** | JSONL sessions + in-memory cron | Transcripts + file output | Claude Code more robust |
| **Permissions** | Role-based (coarse) | Mode-based (fine) | Claude Code more granular |
| **Resume** | Full replay | Transcript-based | Claude Code more flexible |

---

## File References

- **Carapace Agent**: `src/agent/mod.rs`, `src/agent/executor.rs`
- **Carapace Tools**: `src/tools/mod.rs`
- **Carapace Hooks**: `src/hooks/registry.rs`, `src/hooks/handler.rs`
- **Carapace Sessions**: `src/sessions/store.rs`
- **Carapace Context**: `src/context/mod.rs`
- **Carapace Config**: `src/config/mod.rs`
- **Carapace Auth**: `src/auth/mod.rs`
- **Carapace Cron**: `src/cron/mod.rs`
- **Claude Code SDK**: `/Users/andy/Development/claude-code/node_modules/@anthropic-ai/claude-code/sdk-tools.d.ts`
