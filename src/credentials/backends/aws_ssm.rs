//! AWS Systems Manager Parameter Store credential storage backend
//!
//! Stores credentials in AWS SSM Parameter Store.
//! Supports both plaintext and SecureString parameters.
//!
//! Configuration requires AWS credentials with access to SSM.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::fmt::Debug;

use crate::credentials::storage::{StorageBackend, StorageError, StorageKey};

/// Configuration for AWS SSM backend
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AwsSsmStorageConfig {
    /// AWS region (default: from environment or us-east-1)
    pub region: Option<String>,
    /// Parameter Store path prefix (default: "/tinyrobot/")
    pub path_prefix: Option<String>,
    /// Use SecureString encryption (default: true)
    pub use_secure_string: Option<bool>,
    /// Custom parameter name separator (default: "/")
    pub separator: Option<String>,
    /// AWS profile to use (optional)
    pub profile: Option<String>,
    /// Custom endpoint URL (for localstack or private endpoints)
    pub endpoint: Option<String>,
}

impl Default for AwsSsmStorageConfig {
    fn default() -> Self {
        Self {
            region: None,
            path_prefix: Some("/tinyrobot/".to_string()),
            use_secure_string: Some(true),
            separator: Some("/".to_string()),
            profile: None,
            endpoint: None,
        }
    }
}

/// AWS SSM Parameter Store credential storage backend
#[derive(Debug)]
pub struct AwsSsmStorageBackend {
    config: AwsSsmStorageConfig,
}

impl AwsSsmStorageBackend {
    /// Create a new AWS SSM backend with configuration
    pub fn new(config: AwsSsmStorageConfig) -> Result<Self, StorageError> {
        Ok(Self { config })
    }

    /// Get a configured AWS SSM client
    #[cfg(feature = "aws-ssm")]
    async fn get_client(&self) -> Result<aws_sdk_ssm::Client, StorageError> {
        use aws_config::load_from_env;
        use aws_types::region::Region;

        let region = self.config.region.clone().unwrap_or_else(|| {
            std::env::var("AWS_REGION").unwrap_or_else(|_| "us-east-1".to_string())
        });

        let mut config = load_from_env().await;
        config.set_region(Region::new(region));

        if let Some(ref endpoint) = self.config.endpoint {
            config.set_endpoint_url(Some(endpoint.clone()));
        }

        Ok(aws_sdk_ssm::Client::new(&config))
    }

    /// Convert a storage key to a parameter name
    fn key_to_parameter_name(&self, key: &StorageKey) -> String {
        let separator = self.config.separator.as_deref().unwrap_or("/");
        format!(
            "{}{}{}{}{}",
            self.config.path_prefix.as_deref().unwrap_or("/tinyrobot/"),
            key.kind,
            separator,
            key.agent_id,
            separator,
            key.id
        )
    }

    /// Convert a parameter name back to a storage key
    fn parameter_name_to_key(&self, name: &str) -> Option<StorageKey> {
        let path_prefix = self.config.path_prefix.as_deref().unwrap_or("/tinyrobot/");
        let separator = self.config.separator.as_deref().unwrap_or("/");

        if !name.starts_with(path_prefix) {
            return None;
        }

        let after_prefix = &name[path_prefix.len()..];
        let parts: Vec<&str> = after_prefix.split(separator).collect();

        if parts.len() >= 3 {
            let kind = parts[0].to_string();
            let id = parts[parts.len() - 1].to_string();
            let agent_id = parts[1..parts.len() - 1].join(separator);

            Some(StorageKey::new(kind, agent_id, id))
        } else {
            None
        }
    }
}

#[async_trait]
#[cfg(feature = "aws-ssm")]
impl StorageBackend for AwsSsmStorageBackend {
    async fn get(&self, key: &StorageKey) -> Result<Option<String>, StorageError> {
        let client = self.get_client().await?;
        let param_name = self.key_to_parameter_name(key);

        let response = client
            .get_parameter()
            .name(param_name)
            .with_decryption(true)
            .send()
            .await
            .map_err(|e| StorageError::BackendError(format!("SSM get failed: {}", e)))?;

        match response.parameter {
            Some(param) => {
                let value = param.value.unwrap_or_default();
                Ok(Some(value))
            }
            None => Ok(None),
        }
    }

    async fn set(&self, key: &StorageKey, value: &str) -> Result<(), StorageError> {
        let client = self.get_client().await?;
        let param_name = self.key_to_parameter_name(key);

        let mut request = client
            .put_parameter()
            .name(param_name)
            .value(value.to_string());

        // Set parameter type
        if self.config.use_secure_string.unwrap_or(true) {
            request = request.r#type(aws_sdk_ssm::types::ParameterType::SecureString);
        } else {
            request = request.r#type(aws_sdk_ssm::types::ParameterType::String);
        }

        // Overwrite is required for updates
        request = request.overwrite(true);

        request
            .send()
            .await
            .map_err(|e| StorageError::BackendError(format!("SSM put failed: {}", e)))?;

        Ok(())
    }

    async fn delete(&self, key: &StorageKey) -> Result<(), StorageError> {
        let client = self.get_client().await?;
        let param_name = self.key_to_parameter_name(key);

        client
            .delete_parameter()
            .name(param_name)
            .send()
            .await
            .map_err(|e| StorageError::BackendError(format!("SSM delete failed: {}", e)))?;

        Ok(())
    }

    async fn list(&self) -> Result<Vec<StorageKey>, StorageError> {
        let client = self.get_client().await?;
        let path = self.config.path_prefix.as_deref().unwrap_or("/tinyrobot/");
        let path = path.trim_end_matches('/');

        let response = client
            .describe_parameters()
            .parameter_filters(
                aws_sdk_ssm::types::ParameterStringFilterBuilder::new()
                    .key("Path")
                    .option(aws_sdk_ssm::types::ParameterStringQueryOption::Recursive)
                    .values(path.to_string())
                    .build(),
            )
            .max_results(50)
            .send()
            .await
            .map_err(|e| StorageError::BackendError(format!("SSM list failed: {}", e)))?;

        let mut keys = Vec::new();
        for param in response.parameters.unwrap_or_default() {
            if let Some(name) = param.name {
                if let Some(key) = self.parameter_name_to_key(&name) {
                    keys.push(key);
                }
            }
        }

        Ok(keys)
    }

    async fn is_available(&self) -> bool {
        // Try to create a client and make a simple call
        self.get_client().await.is_ok()
    }

    fn name(&self) -> &'static str {
        "aws_ssm"
    }
}

#[cfg(not(feature = "aws-ssm"))]
#[async_trait]
impl StorageBackend for AwsSsmStorageBackend {
    async fn get(&self, _key: &StorageKey) -> Result<Option<String>, StorageError> {
        Err(StorageError::NotAvailable(
            "AWS SSM backend requires 'aws-ssm' feature".to_string(),
        ))
    }

    async fn set(&self, _key: &StorageKey, _value: &str) -> Result<(), StorageError> {
        Err(StorageError::NotAvailable(
            "AWS SSM backend requires 'aws-ssm' feature".to_string(),
        ))
    }

    async fn delete(&self, _key: &StorageKey) -> Result<(), StorageError> {
        Err(StorageError::NotAvailable(
            "AWS SSM backend requires 'aws-ssm' feature".to_string(),
        ))
    }

    async fn list(&self) -> Result<Vec<StorageKey>, StorageError> {
        Err(StorageError::NotAvailable(
            "AWS SSM backend requires 'aws-ssm' feature".to_string(),
        ))
    }

    async fn is_available(&self) -> bool {
        false
    }

    fn name(&self) -> &'static str {
        "aws_ssm"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_key_to_parameter_name() {
        let config = AwsSsmStorageConfig::default();
        let backend = AwsSsmStorageBackend::new(config).unwrap();

        let key = StorageKey::new("api-key", "anthropic", "default");
        let param_name = backend.key_to_parameter_name(&key);

        assert_eq!(param_name, "/tinyrobot/api-key/anthropic/default");
    }

    #[test]
    fn test_parameter_name_to_key() {
        let config = AwsSsmStorageConfig::default();
        let backend = AwsSsmStorageBackend::new(config).unwrap();

        let key = backend
            .parameter_name_to_key("/tinyrobot/api-key/anthropic/default")
            .unwrap();
        assert_eq!(key.kind, "api-key");
        assert_eq!(key.agent_id, "anthropic");
        assert_eq!(key.id, "default");
    }

    #[test]
    fn test_custom_separator() {
        let mut config = AwsSsmStorageConfig::default();
        config.separator = Some("_".to_string());
        let backend = AwsSsmStorageBackend::new(config).unwrap();

        let key = StorageKey::new("api-key", "anthropic", "default");
        let param_name = backend.key_to_parameter_name(&key);

        assert_eq!(param_name, "/tinyrobot_api-key_anthropic_default");
    }
}
