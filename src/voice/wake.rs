//! Voice Wake system for always-on voice activation.
//!
//! Based on OpenClaw's Voice Wake feature - allows triggering
//! the assistant via voice commands without manual interaction.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use parking_lot::RwLock;

/// Voice wake configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceWakeConfig {
    /// Whether voice wake is enabled
    pub enabled: bool,
    
    /// Wake phrases to listen for
    #[serde(default = "default_wake_phrases")]
    pub phrases: Vec<String>,
    
    /// Sensitivity threshold (0.0 - 1.0)
    #[serde(default = "default_sensitivity")]
    pub sensitivity: f32,
    
    /// Minimum confidence to trigger (0.0 - 1.0)
    #[serde(default = "default_min_confidence")]
    pub min_confidence: f32,
    
    /// Audio sample rate
    #[serde(default = "default_sample_rate")]
    pub sample_rate: u32,
    
    /// Pre-buffer duration in milliseconds (audio to keep before wake word)
    #[serde(default = "default_pre_buffer_ms")]
    pub pre_buffer_ms: u32,
    
    /// Post-buffer duration in milliseconds (audio to capture after wake word)
    #[serde(default = "default_post_buffer_ms")]
    pub post_buffer_ms: u32,
    
    /// Language code (e.g., "en-US", "ja-JP")
    #[serde(default = "default_language")]
    pub language: String,
    
    /// Whether to use on-device recognition (vs cloud)
    #[serde(default = "default_on_device")]
    pub on_device: bool,
    
    /// VAD (Voice Activity Detection) settings
    #[serde(default)]
    pub vad: VadConfig,
}

impl Default for VoiceWakeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            phrases: default_wake_phrases(),
            sensitivity: default_sensitivity(),
            min_confidence: default_min_confidence(),
            sample_rate: default_sample_rate(),
            pre_buffer_ms: default_pre_buffer_ms(),
            post_buffer_ms: default_post_buffer_ms(),
            language: default_language(),
            on_device: default_on_device(),
            vad: VadConfig::default(),
        }
    }
}

impl VoiceWakeConfig {
    /// Create with custom wake phrase
    pub fn with_phrase(phrase: impl Into<String>) -> Self {
        Self {
            enabled: true,
            phrases: vec![phrase.into()],
            ..Default::default()
        }
    }

    /// Enable voice wake
    pub fn enabled() -> Self {
        Self {
            enabled: true,
            ..Default::default()
        }
    }
}

/// Voice Activity Detection configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VadConfig {
    /// VAD mode: "aggressive", "balanced", "conservative"
    #[serde(default = "default_vad_mode")]
    pub mode: String,
    
    /// Energy threshold for speech detection
    #[serde(default = "default_vad_threshold")]
    pub threshold: f32,
    
    /// Minimum speech duration in milliseconds
    #[serde(default = "default_min_speech_ms")]
    pub min_speech_ms: u32,
    
    /// Silence duration to end utterance
    #[serde(default = "default_silence_ms")]
    pub silence_ms: u32,
}

impl Default for VadConfig {
    fn default() -> Self {
        Self {
            mode: default_vad_mode(),
            threshold: default_vad_threshold(),
            min_speech_ms: default_min_speech_ms(),
            silence_ms: default_silence_ms(),
        }
    }
}

fn default_wake_phrases() -> Vec<String> {
    vec!["Hey Tiny".to_string(), "Okay Tiny".to_string()]
}

fn default_sensitivity() -> f32 {
    0.7
}

fn default_min_confidence() -> f32 {
    0.8
}

fn default_sample_rate() -> u32 {
    16000
}

fn default_pre_buffer_ms() -> u32 {
    500
}

fn default_post_buffer_ms() -> u32 {
    1500
}

fn default_language() -> String {
    "en-US".to_string()
}

fn default_on_device() -> bool {
    true
}

fn default_vad_mode() -> String {
    "balanced".to_string()
}

fn default_vad_threshold() -> f32 {
    0.5
}

fn default_min_speech_ms() -> u32 {
    250
}

fn default_silence_ms() -> u32 {
    500
}

/// Voice wake event
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum VoiceWakeEvent {
    /// Wake word detected
    Wake {
        timestamp: u64,
        phrase: String,
        confidence: f32,
        #[serde(skip_serializing_if = "Option::is_none")]
        audio_data: Option<Vec<u8>>,
    },
    
    /// Speech detected (after wake)
    Speech {
        timestamp: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        transcript: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        audio_data: Option<Vec<u8>>,
    },
    
    /// Silence detected (end of utterance)
    Silence {
        timestamp: u64,
    },
    
    /// Error in voice wake
    Error {
        timestamp: u64,
        error: String,
    },
    
    /// Status update
    Status {
        timestamp: u64,
        is_listening: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        last_wake_at: Option<u64>,
    },
}

/// Voice wake session state
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeState {
    /// Listening for wake word
    Listening,
    /// Wake word detected, listening for speech
    Active,
    /// Processing speech
    Processing,
    /// Paused/disabled
    Paused,
}

/// Voice wake engine
pub struct VoiceWakeEngine {
    config: VoiceWakeConfig,
    state: RwLock<WakeState>,
    subscribers: RwLock<Vec<tokio::sync::mpsc::UnboundedSender<VoiceWakeEvent>>>,
    stats: RwLock<WakeStats>,
}

/// Voice wake statistics
#[derive(Debug, Clone, Default)]
pub struct WakeStats {
    pub total_wakes: u64,
    pub total_utterances: u64,
    pub last_wake_at: Option<u64>,
    pub false_positives: u64,
}

impl VoiceWakeEngine {
    /// Create new voice wake engine
    pub fn new(config: VoiceWakeConfig) -> Self {
        Self {
            config,
            state: RwLock::new(WakeState::Paused),
            subscribers: RwLock::new(Vec::new()),
            stats: RwLock::new(WakeStats::default()),
        }
    }

    /// Start listening for wake word
    pub fn start(&self) {
        let mut state = self.state.write();
        *state = WakeState::Listening;
        
        self.emit_event(VoiceWakeEvent::Status {
            timestamp: now_ms(),
            is_listening: true,
            last_wake_at: self.stats.read().last_wake_at,
        });
    }

    /// Stop listening
    pub fn stop(&self) {
        let mut state = self.state.write();
        *state = WakeState::Paused;
        
        self.emit_event(VoiceWakeEvent::Status {
            timestamp: now_ms(),
            is_listening: false,
            last_wake_at: self.stats.read().last_wake_at,
        });
    }

    /// Get current state
    pub fn state(&self) -> WakeState {
        *self.state.read()
    }

    /// Subscribe to wake events
    pub fn subscribe(&self, tx: tokio::sync::mpsc::UnboundedSender<VoiceWakeEvent>) {
        self.subscribers.write().push(tx);
    }

    /// Process audio frame (called by audio pipeline)
    pub fn process_audio(&self, _audio_frame: &[i16]) {
        let state = *self.state.read();
        
        match state {
            WakeState::Listening => {
                // In a real implementation, run wake word detection
                // For now, this is a placeholder
            }
            WakeState::Active => {
                // In a real implementation, run VAD and speech recognition
            }
            _ => {}
        }
    }

    /// Simulate wake word detection (for testing)
    pub fn simulate_wake(&self, phrase: &str, confidence: f32) {
        // Update state
        {
            let mut state = self.state.write();
            *state = WakeState::Active;
        }
        
        // Update stats
        {
            let mut stats = self.stats.write();
            stats.total_wakes += 1;
            stats.last_wake_at = Some(now_ms());
        }
        
        // Emit event
        self.emit_event(VoiceWakeEvent::Wake {
            timestamp: now_ms(),
            phrase: phrase.to_string(),
            confidence,
            audio_data: None,
        });
    }

    /// Get statistics
    pub fn stats(&self) -> WakeStats {
        self.stats.read().clone()
    }

    /// Get configuration
    pub fn config(&self) -> &VoiceWakeConfig {
        &self.config
    }

    /// Update configuration
    pub fn update_config(&mut self, config: VoiceWakeConfig) {
        let was_listening = *self.state.read() == WakeState::Listening;
        self.config = config;
        
        if was_listening && !self.config.enabled {
            self.stop();
        } else if !was_listening && self.config.enabled {
            self.start();
        }
    }

    /// Emit event to all subscribers
    fn emit_event(&self, event: VoiceWakeEvent) {
        let subscribers = self.subscribers.read();
        for tx in subscribers.iter() {
            let _ = tx.send(event.clone());
        }
    }
}

/// Available wake keywords/phrases
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WakeKeywords {
    pub keywords: Vec<WakeKeyword>,
}

/// A single wake keyword
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WakeKeyword {
    pub phrase: String,
    pub language: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// List default available wake keywords
pub fn default_keywords() -> WakeKeywords {
    WakeKeywords {
        keywords: vec![
            WakeKeyword {
                phrase: "Hey Tiny".to_string(),
                language: "en".to_string(),
                description: Some("Default English wake phrase".to_string()),
            },
            WakeKeyword {
                phrase: "Okay Tiny".to_string(),
                language: "en".to_string(),
                description: Some("Alternative English wake phrase".to_string()),
            },
        ],
    }
}

/// Test voice wake recognition
pub fn test_wake_recognition(_config: &VoiceWakeConfig) -> Result<WakeTestResult, String> {
    // In a real implementation, run a test recording and recognition
    // For now, return a mock result
    Ok(WakeTestResult {
        success: true,
        detected_phrase: Some("Hey Tiny".to_string()),
        confidence: 0.95,
        processing_time_ms: 150,
    })
}

/// Result of wake recognition test
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WakeTestResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detected_phrase: Option<String>,
    pub confidence: f32,
    pub processing_time_ms: u64,
}

fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_voice_wake_config_default() {
        let config = VoiceWakeConfig::default();
        assert!(!config.enabled);
        assert_eq!(config.phrases, vec!["Hey Tiny", "Okay Tiny"]);
        assert_eq!(config.sensitivity, 0.7);
    }

    #[test]
    fn test_voice_wake_config_enabled() {
        let config = VoiceWakeConfig::enabled();
        assert!(config.enabled);
    }

    #[test]
    fn test_voice_wake_config_with_phrase() {
        let config = VoiceWakeConfig::with_phrase("Hello Robot");
        assert!(config.enabled);
        assert_eq!(config.phrases, vec!["Hello Robot"]);
    }

    #[test]
    fn test_voice_wake_engine() {
        let engine = VoiceWakeEngine::new(VoiceWakeConfig::enabled());
        
        assert_eq!(engine.state(), WakeState::Paused);
        
        engine.start();
        assert_eq!(engine.state(), WakeState::Listening);
        
        engine.simulate_wake("Hey Tiny", 0.95);
        assert_eq!(engine.state(), WakeState::Active);
        
        let stats = engine.stats();
        assert_eq!(stats.total_wakes, 1);
    }

    #[test]
    fn test_default_keywords() {
        let keywords = default_keywords();
        assert_eq!(keywords.keywords.len(), 2);
        assert_eq!(keywords.keywords[0].phrase, "Hey Tiny");
    }
}
