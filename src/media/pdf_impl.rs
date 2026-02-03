//! PDF Document Implementation
//!
//! This module provides the concrete PDF document implementation using
//! the `lopdf` crate for PDF processing.

use super::pdf::{
    LoadConfig, PdfConfig, PdfDocument, PdfError, PdfImage, PdfMetadata, PdfPageInfo,
    PdfTextExtractor, SearchResult, TextExtractOptions, PageText,
};
use async_trait::async_trait;
use lopdf::Document;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use tempfile::TempDir;
use tokio::fs::{self, File as AsyncFile};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use url::Url;

/// PDF text extractor implementation
#[derive(Debug)]
pub struct LopdfTextExtractor {
    document: Arc<Mutex<Document>>,
    page_count: usize,
}

impl LopdfTextExtractor {
    /// Create a new text extractor from a document
    fn new(document: Arc<Mutex<Document>>, page_count: usize) -> Self {
        Self {
            document,
            page_count,
        }
    }

    /// Extract text from a page using lopdf
    async fn extract_page_text_lopdf(
        &self,
        page: usize,
        options: &TextExtractOptions,
    ) -> Result<String, PdfError> {
        let doc = self.document.lock().map_err(|e| PdfError::ParseError(e.to_string()))?;

        if page >= self.page_count {
            return Err(PdfError::PageNotFound {
                page,
                total: self.page_count,
            });
        }

        // Get page content - lopdf 0.34 uses HashMap<u32, (u32, u16)>
        let pages = doc.get_pages();
        let &(page_id, _) = pages.get(&(page as u32 + 1))
            .ok_or_else(|| PdfError::PageNotFound { page, total: self.page_count })?;

        // Extract text content from page - lopdf 0.34 returns Result<String>
        let text_content = doc.extract_text(std::slice::from_ref(&page_id))
            .map_err(|e| PdfError::TextExtractionError(e.to_string()))?;

        // Apply options
        let result = if options.preserve_line_breaks {
            text_content
        } else {
            text_content.replace('\n', " ")
        };

        Ok(result)
    }
}

#[async_trait]
impl PdfTextExtractor for LopdfTextExtractor {
    async fn extract_text(&self, config: &PdfConfig) -> Result<String, PdfError> {
        let mut all_text = Vec::new();

        for page in 0..self.page_count {
            if config.max_pages > 0 && page >= config.max_pages {
                break;
            }

            let page_text = self.extract_page_text(page, config).await?;
            all_text.push(page_text.text);

            if config.text_options.include_page_numbers {
                all_text.push(format!("[Page {}]", page + 1));
            }
        }

        Ok(all_text.join("\n"))
    }

    async fn extract_page_text(&self, page: usize, config: &PdfConfig) -> Result<super::pdf::PageText, PdfError> {
        let text = self.extract_page_text_lopdf(page, &config.text_options).await?;

        let word_count = text.split_whitespace().count();

        Ok(super::pdf::PageText {
            page,
            text,
            word_count,
        })
    }

    async fn search(&self, query: &str, config: &PdfConfig) -> Result<Vec<SearchResult>, PdfError> {
        let full_text = self.extract_text(config).await?;

        let mut results = Vec::new();
        let query_lower = query.to_lowercase();
        let text_lower = full_text.to_lowercase();

        let mut search_pos = 0;

        while let Some(match_pos) = text_lower[search_pos..].find(&query_lower) {
            let abs_pos = search_pos + match_pos;

            // Get context around the match
            let start = abs_pos.saturating_sub(50);
            let end = (abs_pos + query.len() + 50).min(full_text.len());

            let context = &full_text[start..end];

            // Find page number (approximate based on page markers)
            let page = find_page_for_position(&full_text, abs_pos);

            results.push(SearchResult {
                page,
                context: context.to_string(),
                position: abs_pos,
                match_text: query.to_string(),
            });

            // Move search position forward
            search_pos = abs_pos + query.len();
        }

        Ok(results)
    }

    async fn extract_page_range(
        &self,
        start_page: usize,
        end_page: usize,
        config: &PdfConfig,
    ) -> Result<Vec<PageText>, PdfError> {
        let mut results = Vec::new();

        for page in start_page..end_page.min(self.page_count) {
            let page_text = self.extract_page_text(page, config).await?;
            results.push(page_text);
        }

        Ok(results)
    }
}

/// Find the page number for a character position
fn find_page_for_position(text: &str, position: usize) -> usize {
    // Look for page markers
    let marker = "[Page ";
    let mut page = 0;

    let mut search_start = 0;
    while let Some(pos) = text[search_start..].find(marker) {
        let abs_pos = search_start + pos;
        if abs_pos >= position {
            break;
        }

        // Parse page number
        if let Some(end_pos) = text[abs_pos + marker.len()..].find(']') {
            if let Ok(p) = text[abs_pos + marker.len()..abs_pos + marker.len() + end_pos].parse::<usize>() {
                page = p;
            }
        }
        search_start = abs_pos + 1;
    }

    page.saturating_sub(1)
}

/// Simple PDF text extractor fallback for when lopdf text extraction fails
#[derive(Debug)]
pub struct SimplePdfTextExtractor {
    document: Arc<Mutex<Document>>,
    page_count: usize,
}

impl SimplePdfTextExtractor {
    fn new(document: Arc<Mutex<Document>>, page_count: usize) -> Self {
        Self {
            document,
            page_count,
        }
    }
}

#[async_trait]
impl PdfTextExtractor for SimplePdfTextExtractor {
    async fn extract_text(&self, config: &PdfConfig) -> Result<String, PdfError> {
        let mut all_text = Vec::new();

        for page in 0..self.page_count {
            if config.max_pages > 0 && page >= config.max_pages {
                break;
            }

            let page_text = self.extract_page_text(page, config).await?;
            all_text.push(page_text.text);

            if config.text_options.include_page_numbers {
                all_text.push(format!("[Page {}]", page + 1));
            }
        }

        Ok(all_text.join("\n"))
    }

    async fn extract_page_text(&self, page: usize, config: &PdfConfig) -> Result<super::pdf::PageText, PdfError> {
        let doc = self.document.lock().map_err(|e| PdfError::ParseError(e.to_string()))?;

        if page >= self.page_count {
            return Err(PdfError::PageNotFound {
                page,
                total: self.page_count,
            });
        }

        // Get page ID from pages HashMap
        let pages = doc.get_pages();
        let &(page_id, _) = pages.get(&(page as u32 + 1))
            .ok_or_else(|| PdfError::PageNotFound { page, total: self.page_count })?;

        // Extract text - lopdf 0.34 returns Result<String>
        let text_content = doc.extract_text(std::slice::from_ref(&page_id))
            .map_err(|e| PdfError::TextExtractionError(e.to_string()))?;

        let word_count = text_content.split_whitespace().count();

        let result = if config.text_options.preserve_line_breaks {
            text_content
        } else {
            text_content.replace('\n', " ")
        };

        Ok(super::pdf::PageText {
            page,
            text: result,
            word_count,
        })
    }

    async fn search(&self, query: &str, config: &PdfConfig) -> Result<Vec<SearchResult>, PdfError> {
        let full_text = self.extract_text(config).await?;

        let mut results = Vec::new();
        let query_lower = query.to_lowercase();
        let text_lower = full_text.to_lowercase();

        let mut search_pos = 0;

        while let Some(match_pos) = text_lower[search_pos..].find(&query_lower) {
            let abs_pos = search_pos + match_pos;

            let start = abs_pos.saturating_sub(50);
            let end = (abs_pos + query.len() + 50).min(full_text.len());

            let context = &full_text[start..end];
            let page = find_page_for_position(&full_text, abs_pos);

            results.push(SearchResult {
                page,
                context: context.to_string(),
                position: abs_pos,
                match_text: query.to_string(),
            });

            search_pos = abs_pos + query.len();
        }

        Ok(results)
    }

    async fn extract_page_range(
        &self,
        start_page: usize,
        end_page: usize,
        config: &PdfConfig,
    ) -> Result<Vec<PageText>, PdfError> {
        let mut results = Vec::new();

        for page in start_page..end_page.min(self.page_count) {
            let page_text = self.extract_page_text(page, config).await?;
            results.push(page_text);
        }

        Ok(results)
    }
}

/// Load a PDF document from a file path
pub async fn load(path: &Path) -> Result<LopdfDocument, PdfError> {
    let data = fs::read(path)
        .await
        .map_err(|e| PdfError::LoadError(e.to_string()))?;

    from_bytes(&data, path.to_string_lossy().to_string()).await
}

/// Load a PDF document from bytes
pub async fn from_bytes(data: &[u8], source: String) -> Result<LopdfDocument, PdfError> {
    let doc = Document::load_mem(data)
        .map_err(|e| PdfError::LoadError(e.to_string()))?;

    let page_count = doc.get_pages().len();

    Ok(LopdfDocument {
        document: Arc::new(Mutex::new(doc)),
        source,
        page_count,
    })
}

/// Compute a hash for caching from URL
fn compute_url_hash(url: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(url);
    format!("{:x}", hasher.finalize())
}

/// Load a PDF document from a URL with caching
pub async fn load_url(url: &Url, cache_dir: Option<&Path>) -> Result<LopdfDocument, PdfError> {
    // Check cache first
    if let Some(cache) = cache_dir {
        let cache_path = cache.join(format!("pdf_{}.pdf", compute_url_hash(url.as_str())));
        if cache_path.exists() {
            return load(&cache_path).await;
        }

        // Download and cache
        let response = reqwest::get(url.as_str())
            .await
            .map_err(|e| PdfError::LoadError(e.to_string()))?;

        let bytes = response.bytes()
            .await
            .map_err(|e| PdfError::LoadError(e.to_string()))?;

        // Save to cache
        fs::create_dir_all(cache)
            .await
            .map_err(|e| PdfError::LoadError(e.to_string()))?;

        let mut file = AsyncFile::create(&cache_path)
            .await
            .map_err(|e| PdfError::LoadError(e.to_string()))?;

        file.write_all(&bytes)
            .await
            .map_err(|e| PdfError::LoadError(e.to_string()))?;

        return from_bytes(&bytes, url.to_string()).await;
    }

    // No cache - download directly
    let response = reqwest::get(url.as_str())
        .await
        .map_err(|e| PdfError::LoadError(e.to_string()))?;

    let bytes = response.bytes()
        .await
        .map_err(|e| PdfError::LoadError(e.to_string()))?;

    from_bytes(&bytes, url.to_string()).await
}

/// In-memory PDF document wrapper
#[derive(Debug)]
pub struct LopdfDocument {
    document: Arc<Mutex<Document>>,
    source: String,
    page_count: usize,
}

impl LopdfDocument {
    /// Create a new LopdfDocument
    pub fn new(document: Document, source: String) -> Self {
        let page_count = document.get_pages().len();
        Self {
            document: Arc::new(Mutex::new(document)),
            source,
            page_count,
        }
    }
}

#[async_trait]
impl PdfDocument for LopdfDocument {
    fn num_pages(&self) -> usize {
        self.page_count
    }

    async fn metadata(&self) -> Result<PdfMetadata, PdfError> {
        let doc = self.document.lock().map_err(|e| PdfError::ParseError(e.to_string()))?;
        Ok(extract_metadata(&doc, self.page_count))
    }

    async fn page_info(&self, page: usize) -> Result<PdfPageInfo, PdfError> {
        if page >= self.page_count {
            return Err(PdfError::PageNotFound {
                page,
                total: self.page_count,
            });
        }

        // lopdf doesn't expose page dimensions directly through a simple API
        // Use default letter size as fallback
        let width = 612.0; // 8.5 inches at 72 DPI
        let height = 792.0; // 11 inches at 72 DPI

        Ok(PdfPageInfo {
            page_number: page,
            width,
            height,
            rotation: 0,
        })
    }

    fn text_extractor(&self) -> Arc<dyn PdfTextExtractor> {
        Arc::new(LopdfTextExtractor::new(
            Arc::clone(&self.document),
            self.page_count,
        ))
    }

    async fn search(&self, query: &str, config: &PdfConfig) -> Result<Vec<SearchResult>, PdfError> {
        let extractor = self.text_extractor();
        extractor.search(query, config).await
    }

    async fn extract_images(&self, _config: &PdfConfig) -> Result<Vec<PdfImage>, PdfError> {
        // Image extraction from PDF is complex and requires additional libraries
        Ok(vec![])
    }
}

/// Extract metadata from a lopdf document
fn extract_metadata(doc: &Document, page_count: usize) -> PdfMetadata {
    // lopdf 0.34 has version as String directly
    let version = Some(doc.version.clone());

    PdfMetadata {
        title: None,
        author: None,
        subject: None,
        keywords: None,
        creator: None,
        producer: None,
        creation_date: None,
        mod_date: None,
        num_pages: page_count,
        num_images: None,
        is_encrypted: doc.is_encrypted(),
        version,
    }
}
