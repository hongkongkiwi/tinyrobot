//! Streaming HTTP Response Support
//!
//! Provides true streaming support for large HTTP responses to avoid
//! memory exhaustion. Allows plugins to process response chunks as they
//! arrive rather than buffering the entire response in memory.

use async_stream::stream;
use futures_util::Stream;
use futures_util::StreamExt;
use reqwest::{Client, Response};
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::sync::mpsc;
use tokio::time::{timeout, Duration};

/// Stream chunk data
#[derive(Debug, Clone)]
pub struct StreamChunk {
    /// The data bytes
    pub data: Vec<u8>,
    /// Whether this is the last chunk
    pub is_end: bool,
    /// Error message if any
    pub error: Option<String>,
}

/// Streaming HTTP configuration
#[derive(Debug, Clone)]
pub struct StreamingConfig {
    /// Maximum chunk size in bytes
    pub max_chunk_size: usize,
    /// Timeout for each chunk read
    pub chunk_timeout_ms: u64,
    /// Total timeout for the streaming operation
    pub total_timeout_ms: u64,
    /// Maximum total bytes to stream (0 = unlimited)
    pub max_total_bytes: u64,
}

impl Default for StreamingConfig {
    fn default() -> Self {
        Self {
            max_chunk_size: 64 * 1024, // 64KB chunks
            chunk_timeout_ms: 30_000,  // 30 seconds per chunk
            total_timeout_ms: 300_000, // 5 minutes total
            max_total_bytes: 0,        // Unlimited
        }
    }
}

/// Error types for streaming operations
#[derive(Debug, thiserror::Error)]
pub enum StreamError {
    #[error("Chunk read timeout after {0}ms")]
    ChunkTimeout(u64),

    #[error("Total streaming timeout after {0}ms")]
    TotalTimeout(u64),

    #[error("Size limit exceeded: {0} bytes")]
    SizeLimitExceeded(u64),

    #[error("Connection error: {0}")]
    ConnectionError(String),

    #[error("HTTP error: {status}", status = .0.as_u16())]
    HttpError(reqwest::StatusCode),

    #[error("Streaming cancelled")]
    Cancelled,
}

/// Result of initiating a streaming request
#[derive(Debug)]
pub struct StreamingRequest {
    /// Sender for chunks
    tx: mpsc::Sender<Result<StreamChunk, StreamError>>,
    /// Handle to abort the stream
    _abort_handle: tokio::task::AbortHandle,
}

/// Create a streaming HTTP client with default config
pub fn create_streaming_client() -> Client {
    Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_default()
}

/// Make a streaming HTTP request
///
/// Returns a stream that yields chunks as they arrive.
pub async fn streaming_fetch(
    client: &Client,
    request_url: &str,
    config: StreamingConfig,
) -> Result<impl Stream<Item = Result<StreamChunk, StreamError>>, StreamError> {
    // Prepare the request
    let request = client
        .get(request_url)
        .send()
        .await
        .map_err(|e| StreamError::ConnectionError(e.to_string()))?;

    // Check status code
    if !request.status().is_success() {
        return Err(StreamError::HttpError(request.status()));
    }

    // Create channel for streaming
    let (tx, rx) = mpsc::channel::<Result<StreamChunk, StreamError>>(16);

    // Spawn streaming task
    let url_owned = request_url.to_string();
    let _abort_handle = tokio::spawn(async move {
        if let Err(e) = stream_response(request, tx, &url_owned, config).await {
            tracing::error!("Streaming error for {}: {}", url_owned, e);
        }
    })
    .abort_handle();

    Ok(stream! {
        let mut rx = rx;
        while let Some(chunk) = rx.recv().await {
            yield chunk;
        }
    })
}

/// Stream a response body to the channel
async fn stream_response(
    response: Response,
    tx: mpsc::Sender<Result<StreamChunk, StreamError>>,
    _url_str: &str,
    config: StreamingConfig,
) -> Result<(), StreamError> {
    let total_start = std::time::Instant::now();
    let mut total_bytes = 0u64;

    let mut stream = response.bytes_stream();
    let mut is_first = true;

    loop {
        let chunk_result = match timeout(
            Duration::from_millis(config.chunk_timeout_ms),
            stream.next(),
        )
        .await
        {
            Ok(Some(Ok(bytes))) => bytes,
            Ok(Some(Err(e))) => {
                let _ = tx
                    .send(Err(StreamError::ConnectionError(e.to_string())))
                    .await;
                return Err(StreamError::ConnectionError(e.to_string()));
            }
            Ok(None) => break, // Stream ended normally
            Err(_) => {
                let _ = tx
                    .send(Err(StreamError::ChunkTimeout(config.chunk_timeout_ms)))
                    .await;
                return Err(StreamError::ChunkTimeout(config.chunk_timeout_ms));
            }
        };

        // Check total timeout
        if total_start.elapsed().as_millis() as u64 > config.total_timeout_ms {
            let _ = tx
                .send(Err(StreamError::TotalTimeout(config.total_timeout_ms)))
                .await;
            return Err(StreamError::TotalTimeout(config.total_timeout_ms));
        }

        // Check size limit
        if config.max_total_bytes > 0
            && total_bytes + chunk_result.len() as u64 > config.max_total_bytes
        {
            let _ = tx
                .send(Err(StreamError::SizeLimitExceeded(config.max_total_bytes)))
                .await;
            return Err(StreamError::SizeLimitExceeded(config.total_timeout_ms));
        }

        total_bytes += chunk_result.len() as u64;

        let _is_end = is_first;
        is_first = false;

        let chunk = StreamChunk {
            data: chunk_result.to_vec(),
            is_end: false,
            error: None,
        };

        if tx.send(Ok(chunk)).await.is_err() {
            return Err(StreamError::Cancelled);
        }
    }

    // Send final chunk
    let final_chunk = StreamChunk {
        data: Vec::new(),
        is_end: true,
        error: None,
    };
    let _ = tx.send(Ok(final_chunk)).await;

    Ok(())
}

/// Helper to consume a streaming response into a Vec<u8>
///
/// Useful when you need the full response but want to do it with
/// streaming to handle large responses with backpressure.
pub async fn consume_streaming_response<S>(stream: S) -> Result<Vec<u8>, StreamError>
where
    S: Stream<Item = Result<StreamChunk, StreamError>> + Unpin,
{
    let mut result = Vec::new();

    futures_util::pin_mut!(stream);

    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if chunk.is_end {
            break;
        }
        result.extend_from_slice(&chunk.data);
    }

    Ok(result)
}

/// Helper to write streaming response to a file
///
/// Returns the total bytes written.
pub async fn stream_to_file<S>(
    stream: S,
    file_path: &std::path::Path,
) -> Result<u64, StreamError>
where
    S: Stream<Item = Result<StreamChunk, StreamError>> + Unpin,
{
    use tokio::io::AsyncWriteExt;

    let mut file = tokio::fs::File::create(file_path)
        .await
        .map_err(|e| StreamError::ConnectionError(format!("Failed to create file: {}", e)))?;

    let mut total_bytes = 0u64;

    futures_util::pin_mut!(stream);

    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if chunk.is_end {
            break;
        }

        file.write_all(&chunk.data)
            .await
            .map_err(|e| StreamError::ConnectionError(format!("Failed to write to file: {}", e)))?;

        total_bytes += chunk.data.len() as u64;
    }

    file.flush()
        .await
        .map_err(|e| StreamError::ConnectionError(format!("Failed to flush file: {}", e)))?;

    Ok(total_bytes)
}

/// Wrapper for streaming responses with convenience methods
pub struct StreamingResponse<S> {
    stream: Pin<Box<S>>,
    config: StreamingConfig,
}

impl<S> StreamingResponse<S>
where
    S: Stream<Item = Result<StreamChunk, StreamError>> + Unpin,
{
    /// Create a new streaming response wrapper
    pub fn new(stream: S, config: StreamingConfig) -> Self {
        Self {
            stream: Box::pin(stream),
            config,
        }
    }

    /// Consume the entire stream into a Vec<u8>
    pub async fn to_bytes(mut self) -> Result<Vec<u8>, StreamError> {
        consume_streaming_response(&mut self.stream).await
    }

    /// Stream the response to a file
    pub async fn to_file(&mut self, path: &std::path::Path) -> Result<u64, StreamError> {
        stream_to_file(self.stream.as_mut(), path).await
    }

    /// Get the next chunk from the stream
    pub async fn next_chunk(&mut self) -> Option<Result<StreamChunk, StreamError>> {
        self.stream.next().await
    }

    /// Convert into a plain stream
    pub fn into_stream(self) -> Pin<Box<S>> {
        self.stream
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::sleep;

    #[tokio::test]
    async fn test_streaming_fetch() {
        // This would require a mock server, so we just test the structure
        let client = create_streaming_client();
        let config = StreamingConfig::default();

        // Can't actually test without a server, but verify the config works
        assert_eq!(config.max_chunk_size, 64 * 1024);
        assert_eq!(config.chunk_timeout_ms, 30_000);
    }

    #[tokio::test]
    async fn test_stream_chunk() {
        let chunk = StreamChunk {
            data: b"hello world".to_vec(),
            is_end: false,
            error: None,
        };

        assert_eq!(chunk.data, b"hello world");
        assert!(!chunk.is_end);
        assert!(chunk.error.is_none());
    }

    #[tokio::test]
    async fn test_streaming_config_defaults() {
        let config = StreamingConfig::default();
        assert!(config.max_chunk_size > 0);
        assert!(config.chunk_timeout_ms > 0);
        assert!(config.total_timeout_ms > 0);
    }
}
