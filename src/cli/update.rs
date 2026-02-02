//! Auto-update system for tinyrobot
//!
//! Detects installation method (Homebrew or direct binary) and updates accordingly:
//! - Homebrew: Uses `brew upgrade tinyrobot`
//! - Direct binary: Downloads latest release from GitHub

use crate::cli::{print_error, print_info, print_section, print_success, print_warning};
use colored::Colorize;
use serde::Deserialize;
use std::path::PathBuf;

/// GitHub release information
#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    name: String,
    body: String,
    html_url: String,
    assets: Vec<GitHubAsset>,
}

/// GitHub release asset
#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

/// Installation type
#[derive(Debug, Clone, PartialEq)]
pub enum InstallType {
    /// Installed via Homebrew
    Homebrew,
    /// Direct binary download
    Direct,
    /// Unknown installation method
    Unknown,
}

/// Update check result
#[derive(Debug, Clone)]
pub struct UpdateInfo {
    /// Current version
    pub current_version: String,
    /// Latest version available
    pub latest_version: String,
    /// Whether an update is available
    pub update_available: bool,
    /// Installation type detected
    pub install_type: InstallType,
    /// Release notes
    pub release_notes: String,
    /// Download URL (for direct installs)
    pub download_url: Option<String>,
}

/// Detect how Tinyrobot was installed
fn detect_install_type() -> InstallType {
    let exe_path = std::env::current_exe().unwrap_or_default();
    let exe_str = exe_path.to_string_lossy();

    // Check if installed via Homebrew
    if exe_str.contains("homebrew") || exe_str.contains("Cellar") {
        return InstallType::Homebrew;
    }

    // Check for Homebrew by running `brew list tinyrobot`
    #[cfg(not(target_os = "windows"))]
    {
        if std::process::Command::new("brew")
            .args(["list", "tinyrobot"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return InstallType::Homebrew;
        }
    }

    // If binary is in /usr/local/bin or ~/.local/bin, likely direct install
    if exe_str.contains("/usr/local/bin") || exe_str.contains("/.local/bin") {
        return InstallType::Direct;
    }

    InstallType::Unknown
}

/// Get current version from Cargo
fn get_current_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Check for updates from GitHub
pub async fn check_for_updates() -> Result<UpdateInfo, Box<dyn std::error::Error>> {
    let current_version = get_current_version();
    let install_type = detect_install_type();

    // Fetch latest release from GitHub
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .user_agent("tinyrobot-Updater/1.0")
        .build()?;

    let response = client
        .get("https://api.github.com/repos/hongkongkiwi/tinyrobot/releases/latest")
        .send()
        .await?;

    if !response.status().is_success() {
        return Err(format!("GitHub API returned status: {}", response.status()).into());
    }

    let release: GitHubRelease = response.json().await?;

    // Parse version (remove 'v' prefix if present)
    let latest_version = release.tag_name.trim_start_matches('v').to_string();
    let current_clean = current_version.trim_start_matches('v').to_string();

    // Compare versions
    let update_available = is_newer_version(&latest_version, &current_clean);

    // Find appropriate asset for this platform
    let download_url = find_asset_url(&release.assets);

    Ok(UpdateInfo {
        current_version: current_clean,
        latest_version,
        update_available,
        install_type,
        release_notes: release.body,
        download_url,
    })
}

/// Check if new_version is newer than current_version
fn is_newer_version(new_version: &str, current_version: &str) -> bool {
    let new_parts: Vec<u32> = new_version
        .split('.')
        .filter_map(|s| s.parse().ok())
        .collect();

    let current_parts: Vec<u32> = current_version
        .split('.')
        .filter_map(|s| s.parse().ok())
        .collect();

    for (new, current) in new_parts.iter().zip(current_parts.iter()) {
        if new > current {
            return true;
        }
        if new < current {
            return false;
        }
    }

    new_parts.len() > current_parts.len()
}

/// Find the appropriate asset URL for the current platform
fn find_asset_url(assets: &[GitHubAsset]) -> Option<String> {
    let target = get_target_triple();

    // First try exact match
    for asset in assets {
        if asset.name.contains(&target) {
            return Some(asset.browser_download_url.clone());
        }
    }

    // Fall back to platform-specific naming
    #[cfg(target_os = "macos")]
    let platform_hint = "darwin";
    #[cfg(target_os = "linux")]
    let platform_hint = "linux";
    #[cfg(target_os = "windows")]
    let platform_hint = "windows";

    for asset in assets {
        if asset.name.contains(platform_hint) {
            return Some(asset.browser_download_url.clone());
        }
    }

    None
}

/// Get target triple for current platform
fn get_target_triple() -> String {
    let arch = std::env::consts::ARCH;
    let os = std::env::consts::OS;
    format!("{}-{}", arch, os)
}

/// Display update status
pub async fn show_status() {
    print_section("Checking for Updates");

    match check_for_updates().await {
        Ok(info) => {
            println!("{:<20} {}", "Current version:", info.current_version.cyan());
            println!("{:<20} {}", "Latest version:", info.latest_version.cyan());
            println!(
                "{:<20} {}",
                "Installation method:",
                format!("{:?}", info.install_type).cyan()
            );

            if info.update_available {
                println!();
                print_success(format!(
                    "Update available: {} → {}",
                    info.current_version,
                    info.latest_version.bright_green()
                ));

                if !info.release_notes.is_empty() {
                    println!();
                    println!("{}", "Release Notes:".bright_cyan());
                    println!("{}", info.release_notes.dimmed());
                }

                println!();
                println!("To update, run: {}", "tinyrobot update".cyan());
            } else {
                println!();
                print_success("You're running the latest version!");
            }
        }
        Err(e) => {
            print_error(format!("Failed to check for updates: {}", e));
            print_info("Make sure you have an internet connection.");
        }
    }
}

/// Perform update
pub async fn perform_update() -> Result<(), Box<dyn std::error::Error>> {
    print_section("Updating tinyrobot");

    let info = check_for_updates().await?;

    if !info.update_available {
        print_success("Already running the latest version!");
        return Ok(());
    }

    match info.install_type {
        InstallType::Homebrew => update_via_homebrew().await,
        InstallType::Direct => update_direct_download(info).await,
        InstallType::Unknown => {
            print_warning("Could not detect installation method");
            print_info("Attempting direct download update...");
            update_direct_download(info).await
        }
    }
}

/// Update via Homebrew
async fn update_via_homebrew() -> Result<(), Box<dyn std::error::Error>> {
    print_info("Detected Homebrew installation");
    println!("Running: {}", "brew upgrade tinyrobot".cyan());
    println!();

    let mut cmd = tokio::process::Command::new("brew");
    cmd.args(["upgrade", "tinyrobot"]);

    let status = cmd.status().await?;

    if status.success() {
        println!();
        print_success("Updated successfully via Homebrew!");
        print_info("Restart tinyrobot to use the new version.");
        Ok(())
    } else {
        Err("Homebrew upgrade failed".into())
    }
}

/// Update via direct download from GitHub
async fn update_direct_download(info: UpdateInfo) -> Result<(), Box<dyn std::error::Error>> {
    let download_url = info
        .download_url
        .ok_or("No suitable download found for this platform")?;

    print_info(format!("Downloading from: {}", download_url));

    // Create temp directory for download
    let temp_dir = tempfile::tempdir()?;
    let download_path = temp_dir.path().join("tinyrobot-update");

    // Download file
    let client = reqwest::Client::new();
    let response = client.get(&download_url).send().await?;

    if !response.status().is_success() {
        return Err(format!("Download failed with status: {}", response.status()).into());
    }

    let bytes = response.bytes().await?;
    tokio::fs::write(&download_path, &bytes).await?;

    print_success(format!("Downloaded {} bytes", bytes.len()));

    // Get current executable path
    let current_exe = std::env::current_exe()?;

    // Backup current executable
    let backup_path = current_exe.with_extension("backup");
    print_info(format!("Creating backup at: {}", backup_path.display()));
    tokio::fs::copy(&current_exe, &backup_path).await?;

    // Replace executable
    print_info(format!("Installing to: {}", current_exe.display()));

    // On Windows, we need to rename the running exe first
    #[cfg(target_os = "windows")]
    {
        // Windows doesn't allow replacing running executables
        // We need a different approach - schedule the update for next run
        print_warning("On Windows, please manually replace the executable:");
        println!("  1. Download: {}", download_url);
        println!("  2. Replace: {}", current_exe.display());
        return Ok(());
    }

    #[cfg(not(target_os = "windows"))]
    {
        // Copy new executable
        tokio::fs::copy(&download_path, &current_exe).await?;

        // Make executable
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = tokio::fs::metadata(&current_exe).await?.permissions();
            perms.set_mode(0o755);
            tokio::fs::set_permissions(&current_exe, perms).await?;
        }

        println!();
        print_success("Updated successfully!");
        print_info("Restart Tinyrobot to use the new version.");
    }

    Ok(())
}

/// Check if auto-updates are enabled
pub fn is_auto_update_enabled() -> bool {
    // Check config file
    let config_dir = dirs::config_dir().unwrap_or_default().join("tinyrobot");
    let config_path = config_dir.join("config.json");

    if let Ok(content) = std::fs::read_to_string(&config_path) {
        if let Ok(config) = serde_json::from_str::<serde_json::Value>(&content) {
            return config
                .get("auto_update")
                .and_then(|v| v.as_bool())
                .unwrap_or(true); // Default to enabled
        }
    }

    true // Default to enabled
}

/// Run auto-update check (called on startup)
pub async fn run_auto_update_check() {
    if !is_auto_update_enabled() {
        return;
    }

    // Check if we already checked recently (within 24 hours)
    let cache_dir = dirs::cache_dir().unwrap_or_default().join("tinyrobot");
    let last_check_path = cache_dir.join("last_update_check");

    if let Ok(metadata) = std::fs::metadata(&last_check_path) {
        if let Ok(modified) = metadata.modified() {
            if let Ok(elapsed) = std::time::SystemTime::now().duration_since(modified) {
                if elapsed.as_secs() < 24 * 60 * 60 {
                    // Less than 24 hours, skip check
                    return;
                }
            }
        }
    }

    // Perform check silently
    match check_for_updates().await {
        Ok(info) if info.update_available => {
            println!();
            print_warning(format!(
                "tinyrobot {} is available (you have {})",
                info.latest_version.bright_green(),
                info.current_version
            ));
            println!("Run {} to update", "tinyrobot update".cyan());
            println!();
        }
        _ => {}
    }

    // Update timestamp
    let _ = std::fs::create_dir_all(&cache_dir);
    let _ = std::fs::write(&last_check_path, "");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_comparison() {
        assert!(is_newer_version("1.1.0", "1.0.0"));
        assert!(is_newer_version("2.0.0", "1.9.9"));
        assert!(is_newer_version("1.0.1", "1.0.0"));
        assert!(!is_newer_version("1.0.0", "1.0.0"));
        assert!(!is_newer_version("0.9.0", "1.0.0"));
    }

    #[test]
    fn test_target_triple() {
        let triple = get_target_triple();
        assert!(!triple.is_empty());
        assert!(triple.contains('-'));
    }
}
