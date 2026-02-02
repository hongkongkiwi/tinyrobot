# Go WASM Plugin Development

This guide explains how to write plugins for TinyRobot using Go and WebAssembly.

## Overview

Tinyrobot supports Go-compiled WASM plugins via the WASI (WebAssembly System Interface) preview1 component model. Go plugins compile to `.wasm` files that are loaded by the Tinyrobot runtime.

## Prerequisites

- Go 1.21 or later
- `wasmtime` runtime (installed separately)
- TinyRobot Gateway

## Project Structure

```
my-go-plugin/
├── go.mod
├── main.go
├── plugin.json
└── README.md
```

## Writing a Plugin

### 1. Initialize the Module

```bash
go mod init github.com/yourname/my-go-plugin
```

### 2. Create the Main Module

```go
package main

import (
    "fmt"
    "encoding/json"
)

// ToolDefinition describes a tool exposed by this plugin
type ToolDefinition struct {
    Name        string            `json:"name"`
    Description string            `json:"description"`
    Parameters  map[string]interface{} `json:"parameters"`
}

// PluginManifest defines plugin metadata
type PluginManifest struct {
    ID          string `json:"id"`
    Name        string `json:"name"`
    Version     string `json:"version"`
    Author      string `json:"author"`
    Description string `json:"description"`
}

// Plugin exports
var (
    Manifest = PluginManifest{
        ID:          "my-go-plugin",
        Name:        "My Go Plugin",
        Version:     "1.0.0",
        Author:      "Your Name",
        Description: "A sample Go plugin for Tinyrobot",
    }
)

// GetToolDefinitions returns available tools
//export get_tool_definitions
func GetToolDefinitions() *byte {
    tools := []ToolDefinition{
        {
            Name:        "example_tool",
            Description: "An example tool that does something useful",
            Parameters: map[string]interface{}{
                "type": "object",
                "properties": map[string]interface{}{
                    "input": map[string]interface{}{
                        "type":        "string",
                        "description": "The input value",
                    },
                },
                "required": []string{"input"},
            },
        },
    }
    jsonBytes, _ := json.Marshal(tools)
    return &jsonBytes[0]
}

// GetPluginManifest returns plugin metadata
//export get_plugin_manifest
func GetPluginManifest() *byte {
    jsonBytes, _ := json.Marshal(Manifest)
    return &jsonBytes[0]
}

// InvokeTool handles tool invocations
//export invoke_tool
func InvokeTool(toolName string, paramsJson string) *byte {
    switch toolName {
    case "example_tool":
        // Parse parameters
        var params struct {
            Input string `json:"input"`
        }
        json.Unmarshal([]byte(paramsJson), &params)

        // Perform action
        result := map[string]interface{}{
            "success": true,
            "output":  fmt.Sprintf("Processed: %s", params.Input),
        }
        jsonBytes, _ := json.Marshal(result)
        return &jsonBytes[0]
    default:
        errorResult := map[string]interface{}{
            "success": false,
            "error":   fmt.Sprintf("Unknown tool: %s", toolName),
        }
        jsonBytes, _ := json.Marshal(errorResult)
        return &jsonBytes[0]
    }
}

// Required for WASI
func main() {}
```

### 3. Build the Plugin

```bash
# Set GOOS and GOARCH for WASI
export GOOS=wasip1
export GOARCH=wasm

# Build with WASI support
go build -o plugin.wasm main.go
```

### 4. Create plugin.json

```json
{
    "id": "my-go-plugin",
    "name": "My Go Plugin",
    "version": "1.0.0",
    "author": "Your Name",
    "description": "A sample Go plugin for Tinyrobot",
    "kind": "tool",
    "capabilities": ["http_fetch", "log"],
    "repository": "https://github.com/yourname/my-go-plugin"
}
```

## Host Functions Available

Go plugins can call host functions for:

| Function | Description |
|----------|-------------|
| `http_fetch(url, options)` | Make HTTP requests |
| `credential_get(key)` | Get credentials (auto-prefixed with plugin ID) |
| `config_get(key)` | Get configuration values |
| `log(level, message)` | Write log messages |
| `emit_event(event_type, payload)` | Emit events |

## Example: HTTP Fetch Tool

```go
package main

import (
    "fmt"
    "encoding/json"
    "net/http"
    "io/ioutil"
)

//export http_fetch
func HttpFetch(url string, method string, headersJson string, body string) *byte {
    var headers map[string]string
    json.Unmarshal([]byte(headersJson), &headers)

    client := &http.Client{}
    req, _ := http.NewRequest(method, url, nil)
    for k, v := range headers {
        req.Header.Set(k, v)
    }

    resp, err := client.Do(req)
    if err != nil {
        errorResult := map[string]interface{}{
            "success": false,
            "error":   err.Error(),
        }
        jsonBytes, _ := json.Marshal(errorResult)
        return &jsonBytes[0]
    }
    defer resp.Body.Close()

    respBody, _ := ioutil.ReadAll(resp.Body)

    result := map[string]interface{}{
        "success":     true,
        "status_code": resp.StatusCode,
        "body":        string(respBody),
    }
    jsonBytes, _ := json.Marshal(result)
    return &jsonBytes[0]
}
```

## Limitations

1. **No Direct OS Access**: Go plugins run in a sandbox and cannot directly access the filesystem or network. Use host functions instead.

2. **Limited Goroutines**: While Go's concurrency model works, the WASI environment has constraints on thread creation.

3. **No cgo**: CGO is not available in WASI builds.

4. **Memory Limits**: Default 64MB memory limit per plugin instance.

## Best Practices

1. **Error Handling**: Always return structured error responses
2. **Logging**: Use the `log` host function for debugging
3. **Rate Limiting**: Be mindful of HTTP rate limits (100 requests/minute)
4. **Idempotency**: Design tools to be idempotent where possible
5. **Timeout Awareness**: Long-running operations should respect the 30s timeout

## Testing

```bash
# Build and test locally
export GOOS=wasip1
export GOARCH=wasm
go build -o plugin.wasm main.go

# Use wasmtime to test
wasmtime plugin.wasm
```

## Distribution

1. Sign your plugin (recommended):
```bash
# Generate signing key (one-time)
tinyrobot plugin keygen

# Sign the plugin
tinyrobot plugin sign plugin.wasm plugin.json
```

2. Publish to a plugin registry or distribute the files:
   - `plugin.wasm`
   - `plugin.json`
   - `plugin.json.sig` (if signed)
   - `README.md`

## Security Considerations

- Plugins run in a sandboxed environment
- All network requests are filtered through SSRF protection
- Credentials are automatically prefixed with plugin ID
- Plugins cannot access other plugins' data
- File system access is limited to a sandbox directory

## See Also

- [Plugin System Architecture](../../architecture/plugin-system.md)
- [TypeScript Plugin Development](./typescript-plugins.md)
- [Plugin Manifest Reference](../reference/plugin-manifest.md)
- [Host Functions Reference](../reference/host-functions.md)
