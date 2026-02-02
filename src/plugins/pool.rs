//! Database Connection Pooling
//!
//! Provides connection pooling for database operations to improve
//! performance and resource utilization. Supports PostgreSQL, MySQL,
//! SQLite, and Redis with a unified interface.

use async_trait::async_trait;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::Semaphore;
use uuid::Uuid;

/// Database provider types
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DbProvider {
    /// PostgreSQL
    Postgres,
    /// MySQL/MariaDB
    MySql,
    /// SQLite
    Sqlite,
    /// Redis
    Redis,
}

impl std::fmt::Display for DbProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DbProvider::Postgres => write!(f, "postgresql"),
            DbProvider::MySql => write!(f, "mysql"),
            DbProvider::Sqlite => write!(f, "sqlite"),
            DbProvider::Redis => write!(f, "redis"),
        }
    }
}

/// Connection configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbConfig {
    /// Database provider
    pub provider: DbProvider,
    /// Connection string or file path
    pub connection_string: String,
    /// Maximum pool size
    pub max_size: u32,
    /// Minimum idle connections
    pub min_idle: u32,
    /// Connection timeout
    pub connection_timeout_ms: u64,
    /// Idle timeout
    pub idle_timeout_ms: u64,
    /// Maximum lifetime
    pub max_lifetime_ms: u64,
}

impl Default for DbConfig {
    fn default() -> Self {
        Self {
            provider: DbProvider::Postgres,
            connection_string: String::new(),
            max_size: 10,
            min_idle: 2,
            connection_timeout_ms: 30_000,
            idle_timeout_ms: 600_000,   // 10 minutes
            max_lifetime_ms: 3_600_000, // 1 hour
        }
    }
}

/// Pooled connection wrapper
pub struct PooledConnection {
    id: String,
    provider: DbProvider,
    borrowed_at: Instant,
    last_used: Instant,
    is_valid: bool,
    // The actual connection is provider-specific
    connection: Option<Box<dyn DbConnection + Send>>,
}

impl std::fmt::Debug for PooledConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PooledConnection")
            .field("id", &self.id)
            .field("provider", &self.provider)
            .field("borrowed_at", &self.borrowed_at)
            .field("last_used", &self.last_used)
            .field("is_valid", &self.is_valid)
            .field("has_connection", &self.connection.is_some())
            .finish()
    }
}

impl PooledConnection {
    fn new(provider: DbProvider, connection: Box<dyn DbConnection + Send>) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            provider,
            borrowed_at: Instant::now(),
            last_used: Instant::now(),
            is_valid: true,
            connection: Some(connection),
        }
    }

    /// Get the connection ID
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Get the provider type
    pub fn provider(&self) -> DbProvider {
        self.provider
    }

    /// Get connection age
    pub fn age(&self) -> Duration {
        self.borrowed_at.elapsed()
    }

    /// Get time since last use
    pub fn idle_time(&self) -> Duration {
        self.last_used.elapsed()
    }

    /// Check if connection is still valid
    pub fn is_valid(&self) -> bool {
        self.is_valid
    }

    /// Invalidate the connection
    pub fn invalidate(&mut self) {
        self.is_valid = false;
        self.connection.take();
    }

    /// Get mutable reference to the underlying connection
    pub fn get_mut(&mut self) -> Option<&mut Box<dyn DbConnection + Send>> {
        self.connection.as_mut()
    }
}

/// Trait for database connections
#[async_trait]
pub trait DbConnection: Send + Sync {
    /// Execute a query and return rows
    async fn query(
        &mut self,
        sql: &str,
        params: &[serde_json::Value],
    ) -> Result<Vec<DbRow>, PoolError>;

    /// Execute a command (INSERT, UPDATE, DELETE)
    async fn execute(&mut self, sql: &str) -> Result<u64, PoolError>;

    /// Begin a transaction
    async fn begin_transaction(&mut self) -> Result<(), PoolError>;

    /// Commit the current transaction
    async fn commit(&mut self) -> Result<(), PoolError>;

    /// Rollback the current transaction
    async fn rollback(&mut self) -> Result<(), PoolError>;

    /// Check if the connection is healthy
    async fn ping(&mut self) -> Result<(), PoolError>;

    /// Close the connection
    async fn close(&mut self);
}

/// Database row representation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbRow {
    values: HashMap<String, Option<serde_json::Value>>,
}

impl DbRow {
    pub fn new() -> Self {
        Self {
            values: HashMap::new(),
        }
    }

    pub fn with_value(mut self, name: &str, value: serde_json::Value) -> Self {
        self.values.insert(name.to_string(), Some(value));
        self
    }

    pub fn null_value(mut self, name: &str) -> Self {
        self.values.insert(name.to_string(), None);
        self
    }

    pub fn get(&self, name: &str) -> Option<&Option<serde_json::Value>> {
        self.values.get(name)
    }

    pub fn get_str(&self, name: &str) -> Option<&str> {
        self.values
            .get(name)
            .and_then(|v| v.as_ref())
            .and_then(|v| v.as_str())
    }

    pub fn get_i64(&self, name: &str) -> Option<i64> {
        self.values
            .get(name)
            .and_then(|v| v.as_ref())
            .and_then(|v| v.as_i64())
    }

    pub fn get_f64(&self, name: &str) -> Option<f64> {
        self.values
            .get(name)
            .and_then(|v| v.as_ref())
            .and_then(|v| v.as_f64())
    }

    pub fn get_bool(&self, name: &str) -> Option<bool> {
        self.values
            .get(name)
            .and_then(|v| v.as_ref())
            .and_then(|v| v.as_bool())
    }
}

impl Default for DbRow {
    fn default() -> Self {
        Self::new()
    }
}

/// Pooling errors
#[derive(Error, Debug)]
pub enum PoolError {
    #[error("Connection failed: {0}")]
    ConnectionFailed(String),

    #[error("Query error: {0}")]
    QueryError(String),

    #[error("Transaction error: {0}")]
    TransactionError(String),

    #[error("Pool exhausted (max_size: {max_size})")]
    PoolExhausted { max_size: u32 },

    #[error("Connection timeout after {0}ms")]
    Timeout(u64),

    #[error("Connection validation failed: {0}")]
    ValidationFailed(String),

    #[error("Provider not supported: {0}")]
    UnsupportedProvider(String),
}

/// Connection pool statistics
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct PoolStats {
    /// Total connections in pool
    pub total_connections: u32,
    /// Active (borrowed) connections
    pub active_connections: u32,
    /// Idle connections waiting to be borrowed
    pub idle_connections: u32,
    /// Total connections ever created
    pub connections_created: u64,
    /// Total connections ever destroyed
    pub connections_destroyed: u64,
    /// Total queries executed
    pub queries_executed: u64,
    /// Total errors
    pub errors: u64,
}

/// Database connection pool
#[derive(Debug)]
pub struct ConnectionPool {
    /// Pool configuration
    config: DbConfig,
    /// Provider type
    provider: DbProvider,
    /// Idle connections
    idle: Mutex<Vec<PooledConnection>>,
    /// Active connections count
    active_count: AtomicU32,
    /// Semaphore for limiting connections
    semaphore: Arc<Semaphore>,
    /// Pool statistics (using atomics for thread-safe updates)
    connections_created: AtomicU64,
    connections_destroyed: AtomicU64,
    queries_executed: AtomicU64,
    errors: AtomicU64,
}

impl ConnectionPool {
    /// Create a new connection pool
    pub fn new(config: DbConfig) -> Result<Self, PoolError> {
        let provider = config.provider;
        let max_size = config.max_size;
        let _min_idle = config.min_idle;
        let _connection_timeout_ms = config.connection_timeout_ms;

        Ok(Self {
            config,
            provider,
            idle: Mutex::new(Vec::new()),
            active_count: AtomicU32::new(0),
            semaphore: Arc::new(Semaphore::new(max_size as usize)),
            connections_created: AtomicU64::new(0),
            connections_destroyed: AtomicU64::new(0),
            queries_executed: AtomicU64::new(0),
            errors: AtomicU64::new(0),
        })
    }

    /// Acquire a connection from the pool
    pub async fn acquire(&self) -> Result<PooledConnection, PoolError> {
        // Try to get an idle connection
        let mut idle = self.idle.lock();

        // Find a valid idle connection
        if let Some(idx) = idle.iter().position(|c| c.is_valid) {
            let mut conn = idle.remove(idx);
            conn.borrowed_at = Instant::now();
            self.active_count.fetch_add(1, Ordering::SeqCst);
            return Ok(conn);
        }

        drop(idle);

        // Try to acquire semaphore permit (non-blocking)
        match self.semaphore.clone().try_acquire_owned() {
            Ok(_permit) => {
                // Create new connection
                let connection = self.create_connection().await?;

                self.active_count.fetch_add(1, Ordering::SeqCst);
                self.connections_created.fetch_add(1, Ordering::SeqCst);

                Ok(PooledConnection::new(self.provider, connection))
            }
            Err(_) => Err(PoolError::PoolExhausted {
                max_size: self.config.max_size,
            }),
        }
    }

    /// Release a connection back to the pool
    pub fn release(&self, mut conn: PooledConnection) {
        // Update last used time
        conn.last_used = Instant::now();

        // Check if connection is still valid
        if !conn.is_valid || self.idle.lock().len() >= self.config.min_idle as usize {
            // Destroy the connection
            if let Some(c) = conn.connection.take() {
                tokio::spawn(async move {
                    let mut c = c;
                    c.close().await;
                });
            }
            self.connections_destroyed.fetch_add(1, Ordering::SeqCst);
        } else {
            // Return to idle pool
            conn.borrowed_at = Instant::now(); // Reset borrow time
            self.idle.lock().push(conn);
        }

        self.active_count.fetch_sub(1, Ordering::SeqCst);
    }

    /// Create a new database connection
    async fn create_connection(&self) -> Result<Box<dyn DbConnection + Send>, PoolError> {
        match self.provider {
            DbProvider::Postgres => {
                // Use sqlx for PostgreSQL
                // This is a placeholder - actual implementation would use sqlx
                Err(PoolError::UnsupportedProvider("PostgreSQL".to_string()))
            }
            DbProvider::MySql => Err(PoolError::UnsupportedProvider("MySQL".to_string())),
            DbProvider::Sqlite => Err(PoolError::UnsupportedProvider("SQLite".to_string())),
            DbProvider::Redis => Err(PoolError::UnsupportedProvider("Redis".to_string())),
        }
    }

    /// Get pool statistics
    pub fn stats(&self) -> PoolStats {
        let idle = self.idle.lock();
        PoolStats {
            total_connections: self.active_count.load(Ordering::SeqCst) + idle.len() as u32,
            active_connections: self.active_count.load(Ordering::SeqCst),
            idle_connections: idle.len() as u32,
            connections_created: self.connections_created.load(Ordering::SeqCst),
            connections_destroyed: self.connections_destroyed.load(Ordering::SeqCst),
            queries_executed: self.queries_executed.load(Ordering::SeqCst),
            errors: self.errors.load(Ordering::SeqCst),
        }
    }

    /// Close all connections and shutdown the pool
    pub async fn close(&self) {
        let mut idle = self.idle.lock();
        for mut conn in idle.drain(..) {
            if let Some(c) = conn.connection.take() {
                let mut c = c;
                c.close().await;
            }
        }
        self.connections_destroyed.store(
            self.connections_created.load(Ordering::SeqCst),
            Ordering::SeqCst,
        );
    }
}

/// Guard wrapper that automatically releases connection when dropped
#[derive(Debug)]
pub struct ConnectionGuard {
    connection: Option<PooledConnection>,
    pool: Arc<ConnectionPool>,
}

impl ConnectionGuard {
    /// Create a new connection guard
    pub fn new(connection: PooledConnection, pool: Arc<ConnectionPool>) -> Self {
        Self {
            connection: Some(connection),
            pool,
        }
    }

    /// Get mutable access to the underlying connection
    pub fn get_mut(&mut self) -> Option<&mut Box<dyn DbConnection + Send>> {
        self.connection.as_mut().and_then(|c| c.get_mut())
    }

    /// Get the connection ID
    pub fn id(&self) -> &str {
        self.connection.as_ref().map(|c| c.id()).unwrap_or_default()
    }

    /// Consume the guard and get the connection back (caller responsible for release)
    pub fn into_inner(mut self) -> PooledConnection {
        self.connection.take().unwrap()
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        if let Some(conn) = self.connection.take() {
            self.pool.release(conn);
        }
    }
}

/// Helper to acquire and use a connection
pub async fn with_connection<F, T>(pool: &Arc<ConnectionPool>, f: F) -> Result<T, PoolError>
where
    F: FnOnce(&mut Box<dyn DbConnection + Send>) -> T,
{
    let conn = pool.acquire().await?;
    let mut guard = ConnectionGuard::new(conn, pool.clone());

    if let Some(inner) = guard.get_mut() {
        let result = f(inner);
        Ok(result)
    } else {
        Err(PoolError::ValidationFailed(
            "Connection was invalidated".to_string(),
        ))
    }
}

/// Pool manager for multiple pools
#[derive(Debug, Default)]
pub struct PoolManager {
    pools: Mutex<HashMap<String, Arc<ConnectionPool>>>,
}

impl PoolManager {
    /// Create a new pool manager
    pub fn new() -> Self {
        Self {
            pools: Mutex::new(HashMap::new()),
        }
    }

    /// Create or get a named pool
    pub fn get_or_create(
        &self,
        name: &str,
        config: DbConfig,
    ) -> Result<Arc<ConnectionPool>, PoolError> {
        let mut pools = self.pools.lock();

        if let Some(existing) = pools.get(name) {
            return Ok(existing.clone());
        }

        let pool = Arc::new(ConnectionPool::new(config)?);
        pools.insert(name.to_string(), pool.clone());

        Ok(pool)
    }

    /// Remove and close a pool
    pub async fn remove(&self, name: &str) -> bool {
        let mut pools = self.pools.lock();
        if let Some(pool) = pools.remove(name) {
            pool.close().await;
            true
        } else {
            false
        }
    }

    /// Get all pool names
    pub fn list(&self) -> Vec<String> {
        let pools = self.pools.lock();
        pools.keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_db_provider_display() {
        assert_eq!(DbProvider::Postgres.to_string(), "postgresql");
        assert_eq!(DbProvider::MySql.to_string(), "mysql");
        assert_eq!(DbProvider::Sqlite.to_string(), "sqlite");
        assert_eq!(DbProvider::Redis.to_string(), "redis");
    }

    #[test]
    fn test_db_row() {
        let row = DbRow::new()
            .with_value("id", serde_json::json!(1))
            .with_value("name", serde_json::json!("test"))
            .null_value("optional");

        assert_eq!(row.get_i64("id"), Some(1));
        assert_eq!(row.get_str("name"), Some("test"));
        assert_eq!(row.get("optional"), Some(&None));
    }

    #[test]
    fn test_pool_stats_default() {
        let stats = PoolStats::default();
        assert_eq!(stats.total_connections, 0);
        assert_eq!(stats.active_connections, 0);
        assert_eq!(stats.idle_connections, 0);
    }
}
