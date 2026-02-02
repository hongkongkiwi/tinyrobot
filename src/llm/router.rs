//! LLM Provider Router.
//!
//! Routes requests to the appropriate provider based on model name,
//! handles model aliases, and provides failover capabilities.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing;

use crate::llm::{
    health::{HealthStatus, ProviderHealth, ProviderHealthMonitor},
    CompletionRequest, HealthCheckStatus, LlmError, LlmProvider, ModelAliases, ProviderConfig,
    ProviderUsage, StreamEvent, TokenUsage,
};

use crate::llm::failover::{FailoverManager, FailoverManagerBuilder};
use crate::llm::oauth::OAuthProfileManager;

/// Configuration for the LLM router.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RouterConfig {
    /// Default model to use when none is specified.
    pub default_model: String,

    /// Provider configurations keyed by provider name.
    pub providers: HashMap<String, ProviderConfig>,

    /// Model aliases (e.g., "fast" -> "gpt-4o-mini").
    #[serde(default)]
    pub aliases: ModelAliases,

    /// Failover configuration.
    #[serde(default)]
    pub failover: FailoverConfig,
}

/// Failover configuration (re-exported from failover module).
pub use crate::llm::failover::FailoverConfig;

/// Model information for listing available models.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    /// Model identifier.
    pub id: String,
    /// Provider identifier.
    pub provider: String,
    /// Human-readable name.
    pub name: String,
    /// Context length if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_length: Option<usize>,
    /// Health status of the provider.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub health: Option<String>,
}

/// Pricing information for a model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PricingInfo {
    /// Input price per 1M tokens.
    pub input_price_per_mtok: f64,
    /// Output price per 1M tokens.
    pub output_price_per_mtok: f64,
}

fn default_true() -> bool {
    true
}

/// Enhanced router configuration.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EnhancedRouterConfig {
    /// Default model to use when none is specified.
    pub default_model: String,
    /// Failover configuration.
    #[serde(default)]
    pub failover: Option<FailoverConfig>,
    /// Provider preferences: model_id -> preferred_provider.
    #[serde(default)]
    pub provider_preferences: HashMap<String, String>,
}

/// The LLM router that manages multiple providers.
pub struct LlmRouter {
    /// Provider name -> provider instance.
    providers: HashMap<String, Arc<dyn LlmProvider>>,

    /// Model name -> provider name mapping.
    model_to_provider: HashMap<String, String>,

    /// Model aliases.
    aliases: ModelAliases,

    /// Default model.
    default_model: String,

    /// Failover configuration.
    failover_config: Option<FailoverConfig>,

    /// Failover manager (if enabled).
    failover_manager: Option<Arc<FailoverManager>>,

    /// Health monitor for providers.
    health_monitor: Arc<ProviderHealthMonitor>,

    /// OAuth profile manager (if configured).
    oauth_manager: Option<Arc<OAuthProfileManager>>,

    /// Usage tracking per provider.
    usage: parking_lot::Mutex<HashMap<String, ProviderUsage>>,

    /// Provider preferences: model_id -> preferred_provider.
    provider_preferences: HashMap<String, String>,
}

impl LlmRouter {
    /// Create a new router from configuration.
    pub fn new(config: RouterConfig) -> Result<Self, LlmError> {
        Self::new_with_options(config, None, None)
    }

    /// Create a new router with optional health monitor and OAuth manager.
    pub fn new_with_options(
        config: RouterConfig,
        health_monitor: Option<Arc<ProviderHealthMonitor>>,
        oauth_manager: Option<Arc<OAuthProfileManager>>,
    ) -> Result<Self, LlmError> {
        let mut providers: HashMap<String, Arc<dyn LlmProvider>> = HashMap::new();
        let mut model_to_provider: HashMap<String, String> = HashMap::new();

        // Initialize configured providers
        for (name, provider_config) in &config.providers {
            let provider: Arc<dyn LlmProvider> = match name.as_str() {
                "anthropic" => {
                    if let Some(api_key) = &provider_config.api_key {
                        let mut provider =
                            crate::llm::anthropic::AnthropicProvider::new(api_key.clone())?;
                        if let Some(base_url) = &provider_config.base_url {
                            provider = provider.with_base_url(base_url.clone())?;
                        }
                        Arc::new(provider)
                    } else {
                        tracing::warn!("Anthropic provider configured without API key");
                        continue;
                    }
                }
                "openai" => {
                    if let Some(api_key) = &provider_config.api_key {
                        let mut provider =
                            crate::llm::openai::OpenAiProvider::new(api_key.clone())?;
                        if let Some(base_url) = &provider_config.base_url {
                            provider = provider.with_base_url(base_url.clone())?;
                        }
                        Arc::new(provider)
                    } else {
                        tracing::warn!("OpenAI provider configured without API key");
                        continue;
                    }
                }
                "gemini" => {
                    if let Some(api_key) = &provider_config.api_key {
                        let mut provider =
                            crate::llm::gemini::GeminiProvider::new(api_key.clone())?;
                        if let Some(base_url) = &provider_config.base_url {
                            provider = provider.with_base_url(base_url.clone())?;
                        }
                        Arc::new(provider)
                    } else {
                        tracing::warn!("Gemini provider configured without API key");
                        continue;
                    }
                }
                "ollama" => {
                    let mut provider = crate::llm::ollama::OllamaProvider::new();
                    if let Some(base_url) = &provider_config.base_url {
                        provider = provider.with_base_url(base_url.clone())?;
                    }
                    Arc::new(provider)
                }
                #[cfg(feature = "bedrock")]
                "bedrock" => {
                    // Bedrock uses AWS credentials from environment
                    let runtime = tokio::runtime::Handle::try_current()
                        .map_err(|e| LlmError::Config(format!("No runtime: {e}")))?;
                    let provider = runtime.block_on(crate::llm::bedrock::BedrockProvider::new())?;
                    Arc::new(provider)
                }
                _ => {
                    tracing::warn!("Unknown provider: {}", name);
                    continue;
                }
            };

            // Map models to this provider
            for model in provider.available_models() {
                model_to_provider.insert(model.to_string(), name.clone());
            }

            providers.insert(name.clone(), provider);
        }

        if providers.is_empty() {
            return Err(LlmError::Config("No LLM providers configured".to_string()));
        }

        // Create or use provided health monitor
        let health_monitor = health_monitor.unwrap_or_else(|| Arc::new(ProviderHealthMonitor::new()));

        // Create failover manager if enabled
        let failover_manager = config.failover.enabled.then(|| {
            let primary_provider = config.failover.provider_order.first()
                .cloned()
                .unwrap_or_else(|| "anthropic".to_string());
            let fallback_chain: Vec<String> = config.failover.provider_order.iter().skip(1).cloned().collect();
            let provider_order = std::iter::once(primary_provider.clone())
                .chain(fallback_chain.clone())
                .collect();
            let fb_config = crate::llm::failover::FailoverConfig {
                enabled: config.failover.enabled,
                primary_provider,
                fallback_chain,
                failure_threshold: 3,
                timeout_seconds: 30,
                retry_attempts: config.failover.max_attempts as u32,
                circuit_breaker_duration_seconds: 300,
                provider_order,
                max_attempts: config.failover.max_attempts,
            };
            FailoverManagerBuilder::new()
                .with_config(fb_config)
                .with_health_monitor(health_monitor.clone())
                .build()
        });

        Ok(Self {
            providers,
            model_to_provider,
            aliases: config.aliases,
            default_model: config.default_model,
            failover_config: Some(config.failover),
            failover_manager,
            health_monitor,
            oauth_manager,
            usage: parking_lot::Mutex::new(HashMap::new()),
            provider_preferences: HashMap::new(),
        })
    }

    /// Create a simple router with a single provider.
    pub fn with_provider(provider: Arc<dyn LlmProvider>) -> Self {
        let name = provider.name().to_string();
        let mut providers = HashMap::new();
        let mut model_to_provider = HashMap::new();

        for model in provider.available_models() {
            model_to_provider.insert(model.to_string(), name.clone());
        }

        providers.insert(name.clone(), provider);

        let health_monitor = Arc::new(ProviderHealthMonitor::new());

        Self {
            providers,
            model_to_provider,
            aliases: ModelAliases::new(),
            default_model: "default".to_string(),
            failover_config: None,
            failover_manager: None,
            health_monitor,
            oauth_manager: None,
            usage: parking_lot::Mutex::new(HashMap::new()),
            provider_preferences: HashMap::new(),
        }
    }

    /// Resolve a model name (handles aliases).
    pub fn resolve_model(&self, model: &str) -> String {
        // Check aliases first
        if let Some(resolved) = self.aliases.get(model) {
            return resolved.clone();
        }

        // Return as-is if not an alias
        model.to_string()
    }

    /// Find the provider for a given model.
    pub fn find_provider(&self, model: &str) -> Option<Arc<dyn LlmProvider>> {
        let resolved = self.resolve_model(model);

        // Check if model is directly mapped to a provider
        if let Some(provider_name) = self.model_to_provider.get(&resolved) {
            return self.providers.get(provider_name).cloned();
        }

        // Try to find a provider that supports this model
        for provider in self.providers.values() {
            if provider.supports_model(&resolved) {
                return Some(Arc::clone(provider));
            }
        }

        None
    }

    /// Get the default model.
    pub fn default_model(&self) -> &str {
        &self.default_model
    }

    /// Get usage statistics for all providers.
    pub fn usage_stats(&self) -> HashMap<String, ProviderUsage> {
        self.usage.lock().clone()
    }

    /// Update usage statistics for a provider.
    fn record_usage(&self, provider_name: &str, usage: &TokenUsage) {
        let mut stats = self.usage.lock();
        let entry = stats.entry(provider_name.to_string()).or_default();
        entry.requests += 1;
        entry.input_tokens += usage.input_tokens;
        entry.output_tokens += usage.output_tokens;
    }

    /// Record an error for a provider.
    fn record_error(&self, provider_name: &str) {
        let mut stats = self.usage.lock();
        let entry = stats.entry(provider_name.to_string()).or_default();
        entry.errors += 1;
        // Also record in health monitor
        self.health_monitor.record_failure(provider_name, "request failed");
    }

    /// Get the health monitor.
    pub fn health_monitor(&self) -> &Arc<ProviderHealthMonitor> {
        &self.health_monitor
    }

    /// Get the failover manager.
    pub fn failover_manager(&self) -> Option<&Arc<FailoverManager>> {
        self.failover_manager.as_ref()
    }

    /// Get the OAuth manager.
    pub fn oauth_manager(&self) -> Option<&Arc<OAuthProfileManager>> {
        self.oauth_manager.as_ref()
    }

    /// Get a healthy provider for a specific model.
    pub fn get_healthy_provider_for_model(&self, model: &str) -> Option<Arc<dyn LlmProvider>> {
        let resolved = self.resolve_model(model);

        // Check provider preferences first
        if let Some(preferred) = self.provider_preferences.get(&resolved) {
            if let Some(provider) = self.providers.get(preferred) {
                if self.health_monitor.is_healthy(preferred) {
                    return Some(Arc::clone(provider));
                }
            }
        }

        // Check if model is directly mapped to a provider
        if let Some(provider_name) = self.model_to_provider.get(&resolved) {
            if self.health_monitor.is_healthy(provider_name) {
                return self.providers.get(provider_name).cloned();
            }
        }

        // Try to find any healthy provider that supports this model
        for (name, provider) in &self.providers {
            if provider.supports_model(&resolved) && self.health_monitor.is_healthy(name) {
                return Some(Arc::clone(provider));
            }
        }

        // Last resort: return any provider that supports the model
        self.find_provider(&resolved)
    }

    /// List available models from all healthy providers with health status.
    pub async fn list_available_models(&self) -> Vec<ModelInfo> {
        let mut models = Vec::new();

        for (provider_name, provider) in &self.providers {
            let health = self.health_monitor.get_health(provider_name);
            let health_status = health.map(|h| h.status.to_string());

            for model in provider.available_models() {
                models.push(ModelInfo {
                    id: format!("{}:{}", provider_name, model),
                    provider: provider_name.clone(),
                    name: model.to_string(),
                    context_length: None, // Could be populated from provider metadata
                    health: health_status.clone(),
                });
            }
        }

        // Sort by provider, then model name
        models.sort_by(|a, b| {
            a.provider.cmp(&b.provider).then_with(|| a.id.cmp(&b.id))
        });

        models
    }

    /// Run health checks on all providers.
    pub async fn run_health_checks(&self) -> HashMap<String, HealthCheckStatus> {
        let mut results = HashMap::new();

        for (name, provider) in &self.providers {
            match provider.health_check().await {
                Ok(status) => {
                    // Update health monitor based on check result
                    match status {
                        HealthCheckStatus::Healthy => {
                            self.health_monitor.record_success(name, 0);
                        }
                        HealthCheckStatus::Degraded => {
                            // Mark as degraded if not already unhealthy
                            if self.health_monitor.is_healthy(name) {
                                self.health_monitor.record_failure(name, "health check degraded");
                            }
                        }
                        HealthCheckStatus::Unhealthy => {
                            self.health_monitor.record_failure(name, "health check failed");
                        }
                    }
                    results.insert(name.clone(), status);
                }
                Err(e) => {
                    self.health_monitor.record_failure(name, &e.to_string());
                    results.insert(name.clone(), HealthCheckStatus::Unhealthy);
                }
            }
        }

        results
    }

    /// Force switch to a specific provider (for admin operations).
    pub fn force_provider(&self, provider: &str) {
        if let Some(failover) = &self.failover_manager {
            failover.force_provider(provider);
            tracing::info!(provider = %provider, "Provider manually switched");
        }
    }

    /// Get current failover status.
    pub fn failover_status(&self) -> Option<crate::llm::failover::FailoverStatus> {
        self.failover_manager.as_ref().map(|fm| fm.status())
    }

    /// Get all available models across all providers.
    pub fn available_models(&self) -> Vec<String> {
        let mut models: Vec<String> = self.model_to_provider.keys().cloned().collect();
        models.sort();
        models.dedup();
        models
    }

    /// Get all configured providers.
    pub fn providers(&self) -> &HashMap<String, Arc<dyn LlmProvider>> {
        &self.providers
    }
}

#[async_trait]
impl LlmProvider for LlmRouter {
    fn name(&self) -> &'static str {
        "router"
    }

    fn available_models(&self) -> Vec<&'static str> {
        vec![]
    }

    async fn complete(
        &self,
        mut request: CompletionRequest,
    ) -> Result<mpsc::Receiver<StreamEvent>, LlmError> {
        // Resolve model alias
        request.model = self.resolve_model(&request.model);

        // If we have a failover manager, use it for intelligent failover
        if let Some(failover) = &self.failover_manager {
            // Get current provider to start with
            let initial_provider = failover.current_provider();

            // Find and clone the provider for this request
            let provider = self.providers.get(&initial_provider).cloned()
                .ok_or_else(|| LlmError::Provider(format!("Provider {} not found", initial_provider)))?;

            return provider.complete(request).await;
        }

        // Legacy failover logic if no failover manager
        let provider = self
            .find_provider(&request.model)
            .ok_or_else(|| LlmError::ModelNotFound(request.model.clone()))?;

        let _provider_name = provider.name().to_string();

        // Attempt completion with optional failover
        let mut last_error = None;
        let mut attempts = 0;

        // Build list of providers to try
        let mut providers_to_try: Vec<Arc<dyn LlmProvider>> = vec![provider];

        if let Some(failover_config) = &self.failover_config {
            if failover_config.enabled {
                for name in &failover_config.provider_order {
                    if let Some(p) = self.providers.get(name) {
                        if !providers_to_try.iter().any(|ep| ep.name() == p.name()) {
                            providers_to_try.push(Arc::clone(p));
                        }
                    }
                }

                // Add remaining providers not in the order list
                for p in self.providers.values() {
                    if !providers_to_try.iter().any(|ep| ep.name() == p.name()) {
                        providers_to_try.push(Arc::clone(p));
                    }
                }
            }

            for provider in providers_to_try {
                if attempts >= failover_config.max_attempts {
                    break;
                }
                attempts += 1;

                let provider_name = provider.name().to_string();
                tracing::debug!("Trying provider: {}", provider_name);

                match provider.complete(request.clone()).await {
                    Ok(rx) => {
                        return Ok(rx);
                    }
                    Err(e) => {
                        tracing::warn!("Provider {} failed: {}", provider_name, e);
                        self.record_error(&provider_name);
                        last_error = Some(e);
                    }
                }
            }
        } else {
            // No failover config, just try the primary provider
            return providers_to_try[0].complete(request).await;
        }

        Err(last_error.unwrap_or_else(|| LlmError::Provider("All providers failed".to_string())))
    }

    async fn health_check(&self) -> Result<HealthCheckStatus, LlmError> {
        // Router is healthy if at least one provider is healthy
        let mut any_healthy = false;
        let mut all_unhealthy = true;

        for (name, provider) in &self.providers {
            match provider.health_check().await {
                Ok(HealthCheckStatus::Healthy) => {
                    any_healthy = true;
                    all_unhealthy = false;
                    self.health_monitor.record_success(name, 0);
                }
                Ok(HealthCheckStatus::Degraded) => {
                    any_healthy = true;
                    all_unhealthy = false;
                    // Record as partial failure
                    if self.health_monitor.is_healthy(name) {
                        self.health_monitor.record_failure(name, "degraded");
                    }
                }
                Ok(HealthCheckStatus::Unhealthy) | Err(_) => {
                    self.health_monitor.record_failure(name, "unhealthy");
                }
            }
        }

        if any_healthy {
            Ok(HealthCheckStatus::Healthy)
        } else if all_unhealthy {
            Ok(HealthCheckStatus::Unhealthy)
        } else {
            Ok(HealthCheckStatus::Degraded)
        }
    }
}

/// Builder for creating an LlmRouter.
#[derive(Default)]
pub struct RouterBuilder {
    providers: HashMap<String, Arc<dyn LlmProvider>>,
    aliases: ModelAliases,
    default_model: Option<String>,
    failover: Option<FailoverConfig>,
    health_monitor: Option<Arc<ProviderHealthMonitor>>,
    oauth_manager: Option<Arc<OAuthProfileManager>>,
    provider_preferences: HashMap<String, String>,
}

impl RouterBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_provider(
        mut self,
        name: impl Into<String>,
        provider: Arc<dyn LlmProvider>,
    ) -> Self {
        self.providers.insert(name.into(), provider);
        self
    }

    pub fn with_alias(mut self, alias: impl Into<String>, model: impl Into<String>) -> Self {
        self.aliases.insert(alias.into(), model.into());
        self
    }

    pub fn with_default_model(mut self, model: impl Into<String>) -> Self {
        self.default_model = Some(model.into());
        self
    }

    pub fn with_failover(mut self, config: FailoverConfig) -> Self {
        self.failover = Some(config);
        self
    }

    pub fn with_health_monitor(mut self, monitor: Arc<ProviderHealthMonitor>) -> Self {
        self.health_monitor = Some(monitor);
        self
    }

    pub fn with_oauth_manager(mut self, manager: Arc<OAuthProfileManager>) -> Self {
        self.oauth_manager = Some(manager);
        self
    }

    pub fn with_provider_preference(
        mut self,
        model: impl Into<String>,
        provider: impl Into<String>,
    ) -> Self {
        self.provider_preferences.insert(model.into(), provider.into());
        self
    }

    pub fn build(self) -> Result<LlmRouter, LlmError> {
        if self.providers.is_empty() {
            return Err(LlmError::Config(
                "At least one provider is required".to_string(),
            ));
        }

        let mut model_to_provider: HashMap<String, String> = HashMap::new();

        for (name, provider) in &self.providers {
            for model in provider.available_models() {
                model_to_provider.insert(model.to_string(), name.clone());
            }
        }

        let health_monitor = self.health_monitor.unwrap_or_else(|| {
            Arc::new(ProviderHealthMonitor::new())
        });

        // Create failover manager if config provided
        let failover_manager = self.failover.map(|config| {
            FailoverManagerBuilder::new()
                .with_config(config.clone())
                .with_health_monitor(health_monitor.clone())
                .build()
        });

        Ok(LlmRouter {
            providers: self.providers,
            model_to_provider,
            aliases: self.aliases,
            default_model: self.default_model.unwrap_or_else(|| "default".to_string()),
            failover_config: None,
            failover_manager,
            health_monitor,
            oauth_manager: self.oauth_manager,
            usage: parking_lot::Mutex::new(HashMap::new()),
            provider_preferences: self.provider_preferences,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_model_with_alias() {
        let router = RouterBuilder::new()
            .with_alias("fast", "gpt-4o-mini")
            .with_alias("smart", "claude-3-opus-20240229")
            .build()
            .unwrap();

        assert_eq!(router.resolve_model("fast"), "gpt-4o-mini");
        assert_eq!(router.resolve_model("smart"), "claude-3-opus-20240229");
        assert_eq!(router.resolve_model("unknown-model"), "unknown-model");
    }

    #[test]
    fn test_builder_requires_provider() {
        let result = RouterBuilder::new().build();
        assert!(result.is_err());
    }
}
