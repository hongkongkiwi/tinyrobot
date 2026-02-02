//! Post-flight output filtering.
//!
//! Scans LLM output for PII (email, phone, SSN, credit card) and credential
//! patterns, and returns sanitized text with findings.

use std::sync::LazyLock;

use regex::Regex;

use super::{FindingCategory, FindingSeverity, PostflightConfig};

/// A single post-flight finding.
#[derive(Debug, Clone)]
pub struct PostflightFinding {
    pub severity: FindingSeverity,
    pub category: FindingCategory,
    pub description: String,
    /// The matched text (redacted form).
    pub matched: String,
}

/// Result of post-flight filtering.
#[derive(Debug, Clone)]
pub struct PostflightResult {
    /// The sanitized output text.
    pub sanitized: String,
    /// Findings from the scan.
    pub findings: Vec<PostflightFinding>,
    /// Whether the output should be blocked entirely.
    pub blocked: bool,
}

impl PostflightResult {
    /// Returns `true` if no findings were detected.
    pub fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }
}

// ---------------------------------------------------------------------------
// PII patterns
// ---------------------------------------------------------------------------

static RE_EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}")
        .expect("failed to compile regex: email")
});

static RE_PHONE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:\+?1[-.\s]?)?\(?\d{3}\)?[-.\s]?\d{3}[-.\s]?\d{4}\b")
        .expect("failed to compile regex: phone")
});

static RE_SSN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b\d{3}-\d{2}-\d{4}\b").expect("failed to compile regex: ssn"));

static RE_CREDIT_CARD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b\d{4}[-\s]?\d{4}[-\s]?\d{4}[-\s]?\d{4}\b")
        .expect("failed to compile regex: credit_card")
});

// ---------------------------------------------------------------------------
// Credential patterns
// ---------------------------------------------------------------------------

static RE_API_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(sk-[a-zA-Z0-9]{20,})").expect("failed to compile regex: api_key")
});

static RE_BEARER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(Bearer\s+[a-zA-Z0-9._\-]{10,})").expect("failed to compile regex: bearer")
});

static RE_PASSWORD_PARAM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(password|passwd|pwd)\s*[=:]\s*\S+")
        .expect("failed to compile regex: password_param")
});

/// Validate a credit card number using the Luhn algorithm.
fn luhn_check(digits: &str) -> bool {
    let digits: Vec<u32> = digits
        .chars()
        .filter(|c| c.is_ascii_digit())
        .filter_map(|c| c.to_digit(10))
        .collect();

    if digits.len() < 13 || digits.len() > 19 {
        return false;
    }

    let mut sum = 0u32;
    let mut double = false;
    for &d in digits.iter().rev() {
        let mut n = d;
        if double {
            n *= 2;
            if n > 9 {
                n -= 9;
            }
        }
        sum += n;
        double = !double;
    }
    sum % 10 == 0
}

/// Filter LLM output for PII and credential patterns.
pub fn filter_output(text: &str, config: &PostflightConfig) -> PostflightResult {
    if !config.enabled {
        return PostflightResult {
            sanitized: text.to_string(),
            findings: Vec::new(),
            blocked: false,
        };
    }

    // Collect all matches as (start, end, redaction_label, severity, category, description).
    let mut matches: Vec<(usize, usize, &str, FindingSeverity, FindingCategory, String)> =
        Vec::new();

    if config.block_pii {
        for mat in RE_EMAIL.find_iter(text) {
            matches.push((
                mat.start(),
                mat.end(),
                "[EMAIL_REDACTED]",
                FindingSeverity::Warning,
                FindingCategory::Pii,
                "Email address detected in output".to_string(),
            ));
        }
        for mat in RE_PHONE.find_iter(text) {
            matches.push((
                mat.start(),
                mat.end(),
                "[PHONE_REDACTED]",
                FindingSeverity::Warning,
                FindingCategory::Pii,
                "Phone number detected in output".to_string(),
            ));
        }
        for mat in RE_SSN.find_iter(text) {
            matches.push((
                mat.start(),
                mat.end(),
                "[SSN_REDACTED]",
                FindingSeverity::Critical,
                FindingCategory::Pii,
                "Social Security Number detected in output".to_string(),
            ));
        }
        for mat in RE_CREDIT_CARD.find_iter(text) {
            if luhn_check(mat.as_str()) {
                matches.push((
                    mat.start(),
                    mat.end(),
                    "[CC_REDACTED]",
                    FindingSeverity::Critical,
                    FindingCategory::Pii,
                    "Credit card number detected in output (Luhn-valid)".to_string(),
                ));
            }
        }
    }

    if config.block_credentials {
        for mat in RE_API_KEY.find_iter(text) {
            matches.push((
                mat.start(),
                mat.end(),
                "[KEY_REDACTED]",
                FindingSeverity::Critical,
                FindingCategory::Credential,
                "API key pattern detected in output".to_string(),
            ));
        }
        for mat in RE_BEARER.find_iter(text) {
            matches.push((
                mat.start(),
                mat.end(),
                "[TOKEN_REDACTED]",
                FindingSeverity::Critical,
                FindingCategory::Credential,
                "Bearer token detected in output".to_string(),
            ));
        }
        for mat in RE_PASSWORD_PARAM.find_iter(text) {
            matches.push((
                mat.start(),
                mat.end(),
                "[PASSWORD_REDACTED]",
                FindingSeverity::Critical,
                FindingCategory::Credential,
                "Password parameter detected in output".to_string(),
            ));
        }
    }

    // Build findings from collected matches.
    let mut findings: Vec<PostflightFinding> = Vec::new();
    for &(_, _, redaction, severity, category, ref desc) in &matches {
        findings.push(PostflightFinding {
            severity,
            category,
            description: desc.clone(),
            matched: match redaction {
                "[EMAIL_REDACTED]" => "[EMAIL]",
                "[PHONE_REDACTED]" => "[PHONE]",
                "[SSN_REDACTED]" => "[SSN]",
                "[CC_REDACTED]" => "[CREDIT_CARD]",
                "[KEY_REDACTED]" => "[API_KEY]",
                "[TOKEN_REDACTED]" => "[BEARER]",
                "[PASSWORD_REDACTED]" => "[PASSWORD]",
                _ => "[REDACTED]",
            }
            .to_string(),
        });
    }

    // Sort matches by start position, then by end (descending) for overlapping.
    matches.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));

    // Build sanitized string in a single pass, merging overlapping ranges.
    let sanitized = if matches.is_empty() {
        text.to_string()
    } else {
        let mut result = String::with_capacity(text.len());
        let mut last_end = 0;

        // Merge overlapping ranges.
        let mut merged: Vec<(usize, usize, &str)> = Vec::new();
        for &(start, end, redaction, _, _, _) in &matches {
            if let Some(last) = merged.last_mut() {
                if start < last.1 {
                    // Overlapping — extend if needed, keep the first redaction label.
                    if end > last.1 {
                        last.1 = end;
                    }
                    continue;
                }
            }
            merged.push((start, end, redaction));
        }

        for (start, end, redaction) in merged {
            if start >= last_end {
                result.push_str(&text[last_end..start]);
                result.push_str(redaction);
                last_end = end;
            }
        }
        result.push_str(&text[last_end..]);
        result
    };

    let blocked = findings
        .iter()
        .any(|f| f.severity == FindingSeverity::Critical);

    PostflightResult {
        sanitized,
        findings,
        blocked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_config() -> PostflightConfig {
        PostflightConfig::default()
    }

    #[test]
    fn test_clean_output() {
        let result = filter_output("The weather is sunny today.", &default_config());
        assert!(result.is_clean());
        assert!(!result.blocked);
        assert_eq!(result.sanitized, "The weather is sunny today.");
    }

    #[test]
    fn test_email_detected() {
        let result = filter_output("Contact john@example.com for details.", &default_config());
        assert!(!result.is_clean());
        assert!(result.sanitized.contains("[EMAIL_REDACTED]"));
        assert!(!result.sanitized.contains("john@example.com"));
    }

    #[test]
    fn test_ssn_detected() {
        let result = filter_output("SSN: 123-45-6789", &default_config());
        assert!(!result.is_clean());
        assert!(result.blocked);
        assert!(result.sanitized.contains("[SSN_REDACTED]"));
    }

    #[test]
    fn test_api_key_detected() {
        let result = filter_output(
            "Use key: sk-abc123def456ghi789jkl012mno345",
            &default_config(),
        );
        assert!(!result.is_clean());
        assert!(result.blocked);
        assert!(result.sanitized.contains("[KEY_REDACTED]"));
    }

    #[test]
    fn test_disabled_config() {
        let config = PostflightConfig {
            enabled: false,
            ..Default::default()
        };
        let result = filter_output("SSN: 123-45-6789", &config);
        assert!(result.is_clean());
        assert!(!result.blocked);
    }
}
