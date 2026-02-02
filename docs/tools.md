# Tools Reference

Tinyrobot provides a comprehensive set of built-in tools that agents can use to interact with the world. This document describes all available tools, their parameters, and usage.

## Tool Categories

| Category | Description | Tools |
|----------|-------------|-------|
| **Utility** | Basic utility functions | echo, time, uuid, system_info |
| **Browser** | Web browser automation | navigate, click, type, screenshot |
| **File Operations** | Read, write, list files | read_file, write_file, list_dir |
| **Memory** | Persistent memory storage | memory_add, memory_search |
| **Web** | Web search and fetch | web_search, web_fetch |
| **Ralph Loop** | Iterative refinement | review_code, apply_refinement |
| **Screen** | Screen capture | screen_capture |
| **Parallel** | Parallel execution | execute_parallel |

---

## Utility Tools

### echo

Echo back the input text.

**Parameters:**
```json5
{
  "text": "string"  // Required. Text to echo back
}
```

**Example:**
```json
{
  "text": "Hello, World!"
}
```

**Response:**
```json
{
  "content": "Hello, World!",
  "success": true
}
```

---

### time

Get the current time.

**Parameters:** None

**Example:**
```json
{}
```

**Response:**
```json
{
  "content": "{\"timestamp\":\"2025-01-31T14:30:00Z\",\"timezone\":\"UTC\",\"unix\":1738336200}",
  "success": true
}
```

---

### uuid

Generate a UUID v4.

**Parameters:** None

**Example:**
```json
{}
```

**Response:**
```json
{
  "content": "550e8400-e29b-41d4-a716-446655440000",
  "success": true
}
```

---

### system_info

Get system information.

**Parameters:** None

**Example:**
```json
{}
```

**Response:**
```json
{
  "content": "{\"os\":\"macOS\",\"version\":\"14.2\",\"arch\":\"x86_64\",\"cpu_count\":8,\"memory_total_bytes\":17179869184}",
  "success": true
}
```

---

## Browser Automation Tools

### browser_navigate

Navigate to a URL.

**Parameters:**
```json5
{
  "url": "string"  // Required. URL to navigate to
}
```

**Example:**
```json
{
  "url": "https://example.com"
}
```

---

### browser_click

Click on an element.

**Parameters:**
```json5
{
  "element": "string",  // Required. Element description
  "ref": "string",      // Element reference from snapshot
  "button": "left|right|middle",  // Default: "left"
  "doubleClick": "boolean"  // Default: false
}
```

---

### browser_type

Type text into an element.

**Parameters:**
```json5
{
  "element": "string",  // Required. Element description
  "ref": "string",      // Element reference
  "text": "string",     // Required. Text to type
  "submit": "boolean",  // Default: false. Press Enter after
  "slowly": "boolean"   // Default: false. Type one char at a time
}
```

---

### browser_scroll

Scroll the page or element.

**Parameters:**
```json5
{
  "element": "string",  // Element description (optional)
  "ref": "string",      // Element reference (optional)
  "direction": "up|down|left|right",  // Required
  "amount": "number"  // Pixels to scroll
}
```

---

### browser_snapshot

Take an accessibility snapshot of the page.

**Parameters:** None (or with element reference)

**Example:**
```json
{}
```

**Response:**
```json
{
  "content": "{\"title\":\"Example\",\"elements\":[...]}",
  "success": true
}
```

---

### browser_screenshot

Take a screenshot of the page or element.

**Parameters:**
```json5
{
  "element": "string",  // Element description (optional)
  "ref": "string",      // Element reference (optional)
  "filename": "string", // Output filename (optional)
  "fullPage": "boolean" // Default: false. Screenshot full page
}
```

---

### browser_tabs

Manage browser tabs.

**Parameters:**
```json5
{
  "action": "list|new|close|select",  // Required
  "index": "number"  // For close/select actions
}
```

---

### browser_console

Get console messages.

**Parameters:**
```json5
{
  "filename": "string",  // Output filename (optional)
  "level": "error|warning|info|debug"  // Default: "info"
}
```

---

### browser_start / browser_stop

Start or stop browser automation.

**Parameters:** None

---

## File Operation Tools

### read_file

Read file contents.

**Parameters:**
```json5
{
  "path": "string"  // Required. File path
}
```

**Example:**
```json
{
  "path": "/path/to/file.txt"
}
```

---

### write_file

Write content to a file.

**Parameters:**
```json5
{
  "path": "string",      // Required. File path
  "content": "string",   // Required. Content to write
  "mode": "text|binary"  // Default: "text"
}
```

**Example:**
```json
{
  "path": "/path/to/file.txt",
  "content": "Hello, World!"
}
```

---

### list_directory

List directory contents.

**Parameters:**
```json5
{
  "path": "string"  // Required. Directory path
}
```

**Example:**
```json
{
  "path": "/path/to/directory"
}
```

---

### search_files

Search for files matching a pattern.

**Parameters:**
```json5
{
  "pattern": "string",  // Required. Search pattern (glob)
  "path": "string"      // Base path (optional)
}
```

**Example:**
```json
{
  "pattern": "**/*.rs",
  "path": "/project"
}
```

---

### apply_patch

Apply a patch to a file.

**Parameters:**
```json5
{
  "path": "string",    // Required. File path
  "patch": "string",   // Required. Unified diff patch
  "create": "boolean"  // Create file if it doesn't exist
}
```

---

## Memory Tools

### memory_add

Add a memory entry.

**Parameters:**
```json5
{
  "content": "string",   // Required. Memory content
  "category": "string",  // Memory category (optional)
  "metadata": "object"   // Additional metadata (optional)
}
```

**Example:**
```json
{
  "content": "User prefers dark mode",
  "category": "preferences",
  "metadata": {
    "source": "conversation"
  }
}
```

---

### memory_search

Search memory entries.

**Parameters:**
```json5
{
  "query": "string",      // Required. Search query
  "category": "string",   // Filter by category (optional)
  "limit": "number"       // Max results (optional)
}
```

**Example:**
```json
{
  "query": "dark mode",
  "limit": 5
}
```

---

### memory_stats

Get memory statistics.

**Parameters:** None

**Example:**
```json
{}
```

---

## Web Tools

### web_search

Search the web.

**Parameters:**
```json5
{
  "query": "string",  // Required. Search query
  "limit": "number"   // Max results (optional, default: 10)
}
```

**Example:**
```json
{
  "query": "Tinyrobot agent framework",
  "limit": 5
}
```

---

### web_fetch

Fetch a URL and return content.

**Parameters:**
```json5
{
  "url": "string",     // Required. URL to fetch
  "method": "string",  // HTTP method (default: GET)
  "headers": "object", // Request headers (optional)
  "body": "string",    // Request body (optional)
  "timeout": "number"  // Timeout in ms (optional)
}
```

**Example:**
```json
{
  "url": "https://api.example.com/data",
  "method": "POST",
  "headers": {
    "Content-Type": "application/json"
  },
  "body": "{\"key\":\"value\"}"
}
```

---

## Ralph Loop Tools

### review_code

Review code for issues.

**Parameters:**
```json5
{
  "code": "string",   // Required. Code to review
  "language": "string", // Programming language
  "criteria": "array"   // Review criteria
}
```

**Example:**
```json
{
  "code": "function add(a, b) { return a + b; }",
  "language": "javascript",
  "criteria": ["correctness", "style"]
}
```

---

### apply_refinement

Apply refinement changes.

**Parameters:**
```json5
{
  "original": "string",   // Required. Original code
  "refinement": "string", // Required. Refinement description
  "changes": "array"      // Specific changes to apply
}
```

**Example:**
```json
{
  "original": "function add(a, b) { return a + b; }",
  "refinement": "Add type hints and error handling",
  "changes": [
    {
      "type": "add_line",
      "after": 1,
      "content": "// TypeScript version"
    }
  ]
}
```

---

### get_refinement_history

Get the history of refinements.

**Parameters:** None

**Example:**
```json
{}
```

---

### ralph_loop_status

Check the current Ralph Loop status.

**Parameters:** None

**Example:**
```json
{}
```

---

## Screen Tool

### screen_capture

Capture the screen.

**Parameters:**
```json5
{
  "filename": "string",  // Output filename (optional)
  "format": "png|jpeg",  // Image format (default: png)
  "region": "object"     // Region to capture (optional)
}
```

**Example:**
```json
{
  "filename": "screenshot.png",
  "format": "png"
}
```

---

## Channel Tools

### WhatsApp Tools

| Tool | Description |
|------|-------------|
| `whatsapp_send` | Send WhatsApp message |
| `whatsapp_send_media` | Send media message |

---

### Telegram Tools

| Tool | Description |
|------|-------------|
| `telegram_send` | Send Telegram message |
| `telegram_get_updates` | Get message updates |

---

### Discord Tools

| Tool | Description |
|------|-------------|
| `discord_send` | Send Discord message |
| `discord_get_messages` | Get channel messages |

---

### Slack Tools

| Tool | Description |
|------|-------------|
| `slack_send` | Send Slack message |
| `slack_list_channels` | List Slack channels |

---

### Video Stream Tools

| Tool | Description |
|------|-------------|
| `videostream_snapshot` | Capture current frame |
| `videostream_burst` | Capture rapid sequence |
| `videostream_record` | Record to file |
| `videostream_record_send` | Record and upload |

---

### Audio Tools

| Tool | Description |
|------|-------------|
| `audio_play` | Play audio file |
| `audio_beep` | Play a beep |
| `audio_speak` | Text-to-speech |
| `audio_announce` | Room announcement |
| `audio_countdown` | Audio countdown |

---

## Parallel Execution

### execute_parallel

Execute multiple tool calls in parallel.

**Parameters:**
```json5
{
  "calls": "array"  // Required. Array of tool calls
}
```

**Example:**
```json
{
  "calls": [
    {
      "tool": "read_file",
      "args": { "path": "/file1.txt" }
    },
    {
      "tool": "read_file",
      "args": { "path": "/file2.txt" }
    }
  ]
}
```

---

## Tool Execution Flow

```
┌─────────────────────────────────────────────────────────────┐
│                    Tool Execution Flow                       │
│                                                              │
│   Agent                                                    │
│      │                                                     │
│      ▼                                                     │
│   Tool Call (name, arguments)                              │
│      │                                                     │
│      ▼                                                     │
│   Tool Registry                                            │
│      │                                                     │
│      ├─► Find Tool                                         │
│      │                                                     │
│      ▼                                                     │
│   Validate Arguments                                       │
│      │                                                     │
│      ▼                                                     │
│   Execute Tool                                             │
│      │                                                     │
│      ▼                                                     │
│   Return Result (content, success, error)                  │
│      │                                                     │
│      ▼                                                     │
│   Agent receives result                                    │
└─────────────────────────────────────────────────────────────┘
```

---

## Error Handling

### Tool Errors

| Error Type | Description |
|------------|-------------|
| `not_found` | Tool doesn't exist |
| `execution_error` | Tool execution failed |
| `invalid_parameters` | Invalid arguments |
| `timeout` | Tool timed out |
| `approval_denied` | Requires approval |
| `disabled` | Tool is disabled |
| `schema_error` | Schema validation failed |

---

## See Also

- [Tools Reference](tools-reference.mdx)
- [Channel Architecture](channels.md)
- [Agent System](agent.md)
