//! Ralph Loop Tools - Code Review and Refinement
//!
//! Tools for the Ralph Loop iterative refinement process:
//! - review_code: Perform a self-review of generated code
//! - apply_refinement: Apply refinements based on review findings
//! - get_refinement_history: Get the history of refinements

use super::{Tool, ToolOutput};
use crate::agent::ralph::{
    get_ralph_loop_executor, ChangeType, FindingSeverity, RefinementChange, RefinementIteration,
    ReviewCriterion, ReviewFinding, ReviewResult,
};
use crate::tools::ToolError;
use serde_json::json;
use std::collections::HashMap;

/// Review Code Tool - Performs self-review of code/output
pub struct ReviewCodeTool {
    /// Default criteria for review
    default_criteria: Vec<ReviewCriterion>,
}

impl ReviewCodeTool {
    pub fn new() -> Self {
        Self {
            default_criteria: vec![
                ReviewCriterion::CodeQuality,
                ReviewCriterion::Security,
                ReviewCriterion::Performance,
                ReviewCriterion::Correctness,
                ReviewCriterion::Documentation,
            ],
        }
    }
}

impl Tool for ReviewCodeTool {
    fn name(&self) -> &str {
        "review_code"
    }

    fn description(&self) -> &str {
        "Review code or output for quality issues, bugs, security concerns, and improvements."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "code": {
                    "type": "string",
                    "description": "The code or text to review"
                },
                "language": {
                    "type": "string",
                    "description": "Programming language (if applicable)"
                },
                "criteria": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Review criteria to check"
                },
                "strict": {
                    "type": "boolean",
                    "description": "Use strict review criteria (default: false)",
                    "default": false
                }
            },
            "required": ["code"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("ralph_loop")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let code = params
                .get("code")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("code required".to_string()))?
                .to_string();

            let strict = params
                .get("strict")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            let criteria: Vec<ReviewCriterion> = params
                .get("criteria")
                .and_then(|v| v.as_array())
                .unwrap_or(&vec![])
                .iter()
                .filter_map(|c| c.as_str())
                .filter_map(parse_review_criterion)
                .collect();

            let criteria = if criteria.is_empty() {
                self.default_criteria.clone()
            } else {
                criteria
            };

            let findings = perform_review(&code, &criteria, strict).await;
            let quality_score = calculate_quality_score(&findings, strict);
            let findings_count = findings.len();

            let review_result = ReviewResult {
                iteration: 0,
                quality_score,
                findings,
                summary: format!("Review completed with {} findings", findings_count),
                passed: quality_score >= if strict { 90 } else { 70 },
                review_time_ms: 0,
            };

            Ok(ToolOutput::success(
                serde_json::to_string(&review_result).unwrap_or_else(|_| "{}".to_string()),
            )
            .with_metadata("qualityScore", json!(quality_score))
            .with_metadata("findingsCount", json!(review_result.findings.len()))
            .with_metadata("passed", json!(review_result.passed)))
        })
    }
}

/// Apply Refinement Tool - Applies refinements based on review findings
pub struct ApplyRefinementTool;

impl ApplyRefinementTool {
    pub fn new() -> Self {
        Self
    }
}

impl Tool for ApplyRefinementTool {
    fn name(&self) -> &str {
        "apply_refinement"
    }

    fn description(&self) -> &str {
        "Apply refinements to code based on review findings."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "originalCode": {
                    "type": "string",
                    "description": "The original code before refinement"
                },
                "refinements": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "type": {
                                "type": "string",
                                "enum": ["add", "modify", "delete", "refactor", "optimize", "fix", "test", "docs"]
                            },
                            "description": {
                                "type": "string",
                                "description": "Description of the change"
                            },
                            "newContent": {
                                "type": "string",
                                "description": "New content"
                            },
                            "startLine": {
                                "type": "number",
                                "description": "Start line number"
                            },
                            "endLine": {
                                "type": "number",
                                "description": "End line number"
                            }
                        },
                        "required": ["type", "description"]
                    },
                    "description": "List of refinements to apply"
                },
                "sessionId": {
                    "type": "string",
                    "description": "Ralph Loop session ID"
                }
            },
            "required": ["originalCode", "refinements"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("ralph_loop")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let original_code = params
                .get("originalCode")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("originalCode required".to_string()))?
                .to_string();

            let refinements_json = params
                .get("refinements")
                .and_then(|v| v.as_array())
                .ok_or_else(|| ToolError::InvalidParameters("refinements required".to_string()))?;

            let session_id = params
                .get("sessionId")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());

            let changes: Vec<RefinementChange> = refinements_json
                .iter()
                .filter_map(|r| r.as_object())
                .map(|r| {
                    let change_type =
                        match r.get("type").and_then(|v| v.as_str()).unwrap_or("modify") {
                            "add" => ChangeType::Add,
                            "delete" => ChangeType::Delete,
                            "refactor" => ChangeType::Refactor,
                            "optimize" => ChangeType::Optimize,
                            "fix" => ChangeType::Fix,
                            "test" => ChangeType::Test,
                            "docs" => ChangeType::Docs,
                            _ => ChangeType::Modify,
                        };

                    let lines = if let (Some(start), Some(end)) = (
                        r.get("startLine").and_then(|v| v.as_u64()),
                        r.get("endLine").and_then(|v| v.as_u64()),
                    ) {
                        Some((start as u32, end as u32))
                    } else {
                        None
                    };

                    RefinementChange {
                        change_type,
                        description: r
                            .get("description")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        file: None,
                        lines,
                        before: None,
                        after: r
                            .get("newContent")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string()),
                    }
                })
                .collect();

            let refined_code = apply_changes(&original_code, &changes);

            let iteration = RefinementIteration {
                iteration: 1,
                input: original_code.clone(),
                findings_addressed: vec![],
                changes: changes.clone(),
                quality_score: 85,
                improved: true,
                timestamp: chrono::Utc::now().timestamp_millis(),
            };

            if let Some(ref sid) = session_id {
                let executor = get_ralph_loop_executor();
                executor.add_refinement(sid, iteration.clone());
            }

            Ok(ToolOutput::success(&refined_code)
                .with_metadata("changesApplied", json!(changes.len()))
                .with_metadata("improved", json!(true)))
        })
    }
}

/// Get Refinement History Tool
pub struct GetRefinementHistoryTool;

impl GetRefinementHistoryTool {
    pub fn new() -> Self {
        Self
    }
}

impl Tool for GetRefinementHistoryTool {
    fn name(&self) -> &str {
        "get_refinement_history"
    }

    fn description(&self) -> &str {
        "Get the refinement history for a Ralph Loop session."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "sessionId": {
                    "type": "string",
                    "description": "Ralph Loop session ID"
                }
            },
            "required": ["sessionId"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("ralph_loop")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let session_id = params
                .get("sessionId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("sessionId required".to_string()))?
                .to_string();

            let executor = get_ralph_loop_executor();
            let session = executor.get_session(&session_id);

            match session {
                Some(s) => {
                    let session = s.read().unwrap();
                    let history: HashMap<String, serde_json::Value> =
                        serde_json::from_value(json!({
                            "sessionId": session.id,
                            "runId": session.run_id,
                            "mode": format!("{:?}", session.config.mode),
                            "currentIteration": session.current_iteration,
                            "phase": format!("{:?}", session.phase),
                            "reviewCount": session.review_history.len(),
                            "refinementCount": session.refinement_history.len(),
                        }))
                        .unwrap();

                    Ok(ToolOutput::success(
                        serde_json::to_string(&history).unwrap_or_else(|_| "{}".to_string()),
                    ))
                }
                None => Err(ToolError::NotFound(format!(
                    "Session not found: {}",
                    session_id
                ))),
            }
        })
    }
}

/// Ralph Loop Status Tool
pub struct RalphLoopStatusTool;

impl RalphLoopStatusTool {
    pub fn new() -> Self {
        Self
    }
}

impl Tool for RalphLoopStatusTool {
    fn name(&self) -> &str {
        "ralph_loop_status"
    }

    fn description(&self) -> &str {
        "Get the current status of Ralph Loop and active sessions."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "detailed": {
                    "type": "boolean",
                    "description": "Include detailed session information",
                    "default": false
                }
            }
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("ralph_loop")
    }

    fn execute(
        &self,
        _params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let executor = get_ralph_loop_executor();
            let stats = executor.get_stats();

            let status = json!({
                "totalSessions": stats.total_sessions,
                "byPhase": {
                    "idle": stats.idle,
                    "planning": stats.planning,
                    "executing": stats.executing,
                    "reviewing": stats.reviewing,
                    "refining": stats.refining,
                    "completed": stats.completed,
                    "failed": stats.failed,
                },
                "totalIterations": stats.total_iterations,
                "totalReviews": stats.total_reviews,
                "enabled": true,
            });

            Ok(ToolOutput::success(
                serde_json::to_string(&status).unwrap_or_else(|_| "{}".to_string()),
            ))
        })
    }
}

// Helper functions

fn parse_review_criterion(s: &str) -> Option<ReviewCriterion> {
    match s.to_lowercase().as_str() {
        "code_quality" | "codequality" => Some(ReviewCriterion::CodeQuality),
        "security" => Some(ReviewCriterion::Security),
        "performance" => Some(ReviewCriterion::Performance),
        "correctness" => Some(ReviewCriterion::Correctness),
        "test_coverage" | "testcoverage" => Some(ReviewCriterion::TestCoverage),
        "documentation" | "docs" => Some(ReviewCriterion::Documentation),
        "style" => Some(ReviewCriterion::Style),
        "complexity" => Some(ReviewCriterion::Complexity),
        "maintainability" => Some(ReviewCriterion::Maintainability),
        _ => None,
    }
}

async fn perform_review(
    code: &str,
    criteria: &[ReviewCriterion],
    strict: bool,
) -> Vec<ReviewFinding> {
    let mut findings = Vec::new();

    for criterion in criteria {
        match criterion {
            ReviewCriterion::CodeQuality => {
                if code.len() > 500 && !code.contains('\n') {
                    findings.push(ReviewFinding {
                        id: uuid::Uuid::new_v4().to_string(),
                        criterion: *criterion,
                        severity: if strict {
                            FindingSeverity::Warning
                        } else {
                            FindingSeverity::Info
                        },
                        description: "Long line detected (>500 chars).".to_string(),
                        location: None,
                        suggestion: Some("Split long lines for better readability.".to_string()),
                        blocking: false,
                    });
                }
                if code.contains("console.log") || code.contains("print(") {
                    findings.push(ReviewFinding {
                        id: uuid::Uuid::new_v4().to_string(),
                        criterion: *criterion,
                        severity: if strict {
                            FindingSeverity::Warning
                        } else {
                            FindingSeverity::Info
                        },
                        description: "Debug logging statement found in code.".to_string(),
                        location: None,
                        suggestion: Some(
                            "Remove or replace with proper logging framework.".to_string(),
                        ),
                        blocking: false,
                    });
                }
            }
            ReviewCriterion::Security => {
                if code.contains("eval(") {
                    findings.push(ReviewFinding {
                        id: uuid::Uuid::new_v4().to_string(),
                        criterion: *criterion,
                        severity: FindingSeverity::Critical,
                        description: "Use of eval() detected - potential code injection risk."
                            .to_string(),
                        location: None,
                        suggestion: Some("Avoid eval(). Use safer alternatives.".to_string()),
                        blocking: true,
                    });
                }
                if (code.contains("password")
                    || code.contains("api_key")
                    || code.contains("secret"))
                    && (code.contains('"') || code.contains('\''))
                {
                    findings.push(ReviewFinding {
                        id: uuid::Uuid::new_v4().to_string(),
                        criterion: *criterion,
                        severity: FindingSeverity::Error,
                        description: "Potential hardcoded secret detected.".to_string(),
                        location: None,
                        suggestion: Some("Use environment variables.".to_string()),
                        blocking: true,
                    });
                }
            }
            ReviewCriterion::Performance => {
                if code.matches('{').count() > 50 {
                    findings.push(ReviewFinding {
                        id: uuid::Uuid::new_v4().to_string(),
                        criterion: *criterion,
                        severity: if strict {
                            FindingSeverity::Warning
                        } else {
                            FindingSeverity::Info
                        },
                        description:
                            "Complex code with many blocks - potential performance concern."
                                .to_string(),
                        location: None,
                        suggestion: Some("Consider optimizing.".to_string()),
                        blocking: false,
                    });
                }
            }
            ReviewCriterion::Correctness => {
                if code.contains("==") && !code.contains("===") {
                    findings.push(ReviewFinding {
                        id: uuid::Uuid::new_v4().to_string(),
                        criterion: *criterion,
                        severity: if strict {
                            FindingSeverity::Warning
                        } else {
                            FindingSeverity::Info
                        },
                        description: "Loose equality (==) used instead of strict equality (===)."
                            .to_string(),
                        location: None,
                        suggestion: Some("Use === for type-safe comparisons.".to_string()),
                        blocking: false,
                    });
                }
            }
            ReviewCriterion::Documentation => {
                if !code.contains("///") && !code.contains("/**") && code.len() > 200 {
                    findings.push(ReviewFinding {
                        id: uuid::Uuid::new_v4().to_string(),
                        criterion: *criterion,
                        severity: if strict {
                            FindingSeverity::Warning
                        } else {
                            FindingSeverity::Info
                        },
                        description: "Code lacks documentation.".to_string(),
                        location: None,
                        suggestion: Some("Add comments.".to_string()),
                        blocking: false,
                    });
                }
            }
            _ => {}
        }
    }

    findings
}

fn calculate_quality_score(findings: &[ReviewFinding], strict: bool) -> u8 {
    if findings.is_empty() {
        return 100;
    }

    let mut deductions = 0u8;
    for finding in findings {
        let severity_weight = match finding.severity {
            FindingSeverity::Info => 1,
            FindingSeverity::Warning => 3,
            FindingSeverity::Error => 8,
            FindingSeverity::Critical => 15,
        };
        let blocking_factor = if finding.blocking { 2 } else { 1 };
        deductions += severity_weight * blocking_factor;
        if strict {
            deductions += severity_weight;
        }
    }

    100u8.saturating_sub(deductions).max(0)
}

fn apply_changes(original: &str, changes: &[RefinementChange]) -> String {
    let mut result = original.to_string();
    let mut sorted_changes: Vec<_> = changes.iter().collect();
    sorted_changes.sort_by(|a, b| {
        let a_lines = a.lines;
        let b_lines = b.lines;
        match (a_lines, b_lines) {
            (Some((a_start, _)), Some((b_start, _))) => b_start.cmp(&a_start),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
    });

    for change in sorted_changes {
        match change.change_type {
            ChangeType::Add | ChangeType::Modify | ChangeType::Fix | ChangeType::Refactor => {
                if let Some(lines) = change.lines {
                    let start_pos = find_line_position(&result, lines.0);
                    let end_pos = find_line_position(&result, lines.1)
                        .map(|p| result[p..].find('\n').map(|e| p + e).unwrap_or(p));
                    if let (Some(start), Some(end)) = (start_pos, end_pos) {
                        let new_content = change.after.as_ref().map(|s| s.as_str()).unwrap_or("");
                        result.replace_range(start..end, new_content);
                    }
                }
            }
            ChangeType::Delete => {
                if let Some(lines) = change.lines {
                    let start_pos = find_line_position(&result, lines.0);
                    let end_pos = find_line_position(&result, lines.1)
                        .map(|p| result[p..].find('\n').map(|e| p + e).unwrap_or(p));
                    if let (Some(start), Some(end)) = (start_pos, end_pos) {
                        result.replace_range(start..end, "");
                    }
                }
            }
            _ => {}
        }
    }
    result
}

fn find_line_position(content: &str, line: u32) -> Option<usize> {
    let mut current_line = 1usize;
    let mut pos = 0usize;
    for c in content.chars() {
        if current_line >= line as usize {
            return Some(pos);
        }
        if c == '\n' {
            current_line += 1;
        }
        pos += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_review_code_basic() {
        let tool = ReviewCodeTool::new();
        let params = json!({
            "code": "fn main() { println!(\"Hello\"); }",
            "criteria": ["code_quality"]
        });
        let result = tool.execute(params).await.unwrap();
        assert!(result.success);
    }

    #[tokio::test]
    async fn test_quality_score() {
        let findings = vec![
            ReviewFinding {
                id: "1".to_string(),
                criterion: ReviewCriterion::CodeQuality,
                severity: FindingSeverity::Info,
                description: "Test".to_string(),
                location: None,
                suggestion: None,
                blocking: false,
            },
            ReviewFinding {
                id: "2".to_string(),
                criterion: ReviewCriterion::Security,
                severity: FindingSeverity::Critical,
                description: "Test".to_string(),
                location: None,
                suggestion: None,
                blocking: true,
            },
        ];
        let score = calculate_quality_score(&findings, false);
        assert!(score < 100);
        assert!(score >= 0);
    }
}
