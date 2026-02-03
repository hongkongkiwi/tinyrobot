//! PDF Processing Module
//!
//! Provides PDF document parsing and text extraction capabilities:
//!
//! - **PdfDocument**: High-level PDF document handling
//! - **PdfPage**: Individual page operations
//! - **PdfExtractor**: Text extraction from PDF documents
//!
//! # Example
//!
//! ```ignore
//! use tinyrobot::media::pdf::{PdfDocument, PdfConfig};
//!
//! // Load a PDF from file
//! let doc = PdfDocument::load("document.pdf").await?;
//!
//! // Get document info
//! println!("Pages: {}", doc.num_pages());
//! println!("Title: {:?}", doc.title());
//!
//! // Extract text from all pages
//! let text = doc.extract_text().await?;
//!
//! // Extract text from specific pages
//! let page_text = doc.extract_page_text(0).await?;
//!
//! // Search within document
//! let matches = doc.search("rust").await?;
//! ```

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use thiserror::Error;

/// PDF processing configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfConfig {
    /// Maximum number of pages to process (0 = unlimited)
    pub max_pages: usize,
    /// Extract images from pages
    pub extract_images: bool,
    /// Include metadata in extraction
    pub include_metadata: bool,
    /// Text extraction options
    pub text_options: TextExtractOptions,
}

impl Default for PdfConfig {
    fn default() -> Self {
        Self {
            max_pages: 100,
            extract_images: false,
            include_metadata: true,
            text_options: TextExtractOptions::default(),
        }
    }
}

/// Text extraction options
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextExtractOptions {
    /// Include page numbers in output
    pub include_page_numbers: bool,
    /// Join items with whitespace
    pub join_items: bool,
    /// Preserve line breaks
    pub preserve_line_breaks: bool,
    /// Minimum text length per item
    pub min_item_length: usize,
}

impl Default for TextExtractOptions {
    fn default() -> Self {
        Self {
            include_page_numbers: false,
            join_items: true,
            preserve_line_breaks: true,
            min_item_length: 1,
        }
    }
}

/// PDF processing errors
#[derive(Error, Debug)]
pub enum PdfError {
    #[error("Failed to load PDF: {0}")]
    LoadError(String),

    #[error("PDF parsing error: {0}")]
    ParseError(String),

    #[error("Page {page} not found (document has {total} pages)")]
    PageNotFound { page: usize, total: usize },

    #[error("Text extraction failed: {0}")]
    TextExtractionError(String),

    #[error("Metadata extraction failed: {0}")]
    MetadataError(String),

    #[error("Image extraction failed: {0}")]
    ImageError(String),

    #[error("Search error: {0}")]
    SearchError(String),

    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),

    #[error("Invalid PDF: {0}")]
    InvalidPdf(String),
}

/// PDF metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfMetadata {
    /// Document title
    pub title: Option<String>,
    /// Author name
    pub author: Option<String>,
    /// Subject
    pub subject: Option<String>,
    /// Keywords
    pub keywords: Option<String>,
    /// Creator application
    pub creator: Option<String>,
    /// Producer application
    pub producer: Option<String>,
    /// Creation date
    pub creation_date: Option<String>,
    /// Modification date
    pub mod_date: Option<String>,
    /// Number of pages
    pub num_pages: usize,
    /// Number of images
    pub num_images: Option<usize>,
    /// Document is encrypted
    pub is_encrypted: bool,
    /// Document version
    pub version: Option<String>,
}

/// Page information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfPageInfo {
    /// Page number (0-indexed)
    pub page_number: usize,
    /// Page width in points
    pub width: f32,
    /// Page height in points
    pub height: f32,
    /// Rotation angle (0, 90, 180, 270)
    pub rotation: i32,
}

/// Text content from a page
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageText {
    /// Page number (0-indexed)
    pub page: usize,
    /// Text content
    pub text: String,
    /// Word count
    pub word_count: usize,
}

/// Search result in document
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    /// Page number where match was found
    pub page: usize,
    /// Context around the match
    pub context: String,
    /// Character position of match start
    pub position: usize,
    /// Match text
    pub match_text: String,
}

/// Image extracted from PDF
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfImage {
    /// Page number where image was found
    pub page: usize,
    /// Image data
    pub data: Vec<u8>,
    /// Image format (png, jpeg, etc.)
    pub format: String,
    /// Image width
    pub width: u32,
    /// Image height
    pub height: u32,
    /// Color space
    pub color_space: Option<String>,
}

/// PDF text extractor trait
#[async_trait]
pub trait PdfTextExtractor: Send + Sync {
    /// Extract text from the PDF
    async fn extract_text(&self, config: &PdfConfig) -> Result<String, PdfError>;

    /// Extract text from specific pages
    async fn extract_page_text(&self, page: usize, config: &PdfConfig) -> Result<PageText, PdfError>;

    /// Extract text from a range of pages
    async fn extract_page_range(
        &self,
        start_page: usize,
        end_page: usize,
        config: &PdfConfig,
    ) -> Result<Vec<PageText>, PdfError>;

    /// Search within document
    async fn search(&self, query: &str, config: &PdfConfig) -> Result<Vec<SearchResult>, PdfError>;
}

/// PDF document interface
#[async_trait]
pub trait PdfDocument: Send + Sync {
    /// Get the number of pages
    fn num_pages(&self) -> usize;

    /// Get document metadata
    async fn metadata(&self) -> Result<PdfMetadata, PdfError>;

    /// Get information about a specific page
    async fn page_info(&self, page: usize) -> Result<PdfPageInfo, PdfError>;

    /// Get text extractor
    fn text_extractor(&self) -> Arc<dyn PdfTextExtractor>;

    /// Search within document
    async fn search(&self, query: &str, config: &PdfConfig) -> Result<Vec<SearchResult>, PdfError>;

    /// Extract images from pages
    async fn extract_images(&self, config: &PdfConfig) -> Result<Vec<PdfImage>, PdfError>;
}

/// Configuration for PDF loading
#[derive(Debug, Clone)]
pub struct LoadConfig {
    /// Password for encrypted PDFs
    pub password: Option<String>,
    /// Processing configuration
    pub pdf_config: PdfConfig,
}

impl Default for LoadConfig {
    fn default() -> Self {
        Self {
            password: None,
            pdf_config: PdfConfig::default(),
        }
    }
}
