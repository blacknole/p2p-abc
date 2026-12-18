//! Hygiene quick wins: orphan-object GC and author replacement.

use abc_application::ObjectStore;
use abc_domain::*;
use abc_library::{CreateWorkRequest, ImportRequest, LibraryService, NewAuthor};
use abc_storage::{FileObjectStore, SqliteLibrary};

const PDF: &[u8] = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n";

fn service(dir: &std::path::Path) -> LibraryService<SqliteLibrary, FileObjectStore> {
    LibraryService::new(
        SqliteLibrary::open(dir.join("library.sqlite")).unwrap(),
        FileObjectStore::new(dir.join("objects")).unwrap(),
    )
}

#[test]
fn gc_removes_only_orphan_objects() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path());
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

    // Orphan: stored bytes never registered in the database.
    let orphan = service.objects().put_verified(b"orphan-bytes").unwrap();
    assert_ne!(orphan.cid, outcome.asset().cid);

    let report = service.gc_orphans().unwrap();
    assert_eq!(report.scanned, 2);
    assert_eq!(report.removed, 1);
    assert_eq!(report.bytes_freed, b"orphan-bytes".len() as u64);
    assert!(!service.objects().contains(&orphan.cid).unwrap());
    assert!(service.objects().contains(&outcome.asset().cid).unwrap());
    assert!(service.verify_asset(outcome.asset().id).unwrap());

    let second = service.gc_orphans().unwrap();
    assert_eq!(second.removed, 0);
}

#[test]
fn authors_can_be_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path());
    let bundle = service
        .create_work(CreateWorkRequest {
            title: "Obra con autor erróneo".to_string(),
            subtitle: None,
            abstract_text: None,
            publication_year: None,
            language: None,
            work_type: WorkType::Book,
            authors: vec![NewAuthor {
                display_name: "Autor Equivocado".to_string(),
                given_name: None,
                family_name: None,
                orcid: None,
            }],
            identifiers: Vec::new(),
        })
        .unwrap();
    assert_eq!(bundle.authors.len(), 1);

    let updated = service
        .update_work_authors(
            bundle.work.id,
            vec![
                NewAuthor {
                    display_name: "Grace Hopper".to_string(),
                    given_name: Some("Grace".to_string()),
                    family_name: Some("Hopper".to_string()),
                    orcid: None,
                },
                NewAuthor {
                    display_name: "Ada Lovelace".to_string(),
                    given_name: None,
                    family_name: None,
                    orcid: None,
                },
            ],
        )
        .unwrap();
    let names: Vec<&str> = updated
        .authors
        .iter()
        .map(|entry| entry.author.display_name.as_str())
        .collect();
    assert_eq!(names, vec!["Grace Hopper", "Ada Lovelace"]);

    // Search index reflects the new authors after replacement.
    let hits = service
        .search("hopper", abc_application::SearchFilters::default())
        .unwrap();
    assert_eq!(hits.len(), 1);
}
