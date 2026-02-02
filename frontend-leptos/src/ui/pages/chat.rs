//! Chat Page - Real-time messaging interface
//!
//! Port of OpenClaw's chat-view to Leptos

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;
use crate::ui::state::use_app_state;
use crate::ui::types::{ChatMessage, ChatQueueItem, ToolCall, ToolCallStatus, MessageRole};

#[component]
pub fn ChatPage() -> impl IntoView {
    let app_state = use_app_state();

    // State
    let (messages, set_messages) = create_signal::<Vec<ChatMessage>>(Vec::new());
    let (input_text, set_input_text) = create_signal(String::new());
    let (is_loading, set_is_loading) = create_signal(false);
    let (queue, set_queue) = create_signal::<Vec<ChatQueueItem>>(Vec::new());

    // Load messages on mount
    create_effect(move |_| {
        // This would fetch messages from the API
        leptos::logging::log!("Loading chat messages");
    });

    // Handle send message - use simple callback instead of create_action
    let send_message_callback = move |text: String| {
        let text = text.clone();
        spawn_local(async move {
            set_is_loading.set(true);
            // Send message to API
            leptos::logging::log!("Sending message: {}", text);
            // Simulate response using gloo timer
            gloo_timers::future::TimeoutFuture::new(1000).await;
            set_is_loading.set(false);
        });
    };

    view! {
        <div class="chat-page">
            <div class="chat-header">
                <h2>"Chat"</h2>
                <div class="chat-actions">
                    <button on:click=move |_| {
                        let text = input_text.get();
                        if !text.is_empty() {
                            send_message_callback(text.clone());
                            set_input_text.set(String::new());
                        }
                    }>
                        "Send"
                    </button>
                </div>
            </div>

            <div class="chat-messages">
                {move || messages.get().into_iter().map(|msg| view! {
                    <div class={format!("chat-message {}", msg.role.to_string())}>
                        <div class="message-header">
                            <span class="message-role">{msg.role.to_string()}</span>
                            <span class="message-time">{msg.timestamp}</span>
                        </div>
                        <div class="message-content">
                            {msg.content}
                        </div>
                        {(!msg.tool_calls.is_empty()).then(|| view! {
                            <div class="tool-calls">
                                {msg.tool_calls.iter().map(|tool| {
                                    let tool_name = tool.name.clone();
                                    view! {
                                        <div class="tool-call">
                                            <span class="tool-name">{tool_name}</span>
                                            <span class="tool-status">{tool.status.to_string()}</span>
                                        </div>
                                    }
                                }).collect::<Vec<_>>()}
                            </div>
                        })}
                    </div>
                }).collect::<Vec<_>>()}
            </div>

            <div class="chat-input">
                <textarea
                    prop:value=input_text.get()
                    on:input=move |e| {
                        set_input_text.set(event_target_value(&e));
                    }
                    placeholder="Type your message..."
                    rows=3
                />
                <button
                    disabled=is_loading.get()
                    on:click=move |_| {
                        let text = input_text.get();
                        if !text.is_empty() {
                            send_message_callback(text.clone());
                            set_input_text.set(String::new());
                        }
                    }
                >
                    {move || if is_loading.get() {
                        view! { "Sending..." }.into_view()
                    } else {
                        view! { "Send" }.into_view()
                    }}
                </button>
            </div>

            {move || if !queue.get().is_empty() {
                view! {
                    <div class="message-queue">
                        <h3>"Pending Messages"</h3>
                        {queue.with(|q| q.iter().map(|item| view! {
                            <div class="queue-item">
                                <span>{item.content.clone()}</span>
                            </div>
                        }).collect::<Vec<_>>())}
                    </div>
                }.into_any()
            } else {
                view! { <div></div> }.into_any()
            }}
        </div>
    }
}

// Helper to convert MessageRole to string
impl ToString for MessageRole {
    fn to_string(&self) -> String {
        match self {
            MessageRole::User => "user",
            MessageRole::Assistant => "assistant",
            MessageRole::System => "system",
            MessageRole::Tool => "tool",
        }.to_string()
    }
}

impl ToString for ToolCallStatus {
    fn to_string(&self) -> String {
        match self {
            ToolCallStatus::Pending => "pending",
            ToolCallStatus::InProgress => "in_progress",
            ToolCallStatus::Completed => "completed",
            ToolCallStatus::Failed(_) => "failed",
        }.to_string()
    }
}
