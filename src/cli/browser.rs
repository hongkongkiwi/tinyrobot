//! Browser automation CLI commands
//!
//! Provides commands for:
//! - Starting browser sessions
//! - Navigating to URLs
//! - Taking screenshots
//! - Stopping browser sessions

use crate::cli::{
    get_cache_dir, print_error, print_info, print_section, print_success, print_warning,
};
use colored::Colorize;
use parking_lot::Mutex;
use std::fs;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::LazyLock;
use std::time::Duration;

/// Browser session state
#[derive(Debug)]
struct BrowserSession {
    pid: u32,
    cdp_url: String,
    started_at: std::time::Instant,
}

/// Global browser session storage - thread-safe with parking_lot::Mutex
static BROWSER_SESSION: LazyLock<Mutex<Option<BrowserSession>>> =
    LazyLock::new(|| Mutex::new(None));

/// Start a browser session
pub async fn start_browser(headless: bool) -> Result<(), Box<dyn std::error::Error>> {
    print_section("Starting Browser Session");

    // Check if already running
    if BROWSER_SESSION.lock().is_some() {
        print_warning("Browser session already active");
        return Ok(());
    }

    // Check for Chrome/Chromium
    let chrome_path = find_chrome()?;
    println!("Found browser: {}", chrome_path.display());

    // Create user data directory
    let user_data_dir = get_cache_dir().join("browser_data");
    fs::create_dir_all(&user_data_dir)?;

    // Generate CDP port
    let cdp_port = 9222u16;

    // Build Chrome arguments
    let mut args = vec![
        format!("--remote-debugging-port={}", cdp_port),
        format!("--user-data-dir={}", user_data_dir.display()),
        "--no-first-run".to_string(),
        "--no-default-browser-check".to_string(),
        "--disable-default-apps".to_string(),
        "--disable-popup-blocking".to_string(),
    ];

    if headless {
        args.push("--headless=new".to_string());
    }

    // Start Chrome process
    print_info("Launching browser...");

    let mut cmd = std::process::Command::new(&chrome_path);
    cmd.args(&args).stdout(Stdio::null()).stderr(Stdio::null());

    let child = cmd.spawn()?;
    let pid = child.id();

    // Wait for browser to start
    tokio::time::sleep(Duration::from_secs(2)).await;

    // Verify browser is running
    let cdp_url = format!("http://127.0.0.1:{}/json/version", cdp_port);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()?;

    match client.get(&cdp_url).send().await {
        Ok(resp) if resp.status().is_success() => {
            let session = BrowserSession {
                pid,
                cdp_url: format!("http://127.0.0.1:{}", cdp_port),
                started_at: std::time::Instant::now(),
            };

            *BROWSER_SESSION.lock() = Some(session);

            print_success("Browser session started");
            println!(
                "  CDP URL: {}",
                format!("http://127.0.0.1:{}", cdp_port).cyan()
            );
            println!("  PID: {}", pid);
            println!();
            println!("Commands:");
            println!("  tinyrobot browser navigate <url>  Navigate to URL");
            println!("  tinyrobot browser screenshot      Take a screenshot");
            println!("  tinyrobot browser stop            Stop the browser");
        }
        _ => {
            print_error("Failed to start browser - could not connect to CDP");
            // Try to kill the process
            let _ = kill_browser_process(pid).await;
        }
    }

    Ok(())
}

/// Navigate to a URL
pub async fn navigate_to(url: String) -> Result<(), Box<dyn std::error::Error>> {
    print_section(format!("Navigating to: {}", url));

    let cdp_url = {
        let session = BROWSER_SESSION.lock();
        match session.as_ref() {
            Some(session) => session.cdp_url.clone(),
            None => {
                print_error("No active browser session. Run 'tinyrobot browser start' first.");
                return Ok(());
            }
        }
    };

    // Get the WebSocket debugger URL
    let client = reqwest::Client::new();
    let version_url = format!("{}/json/version", cdp_url);

    let _ws_url = match client.get(&version_url).send().await {
        Ok(resp) => {
            let json: serde_json::Value = resp.json().await?;
            json.get("webSocketDebuggerUrl")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        }
        Err(e) => {
            print_error(format!("Failed to connect to browser: {}", e));
            return Ok(());
        }
    };

    // For now, use HTTP CDP to navigate
    // In a full implementation, we'd use chromiumoxide or similar
    let list_url = format!("{}/json/list", cdp_url);
    let tabs: Vec<serde_json::Value> = client.get(&list_url).send().await?.json().await?;

    if let Some(tab) = tabs.first() {
        if let Some(id) = tab.get("id").and_then(|v| v.as_str()) {
            let navigate_url = format!("{}/json/activate/{}?url={}", cdp_url, id, urlencode(&url));

            match client.get(&navigate_url).send().await {
                Ok(_) => {
                    print_success(format!("Navigated to {}", url));
                }
                Err(e) => {
                    print_error(format!("Failed to navigate: {}", e));
                }
            }
        }
    } else {
        print_error("No browser tabs found");
    }

    Ok(())
}

/// Take a screenshot
pub async fn take_screenshot(
    output_path: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    print_section("Taking Screenshot");

    let cdp_url = {
        let session = BROWSER_SESSION.lock();
        match session.as_ref() {
            Some(session) => session.cdp_url.clone(),
            None => {
                print_error("No active browser session. Run 'tinyrobot browser start' first.");
                return Ok(());
            }
        }
    };

    // Determine output path
    let output = match output_path {
        Some(p) => PathBuf::from(p),
        None => {
            let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S");
            std::env::current_dir()?.join(format!("screenshot_{}.png", timestamp))
        }
    };

    println!("Output: {}", output.display());

    // Use CDP to capture screenshot
    let client = reqwest::Client::new();

    // Get the first tab
    let list_url = format!("{}/json/list", cdp_url);
    let tabs: Vec<serde_json::Value> = client.get(&list_url).send().await?.json().await?;

    if let Some(tab) = tabs.first() {
        if let Some(_web_socket_url) = tab.get("webSocketDebuggerUrl").and_then(|v| v.as_str()) {
            print_info("Capturing screenshot via CDP...");

            // For a full implementation, we'd use a WebSocket client to send CDP commands
            // For now, we'll use a simpler HTTP-based approach if available
            // or fall back to a placeholder

            // Try using Playwright or Puppeteer-style screenshot if available
            match capture_screenshot_http(&cdp_url, &output).await {
                Ok(_) => {
                    print_success(format!("Screenshot saved to {}", output.display()));
                }
                Err(e) => {
                    print_warning(format!("Could not capture screenshot: {}", e));
                    println!();
                    println!("For full screenshot support, ensure you have:");
                    println!("  - Chrome/Chromium with DevTools Protocol enabled");
                    println!("  - Or use 'tinyrobot browser start --headless' and external tools");
                }
            }
        }
    } else {
        print_error("No browser tabs found");
    }

    Ok(())
}

/// Stop the browser session
pub async fn stop_browser() -> Result<(), Box<dyn std::error::Error>> {
    print_section("Stopping Browser Session");

    let session = {
        let mut session_guard = BROWSER_SESSION.lock();
        match session_guard.take() {
            Some(s) => s,
            None => {
                print_warning("No active browser session");
                return Ok(());
            }
        }
    };

    print_info(format!("Stopping browser (PID: {})...", session.pid));

    match kill_browser_process(session.pid).await {
        Ok(_) => {
            print_success("Browser session stopped");
        }
        Err(e) => {
            print_error(format!("Failed to stop browser: {}", e));
        }
    }

    Ok(())
}

// Helper functions

fn find_chrome() -> Result<PathBuf, Box<dyn std::error::Error>> {
    // Platform-specific Chrome locations
    #[cfg(target_os = "macos")]
    let paths = vec![
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    ];

    #[cfg(target_os = "linux")]
    let paths = vec![
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/snap/bin/chromium",
    ];

    #[cfg(target_os = "windows")]
    let paths = vec![
        "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
        "C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe",
        "C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe",
    ];

    for path in paths {
        let pb = PathBuf::from(path);
        if pb.exists() {
            return Ok(pb);
        }
    }

    // Try to find in PATH
    if let Ok(output) = std::process::Command::new("which")
        .arg("google-chrome")
        .output()
    {
        if output.status.success() {
            let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !path.is_empty() {
                return Ok(PathBuf::from(path));
            }
        }
    }

    Err("Chrome/Chromium not found. Please install Chrome or Chromium.".into())
}

async fn kill_browser_process(pid: u32) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(unix)]
    {
        std::process::Command::new("kill")
            .arg("-TERM")
            .arg(pid.to_string())
            .status()?;
    }

    #[cfg(windows)]
    {
        std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .status()?;
    }

    Ok(())
}

async fn capture_screenshot_http(
    _cdp_url: &str,
    _output: &PathBuf,
) -> Result<(), Box<dyn std::error::Error>> {
    // This is a placeholder for full CDP screenshot implementation
    // A complete implementation would:
    // 1. Connect to the WebSocket debugger URL
    // 2. Send Page.captureScreenshot command
    // 3. Decode base64 response and save to file

    // For now, we indicate that this requires a full CDP client
    Err("Full CDP screenshot requires chromiumoxide or similar crate".into())
}

fn urlencode(s: &str) -> String {
    s.replace(' ', "%20")
        .replace('?', "%3F")
        .replace('&', "%26")
        .replace('=', "%3D")
}
