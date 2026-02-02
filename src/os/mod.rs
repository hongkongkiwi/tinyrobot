//! Cross-Platform Support
//!
//! Provides OS-specific functionality detection and abstraction for:
//! - Platform detection
//! - OS-specific features
//! - Platform-compatible implementations
//! - Feature flags per platform

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Current platform
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    /// macOS
    Macos,
    /// Linux
    Linux,
    /// Windows
    Windows,
    /// iOS
    Ios,
    /// Android
    Android,
    /// Unknown
    Unknown,
}

impl Platform {
    /// Detect current platform
    pub fn current() -> Self {
        #[cfg(target_os = "macos")]
        return Platform::Macos;

        #[cfg(target_os = "linux")]
        return Platform::Linux;

        #[cfg(target_os = "windows")]
        return Platform::Windows;

        #[cfg(target_os = "ios")]
        return Platform::Ios;

        #[cfg(target_os = "android")]
        return Platform::Android;

        #[allow(unreachable_code)]
        Platform::Unknown
    }

    /// Check if macOS
    pub fn is_macos(&self) -> bool {
        matches!(self, Platform::Macos)
    }

    /// Check if Linux
    pub fn is_linux(&self) -> bool {
        matches!(self, Platform::Linux)
    }

    /// Check if Windows
    pub fn is_windows(&self) -> bool {
        matches!(self, Platform::Windows)
    }

    /// Check if mobile
    pub fn is_mobile(&self) -> bool {
        matches!(self, Platform::Ios | Platform::Android)
    }

    /// Get platform name
    pub fn name(&self) -> &'static str {
        match self {
            Platform::Macos => "macOS",
            Platform::Linux => "Linux",
            Platform::Windows => "Windows",
            Platform::Ios => "iOS",
            Platform::Android => "Android",
            Platform::Unknown => "Unknown",
        }
    }
}

/// CPU architecture
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Architecture {
    X86_64,
    Aarch64,
    X86,
    Arm,
    Unknown,
}

impl Architecture {
    /// Detect current architecture
    pub fn current() -> Self {
        #[cfg(target_arch = "x86_64")]
        return Architecture::X86_64;

        #[cfg(target_arch = "aarch64")]
        return Architecture::Aarch64;

        #[cfg(target_arch = "x86")]
        return Architecture::X86;

        #[cfg(target_arch = "arm")]
        return Architecture::Arm;

        #[allow(unreachable_code)]
        Architecture::Unknown
    }

    /// Get architecture name
    pub fn name(&self) -> &'static str {
        match self {
            Architecture::X86_64 => "x86_64",
            Architecture::Aarch64 => "aarch64",
            Architecture::X86 => "x86",
            Architecture::Arm => "arm",
            Architecture::Unknown => "unknown",
        }
    }
}

/// OS feature support
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlatformFeatures {
    /// Has clipboard support
    pub clipboard: bool,
    /// Has notifications
    pub notifications: bool,
    /// Has system tray
    pub system_tray: bool,
    /// Has audio
    pub audio: bool,
    /// Has Bluetooth
    pub bluetooth: bool,
    /// Has NFC
    pub nfc: bool,
    /// Has camera
    pub camera: bool,
    /// Has GPS
    pub gps: bool,
    /// Has biometric auth
    pub biometric: bool,
    /// Has background tasks
    pub background_tasks: bool,
    /// Has doze mode support
    pub doze_mode: bool,
    /// Has battery API
    pub battery: bool,
    /// Has widgets
    pub widgets: bool,
    /// Has shortcuts/siri
    pub shortcuts: bool,
    /// Has TTS
    pub tts: bool,
    /// Has STT
    pub stt: bool,
    /// Has AirPlay
    pub airplay: bool,
    /// Has Chromecast
    pub chromecast: bool,
    /// Has HomeKit
    pub homekit: bool,
    /// Has Sonos
    pub sonos: bool,
}

impl PlatformFeatures {
    /// Get features for current platform
    pub fn current() -> Self {
        let platform = Platform::current();
        let mut features = Self::default();

        match platform {
            Platform::Macos => {
                features.clipboard = true;
                features.notifications = true;
                features.system_tray = true;
                features.audio = true;
                features.bluetooth = true;
                features.camera = true;
                features.biometric = true;
                features.background_tasks = true;
                features.tts = true;
                features.stt = true;
                features.shortcuts = true;
                features.airplay = true;
                features.homekit = true;
                features.sonos = true;
            }
            Platform::Linux => {
                features.clipboard = true;
                features.notifications = true;
                features.system_tray = true;
                features.audio = true;
                features.bluetooth = true;
                features.camera = true;
                features.background_tasks = true;
                features.tts = true;
            }
            Platform::Windows => {
                features.clipboard = true;
                features.notifications = true;
                features.system_tray = true;
                features.audio = true;
                features.bluetooth = true;
                features.camera = true;
                features.biometric = true;
                features.background_tasks = true;
                features.tts = true;
                features.stt = true;
            }
            Platform::Ios => {
                features.clipboard = true;
                features.notifications = true;
                features.audio = true;
                features.bluetooth = true;
                features.camera = true;
                features.gps = true;
                features.biometric = true;
                features.background_tasks = true;
                features.tts = true;
                features.stt = true;
                features.widgets = true;
                features.shortcuts = true;
                features.airplay = true;
                features.homekit = true;
            }
            Platform::Android => {
                features.clipboard = true;
                features.notifications = true;
                features.audio = true;
                features.bluetooth = true;
                features.camera = true;
                features.gps = true;
                features.biometric = true;
                features.background_tasks = true;
                features.doze_mode = true;
                features.battery = true;
                features.tts = true;
                features.stt = true;
                features.chromecast = true;
            }
            Platform::Unknown => {}
        }

        features
    }

    /// Check if a specific feature is available
    pub fn has(&self, feature: &str) -> bool {
        match feature {
            "clipboard" => self.clipboard,
            "notifications" => self.notifications,
            "system_tray" => self.system_tray,
            "audio" => self.audio,
            "bluetooth" => self.bluetooth,
            "nfc" => self.nfc,
            "camera" => self.camera,
            "gps" => self.gps,
            "biometric" => self.biometric,
            "background_tasks" => self.background_tasks,
            "doze_mode" => self.doze_mode,
            "battery" => self.battery,
            "widgets" => self.widgets,
            "shortcuts" => self.shortcuts,
            "tts" => self.tts,
            "stt" => self.stt,
            "airplay" => self.airplay,
            "chromecast" => self.chromecast,
            "homekit" => self.homekit,
            "sonos" => self.sonos,
            _ => false,
        }
    }
}

/// Platform-specific path directories
#[derive(Debug, Clone)]
pub struct PlatformPaths {
    /// User home directory
    pub home: String,
    /// Config directory
    pub config: String,
    /// Data directory
    pub data: String,
    /// Cache directory
    pub cache: String,
    /// Runtime directory
    pub runtime: String,
    /// Temp directory
    pub temp: String,
    /// Executable directory
    pub exe: String,
    /// Desktop directory
    pub desktop: String,
    /// Documents directory
    pub documents: String,
    /// Downloads directory
    pub downloads: String,
    /// Pictures directory
    pub pictures: String,
    /// Music directory
    pub music: String,
    /// Videos directory
    pub videos: String,
}

impl PlatformPaths {
    /// Get paths for current platform
    pub fn current() -> Self {
        let platform = Platform::current();

        match platform {
            Platform::Macos => Self::macos(),
            Platform::Linux => Self::linux(),
            Platform::Windows => Self::windows(),
            _ => Self::default(),
        }
    }

    /// macOS paths
    fn macos() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/Users/user".to_string());
        Self {
            home: home.clone(),
            config: format!("{}/Library/Application Support", home),
            data: format!("{}/Library/Application Support", home),
            cache: format!("{}/Library/Caches", home),
            runtime: std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".to_string()),
            temp: std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".to_string()),
            exe: std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            desktop: format!("{}/Desktop", home),
            documents: format!("{}/Documents", home),
            downloads: format!("{}/Downloads", home),
            pictures: format!("{}/Pictures", home),
            music: format!("{}/Music", home),
            videos: format!("{}/Movies", home),
        }
    }

    /// Linux paths
    fn linux() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home/user".to_string());
        let xdg_config =
            std::env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| format!("{}/.config", home));
        let xdg_data =
            std::env::var("XDG_DATA_HOME").unwrap_or_else(|_| format!("{}/.local/share", home));
        let xdg_cache =
            std::env::var("XDG_CACHE_HOME").unwrap_or_else(|_| format!("{}/.cache", home));

        Self {
            home: home.clone(),
            config: xdg_config.clone(),
            data: xdg_data.clone(),
            cache: xdg_cache.clone(),
            runtime: std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string()),
            temp: std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".to_string()),
            exe: std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            desktop: format!("{}/Desktop", home),
            documents: format!("{}/Documents", home),
            downloads: format!("{}/Downloads", home),
            pictures: format!("{}/Pictures", home),
            music: format!("{}/Music", home),
            videos: format!("{}/Videos", home),
        }
    }

    /// Windows paths
    fn windows() -> Self {
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\Users\\user".to_string());
        let appdata =
            std::env::var("APPDATA").unwrap_or_else(|_| format!("{}\\AppData\\Roaming", home));
        let localappdata =
            std::env::var("LOCALAPPDATA").unwrap_or_else(|_| format!("{}\\AppData\\Local", home));

        Self {
            home: home.clone(),
            config: appdata.clone(),
            data: localappdata.clone(),
            cache: format!("{}\\Local\\Temp", home),
            runtime: format!("{}\\Local\\Temp", home),
            temp: std::env::var("TEMP").unwrap_or_else(|_| format!("{}\\Local\\Temp", home)),
            exe: std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            desktop: format!("{}\\Desktop", home),
            documents: format!("{}\\Documents", home),
            downloads: format!("{}\\Downloads", home),
            pictures: format!("{}\\Pictures", home),
            music: format!("{}\\Music", home),
            videos: format!("{}\\Videos", home),
        }
    }

    /// Default paths (fallback)
    fn default() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
        Self {
            home: home.clone(),
            config: format!("{}/.config", home),
            data: format!("{}/.local/share", home),
            cache: format!("{}/.cache", home),
            runtime: "/tmp".to_string(),
            temp: "/tmp".to_string(),
            exe: std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            desktop: format!("{}/Desktop", home),
            documents: format!("{}/Documents", home),
            downloads: format!("{}/Downloads", home),
            pictures: format!("{}/Pictures", home),
            music: format!("{}/Music", home),
            videos: format!("{}/Videos", home),
        }
    }
}

impl Default for PlatformPaths {
    fn default() -> Self {
        Self {
            home: std::env::var("HOME").unwrap_or_default(),
            config: dirs::config_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            data: dirs::data_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            cache: dirs::cache_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            runtime: std::env::temp_dir().to_string_lossy().to_string(),
            temp: std::env::temp_dir().to_string_lossy().to_string(),
            exe: std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|p| p.to_string_lossy().to_string()))
                .unwrap_or_default(),
            desktop: dirs::desktop_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            documents: dirs::document_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            downloads: dirs::download_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            pictures: dirs::picture_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            music: dirs::audio_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            videos: dirs::video_dir()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
        }
    }
}

/// Environment info
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentInfo {
    /// Platform
    pub platform: Platform,
    /// Architecture
    pub architecture: Architecture,
    /// CPU cores
    pub cpu_cores: usize,
    /// Memory in bytes
    pub memory_bytes: u64,
    /// OS version
    pub os_version: String,
    /// Kernel version
    pub kernel_version: String,
    /// Hostname
    pub hostname: String,
    /// Username
    pub username: String,
}

impl EnvironmentInfo {
    /// Get current environment info
    pub fn current() -> Self {
        Self {
            platform: Platform::current(),
            architecture: Architecture::current(),
            cpu_cores: num_cpus::get(),
            memory_bytes: sys_info_or_fallback(),
            os_version: std::env::consts::OS.to_string(),
            kernel_version: std::env::consts::FAMILY.to_string(),
            hostname: hostname_or_fallback(),
            username: std::env::var("USER").unwrap_or_else(|_| "unknown".to_string()),
        }
    }
}

/// Get memory info (fallback if sys_info not available)
fn sys_info_or_fallback() -> u64 {
    // Try to get from /proc/meminfo on Linux
    #[cfg(target_os = "linux")]
    {
        if let Ok(content) = std::fs::read_to_string("/proc/meminfo") {
            for line in content.lines() {
                if line.starts_with("MemTotal:") {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if parts.len() >= 2 {
                        if let Ok(kb) = parts[1].parse::<u64>() {
                            return kb * 1024;
                        }
                    }
                }
            }
        }
    }
    // Fallback - return 0 if we can't determine
    0
}

/// Get hostname (fallback if sys_info not available)
fn hostname_or_fallback() -> String {
    #[cfg(target_family = "unix")]
    {
        if let Ok(hostname) = std::fs::read_to_string("/etc/hostname") {
            return hostname.trim().to_string();
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(computer_name) = std::env::var("COMPUTERNAME") {
            return computer_name;
        }
    }
    std::env::var("HOSTNAME").unwrap_or_default()
}

/// Platform manager
#[derive(Debug)]
pub struct PlatformManager {
    /// Platform info
    platform: Platform,
    /// Architecture info
    architecture: Architecture,
    /// Features
    features: RwLock<PlatformFeatures>,
    /// Paths
    paths: RwLock<PlatformPaths>,
}

impl PlatformManager {
    /// Create a new platform manager
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            platform: Platform::current(),
            architecture: Architecture::current(),
            features: RwLock::new(PlatformFeatures::current()),
            paths: RwLock::new(PlatformPaths::current()),
        })
    }

    /// Get platform
    pub fn platform(&self) -> Platform {
        self.platform
    }

    /// Get architecture
    pub fn architecture(&self) -> Architecture {
        self.architecture
    }

    /// Get features
    pub fn features(&self) -> PlatformFeatures {
        self.features.read().unwrap().clone()
    }

    /// Get paths
    pub fn paths(&self) -> PlatformPaths {
        self.paths.read().unwrap().clone()
    }

    /// Check if feature is available
    pub fn has_feature(&self, feature: &str) -> bool {
        self.features.read().unwrap().has(feature)
    }

    /// Get a path
    pub fn get_path(&self, path_type: &str) -> Option<String> {
        let paths = self.paths.read().unwrap();
        match path_type {
            "home" => Some(paths.home.clone()),
            "config" => Some(paths.config.clone()),
            "data" => Some(paths.data.clone()),
            "cache" => Some(paths.cache.clone()),
            "runtime" => Some(paths.runtime.clone()),
            "temp" => Some(paths.temp.clone()),
            "exe" => Some(paths.exe.clone()),
            "desktop" => Some(paths.desktop.clone()),
            "documents" => Some(paths.documents.clone()),
            "downloads" => Some(paths.downloads.clone()),
            "pictures" => Some(paths.pictures.clone()),
            "music" => Some(paths.music.clone()),
            "videos" => Some(paths.videos.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_platform_detection() {
        let platform = Platform::current();
        assert!(!platform.name().is_empty());
    }

    #[test]
    fn test_architecture_detection() {
        let arch = Architecture::current();
        assert!(!arch.name().is_empty());
    }

    #[test]
    fn test_platform_features() {
        let features = PlatformFeatures::current();
        // At least some features should be available
        assert!(features.clipboard || features.audio || features.tts);
    }

    #[test]
    fn test_platform_paths() {
        let paths = PlatformPaths::current();
        assert!(!paths.home.is_empty());
        assert!(!paths.config.is_empty());
    }

    #[test]
    fn test_environment_info() {
        let info = EnvironmentInfo::current();
        assert!(!info.hostname.is_empty());
        assert!(!info.username.is_empty());
    }
}
