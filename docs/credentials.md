# Credential Storage

Tinyrobot provides a secure, pluggable credential storage system with multiple backend options. This document describes the available storage backends, their configuration, and security features.

## Overview

The credential storage system is designed with security and isolation in mind:

- **Plugin Isolation**: Plugins can only access their own credentials
- **Encryption**: Credentials are encrypted at rest
- **Audit Logging**: All credential access is logged
- **Rate Limiting**: Prevents credential brute-forcing

```
┌─────────────────────────────────────────────────────────────────┐
│                    Tinyrobot Credential Store                    │
│  ┌─────────────────────────────────────────────────────────────┐│
│  │  Credential Index (metadata, key tracking)                  ││
│  └─────────────────────────────────────────────────────────────┘│
│                            │                                     │
│  ┌────────────┐  ┌────────────┐  ┌────────────┐  ┌────────────┐ │
│  │   File     │  │  Memory    │  │  AWS SSM   │  │    Pass    │ │
│  │  Backend   │  │  Backend   │  │  Backend   │  │  Backend   │ │
│  └────────────┘  └────────────┘  └────────────┘  └────────────┘ │
│                                                                  │
│  ┌────────────┐  ┌────────────┐  ┌────────────┐                │
│  │KeepassXC   │  │  Secret    │  │  Keychain  │                │
│  │  Backend   │  │  Service   │  │  Backend   │                │
│  └────────────┘  └────────────┘  └────────────┘                │
└─────────────────────────────────────────────────────────────────┘
```

## Credential Key Format

All credentials use a standardized key format:

```
kind:<agentId>:<id>
```

Examples:
- `auth-profile:main:anthropic:default` - Anthropic API key
- `gateway:token:default` - Gateway auth token
- `plugin:my-plugin:api-key` - Plugin-specific credential

### Plugin Credentials

Plugin credentials are automatically namespaced:
- Key format: `plugin:<plugin-id>:<kind>:<id>`
- Plugins cannot access other plugins' credentials
- Rate limited: 10 writes/minute per plugin
- Quota: 100 credentials per plugin

## Storage Backends

### 1. File Backend (Default on Linux)

Encrypted file-based storage for credentials.

**Configuration:**
```json5
{
  "credentials": {
    "backend": "file",
    "path": "${STATE_DIR}/credentials",
    "encryptionKey": "${CREDENTIALS_KEY}"
  }
}
```

**Environment Variables:**
- `CREDENTIALS_KEY` - Encryption key for credentials

**Features:**
| Feature | Status |
|---------|--------|
| Encryption at rest | Supported (AES-256-GCM) |
| File locking | Supported |
| Corrupted index recovery | Automatic |
| Backup on corruption | Automatic (renamed) |

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Via env-only mode |
| Linux | Supported | Primary backend |
| Windows | Supported | Via env-only mode |

---

### 2. Memory Backend (Testing)

In-memory storage for testing and development.

**Configuration:**
```json5
{
  "credentials": {
    "backend": "memory",
    "persistent": false
  }
}
```

**Features:**
| Feature | Status |
|---------|--------|
| Encryption | Not supported |
| Persistence | Optional |
| Speed | Fastest |

**Use Cases:**
- Unit testing
- Integration testing
- Development without keychain

---

### 3. AWS Systems Manager (SSM) Parameter Store

Cloud-based secret storage for AWS deployments.

**Configuration:**
```json5
{
  "credentials": {
    "backend": "aws_ssm",
    "region": "us-east-1",
    "withDecryption": true,
    "pathPrefix": "/tinyrobot/"
  }
}
```

**Environment Variables:**
- `AWS_ACCESS_KEY_ID` - AWS access key
- `AWS_SECRET_ACCESS_KEY` - AWS secret key
- `AWS_REGION` - AWS region

**Features:**
| Feature | Status |
|---------|--------|
| Encryption | AWS-managed keys |
| IAM integration | Supported |
| Versioning | Supported |
| Rotation | Supported |

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | With AWS credentials |
| Linux | Supported | Primary for AWS |
| Windows | Supported | With AWS credentials |

---

### 4. Pass Backend (Linux)

Password manager integration using `pass`.

**Configuration:**
```json5
{
  "credentials": {
    "backend": "pass",
    "passwordStore": "~/.password-store",
    "gpgId": "your-gpg-id@example.com"
  }
}
```

**Prerequisites:**
```bash
# Install pass
apt install pass

# Initialize password store
pass init "your-gpg-id@example.com"

# Add a credential
pass insert tinyrobot/main/token
```

**Features:**
| Feature | Status |
|---------|--------|
| GPG encryption | Required |
| Version control | Git integration |
| Browser integration | Optional |

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | With GPG suite |
| Linux | Supported | Primary backend |
| Windows | Not Supported | No native pass |

---

### 5. KeePassXC Backend

Local encrypted database for credentials.

**Configuration:**
```json5
{
  "credentials": {
    "backend": "keepassxc",
    "databasePath": "${STATE_DIR}/credentials.kdbx",
    "password": "${KEEPASSXC_PASSWORD}",
    "keyFile": "${STATE_DIR}/credentials.key"
  }
}
```

**Features:**
| Feature | Status |
|---------|--------|
| Encryption | AES-KDF |
| Key files | Supported |
| YubiKey | Supported |

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Full support |
| Linux | Supported | Full support |
| Windows | Supported | Full support |

---

### 6. Secret Service Backend (Linux)

Linux secret service API (GNOME Keyring, KWallet).

**Configuration:**
```json5
{
  "credentials": {
    "backend": "secret_service",
    "collection": "default",
    "serviceName": "tinyrobot"
  }
}
```

**Features:**
| Feature | Status |
|---------|--------|
| GNOME Keyring | Supported |
| KWallet | Supported |
| D-Bus integration | Required |

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Not Supported | No secret service |
| Linux | Supported | Desktop environments |
| Windows | Not Supported | No secret service |

---

### 7. macOS Keychain

Native macOS credential storage.

**Configuration:**
```json5
{
  "credentials": {
    "backend": "keychain",
    "serviceName": "com.tinyrobot.credentials",
    "accessGroup": "com.tinyrobot.shared"
  }
}
```

**Features:**
| Feature | Status |
|---------|--------|
| Touch ID | Optional |
| iCloud Keychain | Supported |
| Access groups | Supported |

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Supported | Primary backend |
| Linux | Not Supported | No Keychain |
| Windows | Not Supported | No Keychain |

---

### 8. Windows Credential Manager

Native Windows credential storage.

**Configuration:**
```json5
{
  "credentials": {
    "backend": "wincred",
    "targetName": "tinyrobot",
    "persistType": "local_machine"
  }
}
```

**Features:**
| Feature | Status |
|---------|--------|
| Domain credentials | Supported |
| Enterprise integration | Supported |
| Credential roaming | Optional |

**Platform Support:**
| OS | Status | Notes |
|----|--------|-------|
| macOS | Not Supported | No wincred |
| Linux | Not Supported | No wincred |
| Windows | Supported | Primary backend |

---

## Security Features

### Credential Encryption

All credentials are encrypted using AES-256-GCM:

```
┌─────────────────────────────────────────────────────────────┐
│                    Credential Encryption                     │
│  ┌─────────────────────────────────────────────────────────┐│
│  │  Plaintext Credential                                    ││
│  └────────────────────────┬────────────────────────────────┘│
│                           │ Encrypt (AES-256-GCM)           │
│  ┌────────────────────────┴────────────────────────────────┐│
│  │  Encrypted: [IV][Ciphertext][Auth Tag]                  ││
│  └────────────────────────┬────────────────────────────────┘│
│                           │ Store                           │
│  ┌────────────────────────┴────────────────────────────────┐│
│  │  Credential Store (encrypted at rest)                   ││
│  └─────────────────────────────────────────────────────────┘│
└─────────────────────────────────────────────────────────────┘
```

### Read-Write-Verify Pattern

All credential writes use a read-write-verify pattern for atomicity:

1. Read current value (if exists)
2. Write new value with retry
3. Verify write succeeded
4. If verification fails, attempt rollback

### Credential Isolation

```
┌─────────────────────────────────────────────────────────────┐
│                    Plugin Isolation                          │
│                                                              │
│  Plugin A              Plugin B              Plugin C        │
│  ┌─────────┐           ┌─────────┐           ┌─────────┐   │
│  │creds:   │           │creds:   │           │creds:   │   │
│  │token    │           │token    │           │token    │   │
│  │api-key  │           │api-key  │           │api-key  │   │
│  └────┬────┘           └────┬────┘           └────┬────┘   │
│       │                     │                     │        │
│       └─────────────────────┼─────────────────────┘        │
│                             ▼                               │
│              ┌───────────────────────────────┐              │
│              │   Credential Key Format       │              │
│              │   plugin:<plugin-id>:...      │              │
│              └───────────────────────────────┘              │
└─────────────────────────────────────────────────────────────┘
```

### SSRF Protection

For HTTP-based credential backends:

| Range | Blocked |
|-------|---------|
| 10.0.0.0/8 | Private network |
| 172.16.0.0/12 | Private network |
| 192.168.0.0/16 | Private network |
| 169.254.0.0/16 | Link-local |
| 127.0.0.0/8 | Localhost |
| ::1 | IPv6 localhost |
| fc00::/7 | IPv6 private |
| fe80::/10 | IPv6 link-local |
| 169.254.169.254 | Cloud metadata |
| fd00:ec2::254 | AWS metadata |

---

## API Reference

### Credential Operations

#### Get Credential

```rust
let credential = store.get(&credential_key).await?;
```

#### Set Credential

```rust
store.set(&credential_key, "secret-value", Some("provider".to_string())).await?;
```

#### Delete Credential

```rust
store.delete(&credential_key).await?;
```

#### List Credentials

```rust
let keys = store.list_keys().await;
```

### Plugin Credential Operations

#### Get Plugin Credential

```rust
let credential = store
    .plugin_get("plugin-id", "kind", "id")
    .await?;
```

#### Set Plugin Credential

```rust
store
    .plugin_set("plugin-id", "kind", "id", "value")
    .await?;
```

#### Delete Plugin Credential

```rust
store
    .plugin_delete("plugin-id", "kind", "id")
    .await?;
```

---

## Error Handling

### Credential Errors

| Error | Description | Retryable |
|-------|-------------|-----------|
| `StoreLocked` | Keychain requires user interaction | No |
| `StoreUnavailable` | Secret service not available | No |
| `AccessDenied` | Permission denied | No |
| `NotFound` | Credential not found | No |
| `Timeout` | Operation timed out | Yes |
| `IoError` | I/O error | Sometimes |
| `KeyTooLong` | Key exceeds max length | No |
| `ValueTooLong` | Value exceeds max length | No |
| `QuotaExceeded` | Plugin credential limit | No |
| `RateLimitExceeded` | Write rate limit | Yes |

### Health Check

```rust
let health = store.check_health().await;

match health {
    CredentialHealthStatus { available: true, ... } => {
        println!("Store is healthy");
    }
    CredentialHealthStatus { locked: true, ... } => {
        println!("Store is locked");
    }
    CredentialHealthStatus { error: Some(e), ... } => {
        println!("Store error: {}", e);
    }
}
```

---

## Configuration Reference

### Complete Configuration

```json5
{
  "credentials": {
    "backend": "auto", // auto, file, memory, aws_ssm, pass, keepassxc, secret_service, keychain, wincred

    // File backend options
    "filePath": "${STATE_DIR}/credentials",

    // AWS SSM options
    "awsRegion": "us-east-1",
    "awsProfile": "default",

    // Pass options
    "passStorePath": "~/.password-store",

    // KeePassXC options
    "keepassxcDatabase": "${STATE_DIR}/credentials.kdbx",

    // Common options
    "maxKeyLength": 64,
    "maxValueLength": 65536, // 64KB
    "maxCredentialsPerPlugin": 100,
    "writeRateLimitPerMinute": 10,
    "retryPolicy": {
      "get": {
        "maxRetries": 2,
        "timeout": 5000
      },
      "set": {
        "maxRetries": 3,
        "timeout": 10000,
        "backoff": [100, 500, 2000]
      },
      "delete": {
        "maxRetries": 2,
        "timeout": 5000
      }
    }
  }
}
```

### Backend Selection

| Platform | Default Backend | Fallback |
|----------|-----------------|----------|
| macOS | Env-only mode | Memory |
| Linux | Secret Service | File |
| Windows | WinCred | File |

---

## Best Practices

1. **Use Environment Variables**: Never hardcode credentials
2. **Enable Audit Logging**: Track all credential access
3. **Regular Rotation**: Rotate credentials periodically
4. **Principle of Least Privilege**: Grant minimal required access
5. **Monitor Access Patterns**: Alert on unusual access

---

## Troubleshooting

| Issue | Solution |
|-------|----------|
| Store locked on Linux | Run `gnome-keyring-daemon` or unlock keyring |
| AWS SSM access denied | Check IAM permissions for `ssm:GetParameters` |
| Pass not initialized | Run `pass init <gpg-id>` |
| File backend corrupted | Backup is renamed, create new store |
| macOS Keychain denied | Check Keychain access settings |

---

## See Also

- [Security Documentation](security.md)
- [Plugin Development](plugin-development.mdx)
- [API Reference](api-reference.mdx)
