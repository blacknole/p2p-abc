//! Drawn-highlight anchors: valid pdf-rects/epub-cfi payloads persist;
//! malformed or out-of-range anchors are rejected (reader remainder).

use abc_domain::*;
use abc_library::{validate_anchor_data, CreateWorkRequest, ImportRequest, LibraryService};
use abc_storage::{FileObjectStore, SqliteLibrary};

const PDF: &[u8] = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n";

fn service_with_asset(
    dir: &std::path::Path,
) -> (LibraryService<SqliteLibrary, FileObjectStore>, AssetId) {
    let service = LibraryService::new(
        SqliteLibrary::open(dir.join("library.sqlite")).unwrap(),
        FileObjectStore::new(dir.join("objects")).unwrap(),
    );
    let outcome = service
        .import_document(ImportRequest {
            data: PDF.to_vec(),
            original_filename: "sistemas.pdf".to_string(),
            work: CreateWorkRequest {
                title: "Sistemas distribuidos".to_string(),
                subtitle: None,
                abstract_text: None,
                publication_year: Some(2021),
                language: Some("es".to_string()),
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
    (service, outcome.asset().id)
}

#[test]
fn pdf_rects_and_epub_cfi_anchors_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let (service, asset_id) = service_with_asset(dir.path());

    let rects = r#"{"v":1,"kind":"pdf-rects","rects":[{"x":0.1,"y":0.2,"w":0.3,"h":0.05}]}"#;
    let ann = service
        .add_annotation(
            asset_id,
            AnnotationType::Highlight,
            Some(2),
            Some("texto resaltado".to_string()),
            None,
            Some(rects.to_string()),
        )
        .unwrap();
    assert_eq!(ann.anchor_data.as_deref(), Some(rects));

    let cfi = r#"{"v":1,"kind":"epub-cfi","cfiRange":"epub-cfi(/6/4!/4/2/1:0,/4/2/1:5)"}"#;
    let ann2 = service
        .add_annotation(
            asset_id,
            AnnotationType::Highlight,
            None,
            Some("epub text".to_string()),
            None,
            Some(cfi.to_string()),
        )
        .unwrap();
    assert_eq!(ann2.anchor_data.as_deref(), Some(cfi));

    let listed = service.list_annotations(asset_id).unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|a| a.anchor_data.is_some()));
}

#[test]
fn malformed_anchors_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let (service, asset_id) = service_with_asset(dir.path());

    for bad in [
        "not json",
        r#"{"v":2,"kind":"pdf-rects","rects":[{"x":0,"y":0,"w":1,"h":1}]}"#,
        r#"{"v":1,"kind":"pdf-rects","rects":[]}"#,
        r#"{"v":1,"kind":"pdf-rects","rects":[{"x":0.9,"y":0,"w":0.2,"h":0.1}]}"#,
        r#"{"v":1,"kind":"pdf-rects","rects":[{"x":-0.1,"y":0,"w":0.2,"h":0.1}]}"#,
        r#"{"v":1,"kind":"pdf-rects","rects":[{"x":0,"y":0,"w":0,"h":0.1}]}"#,
        r#"{"v":1,"kind":"epub-cfi","cfiRange":"garbage"}"#,
        r#"{"v":1,"kind":"unknown"}"#,
    ] {
        assert!(validate_anchor_data(bad).is_err(), "should reject: {bad}");
        assert!(
            service
                .add_annotation(
                    asset_id,
                    AnnotationType::Highlight,
                    Some(1),
                    Some("x".to_string()),
                    None,
                    Some(bad.to_string()),
                )
                .is_err(),
            "service should reject: {bad}"
        );
    }
    assert!(service.list_annotations(asset_id).unwrap().is_empty());
}
