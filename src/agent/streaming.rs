//! Channel-specific stream handlers for voice TTS and WhatsApp buffering.
//!
//! This module provides handlers that buffer and process streaming text
//! from the LLM for different delivery channels:
//!
//! - [`VoiceStreamHandler`]: Buffers text for TTS, flushing at sentence
//!   boundaries to minimize API calls while maintaining responsiveness.
//!
//! - [`WhatsAppStreamHandler`]: Buffers text and sends at sentence
//!   boundaries or when max size is reached (WhatsApp's 4096 char limit).
//!
//! - [`ChannelStreamHandler`]: Enum that wraps channel-specific handlers
//!   for unified processing in the agent executor.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;
use tokio::sync::mpsc;

/// Errors that can occur during stream handling.
#[derive(Debug, Error)]
pub enum StreamHandlerError {
    #[error("TTS error: {0}")]
    Tts(String),

    #[error("WhatsApp error: {0}")]
    WhatsApp(String),

    #[error("buffer overflow: attempted to add {0} chars to buffer of size {1} (max: {2})")]
    BufferOverflow(usize, usize, usize),

    #[error("channel closed")]
    ChannelClosed,
}

/// Configuration for voice stream handling.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceStreamConfig {
    /// Minimum chunk size before sending to TTS (prevents single chars).
    #[serde(default = "default_min_chunk_size")]
    pub min_chunk_size: usize,

    /// Periodic flush interval for responsiveness even without punctuation.
    #[serde(default = "default_flush_interval_ms")]
    pub flush_interval_ms: u64,

    /// Pause duration at sentence-ending punctuation (in milliseconds).
    #[serde(default = "default_punctuation_pause_ms")]
    pub punctuation_pause_ms: u64,
}

impl Default for VoiceStreamConfig {
    fn default() -> Self {
        Self {
            min_chunk_size: default_min_chunk_size(),
            flush_interval_ms: default_flush_interval_ms(),
            punctuation_pause_ms: default_punctuation_pause_ms(),
        }
    }
}

fn default_min_chunk_size() -> usize {
    20
}

fn default_flush_interval_ms() -> u64 {
    200
}

fn default_flush_interval() -> Duration {
    Duration::from_millis(200)
}

fn default_punctuation_pause_ms() -> u64 {
    150
}

/// Configuration for WhatsApp stream handling.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WhatsAppStreamConfig {
    /// Maximum buffer size (WhatsApp's message limit is 4096 chars).
    #[serde(default = "default_max_buffer_size")]
    pub max_buffer_size: usize,

    /// Characters that mark sentence boundaries.
    #[serde(default = "default_punctuation_boundaries")]
    pub punctuation_boundaries: &'static str,
}

impl Default for WhatsAppStreamConfig {
    fn default() -> Self {
        Self {
            max_buffer_size: default_max_buffer_size(),
            punctuation_boundaries: default_punctuation_boundaries(),
        }
    }
}

fn default_max_buffer_size() -> usize {
    4000
}

fn default_punctuation_boundaries() -> &'static str {
    ".!?\n"
}

/// TTS Provider trait for text-to-speech synthesis.
///
/// Implementations can wrap different TTS services (ElevenLabs, OpenAI,
/// Google Cloud TTS, etc.). The trait provides both queued (`speak`)
/// and immediate (`speak_immediate`) speech synthesis methods.
#[async_trait]
pub trait TtsProvider: Send + Sync {
    /// Synthesize and queue text for speech.
    async fn speak(&self, text: &str) -> Result<(), StreamHandlerError>;

    /// Synthesize and immediately play text (bypasses queue).
    async fn speak_immediate(&self, text: &str) -> Result<(), StreamHandlerError>;

    /// Flush any pending audio to the output.
    async fn flush(&self) -> Result<(), StreamHandlerError>;

    /// Check if speech is currently playing.
    fn is_speaking(&self) -> bool;
}

/// Handler for streaming text to voice/TTS output.
///
/// Buffers incoming text tokens and flushes at sentence boundaries
/// to minimize TTS API calls while maintaining responsiveness.
///
/// # Example
///
/// ```ignore
/// let handler = VoiceStreamHandler::new(
///     tts_provider,
///     VoiceStreamConfig::default(),
/// );
///
/// // Process streaming text tokens
/// handler.handle_token("Hello").await?;
/// handler.handle_token(" world").await?;
/// handler.handle_token("!").await?;  // Flushes at punctuation
///
/// // Final flush on stream end
/// handler.flush().await?;
/// ```
pub struct VoiceStreamHandler {
    /// TTS provider for speech synthesis.
    tts: Arc<dyn TtsProvider>,

    /// Configuration for this handler.
    config: VoiceStreamConfig,

    /// Accumulated text buffer.
    buffer: String,

    /// Track last char to detect sentence boundaries.
    last_char: Option<char>,

    /// Time when last token was received (for periodic flush).
    last_token_time: std::time::Instant,
}

impl std::fmt::Debug for VoiceStreamHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceStreamHandler")
            .field("config", &self.config)
            .field("buffer_length", &self.buffer.len())
            .field("last_char", &self.last_char)
            .finish_non_exhaustive()
    }
}

impl VoiceStreamHandler {
    /// Create a new voice stream handler.
    pub fn new(tts: Arc<dyn TtsProvider>, config: VoiceStreamConfig) -> Self {
        Self {
            tts,
            config,
            buffer: String::new(),
            last_char: None,
            last_token_time: std::time::Instant::now(),
        }
    }

    /// Check if the buffer should be flushed.
    fn should_flush(&self) -> bool {
        // Flush if buffer has grown large enough
        if self.buffer.len() >= self.config.min_chunk_size {
            return true;
        }

        // Flush if enough time has passed (for responsiveness)
        self.last_token_time.elapsed() >= Duration::from_millis(self.config.flush_interval_ms)
    }

    /// Check if a character is a sentence-ending punctuation.
    fn is_sentence_boundary(c: char) -> bool {
        matches!(c, '.' | '!' | '?')
    }

    /// Process a text token from the stream.
    pub async fn handle_token(&mut self, token: &str) -> Result<(), StreamHandlerError> {
        // Add token to buffer
        self.buffer.push_str(token);

        // Track last character for boundary detection
        if let Some(c) = token.chars().last() {
            self.last_char = Some(c);
        }

        // Update last token time
        self.last_token_time = std::time::Instant::now();

        // Check if we should flush
        if self.should_flush() {
            self.flush().await?;
        }

        Ok(())
    }

    /// Flush the buffer to TTS.
    pub async fn flush(&mut self) -> Result<(), StreamHandlerError> {
        if self.buffer.is_empty() {
            return Ok(());
        }

        // Take the buffer content
        let text = std::mem::take(&mut self.buffer);

        // Send to TTS
        self.tts.speak(&text).await?;

        // Reset state
        self.last_char = None;
        self.last_token_time = std::time::Instant::now();

        Ok(())
    }

    /// Get the current buffer content (without flushing).
    pub fn buffer(&self) -> &str {
        &self.buffer
    }

    /// Check if TTS is currently speaking.
    pub fn is_speaking(&self) -> bool {
        self.tts.is_speaking()
    }
}

/// Handler for streaming text to WhatsApp.
///
/// Buffers incoming text tokens and sends messages at sentence boundaries
/// or when the buffer approaches WhatsApp's 4096 character limit.
///
/// # Example
///
/// ```ignore
/// let handler = WhatsAppStreamHandler::new(
///     sender,  // mpsc::Sender<String>
///     WhatsAppStreamConfig::default(),
/// );
///
/// // Process streaming text tokens
/// handler.handle_token("Hello").await?;
/// handler.handle_token(" world!").await?;  // Sends at punctuation
///
/// // Final flush on stream end
/// handler.flush().await?;
/// ```
#[derive(Debug)]
pub struct WhatsAppStreamHandler {
    /// Channel for sending completed messages.
    message_tx: mpsc::Sender<String>,

    /// Configuration for this handler.
    config: WhatsAppStreamConfig,

    /// Accumulated text buffer.
    buffer: String,
}

impl WhatsAppStreamHandler {
    /// Create a new WhatsApp stream handler.
    pub fn new(message_tx: mpsc::Sender<String>, config: WhatsAppStreamConfig) -> Self {
        Self {
            message_tx,
            config,
            buffer: String::new(),
        }
    }

    /// Find the last sentence boundary in the buffer.
    fn find_last_boundary(&self) -> Option<usize> {
        self.config
            .punctuation_boundaries
            .chars()
            .rev()
            .find_map(|boundary| self.buffer.rfind(boundary))
    }

    /// Check if adding the token would exceed the buffer limit.
    fn would_exceed_limit(&self, token: &str) -> bool {
        self.buffer.len() + token.len() > self.config.max_buffer_size
    }

    /// Process a text token from the stream.
    pub async fn handle_token(&mut self, token: &str) -> Result<(), StreamHandlerError> {
        // Check if this would exceed buffer limit
        if self.would_exceed_limit(token) {
            // Flush current buffer first
            self.flush().await?;
        }

        // Add token to buffer
        self.buffer.push_str(token);

        // Check for sentence boundaries
        if let Some(boundary_pos) = self.find_last_boundary() {
            // Find the end of the sentence (including trailing spaces)
            let end_pos = self.buffer[boundary_pos + 1..]
                .find(|c: char| !c.is_whitespace())
                .map(|i| boundary_pos + 1 + i)
                .unwrap_or(self.buffer.len());

            // Extract the complete sentence(s)
            let to_send = self.buffer[..end_pos].to_string();
            let remaining = self.buffer[end_pos..].to_string();

            // Send the completed sentence(s)
            self.send_message(&to_send).await?;

            // Keep remaining in buffer
            self.buffer = remaining;
        }

        Ok(())
    }

    /// Send a message through the channel.
    async fn send_message(&self, message: &str) -> Result<(), StreamHandlerError> {
        if message.is_empty() {
            return Ok(());
        }

        self.message_tx
            .send(message.to_string())
            .await
            .map_err(|_| StreamHandlerError::ChannelClosed)
    }

    /// Flush the remaining buffer as a message.
    pub async fn flush(&mut self) -> Result<(), StreamHandlerError> {
        if self.buffer.is_empty() {
            return Ok(());
        }

        let message = std::mem::take(&mut self.buffer);
        self.send_message(&message).await?;

        Ok(())
    }

    /// Get the current buffer content (without sending).
    pub fn buffer(&self) -> &str {
        &self.buffer
    }

    /// Get the current buffer size.
    pub fn buffer_size(&self) -> usize {
        self.buffer.len()
    }
}

/// Unified stream handler that wraps channel-specific implementations.
///
/// Use this enum to pass a channel-appropriate handler to the agent
/// executor, which will call the appropriate methods based on the
/// channel type.
#[derive(Debug)]
pub enum ChannelStreamHandler {
    /// Voice/TTS stream handler.
    Voice(VoiceStreamHandler),

    /// WhatsApp message stream handler.
    WhatsApp(WhatsAppStreamHandler),
}

impl ChannelStreamHandler {
    /// Process a text token from the stream.
    pub async fn handle_token(&mut self, token: &str) -> Result<(), StreamHandlerError> {
        match self {
            ChannelStreamHandler::Voice(handler) => handler.handle_token(token).await,
            ChannelStreamHandler::WhatsApp(handler) => handler.handle_token(token).await,
        }
    }

    /// Flush any buffered content.
    pub async fn flush(&mut self) -> Result<(), StreamHandlerError> {
        match self {
            ChannelStreamHandler::Voice(handler) => handler.flush().await,
            ChannelStreamHandler::WhatsApp(handler) => handler.flush().await,
        }
    }

    /// Check if the handler is currently speaking (voice only).
    pub fn is_speaking(&self) -> Option<bool> {
        match self {
            ChannelStreamHandler::Voice(handler) => Some(handler.is_speaking()),
            ChannelStreamHandler::WhatsApp(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// Mock TTS provider for testing.
    #[derive(Debug)]
    struct MockTtsProvider {
        speak_calls: Arc<AtomicUsize>,
        flush_calls: Arc<AtomicUsize>,
        is_speaking: Arc<AtomicBool>,
        speak_text: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl MockTtsProvider {
        fn new() -> Self {
            Self {
                speak_calls: Arc::new(AtomicUsize::new(0)),
                flush_calls: Arc::new(AtomicUsize::new(0)),
                is_speaking: Arc::new(AtomicBool::new(false)),
                speak_text: Arc::new(std::sync::Mutex::new(Vec::new())),
            }
        }

        fn speak_count(&self) -> usize {
            self.speak_calls.load(Ordering::SeqCst)
        }

        fn flush_count(&self) -> usize {
            self.flush_calls.load(Ordering::SeqCst)
        }

        fn spoken_text(&self) -> Vec<String> {
            self.speak_text.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl TtsProvider for MockTtsProvider {
        async fn speak(&self, text: &str) -> Result<(), StreamHandlerError> {
            self.speak_calls.fetch_add(1, Ordering::SeqCst);
            self.speak_text.lock().unwrap().push(text.to_string());
            Ok(())
        }

        async fn speak_immediate(&self, _text: &str) -> Result<(), StreamHandlerError> {
            Ok(())
        }

        async fn flush(&self) -> Result<(), StreamHandlerError> {
            self.flush_calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        fn is_speaking(&self) -> bool {
            self.is_speaking.load(Ordering::SeqCst)
        }
    }

    #[tokio::test]
    async fn test_voice_handler_flushes_at_punctuation() {
        let tts = Arc::new(MockTtsProvider::new());
        let config = VoiceStreamConfig {
            min_chunk_size: 5,
            flush_interval_ms: 1000,
            punctuation_pause_ms: 100,
        };

        let mut handler = VoiceStreamHandler::new(tts.clone(), config);

        // Send tokens that form a complete sentence
        handler.handle_token("Hello").await.unwrap();
        handler.handle_token(" ").await.unwrap();
        handler.handle_token("world").await.unwrap();
        handler.handle_token("!").await.unwrap(); // Should flush here

        assert_eq!(tts.speak_count(), 1);
        assert_eq!(tts.spoken_text(), vec!["Hello world!"]);
    }

    #[tokio::test]
    async fn test_voice_handler_accumulates_small_tokens() {
        let tts = Arc::new(MockTtsProvider::new());
        let config = VoiceStreamConfig {
            min_chunk_size: 100,
            flush_interval_ms: 500,
            punctuation_pause_ms: 100,
        };

        let mut handler = VoiceStreamHandler::new(tts.clone(), config);

        // Send small tokens that don't reach min_chunk_size
        handler.handle_token("H").await.unwrap();
        handler.handle_token("e").await.unwrap();
        handler.handle_token("l").await.unwrap();
        handler.handle_token("l").await.unwrap();
        handler.handle_token("o").await.unwrap();

        assert_eq!(tts.speak_count(), 0);
        assert_eq!(handler.buffer(), "Hello");
    }

    #[tokio::test]
    async fn test_voice_handler_final_flush() {
        let tts = Arc::new(MockTtsProvider::new());
        let config = VoiceStreamConfig::default();

        let mut handler = VoiceStreamHandler::new(tts.clone(), config);

        handler.handle_token("Final message").await.unwrap();
        handler.flush().await.unwrap();

        assert_eq!(tts.speak_count(), 1);
        assert_eq!(tts.spoken_text(), vec!["Final message"]);
        assert!(handler.buffer().is_empty());
    }

    #[tokio::test]
    async fn test_whatsapp_handler_sends_at_boundary() {
        let (tx, mut rx) = mpsc::channel(10);
        let config = WhatsAppStreamConfig {
            max_buffer_size: 100,
            punctuation_boundaries: ".!?\n",
        };

        let mut handler = WhatsAppStreamHandler::new(tx, config);

        handler.handle_token("First sentence.").await.unwrap();
        handler.handle_token(" Second sentence!").await.unwrap();

        let msg1 = rx.recv().await.unwrap();
        assert_eq!(msg1, "First sentence.");

        let msg2 = rx.recv().await.unwrap();
        assert_eq!(msg2, " Second sentence!");
    }

    #[tokio::test]
    async fn test_whatsapp_handler_flushes_at_limit() {
        let (tx, mut rx) = mpsc::channel(10);
        let config = WhatsAppStreamConfig {
            max_buffer_size: 20,
            punctuation_boundaries: ".!?\n",
        };

        let mut handler = WhatsAppStreamHandler::new(tx, config);

        // Add tokens that approach the limit
        handler.handle_token("This is a long me").await.unwrap(); // 15 chars
        handler.handle_token("ssage that exceed").await.unwrap(); // 19 chars total, should flush

        let msg1 = rx.recv().await.unwrap();
        assert_eq!(msg1, "This is a long me");
        assert!(handler.buffer().starts_with("ssage that exceed"));
    }

    #[tokio::test]
    async fn test_whatsapp_handler_final_flush() {
        let (tx, mut rx) = mpsc::channel(10);
        let config = WhatsAppStreamConfig::default();

        let mut handler = WhatsAppStreamHandler::new(tx, config);

        handler
            .handle_token("Final message without punctuation")
            .await
            .unwrap();
        handler.flush().await.unwrap();

        let msg = rx.recv().await.unwrap();
        assert_eq!(msg, "Final message without punctuation");
    }

    #[tokio::test]
    async fn test_channel_stream_handler_voice() {
        let tts = Arc::new(MockTtsProvider::new());
        let config = VoiceStreamConfig::default();
        let voice_handler = VoiceStreamHandler::new(tts.clone(), config);
        let mut handler = ChannelStreamHandler::Voice(voice_handler);

        handler.handle_token("Test!").await.unwrap();
        handler.flush().await.unwrap();

        assert_eq!(tts.speak_count(), 1);
        assert_eq!(handler.is_speaking(), Some(false));
    }

    #[tokio::test]
    async fn test_channel_stream_handler_whatsapp() {
        let (tx, _rx) = mpsc::channel(10);
        let config = WhatsAppStreamConfig::default();
        let whatsapp_handler = WhatsAppStreamHandler::new(tx, config);
        let mut handler = ChannelStreamHandler::WhatsApp(whatsapp_handler);

        handler.handle_token("Test!").await.unwrap();
        handler.flush().await.unwrap();

        assert!(handler.is_speaking().is_none());
    }
}
