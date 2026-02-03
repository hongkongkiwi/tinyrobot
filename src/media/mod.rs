//!
//! # PDF Processing
//!
//! Provides PDF document parsing and text extraction:
//!
//! - **PdfDocument**: High-level PDF document handling
//! - **PdfPage**: Individual page operations
//! - **Text extraction**: Extract text content from PDF pages
//! - **Metadata**: Read document metadata and properties
//! - **Search**: Search within PDF documents
//!

pub mod fetch;
pub mod store;
pub mod pdf;
pub mod pdf_impl;

// Re-export commonly used types
pub use fetch::{
    FetchConfig, FetchError, FetchResult, MediaFetcher, DEFAULT_FETCH_TIMEOUT_MS, DEFAULT_MAX_SIZE,
    MAX_FETCH_TIMEOUT_MS, MAX_URL_LENGTH,
};
pub use store::{
    MediaMetadata, MediaStore, StoreConfig, StoreError, DEFAULT_CLEANUP_INTERVAL_SECS,
    DEFAULT_MAX_FILE_SIZE, DEFAULT_TTL_SECS,
};
// Re-export PDF types
pub use pdf::{
    LoadConfig, PdfConfig, PdfError, PdfImage, PdfMetadata, PdfPageInfo, PdfTextExtractor,
    SearchResult, TextExtractOptions,
};
