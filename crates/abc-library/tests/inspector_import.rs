//! TASK 006 remainder: imports fill missing title/authors from the
//! isolated `pdf-inspector` worker (no title in request, no authors),
//! and still succeed (filename fallback) when the document is malformed.

use abc_domain::*;
use abc_library::{CreateWorkRequest, ImportRequest, LibraryService, NewAuthor};
use abc_storage::{FileObjectStore, SqliteLibrary};
use std::path::PathBuf;

fn ensure_inspector_built() -> PathBuf {
    // Build once per test process (see normalize_pdf.rs): parallel
    // tests must not relink the worker binary under each other.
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

fn make_pdf_with_metadata() -> Vec<u8> {
    use lopdf::{Dictionary, Document, Object};

    let mut doc = Document::new();
    doc.version = "1.4".to_string();
    let pages_id = doc.new_object_id();
    let page_id = doc.new_object_id();

    let mut pages = Dictionary::new();
    pages.set("Type", Object::Name(b"Pages".to_vec()));
    pages.set("Count", Object::Integer(1));
    pages.set("Kids", Object::Array(vec![Object::Reference(page_id)]));
    doc.objects.insert(pages_id, Object::Dictionary(pages));

    let mut page = Dictionary::new();
    page.set("Type", Object::Name(b"Page".to_vec()));
    page.set("Parent", Object::Reference(pages_id));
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

    let mut info = Dictionary::new();
    info.set("Title", Object::string_literal("Sistemas desde el PDF"));
    info.set("Author", Object::string_literal("Grace Hopper"));
    let info_id = doc.add_object(Object::Dictionary(info));
    doc.trailer.set("Info", Object::Reference(info_id));

    let mut buffer = Vec::new();
    doc.save_to(&mut buffer).expect("serialize generated pdf");
    assert!(buffer.starts_with(b"%PDF-"));
    buffer
}

fn empty_work_request() -> CreateWorkRequest {
    CreateWorkRequest {
        title: String::new(),
        subtitle: None,
        abstract_text: None,
        publication_year: None,
        language: None,
        work_type: WorkType::Book,
        authors: Vec::new(),
        identifiers: Vec::new(),
    }
}

fn test_service(dir: &std::path::Path) -> LibraryService<SqliteLibrary, FileObjectStore> {
    LibraryService::new(
        SqliteLibrary::open(dir.join("library.sqlite")).unwrap(),
        FileObjectStore::new(dir.join("objects")).unwrap(),
    )
}

#[test]
fn import_extracts_metadata_via_isolated_worker() {
    ensure_inspector_built();
    let dir = tempfile::tempdir().unwrap();
    let service = test_service(dir.path());

    let outcome = service
        .import_document(ImportRequest {
            data: make_pdf_with_metadata(),
            original_filename: "whatever.pdf".to_string(),
            work: empty_work_request(),
            edition: None,
            publisher: None,
            publication_date: None,
            manifestation_language: None,
            rights_status: RightsStatus::Unknown,
        })
        .unwrap();
    assert!(!outcome.is_duplicate());

    let bundles = service.list_works().unwrap();
    assert_eq!(bundles.len(), 1);
    assert_eq!(bundles[0].work.title, "Sistemas desde el PDF");
    assert_eq!(bundles[0].authors.len(), 1);
    assert_eq!(bundles[0].authors[0].author.display_name, "Grace Hopper");

    // Annotation export (TASK 008 remainder) includes content + type.
    service
        .add_annotation(
            outcome.asset().id,
            AnnotationType::Bookmark,
            Some(1),
            Some("empieza aquí".to_string()),
            None,
            None,
        )
        .unwrap();
    let exported = service.export_annotations_json(bundles[0].work.id).unwrap();
    assert!(exported.contains("bookmark"), "export: {exported}");
    assert!(exported.contains("empieza aquí"), "export: {exported}");
}

#[test]
fn malformed_pdf_import_still_succeeds_with_filename_fallback() {
    ensure_inspector_built();
    let dir = tempfile::tempdir().unwrap();
    let service = test_service(dir.path());

    let outcome = service
        .import_document(ImportRequest {
            data: b"%PDF-1.4 this is not really a pdf".to_vec(),
            original_filename: "roto.pdf".to_string(),
            work: empty_work_request(),
            edition: None,
            publisher: None,
            publication_date: None,
            manifestation_language: None,
            rights_status: RightsStatus::Unknown,
        })
        .unwrap();
    assert!(!outcome.is_duplicate());

    let bundles = service.list_works().unwrap();
    assert_eq!(bundles[0].work.title, "roto");
    assert!(bundles[0].authors.is_empty());
    // The malformed bytes were still stored and verify by CID hash.
    let _ = NewAuthor::default();
    assert!(service.verify_asset(outcome.asset().id).unwrap());
}
