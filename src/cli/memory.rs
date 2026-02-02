//! Memory/RAG management CLI commands
//!
//! Provides commands for:
//! - Indexing files and directories
//! - Searching memory
//! - Checking indexed document status
//! - Clearing indexed data

use crate::cli::{
    format_key_value, get_data_dir, print_error, print_info, print_section, print_success,
    print_warning,
};
use colored::Colorize;
use indicatif::{ProgressBar, ProgressStyle};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Index files or directories
pub async fn index_path(path: String, recursive: bool) -> Result<(), Box<dyn std::error::Error>> {
    print_section(format!("Indexing: {}", path));

    let target_path = PathBuf::from(&path);

    if !target_path.exists() {
        print_error(format!("Path does not exist: {}", path));
        return Ok(());
    }

    // Collect files to index
    let files = collect_files(&target_path, recursive)?;

    if files.is_empty() {
        print_warning("No files found to index");
        return Ok(());
    }

    println!("Found {} files to index", files.len());

    // Create progress bar
    let pb = ProgressBar::new(files.len() as u64);
    pb.set_style(
        ProgressStyle::default_bar()
            .template(
                "{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} ({eta})",
            )?
            .progress_chars("#>-"),
    );

    let mut indexed = 0;
    let mut failed = 0;
    let mut total_size: u64 = 0;

    for file_path in &files {
        match index_file(file_path).await {
            Ok(size) => {
                indexed += 1;
                total_size += size;
            }
            Err(e) => {
                failed += 1;
                if failed <= 5 {
                    print_warning(format!("Failed to index {}: {}", file_path.display(), e));
                }
            }
        }
        pb.inc(1);
    }

    pb.finish_with_message("Indexing complete");

    println!();
    print_success(format!("Indexed {} files", indexed));
    if failed > 0 {
        print_warning(format!("Failed to index {} files", failed));
    }
    println!(
        "{}",
        format_key_value("Total size", format_bytes(total_size))
    );

    // Update index metadata
    update_index_metadata(indexed, total_size).await?;

    Ok(())
}

/// Search memory
pub async fn search(query: String, limit: Option<usize>) -> Result<(), Box<dyn std::error::Error>> {
    print_section(format!("Searching: \"{}\"", query));

    let memory_dir = get_data_dir().join("memory");

    if !memory_dir.exists() {
        print_warning("No memory index found. Run 'tinyrobot memory index <path>' first.");
        return Ok(());
    }

    let limit = limit.unwrap_or(10);

    // Perform search (simplified implementation)
    let results = perform_search(&query, limit).await?;

    if results.is_empty() {
        print_info("No results found");
    } else {
        println!("Found {} results:", results.len());
        println!();

        for (i, result) in results.iter().enumerate() {
            println!("  {}. {}", i + 1, result.title.bright_cyan());
            println!("     {}", result.path.dimmed());
            if let Some(snippet) = &result.snippet {
                println!("     \"{}\"", snippet.italic());
            }
            println!("     Score: {:.2}", result.score);
            println!();
        }
    }

    Ok(())
}

/// Show memory status
pub async fn show_status() -> Result<(), Box<dyn std::error::Error>> {
    print_section("Memory Index Status");

    let memory_dir = get_data_dir().join("memory");

    if !memory_dir.exists() {
        print_info("Memory index not initialized");
        println!();
        println!("To get started:");
        println!("  tinyrobot memory index <path>    Index files or directories");
        return Ok(());
    }

    // Load metadata
    let metadata_path = memory_dir.join("metadata.json");
    let metadata: IndexMetadata = if metadata_path.exists() {
        let content = fs::read_to_string(&metadata_path)?;
        serde_json::from_str(&content).unwrap_or_default()
    } else {
        IndexMetadata::default()
    };

    // Count indexed documents
    let doc_count = count_indexed_documents(&memory_dir).await?;
    let index_size = calculate_index_size(&memory_dir).await?;

    println!("{}", format_key_value("Indexed documents", doc_count));
    println!(
        "{}",
        format_key_value("Index size", format_bytes(index_size))
    );
    println!(
        "{}",
        format_key_value("Storage location", memory_dir.display())
    );

    if metadata.last_indexed_at > 0 {
        let last_indexed = chrono::DateTime::from_timestamp(metadata.last_indexed_at as i64, 0)
            .map(|dt| dt.format("%Y-%m-%d %H:%M:%S UTC").to_string())
            .unwrap_or_else(|| "Unknown".to_string());
        println!("{}", format_key_value("Last indexed", last_indexed));
    }

    if metadata.total_files_indexed > 0 {
        println!(
            "{}",
            format_key_value("Total files indexed", metadata.total_files_indexed)
        );
    }

    if metadata.total_bytes_indexed > 0 {
        println!(
            "{}",
            format_key_value(
                "Total bytes indexed",
                format_bytes(metadata.total_bytes_indexed)
            )
        );
    }

    // Show indexed paths
    if !metadata.indexed_paths.is_empty() {
        println!();
        println!("Indexed paths:");
        for path in &metadata.indexed_paths {
            println!("  • {}", path);
        }
    }

    Ok(())
}

/// Clear all indexed data
pub async fn clear_memory(force: bool) -> Result<(), Box<dyn std::error::Error>> {
    print_section("Clear Memory Index");

    let memory_dir = get_data_dir().join("memory");

    if !memory_dir.exists() {
        print_info("No memory index to clear");
        return Ok(());
    }

    // Get stats before clearing
    let doc_count = count_indexed_documents(&memory_dir).await?;
    let index_size = calculate_index_size(&memory_dir).await?;

    println!("This will delete:");
    println!("  • {} indexed documents", doc_count);
    println!("  • {} of index data", format_bytes(index_size));
    println!();

    let confirmed = if force {
        true
    } else {
        dialoguer::Confirm::with_theme(&dialoguer::theme::ColorfulTheme::default())
            .with_prompt("Are you sure you want to clear all memory?")
            .default(false)
            .interact()?
    };

    if confirmed {
        fs::remove_dir_all(&memory_dir)?;
        print_success("Memory index cleared");
    } else {
        print_info("Operation cancelled");
    }

    Ok(())
}

// Internal types and functions

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct SearchResult {
    title: String,
    path: String,
    snippet: Option<String>,
    score: f32,
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct IndexMetadata {
    last_indexed_at: u64,
    total_files_indexed: usize,
    total_bytes_indexed: u64,
    indexed_paths: Vec<String>,
}

fn collect_files(path: &Path, recursive: bool) -> Result<Vec<PathBuf>, Box<dyn std::error::Error>> {
    let mut files = Vec::new();

    if path.is_file() {
        if is_indexable_file(path) {
            files.push(path.to_path_buf());
        }
    } else if path.is_dir() {
        let entries = fs::read_dir(path)?;

        for entry in entries {
            let entry = entry?;
            let entry_path = entry.path();

            if entry_path.is_file() && is_indexable_file(&entry_path) {
                files.push(entry_path);
            } else if entry_path.is_dir() && recursive {
                files.extend(collect_files(&entry_path, recursive)?);
            }
        }
    }

    Ok(files)
}

fn is_indexable_file(path: &Path) -> bool {
    let indexable_extensions = [
        "txt", "md", "rs", "py", "js", "ts", "json", "yaml", "yml", "toml", "html", "css", "xml",
        "csv", "log",
    ];

    if let Some(ext) = path.extension() {
        if let Some(ext_str) = ext.to_str() {
            return indexable_extensions.contains(&ext_str.to_lowercase().as_str());
        }
    }

    // Also index files without extension if they look like text
    if let Ok(metadata) = fs::metadata(path) {
        if metadata.len() < 10_000_000 {
            // Skip files larger than 10MB
            return true;
        }
    }

    false
}

async fn index_file(path: &Path) -> Result<u64, Box<dyn std::error::Error>> {
    let content = fs::read_to_string(path)?;
    let size = content.len() as u64;

    // Create memory directory structure
    let memory_dir = get_data_dir().join("memory");
    fs::create_dir_all(&memory_dir)?;

    // Generate a document ID based on the file path
    let doc_id = format!("{}", blake3::hash(path.to_string_lossy().as_bytes()));

    // Store the document (simplified - in production, this would use a proper vector DB)
    let doc_path = memory_dir.join(format!("{}.json", &doc_id[..16]));
    let doc = serde_json::json!({
        "path": path.to_string_lossy(),
        "content": content,
        "indexed_at": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        "size": size,
    });

    fs::write(doc_path, serde_json::to_string(&doc)?)?;

    Ok(size)
}

async fn perform_search(
    query: &str,
    limit: usize,
) -> Result<Vec<SearchResult>, Box<dyn std::error::Error>> {
    let memory_dir = get_data_dir().join("memory");
    let mut results = Vec::new();

    if !memory_dir.exists() {
        return Ok(results);
    }

    let query_lower = query.to_lowercase();
    let entries = fs::read_dir(&memory_dir)?;

    for entry in entries {
        let entry = entry?;
        let path = entry.path();

        if path.extension().map(|e| e == "json").unwrap_or(false) {
            if let Ok(content) = fs::read_to_string(&path) {
                if let Ok(doc) = serde_json::from_str::<serde_json::Value>(&content) {
                    if let Some(doc_content) = doc.get("content").and_then(|v| v.as_str()) {
                        let content_lower = doc_content.to_lowercase();

                        // Simple keyword matching (in production, use vector similarity)
                        if content_lower.contains(&query_lower) {
                            let file_path = doc
                                .get("path")
                                .and_then(|v| v.as_str())
                                .unwrap_or("Unknown")
                                .to_string();

                            let title = Path::new(&file_path)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("Unknown")
                                .to_string();

                            // Extract snippet around match
                            let snippet = extract_snippet(doc_content, &query_lower);

                            // Calculate simple relevance score
                            let occurrences = content_lower.matches(&query_lower).count();
                            let score = (occurrences as f32 * 10.0).min(100.0)
                                / (1.0 + (doc_content.len() as f32 / 10000.0));

                            results.push(SearchResult {
                                title,
                                path: file_path,
                                snippet,
                                score,
                            });
                        }
                    }
                }
            }
        }
    }

    // Sort by score (descending) and limit results
    results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
    results.truncate(limit);

    Ok(results)
}

fn extract_snippet(content: &str, query: &str) -> Option<String> {
    let content_lower = content.to_lowercase();

    if let Some(pos) = content_lower.find(query) {
        let start = pos.saturating_sub(50);
        let end = (pos + query.len() + 100).min(content.len());

        let snippet = &content[start..end];
        let snippet = snippet.replace('\n', " ");

        if start > 0 {
            return Some(format!("...{}...", snippet.trim()));
        } else {
            return Some(snippet.trim().to_string());
        }
    }

    None
}

async fn count_indexed_documents(memory_dir: &Path) -> Result<usize, Box<dyn std::error::Error>> {
    let mut count = 0;

    if memory_dir.exists() {
        let entries = fs::read_dir(memory_dir)?;
        for entry in entries {
            let entry = entry?;
            if entry
                .path()
                .extension()
                .map(|e| e == "json")
                .unwrap_or(false)
            {
                count += 1;
            }
        }
    }

    Ok(count)
}

async fn calculate_index_size(memory_dir: &Path) -> Result<u64, Box<dyn std::error::Error>> {
    let mut total_size = 0u64;

    if memory_dir.exists() {
        let entries = fs::read_dir(memory_dir)?;
        for entry in entries {
            let entry = entry?;
            if let Ok(metadata) = entry.metadata() {
                total_size += metadata.len();
            }
        }
    }

    Ok(total_size)
}

async fn update_index_metadata(
    files_indexed: usize,
    bytes_indexed: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    let memory_dir = get_data_dir().join("memory");
    fs::create_dir_all(&memory_dir)?;

    let metadata_path = memory_dir.join("metadata.json");

    let mut metadata: IndexMetadata = if metadata_path.exists() {
        let content = fs::read_to_string(&metadata_path)?;
        serde_json::from_str(&content).unwrap_or_default()
    } else {
        IndexMetadata::default()
    };

    metadata.last_indexed_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    metadata.total_files_indexed += files_indexed;
    metadata.total_bytes_indexed += bytes_indexed;

    fs::write(metadata_path, serde_json::to_string_pretty(&metadata)?)?;

    Ok(())
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];

    if bytes == 0 {
        return "0 B".to_string();
    }

    let exp = (bytes as f64).log(1024.0).min(UNITS.len() as f64 - 1.0) as usize;
    let value = bytes as f64 / 1024f64.powi(exp as i32);

    format!("{:.2} {}", value, UNITS[exp])
}

// Add blake3 dependency for hashing
use blake3;
