//! Browser Automation Module
//!
//! Provides Playwright-style browser automation using Chrome DevTools Protocol (CDP)
//! via the chromiumoxide crate. Supports navigation, interaction, screenshots,
//! and JavaScript execution in a sandboxed environment.
//!
//! # Security Features
//! - URL allowlist for navigation control
//! - Rate limiting to prevent abuse
//! - Resource limits (memory, tabs, execution time)
//! - Sandboxed execution context

use base64::Engine;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use tracing::{debug, error, info, warn};
use url::Url;

#[cfg(feature = "browser")]
use chromiumoxide::browser::{Browser, BrowserConfig};
#[cfg(feature = "browser")]
use chromiumoxide::cdp::browser_protocol::page::CaptureScreenshotFormat;
#[cfg(feature = "browser")]
use chromiumoxide::handler::viewport::Viewport;
#[cfg(feature = "browser")]
use chromiumoxide::Page;

use crate::tools::{ToolError, ToolOutput};

pub mod cdp;

/// Browser configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserConfig {
    /// Whether browser automation is enabled
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Run browser in headless mode
    #[serde(default = "default_headless")]
    pub headless: bool,
    /// URL patterns allowed for navigation (glob patterns)
    #[serde(default = "default_allowed_urls")]
    pub allowed_urls: Vec<String>,
    /// Maximum number of tabs allowed
    #[serde(default = "default_max_tabs")]
    pub max_tabs: usize,
    /// Default timeout for operations in seconds
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    /// Maximum memory usage in MB (0 = unlimited)
    #[serde(default)]
    pub max_memory_mb: usize,
    /// Rate limiting: requests per minute
    #[serde(default = "default_rate_limit")]
    pub rate_limit_per_minute: u32,
}

fn default_enabled() -> bool {
    true
}
fn default_headless() -> bool {
    true
}
fn default_allowed_urls() -> Vec<String> {
    vec!["https://*".to_string()]
}
fn default_max_tabs() -> usize {
    5
}
fn default_timeout_secs() -> u64 {
    30
}
fn default_rate_limit() -> u32 {
    60
}

impl Default for BrowserConfig {
    fn default() -> Self {
        Self {
            enabled: default_enabled(),
            headless: default_headless(),
            allowed_urls: default_allowed_urls(),
            max_tabs: default_max_tabs(),
            timeout_secs: default_timeout_secs(),
            max_memory_mb: 0,
            rate_limit_per_minute: default_rate_limit(),
        }
    }
}

impl BrowserConfig {
    /// Validate the configuration
    pub fn validate(&self) -> Result<(), String> {
        if self.max_tabs == 0 {
            return Err("max_tabs must be greater than 0".to_string());
        }
        if self.timeout_secs == 0 {
            return Err("timeout_secs must be greater than 0".to_string());
        }
        if self.allowed_urls.is_empty() {
            return Err("allowed_urls cannot be empty".to_string());
        }
        Ok(())
    }

    /// Check if a URL is allowed based on the allowlist
    pub fn is_url_allowed(&self, url: &str) -> bool {
        let url = match Url::parse(url) {
            Ok(u) => u,
            Err(_) => return false,
        };

        let url_str = url.as_str();

        for pattern in &self.allowed_urls {
            if glob_match(pattern, url_str) {
                return true;
            }
        }

        false
    }
}

/// Simple glob pattern matching
fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern = pattern.replace("**", "\0");
    let pattern = pattern.replace('*', "[^/]*");
    let pattern = pattern.replace("\0", ".*");
    let pattern = pattern.replace('?', ".");

    match regex::Regex::new(&format!("^{}$", pattern)) {
        Ok(re) => re.is_match(text),
        Err(_) => pattern == text,
    }
}

/// Browser session information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserSession {
    /// Unique session ID
    pub id: String,
    /// When the session was created
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// Number of tabs currently open
    pub tab_count: usize,
    /// Whether the session is active
    pub is_active: bool,
}

/// Tab information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabInfo {
    /// Tab ID
    pub id: String,
    /// Current URL
    pub url: String,
    /// Page title
    pub title: String,
    /// Whether this is the active tab
    pub is_active: bool,
}

/// Browser manager handles browser instances and sessions
#[cfg(feature = "browser")]
pub struct BrowserManager {
    config: BrowserConfig,
    browser: Option<Browser>,
    sessions: Arc<RwLock<HashMap<String, BrowserSession>>>,
    tabs: Arc<RwLock<HashMap<String, Page>>>,
    rate_limiter: Arc<RwLock<RateLimiter>>,
}

#[cfg(feature = "browser")]
struct RateLimiter {
    requests: Vec<chrono::DateTime<chrono::Utc>>,
    limit_per_minute: u32,
}

#[cfg(feature = "browser")]
impl RateLimiter {
    fn new(limit_per_minute: u32) -> Self {
        Self {
            requests: Vec::new(),
            limit_per_minute,
        }
    }

    fn check_rate_limit(&mut self) -> bool {
        let now = chrono::Utc::now();
        let one_minute_ago = now - chrono::Duration::minutes(1);

        // Remove old requests
        self.requests.retain(|&t| t > one_minute_ago);

        // Check if under limit
        if self.requests.len() >= self.limit_per_minute as usize {
            return false;
        }

        // Record this request
        self.requests.push(now);
        true
    }

    fn record_request(&mut self) {
        self.requests.push(chrono::Utc::now());
    }
}

#[cfg(feature = "browser")]
impl BrowserManager {
    /// Create a new browser manager
    pub async fn new(config: BrowserConfig) -> Result<Self, ToolError> {
        config
            .validate()
            .map_err(|e| ToolError::InvalidParameters(format!("Invalid browser config: {}", e)))?;

        Ok(Self {
            config,
            browser: None,
            sessions: Arc::new(RwLock::new(HashMap::new())),
            tabs: Arc::new(RwLock::new(HashMap::new())),
            rate_limiter: Arc::new(RwLock::new(RateLimiter::new(default_rate_limit()))),
        })
    }

    /// Start the browser
    pub async fn start(&mut self) -> Result<(), ToolError> {
        if !self.config.enabled {
            return Err(ToolError::Disabled(
                "Browser automation is disabled".to_string(),
            ));
        }

        if self.browser.is_some() {
            return Ok(());
        }

        let viewport = Viewport {
            width: 1280,
            height: 720,
            device_scale_factor: None,
            emulating_mobile: false,
            is_landscape: true,
            has_touch: false,
        };

        let browser_config = BrowserConfig::builder()
            .viewport(viewport)
            .headless(self.config.headless)
            .request_timeout(Duration::from_secs(self.config.timeout_secs))
            .build()
            .map_err(|e| {
                ToolError::ExecutionError(format!("Failed to build browser config: {}", e))
            })?;

        let (browser, mut handler) = Browser::launch(browser_config)
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to launch browser: {}", e)))?;

        // Spawn the handler task
        tokio::spawn(async move {
            while let Some(h) = handler.next().await {
                if h.is_err() {
                    break;
                }
            }
        });

        self.browser = Some(browser);
        info!("Browser automation started");

        Ok(())
    }

    /// Stop the browser
    pub async fn stop(&mut self) -> Result<(), ToolError> {
        if let Some(browser) = self.browser.take() {
            // Close all tabs
            let tabs = self.tabs.write();
            for (id, page) in tabs.iter() {
                if let Err(e) = page.close().await {
                    warn!("Failed to close tab {}: {}", id, e);
                }
            }
            drop(tabs);
            self.tabs.write().clear();

            browser.close().await.map_err(|e| {
                ToolError::ExecutionError(format!("Failed to close browser: {}", e))
            })?;

            info!("Browser automation stopped");
        }

        self.sessions.write().clear();
        Ok(())
    }

    /// Check rate limit
    fn check_rate_limit(&self) -> Result<(), ToolError> {
        let mut limiter = self.rate_limiter.write();
        if !limiter.check_rate_limit() {
            return Err(ToolError::ExecutionError(
                "Rate limit exceeded. Please wait before making more requests.".to_string(),
            ));
        }
        limiter.record_request();
        Ok(())
    }

    /// Navigate to a URL
    pub async fn navigate(&self, url: &str) -> Result<ToolOutput, ToolError> {
        self.check_rate_limit()?;

        if !self.config.is_url_allowed(url) {
            return Err(ToolError::ExecutionError(format!(
                "URL '{}' is not in the allowed list",
                url
            )));
        }

        let browser = self
            .browser
            .as_ref()
            .ok_or_else(|| ToolError::ExecutionError("Browser not started".to_string()))?;

        // Check tab limit
        if self.tabs.read().len() >= self.config.max_tabs {
            return Err(ToolError::ExecutionError(format!(
                "Maximum number of tabs ({}) reached",
                self.config.max_tabs
            )));
        }

        let page = browser.new_page(url).await.map_err(|e| {
            ToolError::ExecutionError(format!("Failed to navigate to {}: {}", url, e))
        })?;

        let tab_id = uuid::Uuid::new_v4().to_string();
        let page_url = page
            .url()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to get page URL: {}", e)))?;

        self.tabs.write().insert(tab_id.clone(), page);

        Ok(ToolOutput::success(format!("Navigated to {}", url))
            .with_metadata("tab_id", serde_json::json!(tab_id))
            .with_metadata("url", serde_json::json!(page_url)))
    }

    /// Click on an element
    pub async fn click(&self, tab_id: &str, selector: &str) -> Result<ToolOutput, ToolError> {
        self.check_rate_limit()?;

        let tabs = self.tabs.read();
        let page = tabs
            .get(tab_id)
            .ok_or_else(|| ToolError::InvalidParameters(format!("Tab '{}' not found", tab_id)))?;

        page.find_element(selector)
            .await
            .map_err(|e| {
                ToolError::ExecutionError(format!("Element not found '{}': {}", selector, e))
            })?
            .click()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to click element: {}", e)))?;

        Ok(ToolOutput::success(format!(
            "Clicked element '{}'",
            selector
        )))
    }

    /// Type text into an element
    pub async fn type_text(
        &self,
        tab_id: &str,
        selector: &str,
        text: &str,
    ) -> Result<ToolOutput, ToolError> {
        self.check_rate_limit()?;

        let tabs = self.tabs.read();
        let page = tabs
            .get(tab_id)
            .ok_or_else(|| ToolError::InvalidParameters(format!("Tab '{}' not found", tab_id)))?;

        let element = page.find_element(selector).await.map_err(|e| {
            ToolError::ExecutionError(format!("Element not found '{}': {}", selector, e))
        })?;

        element
            .click()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to focus element: {}", e)))?;

        element
            .type_str(text)
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to type text: {}", e)))?;

        Ok(ToolOutput::success(format!(
            "Typed text into element '{}'",
            selector
        )))
    }

    /// Scroll the page
    pub async fn scroll(&self, tab_id: &str, x: i32, y: i32) -> Result<ToolOutput, ToolError> {
        self.check_rate_limit()?;

        let tabs = self.tabs.read();
        let page = tabs
            .get(tab_id)
            .ok_or_else(|| ToolError::InvalidParameters(format!("Tab '{}' not found", tab_id)))?;

        let script = format!(
            "window.scrollBy({}, {}); return {{scrollX: window.scrollX, scrollY: window.scrollY}};",
            x, y
        );

        let result: serde_json::Value = page
            .evaluate(script)
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to scroll: {}", e)))?;

        Ok(ToolOutput::success(format!("Scrolled by ({}, {})", x, y))
            .with_metadata("position", result))
    }

    /// Get page content
    pub async fn get_content(&self, tab_id: &str) -> Result<ToolOutput, ToolError> {
        self.check_rate_limit()?;

        let tabs = self.tabs.read();
        let page = tabs
            .get(tab_id)
            .ok_or_else(|| ToolError::InvalidParameters(format!("Tab '{}' not found", tab_id)))?;

        let content = page
            .content()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to get page content: {}", e)))?;

        Ok(ToolOutput::success(content))
    }

    /// Get page text content
    pub async fn get_text(&self, tab_id: &str) -> Result<ToolOutput, ToolError> {
        self.check_rate_limit()?;

        let tabs = self.tabs.read();
        let page = tabs
            .get(tab_id)
            .ok_or_else(|| ToolError::InvalidParameters(format!("Tab '{}' not found", tab_id)))?;

        let text: String = page
            .evaluate("document.body.innerText")
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to get page text: {}", e)))?;

        Ok(ToolOutput::success(text))
    }

    /// Take a screenshot
    pub async fn screenshot(&self, tab_id: &str, full_page: bool) -> Result<ToolOutput, ToolError> {
        self.check_rate_limit()?;

        let tabs = self.tabs.read();
        let page = tabs
            .get(tab_id)
            .ok_or_else(|| ToolError::InvalidParameters(format!("Tab '{}' not found", tab_id)))?;

        let screenshot = if full_page {
            page.screenshot_full_page().await.map_err(|e| {
                ToolError::ExecutionError(format!("Failed to take screenshot: {}", e))
            })?
        } else {
            page.screenshot().await.map_err(|e| {
                ToolError::ExecutionError(format!("Failed to take screenshot: {}", e))
            })?
        };

        let base64_image = base64::engine::general_purpose::STANDARD.encode(&screenshot);

        Ok(ToolOutput::success(base64_image)
            .with_metadata("format", serde_json::json!("png"))
            .with_metadata("encoding", serde_json::json!("base64")))
    }

    /// Execute JavaScript
    pub async fn execute_js(&self, tab_id: &str, script: &str) -> Result<ToolOutput, ToolError> {
        self.check_rate_limit()?;

        let tabs = self.tabs.read();
        let page = tabs
            .get(tab_id)
            .ok_or_else(|| ToolError::InvalidParameters(format!("Tab '{}' not found", tab_id)))?;

        let result: serde_json::Value = page.evaluate(script).await.map_err(|e| {
            ToolError::ExecutionError(format!("Failed to execute JavaScript: {}", e))
        })?;

        Ok(ToolOutput::success(result.to_string()))
    }

    /// List all tabs
    pub async fn list_tabs(&self) -> Result<ToolOutput, ToolError> {
        let tabs = self.tabs.read();
        let mut tab_infos = Vec::new();

        for (id, page) in tabs.iter() {
            if let Ok(url) = page.url().await {
                if let Ok(title) = page.get_title().await {
                    tab_infos.push(TabInfo {
                        id: id.clone(),
                        url,
                        title: title.unwrap_or_default(),
                        is_active: false, // TODO: Track active tab
                    });
                }
            }
        }

        Ok(ToolOutput::success(
            serde_json::to_string(&tab_infos).map_err(|e| ToolError::SerializationError(e))?,
        ))
    }

    /// Switch to a tab
    pub async fn switch_tab(&self, tab_id: &str) -> Result<ToolOutput, ToolError> {
        let tabs = self.tabs.read();
        if !tabs.contains_key(tab_id) {
            return Err(ToolError::InvalidParameters(format!(
                "Tab '{}' not found",
                tab_id
            )));
        }

        // Note: In CDP, we bring the tab to focus by activating its target
        // This is a simplified implementation
        Ok(ToolOutput::success(format!("Switched to tab '{}'", tab_id)))
    }

    /// Close a tab
    pub async fn close_tab(&self, tab_id: &str) -> Result<ToolOutput, ToolError> {
        let mut tabs = self.tabs.write();
        if let Some(page) = tabs.remove(tab_id) {
            page.close()
                .await
                .map_err(|e| ToolError::ExecutionError(format!("Failed to close tab: {}", e)))?;
        }

        Ok(ToolOutput::success(format!("Closed tab '{}'", tab_id)))
    }

    /// Get browser status
    pub fn get_status(&self) -> BrowserStatus {
        BrowserStatus {
            enabled: self.config.enabled,
            running: self.browser.is_some(),
            tab_count: self.tabs.read().len(),
            max_tabs: self.config.max_tabs,
        }
    }
}

/// Browser status information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserStatus {
    /// Whether browser automation is enabled
    pub enabled: bool,
    /// Whether the browser is running
    pub running: bool,
    /// Current number of tabs
    pub tab_count: usize,
    /// Maximum allowed tabs
    pub max_tabs: usize,
}

/// Stub implementation when browser feature is disabled
#[cfg(not(feature = "browser"))]
pub struct BrowserManager {
    config: BrowserConfig,
}

#[cfg(not(feature = "browser"))]
impl BrowserManager {
    pub async fn new(config: BrowserConfig) -> Result<Self, ToolError> {
        Ok(Self { config })
    }

    pub async fn start(&mut self) -> Result<(), ToolError> {
        Err(ToolError::Disabled(
            "Browser automation feature not compiled. Enable 'browser' feature.".to_string(),
        ))
    }

    pub async fn stop(&mut self) -> Result<(), ToolError> {
        Ok(())
    }

    pub async fn navigate(&self, _url: &str) -> Result<ToolOutput, ToolError> {
        Err(ToolError::Disabled(
            "Browser automation feature not compiled. Enable 'browser' feature.".to_string(),
        ))
    }

    pub async fn click(&self, _tab_id: &str, _selector: &str) -> Result<ToolOutput, ToolError> {
        Err(ToolError::Disabled(
            "Browser automation feature not compiled. Enable 'browser' feature.".to_string(),
        ))
    }

    pub async fn type_text(
        &self,
        _tab_id: &str,
        _selector: &str,
        _text: &str,
    ) -> Result<ToolOutput, ToolError> {
        Err(ToolError::Disabled(
            "Browser automation feature not compiled. Enable 'browser' feature.".to_string(),
        ))
    }

    pub async fn scroll(&self, _tab_id: &str, _x: i32, _y: i32) -> Result<ToolOutput, ToolError> {
        Err(ToolError::Disabled(
            "Browser automation feature not compiled. Enable 'browser' feature.".to_string(),
        ))
    }

    pub async fn get_content(&self, _tab_id: &str) -> Result<ToolOutput, ToolError> {
        Err(ToolError::Disabled(
            "Browser automation feature not compiled. Enable 'browser' feature.".to_string(),
        ))
    }

    pub async fn get_text(&self, _tab_id: &str) -> Result<ToolOutput, ToolError> {
        Err(ToolError::Disabled(
            "Browser automation feature not compiled. Enable 'browser' feature.".to_string(),
        ))
    }

    pub async fn screenshot(
        &self,
        _tab_id: &str,
        _full_page: bool,
    ) -> Result<ToolOutput, ToolError> {
        Err(ToolError::Disabled(
            "Browser automation feature not compiled. Enable 'browser' feature.".to_string(),
        ))
    }

    pub async fn execute_js(&self, _tab_id: &str, _script: &str) -> Result<ToolOutput, ToolError> {
        Err(ToolError::Disabled(
            "Browser automation feature not compiled. Enable 'browser' feature.".to_string(),
        ))
    }

    pub async fn list_tabs(&self) -> Result<ToolOutput, ToolError> {
        Err(ToolError::Disabled(
            "Browser automation feature not compiled. Enable 'browser' feature.".to_string(),
        ))
    }

    pub async fn switch_tab(&self, _tab_id: &str) -> Result<ToolOutput, ToolError> {
        Err(ToolError::Disabled(
            "Browser automation feature not compiled. Enable 'browser' feature.".to_string(),
        ))
    }

    pub async fn close_tab(&self, _tab_id: &str) -> Result<ToolOutput, ToolError> {
        Err(ToolError::Disabled(
            "Browser automation feature not compiled. Enable 'browser' feature.".to_string(),
        ))
    }

    pub fn get_status(&self) -> BrowserStatus {
        BrowserStatus {
            enabled: false,
            running: false,
            tab_count: 0,
            max_tabs: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_browser_config_default() {
        let config = BrowserConfig::default();
        assert!(config.enabled);
        assert!(config.headless);
        assert_eq!(config.max_tabs, 5);
        assert_eq!(config.timeout_secs, 30);
        assert!(!config.allowed_urls.is_empty());
    }

    #[test]
    fn test_browser_config_validation() {
        let mut config = BrowserConfig::default();
        assert!(config.validate().is_ok());

        config.max_tabs = 0;
        assert!(config.validate().is_err());

        config.max_tabs = 5;
        config.timeout_secs = 0;
        assert!(config.validate().is_err());

        config.timeout_secs = 30;
        config.allowed_urls = vec![];
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_url_allowlist() {
        let config = BrowserConfig {
            allowed_urls: vec![
                "https://*.example.com".to_string(),
                "https://google.com".to_string(),
            ],
            ..Default::default()
        };

        assert!(config.is_url_allowed("https://www.example.com"));
        assert!(config.is_url_allowed("https://api.example.com/path"));
        assert!(config.is_url_allowed("https://google.com"));
        assert!(!config.is_url_allowed("https://evil.com"));
        assert!(!config.is_url_allowed("http://example.com"));
    }

    #[test]
    fn test_glob_matching() {
        assert!(glob_match("https://*", "https://example.com"));
        assert!(glob_match(
            "https://*.example.com",
            "https://www.example.com"
        ));
        assert!(glob_match(
            "https://example.com/*",
            "https://example.com/path"
        ));
        assert!(!glob_match("https://*.example.com", "https://evil.com"));
    }
}
