//! Decide whether a file is Markdown, DocLang, DoclingDocument JSON, or a raw
//! document that needs the optional Docling bridge.

use std::path::Path;

use serde_json::Value;

use crate::doclang;
use crate::docling_document::{self, is_docling_document};
use crate::evidence::sha256_hex;
use crate::ingest::{ingest_source, Manifest};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceClass {
    Markdown,
    DocLang,
    DoclingDocument,
    NeedsDocling,
}

pub enum Freshness {
    Parsed(Box<Manifest>),
    /// Raw bytes lean-anything does not parse. `source_hash` is the SHA-256 of those bytes.
    Binary {
        source_hash: String,
    },
    Invalid(String),
}

const DOCLING_EXTENSIONS: &[&str] = &[
    "pdf", "doc", "docx", "ppt", "pptx", "xls", "xlsx", "xlsm", "html", "htm", "xhtml", "tex",
    "latex", "xbrl", "ixbrl", "xml", "odt", "ods", "odp", "epub", "rtf", "csv", "png", "jpg",
    "jpeg", "tif", "tiff", "bmp", "webp", "gif",
];

pub fn classify(path: &Path, bytes: &[u8]) -> SourceClass {
    let ext = extension(path);
    if ext == "dmn" {
        return SourceClass::Markdown;
    }
    if ext == "dclg" {
        return SourceClass::DocLang;
    }
    if ext == "json" {
        return if json_is_docling(bytes) {
            SourceClass::DoclingDocument
        } else {
            SourceClass::Markdown
        };
    }
    if matches!(ext.as_str(), "md" | "markdown" | "txt" | "text") {
        return SourceClass::Markdown;
    }
    if looks_like_doclang(bytes) && !matches!(ext.as_str(), "html" | "htm" | "xhtml") {
        return SourceClass::DocLang;
    }
    if DOCLING_EXTENSIONS.contains(&ext.as_str()) {
        return SourceClass::NeedsDocling;
    }
    if ext.is_empty() && json_is_docling(bytes) {
        return SourceClass::DoclingDocument;
    }
    SourceClass::Markdown
}

pub fn fresh_manifest(source_name: &str, bytes: &[u8]) -> Freshness {
    let path = Path::new(source_name);
    match classify(path, bytes) {
        SourceClass::Markdown => match std::str::from_utf8(bytes) {
            Ok(text) => match ingest_source(source_name, text) {
                Ok(manifest) => Freshness::Parsed(Box::new(manifest)),
                Err(err) => Freshness::Invalid(err.to_string()),
            },
            Err(_) => Freshness::Invalid(format!("source `{source_name}` is not valid UTF-8")),
        },
        SourceClass::DocLang => match std::str::from_utf8(bytes) {
            Ok(text) => match doclang::parse(source_name, text) {
                Ok(manifest) => Freshness::Parsed(Box::new(manifest)),
                Err(err) => Freshness::Invalid(err),
            },
            Err(_) => {
                Freshness::Invalid(format!("DocLang source `{source_name}` is not valid UTF-8"))
            }
        },
        SourceClass::DoclingDocument => match std::str::from_utf8(bytes) {
            Ok(text) => match docling_document::parse(source_name, text) {
                Ok(manifest) => Freshness::Parsed(Box::new(manifest)),
                Err(err) => Freshness::Invalid(err),
            },
            Err(_) => Freshness::Invalid(format!(
                "DoclingDocument `{source_name}` is not valid UTF-8"
            )),
        },
        SourceClass::NeedsDocling => Freshness::Binary {
            source_hash: format!("sha256:{}", sha256_hex(bytes)),
        },
    }
}

pub fn raw_hash(bytes: &[u8]) -> String {
    format!("sha256:{}", sha256_hex(bytes))
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn looks_like_doclang(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(8192)];
    let text = String::from_utf8_lossy(head);
    text.contains("<doclang") || text.contains(":doclang")
}

fn json_is_docling(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let text = text.trim_start_matches('\u{feff}').trim();
    if !text.starts_with('{') {
        return false;
    }
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    is_docling_document(&value)
}
