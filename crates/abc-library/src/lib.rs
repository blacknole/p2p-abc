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
    AuthorEntry, LibraryStore, ObjectStore, PortError, SearchFilters, SearchIndex, Signer,
    StoredObject, WorkBundle,
};
use abc_domain::{
    normalize_language, Annotation, AnnotationId, AnnotationType, AssetFormat, AssetId, Author,
    AuthorId, Cid, Collection, CollectionId, DigitalAsset, DomainError, Identifier,
    IdentifierOwner, IdentifierType, Manifestation, ManifestationId, ProcessingStatus,
    ReadingProgress, ReadingStatus, RightsStatus, StorageClass, StorageObject, Tag,
    VerificationStatus, Visibility, Work, WorkId, WorkMerge, WorkMergeId, WorkType,
};
pub mod sync;

pub use sync::{CollectionImportReport, SyncReport};

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

/// Validates a reader anchor payload stored in `Annotation.anchor_data`.
///
/// Two shapes (JSON, `"v": 1`):
/// - `{"kind":"pdf-rects","rects":[{"x":..,"y":..,"w":..,"h":..},..]}` —
///   rectangles as page-relative fractions in `[0,1]` (drawn highlights).
/// - `{"kind":"epub-cfi","cfiRange":"epub-cfi(...)"}` — an EPUB CFI range
///   for epub.js highlights. Anything else is rejected so stored anchors
///   are always renderable by the reader.
pub fn validate_anchor_data(anchor_data: &str) -> ServiceResult<()> {
    fn invalid(message: &str) -> ServiceError {
        ServiceError::Port(PortError::invalid(format!("anchor_data: {message}")))
    }
    if anchor_data.len() > 64 * 1024 {
        return Err(invalid("payload too large"));
    }
    let value: serde_json::Value =
        serde_json::from_str(anchor_data).map_err(|_| invalid("not valid JSON"))?;
    let object = value
        .as_object()
        .ok_or_else(|| invalid("must be a JSON object"))?;
    if object.get("v").and_then(|v| v.as_i64()) != Some(1) {
        return Err(invalid("unsupported version (expected v=1)"));
    }
    match object.get("kind").and_then(|k| k.as_str()) {
        Some("pdf-rects") => {
            let rects = object
                .get("rects")
                .and_then(|r| r.as_array())
                .ok_or_else(|| invalid("pdf-rects needs a rects array"))?;
            if rects.is_empty() || rects.len() > 1000 {
                return Err(invalid("pdf-rects rects count out of range (1..=1000)"));
            }
            for rect in rects {
                let field = |name: &str| -> ServiceResult<f64> {
                    rect.get(name)
                        .and_then(|v| v.as_f64())
                        .ok_or_else(|| invalid("rect field missing or not a number"))
                };
                let (x, y, w, h) = (field("x")?, field("y")?, field("w")?, field("h")?);
                let eps = 1e-6;
                if !(0.0..=1.0).contains(&x)
                    || !(0.0..=1.0).contains(&y)
                    || w <= 0.0
                    || h <= 0.0
                    || x + w > 1.0 + eps
                    || y + h > 1.0 + eps
                {
                    return Err(invalid("rect out of page-relative range [0,1]"));
                }
            }
            Ok(())
        }
        Some("epub-cfi") => {
            let cfi = object
                .get("cfiRange")
                .and_then(|c| c.as_str())
                .ok_or_else(|| invalid("epub-cfi needs cfiRange"))?;
            if cfi.is_empty() || cfi.len() > 4096 || !cfi.starts_with("epub-cfi(") {
                return Err(invalid("cfiRange malformed"));
            }
            Ok(())
        }
        _ => Err(invalid("unknown kind (expected pdf-rects or epub-cfi)")),
    }
}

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

/// Result of [`LibraryService::gc_orphans`].
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct GcReport {
    pub scanned: usize,
    pub removed: usize,
    pub bytes_freed: u64,
}

/// One object outcome of a verification sweep.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct SweepEntry {
    pub cid: Cid,
    pub status: VerificationStatus,
}

/// Result of [`LibraryService::verification_sweep`].
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct SweepReport {
    pub verified: usize,
    pub failed: usize,
    pub missing: usize,
    pub entries: Vec<SweepEntry>,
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

/// Metadata extracted by the isolated inspection worker.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
pub struct InspectedMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub page_count: Option<u64>,
}

/// Outcome of [`LibraryService::normalize_pdf_asset`]. When the
/// rebuilt bytes are identical to the stored ones, `asset_id` and
/// `normalized_cid` echo the source asset (idempotent no-op).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct NormalizationReport {
    pub asset_id: AssetId,
    pub source_asset_id: AssetId,
    pub original_cid: Cid,
    pub normalized_cid: Cid,
    pub original_hash: String,
    pub size_before: u64,
    pub size_after: u64,
    pub page_count: Option<u64>,
}

/// Locates the `pdf-inspector` worker binary: `$PDF_INSPECTOR_PATH`, then
/// next to the current executable under `target/{debug,release}`, then
/// under `target/` relative to any ancestor of the executable or CWD.
fn resolve_inspector() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    let exe_name = "pdf-inspector.exe";
    #[cfg(not(windows))]
    let exe_name = "pdf-inspector";
    if let Ok(path) = std::env::var("PDF_INSPECTOR_PATH") {
        let candidate = std::path::PathBuf::from(path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let mut roots: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(current) = std::env::current_exe() {
        roots.extend(current.ancestors().map(|p| p.to_path_buf()));
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.extend(cwd.ancestors().map(|p| p.to_path_buf()));
    }
    for root in roots {
        for candidate in [
            root.join(exe_name),
            root.join("target/debug").join(exe_name),
            root.join("target/release").join(exe_name),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Runs the isolated worker over untrusted bytes with a hard
/// wall-clock timeout, returning its stdout (capped at
/// `max_output_bytes`). Any failure (missing binary, non-zero exit,
/// timeout, oversized output) yields `None`. Inspection callers
/// treat that as best-effort enrichment (never rejects an import);
/// normalization callers treat it as a hard error.
///
/// Hardening (ADR-008 baseline, no `unsafe`): the child gets an
/// empty environment (except `SYSTEMROOT` on Windows, needed by the
/// loader), runs with the OS temp dir as CWD (away from the library
/// and app-data trees; the worker opens no paths), and its stdout is
/// drained concurrently by a reader thread — without that, worker
/// output larger than the pipe buffer (64 KiB) would deadlock
/// against the parent's wait and die by timeout. Stdout/stderr are
/// pipes/null, never inherited terminal or file handles.
fn run_worker(data: &[u8], args: &[&str], max_output_bytes: usize) -> Option<Vec<u8>> {
    let binary = resolve_inspector()?;
    let mut command = Command::new(binary);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env_clear()
        .current_dir(std::env::temp_dir());
    #[cfg(windows)]
    if let Ok(system_root) = std::env::var("SYSTEMROOT") {
        command.env("SYSTEMROOT", system_root);
    }
    let mut child = command.spawn().ok()?;
    let mut stdin = child.stdin.take()?;
    let owned = data.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&owned);
    });
    let mut stdout = child.stdout.take()?;
    let cap = max_output_bytes;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            match stdout.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                // Bound memory: keep draining the pipe (so the
                // worker never blocks on a full stdout) but stop
                // storing once the cap is exceeded — the caller
                // rejects oversized output after the join.
                Ok(n) => {
                    if bytes.len() <= cap {
                        bytes.extend_from_slice(&chunk[..n]);
                    }
                }
            }
        }
        bytes
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    let succeeded = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) => {
                if Instant::now() > deadline {
                    let _ = child.kill();
                    let _ = writer.join();
                    let _ = reader.join();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => return None,
        }
    };
    let _ = writer.join();
    let output = reader.join().ok()?;
    if !succeeded || output.len() > max_output_bytes {
        return None;
    }
    Some(output)
}

fn run_inspector(data: &[u8]) -> Option<InspectedMetadata> {
    // Metadata JSON is tiny; cap well above any legitimate payload.
    let out = run_worker(data, &[], 1024 * 1024)?;
    serde_json::from_slice(&out).ok()
}

/// Runs the worker's `--normalize` mode: rebuilt PDF bytes or `None`
/// (unparsable input, missing worker, timeout).
fn run_pdf_normalizer(data: &[u8]) -> Option<Vec<u8>> {
    let out = run_worker(data, &["--normalize"], MAX_IMPORT_BYTES)?;
    (out.starts_with(b"%PDF-")).then_some(out)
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
/// Cache key for signed manifests: every envelope input (asset,
/// work, manifestation, cid, signer), so hits are never stale.
type EnvelopeCacheKey = (AssetId, WorkId, ManifestationId, Cid, String);

type EnvelopeCache = Mutex<HashMap<EnvelopeCacheKey, abc_metadata::ManifestEnvelope>>;

pub struct LibraryService<S, O> {
    store: S,
    objects: O,
    /// Signed-manifest cache keyed by (asset, work, manifestation,
    /// cid, signer pubkey): every component is an envelope input,
    /// so hits are never stale across merges/relinks (key changes),
    /// and asset deletion only orphans entries (bounded by the
    /// clear-at-cap in create_signed_manifest). Without this, each
    /// catalog query re-signs every asset in the network loop.
    envelope_cache: EnvelopeCache,
}

impl<S: LibraryStore, O: ObjectStore> LibraryService<S, O> {
    pub fn new(store: S, objects: O) -> Self {
        Self {
            store,
            objects,
            envelope_cache: Mutex::new(HashMap::new()),
        }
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
    /// caller declares otherwise. `distribution_consent` is `true`:
    /// by explicit owner policy (ADR-012 addendum, 18/12/2026) consent
    /// is presumed for every asset — free circulation of scientific
    /// information is the point of the commons; the network layer no
    /// longer gates announcement/serving on consent or rights (the
    /// rights declaration remains as provenance metadata).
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
        // Best-effort isolated inspection fills only missing title/authors.
        // Fallback chain for the title: request → inspector → file stem.
        let mut work_request = request.work;
        let inspected = if work_request.title.trim().is_empty() || work_request.authors.is_empty() {
            run_inspector(&request.data)
        } else {
            None
        };
        if work_request.title.trim().is_empty() {
            work_request.title = inspected
                .as_ref()
                .and_then(|meta| meta.title.clone())
                .filter(|title| !title.trim().is_empty())
                .unwrap_or_else(|| {
                    std::path::Path::new(&request.original_filename)
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .filter(|stem| !stem.trim().is_empty())
                        .unwrap_or("Sin título")
                        .to_string()
                });
        }
        if work_request.authors.is_empty() {
            if let Some(author) = inspected
                .as_ref()
                .and_then(|meta| meta.author.clone())
                .filter(|author| !author.trim().is_empty())
            {
                work_request.authors = vec![NewAuthor {
                    display_name: author,
                    given_name: None,
                    family_name: None,
                    orcid: None,
                }];
            }
        }
        let bundle = self.create_work(work_request)?;
        let import_result = (|| -> ServiceResult<DigitalAsset> {
            let manifestation = self.add_manifestation(AddManifestationRequest {
                work_id: bundle.work.id,
                edition: request.edition.clone(),
                publisher: request.publisher.clone(),
                publication_date: request.publication_date,
                language: request.manifestation_language.clone(),
                rights_status: request.rights_status,
                identifiers: Vec::new(),
            })?;
            let asset = DigitalAsset {
                id: AssetId::new_v7(),
                manifestation_id: manifestation.id,
                cid: stored.cid.clone(),
                format,
                size_bytes: stored.size_bytes,
                original_filename: Some(request.original_filename.clone()),
                original_hash: Some(original_hash),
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
            self.store
                .create_asset(&asset, &object, &[StorageClass::Personal])?;
            Ok(asset)
        })();
        match import_result {
            Ok(asset) => Ok(ImportOutcome::Imported(asset)),
            Err(e) => {
                // Compensating rollback: a failure after create_work
                // previously left ghost works behind. Deleting the
                // work cascades manifestations/identifiers/library
                // item and clears its FTS row. The object file is
                // removed too when nothing references the CID.
                let _ = self.store.delete_work(&bundle.work.id);
                if matches!(self.store.find_asset_by_cid(&stored.cid), Ok(None)) {
                    let _ = self.objects.remove_object(&stored.file_path);
                }
                Err(e)
            }
        }
    }

    pub fn get_asset(&self, asset_id: AssetId) -> ServiceResult<DigitalAsset> {
        self.store
            .get_asset(&asset_id)?
            .ok_or_else(|| ServiceError::NotFound(format!("asset {asset_id}")))
    }

    /// Rebuilds/normalizes a stored PDF through the isolated worker
    /// (handbook §24): the worker parses and re-serializes the
    /// document (compressed streams, canonical xref/trailer); the
    /// result is validated independently (re-inspection must succeed
    /// with the same page count) before anything is stored. The
    /// normalized bytes become a **new** asset under the same
    /// manifestation (`ProcessingStatus::Processed`, fresh CID,
    /// `distribution_consent = true` per the presumed-consent policy);
    /// its `original_hash` preserves the earliest original file hash
    /// (the source asset's own `original_hash` if it already had one,
    /// otherwise the SHA-256 of the source bytes). The source asset
    /// is left untouched and remains recoverable. If the rebuilt
    /// bytes are identical to the stored ones, this is a no-op
    /// returning the source asset.
    pub fn normalize_pdf_asset(&self, asset_id: AssetId) -> ServiceResult<NormalizationReport> {
        let source = self.get_asset(asset_id)?;
        if source.format != AssetFormat::Pdf {
            return Err(ServiceError::Port(PortError::invalid(
                "only PDF assets can be normalized".to_string(),
            )));
        }
        let original_bytes = self.objects.read(&source.cid)?;
        let original_hash = source
            .original_hash
            .clone()
            .unwrap_or_else(|| sha256_hex(&original_bytes));
        let rebuilt = run_pdf_normalizer(&original_bytes).ok_or_else(|| {
            ServiceError::Port(PortError::invalid(
                "pdf normalization worker failed (unparsable document?)".to_string(),
            ))
        })?;
        if rebuilt.len() > MAX_IMPORT_BYTES {
            return Err(ServiceError::TooLarge {
                size: rebuilt.len(),
                limit: MAX_IMPORT_BYTES,
            });
        }
        // Independent validation: the rebuilt document must re-inspect
        // successfully with the same page count as the source.
        let rebuilt_meta = run_inspector(&rebuilt).ok_or_else(|| {
            ServiceError::Port(PortError::invalid(
                "normalized pdf failed re-inspection".to_string(),
            ))
        })?;
        if let (Some(before), Some(after)) =
            (run_inspector(&original_bytes), rebuilt_meta.page_count)
        {
            if before.page_count.is_some() && before.page_count != Some(after) {
                return Err(ServiceError::Port(PortError::invalid(format!(
                    "normalized pdf page count changed ({} -> {})",
                    before.page_count.unwrap_or_default(),
                    after
                ))));
            }
        }
        let page_count = rebuilt_meta.page_count;
        let base_report =
            |asset_id: AssetId, normalized_cid: Cid, size_after: u64| NormalizationReport {
                asset_id,
                source_asset_id: source.id,
                original_cid: source.cid.clone(),
                normalized_cid,
                original_hash: original_hash.clone(),
                size_before: source.size_bytes,
                size_after,
                page_count,
            };
        if rebuilt == original_bytes {
            return Ok(base_report(
                source.id,
                source.cid.clone(),
                source.size_bytes,
            ));
        }
        // Already normalized from this same original (possibly by an
        // earlier call): never create a second normalized asset.
        if let Ok(assets) = self
            .store
            .list_assets_for_manifestation(&source.manifestation_id)
        {
            if let Some(existing) = assets.iter().find(|asset| {
                asset.processing_status == ProcessingStatus::Processed
                    && asset.original_hash.as_deref() == Some(original_hash.as_str())
            }) {
                return Ok(base_report(
                    existing.id,
                    existing.cid.clone(),
                    existing.size_bytes,
                ));
            }
        }
        let stored = self.objects.put_verified(&rebuilt)?;
        if stored.cid == source.cid {
            return Ok(base_report(source.id, stored.cid, stored.size_bytes));
        }
        if let Some(existing) = self.store.find_asset_by_cid(&stored.cid)? {
            return Ok(base_report(existing.id, stored.cid, stored.size_bytes));
        }
        let now = now_secs();
        let asset = DigitalAsset {
            id: AssetId::new_v7(),
            manifestation_id: source.manifestation_id,
            cid: stored.cid.clone(),
            format: AssetFormat::Pdf,
            size_bytes: stored.size_bytes,
            original_filename: source.original_filename.clone(),
            original_hash: Some(original_hash.clone()),
            processing_status: ProcessingStatus::Processed,
            // Presumed consent (ADR-012 addendum): normalized assets are
            // distributable exactly like their source.
            distribution_consent: true,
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
        Ok(base_report(asset.id, stored.cid, stored.size_bytes))
    }

    pub fn read_asset_bytes(&self, asset_id: AssetId) -> ServiceResult<Vec<u8>> {
        let asset = self.get_asset(asset_id)?;
        Ok(self.objects.read(&asset.cid)?)
    }

    /// Recomputes the object hash and records the outcome in
    /// `storage_objects.verification_status` (integrity truth).
    /// Replaces a work's author list (order = input order).
    pub fn update_work_authors(
        &self,
        work_id: WorkId,
        authors: Vec<NewAuthor>,
    ) -> ServiceResult<WorkBundle> {
        self.get_work(work_id)?;
        let entries: Vec<AuthorEntry> = authors
            .iter()
            .enumerate()
            .map(|(index, author)| AuthorEntry {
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
            .collect();
        for entry in &entries {
            entry.author.validate()?;
        }
        self.store.replace_work_authors(&work_id, &entries)?;
        self.get_work(work_id)
    }

    /// Garbage-collects object files not referenced by any
    /// `storage_objects` row (e.g. imports whose DB registration failed).
    pub fn gc_orphans(&self) -> ServiceResult<GcReport> {
        let referenced: std::collections::HashSet<String> = self
            .store
            .list_storage_objects()?
            .into_iter()
            .map(|object| object.file_path)
            .collect();
        let present = self.objects.list_object_paths()?;
        let mut report = GcReport {
            scanned: present.len(),
            removed: 0,
            bytes_freed: 0,
        };
        for relative_path in present {
            if referenced.contains(&relative_path) {
                continue;
            }
            report.bytes_freed += self.objects.remove_object(&relative_path)?;
            report.removed += 1;
        }
        Ok(report)
    }

    /// Explicit distribution consent gate (ADR-012): never implied by
    /// import or possession; publishing also needs permitting rights.
    /// Bytes currently held as lending/preservation copies (objects
    /// whose classes include PRESERVATION). This is the usage the
    /// user's lent-space quota refers to — personal downloads never
    /// count against it.
    pub fn preservation_used_bytes(&self) -> ServiceResult<u64> {
        let mut total: u64 = 0;
        for object in self.store.list_storage_objects()? {
            if self
                .store
                .storage_classes(&object.cid)?
                .contains(&StorageClass::Preservation)
            {
                total += object.size_bytes;
            }
        }
        Ok(total)
    }

    /// Evicts one preservation-only copy: deletes its asset rows,
    /// storage object and file, returning the freed bytes. Returns
    /// `Ok(false)` without touching anything when the CID is not a
    /// preservation-only copy (user-downloaded PERSONAL or PINNED
    /// copies are never evicted) or does not exist.
    pub fn evict_preservation_copy(&self, cid: &Cid) -> ServiceResult<bool> {
        let classes = self.store.storage_classes(cid)?;
        if !classes.contains(&StorageClass::Preservation)
            || classes.contains(&StorageClass::Personal)
            || classes.contains(&StorageClass::Pinned)
        {
            return Ok(false);
        }
        let Some(object) = self.store.get_storage_object(cid)? else {
            return Ok(false);
        };
        let mut affected_works = Vec::new();
        while let Some(asset) = self.store.find_asset_by_cid(cid)? {
            if let Ok(Some(manifestation)) = self.store.get_manifestation(&asset.manifestation_id) {
                if !affected_works.contains(&manifestation.work_id) {
                    affected_works.push(manifestation.work_id);
                }
            }
            self.store.delete_asset(&asset.id)?;
        }
        self.store.delete_storage_object(cid)?;
        self.objects.remove_object(&object.file_path)?;
        // Do not leave empty "received" works behind: when the last
        // asset of a work is gone (and it is not referenced by any
        // collection), drop its manifestations and the work itself.
        // Best-effort: eviction already succeeded; cleanup failures
        // (e.g. FK guards) leave the work as before.
        for work_id in affected_works {
            let _ = self.cleanup_empty_work(work_id);
        }
        Ok(true)
    }

    /// Deletes a work with no remaining assets and no collection
    /// references. Used after preservation eviction so evicted
    /// "received" works do not linger as empty shells.
    fn cleanup_empty_work(&self, work_id: WorkId) -> ServiceResult<()> {
        if self.store.get_work(&work_id)?.is_none() {
            return Ok(());
        }
        let manifestations = self.store.list_manifestations(&work_id)?;
        for manifestation in &manifestations {
            if !self
                .store
                .list_assets_for_manifestation(&manifestation.id)?
                .is_empty()
            {
                return Ok(());
            }
        }
        for collection in self.store.list_collections()? {
            if self
                .store
                .collection_works(&collection.id)?
                .contains(&work_id)
            {
                return Ok(());
            }
        }
        for manifestation in &manifestations {
            self.store.delete_manifestation(&manifestation.id)?;
        }
        self.store.delete_work(&work_id)?;
        Ok(())
    }

    pub fn set_distribution_consent(&self, asset_id: AssetId, consent: bool) -> ServiceResult<()> {
        self.get_asset(asset_id)?;
        Ok(self.store.set_distribution_consent(&asset_id, consent)?)
    }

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
        anchor_data: Option<String>,
    ) -> ServiceResult<Annotation> {
        self.get_asset(asset_id)?;
        if let Some(anchor) = &anchor_data {
            validate_anchor_data(anchor)?;
        }
        let now = now_secs();
        let annotation = Annotation {
            id: AnnotationId::new_v7(),
            asset_id,
            page_number,
            anchor_data,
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

    // -- Manifests and verification sweeps (Milestone 3) --------------------

    /// Computes and persists content blocks for an asset if absent, builds
    /// its manifest and signs it with `signer` (ADR-007).
    pub fn create_signed_manifest(
        &self,
        signer: &dyn Signer,
        work_id: WorkId,
        asset_id: AssetId,
    ) -> ServiceResult<abc_metadata::ManifestEnvelope> {
        self.get_work(work_id)?;
        let asset = self.get_asset(asset_id)?;
        let manifestation = self
            .store
            .get_manifestation(&asset.manifestation_id)?
            .ok_or_else(|| {
                ServiceError::NotFound(format!("manifestation {}", asset.manifestation_id))
            })?;
        if manifestation.work_id != work_id {
            return Err(ServiceError::Port(PortError::invalid(format!(
                "asset {asset_id} does not belong to work {work_id}"
            ))));
        }
        let cache_key = (
            asset.id,
            work_id,
            manifestation.id,
            asset.cid.clone(),
            signer.public_key_hex(),
        );
        if let Ok(cache) = self.envelope_cache.lock() {
            if let Some(envelope) = cache.get(&cache_key) {
                return Ok(envelope.clone());
            }
        }
        let blocks = self.store.content_blocks(&asset.cid)?;
        let blocks = if blocks.is_empty() {
            let data = self.objects.read(&asset.cid)?;
            let computed = abc_metadata::chunk_blocks(&data, &asset.cid);
            self.store.save_content_blocks(&asset.cid, &computed)?;
            computed
        } else {
            blocks
        };
        let manifest = abc_metadata::build_manifest(abc_metadata::BuildManifestRequest {
            work_id,
            manifestation_id: asset.manifestation_id,
            asset_id: asset.id,
            cid: asset.cid.clone(),
            format: asset.format,
            size_bytes: asset.size_bytes,
            blocks,
            created_at: now_secs(),
        });
        let envelope = abc_metadata::sign_manifest(&manifest, signer)?;
        if let Ok(mut cache) = self.envelope_cache.lock() {
            if cache.len() > 10_000 {
                cache.clear();
            }
            cache.insert(cache_key, envelope.clone());
        }
        Ok(envelope)
    }

    /// Re-verifies every stored object: full CID check plus per-block
    /// digests when blocks are recorded. Statuses land in
    /// `storage_objects.verification_status` (integrity truth, C3);
    /// missing files become `missing`, mismatches `failed`.
    pub fn verification_sweep(&self) -> ServiceResult<SweepReport> {
        let mut report = SweepReport::default();
        for object in self.store.list_storage_objects()? {
            let status = if !self.objects.contains(&object.cid)? {
                VerificationStatus::Missing
            } else {
                let blocks = self.store.content_blocks(&object.cid)?;
                let bytes_ok = self.objects.verify(&object.cid)?;
                let blocks_ok = if blocks.is_empty() {
                    true
                } else {
                    match self.objects.read(&object.cid) {
                        Ok(data) => abc_metadata::verify_blocks(&data, &blocks),
                        Err(_) => false,
                    }
                };
                if bytes_ok && blocks_ok {
                    VerificationStatus::Verified
                } else {
                    VerificationStatus::Failed
                }
            };
            match status {
                VerificationStatus::Verified => report.verified += 1,
                VerificationStatus::Failed => report.failed += 1,
                VerificationStatus::Missing => report.missing += 1,
                VerificationStatus::Pending => {}
            }
            self.store
                .set_verification(&object.cid, status, now_secs())?;
            report.entries.push(SweepEntry {
                cid: object.cid,
                status,
            });
        }
        Ok(report)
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

    /// Annotations of every asset of a work, as JSON (TASK 008 remainder).
    pub fn export_annotations_json(&self, work_id: WorkId) -> ServiceResult<String> {
        self.get_work(work_id)?;
        let mut entries = Vec::new();
        for manifestation in self.store.list_manifestations(&work_id)? {
            for asset in self
                .store
                .list_assets_for_manifestation(&manifestation.id)?
            {
                for annotation in self.store.list_annotations(&asset.id)? {
                    entries.push(serde_json::json!({
                        "asset_id": asset.id.to_string(),
                        "annotation": annotation,
                    }));
                }
            }
        }
        let payload = serde_json::json!({
            "work_id": work_id.to_string(),
            "annotations": entries,
        });
        serde_json::to_string_pretty(&payload)
            .map_err(|e| ServiceError::Port(PortError::storage(e.to_string())))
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
