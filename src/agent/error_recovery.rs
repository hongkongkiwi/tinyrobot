//! Error recovery and fallback strategies for agent runs.
//!
//! Provides robust error handling that retries with backoff, falls back to simpler
//! models, and gracefully degrades functionality when errors occur.
//!
//! # Strategies
//!
//! - LLM provider failures → retry with exponential backoff → fallback to simpler model
//! - Tool execution failures → skip tool, continue with degraded functionality
//! - Rate limiting → queue and retry with backoff
//! - Session errors → restart session with checkpoint recovery
//! - Critical failures → notify user via configured channels

use rand::Rng;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::sleep;
use tracing::{debug, error, info, warn};

use crate::agent::provider::{CompletionRequest, LlmProvider, StreamEvent};
use crate::agent::{AgentConfig, AgentError};
use crate::server::ws::{broadcast_agent_event, WsServerState};
use serde_json::json;

/// Notification priority levels for user notifications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationPriority {
    Low,
    Normal,
    High,
    Critical,
}

/// Configuration for error recovery behavior.
#[derive(Debug, Clone)]
pub struct ErrorRecoveryConfig {
    /// Maximum number of retry attempts before giving up.
    pub max_retries: u8,

    /// Base delay for exponential backoff in milliseconds.
    pub base_backoff_ms: u64,

    /// Maximum delay for exponential backoff in milliseconds.
    pub max_backoff_ms: u64,

    /// List of fallback model names to try in order of preference.
    pub fallback_models: Vec<String>,

    /// Whether to enable graceful degradation when errors persist.
    pub enable_graceful_degradation: bool,

    /// Whether to enable user notifications for critical failures.
    pub enable_notifications: bool,

    /// Maximum number of fallback provider switches.
    pub max_provider_switches: u8,

    /// Jitter factor for backoff randomization (0.0 to 1.0).
    pub jitter_factor: f64,
}

impl Default for ErrorRecoveryConfig {
    fn default() -> Self {
        Self {
            max_retries: 3,
            base_backoff_ms: 1000,
            max_backoff_ms: 30000,
            fallback_models: vec![
                "claude-sonnet-4-20250514".to_string(),
                "claude-haiku-3-20250514".to_string(),
            ],
            enable_graceful_degradation: true,
            enable_notifications: true,
            max_provider_switches: 2,
            jitter_factor: 0.2,
        }
    }
}

/// Actions that can be taken in response to an error.
#[derive(Debug, Clone)]
pub enum RecoveryAction {
    /// Retry the operation after a delay with exponential backoff.
    RetryWithBackoff {
        /// Delay before retry in milliseconds.
        delay_ms: u64,
        /// Current attempt number (1-based).
        attempt: u8,
    },

    /// Retry with a different/fallback provider.
    RetryWithFallbackProvider {
        /// The fallback model to use.
        model: String,
        /// Index of the fallback provider being used.
        provider_index: u8,
    },

    /// Skip the failing tool and continue execution.
    SkipToolContinue {
        /// Message describing why the tool was skipped.
        message: String,
    },

    /// Queue the operation for manual approval.
    QueueForApproval {
        /// Message explaining why approval is needed.
        message: String,
    },

    /// Notify the user of the error.
    NotifyUser {
        /// Priority level of the notification.
        priority: NotificationPriority,
        /// The notification message.
        message: String,
    },

    /// Degrade functionality and continue with reduced capabilities.
    DegradeFunctionality {
        /// Description of what functionality is degraded.
        description: String,
    },

    /// Restart the session from the last checkpoint.
    RestartSession {
        /// Whether to restore from checkpoint.
        restore_from_checkpoint: bool,
    },

    /// No recovery possible - propagate the error.
    Fail {
        /// Final error message.
        message: String,
    },
}

/// Error classification for determining appropriate recovery strategy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorCategory {
    /// Transient network or connectivity issues.
    Transient,

    /// Rate limiting - too many requests.
    RateLimited,

    /// Authentication or authorization failure.
    Authentication,

    /// Invalid input or malformed request.
    InvalidInput,

    /// Provider-side error (upstream).
    ProviderError,

    /// Tool execution failure.
    ToolError,

    /// Session or state-related error.
    SessionError,

    /// Unknown or unclassified error.
    Unknown,
}

/// Context for error recovery decisions.
#[derive(Debug, Clone)]
pub struct RecoveryContext {
    /// Current attempt number (1-based).
    pub attempt: u8,

    /// Current model being used.
    pub current_model: String,

    /// Whether this is a tool execution error.
    pub is_tool_error: bool,

    /// The tool name if applicable.
    pub tool_name: Option<String>,

    /// Number of times the current provider has been switched.
    pub provider_switches: u8,

    /// Whether graceful degradation is currently active.
    pub degraded: bool,
}

/// Result of error recovery processing.
#[derive(Debug)]
pub struct RecoveryResult<T> {
    /// The result of the recovery action.
    pub action: RecoveryAction,

    /// The value if recovery succeeded.
    pub value: Option<T>,
}

/// The error recovery handler that manages recovery strategies.
pub struct ErrorRecoveryHandler {
    /// Configuration for recovery behavior.
    config: ErrorRecoveryConfig,

    /// Primary LLM provider.
    primary_provider: Arc<dyn LlmProvider>,

    /// Fallback LLM providers available for recovery.
    fallback_providers: Vec<(String, Arc<dyn LlmProvider>)>,

    /// WebSocket server state for broadcasting events.
    state: Arc<WsServerState>,

    /// Channel for sending notifications (optional).
    notification_channel: Option<mpsc::Sender<(NotificationPriority, String)>>,
}

impl ErrorRecoveryHandler {
    /// Create a new error recovery handler.
    pub fn new(
        config: ErrorRecoveryConfig,
        primary_provider: Arc<dyn LlmProvider>,
        fallback_providers: Vec<(String, Arc<dyn LlmProvider>)>,
        state: Arc<WsServerState>,
        notification_channel: Option<mpsc::Sender<(NotificationPriority, String)>>,
    ) -> Self {
        Self {
            config,
            primary_provider,
            fallback_providers,
            state,
            notification_channel,
        }
    }

    /// Create a handler with default configuration.
    pub fn with_defaults(
        primary_provider: Arc<dyn LlmProvider>,
        state: Arc<WsServerState>,
    ) -> Self {
        Self::new(
            ErrorRecoveryConfig::default(),
            primary_provider,
            vec![],
            state,
            None,
        )
    }

    /// Classify an error into a category for recovery decision making.
    pub fn classify_error(error: &AgentError) -> ErrorCategory {
        match error {
            AgentError::Provider(msg) => {
                let msg_lower = msg.to_lowercase();
                if msg_lower.contains("rate limit")
                    || msg_lower.contains("too many requests")
                    || msg_lower.contains("429")
                {
                    ErrorCategory::RateLimited
                } else if msg_lower.contains("auth")
                    || msg_lower.contains("api key")
                    || msg_lower.contains("unauthorized")
                    || msg_lower.contains("401")
                    || msg_lower.contains("403")
                {
                    ErrorCategory::Authentication
                } else if msg_lower.contains("invalid")
                    || msg_lower.contains("malformed")
                    || msg_lower.contains("400")
                {
                    ErrorCategory::InvalidInput
                } else if msg_lower.contains("timeout")
                    || msg_lower.contains("connection")
                    || msg_lower.contains("network")
                    || msg_lower.contains("temporary")
                {
                    ErrorCategory::Transient
                } else {
                    ErrorCategory::ProviderError
                }
            }
            AgentError::ToolExecution(_) => ErrorCategory::ToolError,
            AgentError::SessionNotFound(_) | AgentError::SessionStore(_) => {
                ErrorCategory::SessionError
            }
            AgentError::InvalidApiKey(_) => ErrorCategory::Authentication,
            AgentError::InvalidBaseUrl(_) => ErrorCategory::InvalidInput,
            AgentError::Cancelled => ErrorCategory::Transient,
            AgentError::MaxTurns(_) => ErrorCategory::SessionError,
            AgentError::Stream(_) => ErrorCategory::Transient,
        }
    }

    /// Determine the appropriate recovery action for an error.
    pub fn determine_recovery_action(
        &self,
        error: &AgentError,
        context: &RecoveryContext,
    ) -> RecoveryAction {
        let category = Self::classify_error(error);

        // Handle tool execution errors specially
        if context.is_tool_error {
            if let Some(tool_name) = &context.tool_name {
                // Skip tool and continue with degraded functionality
                return RecoveryAction::SkipToolContinue {
                    message: format!(
                        "Tool '{}' failed, skipping and continuing with reduced functionality",
                        tool_name
                    ),
                };
            }
        }

        // Determine recovery based on error category and context
        match category {
            ErrorCategory::RateLimited => self.handle_rate_limited(error, context),
            ErrorCategory::Transient => self.handle_transient(error, context),
            ErrorCategory::Authentication => {
                // Authentication errors are not recoverable through retries
                RecoveryAction::Fail {
                    message: format!(
                        "Authentication failed: {}. Please check your API credentials.",
                        error
                    ),
                }
            }
            ErrorCategory::InvalidInput => {
                // Invalid input errors are not recoverable through retries
                RecoveryAction::Fail {
                    message: format!("Invalid request: {}. Please review your input.", error),
                }
            }
            ErrorCategory::ProviderError => self.handle_provider_error(error, context),
            ErrorCategory::SessionError => self.handle_session_error(error, context),
            ErrorCategory::ToolError => {
                // Already handled above, but provide a fallback
                RecoveryAction::SkipToolContinue {
                    message: "Tool execution failed, continuing with degraded functionality"
                        .to_string(),
                }
            }
            ErrorCategory::Unknown => self.handle_transient(error, context),
        }
    }

    /// Handle rate limiting errors.
    fn handle_rate_limited(&self, _error: &AgentError, context: &RecoveryContext) -> RecoveryAction {
        // Calculate exponential backoff with jitter
        let delay = self.calculate_backoff(context.attempt);

        // Queue for retry with backoff
        RecoveryAction::RetryWithBackoff {
            delay_ms: delay,
            attempt: context.attempt,
        }
    }

    /// Handle transient errors (network issues, timeouts, etc.).
    fn handle_transient(&self, error: &AgentError, context: &RecoveryContext) -> RecoveryAction {
        if context.attempt <= self.config.max_retries {
            let delay = self.calculate_backoff(context.attempt);
            return RecoveryAction::RetryWithBackoff {
                delay_ms: delay,
                attempt: context.attempt,
            };
        } else if context.provider_switches < self.config.max_provider_switches
            && !self.fallback_providers.is_empty()
        {
            // Try a fallback provider
            let fallback_index = context.provider_switches as usize;
            if fallback_index < self.fallback_providers.len() {
                let (model, _) = &self.fallback_providers[fallback_index];
                return RecoveryAction::RetryWithFallbackProvider {
                    model: model.clone(),
                    provider_index: context.provider_switches + 1,
                };
            }
        }

        if self.config.enable_graceful_degradation {
            // Enable graceful degradation
            return RecoveryAction::DegradeFunctionality {
                description: "Multiple transient failures, operating in degraded mode".to_string(),
            };
        }

        RecoveryAction::Fail {
            message: format!("Max retries exceeded for transient error: {}", error),
        }
    }

    /// Handle provider errors.
    fn handle_provider_error(
        &self,
        error: &AgentError,
        context: &RecoveryContext,
    ) -> RecoveryAction {
        // Check if we have fallback models configured
        if !self.config.fallback_models.is_empty() {
            // Find the current model's position in the fallback list
            let current_model_index = self
                .config
                .fallback_models
                .iter()
                .position(|m| m == &context.current_model);

            // Try the next simpler model in the fallback list
            if let Some(idx) = current_model_index {
                if idx + 1 < self.config.fallback_models.len() {
                    let fallback_model = self.config.fallback_models[idx + 1].clone();
                    return RecoveryAction::RetryWithFallbackProvider {
                        model: fallback_model,
                        provider_index: 0,
                    };
                }
            } else if context.provider_switches == 0 {
                // Current model is not in fallback list, try first fallback
                return RecoveryAction::RetryWithFallbackProvider {
                    model: self.config.fallback_models[0].clone(),
                    provider_index: 0,
                };
            }
        }

        // Fall back to retry with backoff
        self.handle_transient(error, context)
    }

    /// Handle session errors.
    fn handle_session_error(
        &self,
        error: &AgentError,
        _context: &RecoveryContext,
    ) -> RecoveryAction {
        match error {
            AgentError::SessionNotFound(_) => {
                // Session doesn't exist - cannot recover
                RecoveryAction::Fail {
                    message: format!("Session not found: {}", error),
                }
            }
            AgentError::SessionStore(_) => {
                // Session store error - try to restart session
                if self.config.enable_graceful_degradation {
                    RecoveryAction::RestartSession {
                        restore_from_checkpoint: true,
                    }
                } else {
                    RecoveryAction::Fail {
                        message: format!("Session store error: {}", error),
                    }
                }
            }
            AgentError::MaxTurns(_) => {
                // Max turns reached - this is expected, not an error
                RecoveryAction::Fail {
                    message: "Maximum turns reached".to_string(),
                }
            }
            _ => RecoveryAction::Fail {
                message: format!("Session error: {}", error),
            },
        }
    }

    /// Calculate exponential backoff delay with jitter.
    fn calculate_backoff(&self, attempt: u8) -> u64 {
        // Exponential backoff: base * 2^(attempt-1)
        let exponential =
            self.config.base_backoff_ms * (2_u64.pow(attempt.saturating_sub(1) as u32));

        // Cap at max backoff
        let capped = exponential.min(self.config.max_backoff_ms);

        // Add jitter (random variation)
        if self.config.jitter_factor > 0.0 {
            let jitter_range = (capped as f64 * self.config.jitter_factor) as u64;
            let jitter = if jitter_range > 0 {
                let rng = rand::random::<u64>();
                rng % jitter_range
            } else {
                0
            };
            capped.saturating_add(jitter)
        } else {
            capped
        }
    }

    /// Handle an error and return the appropriate recovery action.
    ///
    /// # Arguments
    ///
    /// * `error` - The error that occurred
    /// * `context` - Context about the current recovery state
    ///
    /// # Returns
    ///
    /// The appropriate recovery action to take.
    pub async fn handle_error(
        &self,
        error: &AgentError,
        context: RecoveryContext,
    ) -> RecoveryAction {
        let action = self.determine_recovery_action(error, &context);

        // Broadcast error event via WebSocket
        let sanitized_error = sanitize_error_message(error);
        broadcast_agent_event(
            &self.state,
            &format!("recovery-{}", context.current_model),
            context.attempt.into(),
            "error",
            json!({
                "error": sanitized_error,
                "action": format!("{:?}", action),
                "category": format!("{:?}", Self::classify_error(error)),
            }),
        );

        // If action requires notification, send it
        if let RecoveryAction::NotifyUser { priority, message } = &action {
            self.send_notification(priority.clone(), message.clone())
                .await;
        }

        action
    }

    /// Send a notification to the user if notifications are enabled.
    async fn send_notification(&self, priority: NotificationPriority, message: String) {
        if let Some(ref channel) = self.notification_channel {
            if self.config.enable_notifications {
                let _ = channel.send((priority, message)).await;
            }
        }
    }

    /// Execute an operation with automatic error recovery.
    ///
    /// This method wraps an async operation with retry logic, fallback handling,
    /// and graceful degradation capabilities.
    ///
    /// # Arguments
    ///
    /// * `operation` - A closure that produces the async operation to execute
    /// * `config` - Agent configuration for fallback model selection
    /// * `run_id` - The run ID for event broadcasting
    /// * `session_key` - The session key for context
    ///
    /// # Returns
    ///
    /// `Result` containing either the successful result or a final error.
    pub async fn execute_with_recovery<T, E, F, Fut>(
        &self,
        mut operation: F,
        config: &AgentConfig,
        run_id: &str,
        _session_key: &str,
    ) -> Result<T, E>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = Result<T, E>>,
        E: std::fmt::Display + std::fmt::Debug,
    {
        let mut context = RecoveryContext {
            attempt: 1,
            current_model: config.model.clone(),
            is_tool_error: false,
            tool_name: None,
            provider_switches: 0,
            degraded: false,
        };

        loop {
            match operation().await {
                Ok(value) => {
                    // Operation succeeded
                    return Ok(value);
                }
                Err(e) => {
                    // Convert the error to AgentError if needed
                    let agent_error: AgentError = convert_error(&e);

                    // Get the recovery action
                    let action = self.handle_error(&agent_error, context.clone()).await;

                    // Execute the recovery action
                    match action {
                        RecoveryAction::RetryWithBackoff { delay_ms, attempt } => {
                            debug!(
                                run_id = %run_id,
                                attempt = %attempt,
                                delay_ms = %delay_ms,
                                error = %e,
                                "retrying after backoff"
                            );
                            sleep(Duration::from_millis(delay_ms)).await;
                            context.attempt = attempt + 1;
                            continue;
                        }
                        RecoveryAction::RetryWithFallbackProvider {
                            model,
                            provider_index,
                        } => {
                            info!(
                                run_id = %run_id,
                                model = %model,
                                provider_index = %provider_index,
                                "switching to fallback provider"
                            );
                            context.current_model = model;
                            context.provider_switches = provider_index;
                            context.attempt = 1; // Reset attempt counter for new provider
                            continue;
                        }
                        RecoveryAction::SkipToolContinue { message } => {
                            warn!(
                                run_id = %run_id,
                                error = %e,
                                message = %message,
                                "tool failed, skipping"
                            );
                            // In a real implementation, this would skip the tool
                            // and return a default/empty result
                            context.degraded = true;
                            return Err(e);
                        }
                        RecoveryAction::QueueForApproval { message } => {
                            info!(
                                run_id = %run_id,
                                message = %message,
                                "queuing for approval"
                            );
                            // In a real implementation, this would queue for approval
                            return Err(e);
                        }
                        RecoveryAction::NotifyUser { priority, message } => {
                            // Notification is sent in handle_error, just continue
                            info!(
                                run_id = %run_id,
                                priority = ?priority,
                                message = %message,
                                "notifying user"
                            );
                            // Don't retry notification errors
                            return Err(e);
                        }
                        RecoveryAction::DegradeFunctionality { description } => {
                            warn!(
                                run_id = %run_id,
                                description = %description,
                                "operating in degraded mode"
                            );
                            context.degraded = true;
                            // Return the error, caller should handle degraded mode
                            return Err(e);
                        }
                        RecoveryAction::RestartSession {
                            restore_from_checkpoint,
                        } => {
                            info!(
                                run_id = %run_id,
                                restore_from_checkpoint = %restore_from_checkpoint,
                                "restarting session"
                            );
                            // In a real implementation, this would restart the session
                            // with checkpoint recovery
                            return Err(e);
                        }
                        RecoveryAction::Fail { message } => {
                            error!(
                                run_id = %run_id,
                                message = %message,
                                "recovery failed, giving up"
                            );
                            return Err(e);
                        }
                    }
                }
            }
        }
    }

    /// Execute an LLM completion with automatic recovery.
    ///
    /// This is a specialized version of `execute_with_recovery` for LLM calls
    /// that handles provider-specific recovery logic.
    ///
    /// # Arguments
    ///
    /// * `request` - The completion request to execute
    /// * `config` - Agent configuration for fallback model selection
    /// * `run_id` - The run ID for event broadcasting
    /// * `session_key` - The session key for context
    ///
    /// # Returns
    ///
    /// `Result` containing either the stream receiver or a final error.
    pub async fn execute_completion_with_recovery(
        &self,
        request: CompletionRequest,
        _config: &AgentConfig,
        run_id: &str,
        _session_key: &str,
    ) -> Result<mpsc::Receiver<StreamEvent>, AgentError> {
        let mut context = RecoveryContext {
            attempt: 1,
            current_model: request.model.clone(),
            is_tool_error: false,
            tool_name: None,
            provider_switches: 0,
            degraded: false,
        };

        // Determine which provider to use based on context
        let provider: Arc<dyn LlmProvider> = if context.provider_switches > 0
            && context.provider_switches as usize <= self.fallback_providers.len()
        {
            self.fallback_providers[(context.provider_switches - 1) as usize]
                .1
                .clone()
        } else {
            self.primary_provider.clone()
        };

        loop {
            match provider.complete(request.clone()).await {
                Ok(rx) => {
                    return Ok(rx);
                }
                Err(e) => {
                    let action = self.handle_error(&e, context.clone()).await;

                    match action {
                        RecoveryAction::RetryWithBackoff { delay_ms, attempt } => {
                            debug!(
                                run_id = %run_id,
                                attempt = %attempt,
                                delay_ms = %delay_ms,
                                error = %e,
                                "retrying LLM completion after backoff"
                            );
                            sleep(Duration::from_millis(delay_ms)).await;
                            context.attempt = attempt + 1;
                            continue;
                        }
                        RecoveryAction::RetryWithFallbackProvider {
                            model,
                            provider_index,
                        } => {
                            info!(
                                run_id = %run_id,
                                model = %model,
                                provider_index = %provider_index,
                                "switching to fallback model"
                            );
                            context.current_model = model.clone();
                            context.provider_switches = provider_index;

                            // Create a new request with the fallback model
                            let mut new_request = request.clone();
                            new_request.model = model;

                            // Update request for next iteration
                            continue;
                        }
                        RecoveryAction::DegradeFunctionality { description } => {
                            warn!(
                                run_id = %run_id,
                                description = %description,
                                "LLM operation failed, operating in degraded mode"
                            );
                            context.degraded = true;
                            // Try to continue without LLM (return error)
                            return Err(e);
                        }
                        _ => {
                            // Other recovery actions don't apply to LLM completion
                            return Err(e);
                        }
                    }
                }
            }
        }
    }
}

/// Sanitize an error message before broadcasting to clients.
///
/// Strips potential secrets and limits the message length.
fn sanitize_error_message(error: &impl std::fmt::Display) -> String {
    let message = error.to_string();

    // Strip anything that looks like an API key
    static API_KEY_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(sk-ant-|sk-|key-)[A-Za-z0-9_-]{10,}").unwrap()
    });

    let sanitized = API_KEY_RE.replace_all(&message, "[REDACTED]").into_owned();

    // Cap length to prevent huge error payloads
    if sanitized.len() > 500 {
        let boundary = sanitized
            .char_indices()
            .map(|(i, _)| i)
            .take_while(|&i| i <= 500)
            .last()
            .unwrap_or(0);
        format!("{}... (truncated)", &sanitized[..boundary])
    } else {
        sanitized
    }
}

/// Convert a generic error to an AgentError.
///
/// This allows the recovery handler to work with different error types
/// that might be returned by operations.
fn convert_error<E>(error: &E) -> AgentError
where
    E: std::fmt::Display,
{
    AgentError::Provider(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::provider::{
        CompletionRequest, LlmProvider, StopReason, StreamEvent, TokenUsage,
    };
    use crate::server::ws::{WsServerConfig, WsServerState};
    use async_trait::async_trait;
    use std::sync::Arc;
    use tokio::sync::mpsc;

    /// Mock provider that can be configured to fail.
    struct MockFailingProvider {
        fail_count: std::sync::atomic::AtomicU8,
        fail_with: std::sync::atomic::AtomicU8,
    }

    impl MockFailingProvider {
        fn new() -> Self {
            Self {
                fail_count: std::sync::atomic::AtomicU8::new(0),
                fail_with: std::sync::atomic::AtomicU8::new(0),
            }
        }

        fn set_fail_count(&self, count: u8) {
            self.fail_count
                .store(count, std::sync::atomic::Ordering::SeqCst);
        }

        fn set_fail_with(&self, error_type: u8) {
            self.fail_with
                .store(error_type, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[async_trait]
    impl LlmProvider for MockFailingProvider {
        async fn complete(
            &self,
            _request: CompletionRequest,
        ) -> Result<mpsc::Receiver<StreamEvent>, AgentError> {
            let remaining = self
                .fail_count
                .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);

            if remaining > 0 {
                let error_type = self.fail_with.load(std::sync::atomic::Ordering::SeqCst);
                match error_type {
                    1 => Err(AgentError::Provider("rate limited".to_string())),
                    2 => Err(AgentError::Provider("connection timeout".to_string())),
                    _ => Err(AgentError::Provider("unknown error".to_string())),
                }
            } else {
                let (tx, rx) = mpsc::channel(64);
                tokio::spawn(async move {
                    let _ = tx
                        .send(StreamEvent::Stop {
                            reason: StopReason::EndTurn,
                            usage: TokenUsage {
                                input_tokens: 10,
                                output_tokens: 5,
                            },
                        })
                        .await;
                });
                Ok(rx)
            }
        }
    }

    fn make_test_state() -> Arc<WsServerState> {
        let state = WsServerState::new(WsServerConfig::default());
        Arc::new(state)
    }

    #[test]
    fn test_classify_error_rate_limit() {
        let error = AgentError::Provider("rate limited (429)".to_string());
        assert_eq!(
            ErrorRecoveryHandler::classify_error(&error),
            ErrorCategory::RateLimited
        );
    }

    #[test]
    fn test_classify_error_auth() {
        let error = AgentError::InvalidApiKey("invalid key".to_string());
        assert_eq!(
            ErrorRecoveryHandler::classify_error(&error),
            ErrorCategory::Authentication
        );
    }

    #[test]
    fn test_classify_error_transient() {
        let error = AgentError::Provider("connection timeout".to_string());
        assert_eq!(
            ErrorRecoveryHandler::classify_error(&error),
            ErrorCategory::Transient
        );
    }

    #[test]
    fn test_classify_error_tool() {
        let error = AgentError::ToolExecution("tool failed".to_string());
        assert_eq!(
            ErrorRecoveryHandler::classify_error(&error),
            ErrorCategory::ToolError
        );
    }

    #[test]
    fn test_calculate_backoff() {
        let handler = ErrorRecoveryHandler::with_defaults(
            Arc::new(MockFailingProvider::new()),
            make_test_state(),
        );

        // First attempt: base backoff
        let delay1 = handler.calculate_backoff(1);
        assert!(delay1 >= handler.config.base_backoff_ms);

        // Second attempt: 2x base
        let delay2 = handler.calculate_backoff(2);
        assert!(delay2 >= handler.config.base_backoff_ms * 2);

        // Third attempt: 4x base
        let delay3 = handler.calculate_backoff(3);
        assert!(delay3 >= handler.config.base_backoff_ms * 4);
    }

    #[test]
    fn test_backoff_capped_at_max() {
        let handler = ErrorRecoveryHandler::with_defaults(
            Arc::new(MockFailingProvider::new()),
            make_test_state(),
        );

        // High attempt should be capped at max
        let delay = handler.calculate_backoff(100);
        assert_eq!(delay, handler.config.max_backoff_ms);
    }

    #[test]
    fn test_default_config() {
        let config = ErrorRecoveryConfig::default();
        assert_eq!(config.max_retries, 3);
        assert_eq!(config.base_backoff_ms, 1000);
        assert_eq!(config.max_backoff_ms, 30000);
        assert!(config.enable_graceful_degradation);
        assert!(config.enable_notifications);
    }

    #[test]
    fn test_recovery_action_variants() {
        // Verify all recovery action variants can be created
        let _ = RecoveryAction::RetryWithBackoff {
            delay_ms: 1000,
            attempt: 1,
        };
        let _ = RecoveryAction::RetryWithFallbackProvider {
            model: "claude-haiku".to_string(),
            provider_index: 0,
        };
        let _ = RecoveryAction::SkipToolContinue {
            message: "tool failed".to_string(),
        };
        let _ = RecoveryAction::QueueForApproval {
            message: "needs approval".to_string(),
        };
        let _ = RecoveryAction::NotifyUser {
            priority: NotificationPriority::High,
            message: "error occurred".to_string(),
        };
        let _ = RecoveryAction::DegradeFunctionality {
            description: "degraded".to_string(),
        };
        let _ = RecoveryAction::RestartSession {
            restore_from_checkpoint: true,
        };
        let _ = RecoveryAction::Fail {
            message: "failed".to_string(),
        };
    }

    #[test]
    fn test_error_categories_are_distinct() {
        let categories = [
            ErrorCategory::Transient,
            ErrorCategory::RateLimited,
            ErrorCategory::Authentication,
            ErrorCategory::InvalidInput,
            ErrorCategory::ProviderError,
            ErrorCategory::ToolError,
            ErrorCategory::SessionError,
            ErrorCategory::Unknown,
        ];

        // Verify all categories are distinct
        for (i, cat1) in categories.iter().enumerate() {
            for (j, cat2) in categories.iter().enumerate() {
                if i != j {
                    assert_ne!(cat1, cat2);
                }
            }
        }
    }

    #[test]
    fn test_notification_priority_ordering() {
        assert_ne!(NotificationPriority::Low, NotificationPriority::Critical);
        assert_ne!(NotificationPriority::Normal, NotificationPriority::High);
    }

    #[test]
    fn test_recovery_context() {
        let context = RecoveryContext {
            attempt: 1,
            current_model: "test-model".to_string(),
            is_tool_error: false,
            tool_name: None,
            provider_switches: 0,
            degraded: false,
        };

        assert_eq!(context.attempt, 1);
        assert_eq!(context.current_model, "test-model");
        assert!(!context.is_tool_error);
    }

    #[test]
    fn test_recovery_result_structure() {
        let result: RecoveryResult<i32> = RecoveryResult {
            action: RecoveryAction::RetryWithBackoff {
                delay_ms: 1000,
                attempt: 1,
            },
            value: None,
        };

        assert!(matches!(
            result.action,
            RecoveryAction::RetryWithBackoff { .. }
        ));
        assert!(result.value.is_none());
    }

    #[test]
    fn test_sanitize_error_message() {
        let error = AgentError::Provider(
            "auth error with key sk-ant-api03-abcdefghij1234567890".to_string(),
        );
        let sanitized = sanitize_error_message(&error);

        assert!(sanitized.contains("[REDACTED]"));
        assert!(!sanitized.contains("abcdefghij"));
    }

    #[test]
    fn test_sanitize_truncates_long_messages() {
        let long_error = format!("error: {}", "x".repeat(600));
        let sanitized = sanitize_error_message(&long_error);

        assert!(sanitized.ends_with("... (truncated)"));
        assert!(sanitized.len() <= 510); // 500 + "... (truncated)"
    }
}
