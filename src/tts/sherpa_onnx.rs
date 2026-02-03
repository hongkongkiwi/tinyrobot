//! Sherpa ONNX Local TTS Provider
//!
//! Offline text-to-speech using sherpa-onnx runtime.
//! See: https://github.com/k2-fsa/sherpa-onnx

use super::{Result, TtsError, Voice};
use async_trait::async_trait;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use tempfile::tempdir_in;
use tracing::debug;

/// Sherpa ONNX TTS provider configuration
#[derive(Debug, Clone)]
pub struct SherpaOnnxConfig {
    /// Path to sherpa-onnx runtime directory
    pub runtime_dir: PathBuf,
    /// Path to voice model directory
    pub model_dir: PathBuf,
    /// Specific model file (optional, auto-detected if empty)
    pub model_file: Option<PathBuf>,
    /// Tokens file path (optional, auto-detected if empty)
    pub tokens_file: Option<PathBuf>,
    /// Data directory for phoneme data (optional, auto-detected if empty)
    pub data_dir: Option<PathBuf>,
    /// Speech speed (0.5 to 2.0)
    pub speed: f32,
    /// Volume (0.0 to 1.0)
    pub volume: f32,
}

impl Default for SherpaOnnxConfig {
    fn default() -> Self {
        Self {
            runtime_dir: PathBuf::from(
                std::env::var("SHERPA_ONNX_RUNTIME_DIR")
                    .unwrap_or_else(|_| "~/.carapace/tools/sherpa-onnx/runtime".to_string()),
            ),
            model_dir: PathBuf::from(
                std::env::var("SHERPA_ONNX_MODEL_DIR")
                    .unwrap_or_else(|_| "~/.carapace/tools/sherpa-onnx/models".to_string()),
            ),
            model_file: std::env::var("SHERPA_ONNX_MODEL_FILE").ok().map(PathBuf::from),
            tokens_file: std::env::var("SHERPA_ONNX_TOKENS_FILE").ok().map(PathBuf::from),
            data_dir: std::env::var("SHERPA_ONNX_DATA_DIR").ok().map(PathBuf::from),
            speed: 1.0,
            volume: 1.0,
        }
    }
}

impl SherpaOnnxConfig {
    /// Expand tilde paths and validate configuration
    pub fn normalize(&self) -> Result<Self> {
        let expand_path = |p: PathBuf| -> Result<PathBuf> {
            if let Some(s) = p.to_str() {
                if s.starts_with("~") {
                    let home = dirs::home_dir()
                        .ok_or_else(|| TtsError::ConfigError("Cannot find home directory".to_string()))?;
                    return Ok(home.join(&s[2..]));
                }
            }
            Ok(p)
        };

        Ok(Self {
            runtime_dir: expand_path(self.runtime_dir.clone())?,
            model_dir: expand_path(self.model_dir.clone())?,
            model_file: self.model_file.as_ref().map(|p| expand_path(p.clone())).transpose()?,
            tokens_file: self.tokens_file.as_ref().map(|p| expand_path(p.clone())).transpose()?,
            data_dir: self.data_dir.as_ref().map(|p| expand_path(p.clone())).transpose()?,
            speed: self.speed,
            volume: self.volume,
        })
    }

    /// Get the sherpa-onnx binary path
    fn binary_path(&self) -> PathBuf {
        let bin_name = if cfg!(target_os = "windows") {
            "sherpa-onnx-offline-tts.exe"
        } else {
            "sherpa-onnx-offline-tts"
        };
        self.runtime_dir.join("bin").join(bin_name)
    }

    /// Get the model file, auto-detecting if not set
    fn get_model_file(&self) -> Option<PathBuf> {
        if let Some(f) = &self.model_file {
            return Some(f.clone());
        }
        self.detect_file_in_dir(&self.model_dir, "*.onnx")
    }

    /// Get the tokens file, auto-detecting if not set
    fn get_tokens_file(&self) -> Option<PathBuf> {
        if let Some(f) = &self.tokens_file {
            return Some(f.clone());
        }
        let candidate = self.model_dir.join("tokens.txt");
        if candidate.exists() {
            return Some(candidate);
        }
        None
    }

    /// Get the data directory, auto-detecting if not set
    fn get_data_dir(&self) -> Option<PathBuf> {
        if let Some(d) = &self.data_dir {
            return Some(d.clone());
        }
        let candidate = self.model_dir.join("espeak-ng-data");
        if candidate.exists() {
            return Some(candidate);
        }
        None
    }

    fn detect_file_in_dir(&self, dir: &PathBuf, _pattern: &str) -> Option<PathBuf> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return None;
        };
        let mut matches: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_type().map(|ft| ft.is_file()).unwrap_or(false)
                    && e.path().file_name().map(|n| n.to_string_lossy().contains(".onnx")).unwrap_or(false)
            })
            .map(|e| e.path())
            .collect();

        if matches.len() == 1 {
            Some(matches.remove(0))
        } else {
            None
        }
    }
}

/// Sherpa ONNX TTS provider using the CLI binary
#[derive(Debug)]
pub struct SherpaOnnxProvider {
    config: SherpaOnnxConfig,
    binary_path: OnceLock<PathBuf>,
}

impl SherpaOnnxProvider {
    /// Create a new Sherpa ONNX provider
    pub fn new(config: SherpaOnnxConfig) -> Result<Self> {
        let config = config.normalize()?;
        let binary_path = config.binary_path();

        if !binary_path.exists() {
            return Err(TtsError::ConfigError(format!(
                "Sherpa ONNX binary not found at: {}",
                binary_path.display()
            )));
        }

        Ok(Self {
            config,
            binary_path: OnceLock::new(),
        })
    }

    /// Get the binary path (cached)
    fn binary(&self) -> &PathBuf {
        self.binary_path.get_or_init(|| self.config.binary_path())
    }

    /// Execute sherpa-onnx CLI and return audio bytes
    fn run_sherpa_onnx(&self, text: &str, output_wav: &PathBuf) -> Result<Vec<u8>> {
        let model_file = self
            .config
            .get_model_file()
            .ok_or_else(|| TtsError::ConfigError("Model file not found".to_string()))?;

        let tokens_file = self
            .config
            .get_tokens_file()
            .ok_or_else(|| TtsError::ConfigError("Tokens file not found".to_string()))?;

        let data_dir = self
            .config
            .get_data_dir()
            .ok_or_else(|| TtsError::ConfigError("Data directory not found".to_string()))?;

        // Build environment with library paths
        let mut env = std::env::vars().collect::<Vec<_>>();
        let lib_dir = self.config.runtime_dir.join("lib");
        let current_path = std::env::var_os("LD_LIBRARY_PATH")
            .or_else(|| std::env::var_os("DYLD_LIBRARY_PATH"))
            .unwrap_or_default();

        let new_path = if cfg!(target_os = "macos") {
            format!("{}:{}", lib_dir.display(), current_path.to_string_lossy())
        } else {
            format!("{}:{}", lib_dir.display(), current_path.to_string_lossy())
        };

        if cfg!(target_os = "macos") {
            env.push(("DYLD_LIBRARY_PATH".into(), new_path.into()));
        } else {
            env.push(("LD_LIBRARY_PATH".into(), new_path.into()));
        }

        debug!(
            binary = %self.binary().display(),
            model = %model_file.display(),
            tokens = %tokens_file.display(),
            data_dir = %data_dir.display(),
            output = %output_wav.display(),
            "Running sherpa-onnx TTS"
        );

        let status = Command::new(self.binary())
            .arg(format!("--vits-model={}", model_file.display()))
            .arg(format!("--vits-tokens={}", tokens_file.display()))
            .arg(format!("--vits-data-dir={}", data_dir.display()))
            .arg(format!("--output-filename={}", output_wav.display()))
            .arg(text)
            .env_clear()
            .envs(env)
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()?;

        if !status.success() {
            return Err(TtsError::ProviderError(
                "Sherpa ONNX TTS synthesis failed".to_string(),
            ));
        }

        let audio_data = std::fs::read(output_wav)?;
        let _ = std::fs::remove_file(output_wav);

        Ok(audio_data)
    }
}

#[async_trait]
impl super::TtsProviderTrait for SherpaOnnxProvider {
    async fn synthesize(&self, text: &str, _voice: &str) -> Result<Vec<u8>> {
        // Use a temporary directory for output
        let temp_dir = tempdir_in(std::env::temp_dir())?;
        let output_wav = temp_dir.path().join("tts_output.wav");

        // Text should be split into chunks if too long (sherpa-onnx has limits)
        // For now, we pass the text directly - the CLI handles splitting
        let audio = self.run_sherpa_onnx(text, &output_wav)?;

        // Apply volume scaling if needed
        if (self.config.volume - 1.0).abs() > 0.01 {
            // Volume scaling would require a library like symphonia or rubato
            // For now, we return the raw audio
            tracing::warn!("Volume adjustment not yet implemented for Sherpa ONNX");
        }

        Ok(audio)
    }

    fn is_available(&self) -> bool {
        self.binary().exists()
    }

    fn name(&self) -> &str {
        "sherpa-onnx"
    }

    async fn list_voices(&self) -> Result<Vec<Voice>> {
        // Sherpa ONNX voices are determined by the model directory
        // We return a generic voice based on the model name
        let model_name = self
            .config
            .model_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("default");

        Ok(vec![Voice {
            id: model_name.to_string(),
            name: format!("Sherpa ONNX - {}", model_name),
            language: "en-US".to_string(), // Could be detected from model metadata
            gender: None,
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_normalization() {
        let config = SherpaOnnxConfig {
            runtime_dir: PathBuf::from("~/test/runtime"),
            model_dir: PathBuf::from("~/test/models"),
            model_file: None,
            tokens_file: None,
            data_dir: None,
            speed: 1.0,
            volume: 1.0,
        };

        let normalized = config.normalize().unwrap();
        assert!(!normalized.runtime_dir.starts_with("~"));
        assert!(!normalized.model_dir.starts_with("~"));
    }
}
