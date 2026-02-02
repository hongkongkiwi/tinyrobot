//! Server module
//!
//! HTTP and WebSocket servers with real handlers.

pub mod bind;
pub mod control;
pub mod csrf;
pub mod headers;
pub mod http;
pub mod openai;
pub mod ratelimit;
pub mod streaming;
pub mod tls;
pub mod ws;

// Re-export key types
pub use control::{
    channels_handler, config_handler, status_handler, ChannelStatusItem, ChannelsStatusResponse,
    ConfigUpdateRequest, ConfigUpdateResponse, ControlError, ControlState, GatewayStatusResponse,
    RuntimeInfo,
};
pub use openai::{
    chat_completions_handler, responses_handler, ChatChoice, ChatCompletionChunk,
    ChatCompletionResponse, ChatCompletionsRequest, ChatContent, ChatMessage, ChatUsage,
    ChunkChoice, ChunkDelta, ContentPart, OpenAiError, OpenAiState, ResponsesRequest,
    ResponsesResponse,
};
pub use streaming::{
    byte_stream, json_lines_stream, progress_stream_simple, sse_events_stream, sse_json_stream,
    sse_stream, text_stream, ProgressUpdate, StreamingConfig, StreamingError,
    StreamingResponseBuilder,
};
// Re-export net streaming types for convenience (avoiding duplicates with streaming module)
pub use crate::net::streaming::{
    ChunkBuilder, MpscStream, MpscStreamSender, StreamConfig, StreamItem, StreamMetrics,
    StreamReceiver, StreamSender,
};
