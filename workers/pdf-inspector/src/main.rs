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
    use std::io::Read as _;
    // Bound decompression: a zip-bomb EPUB entry must not OOM the
    // worker (container/OPF XML is small by construction).
    const MAX_ENTRY_BYTES: u64 = 10 * 1024 * 1024;
    let mut entry = archive.by_name(name).ok()?;
    let mut text = String::new();
    entry
        .by_ref()
        .take(MAX_ENTRY_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() as u64 > MAX_ENTRY_BYTES {
        return None;
    }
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

/// Rebuild/normalize a PDF in memory (TASK 006 remainder, handbook
/// §24): parse with lopdf, compress streams, and serialize a fresh
/// document (canonical xref/trailer). The returned bytes are the
/// *final stored content* candidate; the caller preserves the
/// original hash. Panics/errors on hostile input become `Err`.
/// Hard input ceiling for the worker (defense in depth: the parent
/// already bounds imports, but the worker must not trust that).
const MAX_WORKER_INPUT_BYTES: usize = 128 * 1024 * 1024;

/// Reads the whole input, refusing anything over `limit` bytes
/// (reads at most limit+1 bytes to detect overflow).
fn read_input_with_limit<R: Read>(reader: R, limit: usize) -> Result<Vec<u8>, String> {
    let mut limited = reader.take((limit + 1) as u64);
    let mut data = Vec::new();
    limited
        .read_to_end(&mut data)
        .map_err(|e| format!("cannot read stdin: {e}"))?;
    if data.len() > limit {
        return Err(format!("input exceeds worker limit of {limit} bytes"));
    }
    Ok(data)
}

fn read_input<R: Read>(reader: R) -> Result<Vec<u8>, String> {
    read_input_with_limit(reader, MAX_WORKER_INPUT_BYTES)
}

fn rebuild_pdf(data: &[u8]) -> Result<Vec<u8>, String> {
    let rebuilt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut document = lopdf::Document::load_mem(data)?;
        document.compress();
        let mut out: Vec<u8> = Vec::with_capacity(data.len());
        document.save_to(&mut out)?;
        Ok::<Vec<u8>, lopdf::Error>(out)
    }));
    match rebuilt {
        Ok(Ok(bytes)) if bytes.len() > MAX_WORKER_INPUT_BYTES => {
            Err("rebuilt output exceeds worker limit".to_string())
        }
        Ok(Ok(bytes)) if bytes.starts_with(b"%PDF-") => Ok(bytes),
        Ok(Ok(_)) => Err("rebuilt output lacks PDF magic".to_string()),
        Ok(Err(error)) => Err(format!("pdf rebuild failed: {error}")),
        Err(_) => Err("pdf rebuild panicked on malformed input".to_string()),
    }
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
    let data = match read_input(io::stdin()) {
        Ok(data) => data,
        Err(message) => {
            eprintln!("pdf-inspector: {message}");
            std::process::exit(2);
        }
    };
    // --normalize: stdin PDF → rebuilt PDF on stdout (binary). Any
    // failure exits 2 without writing partial output, so the parent
    // can never store a truncated document.
    if std::env::args().any(|arg| arg == "--normalize") {
        match rebuild_pdf(&data) {
            Ok(bytes) => {
                let mut stdout = io::stdout();
                if stdout.write_all(&bytes).is_err() || stdout.flush().is_err() {
                    std::process::exit(2);
                }
            }
            Err(message) => {
                eprintln!("pdf-inspector: {message}");
                std::process::exit(2);
            }
        }
        return;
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
    fn read_input_enforces_limit() {
        let at_limit = io::Cursor::new(vec![b'a'; 16]);
        assert_eq!(read_input_with_limit(at_limit, 16).unwrap().len(), 16);
        let over = io::Cursor::new(vec![b'a'; 17]);
        assert!(read_input_with_limit(over, 16).is_err());
        let empty = io::Cursor::new(Vec::new());
        assert!(read_input_with_limit(empty, 16).unwrap().is_empty());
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

    fn make_pdf_with_uncompressed_stream() -> Vec<u8> {
        use lopdf::{Dictionary, Document, Object, Stream};

        let mut doc = Document::new();
        doc.version = "1.4".to_string();
        let pages_id = doc.new_object_id();
        let page_id = doc.new_object_id();
        // Long, highly compressible, *uncompressed* content stream.
        let content = b"BT /F1 12 Tf (aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa) Tj ET".repeat(40);
        let content_id = doc.add_object(Object::Stream(Stream::new(Dictionary::new(), content)));

        let mut pages = Dictionary::new();
        pages.set("Type", Object::Name(b"Pages".to_vec()));
        pages.set("Count", Object::Integer(1));
        pages.set("Kids", Object::Array(vec![Object::Reference(page_id)]));
        doc.objects.insert(pages_id, Object::Dictionary(pages));

        let mut page = Dictionary::new();
        page.set("Type", Object::Name(b"Page".to_vec()));
        page.set("Parent", Object::Reference(pages_id));
        page.set("Contents", Object::Reference(content_id));
        page.set(
            "MediaBox",
            Object::Array(vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Integer(600),
                Object::Integer(800),
            ]),
        );
        doc.objects.insert(page_id, Object::Dictionary(page));

        let mut catalog = Dictionary::new();
        catalog.set("Type", Object::Name(b"Catalog".to_vec()));
        catalog.set("Pages", Object::Reference(pages_id));
        let catalog_id = doc.add_object(Object::Dictionary(catalog));
        doc.trailer.set("Root", Object::Reference(catalog_id));

        let mut buffer = Vec::new();
        doc.save_to(&mut buffer).expect("serialize generated pdf");
        assert!(buffer.starts_with(b"%PDF-"));
        buffer
    }

    #[test]
    fn rebuild_compresses_and_preserves_pages() {
        let source = make_pdf_with_uncompressed_stream();
        let rebuilt = rebuild_pdf(&source).expect("valid pdf rebuilds");
        assert!(rebuilt.starts_with(b"%PDF-"));
        assert_ne!(rebuilt, source, "normalized bytes must differ");
        assert!(
            rebuilt.len() < source.len(),
            "compressed rebuild should shrink: {} !< {}",
            rebuilt.len(),
            source.len()
        );
        let meta = inspect(&rebuilt).expect("rebuilt pdf re-inspects");
        assert_eq!(meta.page_count, Some(1));
        // Rebuilding the rebuilt output still parses with same pages
        // (bytes may differ: lopdf regenerates xref/object streams on
        // save; the service layer dedupes by original_hash instead).
        let again = rebuild_pdf(&rebuilt).expect("second rebuild parses");
        assert_eq!(inspect(&again).unwrap().page_count, Some(1));
    }

    #[test]
    fn rebuild_rejects_garbage_and_epub() {
        assert!(rebuild_pdf(b"not a document").is_err());
        assert!(rebuild_pdf(b"%PDF-1.4 garbage").is_err());
        assert!(rebuild_pdf(b"PK\x03\x04epub-bytes").is_err());
    }

    #[test]
    fn rebuild_mutations_never_panic() {
        let source = make_pdf_with_uncompressed_stream();
        let mut state: u64 = 0x9e3779b97f4a7c15;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..100 {
            let mut data = source.clone();
            for _ in 0..(next() % 16 + 1) {
                let pos = (next() as usize) % data.len().max(1);
                data[pos] = next() as u8;
            }
            if next() % 3 == 0 && !data.is_empty() {
                let keep = (next() as usize) % data.len();
                data.truncate(keep);
            }
            let _ = rebuild_pdf(&data);
        }
    }
}
