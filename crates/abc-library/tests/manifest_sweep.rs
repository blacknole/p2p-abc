//! Milestone 3: signed manifests, content-block persistence and
//! verification sweeps (clean → tampered → missing), plus the local
//! Ed25519 identity used for signing.

use abc_application::{LibraryStore, Signer};
use abc_domain::*;
use abc_library::{CreateWorkRequest, ImportRequest, LibraryService, NewAuthor};
use abc_metadata::verify_envelope;
use abc_storage::{FileObjectStore, LocalIdentity, SqliteLibrary};

const PDF: &[u8] = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n";

fn test_service(dir: &std::path::Path) -> LibraryService<SqliteLibrary, FileObjectStore> {
    LibraryService::new(
        SqliteLibrary::open(dir.join("library.sqlite")).unwrap(),
        FileObjectStore::new(dir.join("objects")).unwrap(),
    )
}

#[test]
fn manifest_signing_blocks_and_sweep_lifecycle() {
    let dir = tempfile::tempdir().unwrap();
    let service = test_service(dir.path());
    let identity =
        LocalIdentity::load_or_create(dir.path().join("identity.age"), "test-passphrase-1234")
            .unwrap();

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
    let asset = outcome.asset().clone();
    let work_id = service.list_works().unwrap()[0].work.id;

    // Manifest: blocks computed + persisted, envelope verifies.
    let envelope = service
        .create_signed_manifest(&identity, work_id, asset.id)
        .unwrap();
    assert_eq!(envelope.manifest.cid, asset.cid);
    assert_eq!(envelope.manifest.blocks.len(), 1);
    assert_eq!(
        envelope.signer_public_key,
        abc_application::Signer::public_key_hex(&identity)
    );
    assert!(verify_envelope(&envelope));
    let persisted = service.store().content_blocks(&asset.cid).unwrap();
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0].block_hash, envelope.manifest.blocks[0].hash);

    // Clean sweep verifies the object.
    let report = service.verification_sweep().unwrap();
    assert_eq!((report.verified, report.failed, report.missing), (1, 0, 0));

    // Tamper with the stored bytes: sweep must report failed.
    let object = service
        .store()
        .get_storage_object(&asset.cid)
        .unwrap()
        .unwrap();
    let object_path = dir.path().join("objects").join(&object.file_path);
    std::fs::write(&object_path, b"tampered-bytes").unwrap();
    let report = service.verification_sweep().unwrap();
    assert_eq!((report.verified, report.failed, report.missing), (0, 1, 0));
    let stored = service
        .store()
        .get_storage_object(&asset.cid)
        .unwrap()
        .unwrap();
    assert_eq!(stored.verification_status, VerificationStatus::Failed);

    // Remove the object: sweep reports missing.
    std::fs::remove_file(&object_path).unwrap();
    let report = service.verification_sweep().unwrap();
    assert_eq!((report.verified, report.failed, report.missing), (0, 0, 1));
    let stored = service
        .store()
        .get_storage_object(&asset.cid)
        .unwrap()
        .unwrap();
    assert_eq!(stored.verification_status, VerificationStatus::Missing);
}

#[test]
fn identity_persists_and_reloads_same_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("identity.age");
    let first = LocalIdentity::load_or_create(&path, "pw-one-two-three").unwrap();
    let second = LocalIdentity::load_or_create(&path, "pw-one-two-three").unwrap();
    assert_eq!(first.public_key_hex(), second.public_key_hex());
    assert!(LocalIdentity::load_or_create(&path, "nope-nope-nope").is_err());
}
