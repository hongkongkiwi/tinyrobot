//! Math Evaluation Tool
//!
//! Safe mathematical expression evaluation supporting +, -, *, /, %, ^, and parentheses.

use serde_json::json;
use std::sync::Arc;

use crate::tools::{Tool, ToolError, ToolOutput};

/// Safe math expression evaluator
pub struct MathEvalTool;

impl Tool for MathEvalTool {
    fn name(&self) -> &str {
        "math_eval"
    }

    fn description(&self) -> &str {
        "Safely evaluate mathematical expressions. Supports: +, -, *, /, %, ^ (power), and parentheses."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "expression": {
                    "type": "string",
                    "description": "Mathematical expression to evaluate (e.g., '2 + 3 * 4', '(2 + 3) ^ 2', '100 * 0.15')"
                },
                "precision": {
                    "type": "integer",
                    "description": "Number of decimal places for result",
                    "default": 6
                }
            },
            "required": ["expression"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("utilities")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let expression = params
                .get("expression")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("expression required".to_string()))?;

            let precision = params
                .get("precision")
                .and_then(|v| v.as_u64())
                .unwrap_or(6) as usize;

            match eval_math(expression) {
                Ok(result) => {
                    let formatted = if result.fract() == 0.0 {
                        // Integer result
                        format!("{}", result as i64)
                    } else {
                        // Float with precision
                        format!("{:.precision$}", result, precision = precision)
                    };
                    Ok(ToolOutput::success(formatted))
                }
                Err(e) => Ok(ToolOutput::error(format!("Evaluation error: {}", e))),
            }
        })
    }
}

/// Evaluate a mathematical expression safely
fn eval_math(expr: &str) -> Result<f64, String> {
    // Remove whitespace
    let expr: String = expr.chars().filter(|c| !c.is_whitespace()).collect();

    if expr.is_empty() {
        return Err("Empty expression".to_string());
    }

    // Parse and evaluate
    let mut chars = expr.chars().peekable();
    parse_expression(&mut chars, 0)
}

/// Parse an expression (handles + and -)
fn parse_expression(
    chars: &mut std::iter::Peekable<std::str::Chars>,
    precedence: usize,
) -> Result<f64, String> {
    let mut left = parse_term(chars)?;

    loop {
        let next = chars.peek();
        match next {
            Some('+') => {
                chars.next(); // consume +
                let right = parse_term(chars)?;
                left = left + right;
            }
            Some('-') => {
                chars.next(); // consume -
                let right = parse_term(chars)?;
                left = left - right;
            }
            Some('*') | Some('/') | Some('%') if precedence < 1 => {
                let op = chars.next().unwrap();
                let right = parse_term(chars)?;
                left = match op {
                    '*' => left * right,
                    '/' => {
                        if right == 0.0 {
                            return Err("Division by zero".to_string());
                        }
                        left / right
                    }
                    '%' => left % right,
                    _ => unreachable!(),
                };
            }
            _ => break,
        }
    }

    Ok(left)
}

/// Parse a term (handles ^)
fn parse_term(chars: &mut std::iter::Peekable<std::str::Chars>) -> Result<f64, String> {
    let mut left = parse_factor(chars)?;

    loop {
        let next = chars.peek();
        match next {
            Some('^') => {
                chars.next(); // consume ^
                let right = parse_factor(chars)?;
                left = left.powf(right);
            }
            _ => break,
        }
    }

    Ok(left)
}

/// Parse a factor (numbers and parentheses)
fn parse_factor(
    chars: &mut std::iter::Peekable<std::str::Chars>,
) -> Result<f64, String> {
    let next = chars.peek();
    match next {
        Some('(') => {
            chars.next(); // consume (
            let result = parse_expression(chars, 0)?;
            match chars.next() {
                Some(')') => Ok(result),
                _ => Err("Missing closing parenthesis".to_string()),
            }
        }
        Some('-') => {
            chars.next(); // consume -
            let result = parse_factor(chars)?;
            Ok(-result)
        }
        Some('+') => {
            chars.next(); // consume +
            parse_factor(chars)
        }
        Some(c) if c.is_ascii_digit() || *c == '.' => {
            let mut num_str = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_ascii_digit() || c == '.' {
                    num_str.push(c);
                    chars.next();
                } else {
                    break;
                }
            }
            if num_str.is_empty() {
                return Err("Expected number".to_string());
            }
            num_str.parse::<f64>().map_err(|_| "Invalid number".to_string())
        }
        Some(c) => Err(format!("Unexpected character: {}", c)),
        None => Err("Unexpected end of expression".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_basic_math() {
        let tool = MathEvalTool;

        let result = tool.execute(json!({"expression": "2 + 3"})).await.unwrap();
        assert!(result.success);
        assert_eq!(result.content, "5");

        let result = tool.execute(json!({"expression": "10 - 4"})).await.unwrap();
        assert!(result.success);
        assert_eq!(result.content, "6");

        let result = tool.execute(json!({"expression": "3 * 4"})).await.unwrap();
        assert!(result.success);
        assert_eq!(result.content, "12");
    }

    #[tokio::test]
    async fn test_division() {
        let tool = MathEvalTool;

        let result = tool.execute(json!({"expression": "10 / 4"})).await.unwrap();
        assert!(result.success);

        let result = tool.execute(json!({"expression": "10 / 0"})).await.unwrap();
        assert!(!result.success);
        assert!(result.error.unwrap().contains("Division by zero"));
    }

    #[tokio::test]
    async fn test_power() {
        let tool = MathEvalTool;

        let result = tool.execute(json!({"expression": "2 ^ 8"})).await.unwrap();
        assert!(result.success);
        assert_eq!(result.content, "256");

        let result = tool.execute(json!({"expression": "(2 + 3) ^ 2"})).await.unwrap();
        assert!(result.success);
        assert_eq!(result.content, "25");
    }

    #[tokio::test]
    async fn test_parentheses() {
        let tool = MathEvalTool;

        let result = tool.execute(json!({"expression": "(2 + 3) * 4"})).await.unwrap();
        assert!(result.success);
        assert_eq!(result.content, "20");
    }

    #[tokio::test]
    async fn test_modulo() {
        let tool = MathEvalTool;

        let result = tool.execute(json!({"expression": "10 % 3"})).await.unwrap();
        assert!(result.success);
        assert_eq!(result.content, "1");
    }

    #[tokio::test]
    async fn test_precision() {
        let tool = MathEvalTool;

        let result = tool
            .execute(json!({"expression": "1 / 3", "precision": 4}))
            .await
            .unwrap();
        assert!(result.success);
        assert_eq!(result.content, "0.3333");
    }
}
