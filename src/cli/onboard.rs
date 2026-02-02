//! Interactive onboarding wizard for tinyrobot
//!
//! Guides users through initial setup:
//! - Detecting available channels
//! - Configuring API keys
//! - Setting up first agent
//! - Testing connections

use crate::channels::config::{ChannelConfig, ChannelType};
use crate::cli::{
    get_config_dir, print_error, print_info, print_section, print_success, print_warning,
};
use colored::Colorize;
use dialoguer::{theme::ColorfulTheme, Confirm, Input, MultiSelect, Select};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

/// Run the interactive onboarding wizard
pub async fn run_wizard() -> Result<(), Box<dyn std::error::Error>> {
    println!();
    println!(
        "{}",
        "╔═══════════════════════════════════════════════════════════════╗"
            .cyan()
            .bold()
    );
    println!(
        "{}",
        "║           Welcome to tinyrobot Setup Wizard                   ║"
            .cyan()
            .bold()
    );
    println!(
        "{}",
        "╚═══════════════════════════════════════════════════════════════╝"
            .cyan()
            .bold()
    );
    println!();
    println!("This wizard will help you configure tinyrobot for first use.");
    println!();

    // Step 1: Configuration directory
    let config_dir = get_config_dir();
    print_section("Step 1: Configuration Directory");
    println!("Configuration will be stored in: {}", config_dir.display());

    if !config_dir.exists() {
        fs::create_dir_all(&config_dir)?;
        print_success("Created configuration directory");
    } else {
        print_info("Configuration directory already exists");
    }

    // Step 2: Detect available channels
    print_section("Step 2: Channel Detection");
    let detected_channels = detect_available_channels().await;

    if detected_channels.is_empty() {
        print_warning("No channels with pre-configured credentials detected");
        println!("You'll need to configure channels manually or set up API keys.");
    } else {
        print_success(format!(
            "Detected {} channel(s) with credentials",
            detected_channels.len()
        ));
        for channel in &detected_channels {
            println!("  • {}", channel.bright_green());
        }
    }

    // Step 3: Select channels to configure
    print_section("Step 3: Configure Channels");
    let available_channel_types = vec![
        ("telegram", "Telegram Bot"),
        ("discord", "Discord Bot"),
        ("slack", "Slack App"),
        ("webhook", "Webhook"),
        ("console", "Console (local)"),
    ];

    let selections: Vec<usize> = MultiSelect::with_theme(&ColorfulTheme::default())
        .with_prompt("Select channels to configure (use space to select, enter to confirm)")
        .items(
            &available_channel_types
                .iter()
                .map(|(id, name)| format!("{} - {}", id, name))
                .collect::<Vec<_>>(),
        )
        .defaults(&[false; 5])
        .interact()?;

    let mut channel_configs: HashMap<String, serde_json::Value> = HashMap::new();

    for idx in selections {
        let (channel_id, channel_name) = available_channel_types[idx];
        println!();
        println!("{}", format!("Configuring {}", channel_name).cyan().bold());

        match channel_id {
            "telegram" => {
                if let Some(config) = configure_telegram().await? {
                    channel_configs.insert(channel_id.to_string(), config);
                }
            }
            "discord" => {
                if let Some(config) = configure_discord().await? {
                    channel_configs.insert(channel_id.to_string(), config);
                }
            }
            "slack" => {
                if let Some(config) = configure_slack().await? {
                    channel_configs.insert(channel_id.to_string(), config);
                }
            }
            "webhook" => {
                if let Some(config) = configure_webhook().await? {
                    channel_configs.insert(channel_id.to_string(), config);
                }
            }
            "console" => {
                channel_configs.insert(
                    channel_id.to_string(),
                    serde_json::json!({
                        "enabled": true,
                        "prompt": "> "
                    }),
                );
                print_success("Console channel configured");
            }
            _ => {}
        }
    }

    // Step 4: Configure LLM provider
    print_section("Step 4: LLM Provider Configuration");
    let provider = Select::with_theme(&ColorfulTheme::default())
        .with_prompt("Select your LLM provider")
        .items(&[
            "Anthropic (Claude)",
            "OpenAI (GPT)",
            "Ollama (Local)",
            "Skip for now",
        ])
        .default(0)
        .interact()?;

    let mut model_config = serde_json::json!({});

    match provider {
        0 => {
            let api_key: String = Input::with_theme(&ColorfulTheme::default())
                .with_prompt("Enter your Anthropic API key")
                .validate_with(|input: &String| {
                    if input.starts_with("sk-ant-") || input.len() > 20 {
                        Ok(())
                    } else {
                        Err("API key should start with 'sk-ant-' or be a valid key")
                    }
                })
                .interact_text()?;

            let model: String = Input::with_theme(&ColorfulTheme::default())
                .with_prompt("Enter model name (default: claude-3-5-sonnet-latest)")
                .default("claude-3-5-sonnet-latest".to_string())
                .interact_text()?;

            model_config = serde_json::json!({
                "provider": "anthropic",
                "apiKey": api_key,
                "model": model,
                "default": true
            });
            print_success("Anthropic provider configured");
        }
        1 => {
            let api_key: String = Input::with_theme(&ColorfulTheme::default())
                .with_prompt("Enter your OpenAI API key")
                .validate_with(|input: &String| {
                    if input.starts_with("sk-") || input.len() > 20 {
                        Ok(())
                    } else {
                        Err("API key should start with 'sk-' or be a valid key")
                    }
                })
                .interact_text()?;

            let model: String = Input::with_theme(&ColorfulTheme::default())
                .with_prompt("Enter model name (default: gpt-4o)")
                .default("gpt-4o".to_string())
                .interact_text()?;

            model_config = serde_json::json!({
                "provider": "openai",
                "apiKey": api_key,
                "model": model,
                "default": true
            });
            print_success("OpenAI provider configured");
        }
        2 => {
            let host: String = Input::with_theme(&ColorfulTheme::default())
                .with_prompt("Enter Ollama host (default: http://localhost:11434)")
                .default("http://localhost:11434".to_string())
                .interact_text()?;

            let model: String = Input::with_theme(&ColorfulTheme::default())
                .with_prompt("Enter model name (default: llama3.1)")
                .default("llama3.1".to_string())
                .interact_text()?;

            model_config = serde_json::json!({
                "provider": "ollama",
                "host": host,
                "model": model,
                "default": true
            });
            print_success("Ollama provider configured");
        }
        _ => {
            print_info("Skipping LLM provider configuration");
        }
    }

    // Step 5: Test connections
    print_section("Step 5: Testing Connections");

    if !channel_configs.is_empty() {
        println!("Testing channel connections...");
        for (channel_id, config) in &channel_configs {
            match test_channel_connection(channel_id, config).await {
                Ok(true) => print_success(format!("{} connection successful", channel_id)),
                Ok(false) => {
                    print_warning(format!("{} connection test skipped or failed", channel_id))
                }
                Err(e) => print_error(format!("{} connection error: {}", channel_id, e)),
            }
        }
    }

    // Step 6: Save configuration
    print_section("Step 6: Save Configuration");

    let save = Confirm::with_theme(&ColorfulTheme::default())
        .with_prompt("Save this configuration?")
        .default(true)
        .interact()?;

    if save {
        let config_path = config_dir.join("config.json");

        let provider_key = model_config
            .get("provider")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();

        let mut providers = serde_json::Map::new();
        providers.insert(provider_key, model_config.clone());

        let full_config = serde_json::json!({
            "channels": channel_configs,
            "models": {
                "providers": providers,
                "default": model_config.get("model").unwrap_or(&serde_json::Value::Null)
            },
            "gateway": {
                "port": 8080,
                "host": "127.0.0.1"
            }
        });

        fs::write(&config_path, serde_json::to_string_pretty(&full_config)?)?;
        print_success(format!("Configuration saved to {}", config_path.display()));

        // Set restrictive permissions on config file
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&config_path)?.permissions();
            perms.set_mode(0o600);
            fs::set_permissions(&config_path, perms)?;
        }
    } else {
        print_info("Configuration not saved");
    }

    // Final message
    println!();
    println!(
        "{}",
        "╔═══════════════════════════════════════════════════════════════╗"
            .green()
            .bold()
    );
    println!(
        "{}",
        "║              Setup Complete!                                  ║"
            .green()
            .bold()
    );
    println!(
        "{}",
        "╚═══════════════════════════════════════════════════════════════╝"
            .green()
            .bold()
    );
    println!();
    println!("Next steps:");
    println!(
        "  1. Review your configuration: {}",
        get_config_dir().join("tinyrobot.json").display()
    );
    println!("  2. Start the server: tinyrobot start");
    println!("  3. Check status: tinyrobot status --health");
    println!();

    Ok(())
}

/// Detect available channels based on environment
async fn detect_available_channels() -> Vec<String> {
    let mut detected = Vec::new();

    // Check for common environment variables
    if std::env::var("TELEGRAM_BOT_TOKEN").is_ok() {
        detected.push("Telegram".to_string());
    }
    if std::env::var("DISCORD_BOT_TOKEN").is_ok() {
        detected.push("Discord".to_string());
    }
    if std::env::var("SLACK_BOT_TOKEN").is_ok() {
        detected.push("Slack".to_string());
    }
    if std::env::var("ANTHROPIC_API_KEY").is_ok() || std::env::var("OPENAI_API_KEY").is_ok() {
        detected.push("LLM Provider".to_string());
    }

    detected
}

/// Configure Telegram channel
async fn configure_telegram() -> Result<Option<serde_json::Value>, Box<dyn std::error::Error>> {
    let token: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter your Telegram bot token (from @BotFather)")
        .validate_with(|input: &String| {
            if input.len() > 20 && input.contains(':') {
                Ok(())
            } else {
                Err("Invalid bot token format. Should be like '123456:ABC-DEF...'")
            }
        })
        .interact_text()?;

    let webhook: bool = Confirm::with_theme(&ColorfulTheme::default())
        .with_prompt("Use webhook? (No = use polling)")
        .default(false)
        .interact()?;

    let mut config = serde_json::json!({
        "bot_token": token,
        "enabled": true
    });

    if webhook {
        let webhook_url: String = Input::with_theme(&ColorfulTheme::default())
            .with_prompt("Enter webhook URL")
            .interact_text()?;
        config["webhook_url"] = serde_json::Value::String(webhook_url);
    }

    print_success("Telegram configured");
    Ok(Some(config))
}

/// Configure Discord channel
async fn configure_discord() -> Result<Option<serde_json::Value>, Box<dyn std::error::Error>> {
    let token: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter your Discord bot token")
        .interact_text()?;

    let app_id: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter your Discord application ID")
        .interact_text()?;

    let config = serde_json::json!({
        "bot_token": token,
        "application_id": app_id,
        "enabled": true
    });

    print_success("Discord configured");
    Ok(Some(config))
}

/// Configure Slack channel
async fn configure_slack() -> Result<Option<serde_json::Value>, Box<dyn std::error::Error>> {
    let bot_token: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter your Slack bot token (starts with xoxb-)")
        .validate_with(|input: &String| {
            if input.starts_with("xoxb-") {
                Ok(())
            } else {
                Err("Bot token should start with 'xoxb-'")
            }
        })
        .interact_text()?;

    let signing_secret: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter your Slack signing secret")
        .interact_text()?;

    let socket_mode: bool = Confirm::with_theme(&ColorfulTheme::default())
        .with_prompt("Use Socket Mode?")
        .default(false)
        .interact()?;

    let mut config = serde_json::json!({
        "bot_token": bot_token,
        "signing_secret": signing_secret,
        "enabled": true
    });

    if socket_mode {
        let app_token: String = Input::with_theme(&ColorfulTheme::default())
            .with_prompt("Enter your Slack app-level token (starts with xapp-)")
            .validate_with(|input: &String| {
                if input.starts_with("xapp-") {
                    Ok(())
                } else {
                    Err("App token should start with 'xapp-'")
                }
            })
            .interact_text()?;
        config["app_token"] = serde_json::Value::String(app_token);
        config["socket_mode"] = serde_json::Value::Bool(true);
    }

    print_success("Slack configured");
    Ok(Some(config))
}

/// Configure Webhook channel
async fn configure_webhook() -> Result<Option<serde_json::Value>, Box<dyn std::error::Error>> {
    let inbound_url: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter inbound webhook URL path (e.g., /webhooks/inbound)")
        .default("/webhooks/inbound".to_string())
        .interact_text()?;

    let use_secret = Confirm::with_theme(&ColorfulTheme::default())
        .with_prompt("Use webhook secret for verification?")
        .default(true)
        .interact()?;

    let mut config = serde_json::json!({
        "inbound_url": inbound_url,
        "enabled": true
    });

    if use_secret {
        let secret: String = Input::with_theme(&ColorfulTheme::default())
            .with_prompt("Enter webhook secret")
            .interact_text()?;
        config["secret"] = serde_json::Value::String(secret);
    }

    print_success("Webhook configured");
    Ok(Some(config))
}

/// Test a channel connection
async fn test_channel_connection(
    channel_id: &str,
    config: &serde_json::Value,
) -> Result<bool, Box<dyn std::error::Error>> {
    match channel_id {
        "telegram" => {
            if let Some(token) = config.get("bot_token").and_then(|v| v.as_str()) {
                let client = reqwest::Client::new();
                let url = format!("https://api.telegram.org/bot{}/getMe", token);
                match client.get(&url).send().await {
                    Ok(resp) => {
                        if resp.status().is_success() {
                            let json: serde_json::Value = resp.json().await?;
                            return Ok(json.get("ok").and_then(|v| v.as_bool()).unwrap_or(false));
                        }
                    }
                    Err(_) => return Ok(false),
                }
            }
            Ok(false)
        }
        "discord" => {
            if let Some(token) = config.get("bot_token").and_then(|v| v.as_str()) {
                let client = reqwest::Client::new();
                match client
                    .get("https://discord.com/api/v10/users/@me")
                    .header("Authorization", format!("Bot {}", token))
                    .send()
                    .await
                {
                    Ok(resp) => return Ok(resp.status().is_success()),
                    Err(_) => return Ok(false),
                }
            }
            Ok(false)
        }
        _ => Ok(false),
    }
}
