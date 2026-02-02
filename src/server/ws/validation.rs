//! WebSocket Request Validation
//!
//! Provides input validation for WebSocket handlers to ensure:
//! - Required fields are present
//! - String lengths are within bounds
//! - Numeric values are in valid ranges
//! - Arrays don't exceed maximum sizes
//! - No injection attacks in string fields

use serde_json::Value;
use thiserror::Error;

/// Validation error types
#[derive(Debug, Error, Clone)]
pub enum ValidationError {
    #[error("Missing required field: {0}")]
    MissingField(String),

    #[error("Field '{field}' exceeds maximum length of {max} characters")]
    StringTooLong { field: String, max: usize },

    #[error("Field '{field}' is shorter than minimum length of {min} characters")]
    StringTooShort { field: String, min: usize },

    #[error("Field '{field}' exceeds maximum value of {max}")]
    NumberTooLarge { field: String, max: i64 },

    #[error("Field '{field}' is less than minimum value of {min}")]
    NumberTooSmall { field: String, min: i64 },

    #[error("Field '{0}' contains invalid characters")]
    InvalidCharacters(String),

    #[error("Array '{field}' exceeds maximum size of {max}")]
    ArrayTooLarge { field: String, max: usize },

    #[error("Invalid format for field '{field}': {message}")]
    InvalidFormat { field: String, message: String },

    #[error("Unknown field: {0}")]
    UnknownField(String),
}

/// Result type for validation
pub type ValidationResult<T> = Result<T, ValidationError>;

/// Validator for WebSocket request parameters
#[derive(Debug, Clone)]
pub struct RequestValidator {
    max_string_length: usize,
    max_array_size: usize,
    allowed_pattern: Option<regex::Regex>,
}

impl Default for RequestValidator {
    fn default() -> Self {
        Self {
            max_string_length: 10000, // 10KB max for strings
            max_array_size: 1000,     // Max 1000 items in arrays
            allowed_pattern: None,
        }
    }
}

impl RequestValidator {
    /// Create a new validator with default limits
    pub fn new() -> Self {
        Self::default()
    }

    /// Set maximum string length
    pub fn with_max_string_length(mut self, max: usize) -> Self {
        self.max_string_length = max;
        self
    }

    /// Set maximum array size
    pub fn with_max_array_size(mut self, max: usize) -> Self {
        self.max_array_size = max;
        self
    }

    /// Set allowed pattern for string validation (e.g., alphanumeric only)
    pub fn with_allowed_pattern(mut self, pattern: &str) -> ValidationResult<Self> {
        let regex = regex::Regex::new(pattern)
            .map_err(|e| ValidationError::InvalidFormat {
                field: "pattern".to_string(),
                message: e.to_string(),
            })?;
        self.allowed_pattern = Some(regex);
        Ok(self)
    }

    /// Validate a required string field
    pub fn require_string(&self, params: &Value, field: &str) -> ValidationResult<String> {
        let value = params
            .get(field)
            .ok_or_else(|| ValidationError::MissingField(field.to_string()))?;

        let string = value
            .as_str()
            .ok_or_else(|| ValidationError::InvalidFormat {
                field: field.to_string(),
                message: "Expected string".to_string(),
            })?;

        self.validate_string_length(field, string)?;
        self.validate_string_content(field, string)?;

        Ok(string.to_string())
    }

    /// Validate an optional string field
    pub fn optional_string(&self, params: &Value, field: &str) -> ValidationResult<Option<String>> {
        if let Some(value) = params.get(field) {
            if value.is_null() {
                return Ok(None);
            }
            let string = value
                .as_str()
                .ok_or_else(|| ValidationError::InvalidFormat {
                    field: field.to_string(),
                    message: "Expected string".to_string(),
                })?;

            self.validate_string_length(field, string)?;
            self.validate_string_content(field, string)?;

            Ok(Some(string.to_string()))
        } else {
            Ok(None)
        }
    }

    /// Validate a required integer field with bounds
    pub fn require_u64(
        &self,
        params: &Value,
        field: &str,
        min: Option<u64>,
        max: Option<u64>,
    ) -> ValidationResult<u64> {
        let value = params
            .get(field)
            .ok_or_else(|| ValidationError::MissingField(field.to_string()))?;

        let num = value.as_u64().ok_or_else(|| ValidationError::InvalidFormat {
            field: field.to_string(),
            message: "Expected positive integer".to_string(),
        })?;

        if let Some(min_val) = min {
            if num < min_val {
                return Err(ValidationError::NumberTooSmall {
                    field: field.to_string(),
                    min: min_val as i64,
                });
            }
        }

        if let Some(max_val) = max {
            if num > max_val {
                return Err(ValidationError::NumberTooLarge {
                    field: field.to_string(),
                    max: max_val as i64,
                });
            }
        }

        Ok(num)
    }

    /// Validate an optional integer field with bounds
    pub fn optional_u64(
        &self,
        params: &Value,
        field: &str,
        min: Option<u64>,
        max: Option<u64>,
    ) -> ValidationResult<Option<u64>> {
        if let Some(value) = params.get(field) {
            if value.is_null() {
                return Ok(None);
            }
            let num = value.as_u64().ok_or_else(|| ValidationError::InvalidFormat {
                field: field.to_string(),
                message: "Expected positive integer".to_string(),
            })?;

            if let Some(min_val) = min {
                if num < min_val {
                    return Err(ValidationError::NumberTooSmall {
                        field: field.to_string(),
                        min: min_val as i64,
                    });
                }
            }

            if let Some(max_val) = max {
                if num > max_val {
                    return Err(ValidationError::NumberTooLarge {
                        field: field.to_string(),
                        max: max_val as i64,
                    });
                }
            }

            Ok(Some(num))
        } else {
            Ok(None)
        }
    }

    /// Validate array field
    pub fn validate_array<F>(
        &self,
        params: &Value,
        field: &str,
        item_validator: F,
    ) -> ValidationResult<Vec<Value>>
    where
        F: Fn(&Value) -> ValidationResult<()>,
    {
        let array = params
            .get(field)
            .ok_or_else(|| ValidationError::MissingField(field.to_string()))?
            .as_array()
            .ok_or_else(|| ValidationError::InvalidFormat {
                field: field.to_string(),
                message: "Expected array".to_string(),
            })?;

        if array.len() > self.max_array_size {
            return Err(ValidationError::ArrayTooLarge {
                field: field.to_string(),
                max: self.max_array_size,
            });
        }

        for (i, item) in array.iter().enumerate() {
            item_validator(item).map_err(|e| ValidationError::InvalidFormat {
                field: format!("{}[{}]", field, i),
                message: e.to_string(),
            })?;
        }

        Ok(array.clone())
    }

    /// Validate object field
    pub fn require_object(&self, params: &Value, field: &str) -> ValidationResult<serde_json::Map<String, Value>> {
        let obj = params
            .get(field)
            .ok_or_else(|| ValidationError::MissingField(field.to_string()))?
            .as_object()
            .ok_or_else(|| ValidationError::InvalidFormat {
                field: field.to_string(),
                message: "Expected object".to_string(),
            })?;

        Ok(obj.clone())
    }

    /// Validate session key format
    pub fn validate_session_key(&self, key: &str) -> ValidationResult<()> {
        // Session keys should be alphanumeric with limited special chars
        let pattern = regex::Regex::new(r"^[a-zA-Z0-9_:.-]{1,256}$").unwrap();
        if !pattern.is_match(key) {
            return Err(ValidationError::InvalidFormat {
                field: "session_key".to_string(),
                message: "Session key must be 1-256 alphanumeric characters, or _:.-".to_string(),
            });
        }
        Ok(())
    }

    /// Validate channel ID format
    pub fn validate_channel_id(&self, id: &str) -> ValidationResult<()> {
        // Channel IDs should be alphanumeric
        let pattern = regex::Regex::new(r"^[a-zA-Z0-9_-]{1,64}$").unwrap();
        if !pattern.is_match(id) {
            return Err(ValidationError::InvalidFormat {
                field: "channel_id".to_string(),
                message: "Channel ID must be 1-64 alphanumeric characters, or _-".to_string(),
            });
        }
        Ok(())
    }

    /// Helper: Validate string length
    fn validate_string_length(&self, field: &str, string: &str) -> ValidationResult<()> {
        if string.len() > self.max_string_length {
            return Err(ValidationError::StringTooLong {
                field: field.to_string(),
                max: self.max_string_length,
            });
        }
        Ok(())
    }

    /// Helper: Validate string content (no control chars, etc)
    fn validate_string_content(&self, field: &str, string: &str) -> ValidationResult<()> {
        // Check for null bytes and other dangerous content
        if string.contains('\0') {
            return Err(ValidationError::InvalidCharacters(field.to_string()));
        }

        // Check against allowed pattern if set
        if let Some(ref pattern) = self.allowed_pattern {
            if !pattern.is_match(string) {
                return Err(ValidationError::InvalidCharacters(field.to_string()));
            }
        }

        Ok(())
    }
}

/// Common validation functions for WebSocket handlers
pub mod handlers {
    use super::*;

    /// Validate session-related request parameters
    pub fn validate_session_params(params: &Value) -> ValidationResult<(String, Option<u64>)> {
        let validator = RequestValidator::new();

        let session_key = validator.require_string(params, "sessionKey")?;
        validator.validate_session_key(&session_key)?;

        let limit = validator.optional_u64(params, "limit", Some(1), Some(10000))?;

        Ok((session_key, limit))
    }

    /// Validate chat send parameters
    pub fn validate_chat_send_params(params: &Value) -> ValidationResult<(String, String, Option<String>)> {
        let validator = RequestValidator::new()
            .with_max_string_length(100000); // 100KB max message

        let channel = validator.require_string(params, "channel")?;
        validator.validate_channel_id(&channel)?;

        let message = validator.require_string(params, "message")?;
        // Message must not be empty
        if message.trim().is_empty() {
            return Err(ValidationError::StringTooShort {
                field: "message".to_string(),
                min: 1,
            });
        }

        let to = validator.optional_string(params, "to")?;
        if let Some(ref recipient) = to {
            if recipient.len() > 256 {
                return Err(ValidationError::StringTooLong {
                    field: "to".to_string(),
                    max: 256,
                });
            }
        }

        Ok((channel, message, to))
    }

    /// Validate cron job creation parameters
    pub fn validate_cron_job_params(params: &Value) -> ValidationResult<(String, String)> {
        let validator = RequestValidator::new();

        let name = validator.require_string(params, "name")?;
        if name.len() > 256 {
            return Err(ValidationError::StringTooLong {
                field: "name".to_string(),
                max: 256,
            });
        }

        // Payload validation
        let payload = validator.require_object(params, "payload")?;
        if payload.is_empty() {
            return Err(ValidationError::InvalidFormat {
                field: "payload".to_string(),
                message: "Payload cannot be empty".to_string(),
            });
        }

        Ok((name, serde_json::to_string(&payload).unwrap_or_default()))
    }

    /// Validate model configuration parameters
    pub fn validate_model_params(params: &Value) -> ValidationResult<(String, Option<String>)> {
        let validator = RequestValidator::new();

        let provider = validator.require_string(params, "provider")?;
        if provider.len() > 64 {
            return Err(ValidationError::StringTooLong {
                field: "provider".to_string(),
                max: 64,
            });
        }

        let model = validator.optional_string(params, "model")?;
        if let Some(ref m) = model {
            if m.len() > 128 {
                return Err(ValidationError::StringTooLong {
                    field: "model".to_string(),
                    max: 128,
                });
            }
        }

        Ok((provider, model))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_require_string_success() {
        let validator = RequestValidator::new();
        let params = json!({"name": "test_value"});
        
        let result = validator.require_string(&params, "name");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "test_value");
    }

    #[test]
    fn test_require_string_missing() {
        let validator = RequestValidator::new();
        let params = json!({"other": "value"});
        
        let result = validator.require_string(&params, "name");
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), ValidationError::MissingField(_)));
    }

    #[test]
    fn test_string_too_long() {
        let validator = RequestValidator::new().with_max_string_length(10);
        let params = json!({"name": "this_is_way_too_long"});
        
        let result = validator.require_string(&params, "name");
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), ValidationError::StringTooLong { .. }));
    }

    #[test]
    fn test_u64_bounds() {
        let validator = RequestValidator::new();
        let params = json!({"timeout": 150});
        
        let result = validator.require_u64(&params, "timeout", Some(1), Some(300));
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), 150);
    }

    #[test]
    fn test_u64_out_of_bounds() {
        let validator = RequestValidator::new();
        let params = json!({"timeout": 500});
        
        let result = validator.require_u64(&params, "timeout", Some(1), Some(300));
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), ValidationError::NumberTooLarge { .. }));
    }

    #[test]
    fn test_session_key_validation() {
        let validator = RequestValidator::new();
        
        // Valid keys
        assert!(validator.validate_session_key("main").is_ok());
        assert!(validator.validate_session_key("user_123:session.1").is_ok());
        
        // Invalid keys
        assert!(validator.validate_session_key("").is_err());
        assert!(validator.validate_session_key("key with spaces").is_err());
        assert!(validator.validate_session_key("key/with/slashes").is_err());
    }

    #[test]
    fn test_validate_chat_send_params() {
        let params = json!({
            "channel": "telegram",
            "message": "Hello world",
            "to": "user123"
        });
        
        let result = handlers::validate_chat_send_params(&params);
        assert!(result.is_ok());
        
        let (channel, message, to) = result.unwrap();
        assert_eq!(channel, "telegram");
        assert_eq!(message, "Hello world");
        assert_eq!(to, Some("user123".to_string()));
    }

    #[test]
    fn test_validate_chat_send_empty_message() {
        let params = json!({
            "channel": "telegram",
            "message": "   "
        });
        
        let result = handlers::validate_chat_send_params(&params);
        assert!(result.is_err());
    }

    #[test]
    fn test_null_bytes_rejected() {
        let validator = RequestValidator::new();
        let params = json!({"name": "test\0value"});
        
        let result = validator.require_string(&params, "name");
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), ValidationError::InvalidCharacters(_)));
    }
}
