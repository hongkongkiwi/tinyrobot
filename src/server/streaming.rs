//! HTTP Streaming Response Support
//!
//! Provides streaming response helpers for the HTTP server including:
//! - SSE (Server-Sent Events) response builders
//! - Chunked transfer encoding responses
//! - Progress streaming utilities
//!
//! This module integrates with `crate::net::streaming` to provide
//! a clean API for streaming HTTP responses.

use axum::{
    body::{Body, Bytes},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
};
use futures_util::Stream;
use serde::Serialize;
use std::convert::Infallible;

// SseEvent is re-exported from net::streaming below

/// SSE content type
pub const SSE_CONTENT_TYPE: &str = "text/event-stream; charset=utf-8";

/// Create an SSE response with a stream of string events.
///
/// Each string yielded by the stream should already be in valid SSE format
/// (e.g., "data: hello\n\n").
///
/// # Example
/// ```rust
/// use axum::response::IntoResponse;
///
/// async fn sse_handler() -> impl IntoResponse {
///     let stream = async_stream::stream! {
///         yield "data: hello\n\n".to_string();
///         yield "data: world\n\n".to_string();
///     };
///
///     use crate::server::streaming::sse_stream;
///     sse_stream(stream)
/// }
/// ```
pub fn sse_stream<S>(stream: S) -> impl IntoResponse
where
    S: Stream<Item = String> + Send + 'static,
{
    let stream = async_stream::stream! {
        for await item in stream {
            yield Ok::<_, Infallible>(item.into_bytes());
        }
        yield Ok::<_, Infallible>(b"data: [DONE]\n\n".to_vec());
    };

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, SSE_CONTENT_TYPE),
            (header::CACHE_CONTROL, "no-cache"),
            (header::CONNECTION, "keep-alive"),
        ],
        Body::from_stream(stream),
    )
}

/// Create an SSE response with a stream of SSE events.
///
/// # Example
/// ```rust
/// use crate::net::SseEvent;
/// use axum::response::IntoResponse;
///
/// async fn sse_handler() -> impl IntoResponse {
///     let stream = async_stream::stream! {
///         yield SseEvent::data("hello");
///         yield SseEvent::data("world");
///     };
///
///     use crate::server::streaming::sse_events_stream;
///     sse_events_stream(stream)
/// }
/// ```
pub fn sse_events_stream<S>(stream: S) -> impl IntoResponse
where
    S: Stream<Item = SseEvent> + Send + 'static,
{
    let stream = async_stream::stream! {
        for await event in stream {
            yield Ok::<_, Infallible>(event.to_sse_string());
        }
        yield Ok::<_, Infallible>("data: [DONE]\n\n".to_string());
    };

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, SSE_CONTENT_TYPE),
            (header::CACHE_CONTROL, "no-cache"),
            (header::CONNECTION, "keep-alive"),
        ],
        Body::from_stream(stream),
    )
}

/// Create an SSE response that yields JSON-serialized data events.
///
/// This is a convenience function that serializes the provided data
/// and wraps it in SSE format.
pub fn sse_json_stream<T, S>(stream: S) -> impl IntoResponse
where
    T: Serialize + Send + Sync,
    S: Stream<Item = T> + Send + Sync + 'static,
{
    let stream = async_stream::stream! {
        for await item in stream {
            let data = match serde_json::to_string(&item) {
                Ok(s) => s,
                Err(e) => {
                    tracing::error!("Failed to serialize SSE data: {}", e);
                    continue;
                }
            };
            yield Ok::<_, Infallible>(format!("data: {}\n\n", data));
        }
        yield Ok::<_, Infallible>("data: [DONE]\n\n".to_string());
    };

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, SSE_CONTENT_TYPE),
            (header::CACHE_CONTROL, "no-cache"),
            (header::CONNECTION, "keep-alive"),
        ],
        Body::from_stream(stream),
    )
}

/// Create a JSON lines (NDJSON) streaming response.
///
/// Each item is serialized as JSON and followed by a newline.
/// Useful for server-sent events where clients want raw JSON lines.
pub fn json_lines_stream<T, S>(stream: S) -> impl IntoResponse
where
    T: Serialize + Send + Sync,
    S: Stream<Item = T> + Send + Sync + 'static,
{
    let stream = async_stream::stream! {
        for await item in stream {
            let json = match serde_json::to_string(&item) {
                Ok(s) => s,
                Err(e) => {
                    tracing::error!("Failed to serialize JSON line: {}", e);
                    continue;
                }
            };
            yield Ok::<_, Infallible>(json + "\n");
        }
    };

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/x-ndjson; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
            (header::CONNECTION, "keep-alive"),
        ],
        Body::from_stream(stream),
    )
}

/// Create a text streaming response with chunked transfer encoding.
///
/// # Example
/// ```rust
/// use futures_util::Stream;
/// use tokio::time::{interval, Duration};
///
/// async fn progress_handler() -> impl IntoResponse {
///     let stream = async_stream::stream! {
///         for i in 0..=100 {
///             yield format!("Progress: {}%\n", i);
///             tokio::time::sleep(Duration::from_millis(100)).await;
///         }
///     };
///
///     use crate::server::streaming::text_stream;
///     text_stream(stream)
/// }
/// ```
pub fn text_stream<S>(stream: S) -> impl IntoResponse
where
    S: Stream<Item = String> + Send + 'static,
{
    let stream = async_stream::stream! {
        for await item in stream {
            yield Ok::<_, Infallible>(item);
        }
    };

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
            (header::CONNECTION, "keep-alive"),
        ],
        Body::from_stream(stream),
    )
}

/// Create a byte streaming response.
///
/// Useful for streaming binary data like files or images.
pub fn byte_stream<S>(stream: S) -> impl IntoResponse
where
    S: Stream<Item = Vec<u8>> + Send + 'static,
{
    let stream = async_stream::stream! {
        for await item in stream {
            yield Ok::<_, Infallible>(item.into_boxed_slice());
        }
    };

    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-cache"),
            (header::CONNECTION, "keep-alive"),
        ],
        Body::from_stream(stream),
    )
}

/// Progress update structure for streaming progress to clients.
#[derive(Debug, Clone, Serialize)]
pub struct ProgressUpdate<T = ()> {
    /// Current progress (0-100)
    pub progress: u8,
    /// Current step/message
    pub message: Option<String>,
    /// Stage of operation
    pub stage: Option<String>,
    /// Current item index (if processing a list)
    pub current: Option<u64>,
    /// Total items (if processing a list)
    pub total: Option<u64>,
    /// Additional data payload
    pub data: Option<T>,
    /// Timestamp
    pub timestamp: i64,
}

impl<T> ProgressUpdate<T> {
    /// Create a new progress update.
    pub fn new(progress: u8) -> Self {
        Self {
            progress,
            message: None,
            stage: None,
            current: None,
            total: None,
            data: None,
            timestamp: chrono::Utc::now().timestamp(),
        }
    }

    /// Set the progress message.
    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    /// Set the progress stage.
    pub fn stage(mut self, stage: impl Into<String>) -> Self {
        self.stage = Some(stage.into());
        self
    }

    /// Set current/total progress.
    pub fn items(mut self, current: u64, total: u64) -> Self {
        self.current = Some(current);
        self.total = Some(total);
        self
    }

    /// Set additional data payload.
    pub fn data(mut self, data: T) -> Self {
        self.data = Some(data);
        self
    }
}

/// Create a streaming response that yields progress updates.
///
/// The stream function should yield `ProgressUpdate` items.
pub fn progress_stream_simple<T, S>(stream: S) -> impl IntoResponse
where
    T: Serialize + Send + Sync,
    S: Stream<Item = ProgressUpdate<T>> + Send + Sync + 'static,
{
    let stream = async_stream::stream! {
        for await update in stream {
            let json = match serde_json::to_string(&update) {
                Ok(s) => s,
                Err(e) => {
                    tracing::error!("Failed to serialize progress update: {}", e);
                    continue;
                }
            };
            yield Ok::<_, Infallible>(format!("data: {}\n\n", json));
        }
        yield Ok::<_, Infallible>("data: [DONE]\n\n".to_string());
    };

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, SSE_CONTENT_TYPE),
            (header::CACHE_CONTROL, "no-cache"),
            (header::CONNECTION, "keep-alive"),
        ],
        Body::from_stream(stream),
    )
}

/// Streaming response configuration.
#[derive(Debug, Clone)]
pub struct StreamingConfig {
    /// Content type for the response
    pub content_type: String,
    /// Cache control header value
    pub cache_control: Option<String>,
    /// Keep-alive interval in seconds (None to disable heartbeat)
    pub keepalive_interval: Option<u64>,
}

impl Default for StreamingConfig {
    fn default() -> Self {
        Self {
            content_type: "text/plain; charset=utf-8".to_string(),
            cache_control: Some("no-cache".to_string()),
            keepalive_interval: Some(30),
        }
    }
}

/// Builder for creating streaming HTTP responses.
#[derive(Debug)]
pub struct StreamingResponseBuilder {
    config: StreamingConfig,
    headers: HeaderMap,
}

impl Default for StreamingResponseBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamingResponseBuilder {
    /// Create a new builder with default settings.
    pub fn new() -> Self {
        let mut headers = HeaderMap::new();
        headers.insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
        headers.insert(header::CONNECTION, "keep-alive".parse().unwrap());

        Self {
            config: StreamingConfig::default(),
            headers,
        }
    }

    /// Set the content type.
    pub fn content_type(mut self, content_type: impl Into<String>) -> Self {
        self.config.content_type = content_type.into();
        self
    }

    /// Set cache control header.
    pub fn cache_control(mut self, value: impl Into<String>) -> Self {
        self.config.cache_control = Some(value.into());
        self
    }

    /// Disable cache control header.
    pub fn no_cache_control(mut self) -> Self {
        self.config.cache_control = None;
        self
    }

    /// Set keep-alive heartbeat interval in seconds.
    pub fn keepalive_interval(mut self, seconds: Option<u64>) -> Self {
        self.config.keepalive_interval = seconds;
        self
    }

    /// Add a custom header.
    pub fn header(mut self, name: header::HeaderName, value: impl Into<String>) -> Self {
        self.headers.insert(name, value.into().parse().unwrap());
        self
    }

    /// Build a streaming response from a string stream.
    pub fn text_stream<S>(self, stream: S) -> impl IntoResponse
    where
        S: Stream<Item = String> + Send + 'static,
    {
        let mut headers = self.headers;
        headers.insert(
            header::CONTENT_TYPE,
            self.config.content_type.parse().unwrap(),
        );

        let stream = async_stream::stream! {
            for await item in stream {
                yield Ok::<_, Infallible>(item);
            }
        };

        (StatusCode::OK, headers, Body::from_stream(stream))
    }

    /// Build a streaming response from a byte stream.
    pub fn byte_stream<S>(self, stream: S) -> impl IntoResponse
    where
        S: Stream<Item = Vec<u8>> + Send + 'static,
    {
        let mut headers = self.headers;
        headers.insert(
            header::CONTENT_TYPE,
            self.config.content_type.parse().unwrap(),
        );

        let stream = async_stream::stream! {
            for await item in stream {
                yield Ok::<_, Infallible>(item.into_boxed_slice());
            }
        };

        (StatusCode::OK, headers, Body::from_stream(stream))
    }
}

/// Error types for streaming operations.
#[derive(Debug, thiserror::Error)]
pub enum StreamingError {
    /// Stream was cancelled
    #[error("stream was cancelled")]
    Cancelled,
    /// Stream producer died unexpectedly
    #[error("stream producer died")]
    ProducerGone,
    /// Serialization error
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

// Re-export from net::streaming for convenience
pub use crate::net::streaming::{
    ChunkBuilder, MpscStream, MpscStreamSender, SseEvent, StreamConfig, StreamItem, StreamMetrics,
    StreamReceiver, StreamSender,
};

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use futures_util::StreamExt;
    use tower::ServiceExt;

    /// Helper to collect body bytes from a Body stream
    async fn collect_body_bytes(body: Body) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(chunk) => bytes.extend_from_slice(&chunk),
                Err(_) => break,
            }
        }
        bytes
    }

    #[tokio::test]
    async fn test_sse_stream_response() {
        let stream = async_stream::stream! {
            yield "data: hello\n\n".to_string();
            yield "data: world\n\n".to_string();
        };

        let response = sse_stream(stream);

        // Convert to axum response
        let (parts, body) = response.into_response().into_parts();
        assert_eq!(parts.status, StatusCode::OK);
        assert_eq!(
            parts.headers.get(header::CONTENT_TYPE).unwrap(),
            SSE_CONTENT_TYPE
        );

        // Collect body
        let bytes = collect_body_bytes(body).await;
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains("data: hello"));
        assert!(text.contains("data: world"));
    }

    #[tokio::test]
    async fn test_sse_events_stream() {
        let stream = async_stream::stream! {
            yield SseEvent::data("hello");
            yield SseEvent::event("update", r#"{"status":"ok"}"#);
        };

        let response = sse_events_stream(stream);

        let (parts, body) = response.into_response().into_parts();
        assert_eq!(parts.status, StatusCode::OK);

        let bytes = collect_body_bytes(body).await;
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains("data: hello"));
        assert!(text.contains(r#"event: update"#));
    }

    #[tokio::test]
    async fn test_sse_json_stream() {
        #[derive(Serialize)]
        struct MyEvent {
            message: String,
            value: i32,
        }

        let stream = async_stream::stream! {
            yield MyEvent { message: "hello".to_string(), value: 1 };
            yield MyEvent { message: "world".to_string(), value: 2 };
        };

        let response = sse_json_stream(stream);

        let (parts, body) = response.into_response().into_parts();
        assert_eq!(parts.status, StatusCode::OK);

        let bytes = collect_body_bytes(body).await;
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains(r#"data: {"message":"hello""#));
        assert!(text.contains(r#"data: {"message":"world""#));
    }

    #[tokio::test]
    async fn test_progress_update() {
        let update: ProgressUpdate<()> = ProgressUpdate::new(50)
            .message("Processing item 5 of 10")
            .stage("processing")
            .items(5, 10);

        // Test serialization
        let json = serde_json::to_string(&update).unwrap();
        assert!(json.contains(r#""progress":50"#));
        assert!(json.contains(r#""message":"Processing item 5 of 10""#));
        assert!(json.contains(r#""stage":"processing""#));
        assert!(json.contains(r#""current":5"#));
        assert!(json.contains(r#""total":10"#));

        // Verify all fields
        assert_eq!(update.progress, 50);
        assert_eq!(update.message, Some("Processing item 5 of 10".to_string()));
        assert_eq!(update.stage, Some("processing".to_string()));
        assert_eq!(update.current, Some(5));
        assert_eq!(update.total, Some(10));
    }

    #[tokio::test]
    async fn test_json_lines_stream() {
        #[derive(Serialize)]
        struct LogEntry {
            level: String,
            message: String,
        }

        let stream = async_stream::stream! {
            yield LogEntry {
                level: "info".to_string(),
                message: "started".to_string(),
            };
            yield LogEntry {
                level: "warn".to_string(),
                message: "something".to_string(),
            };
        };

        let response = json_lines_stream(stream);

        let (parts, body) = response.into_response().into_parts();
        assert_eq!(
            parts.headers.get(header::CONTENT_TYPE).unwrap(),
            "application/x-ndjson; charset=utf-8"
        );

        let bytes = collect_body_bytes(body).await;
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains(r#"{"level":"info"}"#));
        assert!(text.contains(r#"{"level":"warn"}"#));
        // Each line should end with newline
        assert!(text.contains('\n'));
    }

    #[tokio::test]
    async fn test_streaming_builder() {
        let stream = async_stream::stream! {
            yield b"chunk1".to_vec();
            yield b"chunk2".to_vec();
        };

        let response = StreamingResponseBuilder::new()
            .content_type("application/octet-stream")
            .header("x-custom".parse().unwrap(), "value")
            .byte_stream(stream);

        let (parts, _) = response.into_response().into_parts();
        assert_eq!(parts.status, StatusCode::OK);
        assert_eq!(
            parts.headers.get(header::CONTENT_TYPE).unwrap(),
            "application/octet-stream"
        );
        assert_eq!(parts.headers.get("x-custom").unwrap(), "value");
    }
}
