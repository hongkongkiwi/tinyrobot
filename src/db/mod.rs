//! Database Connector Tools
//!
//! Provides database connectivity and query tools for:
//! - SQLite (built-in)
//! - PostgreSQL
//! - MySQL/MariaDB
//! - Redis (key-value)
//!
//! This module provides the native tool interfaces. WASM plugins can use
//! the plugin host functions for database access.

use serde::{Deserialize, Serialize};
use sqlx::{Column, Row};
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tracing::{debug, error, info};

/// Database type
#[derive(Debug, Clone, Serialize, Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseType {
    /// SQLite database
    Sqlite,
    /// PostgreSQL database
    Postgresql,
    /// MySQL/MariaDB
    Mysql,
    /// Redis key-value store
    Redis,
    /// MongoDB
    Mongo,
}

/// Database configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseConfig {
    /// Database type
    pub db_type: DatabaseType,
    /// Connection URL
    pub connection_url: String,
    /// Maximum connections
    pub max_connections: u32,
    /// Connection timeout (seconds)
    pub connection_timeout_secs: u64,
    /// Idle timeout (seconds)
    pub idle_timeout_secs: u64,
    /// Enable SSL/TLS
    pub tls: bool,
}

/// Query result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryResult {
    /// Rows returned
    pub rows: Vec<HashMap<String, serde_json::Value>>,
    /// Number of rows affected
    pub rows_affected: u64,
    /// Last insert ID (if applicable)
    pub last_insert_id: Option<i64>,
    /// Execution time (ms)
    pub execution_time_ms: u64,
}

/// Query parameter
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryParam {
    /// Parameter name (for named params) or position (for positional)
    pub name: String,
    /// Parameter value
    pub value: serde_json::Value,
    /// Parameter type hint
    #[serde(default)]
    pub param_type: Option<String>,
}

/// Prepared statement
#[derive(Debug)]
pub struct PreparedStatement {
    /// SQL query
    pub query: String,
    /// Parameters
    pub params: Vec<QueryParam>,
}

/// Database driver interface
#[async_trait::async_trait]
pub trait DatabaseDriver: Send + Sync {
    /// Connect to database
    async fn connect(
        &self,
        config: &DatabaseConfig,
    ) -> Result<Box<dyn DatabaseConnection>, DatabaseError>;

    /// Test connection
    async fn test_connection(&self, config: &DatabaseConfig) -> Result<(), DatabaseError>;
}

/// Database connection interface
#[async_trait::async_trait]
pub trait DatabaseConnection: Send + Sync {
    /// Execute query returning results
    async fn query(
        &self,
        sql: &str,
        params: Option<Vec<QueryParam>>,
    ) -> Result<QueryResult, DatabaseError>;

    /// Execute query without results (INSERT, UPDATE, DELETE)
    async fn execute(
        &self,
        sql: &str,
        params: Option<Vec<QueryParam>>,
    ) -> Result<QueryResult, DatabaseError>;

    /// Begin transaction
    async fn begin_transaction(&self) -> Result<(), DatabaseError>;

    /// Commit transaction
    async fn commit(&self) -> Result<(), DatabaseError>;

    /// Rollback transaction
    async fn rollback(&self) -> Result<(), DatabaseError>;

    /// Check if in transaction
    fn is_in_transaction(&self) -> bool;

    /// Close connection
    async fn close(&self);
}

/// Database error types
#[derive(Debug, thiserror::Error)]
pub enum DatabaseError {
    #[error("Connection failed: {0}")]
    Connection(String),

    #[error("Query error: {0}")]
    Query(String),

    #[error("Transaction error: {0}")]
    Transaction(String),

    #[error("Schema error: {0}")]
    Schema(String),

    #[error("Timeout: {0}")]
    Timeout(String),

    #[error("Constraint violation: {0}")]
    Constraint(String),

    #[error("Driver not available: {0}")]
    DriverNotAvailable(String),
}

/// Database manager
pub struct DatabaseManager {
    /// Registered connections
    connections: RwLock<HashMap<String, Arc<dyn DatabaseConnection>>>,
    /// Driver registry
    drivers: RwLock<HashMap<DatabaseType, Box<dyn DatabaseDriver>>>,
}

impl std::fmt::Debug for DatabaseManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DatabaseManager").finish_non_exhaustive()
    }
}

impl DatabaseManager {
    /// Create a new database manager
    pub fn new() -> Arc<Self> {
        let manager = Arc::new(Self {
            connections: RwLock::new(HashMap::new()),
            drivers: RwLock::new(HashMap::new()),
        });

        // Register built-in drivers
        let this = Arc::clone(&manager);
        tokio::spawn(async move {
            this.register_driver(DatabaseType::Sqlite, Box::new(SqliteDriver))
                .await;
        });

        manager
    }

    /// Register a driver
    pub async fn register_driver(&self, db_type: DatabaseType, driver: Box<dyn DatabaseDriver>) {
        let mut drivers = self.drivers.write().await;
        drivers.insert(db_type, driver);
    }

    /// Register a connection
    pub async fn register_connection(&self, name: &str, connection: Arc<dyn DatabaseConnection>) {
        let mut connections = self.connections.write().await;
        connections.insert(name.to_string(), connection);
    }

    /// Get a connection
    pub async fn get_connection(&self, name: &str) -> Option<Arc<dyn DatabaseConnection>> {
        self.connections.read().await.get(name).cloned()
    }

    /// List connections
    pub async fn list_connections(&self) -> Vec<String> {
        self.connections.read().await.keys().cloned().collect()
    }

    /// Close all connections
    pub async fn close_all(&self) {
        let connections = self.connections.read().await.clone();
        for (_, conn) in connections {
            conn.close().await;
        }
        let mut connections = self.connections.write().await;
        connections.clear();
    }
}

/// SQLite driver (built-in)
#[derive(Debug)]
pub struct SqliteDriver;

#[async_trait::async_trait]
impl DatabaseDriver for SqliteDriver {
    async fn connect(
        &self,
        config: &DatabaseConfig,
    ) -> Result<Box<dyn DatabaseConnection>, DatabaseError> {
        let options = sqlx::sqlite::SqliteConnectOptions::from_str(&config.connection_url)
            .map_err(|e| DatabaseError::Connection(e.to_string()))?
            .busy_timeout(Duration::from_secs(config.connection_timeout_secs));

        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(config.max_connections)
            .idle_timeout(Duration::from_secs(config.idle_timeout_secs))
            .connect_with(options)
            .await
            .map_err(|e| DatabaseError::Connection(e.to_string()))?;

        Ok(Box::new(SqliteConnection { pool }))
    }

    async fn test_connection(&self, config: &DatabaseConfig) -> Result<(), DatabaseError> {
        let options = sqlx::sqlite::SqliteConnectOptions::from_str(&config.connection_url)
            .map_err(|e| DatabaseError::Connection(e.to_string()))?
            .busy_timeout(Duration::from_secs(5));

        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .map_err(|e| DatabaseError::Connection(e.to_string()))?;

        sqlx::query("SELECT 1")
            .execute(&pool)
            .await
            .map_err(|e| DatabaseError::Connection(e.to_string()))?;

        pool.close().await;
        Ok(())
    }
}

/// SQLite connection wrapper
#[derive(Debug)]
pub struct SqliteConnection {
    pool: sqlx::sqlite::SqlitePool,
}

#[async_trait::async_trait]
impl DatabaseConnection for SqliteConnection {
    async fn query(
        &self,
        sql: &str,
        params: Option<Vec<QueryParam>>,
    ) -> Result<QueryResult, DatabaseError> {
        let start = std::time::Instant::now();

        let mut query = sqlx::query(sql);

        if let Some(params) = params {
            for param in params {
                match param.value {
                    serde_json::Value::String(s) => query = query.bind(s),
                    serde_json::Value::Number(n) => {
                        if let Some(i) = n.as_i64() {
                            query = query.bind(i);
                        } else if let Some(f) = n.as_f64() {
                            query = query.bind(f);
                        } else {
                            query = query.bind(n.to_string());
                        }
                    }
                    serde_json::Value::Bool(b) => query = query.bind(b),
                    serde_json::Value::Null => query = query.bind::<Option<String>>(None),
                    _ => query = query.bind(param.value.to_string()),
                };
            }
        }

        let rows = query
            .fetch_all(&self.pool)
            .await
            .map_err(|e| DatabaseError::Query(e.to_string()))?;

        let mut result_rows = Vec::new();
        for row in &rows {
            let mut row_map = HashMap::new();
            for (i, col) in row.columns().iter().enumerate() {
                let value: Option<serde_json::Value> = row.try_get(i).ok();
                if let Some(v) = value {
                    row_map.insert(col.name().to_string(), v);
                }
            }
            result_rows.push(row_map);
        }

        Ok(QueryResult {
            rows: result_rows,
            rows_affected: 0,
            last_insert_id: None,
            execution_time_ms: start.elapsed().as_millis() as u64,
        })
    }

    async fn execute(
        &self,
        sql: &str,
        params: Option<Vec<QueryParam>>,
    ) -> Result<QueryResult, DatabaseError> {
        let start = std::time::Instant::now();

        let mut query = sqlx::query(sql);

        if let Some(params) = params {
            for param in params {
                match param.value {
                    serde_json::Value::String(s) => query = query.bind(s),
                    serde_json::Value::Number(n) => {
                        if let Some(i) = n.as_i64() {
                            query = query.bind(i);
                        } else if let Some(f) = n.as_f64() {
                            query = query.bind(f);
                        } else {
                            query = query.bind(n.to_string());
                        }
                    }
                    serde_json::Value::Bool(b) => query = query.bind(b),
                    serde_json::Value::Null => query = query.bind::<Option<String>>(None),
                    _ => query = query.bind(param.value.to_string()),
                };
            }
        }

        let result = query
            .execute(&self.pool)
            .await
            .map_err(|e| DatabaseError::Query(e.to_string()))?;

        Ok(QueryResult {
            rows: Vec::new(),
            rows_affected: result.rows_affected(),
            last_insert_id: result.last_insert_rowid().try_into().ok(),
            execution_time_ms: start.elapsed().as_millis() as u64,
        })
    }

    async fn begin_transaction(&self) -> Result<(), DatabaseError> {
        sqlx::query("BEGIN TRANSACTION")
            .execute(&self.pool)
            .await
            .map_err(|e| DatabaseError::Transaction(e.to_string()))?;
        Ok(())
    }

    async fn commit(&self) -> Result<(), DatabaseError> {
        sqlx::query("COMMIT")
            .execute(&self.pool)
            .await
            .map_err(|e| DatabaseError::Transaction(e.to_string()))?;
        Ok(())
    }

    async fn rollback(&self) -> Result<(), DatabaseError> {
        sqlx::query("ROLLBACK")
            .execute(&self.pool)
            .await
            .map_err(|e| DatabaseError::Transaction(e.to_string()))?;
        Ok(())
    }

    fn is_in_transaction(&self) -> bool {
        false // Would need transaction state tracking
    }

    async fn close(&self) {
        self.pool.close().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_database_config() {
        let config = DatabaseConfig {
            db_type: DatabaseType::Sqlite,
            connection_url: "sqlite://test.db".to_string(),
            max_connections: 5,
            connection_timeout_secs: 30,
            idle_timeout_secs: 300,
            tls: false,
        };
        assert_eq!(config.db_type, DatabaseType::Sqlite);
    }

    #[test]
    fn test_query_result_serialization() {
        let result = QueryResult {
            rows: vec![HashMap::from([(
                "name".to_string(),
                serde_json::json!("test"),
            )])],
            rows_affected: 1,
            last_insert_id: Some(1),
            execution_time_ms: 10,
        };
        let json = serde_json::to_string(&result).unwrap();
        assert!(json.contains("test"));
    }
}
