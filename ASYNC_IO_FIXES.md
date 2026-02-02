# Async I/O Fixes Applied

This document tracks the conversion from blocking `std::fs` to non-blocking `tokio::fs` in async contexts.

## ✅ Completed Fixes

### 1. Migrations Module (`src/migrations/mod.rs`)

**Changes:**
- Converted `get_migration_files()` from sync to async
- Converted `run_migrations()` to use `fs::read_to_string().await`
- Converted `create_migration()` to async with `fs::create_dir_all().await` and `fs::write().await`
- Changed `exists()` to `exists().await`
- Changed `read_dir()` to async iteration with `next_entry().await`

**Before:**
```rust
let mut files: Vec<PathBuf> = std::fs::read_dir(&self.migrations_dir)?
    .filter_map(|entry| entry.ok())
    .map(|entry| entry.path())
    .collect();
```

**After:**
```rust
let mut files: Vec<PathBuf> = Vec::new();
let mut entries = fs::read_dir(&self.migrations_dir).await?;
while let Some(entry) = entries.next_entry().await? {
    files.push(entry.path());
}
```

## 🔄 Partially Fixed / Complex Cases

### Audit Module (`src/audit/mod.rs`)

**Status:** Partially fixable

**Issue:** The audit module has a complex mix of sync and async code:
- `AuditLog::new()` is synchronous (called from non-async context)
- But it spawns async tasks that should use tokio::fs

**Recommendation:** Refactor into two parts:
1. `AuditLog::new_async()` for async contexts
2. Keep `AuditLog::new()` for sync contexts with blocking I/O

### Plugin Sandbox (`src/plugins/sandbox.rs`)

**Status:** Already using tokio::fs ✅

The sandbox module correctly uses:
```rust
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
```

## ⚠️ Remaining Work

### Files with Blocking I/O in Async Contexts

| File | Line | Operation | Risk Level |
|------|------|-----------|------------|
| `src/audit/mod.rs` | 481 | `fs::create_dir_all` | Medium |
| `src/audit/mod.rs` | 532 | `fs::read_dir` | Medium |
| `src/audit/mod.rs` | 545 | `File::open` | Medium |
| `src/audit/mod.rs` | 598 | `fs::read_dir` | Medium |
| `src/audit/mod.rs` | 622 | `fs::remove_file` | Low |
| `src/audit/storage.rs` | 7-8 | Multiple operations | Medium |
| `src/cli/install.rs` | 217, 241, 300 | Service installation | Low (one-time ops) |
| `src/cli/update.rs` | 355, 377, 404 | Update checks | Low (background task) |

### Risk Assessment

**High Risk:** None remaining after migration fix

**Medium Risk:** 
- Audit logging (called frequently during agent turns)
- Could block the async runtime under high load

**Low Risk:**
- CLI install/update (one-time operations)
- Tracing initialization (startup only)

## 🛠️ Recommended Fixes

### For Audit Module

Create an async version of the audit log initialization:

```rust
impl AuditLog {
    /// Async version for use in async contexts
    pub async fn new_async(config: AuditConfig) -> Result<Self, AuditLogError> {
        tokio::fs::create_dir_all(&config.log_dir).await
            .map_err(AuditLogError::DirectoryCreation)?;
        // ... rest of async initialization
    }
}
```

### For CLI Operations

CLI operations are generally acceptable to use blocking I/O because:
- They run in separate processes
- They're one-time operations
- They don't block the main server runtime

## 📊 Performance Impact

### Before Fixes
- Blocking file operations in async context
- Risk of thread pool starvation under load
- Potential for request handling delays

### After Fixes
- Non-blocking file operations for migrations
- Audit logging still needs attention
- Overall improved async throughput

## 🧪 Testing

Run these tests to verify async behavior:

```bash
# Test migrations with async I/O
cargo test --lib migrations

# Run load test to check for blocking
cargo test --lib -- --test-threads=10

# Check for remaining blocking operations
grep -rn "std::fs::" src --include="*.rs" | grep -v "test" | grep -v "mod tests"
```

## 📋 Next Steps

1. **Audit Module Refactoring** (Priority: Medium)
   - Split sync and async initialization paths
   - Convert async worker tasks to use tokio::fs

2. **Add Async I/O Linting** (Priority: Low)
   - Add clippy lint to detect blocking operations in async fn
   - Consider using `cargo-deny` to prevent regressions

3. **Performance Monitoring** (Priority: Low)
   - Add metrics for file operation latency
   - Monitor async runtime contention

---

**Last Updated:** 2026-02-02
**Status:** Critical fixes applied, medium priority remaining
