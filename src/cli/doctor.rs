//! System diagnostics CLI command
//!
//! Provides comprehensive health checks:
//! - Configuration validity
//! - Provider connections
//! - Channel connectivity
//! - Disk space and permissions
//! - Issue reporting and suggestions

use crate::cli::{
    format_key_value, get_cache_dir, get_config_dir, get_data_dir, print_error, print_info,
    print_section, print_success, print_warning,
};
use crate::config::{load_config, validate_config};
use colored::Colorize;
use indicatif::{ProgressBar, ProgressStyle};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Issue severity
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IssueSeverity {
    Error,
    Warning,
    Info,
}

/// Diagnostic issue
#[derive(Debug)]
struct Issue {
    severity: IssueSeverity,
    category: String,
    message: String,
    suggestion: Option<String>,
}

impl Issue {
    fn error(category: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: IssueSeverity::Error,
            category: category.into(),
            message: message.into(),
            suggestion: None,
        }
    }

    fn warning(category: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: IssueSeverity::Warning,
            category: category.into(),
            message: message.into(),
            suggestion: None,
        }
    }

    fn info(category: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: IssueSeverity::Info,
            category: category.into(),
            message: message.into(),
            suggestion: None,
        }
    }

    fn with_suggestion(mut self, suggestion: impl Into<String>) -> Self {
        self.suggestion = Some(suggestion.into());
        self
    }
}

/// Run all diagnostics
pub async fn run_diagnostics() -> Result<(), Box<dyn std::error::Error>> {
    print_section("tinyrobot System Diagnostics");
    println!("Running comprehensive health checks...");
    println!();

    let mut issues: Vec<Issue> = Vec::new();

    // Create progress bar
    let pb = ProgressBar::new(6);
    pb.set_style(
        ProgressStyle::default_bar()
            .template("{spinner:.green} [{bar:40.cyan/blue}] {pos}/{len} {msg}")?
            .progress_chars("#>-"),
    );

    // Check 1: Configuration
    pb.set_message("Checking configuration...");
    issues.extend(check_configuration().await?);
    pb.inc(1);

    // Check 2: Directories and permissions
    pb.set_message("Checking directories...");
    issues.extend(check_directories().await?);
    pb.inc(1);

    // Check 3: Disk space
    pb.set_message("Checking disk space...");
    issues.extend(check_disk_space().await?);
    pb.inc(1);

    // Check 4: Provider connections
    pb.set_message("Checking providers...");
    issues.extend(check_providers().await?);
    pb.inc(1);

    // Check 5: Channel connectivity
    pb.set_message("Checking channels...");
    issues.extend(check_channels().await?);
    pb.inc(1);

    // Check 6: System environment
    pb.set_message("Checking environment...");
    issues.extend(check_environment().await?);
    pb.inc(1);

    pb.finish_with_message("Diagnostics complete");

    // Report results
    println!();
    print_section("Diagnostic Results");

    let errors = issues
        .iter()
        .filter(|i| i.severity == IssueSeverity::Error)
        .count();
    let warnings = issues
        .iter()
        .filter(|i| i.severity == IssueSeverity::Warning)
        .count();
    let infos = issues
        .iter()
        .filter(|i| i.severity == IssueSeverity::Info)
        .count();

    // Group issues by category
    let mut by_category: HashMap<String, Vec<&Issue>> = HashMap::new();
    for issue in &issues {
        by_category
            .entry(issue.category.clone())
            .or_default()
            .push(issue);
    }

    // Print issues by category
    for (category, category_issues) in by_category {
        println!();
        println!("  {}", category.bright_cyan().bold());

        for issue in category_issues {
            let icon = match issue.severity {
                IssueSeverity::Error => "✗".red(),
                IssueSeverity::Warning => "⚠".yellow(),
                IssueSeverity::Info => "ℹ".blue(),
            };

            println!("    {} {}", icon, issue.message);

            if let Some(suggestion) = &issue.suggestion {
                println!("      {} {}", "→".dimmed(), suggestion.dimmed());
            }
        }
    }

    // Summary
    println!();
    println!("{}", "Summary:".bold().underline());

    if errors > 0 {
        print_error(format!("{} error(s) found", errors));
    }
    if warnings > 0 {
        print_warning(format!("{} warning(s) found", warnings));
    }
    if infos > 0 {
        print_info(format!("{} info message(s)", infos));
    }

    if errors == 0 && warnings == 0 {
        println!();
        println!(
            "{}",
            "╔═══════════════════════════════════════════════════════════════╗"
                .green()
                .bold()
        );
        println!(
            "{}",
            "║              All Systems Operational!                         ║"
                .green()
                .bold()
        );
        println!(
            "{}",
            "╚═══════════════════════════════════════════════════════════════╝"
                .green()
                .bold()
        );
    } else {
        println!();
        println!(
            "Run 'tinyrobot doctor --fix' to automatically fix some issues (not yet implemented)"
        );
    }

    Ok(())
}

// Individual check functions

async fn check_configuration() -> Result<Vec<Issue>, Box<dyn std::error::Error>> {
    let mut issues = Vec::new();

    let config_path = get_config_dir().join("tinyrobot.json");

    // Check if config exists
    if !config_path.exists() {
        issues.push(
            Issue::warning(
                "Configuration",
                format!("Configuration file not found: {}", config_path.display()),
            )
            .with_suggestion("Run 'tinyrobot onboard' to create initial configuration"),
        );
        return Ok(issues);
    }

    // Check config file permissions
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = fs::metadata(&config_path) {
            let perms = metadata.permissions().mode();
            if perms & 0o077 != 0 {
                issues.push(
                    Issue::warning(
                        "Configuration",
                        "Configuration file has overly permissive permissions",
                    )
                    .with_suggestion(format!("Run: chmod 600 {}", config_path.display())),
                );
            }
        }
    }

    // Try to load and validate config
    match load_config() {
        Ok(config) => {
            issues.push(Issue::info(
                "Configuration",
                "Configuration file is valid JSON/JSON5",
            ));

            // Validate structure
            let validation_issues = validate_config(&config);
            for issue in validation_issues {
                issues.push(
                    Issue::warning("Configuration", issue.message)
                        .with_suggestion(format!("Check configuration at path: {}", issue.path)),
                );
            }

            // Check for required sections
            if config.get("models").is_none() {
                issues.push(
                    Issue::warning("Configuration", "No models configured")
                        .with_suggestion("Run 'tinyrobot models add' to configure LLM providers"),
                );
            }

            if config.get("channels").is_none() {
                issues.push(
                    Issue::info("Configuration", "No channels configured").with_suggestion(
                        "Run 'tinyrobot channels add' to configure messaging channels",
                    ),
                );
            }
        }
        Err(e) => {
            issues.push(
                Issue::error(
                    "Configuration",
                    format!("Failed to load configuration: {}", e),
                )
                .with_suggestion("Check your configuration file for syntax errors"),
            );
        }
    }

    Ok(issues)
}

async fn check_directories() -> Result<Vec<Issue>, Box<dyn std::error::Error>> {
    let mut issues = Vec::new();

    let dirs = vec![
        ("Config", get_config_dir()),
        ("Data", get_data_dir()),
        ("Cache", get_cache_dir()),
    ];

    for (name, dir) in dirs {
        if dir.exists() {
            // Check read/write permissions
            let can_read = dir.read_dir().is_ok();
            let can_write = fs::create_dir_all(&dir).is_ok();

            if !can_read {
                issues.push(
                    Issue::error(
                        "Directories",
                        format!("Cannot read from {} directory", name),
                    )
                    .with_suggestion(format!("Check permissions on: {}", dir.display())),
                );
            } else if !can_write {
                issues.push(
                    Issue::error("Directories", format!("Cannot write to {} directory", name))
                        .with_suggestion(format!("Check permissions on: {}", dir.display())),
                );
            } else {
                issues.push(Issue::info(
                    "Directories",
                    format!("{} directory is accessible: {}", name, dir.display()),
                ));
            }
        } else {
            // Try to create directory
            match fs::create_dir_all(&dir) {
                Ok(_) => {
                    issues.push(Issue::info(
                        "Directories",
                        format!("Created {} directory: {}", name, dir.display()),
                    ));
                }
                Err(e) => {
                    issues.push(
                        Issue::error(
                            "Directories",
                            format!("Cannot create {} directory: {}", name, e),
                        )
                        .with_suggestion("Check parent directory permissions"),
                    );
                }
            }
        }
    }

    Ok(issues)
}

async fn check_disk_space() -> Result<Vec<Issue>, Box<dyn std::error::Error>> {
    let mut issues = Vec::new();

    // Get disk space for data directory
    let data_dir = get_data_dir();

    #[cfg(unix)]
    {
        use std::process::Command;

        if let Ok(output) = Command::new("df")
            .args(["-k", &data_dir.to_string_lossy()])
            .output()
        {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let lines: Vec<&str> = stdout.lines().collect();

            if lines.len() >= 2 {
                let parts: Vec<&str> = lines[1].split_whitespace().collect();
                if parts.len() >= 4 {
                    if let Ok(available_kb) = parts[3].parse::<u64>() {
                        let available_mb = available_kb / 1024;
                        let available_gb = available_mb / 1024;

                        if available_gb < 1 {
                            issues.push(
                                Issue::error(
                                    "Disk Space",
                                    format!("Low disk space: {} MB available", available_mb),
                                )
                                .with_suggestion("Free up disk space or move data directory"),
                            );
                        } else if available_gb < 5 {
                            issues.push(Issue::warning(
                                "Disk Space",
                                format!("Disk space is getting low: {} GB available", available_gb),
                            ));
                        } else {
                            issues.push(Issue::info(
                                "Disk Space",
                                format!("{} GB available", available_gb),
                            ));
                        }
                    }
                }
            }
        }
    }

    #[cfg(windows)]
    {
        // Windows disk space check would go here
        issues.push(Issue::info(
            "Disk Space",
            "Disk space check not implemented for Windows",
        ));
    }

    Ok(issues)
}

async fn check_providers() -> Result<Vec<Issue>, Box<dyn std::error::Error>> {
    let mut issues = Vec::new();

    let config = match load_config() {
        Ok(c) => c,
        Err(_) => return Ok(issues),
    };

    let providers = config
        .get("models")
        .and_then(|m| m.get("providers"))
        .and_then(|p| p.as_object());

    match providers {
        Some(provs) if !provs.is_empty() => {
            for (provider_id, provider_config) in provs {
                // Check if API key is present
                let has_key = provider_config.get("apiKey").is_some()
                    || provider_config.get("api_key").is_some();

                if !has_key && provider_id != "ollama" {
                    issues.push(
                        Issue::warning(
                            "Providers",
                            format!("{} provider has no API key configured", provider_id),
                        )
                        .with_suggestion(format!(
                            "Run 'tinyrobot models add {}' to configure API key",
                            provider_id
                        )),
                    );
                    continue;
                }

                // Test connection
                match test_provider_connection(provider_id, provider_config).await {
                    Ok(true) => {
                        issues.push(Issue::info(
                            "Providers",
                            format!("{} connection successful", provider_id),
                        ));
                    }
                    Ok(false) => {
                        issues.push(
                            Issue::error("Providers", format!("{} connection failed", provider_id))
                                .with_suggestion("Check your API key and network connection"),
                        );
                    }
                    Err(e) => {
                        issues.push(
                            Issue::warning(
                                "Providers",
                                format!("Could not test {} connection: {}", provider_id, e),
                            )
                            .with_suggestion("Network may be unavailable"),
                        );
                    }
                }
            }
        }
        _ => {
            issues.push(
                Issue::warning("Providers", "No LLM providers configured")
                    .with_suggestion("Run 'tinyrobot models add' to configure a provider"),
            );
        }
    }

    Ok(issues)
}

async fn check_channels() -> Result<Vec<Issue>, Box<dyn std::error::Error>> {
    let mut issues = Vec::new();

    let config = match load_config() {
        Ok(c) => c,
        Err(_) => return Ok(issues),
    };

    let channels = config.get("channels").and_then(|c| c.as_object());

    match channels {
        Some(chans) if !chans.is_empty() => {
            for (channel_id, channel_config) in chans {
                let enabled = channel_config
                    .get("enabled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);

                if !enabled {
                    issues.push(Issue::info(
                        "Channels",
                        format!("{} channel is disabled", channel_id),
                    ));
                    continue;
                }

                // Test connection for known channel types
                match test_channel_connection(channel_id, channel_config).await {
                    Ok(true) => {
                        issues.push(Issue::info(
                            "Channels",
                            format!("{} connection successful", channel_id),
                        ));
                    }
                    Ok(false) => {
                        issues.push(
                            Issue::warning(
                                "Channels",
                                format!("{} connection test failed", channel_id),
                            )
                            .with_suggestion("Check channel configuration"),
                        );
                    }
                    Err(_) => {
                        // Some channels can't be tested without full context
                    }
                }
            }
        }
        _ => {
            issues.push(
                Issue::info("Channels", "No messaging channels configured")
                    .with_suggestion("Run 'tinyrobot channels add' to configure channels"),
            );
        }
    }

    Ok(issues)
}

async fn check_environment() -> Result<Vec<Issue>, Box<dyn std::error::Error>> {
    let mut issues = Vec::new();

    // Check Rust version (if cargo is available)
    if let Ok(output) = std::process::Command::new("rustc")
        .arg("--version")
        .output()
    {
        let version = String::from_utf8_lossy(&output.stdout);
        issues.push(Issue::info(
            "Environment",
            format!("Rust version: {}", version.trim()),
        ));
    }

    // Check for required environment variables
    let important_vars = [
        "ANTHROPIC_API_KEY",
        "OPENAI_API_KEY",
        "TELEGRAM_BOT_TOKEN",
        "DISCORD_BOT_TOKEN",
    ];

    for var in &important_vars {
        if std::env::var(var).is_ok() {
            issues.push(Issue::info("Environment", format!("{} is set", var)));
        }
    }

    // Check for Chrome (for browser automation)
    let chrome_paths = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
    ];

    let chrome_found = chrome_paths.iter().any(|p| Path::new(p).exists());
    if chrome_found {
        issues.push(Issue::info(
            "Environment",
            "Chrome/Chromium found (browser automation available)",
        ));
    } else {
        issues.push(
            Issue::info("Environment", "Chrome/Chromium not found")
                .with_suggestion("Install Chrome for browser automation features"),
        );
    }

    // Check network connectivity
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()?;

    match client.get("https://api.github.com").send().await {
        Ok(_) => {
            issues.push(Issue::info("Environment", "Internet connectivity OK"));
        }
        Err(_) => {
            issues.push(Issue::warning(
                "Environment",
                "Limited internet connectivity",
            ));
        }
    }

    Ok(issues)
}

// Helper functions

async fn test_provider_connection(
    provider_id: &str,
    config: &serde_json::Value,
) -> Result<bool, Box<dyn std::error::Error>> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()?;

    match provider_id {
        "anthropic" => {
            if let Some(api_key) = config.get("apiKey").and_then(|v| v.as_str()) {
                let resp = client
                    .get("https://api.anthropic.com/v1/models")
                    .header("x-api-key", api_key)
                    .header("anthropic-version", "2023-06-01")
                    .send()
                    .await?;
                return Ok(resp.status().is_success());
            }
        }
        "openai" => {
            if let Some(api_key) = config.get("apiKey").and_then(|v| v.as_str()) {
                let resp = client
                    .get("https://api.openai.com/v1/models")
                    .header("Authorization", format!("Bearer {}", api_key))
                    .send()
                    .await?;
                return Ok(resp.status().is_success());
            }
        }
        "ollama" => {
            if let Some(host) = config.get("host").and_then(|v| v.as_str()) {
                let resp = client.get(format!("{}/api/tags", host)).send().await?;
                return Ok(resp.status().is_success());
            }
        }
        _ => {}
    }

    Ok(false)
}

async fn test_channel_connection(
    channel_id: &str,
    config: &serde_json::Value,
) -> Result<bool, Box<dyn std::error::Error>> {
    match channel_id {
        "telegram" => {
            if let Some(token) = config.get("bot_token").and_then(|v| v.as_str()) {
                let client = reqwest::Client::new();
                let url = format!("https://api.telegram.org/bot{}/getMe", token);
                let resp = client.get(&url).send().await?;
                if resp.status().is_success() {
                    let json: serde_json::Value = resp.json().await?;
                    return Ok(json.get("ok").and_then(|v| v.as_bool()).unwrap_or(false));
                }
            }
            Ok(false)
        }
        "discord" => {
            if let Some(token) = config.get("bot_token").and_then(|v| v.as_str()) {
                let client = reqwest::Client::new();
                let resp = client
                    .get("https://discord.com/api/v10/users/@me")
                    .header("Authorization", format!("Bot {}", token))
                    .send()
                    .await?;
                Ok(resp.status().is_success())
            } else {
                Ok(false)
            }
        }
        _ => Ok(false),
    }
}
