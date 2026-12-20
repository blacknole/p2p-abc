//! Lent-space eviction rules (owner policy 19/12/2026): surplus
//! PRESERVATION copies can be evicted; user-downloaded PERSONAL
//! copies and PINNED copies never are.

use abc_application::{LibraryStore, ObjectStore};
use abc_domain::*;
use abc_library::{CreateWorkRequest, ImportRequest, LibraryService, NewAuthor};
use abc_storage::{InMemoryLibrary, InMemoryObjectStore};

const PDF: &[u8] = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\n%%EOF\n";

fn service() -> LibraryService<InMemoryLibrary, InMemoryObjectStore> {
    LibraryService::new(InMemoryLibrary::new(), InMemoryObjectStore::default())
}

fn import_pdf(service: &LibraryService<InMemoryLibrary, InMemoryObjectStore>) -> DigitalAsset {
    service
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
            rights_status: RightsStatus::PublicDomain,
        })
        .unwrap()
        .asset()
        .clone()
}

#[test]
fn personal_copy_is_never_evicted() {
    let service = service();
    let asset = import_pdf(&service);
    // Even if it also lent itself as a preservation copy, PERSONAL wins.
    service
        .store()
        .add_storage_class(&asset.cid, StorageClass::Preservation, 1)
        .unwrap();
    assert!(!service.evict_preservation_copy(&asset.cid).unwrap());
    assert!(service.objects().contains(&asset.cid).unwrap());
    assert!(service.find_asset_by_cid(&asset.cid).unwrap().is_some());
    assert!(service.preservation_used_bytes().unwrap() > 0);
}

#[test]
fn preservation_only_copy_evicts_and_frees_bytes() {
    let service = service();
    let work = service
        .create_work(CreateWorkRequest {
            title: "Copia prestada".to_string(),
            subtitle: None,
            abstract_text: None,
            publication_year: None,
            language: None,
            work_type: WorkType::Book,
            authors: Vec::new(),
            identifiers: Vec::new(),
        })
        .unwrap();
    let manifestation = service
        .add_manifestation(abc_library::AddManifestationRequest {
            work_id: work.work.id,
            edition: None,
            publisher: None,
            publication_date: None,
            language: None,
            rights_status: RightsStatus::Unknown,
            identifiers: Vec::new(),
        })
        .unwrap();
    let stored = service.objects().put_verified(PDF).unwrap();
    let now = abc_library::now_secs();
    let asset = DigitalAsset {
        id: AssetId::new_v7(),
        manifestation_id: manifestation.id,
        cid: stored.cid.clone(),
        format: AssetFormat::Pdf,
        size_bytes: stored.size_bytes,
        original_filename: None,
        original_hash: Some("a".repeat(64)),
        processing_status: ProcessingStatus::Imported,
        distribution_consent: true,
        created_at: now,
    };
    let object = StorageObject {
        cid: stored.cid.clone(),
        file_path: stored.file_path.clone(),
        size_bytes: stored.size_bytes,
        verification_status: VerificationStatus::Verified,
        last_verified_at: Some(now),
        created_at: now,
    };
    service
        .store()
        .create_asset(&asset, &object, &[StorageClass::Preservation])
        .unwrap();
    assert_eq!(
        service.preservation_used_bytes().unwrap(),
        stored.size_bytes
    );

    assert!(service.evict_preservation_copy(&asset.cid).unwrap());
    assert!(service.find_asset_by_cid(&asset.cid).unwrap().is_none());
    assert!(!service.objects().contains(&asset.cid).unwrap());
    assert_eq!(service.preservation_used_bytes().unwrap(), 0);
    // Second evict is a no-op.
    assert!(!service.evict_preservation_copy(&asset.cid).unwrap());
}
