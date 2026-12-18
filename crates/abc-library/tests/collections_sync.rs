//! Milestone 7 (signed community collections) and Milestone 8
//! (encrypted private sync bundle between two library instances).

use abc_application::LibraryStore;
use abc_application::Signer;
use abc_domain::*;
use abc_library::{CreateWorkRequest, ImportRequest, LibraryService, NewAuthor};
use abc_metadata::verify_collection_envelope;
use abc_storage::{FileObjectStore, LocalIdentity, SqliteLibrary};

const PDF: &[u8] = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n";

fn service(dir: &std::path::Path) -> LibraryService<SqliteLibrary, FileObjectStore> {
    LibraryService::new(
        SqliteLibrary::open(dir.join("library.sqlite")).unwrap(),
        FileObjectStore::new(dir.join("objects")).unwrap(),
    )
}

fn import_pdf(service: &LibraryService<SqliteLibrary, FileObjectStore>) -> AssetId {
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
            rights_status: RightsStatus::Unknown,
        })
        .unwrap();
    outcome.asset().id
}

#[test]
fn signed_collection_roundtrip_and_tamper_rejected() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let identity =
        LocalIdentity::load_or_create(dir_a.path().join("identity.age"), "pw-collection-1")
            .unwrap();

    let service_a = service(dir_a.path());
    import_pdf(&service_a);
    let work_id = service_a.list_works().unwrap()[0].work.id;
    let collection = service_a
        .create_collection("Favoritos".to_string(), None)
        .unwrap();
    service_a.add_to_collection(collection.id, work_id).unwrap();

    let envelope = service_a
        .create_signed_collection(&identity, collection.id)
        .unwrap();
    assert_eq!(envelope.manifest.name, "Favoritos");
    assert_eq!(envelope.manifest.items.len(), 1);
    assert!(verify_collection_envelope(&envelope));

    // B has the same document imported locally (same CID, own IDs).
    let service_b = service(dir_b.path());
    import_pdf(&service_b);
    let report = service_b.import_signed_collection(&envelope).unwrap();
    assert_eq!(report.added_works, 1);
    assert_eq!(report.skipped_unknown_cids, 0);
    let imported_works = service_b
        .store()
        .collection_works(&report.collection_id)
        .unwrap();
    assert_eq!(imported_works.len(), 1);

    // Tampered collection name breaks the signature.
    let mut tampered = envelope.clone();
    tampered.manifest.name = "Alterado".to_string();
    assert!(!verify_collection_envelope(&tampered));
    assert!(service_b.import_signed_collection(&tampered).is_err());
}

#[test]
fn encrypted_sync_between_instances() {
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let service_a = service(dir_a.path());
    import_pdf(&service_a);
    let work_id = service_a.list_works().unwrap()[0].work.id;
    let collection = service_a
        .create_collection("Favoritos sync".to_string(), None)
        .unwrap();
    service_a.add_to_collection(collection.id, work_id).unwrap();

    let identity =
        LocalIdentity::load_or_create(dir_a.path().join("identity.age"), "pw-sync-1234").unwrap();
    let trusted = vec![identity.public_key_hex()];
    let bundle = service_a
        .export_sync_encrypted("sync-pass-1234", &identity)
        .unwrap();
    // Ciphertext must not leak the plaintext title.
    assert!(!String::from_utf8_lossy(&bundle).contains("Sistemas distribuidos"));

    let service_b = service(dir_b.path());
    let report = service_b
        .import_sync_encrypted(&bundle, "sync-pass-1234", &trusted)
        .unwrap();
    assert_eq!(report.works_added, 1);
    let imported = service_b.list_works().unwrap();
    assert_eq!(imported[0].work.id, work_id);
    assert_eq!(imported[0].work.title, "Sistemas distribuidos");

    // Collections travel inside the sync bundle.
    let synced_collections = service_b.store().list_collections().unwrap();
    assert_eq!(synced_collections.len(), 1);
    assert_eq!(synced_collections[0].name, "Favoritos sync");
    assert_eq!(
        service_b
            .store()
            .collection_works(&synced_collections[0].id)
            .unwrap(),
        vec![work_id]
    );

    // Same bundle again: skipped (not newer). Wrong passphrase: error.
    let again = service_b
        .import_sync_encrypted(&bundle, "sync-pass-1234", &trusted)
        .unwrap();
    assert_eq!(again.works_skipped, 1);
    assert!(service_b
        .import_sync_encrypted(&bundle, "wrong", &trusted)
        .is_err());
}
