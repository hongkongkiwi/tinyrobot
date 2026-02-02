//! Web Search and Fetch Tools
//!
//! Provides tools for searching the web and fetching content from URLs.
//! Supports multiple search providers and includes safety features like
//! URL validation and content size limits.

use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::tools::{BoxFuture, Tool, ToolError, ToolOutput};

/// Web search configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebSearchConfig {
    /// Default search provider
    #[serde(default = "default_provider")]
    pub provider: SearchProvider,
    /// Maximum results to return
    #[serde(default = "default_max_results")]
    pub max_results: usize,
    /// Request timeout in seconds
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
    /// User agent string
    #[serde(default = "default_user_agent")]
    pub user_agent: String,
    /// Whether to enable safe search
    #[serde(default = "default_safe_search")]
    pub safe_search: bool,
    /// API keys for search providers
    #[serde(default)]
    pub api_keys: HashMap<String, String>,
}

fn default_provider() -> SearchProvider {
    SearchProvider::DuckDuckGo
}

fn default_max_results() -> usize {
    10
}

fn default_timeout() -> u64 {
    30
}

fn default_user_agent() -> String {
    "Tinyrobot/1.0 (Web Search Tool)".to_string()
}

fn default_safe_search() -> bool {
    true
}

impl Default for WebSearchConfig {
    fn default() -> Self {
        Self {
            provider: default_provider(),
            max_results: default_max_results(),
            timeout_secs: default_timeout(),
            user_agent: default_user_agent(),
            safe_search: default_safe_search(),
            api_keys: HashMap::new(),
        }
    }
}

/// Search provider types
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchProvider {
    /// DuckDuckGo (no API key required)
    DuckDuckGo,
    /// Google Custom Search
    Google,
    /// Bing Search
    Bing,
    /// Brave Search
    Brave,
    /// Serper (Google via Serper)
    Serper,
}

/// Search result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    /// Result title
    pub title: String,
    /// Result URL
    pub url: String,
    /// Result snippet/description
    pub snippet: String,
    /// Source domain
    pub domain: String,
}

/// Web search tool
pub struct WebSearchTool {
    config: WebSearchConfig,
}

impl WebSearchTool {
    /// Create a new web search tool with default config
    pub fn new() -> Self {
        Self {
            config: WebSearchConfig::default(),
        }
    }

    /// Create with custom config
    pub fn with_config(config: WebSearchConfig) -> Self {
        Self { config }
    }

    /// Perform search using configured provider
    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>, ToolError> {
        match self.config.provider {
            SearchProvider::DuckDuckGo => self.search_duckduckgo(query, limit).await,
            SearchProvider::Google => self.search_google(query, limit).await,
            SearchProvider::Bing => self.search_bing(query, limit).await,
            SearchProvider::Brave => self.search_brave(query, limit).await,
            SearchProvider::Serper => self.search_serper(query, limit).await,
        }
    }

    /// Search using DuckDuckGo Instant Answer API
    async fn search_duckduckgo(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SearchResult>, ToolError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(self.config.timeout_secs))
            .user_agent(&self.config.user_agent)
            .build()
            .map_err(|e| {
                ToolError::ExecutionError(format!("Failed to build HTTP client: {}", e))
            })?;

        // DuckDuckGo instant answer API
        let url = format!(
            "https://duckduckgo.com/html/?q={}",
            encode_uri_component(query)
        );

        let response = client
            .get(&url)
            .send()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Search request failed: {}", e)))?;

        let html = response
            .text()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to read response: {}", e)))?;

        // Parse results (basic HTML parsing)
        let results = parse_duckduckgo_results(&html, limit)?;

        Ok(results)
    }

    /// Search using Google Custom Search API
    async fn search_google(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SearchResult>, ToolError> {
        let api_key = self.config.api_keys.get("google").ok_or_else(|| {
            ToolError::ExecutionError(
                "Google API key not configured. Set api_keys.google in config.".to_string(),
            )
        })?;

        let cx = self.config.api_keys.get("google_cx").ok_or_else(|| {
            ToolError::ExecutionError(
                "Google Custom Search Engine ID not configured. Set api_keys.google_cx in config."
                    .to_string(),
            )
        })?;

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(self.config.timeout_secs))
            .build()
            .map_err(|e| {
                ToolError::ExecutionError(format!("Failed to build HTTP client: {}", e))
            })?;

        let url = format!(
            "https://www.googleapis.com/customsearch/v1?key={}&cx={}&q={}&num={}",
            api_key,
            cx,
            encode_uri_component(query),
            limit.min(10)
        );

        let response = client
            .get(&url)
            .send()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Search request failed: {}", e)))?;

        let data: serde_json::Value = response
            .json()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to parse response: {}", e)))?;

        let mut results = Vec::new();

        if let Some(items) = data.get("items").and_then(|v| v.as_array()) {
            for item in items.iter().take(limit) {
                if let (Some(title), Some(link), Some(snippet)) = (
                    item.get("title").and_then(|v| v.as_str()),
                    item.get("link").and_then(|v| v.as_str()),
                    item.get("snippet").and_then(|v| v.as_str()),
                ) {
                    let domain = extract_domain(link);
                    results.push(SearchResult {
                        title: title.to_string(),
                        url: link.to_string(),
                        snippet: snippet.to_string(),
                        domain,
                    });
                }
            }
        }

        Ok(results)
    }

    /// Search using Bing Search API
    async fn search_bing(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>, ToolError> {
        let api_key = self.config.api_keys.get("bing").ok_or_else(|| {
            ToolError::ExecutionError(
                "Bing API key not configured. Set api_keys.bing in config.".to_string(),
            )
        })?;

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(self.config.timeout_secs))
            .build()
            .map_err(|e| {
                ToolError::ExecutionError(format!("Failed to build HTTP client: {}", e))
            })?;

        let url = format!(
            "https://api.bing.microsoft.com/v7.0/search?q={}&count={}",
            encode_uri_component(query),
            limit.min(50)
        );

        let response = client
            .get(&url)
            .header("Ocp-Apim-Subscription-Key", api_key)
            .send()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Search request failed: {}", e)))?;

        let data: serde_json::Value = response
            .json()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to parse response: {}", e)))?;

        let mut results = Vec::new();

        if let Some(web_pages) = data
            .get("webPages")
            .and_then(|v| v.get("value"))
            .and_then(|v| v.as_array())
        {
            for page in web_pages.iter().take(limit) {
                if let (Some(name), Some(url), Some(snippet)) = (
                    page.get("name").and_then(|v| v.as_str()),
                    page.get("url").and_then(|v| v.as_str()),
                    page.get("snippet").and_then(|v| v.as_str()),
                ) {
                    let domain = extract_domain(url);
                    results.push(SearchResult {
                        title: name.to_string(),
                        url: url.to_string(),
                        snippet: snippet.to_string(),
                        domain,
                    });
                }
            }
        }

        Ok(results)
    }

    /// Search using Brave Search API
    async fn search_brave(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SearchResult>, ToolError> {
        let api_key = self.config.api_keys.get("brave").ok_or_else(|| {
            ToolError::ExecutionError(
                "Brave API key not configured. Set api_keys.brave in config.".to_string(),
            )
        })?;

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(self.config.timeout_secs))
            .build()
            .map_err(|e| {
                ToolError::ExecutionError(format!("Failed to build HTTP client: {}", e))
            })?;

        let url = format!(
            "https://api.search.brave.com/res/v1/web/search?q={}&count={}&offset=0",
            encode_uri_component(query),
            limit.min(20)
        );

        let response = client
            .get(&url)
            .header("X-Subscription-Token", api_key)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Search request failed: {}", e)))?;

        let data: serde_json::Value = response
            .json()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to parse response: {}", e)))?;

        let mut results = Vec::new();

        if let Some(web_results) = data
            .get("web")
            .and_then(|v| v.get("results"))
            .and_then(|v| v.as_array())
        {
            for result in web_results.iter().take(limit) {
                if let (Some(title), Some(url), Some(description)) = (
                    result.get("title").and_then(|v| v.as_str()),
                    result.get("url").and_then(|v| v.as_str()),
                    result.get("description").and_then(|v| v.as_str()),
                ) {
                    let domain = extract_domain(url);
                    results.push(SearchResult {
                        title: title.to_string(),
                        url: url.to_string(),
                        snippet: description.to_string(),
                        domain,
                    });
                }
            }
        }

        Ok(results)
    }

    /// Search using Serper (Google via Serper)
    async fn search_serper(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SearchResult>, ToolError> {
        let api_key = self.config.api_keys.get("serper").ok_or_else(|| {
            ToolError::ExecutionError(
                "Serper API key not configured. Set api_keys.serper in config.".to_string(),
            )
        })?;

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(self.config.timeout_secs))
            .build()
            .map_err(|e| {
                ToolError::ExecutionError(format!("Failed to build HTTP client: {}", e))
            })?;

        let response = client
            .post("https://google.serper.dev/search")
            .header("X-API-KEY", api_key)
            .header("Content-Type", "application/json")
            .json(&json!({
                "q": query,
                "num": limit.min(100)
            }))
            .send()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Search request failed: {}", e)))?;

        let data: serde_json::Value = response
            .json()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to parse response: {}", e)))?;

        let mut results = Vec::new();

        if let Some(organic) = data.get("organic").and_then(|v| v.as_array()) {
            for item in organic.iter().take(limit) {
                if let (Some(title), Some(link), Some(snippet)) = (
                    item.get("title").and_then(|v| v.as_str()),
                    item.get("link").and_then(|v| v.as_str()),
                    item.get("snippet").and_then(|v| v.as_str()),
                ) {
                    let domain = extract_domain(link);
                    results.push(SearchResult {
                        title: title.to_string(),
                        url: link.to_string(),
                        snippet: snippet.to_string(),
                        domain,
                    });
                }
            }
        }

        Ok(results)
    }
}

impl Default for WebSearchTool {
    fn default() -> Self {
        Self::new()
    }
}

impl Tool for WebSearchTool {
    fn name(&self) -> &str {
        "web_search"
    }

    fn description(&self) -> &str {
        "Search the web for information. Supports DuckDuckGo (default, no API key), Google, Bing, Brave, and Serper."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "The search query"
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of results to return (default: 10)",
                    "minimum": 1,
                    "maximum": 50,
                    "default": 10
                }
            },
            "required": ["query"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let query = params
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("query required".to_string()))?;

            let limit = params
                .get("limit")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
                .unwrap_or(self.config.max_results);

            if query.is_empty() {
                return Err(ToolError::InvalidParameters(
                    "query cannot be empty".to_string(),
                ));
            }

            let results = self.search(query, limit).await?;

            if results.is_empty() {
                return Ok(ToolOutput::success("No results found.".to_string()));
            }

            let output = serde_json::to_string_pretty(&results)
                .map_err(|e| ToolError::SerializationError(e))?;

            Ok(ToolOutput::success(output)
                .with_metadata("count", serde_json::json!(results.len()))
                .with_metadata(
                    "provider",
                    serde_json::json!(format!("{:?}", self.config.provider)),
                ))
        })
    }
}

/// Web fetch tool - fetches content from a URL
pub struct WebFetchTool {
    config: WebFetchConfig,
}

/// Web fetch configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebFetchConfig {
    /// Request timeout in seconds
    #[serde(default = "default_fetch_timeout")]
    pub timeout_secs: u64,
    /// Maximum content size in bytes
    #[serde(default = "default_max_size")]
    pub max_size: usize,
    /// User agent string
    #[serde(default = "default_fetch_user_agent")]
    pub user_agent: String,
    /// Whether to follow redirects
    #[serde(default = "default_follow_redirects")]
    pub follow_redirects: bool,
    /// Maximum number of redirects
    #[serde(default = "default_max_redirects")]
    pub max_redirects: usize,
}

fn default_fetch_timeout() -> u64 {
    30
}

fn default_max_size() -> usize {
    10 * 1024 * 1024 // 10 MB
}

fn default_fetch_user_agent() -> String {
    "Tinyrobot/1.0 (Web Fetch Tool)".to_string()
}

fn default_follow_redirects() -> bool {
    true
}

fn default_max_redirects() -> usize {
    5
}

impl Default for WebFetchConfig {
    fn default() -> Self {
        Self {
            timeout_secs: default_fetch_timeout(),
            max_size: default_max_size(),
            user_agent: default_fetch_user_agent(),
            follow_redirects: default_follow_redirects(),
            max_redirects: default_max_redirects(),
        }
    }
}

impl WebFetchTool {
    /// Create a new web fetch tool with default config
    pub fn new() -> Self {
        Self {
            config: WebFetchConfig::default(),
        }
    }

    /// Create with custom config
    pub fn with_config(config: WebFetchConfig) -> Self {
        Self { config }
    }

    /// Validate URL for safety
    fn validate_url(&self, url: &str) -> Result<reqwest::Url, ToolError> {
        let parsed = reqwest::Url::parse(url)
            .map_err(|e| ToolError::InvalidParameters(format!("Invalid URL: {}", e)))?;

        // Only allow HTTP and HTTPS
        if parsed.scheme() != "http" && parsed.scheme() != "https" {
            return Err(ToolError::InvalidParameters(
                "Only HTTP and HTTPS URLs are allowed".to_string(),
            ));
        }

        // Block private IP ranges
        if let Some(host) = parsed.host_str() {
            if is_private_host(host) {
                return Err(ToolError::InvalidParameters(
                    "Private IP addresses and localhost are not allowed".to_string(),
                ));
            }
        }

        Ok(parsed)
    }

    /// Fetch content from URL
    async fn fetch(&self, url: &str) -> Result<FetchedContent, ToolError> {
        let validated_url = self.validate_url(url)?;

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(self.config.timeout_secs))
            .user_agent(&self.config.user_agent)
            .redirect(if self.config.follow_redirects {
                reqwest::redirect::Policy::limited(self.config.max_redirects)
            } else {
                reqwest::redirect::Policy::none()
            })
            .build()
            .map_err(|e| {
                ToolError::ExecutionError(format!("Failed to build HTTP client: {}", e))
            })?;

        let response = client
            .get(validated_url.as_str())
            .send()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Request failed: {}", e)))?;

        let status = response.status();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());

        // Check content length if available
        if let Some(content_length) = response.content_length() {
            if content_length > self.config.max_size as u64 {
                return Err(ToolError::ExecutionError(format!(
                    "Content too large: {} bytes (max: {})",
                    content_length, self.config.max_size
                )));
            }
        }

        let bytes = response
            .bytes()
            .await
            .map_err(|e| ToolError::ExecutionError(format!("Failed to read response: {}", e)))?;

        // Check actual size
        if bytes.len() > self.config.max_size {
            return Err(ToolError::ExecutionError(format!(
                "Content too large: {} bytes (max: {})",
                bytes.len(),
                self.config.max_size
            )));
        }

        let content = String::from_utf8_lossy(&bytes).to_string();

        Ok(FetchedContent {
            url: validated_url.to_string(),
            status_code: status.as_u16(),
            content_type,
            content,
            size: bytes.len(),
        })
    }
}

impl Default for WebFetchTool {
    fn default() -> Self {
        Self::new()
    }
}

impl Tool for WebFetchTool {
    fn name(&self) -> &str {
        "web_fetch"
    }

    fn description(&self) -> &str {
        "Fetch content from a URL. Supports HTTP/HTTPS with safety checks for private IPs and size limits."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "url": {
                    "type": "string",
                    "description": "The URL to fetch"
                }
            },
            "required": ["url"]
        })
    }

    fn requires_approval(&self) -> bool {
        true // Requires approval as it makes external network requests
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let url = params
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("url required".to_string()))?;

            let fetched = self.fetch(url).await?;

            let output = serde_json::to_string_pretty(&fetched)
                .map_err(|e| ToolError::SerializationError(e))?;

            Ok(ToolOutput::success(output)
                .with_metadata("status_code", serde_json::json!(fetched.status_code))
                .with_metadata("size", serde_json::json!(fetched.size)))
        })
    }
}

/// Fetched content
#[derive(Debug, Clone, Serialize, Deserialize)]
struct FetchedContent {
    /// Final URL after redirects
    pub url: String,
    /// HTTP status code
    pub status_code: u16,
    /// Content-Type header
    pub content_type: Option<String>,
    /// Content body
    pub content: String,
    /// Content size in bytes
    pub size: usize,
}

/// Extract domain from URL
fn extract_domain(url: &str) -> String {
    url.parse::<reqwest::Url>()
        .ok()
        .and_then(|u| u.host_str().map(|s| s.to_string()))
        .unwrap_or_default()
}

/// Encode a string for use in a URL query parameter
fn encode_uri_component(s: &str) -> String {
    // Simple percent-encoding for query parameters
    s.chars()
        .map(|c| match c {
            ' ' => "%20".to_string(),
            '&' => "%26".to_string(),
            '=' => "%3D".to_string(),
            '?' => "%3F".to_string(),
            '#' => "%23".to_string(),
            '%' => "%25".to_string(),
            '+' => "%2B".to_string(),
            '/' => "%2F".to_string(),
            ':' => "%3A".to_string(),
            c if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' || c == '~' => {
                c.to_string()
            }
            c => format!("%{:02X}", c as u8),
        })
        .collect()
}

/// Check if host is a private IP or localhost
fn is_private_host(host: &str) -> bool {
    // Check for localhost variants
    if host == "localhost" || host == "127.0.0.1" || host == "::1" {
        return true;
    }

    // Check for private IP ranges
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        if ip.is_loopback() {
            return true;
        }
        // Check for private IPv4 ranges
        if let std::net::IpAddr::V4(ipv4) = ip {
            let octets = ipv4.octets();
            // 10.0.0.0/8
            if octets[0] == 10 {
                return true;
            }
            // 172.16.0.0/12
            if octets[0] == 172 && (octets[1] >= 16 && octets[1] <= 31) {
                return true;
            }
            // 192.168.0.0/16
            if octets[0] == 192 && octets[1] == 168 {
                return true;
            }
            // 169.254.0.0/16 (link-local)
            if octets[0] == 169 && octets[1] == 254 {
                return true;
            }
            // 127.0.0.0/8 (loopback)
            if octets[0] == 127 {
                return true;
            }
        }
        // Check for link-local IPv6
        if let std::net::IpAddr::V6(ipv6) = ip {
            let segments = ipv6.segments();
            // fe80::/10
            if segments[0] & 0xffc0 == 0xfe80 {
                return true;
            }
        }
    }

    // Check for internal-looking hostnames
    if host.ends_with(".local") || host.ends_with(".internal") {
        return true;
    }

    false
}

/// Parse DuckDuckGo HTML results (basic implementation)
fn parse_duckduckgo_results(_html: &str, _limit: usize) -> Result<Vec<SearchResult>, ToolError> {
    // This is a simplified parser - in production you'd use a proper HTML parser like scraper
    // For now, return an error suggesting API-based search
    // A full implementation would parse the DuckDuckGo HTML response
    Err(ToolError::ExecutionError(
        "DuckDuckGo HTML parsing requires the 'scraper' feature. Please use a search provider with API key support.".to_string()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_web_search_tool_schema() {
        let tool = WebSearchTool::new();
        assert_eq!(tool.name(), "web_search");
        assert!(!tool.requires_approval());

        let schema = tool.parameters_schema();
        assert!(schema["properties"]["query"].is_object());
        assert!(schema["properties"]["limit"].is_object());
    }

    #[test]
    fn test_web_fetch_tool_schema() {
        let tool = WebFetchTool::new();
        assert_eq!(tool.name(), "web_fetch");
        assert!(tool.requires_approval());

        let schema = tool.parameters_schema();
        assert!(schema["properties"]["url"].is_object());
    }

    #[test]
    fn test_extract_domain() {
        assert_eq!(
            extract_domain("https://www.example.com/path"),
            "www.example.com"
        );
        assert_eq!(extract_domain("https://api.example.com"), "api.example.com");
    }

    #[test]
    fn test_is_private_host() {
        assert!(is_private_host("localhost"));
        assert!(is_private_host("127.0.0.1"));
        assert!(is_private_host("::1"));
        assert!(is_private_host("192.168.1.1"));
        assert!(is_private_host("10.0.0.1"));
        assert!(is_private_host("internal.local"));

        assert!(!is_private_host("google.com"));
        assert!(!is_private_host("example.com"));
    }

    #[test]
    fn test_url_validation() {
        let tool = WebFetchTool::new();

        // Valid URLs
        assert!(tool.validate_url("https://example.com").is_ok());
        assert!(tool.validate_url("http://example.com/path").is_ok());

        // Invalid URLs
        assert!(tool.validate_url("ftp://example.com").is_err());
        assert!(tool.validate_url("file:///etc/passwd").is_err());
        assert!(tool.validate_url("https://localhost").is_err());
        assert!(tool.validate_url("https://127.0.0.1").is_err());
        assert!(tool.validate_url("https://192.168.1.1").is_err());
    }

    #[test]
    fn test_web_search_config_default() {
        let config = WebSearchConfig::default();
        assert_eq!(config.max_results, 10);
        assert_eq!(config.timeout_secs, 30);
        assert!(config.safe_search);
        assert!(!config.user_agent.is_empty());
    }

    #[test]
    fn test_web_fetch_config_default() {
        let config = WebFetchConfig::default();
        assert_eq!(config.timeout_secs, 30);
        assert_eq!(config.max_size, 10 * 1024 * 1024);
        assert!(config.follow_redirects);
        assert_eq!(config.max_redirects, 5);
    }
}
