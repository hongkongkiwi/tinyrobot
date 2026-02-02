//! Heartbeat WebSocket handlers.
//!
//! This module implements the heartbeat scheduler methods:
//! - heartbeat.status: Get heartbeat status
//! - heartbeat.configure: Update heartbeat configuration
//! - heartbeat.wake: Manually trigger a heartbeat wake

use serde_json::{json, Value};

use super::super::*;

/// Get the heartbeat status.
pub(super) fn handle_heartbeat_status(state: &WsServerState) -> Result<Value, ErrorShape> {
    let Some(runner) = state.heartbeat_runner() else {
        return Ok(json!({
            "enabled": false,
            "configured": false
        }));
    };

    let status = runner.status();
    Ok(json!({
        "enabled": status.enabled,
        "configured": true,
        "intervalSecs": status.interval_secs,
        "prompt": status.prompt,
        "target": status.target,
        "inActiveHours": status.in_active_hours,
        "lastHeartbeatAt": status.last_heartbeat_at,
        "nextHeartbeatAt": status.next_heartbeat_at
    }))
}

/// Update heartbeat configuration.
pub(super) fn handle_heartbeat_configure(
    state: &WsServerState,
    params: Option<&Value>,
) -> Result<Value, ErrorShape> {
    let Some(runner) = state.heartbeat_runner() else {
        return Err(error_shape(
            ERROR_UNAVAILABLE,
            "heartbeat system not initialized",
            None,
        ));
    };

    let params =
        params.ok_or_else(|| error_shape(ERROR_INVALID_REQUEST, "params required", None))?;

    // Build configuration patch
    let patch = heartbeat::HeartbeatConfigPatch {
        enabled: params.get("enabled").and_then(|v| v.as_bool()),
        every: params
            .get("every")
            .and_then(|v| v.as_u64())
            .map(Duration::from_secs),
        prompt: params
            .get("prompt")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        target: params.get("target").and_then(parse_delivery_target),
        ack_max_chars: params
            .get("ackMaxChars")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize),
        active_hours: params
            .get("activeHours")
            .map(parse_active_hours)
            .transpose()?,
        model: params.get("model").map(parse_model),
    };

    // Apply the patch
    runner.update_config(patch);

    // Get updated status
    let status = runner.status();

    Ok(json!({
        "ok": true,
        "enabled": status.enabled,
        "intervalSecs": status.interval_secs,
        "inActiveHours": status.in_active_hours
    }))
}

/// Manually trigger a heartbeat wake.
pub(super) async fn handle_heartbeat_wake(
    state: Arc<WsServerState>,
    params: Option<&Value>,
) -> Result<Value, ErrorShape> {
    // Check if heartbeat runner is available first
    let runner = state.heartbeat_runner().cloned();
    let Some(runner) = runner else {
        return Err(error_shape(
            ERROR_UNAVAILABLE,
            "heartbeat system not initialized",
            None,
        ));
    };

    // Check if force flag is set (bypass active hours check)
    let force = params
        .and_then(|p| p.get("force"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if !force {
        // Check if heartbeat is enabled
        if !runner.is_enabled() {
            return Ok(json!({
                "ok": true,
                "woke": false,
                "reason": "heartbeat disabled (use force: true to override)"
            }));
        }

        // Check if in active hours
        if !runner.is_in_active_hours() {
            return Ok(json!({
                "ok": true,
                "woke": false,
                "reason": "outside active hours (use force: true to override)"
            }));
        }
    }

    // Trigger the wake
    match runner.wake(state).await {
        Ok(result) => {
            if result.woke {
                Ok(json!({
                    "ok": true,
                    "woke": true,
                    "runId": result.run_id
                }))
            } else {
                Ok(json!({
                    "ok": true,
                    "woke": false,
                    "reason": result.reason
                }))
            }
        }
        Err(e) => Err(error_shape(ERROR_UNAVAILABLE, &e.to_string(), None)),
    }
}

/// Parse delivery target from JSON value.
fn parse_delivery_target(value: &Value) -> Option<heartbeat::DeliveryTarget> {
    let kind = value.get("kind").and_then(|v| v.as_str())?;
    match kind {
        "last" => Some(heartbeat::DeliveryTarget::Last),
        "dm" => Some(heartbeat::DeliveryTarget::Dm),
        "channel" => {
            let id = value.get("id").and_then(|v| v.as_str())?;
            Some(heartbeat::DeliveryTarget::Channel { id: id.to_string() })
        }
        _ => None,
    }
}

/// Parse active hours from JSON value.
fn parse_active_hours(
    value: &Value,
) -> Result<Option<(heartbeat::TimeOfDay, heartbeat::TimeOfDay)>, ErrorShape> {
    // Check if explicitly null
    if value.is_null() {
        return Ok(None);
    }

    let arr = value
        .as_array()
        .ok_or_else(|| error_shape(ERROR_INVALID_REQUEST, "activeHours must be an array", None))?;

    if arr.len() != 2 {
        return Err(error_shape(
            ERROR_INVALID_REQUEST,
            "activeHours must have exactly 2 elements",
            None,
        ));
    }

    let start = parse_time_of_day(&arr[0])?;
    let end = parse_time_of_day(&arr[1])?;

    Ok(Some((start, end)))
}

/// Parse time of day from JSON value.
fn parse_time_of_day(value: &Value) -> Result<heartbeat::TimeOfDay, ErrorShape> {
    // Support both string format "HH:MM" and object format {"hour": 9, "minute": 0}
    if let Some(s) = value.as_str() {
        let parts: Vec<&str> = s.split(':').collect();
        if parts.len() < 2 {
            return Err(error_shape(
                ERROR_INVALID_REQUEST,
                "time must be in HH:MM or HH:MM:SS format",
                None,
            ));
        }
        let hour: u8 = parts[0]
            .parse()
            .map_err(|_| error_shape(ERROR_INVALID_REQUEST, "invalid hour in time", None))?;
        let minute: u8 = parts[1]
            .parse()
            .map_err(|_| error_shape(ERROR_INVALID_REQUEST, "invalid minute in time", None))?;
        let second = if parts.len() > 2 {
            parts[2]
                .parse()
                .map_err(|_| error_shape(ERROR_INVALID_REQUEST, "invalid second in time", None))?
        } else {
            0
        };

        return heartbeat::TimeOfDay::new(hour, minute, second)
            .ok_or_else(|| error_shape(ERROR_INVALID_REQUEST, "invalid time values", None));
    }

    if let Some(obj) = value.as_object() {
        let hour = obj
            .get("hour")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| error_shape(ERROR_INVALID_REQUEST, "time.hour is required", None))?
            as u8;
        let minute = obj.get("minute").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
        let second = obj.get("second").and_then(|v| v.as_u64()).unwrap_or(0) as u8;

        return heartbeat::TimeOfDay::new(hour, minute, second)
            .ok_or_else(|| error_shape(ERROR_INVALID_REQUEST, "invalid time values", None));
    }

    Err(error_shape(
        ERROR_INVALID_REQUEST,
        "time must be a string (HH:MM) or object",
        None,
    ))
}

/// Parse model from JSON value (handles null and string).
fn parse_model(value: &Value) -> Option<String> {
    if value.is_null() {
        return None;
    }
    value.as_str().map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_delivery_target() {
        let last = json!({ "kind": "last" });
        assert!(matches!(
            parse_delivery_target(&last),
            Some(heartbeat::DeliveryTarget::Last)
        ));

        let dm = json!({ "kind": "dm" });
        assert!(matches!(
            parse_delivery_target(&dm),
            Some(heartbeat::DeliveryTarget::Dm)
        ));

        let channel = json!({ "kind": "channel", "id": "#general" });
        assert!(matches!(
            parse_delivery_target(&channel),
            Some(heartbeat::DeliveryTarget::Channel { id }) if id == "#general"
        ));
    }

    #[test]
    fn test_parse_time_of_day_string() {
        let time = parse_time_of_day(&json!("09:30")).unwrap();
        assert_eq!(time.hour, 9);
        assert_eq!(time.minute, 30);
        assert_eq!(time.second, 0);

        let time = parse_time_of_day(&json!("18:45:30")).unwrap();
        assert_eq!(time.hour, 18);
        assert_eq!(time.minute, 45);
        assert_eq!(time.second, 30);
    }

    #[test]
    fn test_parse_time_of_day_object() {
        let time = parse_time_of_day(&json!({ "hour": 9, "minute": 30 })).unwrap();
        assert_eq!(time.hour, 9);
        assert_eq!(time.minute, 30);

        let time = parse_time_of_day(&json!({ "hour": 18, "minute": 45, "second": 30 })).unwrap();
        assert_eq!(time.hour, 18);
        assert_eq!(time.minute, 45);
        assert_eq!(time.second, 30);
    }

    #[test]
    fn test_parse_active_hours() {
        let hours = parse_active_hours(&json!(["09:00", "18:00"])).unwrap();
        assert!(hours.is_some());
        let (start, end) = hours.unwrap();
        assert_eq!(start.hour, 9);
        assert_eq!(end.hour, 18);

        // Test null
        let hours = parse_active_hours(&Value::Null).unwrap();
        assert!(hours.is_none());
    }

    #[test]
    fn test_parse_model() {
        assert_eq!(
            parse_model(&json!("claude-opus")),
            Some("claude-opus".to_string())
        );
        assert_eq!(parse_model(&Value::Null), None);
        assert_eq!(parse_model(&json!(null)), None);
    }
}
