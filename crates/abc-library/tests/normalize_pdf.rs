//! PDF Rebuild/Normalize (TASK 006 remainder, handbook §24): the
//! isolated worker rebuilds a stored PDF; the service validates the
//! result independently and registers a new `Processed` asset with a
//! fresh CID while preserving `original_hash` and leaving the source
//! asset untouched/recoverable.

use abc_domain::*;
use abc_library::{CreateWorkRequest, ImportRequest, LibraryService, NewAuthor};
use abc_storage::{FileObjectStore, SqliteLibrary};
use std::path::PathBuf;

fn ensure_inspector_built() -> PathBuf {
    // Build once per test process: tests run in parallel, and
    // concurrent `cargo build` invocations relink the worker binary
    // while another test may be spawning it (observed on macOS CI:
    // spawn failure -> "pdf normalization worker failed").
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT
        .get_or_init(|| {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
            let status = std::process::Command::new(env!("CARGO"))
                .current_dir(&root)
                .args(["build", "-p", "pdf-inspector"])
                .status()
                .expect("spawn cargo build for pdf-inspector");
            assert!(status.success(), "pdf-inspector must build for this test");
            #[cfg(windows)]
            let exe_name = "pdf-inspector.exe";
            #[cfg(not(windows))]
            let exe_name = "pdf-inspector";
            let bin = root.join("target/debug").join(exe_name);
            assert!(bin.is_file(), "worker binary missing at {bin:?}");
            std::env::set_var("PDF_INSPECTOR_PATH", &bin);
            bin
        })
        .clone()
}

/// One-page PDF with a long *uncompressed* content stream, so the
/// worker's compressing rebuild observably changes the bytes.
fn make_pdf() -> Vec<u8> {
    make_pdf_with_content(b"BT /F1 12 Tf (aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa) Tj ET".repeat(40))
}

fn make_pdf_with_content(content: Vec<u8>) -> Vec<u8> {
    use lopdf::{Dictionary, Document, Object, Stream};

    let mut doc = Document::new();
    doc.version = "1.4".to_string();
    let pages_id = doc.new_object_id();
    let page_id = doc.new_object_id();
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

fn service(dir: &std::path::Path) -> LibraryService<SqliteLibrary, FileObjectStore> {
    LibraryService::new(
        SqliteLibrary::open(dir.join("library.sqlite")).unwrap(),
        FileObjectStore::new(dir.join("objects")).unwrap(),
    )
}

#[test]
fn normalize_pdf_creates_processed_asset_preserving_original() {
    ensure_inspector_built();
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path());
    let pdf = make_pdf();
    let outcome = service
        .import_document(ImportRequest {
            data: pdf.clone(),
            original_filename: "sistemas.pdf".to_string(),
            work: CreateWorkRequest {
                title: "Sistemas distribuidos".to_string(),
                subtitle: None,
                abstract_text: None,
                publication_year: Some(2021),
                language: Some("es".to_string()),
                work_type: WorkType::Book,
                authors: vec![NewAuthor {
                    display_name: "Ada Lovelace".to_string(),
                    given_name: None,
                    family_name: None,
                    orcid: None,
                }],
                identifiers: Vec::new(),
            },
            edition: None,
            publisher: None,
            publication_date: None,
            manifestation_language: None,
            rights_status: RightsStatus::PublicDomain,
        })
        .unwrap();
    let source = outcome.asset().clone();
    // Consent is presumed (free-distribution policy), so source and
    // normalized assets both carry distribution_consent = true.

    let report = service.normalize_pdf_asset(source.id).unwrap();
    assert_ne!(report.asset_id, source.id);
    assert_eq!(report.source_asset_id, source.id);
    assert_eq!(report.original_cid, source.cid);
    assert_ne!(report.normalized_cid, source.cid);
    assert_eq!(
        report.original_hash,
        source.original_hash.expect("import records original hash")
    );
    assert!(report.size_after < report.size_before, "rebuild compresses");
    assert_eq!(report.page_count, Some(1));

    let normalized = service.get_asset(report.asset_id).unwrap();
    assert_eq!(normalized.manifestation_id, source.manifestation_id);
    assert_eq!(normalized.format, AssetFormat::Pdf);
    assert_eq!(normalized.processing_status, ProcessingStatus::Processed);
    assert!(
        normalized.distribution_consent,
        "consent is presumed for normalized assets too"
    );
    assert_eq!(
        normalized.original_hash.as_deref(),
        Some(report.original_hash.as_str())
    );
    assert_eq!(normalized.cid, report.normalized_cid);

    // Both versions remain stored and verifiable (original recoverable).
    assert!(service.verify_asset(source.id).unwrap());
    assert!(service.verify_asset(normalized.id).unwrap());
    assert_eq!(service.read_asset_bytes(source.id).unwrap(), pdf);
    let normalized_bytes = service.read_asset_bytes(normalized.id).unwrap();
    assert!(normalized_bytes.starts_with(b"%PDF-"));
    assert_ne!(normalized_bytes, pdf);

    // Idempotent: normalizing again (either asset) creates nothing new.
    let again = service.normalize_pdf_asset(source.id).unwrap();
    assert_eq!(again.asset_id, normalized.id);
    let self_again = service.normalize_pdf_asset(normalized.id).unwrap();
    assert_eq!(self_again.asset_id, normalized.id);
    assert_eq!(self_again.original_hash, report.original_hash);
}

#[test]
fn normalize_rejects_epub_and_unknown_assets() {
    ensure_inspector_built();
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path());
    // Minimal EPUB-shaped import (magic bytes suffice for import).
    let epub: Vec<u8> = {
        let mut v = b"PK\x03\x04".to_vec();
        v.extend_from_slice(b"....application/epub+zip....");
        v
    };
    let outcome = service
        .import_document(ImportRequest {
            data: epub,
            original_filename: "libro.epub".to_string(),
            work: CreateWorkRequest {
                title: "Libro".to_string(),
                subtitle: None,
                abstract_text: None,
                publication_year: None,
                language: None,
                work_type: WorkType::Book,
                authors: Vec::new(),
                identifiers: Vec::new(),
            },
            edition: None,
            publisher: None,
            publication_date: None,
            manifestation_language: None,
            rights_status: RightsStatus::Unknown,
        })
        .unwrap();
    assert!(service.normalize_pdf_asset(outcome.asset().id).is_err());
    assert!(service.normalize_pdf_asset(AssetId::new_v7()).is_err());
}

#[test]
fn normalize_large_pdf_beyond_pipe_buffer_succeeds() {
    // Regression (ADR-008 hardening): the parent must drain worker
    // stdout concurrently. With ~190 KiB of incompressible content the
    // normalized output exceeds the 64 KiB pipe buffer, which used to
    // deadlock the worker against the parent's wait until timeout.
    ensure_inspector_built();
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path());

    let mut state: u64 = 0x2545F4914F6CDD1D;
    let mut next_char = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        ALPHABET[(state % ALPHABET.len() as u64) as usize]
    };
    let mut content: Vec<u8> = Vec::new();
    for _ in 0..6000 {
        content.extend_from_slice(b"BT (");
        for _ in 0..24 {
            content.push(next_char());
        }
        content.extend_from_slice(b") Tj ET ");
    }
    let pdf = make_pdf_with_content(content);
    assert!(
        pdf.len() > 128 * 1024,
        "fixture should exceed pipe buffers: {}",
        pdf.len()
    );

    let outcome = service
        .import_document(ImportRequest {
            data: pdf,
            original_filename: "grande.pdf".to_string(),
            work: CreateWorkRequest {
                title: "PDF grande".to_string(),
                subtitle: None,
                abstract_text: None,
                publication_year: None,
                language: None,
                work_type: WorkType::Book,
                authors: Vec::new(),
                identifiers: Vec::new(),
            },
            edition: None,
            publisher: None,
            publication_date: None,
            manifestation_language: None,
            rights_status: RightsStatus::Unknown,
        })
        .unwrap();

    let report = service.normalize_pdf_asset(outcome.asset().id).unwrap();
    assert_eq!(report.page_count, Some(1));
    assert!(
        report.size_after > 64 * 1024,
        "normalized output should exceed the pipe buffer: {}",
        report.size_after
    );
    assert!(service.verify_asset(report.asset_id).unwrap());
}
