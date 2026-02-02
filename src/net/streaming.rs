//! Streaming HTTP Response Support
//!
//! Provides streaming response capabilities for:
//! - Server-Sent Events (SSE)
//! - Chunked transfer encoding
//! - WebSocket upgrade handling
//! - Real-time data streaming

use futures_util::Stream;
use serde::{Deserialize, Serialize};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::SendError;
use tokio::sync::mpsc;
use tokio::time::{Duration, Instant};
use tracing::{debug, error, info};

/// Stream item wrapper
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum StreamItem<T> {
    /// Data payload
    Data(T),
    /// Heartbeat/keep-alive
    Heartbeat,
    /// Error occurred
    Error(String),
    /// Stream completed
    Complete,
}

/// SSE event
#[derive(Debug, Clone)]
pub struct SseEvent {
    /// Event type
    pub event_type: String,
    /// Event data
    pub data: String,
    /// Event ID
    pub id: Option<String>,
    /// Retry interval (ms)
    pub retry: Option<u64>,
    /// Comment (for keep-alive)
    pub comment: Option<String>,
}

impl SseEvent {
    /// Create a data event
    pub fn data(data: impl Into<String>) -> Self {
        Self {
            event_type: "message".to_string(),
            data: data.into(),
            id: None,
            retry: None,
            comment: None,
        }
    }

    /// Create a custom event
    pub fn event(event_type: impl Into<String>, data: impl Into<String>) -> Self {
        Self {
            event_type: event_type.into(),
            data: data.into(),
            id: None,
            retry: None,
            comment: None,
        }
    }

    /// Format as SSE string
    pub fn to_sse_string(&self) -> String {
        let mut output = String::new();

        if let Some(comment) = &self.comment {
            output.push(':');
            output.push_str(comment);
            output.push_str("\n");
        }

        if !self.event_type.is_empty() && self.event_type != "message" {
            output.push_str("event: ");
            output.push_str(&self.event_type);
            output.push_str("\n");
        }

        for line in self.data.lines() {
            output.push_str("data: ");
            output.push_str(line);
            output.push_str("\n");
        }

        if let Some(id) = &self.id {
            output.push_str("id: ");
            output.push_str(id);
            output.push_str("\n");
        }

        if let Some(retry) = &self.retry {
            output.push_str("retry: ");
            output.push_str(&retry.to_string());
            output.push_str("\n");
        }

        output.push_str("\n");
        output
    }
}

/// Stream configuration
#[derive(Debug, Clone)]
pub struct StreamConfig {
    /// Heartbeat interval (None to disable)
    pub heartbeat_interval: Option<Duration>,
    /// Maximum buffer size
    pub max_buffer_size: usize,
    /// Enable compression
    pub enable_compression: bool,
    /// Idle timeout
    pub idle_timeout: Duration,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            heartbeat_interval: Some(Duration::from_secs(30)),
            max_buffer_size: 1000,
            enable_compression: true,
            idle_timeout: Duration::from_secs(300),
        }
    }
}

/// Broadcast stream sender
#[derive(Debug, Clone)]
pub struct StreamSender<T> {
    tx: broadcast::Sender<StreamItem<T>>,
    config: StreamConfig,
}

impl<T: Clone + Send + 'static> StreamSender<T> {
    /// Create a new stream sender
    pub fn new(config: Option<StreamConfig>) -> (Self, StreamReceiver<T>) {
        let config = config.unwrap_or_default();
        let (tx, rx) = broadcast::channel(config.max_buffer_size);
        let sender = Self {
            tx,
            config: config.clone(),
        };
        let receiver = StreamReceiver::new(rx, config);
        (sender, receiver)
    }

    /// Send data
    pub fn send(&self, data: T) -> Result<usize, SendError<StreamItem<T>>> {
        self.tx.send(StreamItem::Data(data))
    }

    /// Send heartbeat
    pub fn heartbeat(&self) -> Result<usize, SendError<StreamItem<T>>> {
        self.tx.send(StreamItem::Heartbeat)
    }

    /// Send error
    pub fn send_error(&self, error: impl Into<String>) -> Result<usize, SendError<StreamItem<T>>> {
        self.tx.send(StreamItem::Error(error.into()))
    }

    /// Complete the stream
    pub fn complete(&self) -> Result<usize, SendError<StreamItem<T>>> {
        self.tx.send(StreamItem::Complete)
    }

    /// Get subscriber count
    pub fn subscriber_count(&self) -> usize {
        self.tx.receiver_count()
    }
}

/// Stream receiver
#[derive(Debug)]
pub struct StreamReceiver<T> {
    rx: broadcast::Receiver<StreamItem<T>>,
    config: StreamConfig,
    last_activity: Instant,
}

impl<T: Clone + Send + 'static> StreamReceiver<T> {
    /// Create a new receiver
    pub fn new(rx: broadcast::Receiver<StreamItem<T>>, config: StreamConfig) -> Self {
        Self {
            rx,
            config,
            last_activity: Instant::now(),
        }
    }

    /// Check if idle
    pub fn is_idle(&self) -> bool {
        Instant::now().duration_since(self.last_activity) > self.config.idle_timeout
    }

    /// Update activity timestamp
    pub fn update_activity(&mut self) {
        self.last_activity = Instant::now();
    }
}

impl<T: Clone + Send + 'static> Stream for StreamReceiver<T> {
    type Item = StreamItem<T>;

    fn poll_next(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match self.rx.try_recv() {
            Ok(item) => {
                self.update_activity();
                Poll::Ready(Some(item))
            }
            Err(broadcast::error::TryRecvError::Empty) => Poll::Pending,
            Err(broadcast::error::TryRecvError::Closed) => Poll::Ready(None),
            Err(broadcast::error::TryRecvError::Lagged(_)) => {
                // If we're behind, just skip to latest
                match self.rx.try_recv() {
                    Ok(item) => {
                        self.update_activity();
                        Poll::Ready(Some(item))
                    }
                    _ => Poll::Ready(None),
                }
            }
        }
    }
}

/// MPSC stream for one-to-one streaming
#[derive(Debug)]
pub struct MpscStream<T> {
    rx: mpsc::Receiver<StreamItem<T>>,
    config: StreamConfig,
}

impl<T: Clone + Send + 'static> MpscStream<T> {
    /// Create a new MPSC stream
    pub fn new(buffer_size: usize) -> (MpscStreamSender<T>, Self) {
        let (tx, rx) = mpsc::channel(buffer_size);
        let sender = MpscStreamSender { tx };
        let stream = Self {
            rx,
            config: StreamConfig::default(),
        };
        (sender, stream)
    }
}

impl<T: Clone + Send + 'static> Stream for MpscStream<T> {
    type Item = StreamItem<T>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.rx).poll_recv(cx)
    }
}

/// Sender for MPSC stream
#[derive(Debug, Clone)]
pub struct MpscStreamSender<T> {
    tx: mpsc::Sender<StreamItem<T>>,
}

impl<T: Clone + Send + 'static> MpscStreamSender<T> {
    /// Send data
    pub async fn send(&self, data: T) -> Result<(), mpsc::error::SendError<StreamItem<T>>> {
        self.tx.send(StreamItem::Data(data)).await
    }

    /// Send heartbeat
    pub async fn heartbeat(&self) -> Result<(), mpsc::error::SendError<StreamItem<T>>> {
        self.tx.send(StreamItem::Heartbeat).await
    }

    /// Send error
    pub async fn send_error(
        &self,
        error: impl Into<String>,
    ) -> Result<(), mpsc::error::SendError<StreamItem<T>>> {
        self.tx.send(StreamItem::Error(error.into())).await
    }

    /// Complete the stream
    pub async fn complete(&self) -> Result<(), mpsc::error::SendError<StreamItem<T>>> {
        self.tx.send(StreamItem::Complete).await
    }

    /// Check if receiver is still active
    pub async fn is_active(&self) -> bool {
        !self.tx.is_closed()
    }
}

/// Chunk builder for chunked transfer encoding
#[derive(Debug, Default)]
pub struct ChunkBuilder {
    chunks: Vec<Vec<u8>>,
    total_size: usize,
}

impl ChunkBuilder {
    /// Add a chunk
    pub fn add_chunk(&mut self, data: impl Into<Vec<u8>>) {
        let chunk = data.into();
        self.total_size += chunk.len();
        self.chunks.push(chunk);
    }

    /// Build into chunked transfer encoding
    pub fn build(&self) -> Vec<u8> {
        let mut output = Vec::with_capacity(self.total_size + self.chunks.len() * 10);
        for chunk in &self.chunks {
            output.extend(format!("{:x}\r\n", chunk.len()).as_bytes());
            output.extend(chunk);
            output.extend(b"\r\n");
        }
        output.extend(b"0\r\n\r\n");
        output
    }

    /// Clear the builder
    pub fn clear(&mut self) {
        self.chunks.clear();
        self.total_size = 0;
    }
}

/// Stream metrics
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct StreamMetrics {
    /// Total bytes sent
    pub bytes_sent: u64,
    /// Total bytes received
    pub bytes_received: u64,
    /// Total messages sent
    pub messages_sent: u64,
    /// Total messages received
    pub messages_received: u64,
    /// Current subscribers
    pub current_subscribers: usize,
    /// Total subscribers ever
    pub total_subscribers: u64,
    /// Stream errors
    pub errors: u64,
    /// Last activity timestamp
    pub last_activity: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sse_event_data() {
        let event = SseEvent::data("Hello World");
        let sse = event.to_sse_string();
        assert!(sse.contains("data: Hello World"));
    }

    #[test]
    fn test_sse_event_custom_type() {
        let event = SseEvent::event("update", r#"{"status":"ok"}"#);
        let sse = event.to_sse_string();
        assert!(sse.contains("event: update"));
        assert!(sse.contains(r#"data: {"status":"ok"}"#));
    }

    #[test]
    fn test_chunk_builder() {
        let mut builder = ChunkBuilder::default();
        builder.add_chunk(b"Hello");
        builder.add_chunk(b"World");
        let chunked = builder.build();
        assert!(chunked.starts_with(b"5\r\nHello\r\n"));
        // Check for "World" using window method
        assert!(chunked.windows(5).any(|w| w == b"World"));
        assert!(chunked.ends_with(b"0\r\n\r\n"));
    }

    #[test]
    fn test_stream_metrics_default() {
        let metrics = StreamMetrics::default();
        assert_eq!(metrics.bytes_sent, 0);
        assert_eq!(metrics.messages_sent, 0);
    }
}
