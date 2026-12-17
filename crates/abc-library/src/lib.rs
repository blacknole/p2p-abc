//! Local library services of P2P Academic & Book Commons (P2P ABC).
//!
//! Application services (TASK 004) coordinating the ports of
//! `abc-application`: works/manifestations/assets, identifiers with
//! duplicate-candidate detection (never auto-merged), document import
//! into the content-addressed store (TASK 006), reading progress,
//! annotations, collections, tags, explicit work merges, offline search
//! (TASK 005) and bibliographic export (TASK 008, JSON/BibTeX/RIS).
//! Everything works offline; full-text parsing of untrusted documents
//! stays behind ADR-008 workers (import here only identifies format by
//! magic bytes, hashes and stores — it never executes or parses files).

#![forbid(unsafe_code)]

use abc_application::{
    AuthorEntry, LibraryStore, ObjectStore, PortError, SearchFilters, SearchIndex, StoredObject,
    WorkBundle,
};
use abc_domain::{
    normalize_language, Annotation, AnnotationId, AnnotationType, AssetFormat, AssetId, Author,
    AuthorId, Cid, Collection, CollectionId, DigitalAsset, DomainError, Identifier,
    IdentifierOwner, IdentifierType, Manifestation, ManifestationId, ProcessingStatus,
    ReadingProgress, ReadingStatus, RightsStatus, StorageClass, StorageObject, Tag,
    VerificationStatus, Visibility, Work, WorkId, WorkMerge, WorkMergeId, WorkType,
};
use sha2::{Digest, Sha256};
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum accepted import size (100 MiB).
pub const MAX_IMPORT_BYTES: usize = 100 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum ServiceError {
    Domain(DomainError),
    Port(PortError),
    RejectedFormat(String),
    TooLarge { size: usize, limit: usize },
    NotFound(String),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Domain(e) => write!(f, "{e}"),
            Self::Port(e) => write!(f, "{e}"),
            Self::RejectedFormat(m) => write!(f, "rejected document: {m}"),
            Self::TooLarge { size, limit } => {
                write!(f, "document of {size} bytes exceeds limit of {limit} bytes")
            }
            Self::NotFound(m) => write!(f, "not found: {m}"),
        }
    }
}

impl std::error::Error for ServiceError {}

impl From<DomainError> for ServiceError {
    fn from(error: DomainError) -> Self {
        Self::Domain(error)
    }
}

impl From<PortError> for ServiceError {
    fn from(error: PortError) -> Self {
        Self::Port(error)
    }
}

pub type ServiceResult<T> = Result<T, ServiceError>;

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Author data supplied by callers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewAuthor {
    pub display_name: String,
    pub given_name: Option<String>,
    pub family_name: Option<String>,
    pub orcid: Option<String>,
}

/// Raw bibliographic identifier input; normalised by the domain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewIdentifier {
    pub identifier_type: IdentifierType,
    pub raw_value: String,
    pub source: Option<String>,
}

/// Request to create a work with authors and work-owned identifiers.
#[derive(Clone, Debug, PartialEq)]
pub struct CreateWorkRequest {
    pub title: String,
    pub subtitle: Option<String>,
    pub abstract_text: Option<String>,
    pub publication_year: Option<i32>,
    pub language: Option<String>,
    pub work_type: WorkType,
    pub authors: Vec<NewAuthor>,
    pub identifiers: Vec<NewIdentifier>,
}

/// Request to add a manifestation (edition) to an existing work.
#[derive(Clone, Debug, PartialEq)]
pub struct AddManifestationRequest {
    pub work_id: WorkId,
    pub edition: Option<String>,
    pub publisher: Option<String>,
    pub publication_date: Option<String>,
    pub language: Option<String>,
    pub rights_status: RightsStatus,
    pub identifiers: Vec<NewIdentifier>,
}

/// Request to import a document file.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportRequest {
    pub data: Vec<u8>,
    pub original_filename: String,
    pub work: CreateWorkRequest,
    pub edition: Option<String>,
    pub publisher: Option<String>,
    pub publication_date: Option<String>,
    pub manifestation_language: Option<String>,
    pub rights_status: RightsStatus,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImportOutcome {
    Imported(DigitalAsset),
    /// The same content (CID) is already in the library; carries the
    /// previously imported asset. Nothing new was created.
    Duplicate(DigitalAsset),
}

impl ImportOutcome {
    pub fn asset(&self) -> &DigitalAsset {
        match self {
            Self::Imported(a) | Self::Duplicate(a) => a,
        }
    }

    pub fn is_duplicate(&self) -> bool {
        matches!(self, Self::Duplicate(_))
    }
}

/// Identifies a document by magic bytes — never by filename extension.
pub fn identify_format(data: &[u8]) -> ServiceResult<AssetFormat> {
    if data.starts_with(b"%PDF-") {
        return Ok(AssetFormat::Pdf);
    }
    if data.starts_with(b"PK\x03\x04") {
        // EPUB: a ZIP whose early `mimetype` entry names the EPUB type.
        let probe = &data[..data.len().min(8192)];
        if probe
            .windows(b"application/epub+zip".len())
            .any(|w| w == b"application/epub+zip")
        {
            return Ok(AssetFormat::Epub);
        }
        return Err(ServiceError::RejectedFormat(
            "ZIP container without EPUB mimetype".to_string(),
        ));
    }
    Err(ServiceError::RejectedFormat(
        "unrecognised magic bytes (expected PDF or EPUB)".to_string(),
    ))
}

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Application service over a library store and an object store.
pub struct LibraryService<S, O> {
    store: S,
    objects: O,
}

impl<S: LibraryStore, O: ObjectStore> LibraryService<S, O> {
    pub fn new(store: S, objects: O) -> Self {
        Self { store, objects }
    }

    pub fn store(&self) -> &S {
        &self.store
    }

    pub fn objects(&self) -> &O {
        &self.objects
    }

    pub fn create_work(&self, request: CreateWorkRequest) -> ServiceResult<WorkBundle> {
        let now = now_secs();
        let language = match &request.language {
            Some(lang) => Some(normalize_language(lang)?),
            None => None,
        };
        let work = Work {
            id: WorkId::new_v7(),
            title: request.title,
            subtitle: request.subtitle,
            abstract_text: request.abstract_text,
            publication_year: request.publication_year,
            language,
            work_type: request.work_type,
            created_at: now,
            updated_at: now,
        };
        work.validate()?;
        let authors: Vec<AuthorEntry> = request
            .authors
            .iter()
            .enumerate()
            .map(|(index, author)| {
                Ok(AuthorEntry {
                    author: Author {
                        id: AuthorId::new_v7(),
                        display_name: author.display_name.clone(),
                        given_name: author.given_name.clone(),
                        family_name: author.family_name.clone(),
                        orcid: author.orcid.clone(),
                    },
                    order: index as i64,
                    role: "author".to_string(),
                })
            })
            .collect::<ServiceResult<Vec<_>>>()?;
        let identifiers: Vec<Identifier> = request
            .identifiers
            .iter()
            .map(|input| {
                Identifier::new(
                    IdentifierOwner::Work(work.id),
                    input.identifier_type,
                    &input.raw_value,
                    input.source.clone(),
                )
                .map_err(ServiceError::from)
            })
            .collect::<ServiceResult<Vec<_>>>()?;
        self.store.create_work(&work, &authors, &identifiers)?;
        self.get_work(work.id)
    }

    pub fn get_work(&self, id: WorkId) -> ServiceResult<WorkBundle> {
        self.store
            .get_work(&id)?
            .ok_or_else(|| ServiceError::NotFound(format!("work {id}")))
    }

    pub fn list_works(&self) -> ServiceResult<Vec<WorkBundle>> {
        Ok(self.store.list_works()?)
    }

    /// Works ordered by most recent library activity (opened, then added).
    pub fn list_recent(&self, limit: usize) -> ServiceResult<Vec<WorkBundle>> {
        let mut bundles = self.store.list_works()?;
        let mut keys: Vec<(i64, WorkId)> = Vec::new();
        for bundle in &bundles {
            let item = self.store.get_library_item(&bundle.work.id)?;
            let activity = item
                .and_then(|i| i.last_opened_at)
                .unwrap_or(bundle.work.created_at);
            keys.push((activity, bundle.work.id));
        }
        keys.sort_by(|a, b| b.cmp(a));
        bundles.sort_by_key(|b| {
            keys.iter()
                .position(|(_, id)| *id == b.work.id)
                .unwrap_or(usize::MAX)
        });
        bundles.truncate(limit);
        Ok(bundles)
    }

    pub fn update_work_metadata(
        &self,
        work_id: WorkId,
        title: Option<String>,
        subtitle: Option<String>,
        abstract_text: Option<String>,
        publication_year: Option<i32>,
    ) -> ServiceResult<WorkBundle> {
        let mut bundle = self.get_work(work_id)?;
        if let Some(title) = title {
            bundle.work.title = title;
        }
        if subtitle.is_some() {
            bundle.work.subtitle = subtitle;
        }
        if abstract_text.is_some() {
            bundle.work.abstract_text = abstract_text;
        }
        if publication_year.is_some() {
            bundle.work.publication_year = publication_year;
        }
        bundle.work.updated_at = now_secs();
        bundle.work.validate()?;
        self.store.update_work(&bundle.work)?;
        self.get_work(work_id)
    }

    pub fn add_manifestation(
        &self,
        request: AddManifestationRequest,
    ) -> ServiceResult<Manifestation> {
        self.get_work(request.work_id)?;
        let manifestation = Manifestation {
            id: ManifestationId::new_v7(),
            work_id: request.work_id,
            edition: request.edition,
            version_label: None,
            publisher: request.publisher,
            publication_date: request.publication_date,
            language: match &request.language {
                Some(lang) => Some(normalize_language(lang)?),
                None => None,
            },
            license: None,
            rights_status: request.rights_status,
            created_at: now_secs(),
        };
        manifestation.validate()?;
        let identifiers: Vec<Identifier> = request
            .identifiers
            .iter()
            .map(|input| {
                Identifier::new(
                    IdentifierOwner::Manifestation(manifestation.id),
                    input.identifier_type,
                    &input.raw_value,
                    input.source.clone(),
                )
                .map_err(ServiceError::from)
            })
            .collect::<ServiceResult<Vec<_>>>()?;
        self.store
            .create_manifestation_with_identifiers(&manifestation, &identifiers)?;
        Ok(manifestation)
    }

    pub fn list_manifestations(&self, work_id: WorkId) -> ServiceResult<Vec<Manifestation>> {
        Ok(self.store.list_manifestations(&work_id)?)
    }

    pub fn add_identifier(
        &self,
        owner: IdentifierOwner,
        identifier_type: IdentifierType,
        raw_value: &str,
        source: Option<String>,
    ) -> ServiceResult<Identifier> {
        let identifier = Identifier::new(owner, identifier_type, raw_value, source)?;
        self.store.add_identifier(&identifier)?;
        Ok(identifier)
    }

    /// Other records carrying the same normalised identifier (or the same
    /// CID): candidates for human review, never automatic merges.
    pub fn duplicate_candidates(
        &self,
        identifier_type: IdentifierType,
        raw_value: &str,
    ) -> ServiceResult<Vec<Identifier>> {
        let normalized = identifier_type.normalize(raw_value)?;
        Ok(self.store.find_identifiers(identifier_type, &normalized)?)
    }

    pub fn find_asset_by_cid(&self, cid: &Cid) -> ServiceResult<Option<DigitalAsset>> {
        Ok(self.store.find_asset_by_cid(cid)?)
    }

    /// Imports a PDF/EPUB: identifies format by magic bytes, enforces size
    /// limits, hashes (original + CID), stores atomically in the object
    /// store, and only then registers work/manifestation/asset rows.
    /// Imported assets always start as `rights_status = unknown` unless the
    /// caller declares otherwise, and `distribution_consent = false`.
    pub fn import_document(&self, request: ImportRequest) -> ServiceResult<ImportOutcome> {
        if request.data.len() > MAX_IMPORT_BYTES {
            return Err(ServiceError::TooLarge {
                size: request.data.len(),
                limit: MAX_IMPORT_BYTES,
            });
        }
        let format = identify_format(&request.data)?;
        let original_hash = sha256_hex(&request.data);
        let stored: StoredObject = self.objects.put_verified(&request.data)?;
        if let Some(existing) = self.store.find_asset_by_cid(&stored.cid)? {
            return Ok(ImportOutcome::Duplicate(existing));
        }
        let now = now_secs();
        let bundle = self.create_work(request.work)?;
        let manifestation = self.add_manifestation(AddManifestationRequest {
            work_id: bundle.work.id,
            edition: request.edition,
            publisher: request.publisher,
            publication_date: request.publication_date,
            language: request.manifestation_language,
            rights_status: request.rights_status,
            identifiers: Vec::new(),
        })?;
        let asset = DigitalAsset {
            id: AssetId::new_v7(),
            manifestation_id: manifestation.id,
            cid: stored.cid.clone(),
            format,
            size_bytes: stored.size_bytes,
            original_filename: Some(request.original_filename),
            original_hash: Some(original_hash),
            processing_status: ProcessingStatus::Imported,
            distribution_consent: false,
            created_at: now,
        };
        let object = StorageObject {
            cid: stored.cid.clone(),
            file_path: stored.file_path,
            size_bytes: stored.size_bytes,
            verification_status: VerificationStatus::Verified,
            last_verified_at: Some(now),
            created_at: now,
        };
        self.store
            .create_asset(&asset, &object, &[StorageClass::Personal])?;
        Ok(ImportOutcome::Imported(asset))
    }

    pub fn get_asset(&self, asset_id: AssetId) -> ServiceResult<DigitalAsset> {
        self.store
            .get_asset(&asset_id)?
            .ok_or_else(|| ServiceError::NotFound(format!("asset {asset_id}")))
    }

    pub fn read_asset_bytes(&self, asset_id: AssetId) -> ServiceResult<Vec<u8>> {
        let asset = self.get_asset(asset_id)?;
        Ok(self.objects.read(&asset.cid)?)
    }

    /// Recomputes the object hash and records the outcome in
    /// `storage_objects.verification_status` (integrity truth).
    pub fn verify_asset(&self, asset_id: AssetId) -> ServiceResult<bool> {
        let asset = self.get_asset(asset_id)?;
        let ok = self.objects.verify(&asset.cid)?;
        let status = if ok {
            VerificationStatus::Verified
        } else {
            VerificationStatus::Failed
        };
        self.store
            .set_verification(&asset.cid, status, now_secs())?;
        Ok(ok)
    }

    pub fn set_reading_status(&self, work_id: WorkId, status: ReadingStatus) -> ServiceResult<()> {
        Ok(self.store.set_reading_status(&work_id, status)?)
    }

    pub fn set_favorite(&self, work_id: WorkId, favorite: bool) -> ServiceResult<()> {
        Ok(self.store.set_favorite(&work_id, favorite)?)
    }

    pub fn set_pinned(&self, work_id: WorkId, pinned: bool) -> ServiceResult<()> {
        Ok(self.store.set_pinned(&work_id, pinned)?)
    }

    /// Marks a work opened now; moves `pending` works to `reading`.
    pub fn open_work(&self, work_id: WorkId) -> ServiceResult<()> {
        self.store.touch_opened(&work_id, now_secs())?;
        if let Some(item) = self.store.get_library_item(&work_id)? {
            if item.reading_status == ReadingStatus::Pending {
                self.store
                    .set_reading_status(&work_id, ReadingStatus::Reading)?;
            }
        }
        Ok(())
    }

    pub fn save_progress(
        &self,
        asset_id: AssetId,
        position_data: String,
        percent: Option<f64>,
    ) -> ServiceResult<()> {
        self.get_asset(asset_id)?;
        let progress = ReadingProgress {
            asset_id,
            position_data,
            percent,
            updated_at: now_secs(),
        };
        progress.validate()?;
        Ok(self.store.save_progress(&progress)?)
    }

    pub fn get_progress(&self, asset_id: AssetId) -> ServiceResult<Option<ReadingProgress>> {
        Ok(self.store.get_progress(&asset_id)?)
    }

    pub fn add_annotation(
        &self,
        asset_id: AssetId,
        annotation_type: AnnotationType,
        page_number: Option<i64>,
        content: Option<String>,
        color: Option<String>,
    ) -> ServiceResult<Annotation> {
        self.get_asset(asset_id)?;
        let now = now_secs();
        let annotation = Annotation {
            id: AnnotationId::new_v7(),
            asset_id,
            page_number,
            anchor_data: None,
            annotation_type,
            content,
            color,
            created_at: now,
            updated_at: now,
        };
        annotation.validate()?;
        self.store.add_annotation(&annotation)?;
        Ok(annotation)
    }

    pub fn list_annotations(&self, asset_id: AssetId) -> ServiceResult<Vec<Annotation>> {
        Ok(self.store.list_annotations(&asset_id)?)
    }

    pub fn delete_annotation(&self, annotation_id: AnnotationId) -> ServiceResult<()> {
        Ok(self.store.delete_annotation(&annotation_id)?)
    }

    pub fn create_collection(
        &self,
        name: String,
        description: Option<String>,
    ) -> ServiceResult<Collection> {
        let collection = Collection {
            id: CollectionId::new_v7(),
            name,
            description,
            visibility: Visibility::Private,
            created_at: now_secs(),
        };
        collection.validate()?;
        self.store.create_collection(&collection)?;
        Ok(collection)
    }

    pub fn add_to_collection(
        &self,
        collection_id: CollectionId,
        work_id: WorkId,
    ) -> ServiceResult<()> {
        self.get_work(work_id)?;
        let position = self.store.collection_works(&collection_id)?.len() as i64;
        Ok(self
            .store
            .add_collection_item(&collection_id, &work_id, position)?)
    }

    pub fn collection_works(&self, collection_id: CollectionId) -> ServiceResult<Vec<WorkBundle>> {
        let mut bundles = Vec::new();
        for work_id in self.store.collection_works(&collection_id)? {
            bundles.push(self.get_work(work_id)?);
        }
        Ok(bundles)
    }

    pub fn tag_work(&self, work_id: WorkId, tag_name: &str) -> ServiceResult<Tag> {
        self.get_work(work_id)?;
        let tag = self.store.get_or_create_tag(tag_name)?;
        self.store.tag_work(&work_id, &tag.id)?;
        Ok(tag)
    }

    pub fn tags_for_work(&self, work_id: WorkId) -> ServiceResult<Vec<Tag>> {
        Ok(self.store.tags_for_work(&work_id)?)
    }

    /// Explicit, audited, reversible fusion of two works (C5).
    pub fn merge_works(
        &self,
        source: WorkId,
        target: WorkId,
        reason: &str,
    ) -> ServiceResult<WorkMerge> {
        Ok(self
            .store
            .merge_works(&source, &target, reason, now_secs())?)
    }

    pub fn unmerge_works(&self, merge_id: WorkMergeId) -> ServiceResult<WorkMerge> {
        Ok(self.store.unmerge_works(&merge_id, now_secs())?)
    }

    pub fn search(&self, query: &str, filters: SearchFilters) -> ServiceResult<Vec<WorkBundle>>
    where
        S: SearchIndex,
    {
        Ok(self.store.search(query, filters)?)
    }

    pub fn rebuild_search_index(&self) -> ServiceResult<()>
    where
        S: SearchIndex,
    {
        Ok(self.store.rebuild()?)
    }

    // -- Export (TASK 008) -------------------------------------------------

    pub fn export_work_json(&self, work_id: WorkId) -> ServiceResult<String> {
        let bundle = self.get_work(work_id)?;
        serde_json::to_string_pretty(&bundle)
            .map_err(|e| ServiceError::Port(PortError::storage(e.to_string())))
    }

    /// Re-imports a per-work JSON export (see [`Self::export_work_json`])
    /// into this library. Conflicts surface as port errors.
    pub fn import_work_json(&self, json: &str) -> ServiceResult<WorkId> {
        let bundle: WorkBundle = serde_json::from_str(json)
            .map_err(|e| ServiceError::Port(PortError::invalid(format!("bad export JSON: {e}"))))?;
        bundle.work.validate()?;
        for entry in &bundle.authors {
            entry.author.validate()?;
        }
        self.store
            .create_work(&bundle.work, &bundle.authors, &bundle.identifiers)?;
        Ok(bundle.work.id)
    }

    pub fn export_bibtex(&self, work_id: WorkId) -> ServiceResult<String> {
        let bundle = self.get_work(work_id)?;
        let manifestations = self.store.list_manifestations(&work_id)?;
        Ok(to_bibtex(&bundle, manifestations.first()))
    }

    pub fn export_ris(&self, work_id: WorkId) -> ServiceResult<String> {
        let bundle = self.get_work(work_id)?;
        let manifestations = self.store.list_manifestations(&work_id)?;
        Ok(to_ris(&bundle, manifestations.first()))
    }
}

fn bibtex_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        if matches!(c, '\\' | '&' | '%' | '$' | '#' | '_' | '{' | '}') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn bibtex_entry_type(work_type: WorkType) -> &'static str {
    match work_type {
        WorkType::Book => "book",
        WorkType::Article | WorkType::Journal => "article",
        WorkType::Thesis => "phdthesis",
        WorkType::Report => "techreport",
        WorkType::Chapter => "incollection",
        WorkType::Other => "misc",
    }
}

fn bibtex_key(bundle: &WorkBundle) -> String {
    let author_part = bundle
        .authors
        .first()
        .map(|entry| {
            entry
                .author
                .family_name
                .clone()
                .unwrap_or_else(|| {
                    entry
                        .author
                        .display_name
                        .split_whitespace()
                        .next_back()
                        .unwrap_or("anon")
                        .to_string()
                })
                .to_lowercase()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "anon".to_string());
    let year_part = bundle
        .work
        .publication_year
        .map(|y| y.to_string())
        .unwrap_or_else(|| "nd".to_string());
    let id_part: String = bundle.work.id.to_string().chars().take(6).collect();
    format!("{author_part}{year_part}{id_part}")
}

pub fn to_bibtex(bundle: &WorkBundle, manifestation: Option<&Manifestation>) -> String {
    let mut fields: Vec<String> = Vec::new();
    if !bundle.authors.is_empty() {
        let authors = bundle
            .authors
            .iter()
            .map(|entry| bibtex_escape(&entry.author.display_name))
            .collect::<Vec<_>>()
            .join(" and ");
        fields.push(format!("author = {{{authors}}}"));
    }
    fields.push(format!("title = {{{}}}", bibtex_escape(&bundle.work.title)));
    if let Some(year) = bundle.work.publication_year {
        fields.push(format!("year = {{{year}}}"));
    }
    if let Some(publisher) = manifestation.and_then(|m| m.publisher.as_ref()) {
        fields.push(format!("publisher = {{{}}}", bibtex_escape(publisher)));
    }
    if let Some(edition) = manifestation.and_then(|m| m.edition.as_ref()) {
        fields.push(format!("edition = {{{}}}", bibtex_escape(edition)));
    }
    for identifier in &bundle.identifiers {
        let field = match identifier.identifier_type {
            IdentifierType::Doi => Some("doi"),
            IdentifierType::Isbn13 | IdentifierType::Isbn10 => Some("isbn"),
            _ => None,
        };
        if let Some(field) = field {
            fields.push(format!(
                "{field} = {{{}}}",
                bibtex_escape(&identifier.value)
            ));
        }
    }
    format!(
        "@{}{{{},\n  {}\n}}\n",
        bibtex_entry_type(bundle.work.work_type),
        bibtex_key(bundle),
        fields.join(",\n  ")
    )
}

pub fn to_ris(bundle: &WorkBundle, manifestation: Option<&Manifestation>) -> String {
    let type_code = match bundle.work.work_type {
        WorkType::Book | WorkType::Chapter => "BOOK",
        WorkType::Article => "JOUR",
        WorkType::Thesis => "THES",
        WorkType::Report => "RPRT",
        WorkType::Journal => "SER",
        WorkType::Other => "GEN",
    };
    let mut lines = vec![format!("TY  - {type_code}")];
    for entry in &bundle.authors {
        lines.push(format!("AU  - {}", entry.author.display_name));
    }
    lines.push(format!("TI  - {}", bundle.work.title));
    if let Some(year) = bundle.work.publication_year {
        lines.push(format!("PY  - {year}"));
    }
    if let Some(abstract_text) = &bundle.work.abstract_text {
        lines.push(format!("AB  - {abstract_text}"));
    }
    if let Some(publisher) = manifestation.and_then(|m| m.publisher.as_ref()) {
        lines.push(format!("PB  - {publisher}"));
    }
    for identifier in &bundle.identifiers {
        let tag = match identifier.identifier_type {
            IdentifierType::Doi => Some("DO"),
            IdentifierType::Isbn10 | IdentifierType::Isbn13 => Some("SN"),
            _ => None,
        };
        if let Some(tag) = tag {
            lines.push(format!("{tag}  - {}", identifier.value));
        }
    }
    lines.push("ER  - ".to_string());
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_identification_by_magic_bytes() {
        assert_eq!(
            identify_format(b"%PDF-1.7\nrest").unwrap(),
            AssetFormat::Pdf
        );
        let epub = b"PK\x03\x04....application/epub+zip....";
        assert_eq!(identify_format(epub).unwrap(), AssetFormat::Epub);
        assert!(matches!(
            identify_format(b"PK\x03\x04plain zip"),
            Err(ServiceError::RejectedFormat(_))
        ));
        assert!(matches!(
            identify_format(b"hello"),
            Err(ServiceError::RejectedFormat(_))
        ));
        // Extension never matters: PDF bytes in a ".txt" name still identify as PDF.
        assert_eq!(
            identify_format(b"%PDF-1.4\n%fake-text").unwrap(),
            AssetFormat::Pdf
        );
    }

    #[test]
    fn bibtex_and_ris_render_core_fields() {
        let service = LibraryService::new(
            abc_storage::InMemoryLibrary::new(),
            abc_storage::InMemoryObjectStore::default(),
        );
        let bundle = service
            .create_work(CreateWorkRequest {
                title: "Systems & Signals".to_string(),
                subtitle: None,
                abstract_text: Some("An introduction.".to_string()),
                publication_year: Some(2020),
                language: Some("en".to_string()),
                work_type: WorkType::Book,
                authors: vec![NewAuthor {
                    display_name: "Ada Lovelace".to_string(),
                    given_name: None,
                    family_name: Some("Lovelace".to_string()),
                    orcid: None,
                }],
                identifiers: vec![NewIdentifier {
                    identifier_type: IdentifierType::Doi,
                    raw_value: "10.1000/ABC".to_string(),
                    source: None,
                }],
            })
            .unwrap();
        let bib = to_bibtex(&bundle, None);
        assert!(bib.starts_with("@book{lovelace2020"), "bib: {bib}");
        assert!(bib.contains("Systems \\& Signals"));
        assert!(bib.contains("doi = {10.1000/abc}"));
        let ris = to_ris(&bundle, None);
        assert!(ris.contains("TY  - BOOK"));
        assert!(ris.contains("AU  - Ada Lovelace"));
        assert!(ris.contains("DO  - 10.1000/abc"));
        assert!(ris.ends_with("ER  - \n"));
    }
}
