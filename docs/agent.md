# Agent System

Tinyrobot provides a powerful agent execution system with Ralph Loop for iterative refinement, checkpoint recovery for fault tolerance, and comprehensive error handling. This document describes the agent architecture and capabilities.

## Overview

The agent system is designed for robust, recoverable, and self-improving agentic behavior:

```
┌─────────────────────────────────────────────────────────────────┐
│                    Tinyrobot Agent System                        │
│  ┌─────────────────────────────────────────────────────────────┐│
│  │  Ralph Loop - Iterative Refinement                          ││
│  │  ┌─────────┐  ┌─────────┐  ┌─────────┐  ┌─────────┐       ││
│  │  │  Plan   │─►│ Execute │─►│ Review  │─►│ Refine  │──┐    ││
│  │  └─────────┘  └─────────┘  └─────────┘  └─────────┘  │    ││
│  │                                                       │    ││
│  │  ┌─────────────────────────────────────────────────┐  │    ││
│  │  │  Checkpoint Recovery - Crash/Failure Recovery   │◄─┘    ││
│  │  └─────────────────────────────────────────────────┘       ││
│  │                                                              │
│  │  ┌─────────────────────────────────────────────────────────┐│
│  │  │  Error Recovery - Automatic Retry & Fallback           ││
│  │  └─────────────────────────────────────────────────────────┘│
│  └─────────────────────────────────────────────────────────────┘│
└─────────────────────────────────────────────────────────────────┘
```

## Ralph Loop

The Ralph Loop enables agents to iteratively improve their outputs through a feedback-driven refinement process.

### Loop Modes

| Mode | Description | Use Case |
|------|-------------|----------|
| `Disabled` | Standard single-pass execution | Simple tasks |
| `AutoRefine` | Automatic iterative refinement | Code generation |
| `Manual` | Requires explicit continue signals | Human-in-the-loop |
| `Planning` | Agent creates plans, waits for approval | Complex workflows |

### Configuration

```json5
{
  "agent": {
    "ralphLoopMode": "auto_refine",
    "ralphLoopConfig": {
      "maxIterations": 5,
      "reviewCriteria": [
        "correctness",
        "completeness",
        "style",
        "performance",
        "security"
      ],
      "autoContinue": true,
      "confidenceThreshold": 0.9
    }
  }
}
```

### Loop Phases

```
Phase 1: PLAN
    │
    ├─ Analyze task requirements
    ├─ Create implementation plan
    └─ Identify success criteria
         │
         ▼
Phase 2: EXECUTE
    │
    ├─ Generate code/output
    ├─ Run tests if available
    └─ Capture execution artifacts
         │
         ▼
Phase 3: REVIEW
    │
    ├─ Evaluate against criteria
    ├─ Generate findings
    └─ Assess confidence score
         │
         ▼
Phase 4: REFINE (only if confidence < threshold)
    │
    ├─ Analyze findings
    ├─ Create refinements
    └─ Apply changes
         │
         └─► Back to EXECUTE (loop)
```

### Review Criteria

Each criterion produces a finding with severity:

| Severity | Description |
|----------|-------------|
| `error` | Must fix before completing |
| `warning` | Should consider fixing |
| `info` | Optional improvement |
| `suggestion` | Nice to have |

### Task System

The Ralph Loop integrates with a task system for multi-step workflows:

```rust
let task = Task::new("task-id", "Implement feature", "Implement user authentication");

task.set_status(TaskStatus::Planning);
task.add_subtask("task-sub-1");

// Execute subtasks
for subtask_id in &task.subtasks {
    execute_subtask(subtask_id).await?;
}

task.set_status(TaskStatus::Completed);
```

### Task Status

| Status | Description |
|--------|-------------|
| `pending` | Not started |
| `planning` | Creating plan |
| `in_progress` | Currently executing |
| `waiting` | Waiting for input |
| `completed` | Finished successfully |
| `failed` | Encountered error |
| `cancelled` | Cancelled by user |

### Task Priority

| Priority | Value |
|----------|-------|
| `lowest` | 0 |
| `low` | 1 |
| `normal` | 2 |
| `high` | 3 |
| `highest` | 4 |

### Ralph Loop Tools

| Tool | Description |
|------|-------------|
| `review_code` | Review code for issues |
| `apply_refinement` | Apply refinement changes |
| `get_refinement_history` | View iteration history |
| `ralph_loop_status` | Check loop status |

---

## Checkpoint Recovery

Checkpoint recovery enables agents to resume from the last saved state after a crash or interruption.

### Checkpoint Triggers

| Trigger | Description |
|---------|-------------|
| `tool_call` | After each tool call |
| `message_sent` | After sending a message |
| `interval` | Time-based (every N seconds) |
| `manual` | Explicit checkpoint |

### Configuration

```json5
{
  "checkpoint": {
    "enabled": true,
    "intervalMs": 30000,
    "storagePath": "${STATE_DIR}/checkpoints",
    "maxCheckpoints": 10,
    "triggers": ["tool_call", "message_sent", "interval"]
  }
}
```

### Checkpoint Structure

```rust
struct AgentCheckpoint {
    id: String,
    session_id: String,
    timestamp: i64,
    message_history: Vec<ChatMessage>,
    tool_calls: Vec<ToolCallState>,
    agent_state: serde_json::Value,
    metadata: CheckpointMetadata,
}

struct ToolCallState {
    tool_name: String,
    arguments: serde_json::Value,
    result: Option<ToolResult>,
    status: ToolStatus,
    retry_count: u32,
}
```

### Recovery Process

```
1. Agent starts or crashes
           │
           ▼
2. Check for existing checkpoint
           │
           ├─ No checkpoint ─► Continue normally
           │
           ▼
3. Load checkpoint
           │
           ▼
4. Replay history to agent
           │
           ▼
5. Resume execution
```

### Tool Call Replay

When replaying from checkpoint:
1. Completed tool calls: Use cached result
2. Failed tool calls: Retry with exponential backoff
3. In-progress calls: Re-execute from start

---

## Error Recovery

Comprehensive error handling with automatic recovery strategies.

### Error Categories

| Category | Description | Auto-recovery |
|----------|-------------|---------------|
| `transient` | Temporary failures | Yes |
| `permanent` | Logical errors | No |
| `rate_limit` | API rate limits | Yes (backoff) |
| `auth` | Authentication failures | No |
| `resource` | Resource exhaustion | Yes (limited retries) |
| `timeout` | Operation timeout | Yes (retry) |

### Error Recovery Configuration

```json5
{
  "errorRecovery": {
    "enabled": true,
    "maxRetries": 3,
    "baseBackoffMs": 1000,
    "maxBackoffMs": 60000,
    "strategies": {
      "transient": {
        "retry": true,
        "backoff": "exponential",
        "maxAttempts": 3
      },
      "rate_limit": {
        "retry": true,
        "backoff": "exponential",
        "maxAttempts": 5
      },
      "timeout": {
        "retry": true,
        "backoff": "linear",
        "maxAttempts": 2
      }
    }
  }
}
```

### Recovery Actions

| Action | Description |
|--------|-------------|
| `retry` | Retry the failed operation |
| `fallback_model` | Switch to a different model |
| `fallback_tool` | Use alternative tool |
| `skip` | Skip the operation |
| `escalate` | Report to human operator |
| `abort` | Terminate the run |

### Recovery Flow

```
Operation fails
       │
       ▼
Classify error
       │
       ├─ Transient ──► Check retry count ──► Retry with backoff
       │                                     │
       │                                     ├─ Success ──► Continue
       │                                     │
       │                                     └─ Max retries ──► Next action
       │
       ├─ Rate limit ──► Wait with backoff ──► Retry
       │
       └─ Permanent ──► Apply configured action
                           │
                           ├─ Fallback model
                           ├─ Fallback tool
                           └─ Abort with error
```

### Notification Priority

| Priority | Description |
|----------|-------------|
| `low` | Log only |
| `medium` | Log and notify |
| `high` | Log, notify, and pause |
| `critical` | Full alert, halt execution |

---

## Agent Configuration

### Complete Configuration

```json5
{
  "agent": {
    "model": "claude-sonnet-4-20250514",
    "maxTurns": 25,
    "maxTokens": 8192,
    "temperature": null,
    "deliver": false,
    "summarization": {
      "enabled": true,
      "threshold": 10,
      "maxSummaryLength": 500
    },

    // Ralph Loop
    "ralphLoopMode": "auto_refine",
    "ralphLoopConfig": {
      "maxIterations": 5,
      "autoContinue": true,
      "confidenceThreshold": 0.9,
      "reviewCriteria": ["correctness", "completeness", "style"]
    },

    // Checkpoint
    "checkpointEnabled": true,
    "checkpointIntervalMs": 30000,

    // Error Recovery
    "errorRecoveryEnabled": true,
    "errorRecoveryConfig": {
      "maxRetries": 3,
      "baseBackoffMs": 1000
    }
  }
}
```

### Default Values

| Setting | Default | Description |
|---------|---------|-------------|
| `model` | `claude-sonnet-4-20250514` | LLM model |
| `maxTurns` | 25 | Max conversation turns |
| `maxTokens` | 8192 | Max output tokens |
| `temperature` | null | Provider default |
| `ralphLoopMode` | `disabled` | Loop mode |
| `checkpointEnabled` | true | Checkpoint recovery |
| `errorRecoveryEnabled` | true | Error recovery |

---

## Agent Run States

| State | Description |
|-------|-------------|
| `queued` | Run is queued |
| `running` | Agent is executing |
| `waiting` | Waiting for input |
| `completed` | Finished successfully |
| `failed` | Encountered error |
| `cancelled` | Cancelled by user |

---

## Streaming Support

Agents support streaming responses for real-time feedback:

```rust
let stream_handler = ChannelStreamHandler::new(channel.clone());

agent::spawn_run(
    run_id,
    session_key,
    config,
    state,
    provider,
    cancel_token,
    Some(&stream_handler),
);
```

### Stream Events

| Event | Description |
|-------|-------------|
| `token` | LLM token output |
| `tool_call` | Tool invocation |
| `tool_result` | Tool execution result |
| `checkpoint` | Checkpoint saved |
| `error` | Error occurred |
| `complete` | Run completed |

---

## Best Practices

1. **Enable Checkpoints**: For long-running agents
2. **Configure Ralph Loop**: For code generation tasks
3. **Set Appropriate Timeouts**: Prevent stuck runs
4. **Monitor Recovery**: Track recovery metrics
5. **Test Failure Modes**: Verify recovery works

---

## Metrics and Monitoring

### Available Metrics

| Metric | Description |
|--------|-------------|
| `agent.runs.total` | Total agent runs |
| `agent.runs.completed` | Successful runs |
| `agent.runs.failed` | Failed runs |
| `agent.checkpoints.total` | Checkpoints created |
| `agent.checkpoints.recovered` | Recoveries from checkpoint |
| `agent.recovery.attempts` | Recovery attempts |
| `agent.recovery.successes` | Successful recoveries |
| `agent.ralph_loop.iterations` | Loop iterations |
| `agent.ralph_loop.refinements` | Refinements applied |

### Health Checks

```bash
# Check agent health
curl http://localhost:8080/control/status

# Response includes agent metrics
{
  "status": "ok",
  "agent": {
    "runs": {
      "total": 100,
      "completed": 95,
      "failed": 5
    },
    "checkpoints": {
      "total": 500,
      "recovered": 10
    }
  }
}
```

---

## Troubleshooting

| Issue | Solution |
|-------|----------|
| Agent stuck in running | Check checkpoint, may need manual intervention |
| Checkpoint corruption | Old checkpoint renamed, start fresh |
| Ralph Loop never completes | Increase confidence threshold |
| Too many retries | Check error pattern, may be permanent error |
| Memory growth | Check checkpoint cleanup configuration |

---

## See Also

- [Tools Reference](tools-reference.mdx)
- [Channel Architecture](channels.md)
- [MCP Protocol](mcp/README.md)
- [API Reference](api-reference.mdx)
