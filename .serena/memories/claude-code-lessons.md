# Claude Code Architecture Lessons

Based on comprehensive analysis of Claude Code v2.1.25, here are key patterns and improvements for carapace.

---

## 1. AGENT SYSTEM PATTERNS

### Subagent Delegation with Resume
Claude Code supports continuing agent execution via transcript-based resumption:

```typescript
interface AgentInput {
  description: string;           // Short 3-5 word description
  prompt: string;                // Task for the agent
  subagent_type: string;         // Specialized agent type
  model?: "sonnet" | "opus" | "haiku";
  resume?: string;               // Agent execution transcript ID to resume from
  run_in_background?: boolean;   // Returns output_file path
  max_turns?: number;            // Max API round-trips
  name?: string;                 // Spawned agent name
  team_name?: string;            // Team context
  mode?: "acceptEdits" | "bypassPermissions" | "default" | "delegate" | "dontAsk" | "plan";
}
```

**Lessons for carapace:**
- Agent execution transcripts enable true resumability across sessions
- Background execution via `run_in_background` with file-based output retrieval
- Permission modes allow fine-grained control (plan mode for approvals)
- Team context enables shared agent configurations

### Model Selection Strategy
Claude Code uses a tiered model approach:
- **Haiku**: Quick, low-cost tasks
- **Sonnet**: Balanced capability/cost
- **Opus**: Complex reasoning tasks

This is specified at agent invocation time, not globally.

---

## 2. TOOL SYSTEM PATTERNS

### Consistent Tool Input Schemas
All tools follow a consistent interface pattern:

```typescript
interface BashInput {
  command: string;
  timeout?: number;                       // Max 600000ms (10 min)
  description?: string;                   // Human-readable description
  run_in_background?: boolean;
  dangerouslyDisableSandbox?: boolean;    // Security opt-out
  _simulatedSedEdit?: {                   // Preview for AI context
    filePath: string;
    newContent: string;
  };
}

interface TodoWriteInput {
  todos: Array<{
    content: string;
    status: "pending" | "in_progress" | "completed";
    activeForm: string;   // Present continuous form (e.g., "Running tests")
  }>;
}

interface AskUserQuestionInput {
  questions: Array<{
    question: string;    // Complete question
    header: string;      // Short label (max 12 chars)
    options: Array<{
      label: string;
      description: string;
    }>;
    multiSelect?: boolean;
  }>;
  answers?: { [key: string]: string };
  metadata?: { source?: string };  // Analytics tracking
}
```

**Lessons for carapace:**
- `_simulatedSedEdit` preview pattern helps AI understand pending changes
- `activeForm` provides better UX during multi-step operations
- `metadata` field enables analytics without polluting tool data
- Max timeout of 10 minutes (600000ms) is a good default cap

---

## 3. HOOKS SYSTEM - EVENT-DRIVEN ARCHITECTURE

Claude Code has a sophisticated hooks system triggered by specific events:

```typescript
// Hook types
type HookType =
  | PreToolUse          // Before tool execution
  | PostToolUse         // After tool execution
  | PostToolUseFailure  // Tool failure
  | PreCompact          // Before context compaction
  | Stop                // Claude stops (clear/resume/compact)
  | Notification        // permission_prompt, idle_prompt, etc
  | UserPromptSubmit    // User submits prompt
  | SessionStart        // New session starts
  | SubagentStart       // Subagent starts
  | ReviewPlan;         // Plan review
```

### Hook Exit Code Semantics
| Exit Code | Meaning |
|-----------|---------|
| 0 | Continue; stdout/stderr hidden (or shown in transcript mode) |
| 2 | Block processing, show stderr to user only |
| Other | Show stderr to user, continue |

### Decision Hooks (PreToolUse)
For permission decisions, exit code 2 with `hookSpecificOutput` JSON:
```json
// Hook stdout for decision
{
  "decision": "allow" | "deny",
  "reason": "explanation"
}
```

### Session Start Hook Event
```typescript
hook_event_name: "SessionStart"
matcherMetadata: {
  fieldToMatch: "source";
  values: ["startup", "resume", "clear", "compact"];
}
```

**Lessons for carapace:**
- Event-driven hooks are more maintainable than hardcoded callbacks
- Exit code semantics provide clear behavior contracts
- Matcher-based configuration enables flexible hook triggering
- SessionStart hook supports startup, resume, clear, and compact triggers

---

## 4. MCP (MODEL CONTEXT PROTOCOL) INTEGRATION

### MCP Tool Naming Convention
Claude Code uses a predictable naming pattern for MCP tools:
- `mcp__<server-name>__<tool-name>`

### MCP Resource Tools
```typescript
interface ListMcpResourcesInput {
  server?: string;  // Optional server filter
}

interface ReadMcpResourceInput {
  server: string;   // MCP server name
  uri: string;      // Resource URI
}

interface McpInput {
  [k: string]: unknown;  // Generic MCP tool
}
```

### MCP Configuration
MCP servers are configured in settings, not code:
```json
{
  "mcpServers": {
    "myserver": {
      "command": "...",
      "args": [...]
    }
  }
}
```

**Lessons for carapace:**
- `mcp__<server>__<tool>` naming provides clear tool attribution
- MCP configuration should be external (settings.json), not embedded
- Resources are accessed via list/read pattern, not direct tool calls

---

## 5. SESSION AND CONTEXT MANAGEMENT

### Context Truncation Detection
```typescript
{
  new_context: string;                    // Truncated context content
  new_context_message_count: number;
  new_context_truncated: boolean;
  new_context_original_length: number;
}
```

### Session Resume Pattern
Sessions can resume from previous state via transcript ID:
```typescript
resume?: string;  // Agent execution transcript ID
```

**Lessons for carapace:**
- Explicit truncation metadata helps UI show context state
- Resume should work at transcript level, not just state snapshot
- Context compaction events (PreCompact, PostToolUse) need hooks

---

## 6. COMMUNICATION LAYERS

### Stdio for Child Processes
```typescript
// Background command streams
stdoutStream.on("data", (O) => {
  let X = O.toString();
  cqA(A, `[stdout] ${X}`);
});
stderrStream.on("data", ($) => {
  let _ = $.toString();
  cqA(H, `[stderr] ${_}`);
});
```

### WebSocket Pattern
```http
Connection: upgrade
Upgrade: websocket
```

### SSE (Server-Sent Events) Parsing
```
data: ...
event: ...
id: ...
retry: ...
```

### HTTP CONNECT Tunnel for Proxies
```javascript
X.on("error", ($) => {
  T8(`Client socket error: ${$.message}`, { level: "error" });
  X.destroy()
});
Y.on("end", () => X.end());
X.on("end", () => Y.end());
```

**Lessons for carapace:**
- Prefix stdout/stderr with labels for clarity in logs
- SSE is simpler than WebSocket for server-to-client streaming
- HTTP CONNECT tunnel pattern enables proxy support

---

## 7. STATE MANAGEMENT

### App State Pattern
```typescript
getAppState: () => AppState;
setAppState: (state: AppState) => void;
signal: AbortSignal;
```

**Lessons for carapace:**
- Explicit get/set pattern with AbortSignal for cancellation
- State should be observable, not directly mutated

---

## 8. ERROR HANDLING PATTERNS

### Error Boundary Pattern
```typescript
try {
  // Operation
} catch (H) {
  h(`Status hook failed: ${H}`, { level: "error" });
  return;  // Graceful degradation
}
```

### Blocking Error Pattern
```typescript
function Ux6(A) {
  return `UserPromptSubmit operation blocked by hook:
${A.blockingError}`;
}
```

### Permission Denied Message
```typescript
US = `Permission for this tool use was denied.
The tool use was rejected. Try a different approach
or report the limitation to complete your task.`;
```

**Lessons for carapace:**
- Errors should gracefully degrade, not crash
- Blocking errors should provide actionable guidance
- Permission denial messages should suggest alternatives

---

## 9. CONFIGURATION MANAGEMENT

### Configuration Locations
| Location | Scope | Contents |
|----------|-------|----------|
| `~/.claude/settings.json` | User | Global hooks, permissions, plugins |
| `.claude/settings.json` | Project | Project-specific settings |
| `.claude/project.json` | Project | Project configuration |

### Config Tool Pattern
```typescript
interface ConfigInput {
  setting: string;  // Dot-notation, e.g., "theme", "model", "permissions.defaultMode"
  value?: string | boolean | number;  // Omit to get current value
}
```

### Configuration Validation Pattern
```javascript
function S3z(A) {
  try {
    let K = QC8(A);   // Parse config
    Tr6(K);           // Validate config
    U_();             // Apply config
  } catch (K) {
    if (K instanceof Error) KA(K);
    process.stderr.write(O1.red(`Error processing settings: ${K}`));
    process.exit(1);
  }
}
```

**Lessons for carapace:**
- Two-level config (user + project) is a good pattern
- Config tool with dot-notation enables flexible get/set
- Validation should fail fast with clear error messages
- Exit with error on invalid config, don't silently use defaults

---

## 10. BACKGROUND TASK MANAGEMENT

### Task Control Tools
```typescript
// Start background task
run_in_background: true  // Returns output_file

// Retrieve results
interface TaskOutputInput {
  task_id: string;
  block?: boolean;       // Wait for completion
  timeout?: number;
}

// Stop task
interface TaskStopInput {
  task_id: string;
}
```

**Lessons for carapace:**
- Background tasks should have file-based output for persistence
- Block/non-block retrieval options provide flexibility
- Explicit stop capability prevents resource leaks

---

## 11. PERMISSIONS SYSTEM

### Permission Modes
```typescript
mode?: "acceptEdits" | "bypassPermissions" | "default" | "delegate" | "dontAsk" | "plan";
```

- **plan**: User approval required before changes
- **bypassPermissions**: Trusted agent, no prompts
- **default**: Normal permission checking
- **delegate**: Pass permissions to subagent

**Lessons for carapace:**
- Permission modes should be explicit and configurable
- plan mode enables safe experimentation
- bypassPermissions for trusted automated workflows
- Subagents should respect parent permission settings

---

## 12. NOTABLE CODE ORGANIZATION

### Settings JSON Schema
```json
{
  "hooks": {
    "<hook-type>": {
      "hooks": [{
        "matcher": { /* matcher configuration */ },
        "command": "echo 'Running hook'",
        "description": "Hook description"
      }]
    }
  },
  "mcpServers": { /* MCP configurations */ },
  "agentDefinitions": { /* custom agent definitions */ },
  "permissions": { /* permission settings */ }
}
```

**Lessons for carapace:**
- Unified settings schema with clear categories
- Hooks, MCP, agents, and permissions all configured externally
- Matcher-based configuration is more flexible than hardcoded rules

---

## SUMMARY OF IMPROVEMENTS FOR CARAPACE

### High Priority
1. **Implement hooks system** - Event-driven PreToolUse, PostToolUse, SessionStart hooks
2. **Add agent resume capability** - Store execution transcripts for continuation
3. **Externalize MCP configuration** - Move to settings.json, not hardcoded
4. **Implement permission modes** - plan, bypassPermissions, default modes

### Medium Priority
5. **Background task persistence** - File-based output for background tasks
6. **Context truncation metadata** - Explicit truncation detection and UI feedback
7. **TodoWrite with activeForm** - Better UX for multi-step operations
8. **AskUserQuestion with metadata** - Analytics tracking in user interactions

### Low Priority
9. **HTTP CONNECT tunnel** - Proxy support if needed
10. **Settings validation with exit(1)** - Fail fast on config errors
11. **Two-level config** - User + project level settings
12. **Config tool with dot-notation** - Flexible get/set interface

---

## FILE REFERENCES

- **SDK Types**: `/Users/andy/Development/claude-code/node_modules/.pnpm/@anthropic-ai+claude-code@2.1.25/node_modules/@anthropic-ai/claude-code/sdk-tools.d.ts`
- **Package**: `/Users/andy/Development/claude-code/node_modules/@anthropic-ai/claude-code/package.json`
