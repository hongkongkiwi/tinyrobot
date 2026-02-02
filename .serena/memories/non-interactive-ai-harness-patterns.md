# Claude Code Harness Patterns for Non-Interactive AI

## Key Insight
Claude Code's CLI harness is designed for **interactive** use, but the underlying patterns for **managing AI execution** translate well to non-interactive contexts (voice, WhatsApp, webhooks).

---

## Core Harness Patterns

### 1. Agent Execution Loop (Non-Interactive Adaptation)

**Claude Code Pattern:**
```typescript
// Interactive: user watches each turn
while (turns < maxTurns && !done) {
  const response = await callModel(messages);
  if (response.tool_calls) {
    const results = await executeTools(response.tool_calls);
    messages.push(...results);
  } else {
    done = true;
    emitFinalResponse(response.content);
  }
}
```

**Non-Interactive Adaptation for Voice/WhatsApp:**
```rust
pub struct NonInteractiveExecutor {
    session: SessionStore,
    context_engine: ContextEngine,
    llm: Box<dyn LlmProvider>,
    hooks: HookRegistry,
    telemetry: Telemetry,
}

impl NonInteractiveExecutor {
    pub async fn execute_turn(&self, input: UserInput) -> ExecutionResult {
        // 1. Build context from session + rules
        let context = self.context_engine.build(input.session_id).await?;

        // 2. Apply pre-execution hooks (PreToolUse equivalent)
        let hook_result = self.hooks.fire(HookType::PreExecution, &context).await;
        if hook_result.should_block() {
            return Err(ExecutionError::HookBlocked(hook_result.reason()));
        }

        // 3. Stream response for real-time transcription (voice)
        let stream = self.llm.stream(messages, context.clone()).await?;
        let mut response_text = String::new();

        while let Some(event) = stream.next().await {
            match event {
                StreamEvent::Token(t) => {
                    response_text.push_str(&t);
                    // For voice: send partial to TTS engine
                    // For WhatsApp: buffer for final message
                    self.emit_partial(response_text.clone()).await;
                }
                StreamEvent::ToolCall(tc) => {
                    // Execute tools immediately (no user to approve)
                    let result = self.execute_tool(&tc).await?;
                    messages.push(result.clone());
                    response_text.push_str(&format!("[Tool: {}]", tc.name));
                }
                StreamEvent::Done => break,
                StreamEvent::Error(e) => return Err(e),
            }
        }

        // 4. Apply post-execution hooks
        self.hooks.fire(HookType::PostExecution, &response_text).await;

        // 5. Save to session history
        self.session.append(&input.session_id, &response_text).await;

        // 6. Return for delivery (voice/WhatsApp)
        Ok(ExecutionResult {
            response: response_text,
            session_id: input.session_id,
            metadata: ExecutionMetadata {
                tokens_used: stream.token_count(),
                tool_calls: tool_calls_executed,
                duration_ms: elapsed.as_millis() as u32,
            },
        })
    }
}
```

---

### 2. Tool Execution for Non-Interactive Context

**Key Difference:** In interactive mode, user approves tool calls. In non-interactive, system decides.

**Claude Code Permission Modes:**
```typescript
mode?: "acceptEdits" | "bypassPermissions" | "default" | "delegate" | "dontAsk" | "plan";
```

**Non-Interactive Adaptation:**
```rust
pub enum ExecutionMode {
    /// Full automation, no approval needed
    Auto,
    /// Block potentially destructive operations
    Safe,
    /// Ask human for approval (requires queue/notification)
    Interactive,
    /// Read-only mode
    ReadOnly,
}

pub struct ToolExecutor {
    registry: ToolRegistry,
    mode: ExecutionMode,
    hooks: HookRegistry,
    audit_log: AuditLog,
}

impl ToolExecutor {
    pub async fn execute(&self, call: ToolCall) -> Result<ToolOutput> {
        // 1. Check if tool requires approval
        if call.tool().requires_approval() {
            match self.mode {
                ExecutionMode::Auto => {
                    // Auto-approve with audit logging
                    self.audit_log.log_auto_approval(&call).await;
                }
                ExecutionMode::Safe => {
                    // Check if destructive
                    if call.tool().is_destructive() {
                        // Queue for human approval, return "processing" message
                        self.queue_for_approval(call).await;
                        return Ok(ToolOutput::pending(
                            "This requires approval. I've queued it for review."
                        ));
                    }
                }
                ExecutionMode::Interactive => {
                    // This shouldn't happen in non-interactive, but handle gracefully
                    return Err(Error::CannotPrompt);
                }
                ExecutionMode::ReadOnly => {
                    return Err(Error::ReadOnlyMode);
                }
            }
        }

        // 2. Execute tool with hooks
        let result = self.execute_with_hooks(call).await?;

        // 3. Log for audit trail
        self.audit_log.log_execution(&call, &result).await;

        Ok(result)
    }
}
```

---

### 3. Streaming Response Handling (Critical for Voice)

**Claude Code streams to show thinking. For voice/WhatsApp, streaming has different purposes:**

```rust
pub enum StreamHandler {
    Voice(TtsStreamHandler),
    WhatsApp(MessageBuffer),
    Webhook(ResponseAggregator),
}

impl StreamHandler {
    pub async fn handle_stream(&self, stream: impl Stream<Item = StreamEvent>) {
        match self {
            StreamHandler::Voice(tts) => {
                // Voice: stream tokens to TTS as they arrive
                pin_mut!(stream);
                while let Some(event) = stream.next().await {
                    match event {
                        StreamEvent::Token(text) => {
                            tts.speak_immediate(&text).await;
                        }
                        StreamEvent::ToolCall(tc) => {
                            // Brief pause, announce tool
                            tts.speak(&format!("Running {}", tc.name)).await;
                        }
                        StreamEvent::Done => {
                            tts.flush().await;
                        }
                    }
                }
            }
            StreamHandler::WhatsApp(buffer) => {
                // WhatsApp: buffer, send when complete or at punctuation
                pin_mut!(stream);
                let mut message = String::new();
                while let Some(event) = stream.next().await {
                    match event {
                        StreamEvent::Token(t) => {
                            message.push_str(&t);
                            if Self::should_send(&message) {
                                buffer.send(&message).await;
                                message.clear();
                            }
                        }
                        StreamEvent::Done => {
                            if !message.is_empty() {
                                buffer.send(&message).await;
                            }
                        }
                        _ => {} // Ignore other events for WhatsApp
                    }
                }
            }
        }
    }

    fn should_send(text: &str) -> bool {
        text.ends_with('.') || text.ends_with('!') || text.ends_with('?')
            || text.len() > 300
    }
}
```

---

### 4. Context Management for Long Conversations

**Claude Code handles context compaction. For non-interactive voice, context grows indefinitely:**

```rust
pub struct ContextManager {
    max_tokens: usize,
    importance_scorer: ImportanceScorer,
    summarizer: Summarizer,
    session_store: SessionStore,
}

impl ContextManager {
    pub async fn build_context(&self, session_id: &SessionId) -> Result<Context> {
        let history = self.session_store.get_history(session_id).await?;

        // 1. Score each message by importance
        let scored: Vec<ScoredMessage> = history
            .messages
            .iter()
            .map(|m| {
                let score = self.importance_scorer.score(m);
                ScoredMessage { message: m, score }
            })
            .collect();

        // 2. Prune low-importance messages if over limit
        let tokens_used = scored.iter().map(|m| m.message.token_count()).sum();
        if tokens_used > self.max_tokens {
            // Keep high-score messages, summarize/drop low-score
            let mut kept = Vec::new();
            let mut dropped = Vec::new();

            for scored in scored.into_iter().sorted_by_key(|s| s.score).rev() {
                let additional_tokens = scored.message.token_count();
                if kept.iter().map(|m| m.token_count()).sum::<usize>() + additional_tokens
                    <= self.max_tokens * 80 / 100  // Keep 20% headroom
                {
                    kept.push(scored.message);
                } else {
                    dropped.push(scored.message);
                }
            }

            // Summarize dropped messages
            let summary = self.summarizer.summarize(&dropped).await?;

            return Ok(Context {
                messages: kept,
                summary: Some(summary),
                dropped_count: dropped.len(),
            });
        }

        Ok(Context {
            messages: history.messages,
            summary: history.summary,
            dropped_count: 0,
        })
    }
}
```

---

### 5. Session/Handoff Management

**Claude Code has `SessionStart` hook for new sessions. Non-interactive needs explicit session management:**

```rust
pub struct SessionManager {
    store: SessionStore,
    context_engine: ContextEngine,
    hooks: HookRegistry,
}

pub struct Session {
    pub id: SessionId,
    pub channel: Channel,  // voice, whatsapp, webhook
    pub user_id: UserId,
    pub started_at: DateTime,
    pub last_activity: DateTime,
    pub state: SessionState,
    pub metadata: SessionMetadata,
}

impl SessionManager {
    pub async fn start_session(&self, channel: Channel, user_id: UserId) -> SessionId {
        let session_id = SessionId::new();

        // 1. Load previous context if exists
        let previous_sessions = self.store.get_recent(&user_id, 5).await;

        // 2. Build greeting based on context
        let greeting = if let Some(prev) = previous_sessions.last() {
            format!(
                "Welcome back! Last time we talked about {}. How can I help?",
                prev.topic().unwrap_or("various things")
            )
        } else {
            "Hello! I'm your AI assistant. How can I help?".to_string()
        };

        // 3. Create session
        let session = Session {
            id: session_id,
            channel,
            user_id,
            started_at: Utc::now(),
            last_activity: Utc::now(),
            state: SessionState::Active,
            metadata: SessionMetadata {
                greeting,
                previous_session_id: previous_sessions.first().map(|s| s.id.clone()),
            },
        };

        self.store.create(&session).await;

        // 4. Fire SessionStart hook
        self.hooks.fire(HookType::SessionStart, &session).await;

        session_id
    }

    pub async fn end_session(&self, session_id: &SessionId) {
        // 1. Generate summary
        let session = self.store.get(session_id).await.unwrap();
        let summary = self.summarize_session(&session).await;

        // 2. Update store
        self.store.update_summary(session_id, &summary).await;
        self.store.archive(session_id).await;

        // 3. Fire SessionEnd hook
        self.hooks.fire(HookType::SessionEnd, &session).await;
    }
}
```

---

### 6. Error Handling for Non-Interactive

**In interactive mode, errors prompt user. In non-interactive, need recovery strategies:**

```rust
#[derive(Debug, thiserror::Error)]
pub enum NonInteractiveError {
    #[error("LLM provider error: {0}")]
    LlmProvider(String),

    #[error("Tool execution failed: {0}")]
    ToolExecution(String),

    #[error("Context limit exceeded")]
    ContextLimitExceeded,

    #[error("Rate limited: {retry_after}")]
    RateLimited { retry_after: Duration },

    #[error("Session expired")]
    SessionExpired,

    #[error("Channel unavailable: {channel}")]
    ChannelUnavailable { channel: Channel },

    #[error("User not responding")]
    Timeout,
}

impl NonInteractiveError {
    pub fn recovery_strategy(&self) -> RecoveryStrategy {
        match self {
            Self::LlmProvider(msg) => {
                // Log, notify admin, try fallback provider
                RecoveryStrategy::RetryWithFallback
            }
            Self::ToolExecution(msg) => {
                // Log, skip tool, continue with degraded functionality
                RecoveryStrategy::ContinueWithoutTool
            }
            Self::ContextLimitExceeded => {
                // Summarize context, retry
                RecoveryStrategy::SummarizeAndRetry
            }
            Self::RateLimited { retry_after } => {
                // Queue for later, notify user
                RecoveryStrategy::QueueWithNotification(retry_after)
            }
            Self::SessionExpired => {
                // Start new session, restore context
                RecoveryStrategy::RestartSession
            }
            Self::ChannelUnavailable { channel } => {
                // Try alternate channel
                RecoveryStrategy::SwitchChannel(Channel::WhatsApp)
            }
            Self::Timeout => {
                // User didn't respond, send "still here?" message
                RecoveryStrategy::SendPing
            }
        }
    }
}
```

---

### 7. Audit Logging for Voice/WhatsApp

**Non-interactive means less human oversight. Audit trail is critical:**

```rust
pub struct AuditLog {
    storage: AuditStorage,
    sensitive_filter: SensitiveFilter,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct AuditEntry {
    pub timestamp: DateTime<Utc>,
    pub session_id: SessionId,
    pub user_id: UserId,
    pub channel: Channel,
    pub input: String,
    pub output: String,
    pub tools_executed: Vec<ToolCall>,
    pub tokens_used: u32,
    pub duration_ms: u32,
    pub metadata: AuditMetadata,
}

impl AuditLog {
    pub async fn log_execution(&self, entry: &AuditEntry) {
        // 1. Filter sensitive data (PII, API keys)
        let sanitized = self.sensitive_filter.sanitize(entry);

        // 2. Store
        self.storage.insert(&sanitized).await;

        // 3. Periodic review flag for sensitive operations
        if entry.tools_executed.iter().any(|t| t.is_sensitive()) {
            self.storage.flag_for_review(&entry.id).await;
        }
    }
}
```

---

## Summary: Key Patterns for Non-Interactive AI

| Pattern | Claude Code | Non-Interactive Adaptation |
|---------|-------------|---------------------------|
| **Response streaming** | Show tokens to user | Stream to TTS / buffer for messaging |
| **Tool approval** | User approves each call | Auto-approve with audit, or queue for later |
| **Context** | User sees truncation | Silent summarization, preserve summary |
| **Errors** | Prompt user | Retry, fallback, queue, notify |
| **Sessions** | Per-conversation | Persistent, handoff between channels |
| **Audit** | Transcript visible | Explicit audit log for compliance |

---

## Recommended Implementation Order

1. **Streaming handler** - Critical for voice latency
2. **Tool executor with Auto mode** - Automate tool calls
3. **Context manager with summarization** - Handle long conversations
4. **Session manager with persistence** - Multi-day continuity
5. **Error recovery strategies** - Robustness without user intervention
6. **Audit logging** - Compliance and debugging
7. **Channel abstraction** - Voice/WhatsApp/webhook unified interface
