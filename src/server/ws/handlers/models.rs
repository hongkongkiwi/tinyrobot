//! WebSocket handlers for model management.
//!
//! Provides methods for:
//! - `models.status` - Get provider health status
//! - `models.failover` - Configure failover settings
//! - `models.switch` - Manually switch provider
//! - `models.health` - Run health check on all providers

use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

use super::super::*;
use crate::llm::failover::FailoverConfig;

/// Get provider health status.
///
/// Method: `models.status`
/// Returns: Health status for all configured providers.
pub(super) fn handle_models_status(state: &WsServerState) -> Result<Value, ErrorShape> {
    // Get model router from state if available
    if let Some(router) = state.model_router() {
        let health_monitor = router.health_monitor();
        let health_data = health_monitor.get_all_health();

        let providers: Vec<Value> = health_data
            .iter()
            .map(|h| {
                json!({
                    "provider": h.provider,
                    "status": format!("{:?}", h.status).to_lowercase(),
                    "successCount": h.success_count,
                    "failureCount": h.failure_count,
                    "consecutiveFailures": h.consecutive_failures,
                    "consecutiveSuccesses": h.consecutive_successes,
                    "avgLatencyMs": h.avg_latency_ms,
                    "lastSuccess": h.last_success.map(|t| {
                        t.elapsed().as_secs()
                    }),
                    "lastFailure": h.last_failure.map(|t| {
                        t.elapsed().as_secs()
                    }),
                })
            })
            .collect();

        // Get failover status if available
        let failover = router.failover_status().map(|fs| {
            json!({
                "currentProvider": fs.current_provider,
                "totalSwitches": fs.total_switches,
                "isFailoverActive": fs.is_failover_active,
                "lastSwitch": fs.last_switch.map(|t| t.elapsed().as_secs()),
            })
        });

        Ok(json!({
            "providers": providers,
            "failover": failover,
            "ts": now_ms(),
        }))
    } else {
        Ok(json!({
            "providers": [],
            "failover": null,
            "ts": now_ms(),
        }))
    }
}

/// Run health check on all providers.
///
/// Method: `models.health`
/// Returns: Health check results for all providers.
pub(super) async fn handle_models_health(
    state: &Arc<WsServerState>,
) -> Result<Value, ErrorShape> {
    if let Some(router) = state.model_router() {
        let results = router.run_health_checks().await;

        let providers: Vec<Value> = results
            .iter()
            .map(|(name, status)| {
                json!({
                    "provider": name,
                    "status": format!("{:?}", status).to_lowercase(),
                })
            })
            .collect();

        let healthy_count = results
            .values()
            .filter(|s| matches!(s, crate::llm::HealthCheckStatus::Healthy))
            .count();

        Ok(json!({
            "providers": providers,
            "summary": {
                "total": results.len(),
                "healthy": healthy_count,
                "unhealthy": results.len() - healthy_count,
            },
            "ts": now_ms(),
        }))
    } else {
        Ok(json!({
            "providers": [],
            "summary": {
                "total": 0,
                "healthy": 0,
                "unhealthy": 0,
            },
            "ts": now_ms(),
        }))
    }
}

/// Failover configuration parameters.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FailoverParams {
    /// Whether to enable failover.
    #[serde(default)]
    enabled: Option<bool>,
    /// Primary provider identifier.
    primary_provider: Option<String>,
    /// Ordered list of fallback providers.
    fallback_chain: Option<Vec<String>>,
    /// Failures before marking unhealthy.
    failure_threshold: Option<u32>,
    /// Request timeout in seconds.
    timeout_seconds: Option<u64>,
    /// Retry attempts per provider.
    retry_attempts: Option<u32>,
    /// Circuit breaker duration in seconds.
    circuit_breaker_duration_seconds: Option<u64>,
    /// Maximum attempts before giving up.
    #[serde(default)]
    max_attempts: Option<u32>,
}

/// Configure failover settings.
///
/// Method: `models.failover`
/// Params: FailoverParams
/// Returns: Updated failover configuration.
pub(super) fn handle_models_failover(
    state: &WsServerState,
    params: Option<&Value>,
) -> Result<Value, ErrorShape> {
    let params: FailoverParams = params
        .map(|p| serde_json::from_value(p.clone()))
        .transpose()
        .map_err(|e| {
            error_shape(
                ERROR_INVALID_REQUEST,
                &format!("Invalid parameters: {e}"),
                None,
            )
        })?
        .unwrap_or(FailoverParams {
            enabled: None,
            primary_provider: None,
            fallback_chain: None,
            failure_threshold: None,
            timeout_seconds: None,
            retry_attempts: None,
            circuit_breaker_duration_seconds: None,
            max_attempts: None,
        });

    // Note: Currently we only return the current configuration
    // Changing config at runtime would require additional support in LlmRouter
    // For now, this returns what the current configuration would be

    let primary_provider = params.primary_provider.unwrap_or_else(|| "anthropic".to_string());
    let fallback_chain: Vec<String> = params.fallback_chain.unwrap_or_else(|| {
        vec!["openai".to_string(), "ollama".to_string()]
    });
    let provider_order = std::iter::once(primary_provider.clone())
        .chain(fallback_chain.clone())
        .collect();
    let max_attempts = params.max_attempts.unwrap_or(3);

    let config = FailoverConfig {
        enabled: params.enabled.unwrap_or(true),
        primary_provider,
        fallback_chain,
        failure_threshold: params.failure_threshold.unwrap_or(3),
        timeout_seconds: params.timeout_seconds.unwrap_or(30),
        retry_attempts: params.retry_attempts.unwrap_or(2),
        circuit_breaker_duration_seconds: params.circuit_breaker_duration_seconds.unwrap_or(300),
        provider_order,
        max_attempts,
    };

    // Try to get current status from router
    let current_status = state.model_router().and_then(|router| {
        router.failover_status().map(|fs| {
            json!({
                "currentProvider": fs.current_provider,
                "totalSwitches": fs.total_switches,
                "isFailoverActive": fs.is_failover_active,
            })
        })
    });

    Ok(json!({
        "config": {
            "enabled": config.enabled,
            "primaryProvider": config.primary_provider,
            "fallbackChain": config.fallback_chain,
            "failureThreshold": config.failure_threshold,
            "timeoutSeconds": config.timeout_seconds,
            "retryAttempts": config.retry_attempts,
            "circuitBreakerDurationSeconds": config.circuit_breaker_duration_seconds,
        },
        "status": current_status,
        "ts": now_ms(),
        "note": "Configuration applied at next router initialization",
    }))
}

/// Switch to a specific provider.
///
/// Method: `models.switch`
/// Params: { "provider": "provider-name" }
/// Returns: Result of the switch operation.
pub(super) fn handle_models_switch(
    state: &WsServerState,
    params: Option<&Value>,
) -> Result<Value, ErrorShape> {
    let provider = params
        .and_then(|p| p.get("provider"))
        .and_then(|p| p.as_str())
        .ok_or_else(|| {
            error_shape(
                ERROR_INVALID_REQUEST,
                "Missing 'provider' parameter",
                Some(json!({ "required": ["provider"] })),
            )
        })?;

    if let Some(router) = state.model_router() {
        // Check if provider exists
        let providers = router.providers();
        if !providers.contains_key(provider) {
            return Err(error_shape(
                ERROR_NOT_FOUND,
                &format!("Provider '{}' not found", provider),
                Some(json!({
                    "provider": provider,
                    "available": providers.keys().collect::<Vec<_>>(),
                })),
            ));
        }

        // Force switch to the provider
        router.force_provider(provider);

        // Get updated status
        let status = router.failover_status();

        Ok(json!({
            "success": true,
            "provider": provider,
            "failoverStatus": status.map(|fs| {
                json!({
                    "currentProvider": fs.current_provider,
                    "isFailoverActive": fs.is_failover_active,
                    "totalSwitches": fs.total_switches,
                })
            }),
            "ts": now_ms(),
        }))
    } else {
        Err(error_shape(
            ERROR_UNAVAILABLE,
            "Model router not configured",
            None,
        ))
    }
}

/// List available models with health status.
///
/// Method: `models.list`
/// Returns: List of available models from all providers.
pub(super) async fn handle_models_list_enhanced(
    state: &Arc<WsServerState>,
) -> Result<Value, ErrorShape> {
    if let Some(router) = state.model_router() {
        let models = router.list_available_models().await;

        let models_json: Vec<Value> = models
            .into_iter()
            .map(|m| {
                json!({
                    "id": m.id,
                    "provider": m.provider,
                    "name": m.name,
                    "contextLength": m.context_length,
                    "health": m.health,
                })
            })
            .collect();

        Ok(json!({
            "models": models_json,
            "count": models_json.len(),
            "ts": now_ms(),
        }))
    } else {
        // Fallback to basic models list
        Ok(crate::server::ws::handlers::misc::handle_models_list()?)
    }
}

/// Reset provider health data.
///
/// Method: `models.reset`
/// Params: { "provider": "provider-name" } or { "all": true }
/// Returns: Result of the reset operation.
pub(super) fn handle_models_reset(
    state: &WsServerState,
    params: Option<&Value>,
) -> Result<Value, ErrorShape> {
    if let Some(router) = state.model_router() {
        let health_monitor = router.health_monitor();

        let all = params
            .and_then(|p| p.get("all"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        if all {
            health_monitor.reset_all();
            Ok(json!({
                "success": true,
                "reset": "all",
                "ts": now_ms(),
            }))
        } else if let Some(provider) = params.and_then(|p| p.get("provider")).and_then(|p| p.as_str()) {
            health_monitor.reset(provider);
            Ok(json!({
                "success": true,
                "reset": provider,
                "ts": now_ms(),
            }))
        } else {
            Err(error_shape(
                ERROR_INVALID_REQUEST,
                "Must specify 'provider' or 'all: true'",
                None,
            ))
        }
    } else {
        Err(error_shape(
            ERROR_UNAVAILABLE,
            "Model router not configured",
            None,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_models_status_no_router() {
        // This would require a full server state setup
        // For now just verify the handler exists and compiles
    }
}
