//! PDF Tool
//!
//! Tool for parsing and extracting information from PDF documents.
//! Provides capabilities to load PDFs from URLs or files, extract text content,
//! get page count and metadata, and search within documents.

use super::{Tool, ToolOutput};
use crate::media::pdf::{
    LoadConfig, PdfConfig, PdfDocument, TextExtractOptions,
};
use crate::media::pdf_impl::{load, LopdfDocument};
use crate::tools::{BoxFuture, Result, ToolError};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Mutex;

/// Tool for processing PDF documents
pub struct PdfTool {
    /// Currently loaded document
    document: Arc<Mutex<Option<Arc<dyn PdfDocument>>>>,
    /// Cache directory for downloaded PDFs
    cache_dir: std::path::PathBuf,
}

impl PdfTool {
    /// Create a new PDF tool
    pub fn new() -> Self {
        let cache_dir = dirs::cache_dir()
            .unwrap_or(std::path::PathBuf::from("/tmp"))
            .join("carapace-pdf");

        // Create cache directory if it doesn't exist
        let _ = std::fs::create_dir_all(&cache_dir);

        Self {
            document: Arc::new(Mutex::new(None)),
            cache_dir,
        }
    }

    /// Get the cache path for a URL
    fn cache_path(&self, url: &str) -> std::path::PathBuf {
        use sha2::{Digest, Sha256};

        let mut hasher = Sha256::new();
        hasher.update(url.as_bytes());
        let result = hasher.finalize();

        self.cache_dir.join(format!("{:x}.pdf", result))
    }
}

impl Default for PdfTool {
    fn default() -> Self {
        Self::new()
    }
}

impl Tool for PdfTool {
    fn name(&self) -> &str {
        "pdf"
    }

    fn description(&self) -> &str {
        "Load and extract content from PDF documents. Supports loading from URLs or local files, \
         extracting text content, retrieving page count and metadata, and searching within documents."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "action": {
                    "type": "string",
                    "description": "Action to perform",
                    "enum": ["load", "load_url", "load_file", "extract_text", "extract_page", "metadata", "search", "page_info", "pages", "unload"],
                    "default": "load"
                },
                "source": {
                    "type": "string",
                    "description": "URL or file path of the PDF (for load, load_url, load_file actions)"
                },
                "page": {
                    "type": "integer",
                    "description": "Page number (0-indexed) for page-specific operations",
                    "default": 0,
                    "minimum": 0
                },
                "start_page": {
                    "type": "integer",
                    "description": "Start page for range extraction (0-indexed)",
                    "default": 0,
                    "minimum": 0
                },
                "end_page": {
                    "type": "integer",
                    "description": "End page for range extraction (0-indexed, inclusive)",
                    "default": null
                },
                "query": {
                    "type": "string",
                    "description": "Search query for the search action"
                },
                "max_pages": {
                    "type": "integer",
                    "description": "Maximum number of pages to process (0 = unlimited)",
                    "default": 100,
                    "minimum": 0
                },
                "include_page_numbers": {
                    "type": "boolean",
                    "description": "Include page numbers in extracted text",
                    "default": false
                },
                "password": {
                    "type": "string",
                    "description": "Password for encrypted PDFs",
                    "default": null
                }
            },
            "required": ["action"]
        })
    }

    fn requires_approval(&self) -> bool {
        false
    }

    fn category(&self) -> Option<&str> {
        Some("document")
    }

    fn execute(
        &self,
        params: serde_json::Value,
    ) -> BoxFuture<'_, Result<ToolOutput>> {
        Box::pin(async move {
            let action = params
                .get("action")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ToolError::InvalidParameters("action required".to_string()))?;

            let mut doc_guard = self.document.lock().await;
            let doc = doc_guard.as_ref();

            match action {
                "load" | "load_url" => {
                    let source = params
                        .get("source")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| ToolError::InvalidParameters("source required".to_string()))?;

                    let password = params.get("password").and_then(|v| v.as_str());

                    let _load_config = LoadConfig {
                        password: password.map(|s| s.to_string()),
                        pdf_config: PdfConfig::default(),
                    };

                    // Try loading from URL first
                    if source.starts_with("http://") || source.starts_with("https://") {
                        let cache_path = self.cache_path(source);

                        // Check if cached
                        if cache_path.exists() {
                            tracing::info!("Loading PDF from cache: {}", source);
                        } else {
                            tracing::info!("Downloading PDF from: {}", source);

                            // Download the PDF
                            let client = reqwest::Client::builder()
                                .build()
                                .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                            let response = client.get(source)
                                .send()
                                .await
                                .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                            if !response.status().is_success() {
                                return Err(ToolError::ExecutionError(
                                    format!("HTTP error: {}", response.status())
                                ));
                            }

                            let bytes = response.bytes()
                                .await
                                .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                            // Save to cache
                            tokio::fs::write(&cache_path, &bytes)
                                .await
                                .map_err(|e| ToolError::ExecutionError(e.to_string()))?;
                        }

                        let new_doc = load(&cache_path)
                            .await
                            .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                        *doc_guard = Some(Arc::new(new_doc));

                        Ok(ToolOutput::success(format!(
                            "Loaded PDF from URL: {}",
                            source
                        )))
                    } else {
                        // Try as file path
                        let path = Path::new(source);
                        if !path.exists() {
                            return Err(ToolError::ExecutionError(
                                format!("File not found: {}", source)
                            ));
                        }

                        let new_doc = load(path)
                            .await
                            .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                        *doc_guard = Some(Arc::new(new_doc));

                        Ok(ToolOutput::success(format!(
                            "Loaded PDF from file: {}",
                            source
                        )))
                    }
                }

                "load_file" => {
                    let source = params
                        .get("source")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| ToolError::InvalidParameters("source required".to_string()))?;

                    let path = Path::new(source);
                    if !path.exists() {
                        return Err(ToolError::ExecutionError(
                            format!("File not found: {}", source)
                        ));
                    }

                    let password = params.get("password").and_then(|v| v.as_str());

                    let _load_config = LoadConfig {
                        password: password.map(|s| s.to_string()),
                        pdf_config: PdfConfig::default(),
                    };

                    let new_doc = load(path)
                        .await
                        .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                    *doc_guard = Some(Arc::new(new_doc));

                    Ok(ToolOutput::success(format!(
                        "Loaded PDF from file: {}",
                        source
                    )))
                }

                "extract_text" => {
                    let doc = doc.as_ref()
                        .ok_or_else(|| ToolError::ExecutionError("No PDF loaded. Use load action first.".to_string()))?;

                    let max_pages = params
                        .get("max_pages")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(100) as usize;

                    let include_page_numbers = params
                        .get("include_page_numbers")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);

                    let config = PdfConfig {
                        max_pages,
                        include_metadata: true,
                        text_options: TextExtractOptions {
                            include_page_numbers,
                            ..Default::default()
                        },
                        ..Default::default()
                    };

                    let extractor = doc.text_extractor();
                    let text = extractor.extract_text(&config)
                        .await
                        .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                    Ok(ToolOutput::success(text))
                }

                "extract_page" => {
                    let doc = doc.as_ref()
                        .ok_or_else(|| ToolError::ExecutionError("No PDF loaded. Use load action first.".to_string()))?;

                    let page = params
                        .get("page")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as usize;

                    let config = PdfConfig::default();

                    let extractor = doc.text_extractor();
                    let page_text = extractor.extract_page_text(page, &config)
                        .await
                        .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                    let result = json!({
                        "page": page_text.page,
                        "text": page_text.text,
                        "word_count": page_text.word_count
                    });

                    Ok(ToolOutput::success(result.to_string()))
                }

                "extract_range" => {
                    let doc = doc.as_ref()
                        .ok_or_else(|| ToolError::ExecutionError("No PDF loaded. Use load action first.".to_string()))?;

                    let start_page = params
                        .get("start_page")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as usize;

                    let end_page = params
                        .get("end_page")
                        .and_then(|v| v.as_u64())
                        .map(|v| v as usize)
                        .unwrap_or(doc.num_pages().saturating_sub(1));

                    let config = PdfConfig::default();

                    let extractor = doc.text_extractor();
                    let pages = extractor.extract_page_range(start_page, end_page, &config)
                        .await
                        .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                    let result = json!({
                        "pages": pages,
                        "total_pages": pages.len()
                    });

                    Ok(ToolOutput::success(result.to_string()))
                }

                "metadata" => {
                    let doc = doc.as_ref()
                        .ok_or_else(|| ToolError::ExecutionError("No PDF loaded. Use load action first.".to_string()))?;

                    let metadata = doc.metadata()
                        .await
                        .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                    let result = json!({
                        "title": metadata.title,
                        "author": metadata.author,
                        "subject": metadata.subject,
                        "keywords": metadata.keywords,
                        "creator": metadata.creator,
                        "producer": metadata.producer,
                        "creation_date": metadata.creation_date,
                        "mod_date": metadata.mod_date,
                        "num_pages": metadata.num_pages,
                        "is_encrypted": metadata.is_encrypted,
                        "version": metadata.version
                    });

                    Ok(ToolOutput::success(result.to_string()))
                }

                "search" => {
                    let doc = doc.as_ref()
                        .ok_or_else(|| ToolError::ExecutionError("No PDF loaded. Use load action first.".to_string()))?;

                    let query = params
                        .get("query")
                        .and_then(|v| v.as_str())
                        .ok_or_else(|| ToolError::InvalidParameters("query required".to_string()))?;

                    let config = PdfConfig::default();

                    let results = doc.search(query, &config)
                        .await
                        .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                    let result = json!({
                        "query": query,
                        "results": results,
                        "total_matches": results.len()
                    });

                    Ok(ToolOutput::success(result.to_string()))
                }

                "page_info" => {
                    let doc = doc.as_ref()
                        .ok_or_else(|| ToolError::ExecutionError("No PDF loaded. Use load action first.".to_string()))?;

                    let page = params
                        .get("page")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0) as usize;

                    let page_info = doc.page_info(page)
                        .await
                        .map_err(|e| ToolError::ExecutionError(e.to_string()))?;

                    let result = json!({
                        "page": page_info.page_number,
                        "width": page_info.width,
                        "height": page_info.height,
                        "rotation": page_info.rotation
                    });

                    Ok(ToolOutput::success(result.to_string()))
                }

                "pages" => {
                    let doc = doc.as_ref()
                        .ok_or_else(|| ToolError::ExecutionError("No PDF loaded. Use load action first.".to_string()))?;

                    let num_pages = doc.num_pages();

                    Ok(ToolOutput::success(json!({
                        "num_pages": num_pages
                    }).to_string()))
                }

                "unload" => {
                    *doc_guard = None;
                    Ok(ToolOutput::success("PDF unloaded".to_string()))
                }

                _ => Err(ToolError::InvalidParameters(
                    format!("Unknown action: {}", action)
                )),
            }
        })
    }
}
