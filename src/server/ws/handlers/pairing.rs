//! DM Pairing WebSocket Handlers
//!
//! WebSocket handlers for DM pairing operations:
//! - pairing.list: List pending pairing requests
//! - pairing.approve: Approve a pairing request
//! - pairing.reject: Reject a pairing request
//! - pairing.status: Get pairing status for a sender
//! - pairing.revoke: Revoke approval for a sender

use crate::pairing::{PairingMiddleware, PairingRegistry, PairingRequest, PairingStatus};
use crate::server::ws::handlers::{error_shape, ErrorShape, ERROR_INVALID_REQUEST, ERROR_NOT_FOUND};
use crate::server::ws::{ConnectionContext, WsServerState};
use serde_json::{json, Value};
use std::sync::Arc;

/// Handle pairing.list - List pending and approved pairing requests
pub fn handle_pairing_list(state: &WsServerState) -> Value {
    let registry = state.pairing_registry();
    let pending = registry.list_pending();
    let approved = registry.list_approved(None);

    let pending_json: Vec<Value> = pending
        .into_iter()
        .map(|r| pairing_request_to_json(&r))
        .collect();

    let approved_json: Vec<Value> = approved
        .into_iter()
        .map(|(channel, sender_id)| {
            json!({
                "channel": channel,
                "senderId": sender_id,
            })
        })
        .collect();

    json!({
        "pending": pending_json,
        "approved": approved_json,
        "stats": {
            "pendingCount": pending_json.len(),
            "approvedCount": approved_json.len(),
        }
    })
}

/// Handle pairing.approve - Approve a pairing request
pub fn handle_pairing_approve(
    state: &WsServerState,
    params: Option<&Value>,
    conn: &ConnectionContext,
) -> Result<Value, ErrorShape> {
    let params = params.ok_or_else(|| {
        error_shape(
            ERROR_INVALID_REQUEST,
            "Missing parameters",
            Some(json!({"required": ["channel", "code"]}))
        )
    })?;

    let channel = params
        .get("channel")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            error_shape(
                ERROR_INVALID_REQUEST,
                "Missing channel parameter",
                None,
            )
        })?;

    let code = params
        .get("code")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            error_shape(
                ERROR_INVALID_REQUEST,
                "Missing code parameter",
                None,
            )
        })?;

    let approved_by = conn
        .client
        .display_name
        .as_deref()
        .or(Some(&conn.role))
        .unwrap_or("unknown");

    match state.pairing_registry().approve_by_code(channel, code, approved_by) {
        Ok(request) => {
            // Broadcast pairing approved event
            state.broadcast_pairing_event("pairing.approved", pairing_request_to_json(&request));

            Ok(json!({
                "success": true,
                "request": pairing_request_to_json(&request),
            }))
        }
        Err(e) => Err(error_shape(
            ERROR_NOT_FOUND,
            &format!("Failed to approve pairing request: {}", e),
            Some(json!({"channel": channel, "code": code})),
        )),
    }
}

/// Handle pairing.reject - Reject a pairing request
pub fn handle_pairing_reject(
    state: &WsServerState,
    params: Option<&Value>,
) -> Result<Value, ErrorShape> {
    let params = params.ok_or_else(|| {
        error_shape(
            ERROR_INVALID_REQUEST,
            "Missing parameters",
            Some(json!({"required": ["channel", "code"]}))
        )
    })?;

    let channel = params
        .get("channel")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            error_shape(
                ERROR_INVALID_REQUEST,
                "Missing channel parameter",
                None,
            )
        })?;

    let code = params
        .get("code")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            error_shape(
                ERROR_INVALID_REQUEST,
                "Missing code parameter",
                None,
            )
        })?;

    match state.pairing_registry().reject_by_code(channel, code) {
        Ok(request) => {
            Ok(json!({
                "success": true,
                "request": pairing_request_to_json(&request),
            }))
        }
        Err(e) => Err(error_shape(
            ERROR_NOT_FOUND,
            &format!("Failed to reject pairing request: {}", e),
            Some(json!({"channel": channel, "code": code})),
        )),
    }
}

/// Handle pairing.status - Get pairing status for a sender
pub fn handle_pairing_status(
    state: &WsServerState,
    params: Option<&Value>,
) -> Result<Value, ErrorShape> {
    let params = params.ok_or_else(|| {
        error_shape(
            ERROR_INVALID_REQUEST,
            "Missing parameters",
            Some(json!({"required": ["channel", "senderId"]}))
        )
    })?;

    let channel = params
        .get("channel")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            error_shape(
                ERROR_INVALID_REQUEST,
                "Missing channel parameter",
                None,
            )
        })?;

    let sender_id = params
        .get("senderId")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            error_shape(
                ERROR_INVALID_REQUEST,
                "Missing senderId parameter",
                None,
            )
        })?;

    let registry = state.pairing_registry();

    // Check if approved
    let is_approved = registry.is_approved(channel, sender_id);

    // Get any existing request
    let request = registry.get_request_by_sender(channel, sender_id);

    Ok(json!({
        "channel": channel,
        "senderId": sender_id,
        "isApproved": is_approved,
        "request": request.as_ref().map(pairing_request_to_json),
        "status": request.as_ref().map(|r| r.status.to_string()).unwrap_or_else(|| "none".to_string()),
    }))
}

/// Handle pairing.revoke - Revoke approval for a sender
pub fn handle_pairing_revoke(
    state: &WsServerState,
    params: Option<&Value>,
) -> Result<Value, ErrorShape> {
    let params = params.ok_or_else(|| {
        error_shape(
            ERROR_INVALID_REQUEST,
            "Missing parameters",
            Some(json!({"required": ["channel", "senderId"]}))
        )
    })?;

    let channel = params
        .get("channel")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            error_shape(
                ERROR_INVALID_REQUEST,
                "Missing channel parameter",
                None,
            )
        })?;

    let sender_id = params
        .get("senderId")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            error_shape(
                ERROR_INVALID_REQUEST,
                "Missing senderId parameter",
                None,
            )
        })?;

    let revoked = state.pairing_registry().revoke_approval(channel, sender_id);

    if revoked {
        Ok(json!({
            "success": true,
            "message": format!("Revoked pairing approval for {} on {}", sender_id, channel),
        }))
    } else {
        Err(error_shape(
            ERROR_NOT_FOUND,
            "Sender was not approved",
            Some(json!({"channel": channel, "senderId": sender_id})),
        ))
    }
}

/// Handle pairing.stats - Get pairing statistics
pub fn handle_pairing_stats(state: &WsServerState) -> Value {
    let stats = state.pairing_registry().stats();

    json!({
        "pendingRequests": stats.pending_requests,
        "totalRequests": stats.total_requests,
        "approvedSenders": stats.approved_senders,
    })
}

/// Convert a PairingRequest to JSON
fn pairing_request_to_json(request: &PairingRequest) -> Value {
    json!({
        "id": request.id,
        "channel": request.channel,
        "senderId": request.sender_id,
        "senderName": request.sender_name,
        "code": request.code,
        "status": request.status.to_string(),
        "createdAt": request.created_at,
        "expiresAt": request.expires_at,
        "approvedAt": request.approved_at,
        "approvedBy": request.approved_by,
    })
}

// Trait extension for WsServerState to add pairing-related methods
pub trait PairingStateExt {
    fn pairing_registry(&self) -> &Arc<PairingRegistry>;
    fn pairing_middleware(&self) -> &Arc<PairingMiddleware>;
    fn broadcast_pairing_event(&self, event: &str, data: &Value);
}

#[cfg(test)]
mod tests {
    use super::*;

    // Note: Tests would require setting up a full WsServerState
    // which is complex. The core pairing logic is tested in the
    // pairing::registry module.

    #[test]
    fn test_pairing_request_to_json() {
        let request = PairingRequest {
            id: "telegram-abc123".to_string(),
            channel: "telegram".to_string(),
            sender_id: "123456".to_string(),
            sender_name: Some("Test User".to_string()),
            code: "ABC123".to_string(),
            status: PairingStatus::Pending,
            created_at: 1234567890,
            expires_at: 1234571490,
            approved_at: None,
            approved_by: None,
        };

        let json = pairing_request_to_json(&request);
        assert_eq!(json["id"], "telegram-abc123");
        assert_eq!(json["channel"], "telegram");
        assert_eq!(json["senderId"], "123456");
        assert_eq!(json["code"], "ABC123");
        assert_eq!(json["status"], "pending");
    }
}
