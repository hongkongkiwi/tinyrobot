//! Patch/diff application utilities
//!
//! Provides functionality for applying unified diff patches to files.
//! Supports standard unified diff format with context lines.

use std::collections::VecDeque;

/// Error type for patch operations
#[derive(Debug, Clone)]
pub enum PatchError {
    /// Invalid patch format
    InvalidFormat(String),
    /// Context mismatch - patch doesn't apply cleanly
    ContextMismatch {
        line: usize,
        expected: String,
        found: String,
    },
    /// File not found
    FileNotFound(String),
    /// IO error
    IoError(String),
}

impl std::fmt::Display for PatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PatchError::InvalidFormat(msg) => write!(f, "Invalid patch format: {}", msg),
            PatchError::ContextMismatch {
                line,
                expected,
                found,
            } => {
                write!(
                    f,
                    "Context mismatch at line {}: expected '{}', found '{}'",
                    line, expected, found
                )
            }
            PatchError::FileNotFound(path) => write!(f, "File not found: {}", path),
            PatchError::IoError(msg) => write!(f, "IO error: {}", msg),
        }
    }
}

impl std::error::Error for PatchError {}

/// Represents a single hunk in a unified diff
#[derive(Debug, Clone)]
pub struct Hunk {
    /// Starting line number in the original file (1-indexed)
    pub old_start: usize,
    /// Number of lines in the original file
    pub old_count: usize,
    /// Starting line number in the new file (1-indexed)
    pub new_start: usize,
    /// Number of lines in the new file
    pub new_count: usize,
    /// The lines of the hunk with their change types
    pub lines: Vec<LineChange>,
}

/// Represents a single line change in a hunk
#[derive(Debug, Clone)]
pub enum LineChange {
    /// Context line (unchanged)
    Context(String),
    /// Line added
    Add(String),
    /// Line removed
    Remove(String),
}

impl LineChange {
    /// Get the content of the line (without the prefix)
    pub fn content(&self) -> &str {
        match self {
            LineChange::Context(s) | LineChange::Add(s) | LineChange::Remove(s) => s,
        }
    }

    /// Get the prefix character for the line
    pub fn prefix(&self) -> char {
        match self {
            LineChange::Context(_) => ' ',
            LineChange::Add(_) => '+',
            LineChange::Remove(_) => '-',
        }
    }
}

/// Represents a complete unified diff patch
#[derive(Debug, Clone)]
pub struct Patch {
    /// Original file path (from --- line)
    pub old_file: String,
    /// New file path (from +++ line)
    pub new_file: String,
    /// The hunks in the patch
    pub hunks: Vec<Hunk>,
}

/// Parse a unified diff patch from a string
///
/// # Arguments
/// * `patch_text` - The patch text in unified diff format
///
/// # Returns
/// * `Ok(Patch)` - The parsed patch
/// * `Err(PatchError)` - If the patch format is invalid
pub fn parse_patch(patch_text: &str) -> Result<Patch, PatchError> {
    let lines: Vec<&str> = patch_text.lines().collect();
    let mut i = 0;

    // Skip header lines until we find ---
    while i < lines.len() && !lines[i].starts_with("--- ") {
        i += 1;
    }

    if i >= lines.len() {
        return Err(PatchError::InvalidFormat("No --- line found".to_string()));
    }

    // Parse --- line
    let old_file = parse_file_line(lines[i])?;
    i += 1;

    if i >= lines.len() || !lines[i].starts_with("+++ ") {
        return Err(PatchError::InvalidFormat(
            "No +++ line found after ---".to_string(),
        ));
    }

    // Parse +++ line
    let new_file = parse_file_line(lines[i])?;
    i += 1;

    // Parse hunks
    let mut hunks = Vec::new();
    while i < lines.len() {
        if lines[i].starts_with("@@") {
            let (hunk, new_i) = parse_hunk(&lines, i)?;
            hunks.push(hunk);
            i = new_i;
        } else if lines[i].is_empty() || lines[i].starts_with("\\") {
            // Skip empty lines and "\ No newline at end of file"
            i += 1;
        } else {
            // Unexpected line, skip it
            i += 1;
        }
    }

    if hunks.is_empty() {
        return Err(PatchError::InvalidFormat(
            "No hunks found in patch".to_string(),
        ));
    }

    Ok(Patch {
        old_file,
        new_file,
        hunks,
    })
}

/// Parse a file line (--- or +++) to extract the filename
fn parse_file_line(line: &str) -> Result<String, PatchError> {
    // Format: --- a/file.txt or --- a/file.txt	2024-01-01 00:00:00.000000000 +0000
    let content = &line[4..]; // Skip "--- " or "+++ "

    // Extract just the filename (before any tab)
    let file = if let Some(tab_pos) = content.find('\t') {
        &content[..tab_pos]
    } else {
        content
    };

    // Remove a/ or b/ prefix if present
    let file = if file.starts_with("a/") || file.starts_with("b/") {
        &file[2..]
    } else {
        file
    };

    Ok(file.to_string())
}

/// Parse a hunk header and its lines
fn parse_hunk(lines: &[&str], start: usize) -> Result<(Hunk, usize), PatchError> {
    let header = lines[start];

    // Parse hunk header: @@ -old_start,old_count +new_start,new_count @@
    let header_re = regex::Regex::new(r"^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@")
        .map_err(|_| PatchError::InvalidFormat("Invalid hunk header regex".to_string()))?;

    let caps = header_re
        .captures(header)
        .ok_or_else(|| PatchError::InvalidFormat(format!("Invalid hunk header: {}", header)))?;

    let old_start: usize = caps[1]
        .parse()
        .map_err(|_| PatchError::InvalidFormat(format!("Invalid old_start: {}", &caps[1])))?;
    let old_count: usize = caps
        .get(2)
        .map(|m| m.as_str().parse().unwrap_or(0))
        .unwrap_or(0);

    let new_start: usize = caps[3]
        .parse()
        .map_err(|_| PatchError::InvalidFormat(format!("Invalid new_start: {}", &caps[3])))?;
    let new_count: usize = caps
        .get(4)
        .map(|m| m.as_str().parse().unwrap_or(0))
        .unwrap_or(0);

    // Parse hunk lines
    let mut hunk_lines = Vec::new();
    let mut i = start + 1;

    while i < lines.len() {
        let line = lines[i];

        // Stop at next hunk or end of patch
        if line.starts_with("@@") || line.starts_with("--- ") {
            break;
        }

        // Skip "\ No newline at end of file"
        if line.starts_with("\\") {
            i += 1;
            continue;
        }

        if !line.is_empty() {
            let change = match line.chars().next() {
                Some(' ') => LineChange::Context(line[1..].to_string()),
                Some('+') => LineChange::Add(line[1..].to_string()),
                Some('-') => LineChange::Remove(line[1..].to_string()),
                _ => {
                    // Treat lines without prefix as context (for malformed patches)
                    LineChange::Context(line.to_string())
                }
            };
            hunk_lines.push(change);
        }

        i += 1;
    }

    Ok((
        Hunk {
            old_start,
            old_count,
            new_start,
            new_count,
            lines: hunk_lines,
        },
        i,
    ))
}

/// Apply a patch to file content
///
/// # Arguments
/// * `original_content` - The original file content
/// * `patch` - The parsed patch to apply
///
/// # Returns
/// * `Ok(String)` - The patched content
/// * `Err(PatchError)` - If the patch cannot be applied
pub fn apply_patch_to_content(original_content: &str, patch: &Patch) -> Result<String, PatchError> {
    let original_lines: Vec<&str> = original_content.lines().collect();
    let mut result_lines: Vec<String> = Vec::new();
    let mut last_old_line = 0; // 0-indexed position in original

    for hunk in &patch.hunks {
        // Add lines before this hunk
        let hunk_start = hunk.old_start.saturating_sub(1); // Convert to 0-indexed
        for i in last_old_line..hunk_start.min(original_lines.len()) {
            result_lines.push(original_lines[i].to_string());
        }

        // Apply the hunk
        let mut original_pos = hunk_start;
        let _context_matched = true;

        for change in &hunk.lines {
            match change {
                LineChange::Context(expected) => {
                    // Verify context matches
                    if original_pos < original_lines.len() {
                        if original_lines[original_pos] != expected {
                            // Context mismatch - return error
                            return Err(PatchError::ContextMismatch {
                                line: original_pos + 1,
                                expected: expected.clone(),
                                found: original_lines[original_pos].to_string(),
                            });
                        }
                        result_lines.push(expected.clone());
                        original_pos += 1;
                    } else {
                        return Err(PatchError::ContextMismatch {
                            line: original_pos + 1,
                            expected: expected.clone(),
                            found: "(end of file)".to_string(),
                        });
                    }
                }
                LineChange::Remove(_) => {
                    // Skip this line in original (don't add to result)
                    original_pos += 1;
                }
                LineChange::Add(content) => {
                    // Add new line
                    result_lines.push(content.clone());
                }
            }
        }

        last_old_line = original_pos;
    }

    // Add remaining lines after last hunk
    for i in last_old_line..original_lines.len() {
        result_lines.push(original_lines[i].to_string());
    }

    // Join lines, preserving original line ending if possible
    let result = if original_content.ends_with('\n') {
        result_lines.join("\n") + "\n"
    } else {
        result_lines.join("\n")
    };

    Ok(result)
}

/// Apply a unified diff patch to a file
///
/// # Arguments
/// * `original_content` - The original file content
/// * `patch_text` - The patch in unified diff format
///
/// # Returns
/// * `Ok(String)` - The patched content
/// * `Err(PatchError)` - If the patch cannot be applied
pub fn apply_patch(original_content: &str, patch_text: &str) -> Result<String, PatchError> {
    let patch = parse_patch(patch_text)?;
    apply_patch_to_content(original_content, &patch)
}

/// Create a simple patch for a single file change
///
/// # Arguments
/// * `old_file` - Original filename
/// * `new_file` - New filename (usually same as old_file)
/// * `old_content` - Original content
/// * `new_content` - New content
///
/// # Returns
/// A unified diff patch as a string
pub fn create_patch(
    old_file: &str,
    new_file: &str,
    old_content: &str,
    new_content: &str,
) -> String {
    let old_lines: Vec<&str> = old_content.lines().collect();
    let new_lines: Vec<&str> = new_content.lines().collect();

    // Simple diff algorithm - find differences
    let mut patch_lines = Vec::new();

    patch_lines.push(format!("--- a/{}", old_file));
    patch_lines.push(format!("+++ b/{}", new_file));

    // Find common prefix
    let mut start = 0;
    while start < old_lines.len() && start < new_lines.len() && old_lines[start] == new_lines[start]
    {
        start += 1;
    }

    // Find common suffix
    let mut old_end = old_lines.len();
    let mut new_end = new_lines.len();
    while old_end > start && new_end > start && old_lines[old_end - 1] == new_lines[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }

    // Calculate context
    let context_before = start.saturating_sub(3);
    let context_after = (old_end + 3).min(old_lines.len());

    let old_start = context_before + 1; // 1-indexed
    let old_count = context_after - context_before;
    let new_start = context_before + 1; // 1-indexed
    let new_count = (new_end + 3).min(new_lines.len()) - context_before;

    patch_lines.push(format!(
        "@@ -{},{} +{},{} @@",
        old_start, old_count, new_start, new_count
    ));

    // Add context before
    for i in context_before..start {
        patch_lines.push(format!(" {}", old_lines[i]));
    }

    // Add removed lines
    for i in start..old_end {
        patch_lines.push(format!("-{}", old_lines[i]));
    }

    // Add added lines
    for i in start..new_end {
        patch_lines.push(format!("+{}", new_lines[i]));
    }

    // Add context after
    for i in old_end..context_after {
        patch_lines.push(format!(" {}", old_lines[i]));
    }

    patch_lines.join("\n") + "\n"
}

/// Check if a patch can be applied cleanly
///
/// # Arguments
/// * `original_content` - The original file content
/// * `patch_text` - The patch to check
///
/// # Returns
/// * `Ok(())` - If the patch can be applied
/// * `Err(PatchError)` - If the patch cannot be applied
pub fn can_apply_patch(original_content: &str, patch_text: &str) -> Result<(), PatchError> {
    let patch = parse_patch(patch_text)?;
    apply_patch_to_content(original_content, &patch).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_patch() {
        let patch_text = r#"--- a/file.txt
+++ b/file.txt
@@ -1,3 +1,3 @@
 line1
-line2
+line2_modified
 line3
"#;

        let patch = parse_patch(patch_text).unwrap();
        assert_eq!(patch.old_file, "file.txt");
        assert_eq!(patch.new_file, "file.txt");
        assert_eq!(patch.hunks.len(), 1);

        let hunk = &patch.hunks[0];
        assert_eq!(hunk.old_start, 1);
        assert_eq!(hunk.old_count, 3);
        assert_eq!(hunk.new_start, 1);
        assert_eq!(hunk.new_count, 3);
        assert_eq!(hunk.lines.len(), 3);
    }

    #[test]
    fn test_apply_patch() {
        let original = "line1\nline2\nline3\n";
        let patch_text = r#"--- a/file.txt
+++ b/file.txt
@@ -1,3 +1,3 @@
 line1
-line2
+line2_modified
 line3
"#;

        let result = apply_patch(original, patch_text).unwrap();
        assert_eq!(result, "line1\nline2_modified\nline3\n");
    }

    #[test]
    fn test_apply_patch_context_mismatch() {
        let original = "line1\ndifferent_line\nline3\n";
        let patch_text = r#"--- a/file.txt
+++ b/file.txt
@@ -1,3 +1,3 @@
 line1
-line2
+line2_modified
 line3
"#;

        let result = apply_patch(original, patch_text);
        assert!(result.is_err());
    }

    #[test]
    fn test_create_patch() {
        let old_content = "line1\nline2\nline3\n";
        let new_content = "line1\nline2_modified\nline3\n";

        let patch = create_patch("file.txt", "file.txt", old_content, new_content);
        assert!(patch.contains("--- a/file.txt"));
        assert!(patch.contains("+++ b/file.txt"));
        assert!(patch.contains("-line2"));
        assert!(patch.contains("+line2_modified"));
    }

    #[test]
    fn test_apply_created_patch() {
        let old_content = "line1\nline2\nline3\n";
        let new_content = "line1\nline2_modified\nline3\n";

        let patch = create_patch("file.txt", "file.txt", old_content, new_content);
        let result = apply_patch(old_content, &patch).unwrap();
        assert_eq!(result, new_content);
    }

    #[test]
    fn test_can_apply_patch() {
        let original = "line1\nline2\nline3\n";
        let patch_text = r#"--- a/file.txt
+++ b/file.txt
@@ -1,3 +1,3 @@
 line1
-line2
+line2_modified
 line3
"#;

        assert!(can_apply_patch(original, patch_text).is_ok());

        let different = "different\ncontent\nhere\n";
        assert!(can_apply_patch(different, patch_text).is_err());
    }

    #[test]
    fn test_parse_patch_with_timestamps() {
        let patch_text = r#"--- a/file.txt	2024-01-01 00:00:00.000000000 +0000
+++ b/file.txt	2024-01-01 00:00:01.000000000 +0000
@@ -1 +1 @@
-old
+new
"#;

        let patch = parse_patch(patch_text).unwrap();
        assert_eq!(patch.old_file, "file.txt");
        assert_eq!(patch.new_file, "file.txt");
    }

    #[test]
    fn test_apply_patch_add_lines() {
        let original = "line1\nline2\n";
        let patch_text = r#"--- a/file.txt
+++ b/file.txt
@@ -1,2 +1,3 @@
 line1
+line1.5
 line2
"#;

        let result = apply_patch(original, patch_text).unwrap();
        assert_eq!(result, "line1\nline1.5\nline2\n");
    }

    #[test]
    fn test_apply_patch_remove_lines() {
        let original = "line1\nline2\nline3\n";
        let patch_text = r#"--- a/file.txt
+++ b/file.txt
@@ -1,3 +1,2 @@
 line1
-line2
 line3
"#;

        let result = apply_patch(original, patch_text).unwrap();
        assert_eq!(result, "line1\nline3\n");
    }

    #[test]
    fn test_apply_patch_multiple_hunks() {
        let original = "line1\nline2\nline3\nline4\nline5\n";
        let patch_text = r#"--- a/file.txt
+++ b/file.txt
@@ -1,2 +1,2 @@
 line1
-line2
+line2_modified
@@ -4,2 +4,2 @@
 line4
-line5
+line5_modified
"#;

        let result = apply_patch(original, patch_text).unwrap();
        assert_eq!(
            result,
            "line1\nline2_modified\nline3\nline4\nline5_modified\n"
        );
    }
}
