// Chat Panel - Agent conversation UI with message history
//
// Displays conversation between user and agent with:
// - Message history with timestamps
// - Tool execution display
// - Markdown rendering
// - Copy and retry actions

use leptos::prelude::*;
use uuid::Uuid;
use wasm_bindgen_futures::spawn_local;
use crate::ui::state::{use_notifications, NotificationKind};

/// Message role
#[derive(Debug, Clone, PartialEq)]
pub enum MessageRole {
    User,
    Assistant,
    System,
    Tool,
}

/// Message content
#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub id: String,
    pub role: MessageRole,
    pub content: String,
    pub timestamp: String,
    pub is_streaming: bool,
    pub tool_calls: Vec<ToolCall>,
    pub actions: Vec<MessageAction>,
}

/// Tool call in a message
#[derive(Debug, Clone)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
    pub status: ToolCallStatus,
}

/// Status of a tool call
#[derive(Debug, Clone, PartialEq)]
pub enum ToolCallStatus {
    Pending,
    InProgress,
    Completed,
    Failed(String),
}

/// Actions available on a message
#[derive(Debug, Clone)]
pub enum MessageAction {
    Copy,
    Retry,
    Edit,
    Delete,
}

/// Chat state
#[derive(Debug, Clone)]
pub struct ChatState {
    pub messages: Vec<ChatMessage>,
    pub is_loading: bool,
    pub can_send: bool,
}

impl Default for ChatState {
    fn default() -> Self {
        Self {
            messages: Vec::new(),
            is_loading: false,
            can_send: true,
        }
    }
}

/// Chat panel props
#[component]
pub fn ChatPanel(
    agent_id: String,
    agent_name: String,
    messages: ReadSignal<Vec<ChatMessage>>,
    on_send: Callback<String>,
    on_retry: Callback<String>,
    on_cancel: Callback<()>,
) -> impl IntoView {
    let notify = use_notifications();
    let (draft, set_draft) = create_signal(String::new());
    let input_ref = leptos::use_node_ref();
    let scroll_ref = leptos::use_node_ref();

    let on_send_click = move |_| {
        let content = draft.get().trim().to_string();
        if content.is_empty() {
            return;
        }
        on_send(content.clone());
        set_draft.set(String::new());
    };

    let on_keydown = move |e: web_sys::KeyboardEvent| {
        if e.key() == "Enter" && !e.shift_key() {
            e.prevent_default();
            on_send_click(());
        }
    };

    let on_copy = move |content: String| {
        let _ = window().navigator().clipboard().write_text(&content);
        notify("Copied to clipboard".to_string(), NotificationKind::Success);
    };

    // Auto-scroll to bottom when messages change
    let _ = move || {
        if !messages.get().is_empty() {
            spawn_local(async move {
                if let Some(el) = scroll_ref.get() {
                    let _ = el.scroll_into_view_with_behavior(web_sys::ScrollBehavior::Smooth);
                }
            });
        }
    };

    view! {
        <div class="chat-panel">
            // Header
            <div class="chat-header">
                <div class="chat-header-info">
                    <h2 class="chat-title">{agent_name}</h2>
                    <span class="chat-agent-id">{agent_id}</span>
                </div>
                <div class="chat-actions">
                    <button class="chat-action-btn" title="Clear chat">
                        "🗑️"
                    </button>
                </div>
            </div>

            // Messages
            <div class="chat-messages" ref=scroll_ref>
                {move || {
                    if messages.get().is_empty() {
                        view! {
                            <div class="chat-empty">
                                <div class="chat-empty-icon">"💬"</div>
                                <h3>{"Start a conversation"}</h3>
                                <p>{"Send a message to begin chatting with " {agent_name}}</p>
                            </div>
                        }
                    } else {
                        messages.get().iter().map(|msg| {
                            view! {
                                <ChatMessageComponent
                                    message={msg.clone()}
                                    on_copy=move |_| on_copy(msg.content.clone())
                                    on_retry=move |_| on_retry(msg.id.clone())
                                />
                            }
                        }).collect::<Vec<_>>()
                    }
                }}

                // Streaming indicator
                <div class="chat-streaming-indicator" class:hidden=|| true>
                    <span class="streaming-dot"></span>
                    <span class="streaming-text">{"Thinking..."}</span>
                </div>
            </div>

            // Input area
            <div class="chat-input-container">
                <textarea
                    ref=input_ref
                    class="chat-input"
                    placeholder={"Message " {agent_name} "..."}
                    prop:value={draft.get()}
                    on:input=move |e| set_draft.set(event_target_value(&e))
                    on:keydown=on_keydown
                    disabled=false
                />
                <div class="chat-input-actions">
                    <span class="input-hint">"Enter to send, Shift+Enter for new line"</span>
                    <button
                        class="chat-send-btn"
                        disabled={draft.get().trim().is_empty()}
                        on:click=on_send_click
                    >
                        <span class="send-icon">"➤"</span>
                    </button>
                </div>
            </div>
        </div>
    }
}

/// Single chat message component
#[component]
pub fn ChatMessageComponent(
    message: ChatMessage,
    on_copy: Callback<()>,
    on_retry: Callback<()>,
) -> impl IntoView {
    let get_role_class = move || -> String {
        match message.role {
            MessageRole::User => "message-user",
            MessageRole::Assistant => "message-assistant",
            MessageRole::System => "message-system",
            MessageRole::Tool => "message-tool",
        }.to_string()
    };

    let format_timestamp = move |ts: &str| -> String {
        // Simple time formatting
        ts.split('T').next()
            .unwrap_or(ts)
            .to_string()
    };

    let is_tool_message = message.role == MessageRole::Tool || !message.tool_calls.is_empty();

    view! {
        <div class=format!("chat-message {}", get_role_class())>
            <div class="message-header">
                <span class="message-role">
                    {match message.role {
                        MessageRole::User => "You",
                        MessageRole::Assistant => &format!("🤖 {}", message.role.to_string()),
                        MessageRole::System => "System",
                        MessageRole::Tool => "Tool",
                    }}
                </span>
                <span class="message-time">{format_timestamp(&message.timestamp)}</span>
                <div class="message-actions">
                    <button class="message-action" title="Copy" on:click=move |_| on_copy(()))>
                        "📋"
                    </button>
                    {if message.role == MessageRole::User {
                        view! {
                            <button class="message-action" title="Retry" on:click=move |_| on_retry(()))>
                                "🔄"
                            </button>
                        }
                    }}
                </div>
            </div>

            <div class="message-content">
                {if is_tool_message {
                    view! {
                        <div class="message-tool">
                            {message.content}
                        </div>
                        {message.tool_calls.iter().map(|tool| {
                            view! {
                                <div class="tool-call">
                                    <div class="tool-call-header">
                                        <span class="tool-name">{&tool.name}</span>
                                        <span class=format!("tool-status {}", match tool.status {
                                            ToolCallStatus::Pending => "status-pending",
                                            ToolCallStatus::InProgress => "status-progress",
                                            ToolCallStatus::Completed => "status-completed",
                                            ToolCallStatus::Failed(_) => "status-failed",
                                        })}>
                                            {match tool.status {
                                                ToolCallStatus::Pending => "Pending",
                                                ToolCallStatus::InProgress => "Running...",
                                                ToolCallStatus::Completed => "Done",
                                                ToolCallStatus::Failed(e) => e.as_str(),
                                            }}
                                        </span>
                                    </div>
                                    {if !tool.arguments.is_empty() {
                                        view! {
                                            <pre class="tool-args">{&tool.arguments}</pre>
                                        }
                                    }}
                                </div>
                            }
                        }).collect::<Vec<_>>()}
                    }
                } else {
                    view! {
                        <div class="message-text">
                            {&message.content}
                        </div>
                    }
                }}
            </div>

            {if message.is_streaming {
                view! {
                    <div class="message-streaming">
                        <span class="cursor"></span>
                    </div>
                }
            }}
        </div>
    }
}

// Helper to convert role to string
impl std::fmt::Display for MessageRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MessageRole::User => write!(f, "You"),
            MessageRole::Assistant => write!(f, "Assistant"),
            MessageRole::System => write!(f, "System"),
            MessageRole::Tool => write!(f, "Tool"),
        }
    }
}

/// Hook for chat functionality
#[hook]
pub fn use_chat(agent_id: String) -> (
    ReadSignal<Vec<ChatMessage>>,
    WriteSignal<String>,
    Callback<String>,
    Callback<()>,
) {
    let (messages, set_messages) = create_signal(Vec::<ChatMessage>::new());
    let (is_loading, set_is_loading) = create_signal(false);
    let (draft, set_draft) = create_signal(String::new());

    let notify = use_notifications();

    let send_message = move |content: String| {
        let agent_id_clone = agent_id.clone();

        // Add user message
        let user_msg = ChatMessage {
            id: Uuid::new_v4().to_string(),
            role: MessageRole::User,
            content,
            timestamp: chrono::Utc::now().to_rfc3339(),
            is_streaming: false,
            tool_calls: Vec::new(),
            actions: vec![MessageAction::Copy, MessageAction::Retry],
        };

        set_messages.update(|msgs| msgs.push(user_msg.clone()));
        set_is_loading.set(true);

        // In real implementation, this would send via WebSocket
        // For now, simulate response
        spawn_local(async move {
            // Simulate API call
            let timeout = gloo_timers::callback::Timeout::new(1000, move || {
                let assistant_msg = ChatMessage {
                    id: Uuid::new_v4().to_string(),
                    role: MessageRole::Assistant,
                    content: format!("I received your message: \"{}\"", user_msg.content),
                    timestamp: chrono::Utc::now().to_rfc3339(),
                    is_streaming: false,
                    tool_calls: Vec::new(),
                    actions: vec![MessageAction::Copy],
                };

                set_messages.update(|msgs| msgs.push(assistant_msg));
                set_is_loading.set(false);
            });
            timeout.forget();
        });
    };

    let cancel = move || {
        set_is_loading.set(false);
    };

    (messages, set_draft, send_message, cancel)
}
