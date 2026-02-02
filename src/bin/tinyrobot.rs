//! TinyRobot - Main entry point
//!
//! CLI interface for managing the tinyrobot server.

#![allow(dead_code)]
#![allow(unused_imports)]

use clap::{Parser, Subcommand};
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::Arc;
use std::time::Duration;
use tinyrobot::channels;
use tinyrobot::channels::moltspace;
use tinyrobot::cli;
use tinyrobot::config;
use tinyrobot::context;
use tinyrobot::credentials;
use tinyrobot::hooks;
use tinyrobot::logging;
use tinyrobot::messages;
use tinyrobot::migrations;
use tinyrobot::net;
use tinyrobot::plugins;
use tinyrobot::server::http::{create_router_with_middleware, HttpConfig, MiddlewareConfig};
use tinyrobot::server::tls::{self, TlsConfig};
use tinyrobot::sessions;
use tokio::signal;
use tokio::time::sleep;
use tracing::{debug, error, info, warn};

/// Default bind address for the server
const DEFAULT_BIND: &str = "127.0.0.1:8080";

/// Default PID file location
fn default_pid_file() -> PathBuf {
    dirs::runtime_dir()
        .or_else(dirs::cache_dir)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("tinyrobot.pid")
}

/// CLI arguments
#[derive(Parser)]
#[command(name = "tinyrobot")]
#[command(about = "tinyrobot - your tiny robot assistant")]
#[command(version = env!("CARGO_PKG_VERSION"))]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Start the gateway server
    Start {
        /// Configuration file path
        #[arg(short, long, value_name = "FILE")]
        config: Option<PathBuf>,

        /// Bind address (host:port)
        #[arg(short, long, default_value = DEFAULT_BIND)]
        bind: SocketAddr,

        /// Enable development mode (localhost-only, no auth required)
        #[arg(long)]
        dev: bool,

        /// PID file location
        #[arg(long, default_value_os_t = default_pid_file())]
        pid_file: PathBuf,

        /// Enable control endpoints
        #[arg(long)]
        control: bool,

        /// Enable OpenAI compatibility endpoints
        #[arg(long)]
        openai: bool,

        /// Enable hooks API
        #[arg(long)]
        hooks: bool,

        /// Hooks authentication token (use TINYROBOT_HOOKS_TOKEN env var to avoid exposure in process list)
        #[arg(long, value_name = "TOKEN")]
        hooks_token: Option<String>,

        /// Gateway authentication token (use TINYROBOT_GATEWAY_TOKEN env var to avoid exposure in process list)
        #[arg(long, value_name = "TOKEN")]
        gateway_token: Option<String>,

        /// Gateway authentication password (use TINYROBOT_GATEWAY_PASSWORD env var to avoid exposure in process list)
        #[arg(long, value_name = "PASSWORD")]
        gateway_password: Option<String>,

        /// Control UI base path
        #[arg(long, default_value = "")]
        ui_base_path: String,

        /// Enable control UI
        #[arg(long)]
        ui: bool,

        /// Control UI dist path
        #[arg(long, default_value = "dist/control-ui")]
        ui_dist_path: PathBuf,

        /// Log level (overrides RUST_LOG)
        #[arg(short, long, value_name = "LEVEL")]
        log: Option<String>,

        /// Use insecure HTTP instead of HTTPS (development only - NOT FOR PRODUCTION)
        #[arg(long)]
        insecure_http: bool,

        /// Path to TLS certificate file (PEM format)
        #[arg(long, value_name = "PATH")]
        tls_cert: Option<PathBuf>,

        /// Path to TLS private key file (PEM format)
        #[arg(long, value_name = "PATH")]
        tls_key: Option<PathBuf>,

        /// Auto-generate self-signed certificate if not found
        #[arg(long)]
        tls_auto_gen: bool,
    },

    /// Stop the running gateway server
    Stop {
        /// PID file location
        #[arg(long, default_value_os_t = default_pid_file())]
        pid_file: PathBuf,

        /// Force kill if graceful shutdown fails
        #[arg(short, long)]
        force: bool,
    },

    /// Check gateway server status
    Status {
        /// PID file location
        #[arg(long, default_value_os_t = default_pid_file())]
        pid_file: PathBuf,

        /// Also check HTTP health endpoint
        #[arg(short, long)]
        health: bool,

        /// Gateway URL for health check
        #[arg(long, default_value = "http://127.0.0.1:8080")]
        url: String,
    },

    /// Configuration management
    Config {
        #[command(subcommand)]
        command: ConfigCommands,
    },

    /// Run database migrations
    Migrate {
        /// Database URL (defaults to SQLite in state directory)
        #[arg(short, long)]
        database_url: Option<String>,
    },

    /// Display version information
    Version,

    /// Interactive setup wizard
    Onboard,

    /// Model management
    Models {
        #[command(subcommand)]
        command: ModelsCommands,
    },

    /// Memory/RAG management
    Memory {
        #[command(subcommand)]
        command: MemoryCommands,
    },

    /// Channel management
    Channels {
        #[command(subcommand)]
        command: ChannelsCommands,
    },

    /// Browser automation
    Browser {
        #[command(subcommand)]
        command: BrowserCommands,
    },

    /// System diagnostics
    Doctor,

    /// Launch the TUI dashboard
    Tui {
        /// Gateway WebSocket URL (defaults to ws://127.0.0.1:8080)
        #[arg(long)]
        url: Option<String>,

        /// Gateway authentication token (if required)
        #[arg(long)]
        token: Option<String>,

        /// Gateway authentication password (if required)
        #[arg(long)]
        password: Option<String>,

        /// Session key (default: "main")
        #[arg(long, default_value = "main")]
        session: String,

        /// Agent timeout in seconds
        #[arg(long)]
        timeout: Option<u64>,
    },
}

#[derive(Subcommand)]
enum ConfigCommands {
    /// Validate configuration file
    Validate {
        /// Configuration file path
        #[arg(value_name = "FILE")]
        config: PathBuf,
    },

    /// Get a configuration value
    Get {
        /// Configuration key (dot notation)
        #[arg(value_name = "KEY")]
        key: String,

        /// Configuration file path
        #[arg(short, long, value_name = "FILE")]
        config: Option<PathBuf>,
    },

    /// Set a configuration value
    Set {
        /// Configuration key (dot notation)
        #[arg(value_name = "KEY")]
        key: String,

        /// Configuration value
        #[arg(value_name = "VALUE")]
        value: String,

        /// Configuration file path
        #[arg(short, long, value_name = "FILE")]
        config: Option<PathBuf>,
    },

    /// Generate JSON schema for configuration
    Schema,
}

#[derive(Subcommand)]
enum ModelsCommands {
    /// List configured providers/models
    List,

    /// Add a new provider
    Add {
        /// Provider type (anthropic, openai, ollama, groq, gemini)
        provider: Option<String>,
    },

    /// Test a model connection
    Test {
        /// Model ID to test (format: provider:model)
        model: Option<String>,
    },

    /// Set the default model
    Default {
        /// Model ID to set as default
        model: String,
    },
}

#[derive(Subcommand)]
enum MemoryCommands {
    /// Index files or directories
    Index {
        /// Path to index
        path: String,

        /// Index recursively
        #[arg(short, long)]
        recursive: bool,
    },

    /// Search memory
    Search {
        /// Search query
        query: String,

        /// Maximum number of results
        #[arg(short, long, default_value = "10")]
        limit: usize,
    },

    /// Show indexed documents status
    Status,

    /// Clear all indexed data
    Clear {
        /// Force without confirmation
        #[arg(short, long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum ChannelsCommands {
    /// List configured channels
    List,

    /// Add a new channel
    Add {
        /// Channel type (telegram, discord, slack, webhook, console)
        channel_type: Option<String>,
    },

    /// Test a channel connection
    Test {
        /// Channel ID to test
        channel_id: Option<String>,
    },

    /// Enable a channel
    Enable {
        /// Channel ID to enable
        channel_id: String,
    },

    /// Disable a channel
    Disable {
        /// Channel ID to disable
        channel_id: String,
    },
}

#[derive(Subcommand)]
enum BrowserCommands {
    /// Start browser session
    Start {
        /// Run in headless mode
        #[arg(long)]
        headless: bool,
    },

    /// Navigate to URL
    Navigate {
        /// URL to navigate to
        url: String,
    },

    /// Take a screenshot
    Screenshot {
        /// Output file path
        output: Option<String>,
    },

    /// Stop browser session
    Stop,
}

#[tokio::main]
async fn main() {
    // Set up panic hook for graceful crash handling
    std::panic::set_hook(Box::new(|info| {
        let payload = info.payload();
        let payload_str = payload.downcast_ref::<&str>().unwrap_or(&"unknown");
        
        let location = info.location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown location".to_string());
        
        tracing::error!(
            target: "panic",
            location = %location,
            payload = %payload_str,
            "Application panicked - attempting graceful shutdown"
        );
        
        eprintln!("\n💥 CRITICAL ERROR: Application panicked");
        eprintln!("Location: {}", location);
        eprintln!("Error: {}", payload_str);
        eprintln!("\nPlease report this issue at: https://github.com/yourorg/tinyrobot/issues\n");
        
        // Give logging a moment to flush
        std::thread::sleep(std::time::Duration::from_millis(100));
    }));

    let cli = Cli::parse();

    match cli.command {
        Commands::Start {
            config,
            bind,
            dev,
            pid_file,
            control,
            openai,
            hooks,
            hooks_token,
            gateway_token,
            gateway_password,
            ui_base_path,
            ui,
            ui_dist_path,
            log,
            insecure_http,
            tls_cert,
            tls_key,
            tls_auto_gen,
        } => {
            // Load configuration from file if provided
            let config_values = if let Some(config_path) = &config {
                match crate::config::load_config_uncached(config_path) {
                    Ok(cfg) => cfg,
                    Err(e) => {
                        eprintln!("Error loading config from {}: {}", config_path.display(), e);
                        process::exit(1);
                    }
                }
            } else {
                // Use default path
                match crate::config::load_config() {
                    Ok(cfg) => cfg,
                    Err(e) => {
                        eprintln!("Warning: Failed to load config: {}. Using defaults.", e);
                        serde_json::json!({})
                    }
                }
            };

            // Fall back to environment variables for secrets (not exposed in process list)
            let hooks_token = hooks_token.or_else(|| std::env::var("TINYROBOT_HOOKS_TOKEN").ok());
            let gateway_token =
                gateway_token.or_else(|| std::env::var("TINYROBOT_GATEWAY_TOKEN").ok());
            let gateway_password =
                gateway_password.or_else(|| std::env::var("TINYROBOT_GATEWAY_PASSWORD").ok());

            // Set up logging
            if let Some(log_level) = log {
                std::env::set_var("RUST_LOG", log_level);
            }
            crate::logging::init();

            // Check if already running
            if let Some(pid) = read_pid_file(&pid_file) {
                if is_process_running(pid) {
                    eprintln!("Error: Gateway is already running (PID: {})", pid);
                    process::exit(1);
                } else {
                    // Stale PID file, remove it
                    let _ = fs::remove_file(&pid_file);
                }
            }

            // Build TLS configuration
            let mut tls_config = if insecure_http || dev {
                tls::TlsConfig::insecure()
            } else {
                tls::TlsConfig::default()
            };

            // Override TLS paths if provided
            if let Some(cert_path) = tls_cert {
                tls_config.cert_path = cert_path;
            }
            if let Some(key_path) = tls_key {
                tls_config.key_path = key_path;
            }

            // Validate TLS configuration
            if let Err(e) = tls::validate_tls_config(&tls_config) {
                if tls_auto_gen && !tls_config.certificates_exist() {
                    info!("TLS certificates not found, auto-generating...");
                    if let Err(e) =
                        tls::generate_self_signed_cert(&tls_config.cert_path, &tls_config.key_path)
                    {
                        error!("Failed to auto-generate TLS certificates: {}", e);
                        tls::print_tls_setup_instructions();
                        process::exit(1);
                    }
                } else {
                    error!("TLS configuration error: {}", e);
                    tls::print_tls_setup_instructions();
                    process::exit(1);
                }
            }

            info!("TLS Mode: {}", tls_config.mode_description());

            // Extract configuration from config file
            let hooks_enabled = hooks
                || dev
                || crate::config::get_bool(&config_values, "hooks.enabled").unwrap_or(false);
            let hooks_path = crate::config::get_string(&config_values, "hooks.path")
                .unwrap_or_else(|| "/hooks".to_string());
            let gateway_password = gateway_password
                .or_else(|| crate::config::get_string(&config_values, "gateway.password"));
            let control_ui_enabled =
                ui || crate::config::get_bool(&config_values, "ui.enabled").unwrap_or(false);
            let control_ui_base_path = if ui_base_path.is_empty() {
                crate::config::get_string(&config_values, "ui.base_path").unwrap_or_default()
            } else {
                ui_base_path
            };
            let openai_enabled = openai
                || crate::config::get_bool(&config_values, "openai.enabled").unwrap_or(false);
            let control_enabled = control
                || dev
                || crate::config::get_bool(&config_values, "control.enabled").unwrap_or(false);

            // Build configuration
            let http_config = HttpConfig {
                hooks_token,
                hooks_enabled,
                hooks_path,
                hooks_max_body_bytes: 262_144,
                gateway_token,
                gateway_password,
                control_ui_base_path,
                control_ui_enabled,
                control_ui_dist_path: ui_dist_path,
                valid_channels: vec![],
                agents_dir: dirs::home_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join(".tinyrobot/agents"),
                openai_chat_completions_enabled: openai_enabled,
                openai_responses_enabled: openai_enabled,
                control_endpoints_enabled: control_enabled,
                auth_rate_limiter: None,
            };

            let middleware_config = if dev {
                MiddlewareConfig::none()
            } else {
                MiddlewareConfig::default()
            };

            // Start server
            if let Err(e) =
                start_server(bind, http_config, middleware_config, pid_file, tls_config).await
            {
                error!("Server failed: {}", e);
                process::exit(1);
            }
        }

        Commands::Stop { pid_file, force } => {
            crate::logging::init();

            let pid = match read_pid_file(&pid_file) {
                Some(pid) => pid,
                None => {
                    eprintln!("Error: No PID file found. Is the gateway running?");
                    process::exit(1);
                }
            };

            // Check if process is actually running before attempting to stop
            if !is_process_running(pid) {
                // Stale PID file, clean it up and exit with success
                let _ = fs::remove_file(&pid_file);
                println!("Gateway not running; cleaned up stale PID file.");
                process::exit(0);
            }

            info!("Stopping gateway (PID: {})...", pid);

            // Send SIGTERM for graceful shutdown
            #[cfg(unix)]
            {
                let status = std::process::Command::new("kill")
                    .arg("-TERM")
                    .arg(pid.to_string())
                    .status();

                match status {
                    Ok(s) if s.success() => {
                        // Wait for process to exit
                        for _i in 0..30 {
                            if !is_process_running(pid) {
                                println!("Gateway stopped.");
                                let _ = fs::remove_file(&pid_file);
                                return;
                            }
                            sleep(Duration::from_millis(100)).await;
                        }

                        if force {
                            info!("Force killing gateway...");
                            let _ = std::process::Command::new("kill")
                                .arg("-KILL")
                                .arg(pid.to_string())
                                .status();
                            let _ = fs::remove_file(&pid_file);
                            println!("Gateway killed.");
                        } else {
                            eprintln!(
                                "Error: Gateway did not stop gracefully. Use --force to kill."
                            );
                            process::exit(1);
                        }
                    }
                    Ok(s) => {
                        eprintln!("Error: Failed to stop gateway (exit code: {:?})", s.code());
                        process::exit(1);
                    }
                    Err(e) => {
                        eprintln!("Error: Failed to execute kill command: {}", e);
                        process::exit(1);
                    }
                }
            }

            #[cfg(not(unix))]
            {
                eprintln!("Stop command is not implemented for this platform");
                process::exit(1);
            }
        }

        Commands::Status {
            pid_file,
            health,
            url,
        } => {
            crate::logging::init();

            // Check PID file
            let running = match read_pid_file(&pid_file) {
                Some(pid) => {
                    if is_process_running(pid) {
                        println!("Gateway is running (PID: {})", pid);
                        true
                    } else {
                        println!("Gateway is not running (stale PID file: {})", pid);
                        false
                    }
                }
                None => {
                    println!("Gateway is not running");
                    false
                }
            };

            // Check health endpoint
            if health && running {
                let client = reqwest::Client::builder()
                    .timeout(Duration::from_secs(5))
                    .build()
                    .unwrap();
                let health_url = format!("{}/control/status", url);
                match tokio::time::timeout(Duration::from_secs(5), client.get(&health_url).send())
                    .await
                {
                    Ok(Ok(resp)) => {
                        if resp.status().is_success() {
                            match resp.json::<serde_json::Value>().await {
                                Ok(json) => {
                                    println!("Health: OK");
                                    if let Some(version) = json.get("version") {
                                        println!("Version: {}", version);
                                    }
                                    if let Some(uptime) = json.get("uptime") {
                                        println!("Uptime: {} seconds", uptime);
                                    }
                                }
                                Err(e) => {
                                    println!("Health: ERROR - Failed to parse response: {}", e);
                                }
                            }
                        } else {
                            println!("Health: ERROR - HTTP {}", resp.status());
                        }
                    }
                    Ok(Err(e)) => {
                        println!("Health: ERROR - {}", e);
                    }
                    Err(_) => {
                        println!("Health: ERROR - Request timed out after 5 seconds");
                    }
                }
            }

            process::exit(if running { 0 } else { 1 });
        }

        Commands::Config { command } => {
            crate::logging::init();

            match command {
                ConfigCommands::Validate { config } => {
                    println!("Validating configuration: {}", config.display());
                    match fs::read_to_string(&config) {
                        Ok(content) => {
                            // Try to parse as JSON5
                            match json5::from_str::<serde_json::Value>(&content) {
                                Ok(_) => {
                                    println!("Configuration is valid JSON5.");
                                    // TODO: Add schema validation when implemented
                                }
                                Err(e) => {
                                    eprintln!("Error: Invalid JSON5 syntax: {}", e);
                                    process::exit(1);
                                }
                            }
                        }
                        Err(e) => {
                            eprintln!("Error: Failed to read config file: {}", e);
                            process::exit(1);
                        }
                    }
                }

                ConfigCommands::Get { key, config } => {
                    let config_path = config.or_else(find_config_file);
                    match config_path {
                        Some(path) => {
                            match fs::read_to_string(&path) {
                                Ok(content) => {
                                    match json5::from_str::<serde_json::Value>(&content) {
                                        Ok(json) => {
                                            // Navigate nested keys
                                            let parts: Vec<&str> = key.split('.').collect();
                                            let mut current = &json;
                                            for part in &parts {
                                                match current.get(part) {
                                                    Some(v) => current = v,
                                                    None => {
                                                        eprintln!("Error: Key '{}' not found", key);
                                                        process::exit(1);
                                                    }
                                                }
                                            }
                                            println!(
                                                "{}",
                                                serde_json::to_string_pretty(current).unwrap()
                                            );
                                        }
                                        Err(e) => {
                                            eprintln!("Error: Invalid JSON5: {}", e);
                                            process::exit(1);
                                        }
                                    }
                                }
                                Err(e) => {
                                    eprintln!("Error: Failed to read config: {}", e);
                                    process::exit(1);
                                }
                            }
                        }
                        None => {
                            eprintln!("Error: No configuration file found");
                            process::exit(1);
                        }
                    }
                }

                ConfigCommands::Set {
                    key,
                    value,
                    config: _,
                } => {
                    println!("Setting {} = {} (not yet implemented)", key, value);
                    // TODO: Implement config setting
                }

                ConfigCommands::Schema => {
                    println!("// JSON Schema for tinyrobot configuration");
                    println!(
                        "// This is a placeholder - full schema generation not yet implemented"
                    );
                    println!("{{");
                    println!("  \"$schema\": \"http://json-schema.org/draft-07/schema#\",");
                    println!("  \"title\": \"Tinyrobot Configuration\",");
                    println!("  \"type\": \"object\",");
                    println!("  \"properties\": {{}}");
                    println!("}}");
                }
            }
        }

        Commands::Migrate { database_url } => {
            crate::logging::init();
            info!("Running database migrations...");

            // Use DATABASE_URL env var or build from components
            let connection_url = database_url
                .or_else(|| std::env::var("DATABASE_URL").ok())
                .unwrap_or_else(|| {
                    // Default to SQLite for local development
                    let data_dir = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
                    std::fs::create_dir_all(&data_dir).ok();
                    format!("sqlite:{}", data_dir.join("tinyrobot.db").display())
                });

            info!("Database: {}", connection_url);

            let migrations_dir = std::env::var("TINYROBOT_MIGRATIONS_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("migrations"));

            let runner = migrations::MigrationRunner::new(connection_url, migrations_dir);

            match runner.run_migrations().await {
                Ok(applied) => {
                    if applied.is_empty() {
                        info!("No pending migrations to apply.");
                    } else {
                        info!("Applied {} migration(s).", applied.len());
                        for m in &applied {
                            info!("  - {}", m.name);
                        }
                    }
                }
                Err(e) => {
                    error!("Migration failed: {}", e);
                    process::exit(1);
                }
            }
        }

        Commands::Version => {
            println!("tinyrobot {}", env!("CARGO_PKG_VERSION"));
            println!("tinyrobot - your tiny robot assistant");
        }

        Commands::Onboard => {
            if let Err(e) = cli::onboard::run_wizard().await {
                eprintln!("Error during onboarding: {}", e);
                process::exit(1);
            }
        }

        Commands::Models { command } => match command {
            ModelsCommands::List => {
                if let Err(e) = cli::models::list_models().await {
                    eprintln!("Error listing models: {}", e);
                    process::exit(1);
                }
            }
            ModelsCommands::Add { provider } => {
                if let Err(e) = cli::models::add_provider(provider).await {
                    eprintln!("Error adding provider: {}", e);
                    process::exit(1);
                }
            }
            ModelsCommands::Test { model } => {
                if let Err(e) = cli::models::test_model(model).await {
                    eprintln!("Error testing model: {}", e);
                    process::exit(1);
                }
            }
            ModelsCommands::Default { model } => {
                if let Err(e) = cli::models::set_default(model).await {
                    eprintln!("Error setting default model: {}", e);
                    process::exit(1);
                }
            }
        },

        Commands::Memory { command } => match command {
            MemoryCommands::Index { path, recursive } => {
                if let Err(e) = cli::memory::index_path(path, recursive).await {
                    eprintln!("Error indexing path: {}", e);
                    process::exit(1);
                }
            }
            MemoryCommands::Search { query, limit } => {
                if let Err(e) = cli::memory::search(query, Some(limit)).await {
                    eprintln!("Error searching memory: {}", e);
                    process::exit(1);
                }
            }
            MemoryCommands::Status => {
                if let Err(e) = cli::memory::show_status().await {
                    eprintln!("Error showing memory status: {}", e);
                    process::exit(1);
                }
            }
            MemoryCommands::Clear { force } => {
                if let Err(e) = cli::memory::clear_memory(force).await {
                    eprintln!("Error clearing memory: {}", e);
                    process::exit(1);
                }
            }
        },

        Commands::Channels { command } => match command {
            ChannelsCommands::List => {
                if let Err(e) = cli::channels::list_channels().await {
                    eprintln!("Error listing channels: {}", e);
                    process::exit(1);
                }
            }
            ChannelsCommands::Add { channel_type } => {
                if let Err(e) = cli::channels::add_channel(channel_type).await {
                    eprintln!("Error adding channel: {}", e);
                    process::exit(1);
                }
            }
            ChannelsCommands::Test { channel_id } => {
                if let Err(e) = cli::channels::test_channel(channel_id).await {
                    eprintln!("Error testing channel: {}", e);
                    process::exit(1);
                }
            }
            ChannelsCommands::Enable { channel_id } => {
                if let Err(e) = cli::channels::enable_channel(channel_id).await {
                    eprintln!("Error enabling channel: {}", e);
                    process::exit(1);
                }
            }
            ChannelsCommands::Disable { channel_id } => {
                if let Err(e) = cli::channels::disable_channel(channel_id).await {
                    eprintln!("Error disabling channel: {}", e);
                    process::exit(1);
                }
            }
        },

        Commands::Browser { command } => match command {
            BrowserCommands::Start { headless } => {
                if let Err(e) = cli::browser::start_browser(headless).await {
                    eprintln!("Error starting browser: {}", e);
                    process::exit(1);
                }
            }
            BrowserCommands::Navigate { url } => {
                if let Err(e) = cli::browser::navigate_to(url).await {
                    eprintln!("Error navigating: {}", e);
                    process::exit(1);
                }
            }
            BrowserCommands::Screenshot { output } => {
                if let Err(e) = cli::browser::take_screenshot(output).await {
                    eprintln!("Error taking screenshot: {}", e);
                    process::exit(1);
                }
            }
            BrowserCommands::Stop => {
                if let Err(e) = cli::browser::stop_browser().await {
                    eprintln!("Error stopping browser: {}", e);
                    process::exit(1);
                }
            }
        },

        Commands::Doctor => {
            if let Err(e) = cli::doctor::run_diagnostics().await {
                eprintln!("Error running diagnostics: {}", e);
                process::exit(1);
            }
        }

        Commands::Tui {
            url,
            token,
            password,
            session,
            timeout,
        } => {
            if let Err(e) = cli::tui::run_tui(url, token, password, session, timeout) {
                eprintln!("Error running TUI: {}", e);
                process::exit(1);
            }
        }
    }
}

/// Find configuration file in standard locations
fn find_config_file() -> Option<PathBuf> {
    // Check TINYROBOT_CONFIG_PATH env var
    if let Ok(path) = std::env::var("TINYROBOT_CONFIG_PATH") {
        let p = PathBuf::from(path);
        if p.exists() {
            return Some(p);
        }
    }

    // Check TINYROBOT_STATE_DIR
    if let Ok(dir) = std::env::var("TINYROBOT_STATE_DIR") {
        let p = PathBuf::from(dir).join("tinyrobot.json");
        if p.exists() {
            return Some(p);
        }
    }

    // Check ~/.tinyrobot/
    if let Some(home) = dirs::home_dir() {
        let p = home.join(".tinyrobot/tinyrobot.json");
        if p.exists() {
            return Some(p);
        }
    }

    None
}

/// Read PID from file
fn read_pid_file(path: &Path) -> Option<u32> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse().ok())
}

/// Check if a process is running
fn is_process_running(pid: u32) -> bool {
    #[cfg(unix)]
    {
        // Send signal 0 to check if process exists
        unsafe { libc::kill(pid as i32, 0) == 0 }
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::RawHandle;
        use windows_sys::Win32::System::Threading::OpenProcess;
        use windows_sys::Win32::System::Threading::PROCESS_QUERY_INFORMATION;

        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_INFORMATION, 0, pid);
            if handle.is_null() {
                false
            } else {
                windows_sys::Win32::Foundation::CloseHandle(handle);
                true
            }
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

/// Start the server with graceful shutdown
async fn start_server(
    addr: SocketAddr,
    http_config: HttpConfig,
    middleware_config: MiddlewareConfig,
    pid_file: PathBuf,
    tls_config: tls::TlsConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    info!("Starting tinyrobot gateway v{}", env!("CARGO_PKG_VERSION"));
    info!("Binding to {}", addr);

    // Create router
    let app = create_router_with_middleware(http_config, middleware_config);

    // Write PID file
    if let Some(parent) = pid_file.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)?;
        }
    }
    let pid = std::process::id();
    fs::write(&pid_file, pid.to_string())?;
    info!("PID file written to {}", pid_file.display());

    // Start server based on TLS configuration
    if tls_config.allow_insecure_http || !tls_config.enabled {
        // HTTP mode
        info!("Starting HTTP server (no TLS)");
        let listener = tokio::net::TcpListener::bind(addr).await?;
        info!("Server listening on http://{}", addr);

        let serve_result = axum::serve(listener, app)
            .with_graceful_shutdown(shutdown_signal())
            .await;

        // Clean up PID file regardless of serve result
        let _ = fs::remove_file(&pid_file);

        serve_result?;
    } else {
        // HTTPS mode
        info!("Starting HTTPS server with TLS");

        // Create TLS configuration
        let rustls_config = tls::create_tls_config(&tls_config)?;

        info!("Server listening on https://{}", addr);

        // Use axum-server with TLS support for proper HTTPS handling
        let handle = axum_server::Handle::new();
        let shutdown_handle = handle.clone();

        // Spawn shutdown signal handler
        tokio::spawn(async move {
            shutdown_signal().await;
            shutdown_handle.shutdown();
        });

        // Create TLS acceptor from rustls config
        let tls_config =
            axum_server::tls_rustls::RustlsConfig::from_config(Arc::new(rustls_config));

        // Serve with TLS using axum-server
        if let Err(e) = axum_server::bind_rustls(addr, tls_config)
            .handle(handle)
            .serve(app.into_make_service_with_connect_info::<std::net::SocketAddr>())
            .await
        {
            error!("Server error: {}", e);
        }

        // Clean up PID file
        let _ = fs::remove_file(&pid_file);
    }

    info!("Gateway stopped");
    Ok(())
}

/// Wait for shutdown signal
async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("Failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("Failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            info!("Received Ctrl+C, shutting down gracefully...");
        }
        _ = terminate => {
            info!("Received SIGTERM, shutting down gracefully...");
        }
    }

    // Give ongoing requests time to complete
    sleep(Duration::from_secs(1)).await;
}
