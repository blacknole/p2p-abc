//! Domain layer of P2P Academic & Book Commons (P2P ABC).
//!
//! Handbook §8: entities, value objects, identifiers, rules and states.
//! This crate never depends on SQLite, Tauri, React, libp2p or filesystem APIs.
//! All I/O-free invariants live here (TASK 002); persistence is behind ports
//! in `abc-application` and adapters in `abc-storage`.
//!
//! Identity model (ADR-004): Work → Manifestation → DigitalAsset →
//! ContentBlock. Bibliographic identifiers belong to a Work **or** a
//! Manifestation (ADR-015). A hash proves integrity, never authenticity.

#![forbid(unsafe_code)]

pub mod error;
pub mod values;

pub use error::{DomainError, Result};
pub use values::{
    normalize_arxiv, normalize_doi, normalize_language, normalize_oclc, normalize_orcid,
    normalize_other, normalize_pmid, normalize_url, parse_isbn, validate_publication_date,
    validate_sha256_hex, Cid, IsbnKind,
};
pub use values::{
    AnnotationId, AssetId, AuthorId, CollectionId, IdentifierId, LibraryItemId, ManifestationId,
    TagId, WorkId, WorkMergeId,
};

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Enumerations mirroring the SQL CHECK constraints of handbook section 12.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkType {
    Book,
    Article,
    Journal,
    Thesis,
    Report,
    Chapter,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadingStatus {
    Pending,
    Reading,
    Read,
    Abandoned,
}

/// Distribution rights of a Manifestation (ADR-012).
/// `unknown` never permits distribution.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RightsStatus {
    Private,
    PublicDomain,
    OpenLicense,
    AuthorizedDistribution,
    #[default]
    Unknown,
    Restricted,
}

impl RightsStatus {
    /// Whether this status, by itself, allows distribution.
    /// Publishing additionally requires explicit `distribution_consent`.
    pub fn permits_distribution(self) -> bool {
        matches!(
            self,
            Self::PublicDomain | Self::OpenLicense | Self::AuthorizedDistribution
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentifierType {
    Doi,
    Isbn10,
    Isbn13,
    Issn,
    Arxiv,
    Pmid,
    Orcid,
    Oclc,
    Url,
    Other,
}

impl IdentifierType {
    /// Normalises a raw identifier value for this type.
    /// For ISBNs use [`parse_isbn`] first to learn the flavour, or the
    /// `values::normalize_isbn_or_err` helper when the type is already known.
    pub fn normalize(self, raw: &str) -> Result<String> {
        match self {
            Self::Doi => normalize_doi(raw),
            Self::Isbn10 | Self::Isbn13 => values::normalize_isbn_for_type(self, raw),
            Self::Issn => values::normalize_issn(raw),
            Self::Arxiv => values::normalize_arxiv(raw),
            Self::Pmid => values::normalize_pmid(raw),
            Self::Orcid => values::normalize_orcid(raw),
            Self::Oclc => values::normalize_oclc(raw),
            Self::Url => values::normalize_url(raw),
            Self::Other => values::normalize_other(raw),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerifiedStatus {
    #[default]
    Unverified,
    FormatValid,
    SourceConfirmed,
    Conflicting,
}

/// Integrity of a stored object. Truth lives in `storage_objects` (C3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Pending,
    Verified,
    Failed,
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessingStatus {
    Imported,
    Inspected,
    Processed,
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AssetFormat {
    Pdf,
    Epub,
}

/// Independent storage classes: one CID may hold several (C4).
/// A CID may only be deleted when no protective class remains.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StorageClass {
    #[serde(rename = "PERSONAL")]
    Personal,
    #[serde(rename = "PINNED")]
    Pinned,
    #[serde(rename = "PRESERVATION")]
    Preservation,
    #[serde(rename = "CACHE")]
    Cache,
    #[serde(rename = "TEMPORARY")]
    Temporary,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    #[default]
    Private,
    Shared,
    Public,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationType {
    Highlight,
    Note,
    Bookmark,
}

// ---------------------------------------------------------------------------
// Identifier ownership (ADR-015): exactly one owner by construction.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum IdentifierOwner {
    Work(WorkId),
    Manifestation(ManifestationId),
}

impl IdentifierOwner {
    pub fn work_id(self) -> Option<WorkId> {
        match self {
            Self::Work(id) => Some(id),
            Self::Manifestation(_) => None,
        }
    }

    pub fn manifestation_id(self) -> Option<ManifestationId> {
        match self {
            Self::Work(_) => None,
            Self::Manifestation(id) => Some(id),
        }
    }
}

// ---------------------------------------------------------------------------
// Entities
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Work {
    pub id: WorkId,
    pub title: String,
    pub subtitle: Option<String>,
    pub abstract_text: Option<String>,
    pub publication_year: Option<i32>,
    pub language: Option<String>,
    pub work_type: WorkType,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Work {
    pub fn validate(&self) -> Result<()> {
        if self.title.trim().is_empty() {
            return Err(DomainError::EmptyTitle);
        }
        if let Some(year) = self.publication_year {
            if !(-3000..=3000).contains(&year) {
                return Err(DomainError::InvalidYear(year));
            }
        }
        if let Some(lang) = &self.language {
            normalize_language(lang)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Author {
    pub id: AuthorId,
    pub display_name: String,
    pub given_name: Option<String>,
    pub family_name: Option<String>,
    pub orcid: Option<String>,
}

impl Author {
    pub fn validate(&self) -> Result<()> {
        if self.display_name.trim().is_empty() {
            return Err(DomainError::EmptyDisplayName);
        }
        if let Some(orcid) = &self.orcid {
            values::normalize_orcid(orcid)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifestation {
    pub id: ManifestationId,
    pub work_id: WorkId,
    pub edition: Option<String>,
    pub version_label: Option<String>,
    pub publisher: Option<String>,
    pub publication_date: Option<String>,
    pub language: Option<String>,
    pub license: Option<String>,
    pub rights_status: RightsStatus,
    pub created_at: i64,
}

impl Manifestation {
    pub fn validate(&self) -> Result<()> {
        if let Some(date) = &self.publication_date {
            validate_publication_date(date)?;
        }
        if let Some(lang) = &self.language {
            normalize_language(lang)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Identifier {
    pub id: IdentifierId,
    pub owner: IdentifierOwner,
    pub identifier_type: IdentifierType,
    /// Normalised value (see `values` module docs).
    pub value: String,
    pub source: Option<String>,
    pub verified_status: VerifiedStatus,
}

impl Identifier {
    /// Creates an identifier, normalising and validating the raw value.
    /// Successful normalisation means the format is valid.
    pub fn new(
        owner: IdentifierOwner,
        identifier_type: IdentifierType,
        raw_value: &str,
        source: Option<String>,
    ) -> Result<Self> {
        let value = identifier_type.normalize(raw_value)?;
        Ok(Self {
            id: IdentifierId::new_v7(),
            owner,
            identifier_type,
            value,
            source,
            verified_status: VerifiedStatus::FormatValid,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DigitalAsset {
    pub id: AssetId,
    pub manifestation_id: ManifestationId,
    pub cid: Cid,
    pub format: AssetFormat,
    pub size_bytes: u64,
    pub original_filename: Option<String>,
    /// SHA-256 hex of the file as imported (before any normalisation).
    pub original_hash: Option<String>,
    pub processing_status: ProcessingStatus,
    pub distribution_consent: bool,
    pub created_at: i64,
}

impl DigitalAsset {
    /// Historical gate (handbook §27, ADR-012 as originally accepted):
    /// explicit consent **and** permitting rights. Since the owner
    /// addendum of 18/12/2026 the network layer no longer consults
    /// this; it remains as a provenance classification helper.
    pub fn can_distribute(&self, rights: RightsStatus) -> bool {
        self.distribution_consent && rights.permits_distribution()
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(hash) = &self.original_hash {
            validate_sha256_hex(hash)?;
        }
        Ok(())
    }
}

/// Content-addressed stored object (integrity truth, C3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StorageObject {
    pub cid: Cid,
    /// Relative to the store root; never absolute, never escaping via `..`.
    pub file_path: String,
    pub size_bytes: u64,
    pub verification_status: VerificationStatus,
    pub last_verified_at: Option<i64>,
    pub created_at: i64,
}

impl StorageObject {
    pub fn validate(&self) -> Result<()> {
        validate_relative_store_path(&self.file_path)
    }
}

pub fn validate_relative_store_path(path: &str) -> Result<()> {
    let bad = path.is_empty()
        || path.starts_with('/')
        || path.starts_with('\\')
        || path
            .split(['/', '\\'])
            .any(|seg| seg == ".." || seg.is_empty());
    if bad {
        Err(DomainError::InvalidFilePath(path.to_string()))
    } else {
        Ok(())
    }
}

/// Addressable fragment of an asset (type only in TASK 002; persistence
/// arrives with Milestones 3–4, handbook §12.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentBlock {
    pub asset_cid: Cid,
    pub index: u32,
    pub block_hash: String,
    pub offset: u64,
    pub length: u64,
}

impl ContentBlock {
    pub fn validate(&self) -> Result<()> {
        validate_sha256_hex(&self.block_hash)?;
        if self.length == 0 {
            return Err(DomainError::ZeroBlockLength);
        }
        Ok(())
    }
}

/// Explicit, audited, reversible work fusion (C5).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkMerge {
    pub id: WorkMergeId,
    pub source_work_id: WorkId,
    pub target_work_id: WorkId,
    pub reason: String,
    pub merged_at: i64,
    pub reverted_at: Option<i64>,
}

impl WorkMerge {
    pub fn validate(&self) -> Result<()> {
        if self.source_work_id == self.target_work_id {
            return Err(DomainError::InvalidIdentifierValue(
                "cannot merge a work into itself".to_string(),
            ));
        }
        if self.reason.trim().is_empty() {
            return Err(DomainError::InvalidIdentifierValue(
                "merge reason must not be empty".to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LibraryItem {
    pub id: LibraryItemId,
    pub work_id: WorkId,
    pub reading_status: ReadingStatus,
    pub is_favorite: bool,
    pub is_pinned: bool,
    pub date_added: i64,
    pub last_opened_at: Option<i64>,
}

impl LibraryItem {
    pub fn new(work_id: WorkId, now: i64) -> Self {
        Self {
            id: LibraryItemId::new_v7(),
            work_id,
            reading_status: ReadingStatus::Pending,
            is_favorite: false,
            is_pinned: false,
            date_added: now,
            last_opened_at: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReadingProgress {
    pub asset_id: AssetId,
    /// JSON position data: PDF page or EPUB CFI.
    pub position_data: String,
    pub percent: Option<f64>,
    pub updated_at: i64,
}

impl ReadingProgress {
    pub fn validate(&self) -> Result<()> {
        if self.position_data.trim().is_empty() {
            return Err(DomainError::EmptyPositionData);
        }
        if let Some(p) = self.percent {
            if !(0.0..=100.0).contains(&p) {
                return Err(DomainError::InvalidPercent);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub id: CollectionId,
    pub name: String,
    pub description: Option<String>,
    pub visibility: Visibility,
    pub created_at: i64,
}

impl Collection {
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(DomainError::EmptyCollectionName);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub id: TagId,
    pub name: String,
}

impl Tag {
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(DomainError::EmptyTagName);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    pub id: AnnotationId,
    pub asset_id: AssetId,
    pub page_number: Option<i64>,
    pub anchor_data: Option<String>,
    pub annotation_type: AnnotationType,
    pub content: Option<String>,
    pub color: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Annotation {
    pub fn validate(&self) -> Result<()> {
        if let Some(page) = self.page_number {
            if page < 0 {
                return Err(DomainError::NegativePageNumber);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_work() -> Work {
        Work {
            id: WorkId::new_v7(),
            title: "The Art of Computer Programming".to_string(),
            subtitle: None,
            abstract_text: None,
            publication_year: Some(1968),
            language: Some("en".to_string()),
            work_type: WorkType::Book,
            created_at: 1_700_000_000,
            updated_at: 1_700_000_000,
        }
    }

    #[test]
    fn work_validation_rejects_empty_title_and_bad_year() {
        let mut w = sample_work();
        assert!(w.validate().is_ok());
        w.title = "  ".to_string();
        assert_eq!(w.validate(), Err(DomainError::EmptyTitle));
        let mut w = sample_work();
        w.publication_year = Some(4000);
        assert!(matches!(w.validate(), Err(DomainError::InvalidYear(4000))));
    }

    #[test]
    fn identifier_owner_is_exactly_one_by_construction() {
        let work_id = WorkId::new_v7();
        let id = Identifier::new(
            IdentifierOwner::Work(work_id),
            IdentifierType::Doi,
            "HTTPS://DOI.ORG/10.1000/ABC",
            None,
        )
        .unwrap();
        assert_eq!(id.owner.work_id(), Some(work_id));
        assert_eq!(id.owner.manifestation_id(), None);
        assert_eq!(id.value, "10.1000/abc");
        assert_eq!(id.verified_status, VerifiedStatus::FormatValid);
    }

    #[test]
    fn unknown_rights_never_permit_distribution() {
        assert!(!RightsStatus::Unknown.permits_distribution());
        assert!(!RightsStatus::Private.permits_distribution());
        assert!(!RightsStatus::Restricted.permits_distribution());
        assert!(RightsStatus::PublicDomain.permits_distribution());
        assert!(RightsStatus::OpenLicense.permits_distribution());
        assert!(RightsStatus::AuthorizedDistribution.permits_distribution());
        assert_eq!(RightsStatus::default(), RightsStatus::Unknown);
    }

    #[test]
    fn asset_distribution_requires_both_gates() {
        let asset = DigitalAsset {
            id: AssetId::new_v7(),
            manifestation_id: ManifestationId::new_v7(),
            cid: Cid::new("bafkreihdwdcefgh4dqkjv67uzcmw7ojee6xedzdetojuzjevvtgnuhu3a").unwrap(),
            format: AssetFormat::Pdf,
            size_bytes: 10,
            original_filename: None,
            original_hash: None,
            processing_status: ProcessingStatus::Imported,
            distribution_consent: false,
            created_at: 1,
        };
        assert!(!asset.can_distribute(RightsStatus::PublicDomain)); // no consent
        let mut consented = asset;
        consented.distribution_consent = true;
        assert!(!consented.can_distribute(RightsStatus::Unknown)); // rights gate
        assert!(consented.can_distribute(RightsStatus::OpenLicense));
    }

    #[test]
    fn storage_path_must_stay_inside_store() {
        assert!(validate_relative_store_path("objects/ab/cid").is_ok());
        assert!(validate_relative_store_path("/etc/passwd").is_err());
        assert!(validate_relative_store_path("objects/../secret").is_err());
        assert!(validate_relative_store_path("").is_err());
    }

    #[test]
    fn serde_roundtrip_entities() {
        let work = sample_work();
        let json = serde_json::to_string(&work).unwrap();
        let back: Work = serde_json::from_str(&json).unwrap();
        assert_eq!(work, back);
        let cls = StorageClass::Pinned;
        assert_eq!(serde_json::to_string(&cls).unwrap(), "\"PINNED\"");
        assert_eq!(
            serde_json::from_str::<StorageClass>("\"PERSONAL\"").unwrap(),
            StorageClass::Personal
        );
        assert_eq!(
            serde_json::to_string(&RightsStatus::OpenLicense).unwrap(),
            "\"open_license\""
        );
    }
}
