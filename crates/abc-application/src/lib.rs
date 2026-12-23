//! Application layer of P2P Academic & Book Commons (P2P ABC).
//!
//! Handbook §9: the frontend talks to the system only through explicit
//! application commands and typed events. Repository ports (traits) live on
//! this side of the boundary; infrastructure adapters in `abc-storage`
//! (`Sqlite*`, `InMemory*`, file object store) implement them.
//! The domain never knows which adapter is in use.

#![forbid(unsafe_code)]

use abc_domain::{
    Annotation, AnnotationId, AssetId, Author, Cid, Collection, CollectionId, ContentBlock,
    DigitalAsset, DomainError, Identifier, IdentifierType, LibraryItem, Manifestation,
    ManifestationId, ReadingProgress, ReadingStatus, StorageClass, StorageObject, Tag, TagId,
    VerificationStatus, Work, WorkId, WorkMerge, WorkMergeId, WorkType,
};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Errors crossing the ports boundary. Adapters map their internal errors
/// (SQL, I/O) into these variants; adapter details stay in the adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortError {
    NotFound(String),
    Conflict(String),
    Invalid(String),
    Storage(String),
}

impl PortError {
    pub fn not_found(what: impl fmt::Display) -> Self {
        Self::NotFound(what.to_string())
    }

    pub fn conflict(what: impl fmt::Display) -> Self {
        Self::Conflict(what.to_string())
    }

    pub fn invalid(what: impl fmt::Display) -> Self {
        Self::Invalid(what.to_string())
    }

    pub fn storage(what: impl fmt::Display) -> Self {
        Self::Storage(what.to_string())
    }
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(m) => write!(f, "not found: {m}"),
            Self::Conflict(m) => write!(f, "conflict: {m}"),
            Self::Invalid(m) => write!(f, "invalid: {m}"),
            Self::Storage(m) => write!(f, "storage error: {m}"),
        }
    }
}

impl std::error::Error for PortError {}

pub type PortResult<T> = Result<T, PortError>;

/// Liveness probe of the application layer (TASK 001b).
/// The desktop shell exposes it as the Tauri `ping` command, proving the
/// frontend → application-command path before any UI feature exists.
pub fn ping() -> &'static str {
    "pong"
}

#[cfg(test)]
mod tests {
    #[test]
    fn ping_answers_pong() {
        assert_eq!(super::ping(), "pong");
    }
}

impl From<DomainError> for PortError {
    fn from(error: DomainError) -> Self {
        Self::Invalid(error.to_string())
    }
}

/// Result of storing bytes in the object store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredObject {
    pub cid: Cid,
    /// Path relative to the store root.
    pub file_path: String,
    pub size_bytes: u64,
}

/// Port for the content-addressed object store (handbook §10).
/// Implementations must write atomically and only report success after the
/// stored bytes hash back to the CID.
pub trait ObjectStore: Send + Sync {
    fn put_verified(&self, bytes: &[u8]) -> PortResult<StoredObject>;
    fn read(&self, cid: &Cid) -> PortResult<Vec<u8>>;
    fn verify(&self, cid: &Cid) -> PortResult<bool>;
    fn contains(&self, cid: &Cid) -> PortResult<bool>;
    /// Relative paths of all objects physically present (for GC sweeps).
    fn list_object_paths(&self) -> PortResult<Vec<String>>;
    /// Removes one object by relative path; returns bytes freed (0 if absent).
    fn remove_object(&self, relative_path: &str) -> PortResult<u64>;
}

/// One author contribution to a work.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AuthorEntry {
    pub author: Author,
    pub order: i64,
    pub role: String,
}

/// A work with its authors and work-owned identifiers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkBundle {
    pub work: Work,
    pub authors: Vec<AuthorEntry>,
    pub identifiers: Vec<Identifier>,
}

/// Port for library persistence (SQLite and in-memory adapters).
pub trait LibraryStore: Send + Sync {
    // Works
    fn create_work(
        &self,
        work: &Work,
        authors: &[AuthorEntry],
        identifiers: &[Identifier],
    ) -> PortResult<()>;
    fn get_work(&self, id: &WorkId) -> PortResult<Option<WorkBundle>>;
    fn list_works(&self) -> PortResult<Vec<WorkBundle>>;
    fn update_work(&self, work: &Work) -> PortResult<()>;
    fn replace_work_authors(&self, work_id: &WorkId, authors: &[AuthorEntry]) -> PortResult<()>;

    // Manifestations (editions)
    fn create_manifestation(&self, manifestation: &Manifestation) -> PortResult<()>;
    fn create_manifestation_with_identifiers(
        &self,
        manifestation: &Manifestation,
        identifiers: &[Identifier],
    ) -> PortResult<()>;
    fn get_manifestation(&self, id: &ManifestationId) -> PortResult<Option<Manifestation>>;
    fn list_manifestations(&self, work_id: &WorkId) -> PortResult<Vec<Manifestation>>;

    // Identifiers (owner = Work or Manifestation, ADR-015)
    fn add_identifier(&self, identifier: &Identifier) -> PortResult<()>;
    fn identifiers_for_work(&self, work_id: &WorkId) -> PortResult<Vec<Identifier>>;
    fn identifiers_for_manifestation(
        &self,
        manifestation_id: &ManifestationId,
    ) -> PortResult<Vec<Identifier>>;
    /// All owners of an exact normalised (type, value): duplicate candidates.
    fn find_identifiers(
        &self,
        identifier_type: IdentifierType,
        value: &str,
    ) -> PortResult<Vec<Identifier>>;

    // Assets and storage objects
    fn create_asset(
        &self,
        asset: &DigitalAsset,
        object: &StorageObject,
        classes: &[StorageClass],
    ) -> PortResult<()>;
    fn get_asset(&self, id: &AssetId) -> PortResult<Option<DigitalAsset>>;
    fn set_distribution_consent(&self, asset_id: &AssetId, consent: bool) -> PortResult<()>;
    fn find_asset_by_cid(&self, cid: &Cid) -> PortResult<Option<DigitalAsset>>;
    fn list_assets_for_manifestation(
        &self,
        manifestation_id: &ManifestationId,
    ) -> PortResult<Vec<DigitalAsset>>;
    fn get_storage_object(&self, cid: &Cid) -> PortResult<Option<StorageObject>>;
    fn list_storage_objects(&self) -> PortResult<Vec<StorageObject>>;
    fn save_content_blocks(&self, cid: &Cid, blocks: &[ContentBlock]) -> PortResult<()>;
    fn content_blocks(&self, cid: &Cid) -> PortResult<Vec<ContentBlock>>;
    fn set_verification(&self, cid: &Cid, status: VerificationStatus, at: i64) -> PortResult<()>;
    fn add_storage_class(&self, cid: &Cid, class: StorageClass, at: i64) -> PortResult<()>;
    fn storage_classes(&self, cid: &Cid) -> PortResult<Vec<StorageClass>>;
    /// Deletes one asset row (children cascade per schema).
    fn delete_asset(&self, asset_id: &AssetId) -> PortResult<()>;
    /// Deletes one manifestation row (assets must already be gone;
    /// identifiers cascade per schema).
    fn delete_manifestation(&self, id: &ManifestationId) -> PortResult<()>;
    /// Deletes a work plus its manifestations/library item
    /// (assets must already be gone; identifiers cascade).
    /// Used by import rollback and empty-work cleanup.
    fn delete_work(&self, id: &WorkId) -> PortResult<()>;
    /// Deletes a storage object and its class/block rows. Callers
    /// must ensure no digital_assets row references the CID first.
    fn delete_storage_object(&self, cid: &Cid) -> PortResult<()>;

    // Library items, progress, annotations
    fn get_library_item(&self, work_id: &WorkId) -> PortResult<Option<LibraryItem>>;
    fn set_reading_status(&self, work_id: &WorkId, status: ReadingStatus) -> PortResult<()>;
    fn set_favorite(&self, work_id: &WorkId, favorite: bool) -> PortResult<()>;
    fn set_pinned(&self, work_id: &WorkId, pinned: bool) -> PortResult<()>;
    fn touch_opened(&self, work_id: &WorkId, at: i64) -> PortResult<()>;
    fn save_progress(&self, progress: &ReadingProgress) -> PortResult<()>;
    fn get_progress(&self, asset_id: &AssetId) -> PortResult<Option<ReadingProgress>>;
    fn add_annotation(&self, annotation: &Annotation) -> PortResult<()>;
    fn list_annotations(&self, asset_id: &AssetId) -> PortResult<Vec<Annotation>>;
    fn delete_annotation(&self, id: &AnnotationId) -> PortResult<()>;

    // Collections and tags
    fn create_collection(&self, collection: &Collection) -> PortResult<()>;
    fn list_collections(&self) -> PortResult<Vec<Collection>>;
    fn add_collection_item(
        &self,
        collection_id: &CollectionId,
        work_id: &WorkId,
        position: i64,
    ) -> PortResult<()>;
    fn collection_works(&self, collection_id: &CollectionId) -> PortResult<Vec<WorkId>>;
    fn get_or_create_tag(&self, name: &str) -> PortResult<Tag>;
    fn tag_work(&self, work_id: &WorkId, tag_id: &TagId) -> PortResult<()>;
    fn untag_work(&self, work_id: &WorkId, tag_id: &TagId) -> PortResult<()>;
    fn tags_for_work(&self, work_id: &WorkId) -> PortResult<Vec<Tag>>;

    // Work merges (explicit, audited, reversible — C5)
    fn merge_works(
        &self,
        source: &WorkId,
        target: &WorkId,
        reason: &str,
        now: i64,
    ) -> PortResult<WorkMerge>;
    fn unmerge_works(&self, merge_id: &WorkMergeId, now: i64) -> PortResult<WorkMerge>;
    fn get_work_merge(&self, id: &WorkMergeId) -> PortResult<Option<WorkMerge>>;
}

/// Filters for catalog search (TASK 005).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchFilters {
    pub language: Option<String>,
    pub year_from: Option<i32>,
    pub year_to: Option<i32>,
    pub work_type: Option<WorkType>,
}

/// Port for signing manifest bytes (implemented by the local identity in
/// `abc-storage`; key custody stays behind ADR-014).
pub trait Signer: Send + Sync {
    fn sign(&self, bytes: &[u8]) -> PortResult<Vec<u8>>;
    /// Lowercase hex of the 32-byte Ed25519 public key.
    fn public_key_hex(&self) -> String;
}

/// Port for full-text catalog search.
pub trait SearchIndex: Send + Sync {
    fn search(&self, query: &str, filters: SearchFilters) -> PortResult<Vec<WorkBundle>>;
    /// Rebuilds the index from base tables; result must be identical.
    fn rebuild(&self) -> PortResult<()>;
}
