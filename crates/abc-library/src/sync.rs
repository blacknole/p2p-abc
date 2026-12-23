//! Private device sync (Milestone 8, ADR-010 pending key custody).
//!
//! A sync bundle is the JSON list of work bundles (works + authors +
//! work identifiers), encrypted with age under a device passphrase.
//! Import applies last-write-wins per work by `updated_at`; authors and
//! identifiers of existing works are not merged in this version, and
//! asset bytes are never part of the bundle (sync metadata only —
//! content moves through the M4 transfer protocol). Pairing/revocation
//! of devices is future work on top of the identity layer.

use crate::{LibraryService, ServiceError, ServiceResult};
use abc_application::{LibraryStore, ObjectStore, PortError, Signer, WorkBundle};
use abc_domain::{Cid, Collection, CollectionId, IdentifierOwner, Visibility, WorkId};
use serde::Serialize;
use std::io::{Read, Write};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SyncReport {
    pub works_added: usize,
    pub works_updated: usize,
    pub works_skipped: usize,
}

fn age_encrypt(passphrase: &str, plaintext: &[u8]) -> ServiceResult<Vec<u8>> {
    let encryptor = age::Encryptor::with_user_passphrase(age::secrecy::SecretString::from(
        passphrase.to_string(),
    ));
    let mut writer = encryptor
        .wrap_output(Vec::new())
        .map_err(|e| ServiceError::Port(PortError::storage(format!("age encryptor: {e}"))))?;
    writer
        .write_all(plaintext)
        .map_err(|e| ServiceError::Port(PortError::storage(format!("age encrypt: {e}"))))?;
    writer
        .finish()
        .map_err(|e| ServiceError::Port(PortError::storage(format!("age finish: {e}"))))
}

fn age_decrypt(passphrase: &str, ciphertext: &[u8]) -> ServiceResult<Vec<u8>> {
    let decryptor = age::Decryptor::new(std::io::Cursor::new(ciphertext.to_vec()))
        .map_err(|e| ServiceError::Port(PortError::storage(format!("age decryptor: {e}"))))?;
    let mut identity =
        age::scrypt::Identity::new(age::secrecy::SecretString::from(passphrase.to_string()));
    identity.set_max_work_factor(22); // accept files calibrated on faster machines
    let identities: [&dyn age::Identity; 1] = [&identity];
    let mut reader = decryptor
        .decrypt(identities.into_iter())
        .map_err(|e| ServiceError::Port(PortError::storage(format!("age decrypt: {e}"))))?;
    let mut plaintext = Vec::new();
    reader
        .read_to_end(&mut plaintext)
        .map_err(|e| ServiceError::Port(PortError::storage(format!("age read: {e}"))))?;
    Ok(plaintext)
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Signed sync payload (v2): signature covers the exact payload bytes;
/// the whole envelope is then age-encrypted by the caller.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct SyncEnvelope {
    version: u32,
    signer_public_key: String,
    signature: String,
    payload_json: String,
}

/// Sync payload: works plus collections (Milestone 8 extension).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct SyncPayload {
    works: Vec<WorkBundle>,
    collections: Vec<SyncCollection>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct SyncCollection {
    id: CollectionId,
    name: String,
    description: Option<String>,
    visibility: Visibility,
    created_at: i64,
    items: Vec<(WorkId, i64)>,
}

impl<S: LibraryStore, O: ObjectStore> LibraryService<S, O> {
    /// Exports all work bundles as a signed, age-encrypted sync bundle.
    pub fn export_sync_encrypted(
        &self,
        passphrase: &str,
        signer: &dyn Signer,
    ) -> ServiceResult<Vec<u8>> {
        let works = self.store.list_works()?;
        let mut collections = Vec::new();
        for collection in self.store.list_collections()? {
            let items: Vec<(WorkId, i64)> = self
                .store
                .collection_works(&collection.id)?
                .into_iter()
                .enumerate()
                .map(|(index, work_id)| (work_id, index as i64))
                .collect();
            collections.push(SyncCollection {
                id: collection.id,
                name: collection.name,
                description: collection.description,
                visibility: collection.visibility,
                created_at: collection.created_at,
                items,
            });
        }
        let payload = SyncPayload { works, collections };
        let payload_json = serde_json::to_string(&payload)
            .map_err(|e| ServiceError::Port(PortError::storage(e.to_string())))?;
        let signature = signer.sign(payload_json.as_bytes())?;
        let envelope = SyncEnvelope {
            version: 2,
            signer_public_key: signer.public_key_hex(),
            signature: hex_encode(&signature),
            payload_json,
        };
        let plaintext = serde_json::to_vec(&envelope)
            .map_err(|e| ServiceError::Port(PortError::storage(e.to_string())))?;
        age_encrypt(passphrase, &plaintext)
    }

    /// Decrypts a sync bundle, verifies its signature and that the
    /// signer is in `trusted_pubkeys` (empty list trusts NOBODY —
    /// fail closed; callers pass their paired devices), then
    /// merges: new works are added, existing works update fields only
    /// when the incoming `updated_at` is strictly newer.
    pub fn import_sync_encrypted(
        &self,
        ciphertext: &[u8],
        passphrase: &str,
        trusted_pubkeys: &[String],
    ) -> ServiceResult<SyncReport> {
        let plaintext = age_decrypt(passphrase, ciphertext)?;
        let envelope: SyncEnvelope = serde_json::from_slice(&plaintext)
            .map_err(|e| ServiceError::Port(PortError::invalid(format!("bad sync bundle: {e}"))))?;
        if envelope.version != 2 {
            return Err(ServiceError::Port(PortError::invalid(format!(
                "unsupported sync bundle version {}",
                envelope.version
            ))));
        }
        if !abc_metadata::verify_hex_signature(
            envelope.payload_json.as_bytes(),
            &envelope.signer_public_key,
            &envelope.signature,
        ) {
            return Err(ServiceError::Port(PortError::invalid(
                "sync bundle signature verification failed".to_string(),
            )));
        }
        if !trusted_pubkeys.contains(&envelope.signer_public_key) {
            return Err(ServiceError::Port(PortError::invalid(
                "sync bundle signer is not a paired device".to_string(),
            )));
        }
        let payload: SyncPayload = match serde_json::from_str(&envelope.payload_json) {
            Ok(payload) => payload,
            // Pre-collections v2 bundles were a bare Vec<WorkBundle>.
            Err(_) => {
                let works: Vec<WorkBundle> =
                    serde_json::from_str(&envelope.payload_json).map_err(|e| {
                        ServiceError::Port(PortError::invalid(format!("bad sync payload: {e}")))
                    })?;
                SyncPayload {
                    works,
                    collections: Vec::new(),
                }
            }
        };
        let bundles = payload.works;
        // Pre-validate the WHOLE payload before applying anything:
        // every typed id is re-parsed through its validating
        // constructor and domain values checked, so a malformed
        // bundle cannot half-apply (apply-phase errors after this
        // point can only come from the store itself).
        for incoming in &bundles {
            let _: WorkId = incoming.work.id.to_string().parse().map_err(|e| {
                ServiceError::Port(PortError::invalid(format!(
                    "bad work id in sync bundle: {e}"
                )))
            })?;
            incoming.work.validate().map_err(|e| {
                ServiceError::Port(PortError::invalid(format!(
                    "invalid work in sync bundle: {e}"
                )))
            })?;
            for author in &incoming.authors {
                let _: abc_domain::AuthorId =
                    author.author.id.to_string().parse().map_err(|e| {
                        ServiceError::Port(PortError::invalid(format!(
                            "bad author id in sync bundle: {e}"
                        )))
                    })?;
                author.author.validate().map_err(|e| {
                    ServiceError::Port(PortError::invalid(format!(
                        "invalid author in sync bundle: {e}"
                    )))
                })?;
            }
            for identifier in &incoming.identifiers {
                let _: abc_domain::IdentifierId =
                    identifier.id.to_string().parse().map_err(|e| {
                        ServiceError::Port(PortError::invalid(format!(
                            "bad identifier id in sync bundle: {e}"
                        )))
                    })?;
                match identifier.owner {
                    IdentifierOwner::Work(id) => {
                        let _: WorkId = id.to_string().parse().map_err(|e| {
                            ServiceError::Port(PortError::invalid(format!(
                                "bad identifier owner in sync bundle: {e}"
                            )))
                        })?;
                    }
                    IdentifierOwner::Manifestation(id) => {
                        let _: abc_domain::ManifestationId =
                            id.to_string().parse().map_err(|e| {
                                ServiceError::Port(PortError::invalid(format!(
                                    "bad identifier owner in sync bundle: {e}"
                                )))
                            })?;
                    }
                }
            }
        }
        for collection in &payload.collections {
            let _: CollectionId = collection.id.to_string().parse().map_err(|e| {
                ServiceError::Port(PortError::invalid(format!(
                    "bad collection id in sync bundle: {e}"
                )))
            })?;
            for (work_id, _) in &collection.items {
                let _: WorkId = work_id.to_string().parse().map_err(|e| {
                    ServiceError::Port(PortError::invalid(format!(
                        "bad collection work id in sync bundle: {e}"
                    )))
                })?;
            }
        }
        let mut report = SyncReport::default();
        for incoming in bundles {
            match self.store.get_work(&incoming.work.id)? {
                None => {
                    self.store.create_work(
                        &incoming.work,
                        &incoming.authors,
                        &incoming.identifiers,
                    )?;
                    report.works_added += 1;
                }
                Some(current) if incoming.work.updated_at > current.work.updated_at => {
                    self.store.update_work(&incoming.work)?;
                    report.works_updated += 1;
                }
                Some(_) => report.works_skipped += 1,
            }
        }
        for collection in payload.collections {
            let exists = self
                .store
                .list_collections()?
                .iter()
                .any(|existing| existing.id == collection.id);
            if !exists {
                self.store.create_collection(&Collection {
                    id: collection.id,
                    name: collection.name.clone(),
                    description: collection.description.clone(),
                    visibility: collection.visibility,
                    created_at: collection.created_at,
                })?;
            }
            for (work_id, position) in collection.items {
                if self.store.get_work(&work_id)?.is_some() {
                    self.store
                        .add_collection_item(&collection.id, &work_id, position)?;
                }
            }
        }
        Ok(report)
    }

    /// Signed community collection for `collection_id` (Milestone 7).
    pub fn create_signed_collection(
        &self,
        signer: &dyn abc_application::Signer,
        collection_id: abc_domain::CollectionId,
    ) -> ServiceResult<abc_metadata::CollectionEnvelope> {
        let collection = self
            .store
            .list_collections()?
            .into_iter()
            .find(|collection| collection.id == collection_id)
            .ok_or_else(|| ServiceError::NotFound(format!("collection {collection_id}")))?;
        let mut cids: Vec<String> = Vec::new();
        for work_id in self.store.collection_works(&collection_id)? {
            for manifestation in self.store.list_manifestations(&work_id)? {
                for asset in self
                    .store
                    .list_assets_for_manifestation(&manifestation.id)?
                {
                    let cid = asset.cid.to_string();
                    if !cids.contains(&cid) {
                        cids.push(cid);
                    }
                }
            }
        }
        cids.sort();
        let manifest = abc_metadata::CollectionManifest {
            version: 1,
            name: collection.name,
            items: cids,
            created_at: crate::now_secs(),
        };
        Ok(abc_metadata::sign_collection(&manifest, signer)?)
    }

    /// Verifies and imports a signed collection: creates a local
    /// collection and adds the works whose CIDs are already stored
    /// locally; unknown CIDs are counted and skipped.
    pub fn import_signed_collection(
        &self,
        envelope: &abc_metadata::CollectionEnvelope,
    ) -> ServiceResult<CollectionImportReport> {
        if !abc_metadata::verify_collection_envelope(envelope) {
            return Err(ServiceError::Port(PortError::invalid(
                "collection signature verification failed".to_string(),
            )));
        }
        let collection = abc_domain::Collection {
            id: abc_domain::CollectionId::new_v7(),
            name: envelope.manifest.name.clone(),
            description: Some(format!(
                "imported signed collection (signer {})",
                &envelope.signer_public_key[..16.min(envelope.signer_public_key.len())]
            )),
            visibility: abc_domain::Visibility::Private,
            created_at: crate::now_secs(),
        };
        collection.validate()?;
        self.store.create_collection(&collection)?;
        let mut report = CollectionImportReport {
            collection_id: collection.id,
            added_works: 0,
            skipped_unknown_cids: 0,
        };
        let mut position = 0i64;
        let mut seen_works: Vec<WorkId> = Vec::new();
        for cid_text in &envelope.manifest.items {
            let known_work = Cid::new(cid_text.clone()).ok().and_then(|cid| {
                self.store
                    .find_asset_by_cid(&cid)
                    .ok()
                    .flatten()
                    .and_then(|asset| {
                        self.store
                            .get_manifestation(&asset.manifestation_id)
                            .ok()
                            .flatten()
                            .map(|manifestation| manifestation.work_id)
                    })
            });
            match known_work {
                Some(work_id) if !seen_works.contains(&work_id) => {
                    seen_works.push(work_id);
                    self.store
                        .add_collection_item(&collection.id, &work_id, position)?;
                    position += 1;
                    report.added_works += 1;
                }
                _ => report.skipped_unknown_cids += 1,
            }
        }
        Ok(report)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CollectionImportReport {
    pub collection_id: abc_domain::CollectionId,
    pub added_works: usize,
    pub skipped_unknown_cids: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use abc_domain::WorkType;
    use abc_storage::{InMemoryLibrary, InMemoryObjectStore, LocalIdentity};

    fn service_with_work(
        title: &str,
        updated_at: i64,
    ) -> LibraryService<InMemoryLibrary, InMemoryObjectStore> {
        let service = LibraryService::new(InMemoryLibrary::new(), InMemoryObjectStore::default());
        service
            .create_work(crate::CreateWorkRequest {
                title: title.to_string(),
                subtitle: None,
                abstract_text: None,
                publication_year: Some(2020),
                language: Some("es".to_string()),
                work_type: WorkType::Book,
                authors: Vec::new(),
                identifiers: Vec::new(),
            })
            .unwrap();
        // Force a deterministic updated_at for conflict tests.
        let mut bundles = service.list_works().unwrap();
        bundles[0].work.updated_at = updated_at;
        service.store().update_work(&bundles[0].work).unwrap();
        service
    }

    fn test_identity() -> LocalIdentity {
        let dir = tempfile::tempdir().unwrap();
        LocalIdentity::load_or_create(dir.path().join("id.age"), "test-passphrase").unwrap()
    }

    #[test]
    fn sync_roundtrip_added_updated_skipped() {
        let identity = test_identity();
        let trusted = vec![identity.public_key_hex()];
        let source = service_with_work("Original", 100);
        let bundle = source
            .export_sync_encrypted("sync-passphrase", &identity)
            .unwrap();

        let target = LibraryService::new(InMemoryLibrary::new(), InMemoryObjectStore::default());
        let report = target
            .import_sync_encrypted(&bundle, "sync-passphrase", &trusted)
            .unwrap();
        assert_eq!(report.works_added, 1);
        assert_eq!(target.list_works().unwrap()[0].work.title, "Original");

        let again = target
            .import_sync_encrypted(&bundle, "sync-passphrase", &trusted)
            .unwrap();
        assert_eq!(again.works_skipped, 1);
        assert!(target
            .import_sync_encrypted(&bundle, "wrong-pass", &trusted)
            .is_err());

        // A bundle from an untrusted signer is rejected.
        let stranger = test_identity();
        let foreign = source
            .export_sync_encrypted("sync-passphrase", &stranger)
            .unwrap();
        assert!(target
            .import_sync_encrypted(&foreign, "sync-passphrase", &trusted)
            .is_err());

        // Newer updated_at wins over the older copy on a third instance.
        let mut works = target.list_works().unwrap();
        works[0].work.title = "Newer title".to_string();
        works[0].work.updated_at = 200;
        target.store().update_work(&works[0].work).unwrap();
        let newer_bundle = target
            .export_sync_encrypted("sync-passphrase", &identity)
            .unwrap();
        let third = LibraryService::new(InMemoryLibrary::new(), InMemoryObjectStore::default());
        third
            .import_sync_encrypted(&bundle, "sync-passphrase", &trusted)
            .unwrap();
        let update_report = third
            .import_sync_encrypted(&newer_bundle, "sync-passphrase", &trusted)
            .unwrap();
        assert_eq!(update_report.works_updated, 1);
        assert_eq!(third.list_works().unwrap()[0].work.title, "Newer title");
    }
}
