//! Ralph Loop WebSocket handlers.
//!
//! Provides WebSocket methods for controlling Ralph Loop sessions:
//! - `ralph.loop.start`: Start a Ralph Loop session
//! - `ralph.loop.status`: Get Ralph Loop session status
//! - `ralph.loop.pause`: Pause a Ralph Loop session
//! - `ralph.loop.resume`: Resume a paused session
//! - `ralph.loop.stop`: Stop a Ralph Loop session
//! - `ralph.loop.approve`: Approve a plan in planning mode
//! - `ralph.loop.review`: Submit a manual review
//! - `ralph.loop.stats`: Get Ralph Loop statistics

use serde_json::{json, Value};
use std::sync::Arc;

use super::super::*;
use crate::agent::ralph::FindingSeverity;
use crate::agent::{
    get_ralph_loop_executor, RalphLoopConfig, RalphLoopEvent, RalphLoopMode, RalphLoopPhase,
    ReviewCriterion, ReviewFinding, ReviewResult,
};

/// Start a Ralph Loop session
pub(super) fn handle_ralph_loop_start(
    params: Option<&Value>,
    _state: &WsServerState,
) -> Result<Value, ErrorShape> {
    let executor = get_ralph_loop_executor();

    // Extract parameters
    let run_id = params
        .and_then(|v| v.get("runId"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| error_shape(ERROR_INVALID_REQUEST, "runId required", None))?
        .to_string();

    // Extract mode
    let mode = params
        .and_then(|v| v.get("mode"))
        .and_then(|v| v.as_str())
        .map(|s| match s {
            "disabled" => RalphLoopMode::Disabled,
            "auto_refine" => RalphLoopMode::AutoRefine,
            "manual" => RalphLoopMode::Manual,
            "planning" => RalphLoopMode::Planning,
            _ => RalphLoopMode::Disabled,
        })
        .unwrap_or(RalphLoopMode::AutoRefine);

    // Extract optional configuration
    let config = if let Some(config_params) = params.and_then(|v| v.get("config")) {
        Some(RalphLoopConfig {
            mode,
            max_iterations: config_params
                .get("maxIterations")
                .and_then(|v| v.as_u64())
                .unwrap_or(5) as u32,
            min_quality_score: config_params
                .get("minQualityScore")
                .and_then(|v| v.as_u64())
                .unwrap_or(80) as u8,
            auto_review: config_params
                .get("autoReview")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
            auto_correct: config_params
                .get("autoCorrect")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
            iteration_timeout_ms: config_params
                .get("iterationTimeoutMs")
                .and_then(|v| v.as_u64())
                .unwrap_or(180000),
            pause_on_plan: config_params
                .get("pauseOnPlan")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            review_criteria: vec![], // Default criteria
        })
    } else {
        Some(RalphLoopConfig {
            mode,
            ..Default::default()
        })
    };

    let session_id = executor.create_session(run_id, config);

    Ok(json!({
        "ok": true,
        "sessionId": session_id,
        "mode": format!("{:?}", mode),
    }))
}

/// Get Ralph Loop session status
pub(super) fn handle_ralph_loop_status(
    params: Option<&Value>,
    _state: &WsServerState,
) -> Result<Value, ErrorShape> {
    let executor = get_ralph_loop_executor();

    let session_id = params
        .and_then(|v| v.get("sessionId"))
        .and_then(|v| v.as_str());

    let run_id = params.and_then(|v| v.get("runId")).and_then(|v| v.as_str());

    let session = match session_id {
        Some(id) => executor.get_session(id),
        None => match run_id {
            Some(id) => executor.get_session_by_run_id(id),
            None => {
                return Err(error_shape(
                    ERROR_INVALID_REQUEST,
                    "sessionId or runId required",
                    None,
                ))
            }
        },
    };

    match session {
        Some(s) => {
            let session = s.read().unwrap();
            Ok(json!({
                "ok": true,
                "sessionId": session.id,
                "runId": session.run_id,
                "mode": format!("{:?}", session.config.mode),
                "phase": format!("{:?}", session.phase),
                "currentIteration": session.current_iteration,
                "paused": session.paused,
                "pauseReason": session.pause_reason,
                "reviewCount": session.review_history.len(),
                "refinementCount": session.refinement_history.len(),
                "lastActivity": session.last_activity,
                "createdAt": session.created_at,
            }))
        }
        None => Err(error_shape(ERROR_NOT_FOUND, "session not found", None)),
    }
}

/// Pause a Ralph Loop session
pub(super) fn handle_ralph_loop_pause(
    params: Option<&Value>,
    _state: &WsServerState,
) -> Result<Value, ErrorShape> {
    let executor = get_ralph_loop_executor();

    let session_id = params
        .and_then(|v| v.get("sessionId"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| error_shape(ERROR_INVALID_REQUEST, "sessionId required", None))?;

    let reason = params
        .and_then(|v| v.get("reason"))
        .and_then(|v| v.as_str())
        .unwrap_or("User requested pause")
        .to_string();

    executor.pause(session_id, reason);

    Ok(json!({
        "ok": true,
        "sessionId": session_id,
        "paused": true,
    }))
}

/// Resume a Ralph Loop session
pub(super) fn handle_ralph_loop_resume(
    params: Option<&Value>,
    _state: &WsServerState,
) -> Result<Value, ErrorShape> {
    let executor = get_ralph_loop_executor();

    let session_id = params
        .and_then(|v| v.get("sessionId"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| error_shape(ERROR_INVALID_REQUEST, "sessionId required", None))?;

    executor.resume(session_id);

    Ok(json!({
        "ok": true,
        "sessionId": session_id,
        "paused": false,
    }))
}

/// Stop a Ralph Loop session
pub(super) fn handle_ralph_loop_stop(
    params: Option<&Value>,
    _state: &WsServerState,
) -> Result<Value, ErrorShape> {
    let executor = get_ralph_loop_executor();

    let session_id = params
        .and_then(|v| v.get("sessionId"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| error_shape(ERROR_INVALID_REQUEST, "sessionId required", None))?;

    executor.set_phase(session_id, RalphLoopPhase::Completed);

    Ok(json!({
        "ok": true,
        "sessionId": session_id,
        "status": "stopped",
    }))
}

/// Approve a plan in planning mode
pub(super) fn handle_ralph_loop_approve(
    params: Option<&Value>,
    _state: &WsServerState,
) -> Result<Value, ErrorShape> {
    let executor = get_ralph_loop_executor();

    let session_id = params
        .and_then(|v| v.get("sessionId"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| error_shape(ERROR_INVALID_REQUEST, "sessionId required", None))?;

    let approved = params
        .and_then(|v| v.get("approved"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    if approved {
        executor.resume(session_id);
    } else {
        executor.set_phase(session_id, RalphLoopPhase::Failed);
    }

    Ok(json!({
        "ok": true,
        "sessionId": session_id,
        "approved": approved,
    }))
}

/// Submit a manual review for a session
pub(super) fn handle_ralph_loop_review(
    params: Option<&Value>,
    _state: &WsServerState,
) -> Result<Value, ErrorShape> {
    let executor = get_ralph_loop_executor();

    let session_id = params
        .and_then(|v| v.get("sessionId"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| error_shape(ERROR_INVALID_REQUEST, "sessionId required", None))?;

    let quality_score = params
        .and_then(|v| v.get("qualityScore"))
        .and_then(|v| v.as_u64())
        .ok_or_else(|| error_shape(ERROR_INVALID_REQUEST, "qualityScore required", None))?
        as u8;

    let findings: Vec<ReviewFinding> = params
        .and_then(|v| v.get("findings"))
        .and_then(|v| v.as_array())
        .unwrap_or(&vec![])
        .iter()
        .map(|f| {
            let f_obj = f.as_object().unwrap();
            ReviewFinding {
                id: f_obj
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                criterion: ReviewCriterion::CodeQuality,
                severity: FindingSeverity::Warning,
                description: f_obj
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                location: None,
                suggestion: f_obj
                    .get("suggestion")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                blocking: f_obj
                    .get("blocking")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            }
        })
        .collect();

    let summary = params
        .and_then(|v| v.get("summary"))
        .and_then(|v| v.as_str())
        .unwrap_or("Manual review completed")
        .to_string();

    let review = ReviewResult {
        iteration: 0,
        quality_score,
        findings,
        summary,
        passed: quality_score >= 70,
        review_time_ms: 0,
    };

    let passed = review.passed;
    executor.add_review(session_id, review.clone());

    Ok(json!({
        "ok": true,
        "sessionId": session_id,
        "qualityScore": quality_score,
        "passed": passed,
    }))
}

/// Get Ralph Loop statistics
pub(super) fn handle_ralph_loop_stats(
    _params: Option<&Value>,
    _state: &WsServerState,
) -> Result<Value, ErrorShape> {
    let executor = get_ralph_loop_executor();
    let stats = executor.get_stats();

    Ok(json!({
        "ok": true,
        "totalSessions": stats.total_sessions,
        "byPhase": {
            "idle": stats.idle,
            "planning": stats.planning,
            "executing": stats.executing,
            "reviewing": stats.reviewing,
            "refining": stats.refining,
            "waitingApproval": stats.waiting_approval,
            "completed": stats.completed,
            "failed": stats.failed,
        },
        "totalIterations": stats.total_iterations,
        "totalReviews": stats.total_reviews,
    }))
}

/// Get Ralph Loop session history
pub(super) fn handle_ralph_loop_history(
    params: Option<&Value>,
    _state: &WsServerState,
) -> Result<Value, ErrorShape> {
    let executor = get_ralph_loop_executor();

    let session_id = params
        .and_then(|v| v.get("sessionId"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| error_shape(ERROR_INVALID_REQUEST, "sessionId required", None))?;

    let session = executor.get_session(session_id);
    match session {
        Some(s) => {
            let session = s.read().unwrap();
            let reviews: Vec<Value> = session
                .review_history
                .iter()
                .map(|r| {
                    json!({
                        "iteration": r.iteration,
                        "qualityScore": r.quality_score,
                        "summary": r.summary,
                        "passed": r.passed,
                        "findingsCount": r.findings.len(),
                    })
                })
                .collect();

            let refinements: Vec<Value> = session
                .refinement_history
                .iter()
                .map(|r| {
                    json!({
                        "iteration": r.iteration,
                        "improved": r.improved,
                        "qualityScore": r.quality_score,
                        "changesCount": r.changes.len(),
                    })
                })
                .collect();

            Ok(json!({
                "ok": true,
                "sessionId": session.id,
                "reviews": reviews,
                "refinements": refinements,
            }))
        }
        None => Err(error_shape(ERROR_NOT_FOUND, "session not found", None)),
    }
}
