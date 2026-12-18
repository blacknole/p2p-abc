//! Minimal functional demo (run with `cargo run --example minimal_library -p abc-library`).
//!
//! Creates a throwaway library under the OS temp dir, imports a tiny
//! fixture PDF, searches the catalog, records reading progress, exports
//! BibTeX and verifies the stored object. The fixture bytes are a minimal
//! PDF header + EOF marker: import identifies format by magic bytes and
//! stores bytes verbatim (real PDF parsing is the ADR-008 worker's job).

use abc_application::SearchFilters;
use abc_domain::{IdentifierType, RightsStatus, WorkType};
use abc_library::{CreateWorkRequest, ImportRequest, LibraryService, NewAuthor, NewIdentifier};
use abc_storage::{FileObjectStore, SqliteLibrary};
use std::path::PathBuf;

const FIXTURE_PDF: &[u8] = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n";

fn main() {
    let root: PathBuf = std::env::temp_dir().join(format!("p2p-abc-demo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create demo dir");
    let db_path = root.join("library.sqlite");
    let objects_root = root.join("objects-store");

    let service = LibraryService::new(
        SqliteLibrary::open(&db_path).expect("open sqlite library"),
        FileObjectStore::new(&objects_root).expect("open object store"),
    );

    let outcome = service
        .import_document(ImportRequest {
            data: FIXTURE_PDF.to_vec(),
            original_filename: "sistemas-distribuidos.pdf".to_string(),
            work: CreateWorkRequest {
                title: "Introducción a los sistemas distribuidos".to_string(),
                subtitle: None,
                abstract_text: Some("Fundamentos y aplicaciones".to_string()),
                publication_year: Some(2021),
                language: Some("es".to_string()),
                work_type: WorkType::Book,
                authors: vec![NewAuthor {
                    display_name: "Ada Lovelace".to_string(),
                    given_name: Some("Ada".to_string()),
                    family_name: Some("Lovelace".to_string()),
                    orcid: None,
                }],
                identifiers: vec![NewIdentifier {
                    identifier_type: IdentifierType::Doi,
                    raw_value: "10.1000/sistemas.1".to_string(),
                    source: None,
                }],
            },
            edition: Some("2ª edición".to_string()),
            publisher: Some("Editorial de Prueba".to_string()),
            publication_date: Some("2021-03".to_string()),
            manifestation_language: Some("es".to_string()),
            rights_status: RightsStatus::Unknown,
        })
        .expect("import fixture pdf");
    let asset = outcome.asset().clone();
    println!("imported: asset={} cid={}", asset.id, asset.cid);

    let duplicate = service
        .import_document(ImportRequest {
            data: FIXTURE_PDF.to_vec(),
            original_filename: "copia.pdf".to_string(),
            work: CreateWorkRequest {
                title: "Copia duplicada".to_string(),
                subtitle: None,
                abstract_text: None,
                publication_year: None,
                language: None,
                work_type: WorkType::Other,
                authors: Vec::new(),
                identifiers: Vec::new(),
            },
            edition: None,
            publisher: None,
            publication_date: None,
            manifestation_language: None,
            rights_status: RightsStatus::Unknown,
        })
        .expect("re-import fixture pdf");
    println!(
        "re-import same bytes: duplicate={} same_asset={}",
        duplicate.is_duplicate(),
        duplicate.asset().id == asset.id
    );

    let hits = service
        .search("sistemas", SearchFilters::default())
        .expect("search");
    for hit in &hits {
        println!("search hit: {} ({})", hit.work.title, hit.work.id);
    }

    let work_id = hits[0].work.id;
    service.open_work(work_id).expect("open work");
    service
        .save_progress(asset.id, "{\"page\":3}".to_string(), Some(25.0))
        .expect("save progress");
    let progress = service.get_progress(asset.id).expect("get progress");
    println!("reading progress: {progress:?}");

    let bibtex = service.export_bibtex(work_id).expect("export bibtex");
    println!("bibtex:\n{bibtex}");

    let verified = service.verify_asset(asset.id).expect("verify asset");
    println!("object verification: {verified}");
    println!("library kept at: {}", root.display());
    assert!(verified);
    assert_eq!(hits.len(), 1);
}
