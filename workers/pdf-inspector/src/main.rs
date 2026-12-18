//! Isolated document inspection worker (TASK 006 remainder, ADR-008 partial).
//!
//! Reads exactly one untrusted document from stdin, extracts basic
//! metadata (title/author/page count), and writes one JSON object to
//! stdout. It has no network code and no filesystem access beyond
//! stdin/stdout; the parent enforces a wall-clock timeout and memory is
//! bounded by the import size limit applied before spawning. Full
//! per-platform sandboxing (seccomp/landlock/AppContainer) remains
//! ADR-008 future work — process isolation is the current boundary.
//!
//! Exit codes: 0 = inspected (fields may be null), 2 = unparsable input.

#![forbid(unsafe_code)]

use serde::Serialize;
use std::io::{self, Read, Write};

#[derive(Debug, Default, Serialize)]
struct Metadata {
    format: String,
    title: Option<String>,
    author: Option<String>,
    page_count: Option<u64>,
}

fn decode_pdf_string(bytes: &[u8]) -> Option<String> {
    // PDFDocEncoding/UTF-16BE text strings. lopdf hands us raw bytes;
    // a UTF-16BE BOM is the common structured case, otherwise lossy
    // Latin-1-ish decoding is good enough for display metadata.
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let mut units = Vec::new();
        let mut index = 2;
        while index + 1 < bytes.len() {
            units.push(u16::from_be_bytes([bytes[index], bytes[index + 1]]));
            index += 2;
        }
        let text = String::from_utf16_lossy(&units);
        let trimmed = text.trim().to_string();
        return (!trimmed.is_empty()).then_some(trimmed);
    }
    let text: String = bytes.iter().map(|b| *b as char).collect();
    let trimmed = text.trim().to_string();
    (!trimmed.is_empty()).then_some(trimmed)
}

fn inspect_pdf(data: &[u8]) -> Result<Metadata, String> {
    // Belt and braces: a parser panic on hostile input must surface as a
    // clean inspection failure, never crash the worker parent-side.
    let loaded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        lopdf::Document::load_mem(data)
    }));
    let document = match loaded {
        Ok(Ok(document)) => document,
        Ok(Err(error)) => return Err(format!("pdf parse failed: {error}")),
        Err(_) => return Err("pdf parse panicked on malformed input".to_string()),
    };
    let page_count = document.get_pages().len() as u64;
    let (mut title, mut author) = (None, None);
    if let Ok(info) = document.trailer.get(b"Info") {
        if let Ok(reference) = info.as_reference() {
            if let Ok(Ok(dict)) = document.get_object(reference).map(|o| o.as_dict()) {
                if let Ok(lopdf::Object::String(raw, _)) = dict.get(b"Title") {
                    title = decode_pdf_string(raw);
                }
                if let Ok(lopdf::Object::String(raw, _)) = dict.get(b"Author") {
                    author = decode_pdf_string(raw);
                }
            }
        }
    }
    Ok(Metadata {
        format: "pdf".to_string(),
        title,
        author,
        page_count: Some(page_count),
    })
}

fn zip_read_text(archive: &mut zip::ZipArchive<io::Cursor<&[u8]>>, name: &str) -> Option<String> {
    let mut entry = archive.by_name(name).ok()?;
    let mut text = String::new();
    entry.read_to_string(&mut text).ok()?;
    Some(text)
}

fn xml_tag_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let start = xml.find(&open)?;
    let content_start = xml[start..].find('>')? + start + 1;
    let close = format!("</{tag}>");
    let end = xml[content_start..].find(&close)? + content_start;
    let inner = &xml[content_start..end];
    let text = inner.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn inspect_epub(data: &[u8]) -> Result<Metadata, String> {
    let mut archive = zip::ZipArchive::new(io::Cursor::new(data))
        .map_err(|e| format!("epub zip open failed: {e}"))?;
    let container = zip_read_text(&mut archive, "META-INF/container.xml")
        .ok_or_else(|| "epub without META-INF/container.xml".to_string())?;
    let opf_path = container
        .split("full-path=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .ok_or_else(|| "container.xml without rootfile path".to_string())?
        .to_string();
    let opf = zip_read_text(&mut archive, &opf_path)
        .ok_or_else(|| format!("epub rootfile missing: {opf_path}"))?;
    Ok(Metadata {
        format: "epub".to_string(),
        title: xml_tag_text(&opf, "dc:title"),
        author: xml_tag_text(&opf, "dc:creator"),
        page_count: None,
    })
}

fn inspect(data: &[u8]) -> Result<Metadata, String> {
    if data.starts_with(b"%PDF-") {
        inspect_pdf(data)
    } else if data.starts_with(b"PK\x03\x04") {
        inspect_epub(data)
    } else {
        Err("unidentified format (expected PDF or EPUB magic)".to_string())
    }
}

fn main() {
    let mut data = Vec::new();
    if let Err(error) = io::stdin().read_to_end(&mut data) {
        eprintln!("pdf-inspector: cannot read stdin: {error}");
        std::process::exit(2);
    }
    match inspect(&data) {
        Ok(metadata) => {
            let json = serde_json::to_string(&metadata).unwrap_or_else(|_| "{}".to_string());
            if writeln!(io::stdout(), "{json}").is_err() {
                std::process::exit(2);
            }
        }
        Err(message) => {
            eprintln!("pdf-inspector: {message}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_tag_extraction() {
        let opf = "<package><metadata><dc:title>  Mi Libro </dc:title>\
                   <dc:creator>Ada</dc:creator></metadata></package>";
        assert_eq!(xml_tag_text(opf, "dc:title").unwrap(), "Mi Libro");
        assert_eq!(xml_tag_text(opf, "dc:creator").unwrap(), "Ada");
        assert_eq!(xml_tag_text("<x/>", "dc:title"), None);
    }

    #[test]
    fn pdfdoc_string_decoding() {
        assert_eq!(decode_pdf_string(b"Hello").unwrap(), "Hello");
        // UTF-16BE with BOM: "Hola"
        let utf16: Vec<u8> = [0xFE, 0xFF, 0x00, b'H', 0x00, b'i'].into_iter().collect();
        assert_eq!(decode_pdf_string(&utf16).unwrap(), "Hi");
        assert_eq!(decode_pdf_string(b"  "), None);
    }

    #[test]
    fn garbage_is_rejected() {
        assert!(inspect(b"not a document").is_err());
    }

    #[test]
    fn mutations_never_panic() {
        // Deterministic pseudo-random mutations of PDF/EPUB-shaped input:
        // inspection must always return (Ok or Err), never panic or hang.
        let mut state: u64 = 0x853c49e6748fea9b;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..200 {
            let mut data = b"%PDF-1.4 garbage-bytes-for-mutation".to_vec();
            for _ in 0..(next() % 8 + 1) {
                let pos = (next() as usize) % data.len().max(1);
                data[pos] = next() as u8;
            }
            if next() % 3 == 0 && !data.is_empty() {
                data.truncate((next() as usize) % data.len());
            }
            let _ = inspect(&data);
        }
        for _ in 0..100 {
            let mut data = b"PK\x03\x04mutation-bytes".to_vec();
            for _ in 0..(next() % 6 + 1) {
                let pos = (next() as usize) % data.len().max(1);
                data[pos] = next() as u8;
            }
            let _ = inspect(&data);
        }
    }
}
