//! Voice wake word detection and TTS module
//!
//! Provides wake word detection using either:
//! - Rhino (Porcupine) for on-device keyword spotting
//! - Dummy mode for testing
//! - Extended Voice Wake system based on OpenClaw

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;

pub mod wake;

pub use wake::*;

/// Wake word detection configuration
#[derive(Debug, Clone)]
pub struct WakeWordConfig {
    /// Wake word to listen for (e.g., "hey tinyrobot", "alexa")
    pub wake_word: String,
    /// Sensitivity (0.0-1.0, higher = more sensitive)
    pub sensitivity: f32,
    /// Enable VAD (Voice Activity Detection)
    pub enable_vad: bool,
    /// VAD silence duration in ms before considering speech ended
    pub vad_silence_ms: u32,
}

impl Default for WakeWordConfig {
    fn default() -> Self {
        Self {
            wake_word: "hey tinyrobot".to_string(),
            sensitivity: 0.7,
            enable_vad: true,
            vad_silence_ms: 1000,
        }
    }
}

/// Wake word detection result
#[derive(Debug, Clone)]
pub struct WakeWordResult {
    /// Whether a wake word was detected
    pub detected: bool,
    /// The wake word that was detected
    pub wake_word: String,
    /// Audio level at detection time
    pub audio_level: f32,
    /// Timestamp of detection
    pub timestamp: DateTime<Utc>,
}

/// Trait for wake word detection engines
#[async_trait]
pub trait WakeWordEngine: Send + Sync {
    /// Start listening for wake words
    async fn start(&mut self) -> Result<(), Box<dyn std::error::Error>>;

    /// Stop listening
    async fn stop(&mut self) -> Result<(), Box<dyn std::error::Error>>;

    /// Check if currently listening
    fn is_listening(&self) -> bool;

    /// Process a chunk of audio data
    async fn process_audio(&mut self, audio: &[f32]) -> bool;

    /// Get the current audio level
    fn audio_level(&self) -> f32;
}

/// Dummy wake word engine for testing
#[derive(Default)]
pub struct DummyWakeWordEngine {
    listening: bool,
    audio_level: f32,
}

#[async_trait]
impl WakeWordEngine for DummyWakeWordEngine {
    async fn start(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.listening = true;
        Ok(())
    }

    async fn stop(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.listening = false;
        Ok(())
    }

    fn is_listening(&self) -> bool {
        self.listening
    }

    async fn process_audio(&mut self, _audio: &[f32]) -> bool {
        // Simulate random detection (0.1% chance per call for testing)
        use rand::random;
        random::<f32>() < 0.001
    }

    fn audio_level(&self) -> f32 {
        self.audio_level
    }
}

/// Simple async audio processor
pub struct AudioProcessor {
    config: WakeWordConfig,
    engine: Arc<Mutex<Box<dyn WakeWordEngine>>>,
    running: Arc<AtomicBool>,
}

impl AudioProcessor {
    /// Create a new audio processor
    pub fn new(config: WakeWordConfig, engine: Box<dyn WakeWordEngine>) -> Self {
        Self {
            config,
            engine: Arc::new(Mutex::new(engine)),
            running: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Start processing
    pub async fn start(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if self.running.load(Ordering::SeqCst) {
            return Ok(());
        }
        self.running.store(true, Ordering::SeqCst);
        self.engine.lock().await.start().await?;
        Ok(())
    }

    /// Stop processing
    pub async fn stop(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.running.store(false, Ordering::SeqCst);
        self.engine.lock().await.stop().await?;
        Ok(())
    }

    /// Process audio data asynchronously
    pub async fn process(&mut self, audio: &[f32]) -> bool {
        if !self.running.load(Ordering::SeqCst) {
            return false;
        }
        self.engine.lock().await.process_audio(audio).await
    }

    /// Get audio level
    pub fn audio_level(&self) -> f32 {
        self.engine.blocking_lock().audio_level()
    }

    /// Check if running
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Get the wake word
    pub fn wake_word(&self) -> &str {
        &self.config.wake_word
    }

    /// Get the config
    pub fn config(&self) -> &WakeWordConfig {
        &self.config
    }
}

/// Create a default audio processor with dummy engine
pub fn create_audio_processor() -> AudioProcessor {
    AudioProcessor::new(
        WakeWordConfig::default(),
        Box::new(DummyWakeWordEngine::default()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_dummy_engine() {
        let mut engine = Box::<DummyWakeWordEngine>::default();
        engine.start().await.unwrap();
        assert!(engine.is_listening());

        let audio = vec![0.0; 1600]; // 100ms of audio at 16kHz
        let _result = engine.process_audio(&audio).await;

        engine.stop().await.unwrap();
        assert!(!engine.is_listening());
    }

    #[tokio::test]
    async fn test_audio_processor() {
        let mut processor = AudioProcessor::new(
            WakeWordConfig::default(),
            Box::new(DummyWakeWordEngine::default()),
        );

        // Process before starting - should return false
        let audio = vec![0.0; 1600];
        let result = processor.process(&audio).await;
        assert!(!result); // Not running yet
        assert!(!processor.is_running());

        // Start and process
        processor.start().await.unwrap();
        assert!(processor.is_running());

        // Process again - should work
        let _result = processor.process(&audio).await;

        processor.stop().await.unwrap();
        assert!(!processor.is_running());
    }

    #[test]
    fn test_wake_module_integration() {
        // Test that the new wake module is accessible
        let config = wake::VoiceWakeConfig::enabled();
        assert!(config.enabled);
        
        let engine = wake::VoiceWakeEngine::new(config);
        assert_eq!(engine.state(), wake::WakeState::Paused);
    }
}
