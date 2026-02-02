//! Database Connector Tools
//!
//! Provides native database connectivity tools for PostgreSQL and Redis.

use crate::tools::{Tool, ToolError, ToolOutput};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{pool::PoolOptions, Column, Pool, Postgres, Row};
use std::sync::Arc;

/// Database configuration
#[derive(Debug, Clone, Default)]
pub struct DatabaseConfig {
    pub postgres: Option<PostgresConfig>,
    pub redis: Option<RedisConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostgresConfig {
    pub host: String,
    pub port: u16,
    pub database: String,
    pub username: String,
    pub password: String,
    pub ssl_mode: Option<String>,
    pub max_connections: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedisConfig {
    pub host: String,
    pub port: u16,
    pub password: Option<String>,
    pub db: Option<u32>,
    pub key_prefix: Option<String>,
}

/// PostgreSQL Query Tool
pub struct PostgresQueryTool {
    pool: Arc<Pool<Postgres>>,
}

impl PostgresQueryTool {
    pub async fn new(config: &PostgresConfig) -> Result<Self, ToolError> {
        let connection_string = format!(
            "postgresql://{}:{}@{}:{}/{}",
            config.username, config.password, config.host, config.port, config.database
        );

        let pool = PoolOptions::new()
            .max_connections(config.max_connections.unwrap_or(10))
            .connect(&connection_string)
            .await
            .map_err(|e| {
                ToolError::ExecutionError(format!("PostgreSQL connection failed: {}", e))
            })?;

        Ok(Self {
            pool: Arc::new(pool),
        })
    }
}

#[async_trait]
impl Tool for PostgresQueryTool {
    fn name(&self) -> &str {
        "postgres_query"
    }

    fn description(&self) -> &str {
        "Execute SQL queries on PostgreSQL database. Supports SELECT, INSERT, UPDATE, DELETE."
    }

    fn category(&self) -> Option<&str> {
        Some("database")
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "SQL query to execute"
                },
                "params": {
                    "type": "array",
                    "description": "Query parameters",
                    "items": {}
                }
            },
            "required": ["query"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let query = params
                .get("query")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("query required".to_string()))?;

            let pool = &*self.pool;

            // Check if it's a SELECT query
            let is_select = query.trim_start().to_uppercase().starts_with("SELECT");

            if is_select {
                let rows = sqlx::query(query)
                    .fetch_all(pool)
                    .await
                    .map_err(|e| ToolError::ExecutionError(format!("Query failed: {}", e)))?;

                let results: Vec<serde_json::Value> = rows
                    .iter()
                    .map(|row| {
                        let mut map = serde_json::Map::new();
                        let columns = row.columns();
                        for i in 0..columns.len() {
                            let column_name = columns[i].name();
                            // Use try_get with type inference
                            let value: Result<serde_json::Value, _> = row.try_get(i);
                            if let Ok(v) = value {
                                map.insert(column_name.to_string(), v);
                            }
                        }
                        serde_json::Value::Object(map)
                    })
                    .collect();

                let result = json!({
                    "rows": results,
                    "row_count": results.len()
                });
                Ok(ToolOutput::success(result.to_string()))
            } else {
                let result = sqlx::query(query)
                    .execute(pool)
                    .await
                    .map_err(|e| ToolError::ExecutionError(format!("Execute failed: {}", e)))?;

                let output = json!({
                    "rows_affected": result.rows_affected()
                });
                Ok(ToolOutput::success(output.to_string()))
            }
        })
    }
}

/// Redis Operations Tool
pub struct RedisTool {
    client: Arc<redis::Client>,
    prefix: String,
}

impl RedisTool {
    pub fn new(config: &RedisConfig) -> Result<Self, ToolError> {
        let client = redis::Client::open(format!("redis://{}:{}/", config.host, config.port))
            .map_err(|e| ToolError::ExecutionError(format!("Redis connection failed: {}", e)))?;

        let mut conn = client
            .get_connection()
            .map_err(|e| ToolError::ExecutionError(format!("Redis connect: {}", e)))?;

        if let Some(password) = &config.password {
            redis::cmd("AUTH")
                .arg(password)
                .query::<()>(&mut conn)
                .map_err(|e| ToolError::ExecutionError(format!("Redis auth: {}", e)))?;
        }

        if let Some(db) = config.db {
            redis::cmd("SELECT")
                .arg(db)
                .query::<()>(&mut conn)
                .map_err(|e| ToolError::ExecutionError(format!("Redis select: {}", e)))?;
        }

        Ok(Self {
            client: Arc::new(client),
            prefix: config.key_prefix.clone().unwrap_or_default(),
        })
    }

    fn prefixed_key(&self, key: &str) -> String {
        if self.prefix.is_empty() {
            key.to_string()
        } else {
            format!("{}:{}", self.prefix, key)
        }
    }
}

#[async_trait]
impl Tool for RedisTool {
    fn name(&self) -> &str {
        "redis"
    }

    fn description(&self) -> &str {
        "Perform Redis operations: GET, SET, DEL, EXISTS, KEYS, INCR, etc."
    }

    fn category(&self) -> Option<&str> {
        Some("database")
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "operation": {
                    "type": "string",
                    "description": "Redis operation",
                    "enum": ["get", "set", "del", "exists", "keys", "incr", "decr", "hget", "hset", "lpush", "rpush", "lrange", "smembers", "sadd"]
                },
                "key": {
                    "type": "string",
                    "description": "Redis key"
                },
                "value": {
                    "type": "string",
                    "description": "Value for SET, HSET, LPUSH, RPUSH, SADD"
                },
                "field": {
                    "type": "string",
                    "description": "Field for HGET, HSET"
                },
                "ttl": {
                    "type": "integer",
                    "description": "TTL in seconds for SET"
                }
            },
            "required": ["operation", "key"]
        })
    }

    fn requires_approval(&self) -> bool {
        true
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> crate::tools::BoxFuture<'_, crate::tools::Result<ToolOutput>> {
        Box::pin(async move {
            let operation = params
                .get("operation")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("operation required".to_string()))?;

            let key = self.prefixed_key(
                params
                    .get("key")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| ToolError::InvalidParameters("key required".to_string()))?,
            );

            let mut conn = self
                .client
                .get_connection()
                .map_err(|e| ToolError::ExecutionError(format!("Redis connection: {}", e)))?;

            let result = match operation {
                "get" => {
                    let value: Option<String> = redis::cmd("GET")
                        .arg(&key)
                        .query(&mut conn)
                        .map_err(|e| ToolError::ExecutionError(format!("Redis GET: {}", e)))?;
                    json!({ "value": value })
                }
                "set" => {
                    let value = params
                        .get("value")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| {
                            ToolError::InvalidParameters("value required".to_string())
                        })?;

                    let ttl = params.get("ttl").and_then(|v| v.as_u64());

                    let _: () = if let Some(t) = ttl {
                        redis::cmd("SETEX")
                            .arg(&key)
                            .arg(t)
                            .arg(value)
                            .query(&mut conn)
                            .map_err(|e| ToolError::ExecutionError(format!("Redis SETEX: {}", e)))?
                    } else {
                        redis::cmd("SET")
                            .arg(&key)
                            .arg(value)
                            .query(&mut conn)
                            .map_err(|e| ToolError::ExecutionError(format!("Redis SET: {}", e)))?
                    };
                    json!({ "status": "ok" })
                }
                "del" => {
                    let keys: Vec<String> = params
                        .get("key")
                        .and_then(|v| v.as_str())
                        .map(|k| vec![self.prefixed_key(k)])
                        .unwrap_or_default();
                    let deleted: u32 = redis::cmd("DEL")
                        .arg(&keys[..])
                        .query(&mut conn)
                        .map_err(|e| ToolError::ExecutionError(format!("Redis DEL: {}", e)))?;
                    json!({ "deleted": deleted })
                }
                "exists" => {
                    let exists: bool = redis::cmd("EXISTS")
                        .arg(&key)
                        .query(&mut conn)
                        .map_err(|e| ToolError::ExecutionError(format!("Redis EXISTS: {}", e)))?;
                    json!({ "exists": exists })
                }
                "keys" => {
                    let pattern = params.get("key").and_then(|v| v.as_str()).unwrap_or("*");
                    let keys: Vec<String> = redis::cmd("KEYS")
                        .arg(pattern)
                        .query(&mut conn)
                        .map_err(|e| ToolError::ExecutionError(format!("Redis KEYS: {}", e)))?;
                    json!({ "keys": keys })
                }
                "incr" => {
                    let value: i64 = redis::cmd("INCR")
                        .arg(&key)
                        .query(&mut conn)
                        .map_err(|e| ToolError::ExecutionError(format!("Redis INCR: {}", e)))?;
                    json!({ "value": value })
                }
                "decr" => {
                    let value: i64 = redis::cmd("DECR")
                        .arg(&key)
                        .query(&mut conn)
                        .map_err(|e| ToolError::ExecutionError(format!("Redis DECR: {}", e)))?;
                    json!({ "value": value })
                }
                _ => {
                    return Err(ToolError::ExecutionError(format!(
                        "Unknown operation: {}",
                        operation
                    )))
                }
            };

            Ok(ToolOutput::success(result.to_string()))
        })
    }
}
