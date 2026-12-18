//! Minimal-functional end-to-end flow (TASK 002–006 + 008):
//! import → store by CID → search → read progress/annotations →
//! collections/tags → merge/unmerge → export/import → backup/restore.
//!
//! The "PDF" below is a tiny fixture: import identifies format by magic
//! bytes and stores bytes verbatim (full PDF parsing belongs to the
//! ADR-008 isolated worker, not to this layer).

use abc_application::{LibraryStore, SearchFilters};
use abc_domain::*;
use abc_library::{
    AddManifestationRequest, CreateWorkRequest, ImportRequest, LibraryService, NewAuthor,
    NewIdentifier,
};
use abc_storage::{FileObjectStore, InMemoryLibrary, InMemoryObjectStore, SqliteLibrary};

const MINIMAL_PDF: &[u8] = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n";
const MINIMAL_EPUB: &[u8] = b"PK\x03\x04....application/epub+zip....";

fn import_request() -> ImportRequest {
    ImportRequest {
        data: MINIMAL_PDF.to_vec(),
        original_filename: "sistemas.pdf".to_string(),
        work: CreateWorkRequest {
            title: "Introducción a los sistemas distribuidos".to_string(),
            subtitle: Some("Fundamentos y aplicaciones".to_string()),
            abstract_text: Some("Un recorrido por la computación distribuida.".to_string()),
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
                raw_value: "https://doi.org/10.1000/SISTEMAS.1".to_string(),
                source: Some("publisher".to_string()),
            }],
        },
        edition: Some("2ª edición".to_string()),
        publisher: Some("Editorial de Prueba".to_string()),
        publication_date: Some("2021-03".to_string()),
        manifestation_language: Some("es".to_string()),
        rights_status: RightsStatus::Unknown,
    }
}

#[test]
fn minimal_library_flow() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.sqlite");
    let objects_root = dir.path().join("objects-store");
    let store = SqliteLibrary::open(&db_path).unwrap();
    let service = LibraryService::new(store, FileObjectStore::new(&objects_root).unwrap());

    // Import: format by magic bytes, CID-addressed storage, safe defaults.
    let outcome = service.import_document(import_request()).unwrap();
    assert!(!outcome.is_duplicate());
    let asset = outcome.asset().clone();
    assert_eq!(asset.format, AssetFormat::Pdf);
    assert!(asset.cid.as_str().starts_with('b'));
    // Owner policy (ADR-012 addendum): consent is presumed on import.
    assert!(asset.distribution_consent);
    assert_eq!(asset.size_bytes, MINIMAL_PDF.len() as u64);

    let manifestations = service
        .list_manifestations(bundle_work_id(&service))
        .unwrap();
    assert_eq!(manifestations.len(), 1);
    assert_eq!(manifestations[0].rights_status, RightsStatus::Unknown);
    assert!(!asset.can_distribute(RightsStatus::Unknown));

    // Stored bytes read back identical; verification passes.
    assert_eq!(service.read_asset_bytes(asset.id).unwrap(), MINIMAL_PDF);
    assert!(service.verify_asset(asset.id).unwrap());

    // Duplicate content import: detected by CID, creates nothing.
    let duplicate = service.import_document(import_request()).unwrap();
    assert!(duplicate.is_duplicate());
    assert_eq!(duplicate.asset().id, asset.id);
    assert_eq!(service.list_works().unwrap().len(), 1);

    // Rejected formats fail safely and store nothing.
    let mut bad = import_request();
    bad.data = b"this is not a document".to_vec();
    assert!(service.import_document(bad).is_err());
    assert_eq!(service.list_works().unwrap().len(), 1);

    // EPUB magic-byte identification works too.
    let mut epub = import_request();
    epub.data = MINIMAL_EPUB.to_vec();
    epub.work.title = "Libro EPUB de prueba".to_string();
    epub.work.authors = Vec::new();
    epub.work.identifiers = Vec::new();
    let epub_outcome = service.import_document(epub).unwrap();
    assert_eq!(epub_outcome.asset().format, AssetFormat::Epub);

    // Offline search over title/authors with filters; DOI duplicate lookup.
    let hits = service
        .search("sistemas", SearchFilters::default())
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].authors[0].author.display_name, "Ada Lovelace");
    let by_author = service
        .search("lovelace", SearchFilters::default())
        .unwrap();
    assert_eq!(by_author.len(), 1);
    let filtered = service
        .search(
            "sistemas",
            SearchFilters {
                language: Some("en".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(filtered.is_empty());
    let candidates = service
        .duplicate_candidates(IdentifierType::Doi, "10.1000/sistemas.1")
        .unwrap();
    assert_eq!(candidates.len(), 1);

    // Reading: open moves pending -> reading; progress + bookmark persist.
    let work_id = bundle_work_id(&service);
    service.open_work(work_id).unwrap();
    let item = service.store().get_library_item(&work_id).unwrap().unwrap();
    assert_eq!(item.reading_status, ReadingStatus::Reading);
    service
        .save_progress(asset.id, "{\"page\":3}".to_string(), Some(25.0))
        .unwrap();
    let progress = service.get_progress(asset.id).unwrap().unwrap();
    assert_eq!(progress.percent, Some(25.0));
    let bookmark = service
        .add_annotation(
            asset.id,
            AnnotationType::Bookmark,
            Some(3),
            None,
            None,
            None,
        )
        .unwrap();
    assert_eq!(service.list_annotations(asset.id).unwrap().len(), 1);
    service.delete_annotation(bookmark.id).unwrap();
    assert!(service.list_annotations(asset.id).unwrap().is_empty());

    // Collections and tags.
    let tag = service.tag_work(work_id, "sistemas").unwrap();
    assert_eq!(service.tags_for_work(work_id).unwrap(), vec![tag]);
    let collection = service
        .create_collection("Lectoescritura".to_string(), None)
        .unwrap();
    service.add_to_collection(collection.id, work_id).unwrap();
    let collected = service.collection_works(collection.id).unwrap();
    assert_eq!(collected[0].work.id, work_id);

    // Explicit merge/unmerge is reversible and moves editions.
    let other = service
        .create_work(CreateWorkRequest {
            title: "Apuntes de redes".to_string(),
            subtitle: None,
            abstract_text: None,
            publication_year: Some(2019),
            language: Some("es".to_string()),
            work_type: WorkType::Report,
            authors: Vec::new(),
            identifiers: Vec::new(),
        })
        .unwrap();
    service
        .add_manifestation(AddManifestationRequest {
            work_id: other.work.id,
            edition: Some("1ª".to_string()),
            publisher: None,
            publication_date: None,
            language: Some("es".to_string()),
            rights_status: RightsStatus::Private,
            identifiers: Vec::new(),
        })
        .unwrap();
    let merge = service
        .merge_works(other.work.id, work_id, "duplicate record of same work")
        .unwrap();
    assert_eq!(service.list_manifestations(work_id).unwrap().len(), 2);
    assert!(service
        .list_manifestations(other.work.id)
        .unwrap()
        .is_empty());
    service.unmerge_works(merge.id).unwrap();
    assert_eq!(service.list_manifestations(work_id).unwrap().len(), 1);
    assert_eq!(service.list_manifestations(other.work.id).unwrap().len(), 1);

    // Export: BibTeX/RIS/JSON; JSON re-imports into a fresh library.
    let bibtex = service.export_bibtex(work_id).unwrap();
    assert!(bibtex.contains("Introducción a los sistemas distribuidos"));
    assert!(bibtex.contains("doi = {10.1000/sistemas.1}"));
    let ris = service.export_ris(work_id).unwrap();
    assert!(ris.contains("TY  - BOOK"));
    let json = service.export_work_json(work_id).unwrap();
    let fresh = LibraryService::new(InMemoryLibrary::new(), InMemoryObjectStore::default());
    let reimported_id = fresh.import_work_json(&json).unwrap();
    assert_eq!(
        fresh.get_work(reimported_id).unwrap().work.title,
        bundle_title(&service, work_id)
    );

    // Backup taken through the SQLite adapter restores searchable state.
    let backup_path = dir.path().join("backup.sqlite");
    service.store().backup_to(&backup_path).unwrap();
    let restored = LibraryService::new(
        SqliteLibrary::open(&backup_path).unwrap(),
        FileObjectStore::new(&objects_root).unwrap(),
    );
    let restored_hits = restored
        .search("sistemas", SearchFilters::default())
        .unwrap();
    assert_eq!(restored_hits.len(), 1);

    // Tampering with stored bytes is detected by verification.
    let object = restored
        .store()
        .get_storage_object(&asset.cid)
        .unwrap()
        .unwrap();
    std::fs::write(objects_root.join(object.file_path), b"tampered").unwrap();
    assert!(!restored.verify_asset(asset.id).unwrap());
    let failed = restored
        .store()
        .get_storage_object(&asset.cid)
        .unwrap()
        .unwrap();
    assert_eq!(failed.verification_status, VerificationStatus::Failed);

    // Persistence after reopen.
    let reopened = SqliteLibrary::open(&db_path).unwrap();
    assert!(reopened.get_work(&work_id).unwrap().is_some());
}

fn bundle_work_id(service: &LibraryService<SqliteLibrary, FileObjectStore>) -> WorkId {
    service
        .list_works()
        .unwrap()
        .into_iter()
        .find(|b| b.work.title.contains("sistemas distribuidos"))
        .unwrap()
        .work
        .id
}

fn bundle_title(
    service: &LibraryService<SqliteLibrary, FileObjectStore>,
    work_id: WorkId,
) -> String {
    service.get_work(work_id).unwrap().work.title
}
