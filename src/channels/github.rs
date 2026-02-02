//! GitHub channel plugin.
//!
//! Connects to GitHub for repository management, issue tracking, and actions.

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};

/// GitHub channel configuration
#[derive(Debug, Clone)]
pub struct GitHubConfig {
    /// GitHub Personal Access Token
    pub token: String,
    /// Default repository (owner/repo format)
    pub default_repo: Option<String>,
    /// GitHub API base URL
    pub api_url: Option<String>,
}

/// A channel plugin for GitHub integration.
pub struct GitHubChannel {
    client: reqwest::blocking::Client,
    token: String,
    default_repo: String,
    api_url: String,
}

impl GitHubChannel {
    /// Create a new GitHub channel.
    pub fn new(config: GitHubConfig) -> Self {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap();

        Self {
            client,
            token: config.token,
            default_repo: config.default_repo.unwrap_or_default(),
            api_url: config
                .api_url
                .unwrap_or_else(|| "https://api.github.com".to_string()),
        }
    }

    /// Make an authenticated API request.
    fn api_request(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, BindingError> {
        let url = format!("{}/{}", self.api_url.trim_end_matches('/'), path);

        let mut req = self
            .client
            .request(method, &url)
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github.v3+json")
            .header("User-Agent", "Tinyrobot-Bot");

        if let Some(b) = body {
            req = req.json(&b);
        }

        let response = req
            .send()
            .map_err(|e| BindingError::WasmtimeError(format!("HTTP error: {}", e)))?;

        if response.status() == 200 || response.status() == 201 {
            response
                .json()
                .map_err(|e| BindingError::WasmtimeError(format!("JSON error: {}", e)))
        } else {
            let err = response
                .text()
                .unwrap_or_else(|_| "Unknown error".to_string());
            Err(BindingError::WasmtimeError(format!(
                "GitHub API error: {}",
                err
            )))
        }
    }

    /// Get repository info.
    fn get_repo(&self, repo: &str) -> Result<serde_json::Value, BindingError> {
        self.api_request(reqwest::Method::GET, &format!("repos/{}", repo), None)
    }

    /// List recent issues.
    fn list_issues(&self, repo: &str, state: &str) -> Result<DeliveryResult, BindingError> {
        let issues_result = self.api_request(
            reqwest::Method::GET,
            &format!("repos/{}/issues?state={}", repo, state),
            None,
        )?;

        let issues = issues_result.as_array().cloned().unwrap_or_default();

        let mut result = format!("Issues in {}:\n", repo);
        for issue in issues.iter().take(10) {
            let num = issue["number"].as_i64().unwrap_or(0);
            let title = issue["title"].as_str().unwrap_or("");
            result += &format!("  #{}: {}\n", num, title);
        }
        Ok(DeliveryResult {
            ok: true,
            message_id: Some(result),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: None,
            poll_id: None,
        })
    }
}

impl ChannelPluginInstance for GitHubChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "github".to_string(),
            label: "GitHub".to_string(),
            selection_label: "GitHub Integration".to_string(),
            docs_path: "".to_string(),
            blurb: "Manage GitHub repositories, issues, and actions".to_string(),
            order: 50,
        })
    }

    fn get_capabilities(&self) -> Result<ChannelCapabilities, BindingError> {
        Ok(ChannelCapabilities {
            media: false,
            ..Default::default()
        })
    }

    fn send_text(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        let text = ctx.text.trim();
        let parts: Vec<&str> = text.split_whitespace().collect();

        if parts.is_empty() {
            return Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("Usage: github <repo> [command] [args]".to_string()),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            });
        }

        let repo = if parts[0].contains('/') && parts.len() > 1 {
            parts[0].to_string()
        } else if !self.default_repo.is_empty() {
            self.default_repo.clone()
        } else {
            return Ok(DeliveryResult {
                ok: false,
                message_id: None,
                error: Some("No repository specified".to_string()),
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            });
        };

        let arg_idx = if parts[0].contains('/') && parts.len() > 1 {
            1
        } else {
            0
        };
        let cmd = parts.get(arg_idx).map(|s| *s).unwrap_or("info");

        match cmd {
            "info" | "status" => {
                let repo_info = self.get_repo(&repo)?;
                let name = repo_info["full_name"].as_str().unwrap_or("");
                let stars = repo_info["stargazers_count"].as_i64().unwrap_or(0);
                let forks = repo_info["forks_count"].as_i64().unwrap_or(0);
                Ok(DeliveryResult {
                    ok: true,
                    message_id: Some(format!("{} - Stars: {} | Forks: {}", name, stars, forks)),
                    error: None,
                    retryable: false,
                    conversation_id: None,
                    to_jid: None,
                    poll_id: None,
                })
            }
            "issues" | "list" => {
                let state = parts.get(arg_idx + 1).map(|s| *s).unwrap_or("open");
                self.list_issues(&repo, state)
            }
            "help" | _ => Ok(DeliveryResult {
                ok: true,
                message_id: Some("GitHub commands:\n  info - Repository info\n  issues [open|closed] - List issues".to_string()),
                error: None,
                retryable: false,
                conversation_id: None,
                to_jid: None,
                poll_id: None,
            }),
        }
    }

    fn send_media(&self, _ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        Ok(DeliveryResult {
            ok: false,
            message_id: None,
            error: Some("Media not supported for GitHub".to_string()),
            retryable: false,
            conversation_id: None,
            to_jid: None,
            poll_id: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_channel_get_info() {
        let gh = GitHubChannel::new(GitHubConfig {
            token: "test_token".to_string(),
            default_repo: Some("owner/repo".to_string()),
            api_url: None,
        });
        let info = gh.get_info().unwrap();
        assert_eq!(info.id, "github");
        assert_eq!(info.label, "GitHub");
    }
}
