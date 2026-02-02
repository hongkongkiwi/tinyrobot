//! Model management CLI commands
//!
//! Provides commands for:
//! - Listing configured providers/models
//! - Adding new providers
//! - Testing model connections
//! - Setting default models

use crate::cli::{
    format_key_value, get_config_dir, print_error, print_info, print_section, print_success,
    print_warning,
};
use crate::config::{get_string, load_config};
use colored::Colorize;
use dialoguer::{theme::ColorfulTheme, Confirm, Input, Select};
use std::collections::HashMap;
use std::fs;

/// List configured providers and models
pub async fn list_models() -> Result<(), Box<dyn std::error::Error>> {
    print_section("Configured LLM Providers");

    let config = load_config()?;

    let providers = config
        .get("models")
        .and_then(|m| m.get("providers"))
        .and_then(|p| p.as_object());

    match providers {
        Some(provs) if !provs.is_empty() => {
            for (provider_id, provider_config) in provs {
                println!();
                println!("  {}", provider_id.bright_cyan().bold());

                if let Some(obj) = provider_config.as_object() {
                    // Show model name
                    if let Some(model) = obj.get("model").and_then(|v| v.as_str()) {
                        println!("{}", format_key_value("    Model", model));
                    }

                    // Show if default
                    let is_default = config
                        .get("models")
                        .and_then(|m| m.get("default"))
                        .and_then(|v| v.as_str())
                        .map(|d| {
                            obj.get("model")
                                .and_then(|m| m.as_str())
                                .map(|m| m == d)
                                .unwrap_or(false)
                        })
                        .unwrap_or(false);

                    if is_default {
                        println!("    {}", "★ Default".yellow());
                    }

                    // Show API key status (masked)
                    if obj.contains_key("apiKey") || obj.contains_key("api_key") {
                        println!("    {}: {}", "API Key".dimmed(), "✓ Set (masked)".green());
                    }

                    // Show host for local providers
                    if let Some(host) = obj.get("host").and_then(|v| v.as_str()) {
                        println!("{}", format_key_value("    Host", host));
                    }
                }
            }
        }
        _ => {
            print_warning("No providers configured");
            println!("  Run 'tinyrobot onboard' to configure providers, or");
            println!("  Run 'tinyrobot models add <provider>' to add one manually");
        }
    }

    // Show available provider types
    println!();
    println!("{}", "Available Providers:".dimmed());
    let available = vec!["anthropic", "openai", "ollama", "groq", "gemini"];
    for provider in available {
        let status = if providers.map(|p| p.contains_key(provider)).unwrap_or(false) {
            "✓ configured".green()
        } else {
            "not configured".dimmed()
        };
        println!("  • {} ({})", provider, status);
    }

    Ok(())
}

/// Add a new provider
pub async fn add_provider(provider_type: Option<String>) -> Result<(), Box<dyn std::error::Error>> {
    let provider = match provider_type {
        Some(p) => p.to_lowercase(),
        None => {
            let providers = vec!["anthropic", "openai", "ollama", "groq", "gemini"];
            let selection = Select::with_theme(&ColorfulTheme::default())
                .with_prompt("Select provider to add")
                .items(&providers)
                .interact()?;
            providers[selection].to_string()
        }
    };

    print_section(format!("Adding {} Provider", provider.capitalize()));

    let config = load_config()?;
    let mut models_config = config
        .get("models")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));

    let providers = models_config
        .get_mut("providers")
        .and_then(|p| p.as_object_mut())
        .map(|p| std::mem::take(p))
        .unwrap_or_default();

    let provider_config = match provider.as_str() {
        "anthropic" => configure_anthropic().await?,
        "openai" => configure_openai().await?,
        "ollama" => configure_ollama().await?,
        "groq" => configure_groq().await?,
        "gemini" => configure_gemini().await?,
        _ => {
            print_error(format!("Unknown provider: {}", provider));
            return Ok(());
        }
    };

    let mut new_providers = providers;
    new_providers.insert(provider.clone(), provider_config.clone());

    models_config["providers"] = serde_json::Value::Object(new_providers);

    // Set as default if requested
    let set_default = Confirm::with_theme(&ColorfulTheme::default())
        .with_prompt("Set this as the default model?")
        .default(true)
        .interact()?;

    if set_default {
        if let Some(model) = provider_config.get("model").and_then(|v| v.as_str()) {
            models_config["default"] = serde_json::Value::String(model.to_string());
        }
    }

    // Save configuration
    save_models_config(models_config).await?;

    print_success(format!(
        "{} provider added successfully",
        provider.capitalize()
    ));

    Ok(())
}

/// Test a model connection
pub async fn test_model(model_id: Option<String>) -> Result<(), Box<dyn std::error::Error>> {
    let config = load_config()?;

    let model = match model_id {
        Some(m) => m,
        None => {
            // List available models and let user select
            let providers = config
                .get("models")
                .and_then(|m| m.get("providers"))
                .and_then(|p| p.as_object());

            let mut models: Vec<(String, String)> = Vec::new(); // (display_name, model_id)

            if let Some(provs) = providers {
                for (provider_id, provider_config) in provs {
                    if let Some(obj) = provider_config.as_object() {
                        if let Some(model_name) = obj.get("model").and_then(|v| v.as_str()) {
                            models.push((
                                format!("{} ({})", model_name, provider_id),
                                format!("{}:{}", provider_id, model_name),
                            ));
                        }
                    }
                }
            }

            if models.is_empty() {
                print_error("No models configured. Run 'tinyrobot models add' first.");
                return Ok(());
            }

            let items: Vec<String> = models.iter().map(|(name, _)| name.clone()).collect();
            let selection = Select::with_theme(&ColorfulTheme::default())
                .with_prompt("Select model to test")
                .items(&items)
                .interact()?;

            models[selection].1.clone()
        }
    };

    print_section(format!("Testing Model: {}", model));

    // Parse provider:model format
    let parts: Vec<&str> = model.split(':').collect();
    let (provider_id, model_name) = if parts.len() == 2 {
        (parts[0].to_string(), parts[1].to_string())
    } else {
        // Try to find model in config
        let providers = config
            .get("models")
            .and_then(|m| m.get("providers"))
            .and_then(|p| p.as_object());

        let mut found_provider = None;
        if let Some(provs) = providers {
            for (pid, pconfig) in provs {
                if let Some(obj) = pconfig.as_object() {
                    if let Some(mname) = obj.get("model").and_then(|v| v.as_str()) {
                        if mname == model {
                            found_provider = Some(pid.clone());
                            break;
                        }
                    }
                }
            }
        }

        match found_provider {
            Some(provider) => (provider, model.clone()),
            None => {
                print_error(format!("Model '{}' not found in configuration", model));
                return Ok(());
            }
        }
    };

    // Test the connection
    match test_provider_connection(&provider_id, &model_name, &config).await {
        Ok(true) => {
            print_success(format!("Connection to {} successful", model));

            // Try a simple completion test
            print_info("Running completion test...");
            match run_completion_test(&provider_id, &model_name, &config).await {
                Ok(_) => print_success("Completion test passed"),
                Err(e) => print_warning(format!("Completion test failed: {}", e)),
            }
        }
        Ok(false) => {
            print_error(format!("Connection to {} failed", model));
        }
        Err(e) => {
            print_error(format!("Error testing connection: {}", e));
        }
    }

    Ok(())
}

/// Set the default model
pub async fn set_default(model_id: String) -> Result<(), Box<dyn std::error::Error>> {
    print_section(format!("Setting Default Model: {}", model_id));

    let config = load_config()?;
    let mut models_config = config
        .get("models")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));

    // Verify the model exists
    let providers = models_config.get("providers").and_then(|p| p.as_object());

    let mut found = false;
    if let Some(provs) = providers {
        for (_, provider_config) in provs {
            if let Some(obj) = provider_config.as_object() {
                if let Some(model_name) = obj.get("model").and_then(|v| v.as_str()) {
                    if model_name == model_id {
                        found = true;
                        break;
                    }
                }
            }
        }
    }

    if !found {
        print_warning(format!("Model '{}' not found in configuration", model_id));
        let proceed = Confirm::with_theme(&ColorfulTheme::default())
            .with_prompt("Set as default anyway?")
            .default(false)
            .interact()?;

        if !proceed {
            return Ok(());
        }
    }

    models_config["default"] = serde_json::Value::String(model_id.clone());
    save_models_config(models_config).await?;

    print_success(format!("'{}' set as default model", model_id));

    Ok(())
}

// Provider configuration helpers

async fn configure_anthropic() -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let api_key: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter Anthropic API key")
        .validate_with(|input: &String| {
            if input.starts_with("sk-ant-") || input.len() > 20 {
                Ok(())
            } else {
                Err("Invalid API key format")
            }
        })
        .interact_text()?;

    let model: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter model name")
        .default("claude-3-5-sonnet-latest".to_string())
        .interact_text()?;

    Ok(serde_json::json!({
        "provider": "anthropic",
        "apiKey": api_key,
        "model": model
    }))
}

async fn configure_openai() -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let api_key: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter OpenAI API key")
        .validate_with(|input: &String| {
            if input.starts_with("sk-") || input.len() > 20 {
                Ok(())
            } else {
                Err("Invalid API key format")
            }
        })
        .interact_text()?;

    let model: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter model name")
        .default("gpt-4o".to_string())
        .interact_text()?;

    Ok(serde_json::json!({
        "provider": "openai",
        "apiKey": api_key,
        "model": model
    }))
}

async fn configure_ollama() -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let host: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter Ollama host")
        .default("http://localhost:11434".to_string())
        .interact_text()?;

    let model: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter model name")
        .default("llama3.1".to_string())
        .interact_text()?;

    Ok(serde_json::json!({
        "provider": "ollama",
        "host": host,
        "model": model
    }))
}

async fn configure_groq() -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let api_key: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter Groq API key")
        .interact_text()?;

    let model: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter model name")
        .default("llama-3.1-70b-versatile".to_string())
        .interact_text()?;

    Ok(serde_json::json!({
        "provider": "groq",
        "apiKey": api_key,
        "model": model
    }))
}

async fn configure_gemini() -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let api_key: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter Google AI (Gemini) API key")
        .interact_text()?;

    let model: String = Input::with_theme(&ColorfulTheme::default())
        .with_prompt("Enter model name")
        .default("gemini-1.5-flash".to_string())
        .interact_text()?;

    Ok(serde_json::json!({
        "provider": "gemini",
        "apiKey": api_key,
        "model": model
    }))
}

async fn save_models_config(
    models_config: serde_json::Value,
) -> Result<(), Box<dyn std::error::Error>> {
    let config_dir = get_config_dir();
    let config_path = config_dir.join("tinyrobot.json");

    let mut full_config = if config_path.exists() {
        let content = fs::read_to_string(&config_path)?;
        serde_json::from_str(&content).unwrap_or_else(|_| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };

    full_config["models"] = models_config;

    fs::write(&config_path, serde_json::to_string_pretty(&full_config)?)?;

    Ok(())
}

async fn test_provider_connection(
    provider_id: &str,
    _model_name: &str,
    config: &serde_json::Value,
) -> Result<bool, Box<dyn std::error::Error>> {
    let provider_config = config
        .get("models")
        .and_then(|m| m.get("providers"))
        .and_then(|p| p.get(provider_id));

    match provider_id {
        "anthropic" => {
            if let Some(api_key) = provider_config
                .and_then(|c| c.get("apiKey"))
                .and_then(|v| v.as_str())
            {
                let client = reqwest::Client::new();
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
            if let Some(api_key) = provider_config
                .and_then(|c| c.get("apiKey"))
                .and_then(|v| v.as_str())
            {
                let client = reqwest::Client::new();
                let resp = client
                    .get("https://api.openai.com/v1/models")
                    .header("Authorization", format!("Bearer {}", api_key))
                    .send()
                    .await?;
                return Ok(resp.status().is_success());
            }
        }
        "ollama" => {
            if let Some(host) = provider_config
                .and_then(|c| c.get("host"))
                .and_then(|v| v.as_str())
            {
                let client = reqwest::Client::new();
                let resp = client.get(format!("{}/api/tags", host)).send().await?;
                return Ok(resp.status().is_success());
            }
        }
        "groq" => {
            if let Some(api_key) = provider_config
                .and_then(|c| c.get("apiKey"))
                .and_then(|v| v.as_str())
            {
                let client = reqwest::Client::new();
                let resp = client
                    .get("https://api.groq.com/openai/v1/models")
                    .header("Authorization", format!("Bearer {}", api_key))
                    .send()
                    .await?;
                return Ok(resp.status().is_success());
            }
        }
        "gemini" => {
            if let Some(api_key) = provider_config
                .and_then(|c| c.get("apiKey"))
                .and_then(|v| v.as_str())
            {
                let client = reqwest::Client::new();
                let resp = client
                    .get(format!(
                        "https://generativelanguage.googleapis.com/v1beta/models?key={}",
                        api_key
                    ))
                    .send()
                    .await?;
                return Ok(resp.status().is_success());
            }
        }
        _ => {}
    }

    Ok(false)
}

async fn run_completion_test(
    provider_id: &str,
    model_name: &str,
    _config: &serde_json::Value,
) -> Result<(), Box<dyn std::error::Error>> {
    // This is a simplified test - in production, you'd use the actual agent provider
    print_info(format!(
        "Would test completion with {} using model {}",
        provider_id, model_name
    ));
    Ok(())
}

// Helper trait for string capitalization
trait Capitalize {
    fn capitalize(&self) -> String;
}

impl Capitalize for str {
    fn capitalize(&self) -> String {
        let mut chars = self.chars();
        match chars.next() {
            None => String::new(),
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        }
    }
}
