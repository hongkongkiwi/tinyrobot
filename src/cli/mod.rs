//! Enhanced CLI commands for tinyrobot
//!
//! Provides interactive CLI commands for:
//! - Onboarding wizard
//! - Model management
//! - Memory/RAG management
//! - Browser automation
//! - System diagnostics

pub mod browser;
pub mod channels;
pub mod doctor;
pub mod install;
pub mod memory;
pub mod models;
pub mod onboard;
pub mod tui;
pub mod update;

use colored::Colorize;
use std::fmt::Display;

/// Print a success message
pub fn print_success(msg: impl Display) {
    println!("{} {}", "✓".green().bold(), msg);
}

/// Print an error message
pub fn print_error(msg: impl Display) {
    eprintln!("{} {}", "✗".red().bold(), msg);
}

/// Print a warning message
pub fn print_warning(msg: impl Display) {
    println!("{} {}", "⚠".yellow().bold(), msg);
}

/// Print an info message
pub fn print_info(msg: impl Display) {
    println!("{} {}", "ℹ".blue().bold(), msg);
}

/// Print a section header
pub fn print_section(title: impl Display) {
    println!();
    println!("{}", title.to_string().cyan().bold().underline());
}

/// Print a sub-section header
pub fn print_subsection(title: impl Display) {
    println!("  {}", title.to_string().bright_cyan());
}

/// Format a key-value pair for display
pub fn format_key_value(key: impl Display, value: impl Display) -> String {
    format!("  {}: {}", key.to_string().dimmed(), value)
}

/// Get the tinyrobot configuration directory
pub fn get_config_dir() -> std::path::PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join(".tinyrobot")
}

/// Get the tinyrobot data directory
pub fn get_data_dir() -> std::path::PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("tinyrobot")
}

/// Get the tinyrobot cache directory
pub fn get_cache_dir() -> std::path::PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("tinyrobot")
}

/// Check if a command is available in PATH
pub fn is_command_available(cmd: &str) -> bool {
    std::process::Command::new("which")
        .arg(cmd)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Test if a URL is reachable
pub async fn test_url_reachable(url: &str, timeout_secs: u64) -> bool {
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };

    match client.get(url).send().await {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_key_value() {
        let formatted = format_key_value("key", "value");
        assert!(formatted.contains("key"));
        assert!(formatted.contains("value"));
    }

    #[test]
    fn test_get_config_dir() {
        let dir = get_config_dir();
        assert!(dir.to_string_lossy().contains(".tinyrobot"));
    }
}
