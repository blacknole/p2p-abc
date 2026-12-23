//! SQLite repositories (TASK 003) and FTS5 search index (TASK 005).
//!
//! Migrations are the numbered SQL files under `database/migrations/`,
//! embedded at compile time and applied in order by [`SqliteLibrary::open`].
//! `PRAGMA foreign_keys = ON` is set on the connection (handbook §11).

use abc_application::{
    AuthorEntry, LibraryStore, PortError, PortResult, SearchFilters, SearchIndex, WorkBundle,
};
use abc_domain::{
    Annotation, AnnotationId, AnnotationType, AssetFormat, AssetId, Author, Cid, Collection,
    CollectionId, ContentBlock, DigitalAsset, Identifier, IdentifierOwner, IdentifierType,
    LibraryItem, Manifestation, ManifestationId, ProcessingStatus, ReadingProgress, ReadingStatus,
    RightsStatus, StorageClass, StorageObject, Tag, TagId, VerificationStatus, VerifiedStatus,
    Visibility, Work, WorkId, WorkMerge, WorkMergeId, WorkType,
};
use rusqlite::{params, Connection, Row};
use std::path::Path;
use std::str::FromStr;
use std::sync::Mutex;
use std::time::Duration;

const MIGRATIONS: &[(i64, &str, &str)] = &[
    (
        1,
        "initial",
        include_str!("../../../database/migrations/0001_initial.sql"),
    ),
    (
        2,
        "work_merge_audit",
        include_str!("../../../database/migrations/0002_work_merge_audit.sql"),
    ),
    (
        3,
        "search_fts",
        include_str!("../../../database/migrations/0003_search_fts.sql"),
    ),
    (
        4,
        "content_blocks",
        include_str!("../../../database/migrations/0004_content_blocks.sql"),
    ),
    (
        5,
        "indexes",
        include_str!("../../../database/migrations/0005_indexes.sql"),
    ),
];

fn db_err(error: rusqlite::Error) -> PortError {
    use rusqlite::ffi::ErrorCode;
    match &error {
        rusqlite::Error::SqliteFailure(ffi, _) if ffi.code == ErrorCode::ConstraintViolation => {
            PortError::conflict(error.to_string())
        }
        rusqlite::Error::QueryReturnedNoRows => PortError::not_found(error.to_string()),
        _ => PortError::storage(error.to_string()),
    }
}

fn lock(mutex: &Mutex<Connection>) -> PortResult<std::sync::MutexGuard<'_, Connection>> {
    mutex
        .lock()
        .map_err(|_| PortError::storage("sqlite connection lock poisoned"))
}

/// Column extraction that maps SQLite errors into port errors.
fn col<T>(row: &Row<'_>, idx: usize) -> PortResult<T>
where
    T: rusqlite::types::FromSql,
{
    row.get::<_, T>(idx).map_err(db_err)
}

/// Runs a query and maps every row with `f`, propagating port errors
/// (corrupt enums/ids) distinctly from SQLite errors.
fn query_all<T, P, F>(conn: &Connection, sql: &str, params: P, f: F) -> PortResult<Vec<T>>
where
    P: rusqlite::Params,
    F: Fn(&Row<'_>) -> PortResult<T>,
{
    let mut stmt = conn.prepare(sql).map_err(db_err)?;
    let mut rows = stmt.query(params).map_err(db_err)?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().map_err(db_err)? {
        out.push(f(row)?);
    }
    Ok(out)
}

// --- enum <-> text mapping (must match the CHECK constraints of section 12) ---

fn work_type_text(t: WorkType) -> &'static str {
    match t {
        WorkType::Book => "book",
        WorkType::Article => "article",
        WorkType::Journal => "journal",
        WorkType::Thesis => "thesis",
        WorkType::Report => "report",
        WorkType::Chapter => "chapter",
        WorkType::Other => "other",
    }
}

fn parse_work_type(s: &str) -> PortResult<WorkType> {
    Ok(match s {
        "book" => WorkType::Book,
        "article" => WorkType::Article,
        "journal" => WorkType::Journal,
        "thesis" => WorkType::Thesis,
        "report" => WorkType::Report,
        "chapter" => WorkType::Chapter,
        "other" => WorkType::Other,
        other => return Err(PortError::storage(format!("unknown work_type: {other}"))),
    })
}

fn rights_text(r: RightsStatus) -> &'static str {
    match r {
        RightsStatus::Private => "private",
        RightsStatus::PublicDomain => "public_domain",
        RightsStatus::OpenLicense => "open_license",
        RightsStatus::AuthorizedDistribution => "authorized_distribution",
        RightsStatus::Unknown => "unknown",
        RightsStatus::Restricted => "restricted",
    }
}

fn parse_rights(s: &str) -> PortResult<RightsStatus> {
    Ok(match s {
        "private" => RightsStatus::Private,
        "public_domain" => RightsStatus::PublicDomain,
        "open_license" => RightsStatus::OpenLicense,
        "authorized_distribution" => RightsStatus::AuthorizedDistribution,
        "unknown" => RightsStatus::Unknown,
        "restricted" => RightsStatus::Restricted,
        other => {
            return Err(PortError::storage(format!(
                "unknown rights_status: {other}"
            )))
        }
    })
}

fn identifier_type_text(t: IdentifierType) -> &'static str {
    match t {
        IdentifierType::Doi => "doi",
        IdentifierType::Isbn10 => "isbn10",
        IdentifierType::Isbn13 => "isbn13",
        IdentifierType::Issn => "issn",
        IdentifierType::Arxiv => "arxiv",
        IdentifierType::Pmid => "pmid",
        IdentifierType::Orcid => "orcid",
        IdentifierType::Oclc => "oclc",
        IdentifierType::Url => "url",
        IdentifierType::Other => "other",
    }
}

fn parse_identifier_type(s: &str) -> PortResult<IdentifierType> {
    Ok(match s {
        "doi" => IdentifierType::Doi,
        "isbn10" => IdentifierType::Isbn10,
        "isbn13" => IdentifierType::Isbn13,
        "issn" => IdentifierType::Issn,
        "arxiv" => IdentifierType::Arxiv,
        "pmid" => IdentifierType::Pmid,
        "orcid" => IdentifierType::Orcid,
        "oclc" => IdentifierType::Oclc,
        "url" => IdentifierType::Url,
        "other" => IdentifierType::Other,
        other => {
            return Err(PortError::storage(format!(
                "unknown identifier_type: {other}"
            )))
        }
    })
}

fn parse_verified(s: &str) -> PortResult<VerifiedStatus> {
    Ok(match s {
        "unverified" => VerifiedStatus::Unverified,
        "format_valid" => VerifiedStatus::FormatValid,
        "source_confirmed" => VerifiedStatus::SourceConfirmed,
        "conflicting" => VerifiedStatus::Conflicting,
        other => {
            return Err(PortError::storage(format!(
                "unknown verified_status: {other}"
            )))
        }
    })
}

fn parse_verification(s: &str) -> PortResult<VerificationStatus> {
    Ok(match s {
        "pending" => VerificationStatus::Pending,
        "verified" => VerificationStatus::Verified,
        "failed" => VerificationStatus::Failed,
        "missing" => VerificationStatus::Missing,
        other => {
            return Err(PortError::storage(format!(
                "unknown verification_status: {other}"
            )));
        }
    })
}

fn parse_processing(s: &str) -> PortResult<ProcessingStatus> {
    Ok(match s {
        "imported" => ProcessingStatus::Imported,
        "inspected" => ProcessingStatus::Inspected,
        "processed" => ProcessingStatus::Processed,
        "rejected" => ProcessingStatus::Rejected,
        other => {
            return Err(PortError::storage(format!(
                "unknown processing_status: {other}"
            )))
        }
    })
}

fn parse_asset_format(s: &str) -> PortResult<AssetFormat> {
    Ok(match s {
        "pdf" => AssetFormat::Pdf,
        "epub" => AssetFormat::Epub,
        other => return Err(PortError::storage(format!("unknown format: {other}"))),
    })
}

fn parse_reading_status(s: &str) -> PortResult<ReadingStatus> {
    Ok(match s {
        "pending" => ReadingStatus::Pending,
        "reading" => ReadingStatus::Reading,
        "read" => ReadingStatus::Read,
        "abandoned" => ReadingStatus::Abandoned,
        other => {
            return Err(PortError::storage(format!(
                "unknown reading_status: {other}"
            )))
        }
    })
}

fn parse_visibility(s: &str) -> PortResult<Visibility> {
    Ok(match s {
        "private" => Visibility::Private,
        "shared" => Visibility::Shared,
        "public" => Visibility::Public,
        other => return Err(PortError::storage(format!("unknown visibility: {other}"))),
    })
}

fn parse_annotation_type(s: &str) -> PortResult<AnnotationType> {
    Ok(match s {
        "highlight" => AnnotationType::Highlight,
        "note" => AnnotationType::Note,
        "bookmark" => AnnotationType::Bookmark,
        other => {
            return Err(PortError::storage(format!(
                "unknown annotation_type: {other}"
            )));
        }
    })
}

fn storage_class_text(c: StorageClass) -> &'static str {
    match c {
        StorageClass::Personal => "PERSONAL",
        StorageClass::Pinned => "PINNED",
        StorageClass::Preservation => "PRESERVATION",
        StorageClass::Cache => "CACHE",
        StorageClass::Temporary => "TEMPORARY",
    }
}

fn parse_storage_class(s: &str) -> PortResult<StorageClass> {
    Ok(match s {
        "PERSONAL" => StorageClass::Personal,
        "PINNED" => StorageClass::Pinned,
        "PRESERVATION" => StorageClass::Preservation,
        "CACHE" => StorageClass::Cache,
        "TEMPORARY" => StorageClass::Temporary,
        other => {
            return Err(PortError::storage(format!(
                "unknown storage_class: {other}"
            )))
        }
    })
}

fn parse_id<T>(text: String) -> PortResult<T>
where
    T: FromStr,
    T::Err: std::fmt::Display,
{
    text.parse::<T>()
        .map_err(|e| PortError::storage(format!("corrupt stored id '{text}': {e}")))
}

fn row_identifier(row: &Row<'_>) -> PortResult<Identifier> {
    let work_id: Option<String> = col(row, 1)?;
    let manifestation_id: Option<String> = col(row, 2)?;
    let owner = match (work_id, manifestation_id) {
        (Some(w), None) => IdentifierOwner::Work(parse_id(w)?),
        (None, Some(m)) => IdentifierOwner::Manifestation(parse_id(m)?),
        _ => {
            return Err(PortError::storage(
                "identifier row violates exactly-one-owner".to_string(),
            ))
        }
    };
    Ok(Identifier {
        id: parse_id(col(row, 0)?)?,
        owner,
        identifier_type: parse_identifier_type(&col::<String>(row, 3)?)?,
        value: col(row, 4)?,
        source: col(row, 5)?,
        verified_status: parse_verified(&col::<String>(row, 6)?)?,
    })
}

fn row_author_entry(row: &Row<'_>) -> PortResult<AuthorEntry> {
    Ok(AuthorEntry {
        author: Author {
            id: parse_id(col(row, 0)?)?,
            display_name: col(row, 1)?,
            given_name: col(row, 2)?,
            family_name: col(row, 3)?,
            orcid: col(row, 4)?,
        },
        order: col(row, 5)?,
        role: col(row, 6)?,
    })
}

fn row_manifestation(row: &Row<'_>) -> PortResult<Manifestation> {
    Ok(Manifestation {
        id: parse_id(col(row, 0)?)?,
        work_id: parse_id(col(row, 1)?)?,
        edition: col(row, 2)?,
        version_label: col(row, 3)?,
        publisher: col(row, 4)?,
        publication_date: col(row, 5)?,
        language: col(row, 6)?,
        license: col(row, 7)?,
        rights_status: parse_rights(&col::<String>(row, 8)?)?,
        created_at: col(row, 9)?,
    })
}

fn row_annotation(row: &Row<'_>) -> PortResult<Annotation> {
    Ok(Annotation {
        id: parse_id(col(row, 0)?)?,
        asset_id: parse_id(col(row, 1)?)?,
        page_number: col(row, 2)?,
        anchor_data: col(row, 3)?,
        annotation_type: parse_annotation_type(&col::<String>(row, 4)?)?,
        content: col(row, 5)?,
        color: col(row, 6)?,
        created_at: col(row, 7)?,
        updated_at: col(row, 8)?,
    })
}

fn row_collection(row: &Row<'_>) -> PortResult<Collection> {
    Ok(Collection {
        id: parse_id(col(row, 0)?)?,
        name: col(row, 1)?,
        description: col(row, 2)?,
        visibility: parse_visibility(&col::<String>(row, 3)?)?,
        created_at: col(row, 4)?,
    })
}

fn row_tag(row: &Row<'_>) -> PortResult<Tag> {
    Ok(Tag {
        id: parse_id(col(row, 0)?)?,
        name: col(row, 1)?,
    })
}

fn row_work_id(row: &Row<'_>) -> PortResult<WorkId> {
    parse_id(col(row, 0)?)
}

fn row_storage_class(row: &Row<'_>) -> PortResult<StorageClass> {
    parse_storage_class(&col::<String>(row, 0)?)
}

fn row_work(row: &Row<'_>) -> PortResult<Work> {
    Ok(Work {
        id: parse_id(col(row, 0)?)?,
        title: col(row, 1)?,
        subtitle: col(row, 2)?,
        abstract_text: col(row, 3)?,
        publication_year: col(row, 4)?,
        language: col(row, 5)?,
        work_type: parse_work_type(&col::<String>(row, 6)?)?,
        created_at: col(row, 7)?,
        updated_at: col(row, 8)?,
    })
}

fn row_storage_object(row: &Row<'_>) -> PortResult<StorageObject> {
    Ok(StorageObject {
        cid: Cid::new(col::<String>(row, 0)?).map_err(PortError::from)?,
        file_path: col(row, 1)?,
        size_bytes: col::<i64>(row, 2)? as u64,
        verification_status: parse_verification(&col::<String>(row, 3)?)?,
        last_verified_at: col(row, 4)?,
        created_at: col(row, 5)?,
    })
}

fn row_content_block(row: &Row<'_>) -> PortResult<ContentBlock> {
    Ok(ContentBlock {
        asset_cid: Cid::new(col::<String>(row, 0)?).map_err(PortError::from)?,
        index: col::<i64>(row, 1)? as u32,
        block_hash: col(row, 2)?,
        offset: col::<i64>(row, 3)? as u64,
        length: col::<i64>(row, 4)? as u64,
    })
}

fn row_library_item(row: &Row<'_>) -> PortResult<LibraryItem> {
    Ok(LibraryItem {
        id: parse_id(col(row, 0)?)?,
        work_id: parse_id(col(row, 1)?)?,
        reading_status: parse_reading_status(&col::<String>(row, 2)?)?,
        is_favorite: col::<i64>(row, 3)? != 0,
        is_pinned: col::<i64>(row, 4)? != 0,
        date_added: col(row, 5)?,
        last_opened_at: col(row, 6)?,
    })
}

fn row_progress(row: &Row<'_>) -> PortResult<ReadingProgress> {
    Ok(ReadingProgress {
        asset_id: parse_id(col(row, 0)?)?,
        position_data: col(row, 1)?,
        percent: col(row, 2)?,
        updated_at: col(row, 3)?,
    })
}

fn row_work_merge(row: &Row<'_>) -> PortResult<WorkMerge> {
    Ok(WorkMerge {
        id: parse_id(col(row, 0)?)?,
        source_work_id: parse_id(col(row, 1)?)?,
        target_work_id: parse_id(col(row, 2)?)?,
        reason: col(row, 3)?,
        merged_at: col(row, 4)?,
        reverted_at: col(row, 5)?,
    })
}

const IDENTIFIER_COLS: &str =
    "id, work_id, manifestation_id, identifier_type, identifier_value, source, verified_status";

fn row_asset(row: &Row<'_>) -> PortResult<DigitalAsset> {
    Ok(DigitalAsset {
        id: parse_id(col(row, 0)?)?,
        manifestation_id: parse_id(col(row, 1)?)?,
        cid: Cid::new(col::<String>(row, 2)?).map_err(PortError::from)?,
        format: parse_asset_format(&col::<String>(row, 3)?)?,
        size_bytes: col::<i64>(row, 4)? as u64,
        original_filename: col(row, 5)?,
        original_hash: col(row, 6)?,
        processing_status: parse_processing(&col::<String>(row, 7)?)?,
        distribution_consent: col::<i64>(row, 8)? != 0,
        created_at: col(row, 9)?,
    })
}

const ASSET_COLS: &str = "id, manifestation_id, cid, format, size_bytes, original_filename, original_hash, processing_status, distribution_consent, created_at";

/// SQLite-backed library store + search index.
pub struct SqliteLibrary {
    conn: Mutex<Connection>,
}

impl SqliteLibrary {
    /// Opens (creating if needed) the database at `path`, enables foreign
    /// keys, switches to WAL and applies all pending migrations.
    pub fn open(path: impl AsRef<Path>) -> PortResult<Self> {
        let conn = Connection::open(path).map_err(db_err)?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> PortResult<Self> {
        let conn = Connection::open_in_memory().map_err(db_err)?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> PortResult<Self> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000;",
        )
        .map_err(db_err)?;
        let library = Self {
            conn: Mutex::new(conn),
        };
        library.migrate()?;
        Ok(library)
    }

    fn migrate(&self) -> PortResult<()> {
        let mut conn = lock(&self.conn)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                applied_at INTEGER NOT NULL
            );",
        )
        .map_err(db_err)?;
        for (version, name, sql) in MIGRATIONS {
            let applied: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM schema_migrations WHERE version = ?1",
                    [version],
                    |row| row.get(0),
                )
                .map_err(db_err)?;
            if applied == 0 {
                let tx = conn.transaction().map_err(db_err)?;
                tx.execute_batch(sql).map_err(db_err)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, applied_at)
                     VALUES (?1, ?2, CAST(strftime('%s', 'now') AS INTEGER))",
                    params![version, name],
                )
                .map_err(db_err)?;
                tx.commit().map_err(db_err)?;
            }
        }
        Ok(())
    }

    /// Creates a uniquely named empty temp file (mode 0600 on Unix)
    /// in `dir`, retrying on collisions. The caller owns cleanup.
    fn unique_temp_file(
        dir: &Path,
        prefix: &str,
    ) -> PortResult<(std::path::PathBuf, std::fs::File)> {
        for attempt in 0..16u32 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let candidate = dir.join(format!(
                "{prefix}-{}-{nanos}-{attempt}.tmp",
                std::process::id()
            ));
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(&candidate) {
                Ok(file) => return Ok((candidate, file)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    return Err(PortError::storage(format!(
                        "create temp file {}: {e}",
                        candidate.display()
                    )))
                }
            }
        }
        Err(PortError::storage(
            "create temp file: too many name collisions".to_string(),
        ))
    }

    /// Online backup of the whole database to `dest` (TASK 008).
    /// The destination becomes an independent, restorable SQLite file.
    pub fn backup_to(&self, dest: impl AsRef<Path>) -> PortResult<()> {
        let mut destination = Connection::open(dest.as_ref()).map_err(db_err)?;
        let source = lock(&self.conn)?;
        let backup = rusqlite::backup::Backup::new(&source, &mut destination).map_err(db_err)?;
        backup
            .run_to_completion(250, Duration::from_millis(100), None)
            .map_err(db_err)?;
        Ok(())
    }

    /// Passphrase-encrypted backup (age format, TASK 008 remainder).
    /// Produces an age-encrypted file containing a plain SQLite backup;
    /// restore with [`Self::restore_encrypted_from`].
    pub fn backup_encrypted_to(&self, dest: impl AsRef<Path>, passphrase: &str) -> PortResult<()> {
        let dest = dest.as_ref();
        // Plaintext intermediate lives only in a private (0600)
        // uniquely named temp file — never at a predictable
        // world-readable /tmp path — and is removed on every path
        // we control (a hard kill mid-run can still strand it in
        // temp_dir, but never with loose permissions or a guessable
        // name).
        let (tmp, plain_handle) =
            Self::unique_temp_file(&std::env::temp_dir(), "p2p-abc-plain-backup")?;
        drop(plain_handle);
        let result = (|| -> PortResult<()> {
            self.backup_to(&tmp)?;
            let mut plain = std::fs::File::open(&tmp)
                .map_err(|e| PortError::storage(format!("open plain backup: {e}")))?;
            // Encrypt into a sibling temp first and rename over the
            // destination only on success, so a failed run never
            // destroys a previous good backup.
            let dest_dir = dest
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let (enc_tmp, enc_file) = Self::unique_temp_file(dest_dir, "p2p-abc-enc-backup")?;
            let write_result = (|| -> PortResult<()> {
                let encryptor = age::Encryptor::with_user_passphrase(
                    age::secrecy::SecretString::from(passphrase.to_string()),
                );
                let mut writer = encryptor
                    .wrap_output(enc_file)
                    .map_err(|e| PortError::storage(format!("age encryptor: {e}")))?;
                std::io::copy(&mut plain, &mut writer)
                    .map_err(|e| PortError::storage(format!("age encrypt write: {e}")))?;
                writer
                    .finish()
                    .map_err(|e| PortError::storage(format!("age encrypt finish: {e}")))?;
                Ok(())
            })();
            match write_result {
                Ok(()) => std::fs::rename(&enc_tmp, dest)
                    .map_err(|e| PortError::storage(format!("install encrypted backup: {e}"))),
                Err(e) => {
                    let _ = std::fs::remove_file(&enc_tmp);
                    Err(e)
                }
            }
        })();
        let _ = std::fs::remove_file(&tmp);
        result
    }

    /// Decrypts an age backup written by [`Self::backup_encrypted_to`]
    /// into `dest_db` and opens it as a library.
    pub fn restore_encrypted_from(
        source: impl AsRef<Path>,
        passphrase: &str,
        dest_db: impl AsRef<Path>,
    ) -> PortResult<Self> {
        use std::io::Write as _;
        let dest_db = dest_db.as_ref();
        let dest_dir = dest_db
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        // Decrypt into a private temp file in the destination
        // directory first. The destination is replaced (by rename)
        // only after decryption AND a validation open of the copy
        // succeed, so a corrupt backup or wrong passphrase never
        // truncates an existing good database.
        let (tmp, mut out) = Self::unique_temp_file(dest_dir, "p2p-abc-restore")?;
        let cleanup_sidecars = |base: &Path| {
            for suffix in ["-wal", "-shm"] {
                let _ = std::fs::remove_file(std::path::PathBuf::from(format!(
                    "{}{suffix}",
                    base.display()
                )));
            }
        };
        let decrypt_result = (|| -> PortResult<()> {
            let encrypted = std::fs::File::open(source.as_ref())
                .map_err(|e| PortError::storage(format!("open encrypted backup: {e}")))?;
            let decryptor = age::Decryptor::new(std::io::BufReader::new(encrypted))
                .map_err(|e| PortError::storage(format!("age decryptor: {e}")))?;
            let mut identity = age::scrypt::Identity::new(age::secrecy::SecretString::from(
                passphrase.to_string(),
            ));
            identity.set_max_work_factor(22); // see identity.rs rationale
            let identities: [&dyn age::Identity; 1] = [&identity];
            let mut plain = decryptor
                .decrypt(identities.into_iter())
                .map_err(|e| PortError::storage(format!("age decrypt: {e}")))?;
            std::io::copy(&mut plain, &mut out)
                .map_err(|e| PortError::storage(format!("age decrypt write: {e}")))?;
            out.flush()
                .map_err(|e| PortError::storage(format!("flush restored db: {e}")))?;
            Ok(())
        })();
        drop(out);
        if let Err(e) = decrypt_result {
            let _ = std::fs::remove_file(&tmp);
            cleanup_sidecars(&tmp);
            return Err(e);
        }
        // Validate the decrypted copy before touching the destination.
        let validated = match Self::open(&tmp) {
            Ok(store) => store,
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                cleanup_sidecars(&tmp);
                return Err(e);
            }
        };
        if let Ok(conn) = validated.conn.lock() {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }
        drop(validated);
        if let Err(e) = std::fs::rename(&tmp, dest_db) {
            let _ = std::fs::remove_file(&tmp);
            cleanup_sidecars(&tmp);
            return Err(PortError::storage(format!("install restored db: {e}")));
        }
        // Stale sidecars of the previous destination must not be
        // applied to the new database; temp sidecars are orphans.
        cleanup_sidecars(dest_db);
        cleanup_sidecars(&tmp);
        Self::open(dest_db)
    }

    fn rebuild_index_inner(conn: &Connection) -> PortResult<()> {
        conn.execute_batch(
            "DELETE FROM works_fts;
             INSERT INTO works_fts (work_id, title, subtitle, abstract, authors_text)
             SELECT w.id, w.title, w.subtitle, w.abstract,
                    COALESCE((SELECT GROUP_CONCAT(a.display_name, ' ')
                              FROM work_authors wa
                              JOIN authors a ON a.id = wa.author_id
                              WHERE wa.work_id = w.id), '')
             FROM works w;",
        )
        .map_err(db_err)
    }

    /// Incremental FTS maintenance for one work: previously every
    /// create/update rebuilt the WHOLE index (DELETE + INSERT
    /// SELECT over the library), making bulk imports O(N^2). The
    /// full rebuild remains for explicit index rebuilds.
    fn rebuild_index_for_work(conn: &Connection, work_id: &WorkId) -> PortResult<()> {
        conn.execute(
            "DELETE FROM works_fts WHERE work_id = ?1",
            params![work_id.to_string()],
        )
        .map_err(db_err)?;
        conn.execute(
            "INSERT INTO works_fts (work_id, title, subtitle, abstract, authors_text)
             SELECT w.id, w.title, w.subtitle, w.abstract,
                    COALESCE((SELECT GROUP_CONCAT(a.display_name, ' ')
                              FROM work_authors wa
                              JOIN authors a ON a.id = wa.author_id
                              WHERE wa.work_id = w.id), '')
             FROM works w WHERE w.id = ?1",
            params![work_id.to_string()],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn get_work_inner(conn: &Connection, id: &WorkId) -> PortResult<Option<WorkBundle>> {
        let work = query_all(
            conn,
            "SELECT id, title, subtitle, abstract, publication_year, language,
                    work_type, created_at, updated_at
             FROM works WHERE id = ?1",
            [id.to_string()],
            row_work,
        )?
        .into_iter()
        .next();
        let Some(work) = work else {
            return Ok(None);
        };
        let authors = query_all(
            conn,
            "SELECT a.id, a.display_name, a.given_name, a.family_name, a.orcid,
                    wa.author_order, wa.role
             FROM work_authors wa JOIN authors a ON a.id = wa.author_id
             WHERE wa.work_id = ?1 ORDER BY wa.author_order",
            [id.to_string()],
            row_author_entry,
        )?;
        let identifiers = Self::identifiers_for_work_inner(conn, id)?;
        Ok(Some(WorkBundle {
            work,
            authors,
            identifiers,
        }))
    }

    fn identifiers_for_work_inner(
        conn: &Connection,
        work_id: &WorkId,
    ) -> PortResult<Vec<Identifier>> {
        query_all(
            conn,
            &format!("SELECT {IDENTIFIER_COLS} FROM identifiers WHERE work_id = ?1 ORDER BY id"),
            [work_id.to_string()],
            row_identifier,
        )
    }

    fn identifiers_for_manifestation_inner(
        conn: &Connection,
        manifestation_id: &ManifestationId,
    ) -> PortResult<Vec<Identifier>> {
        query_all(
            conn,
            &format!(
                "SELECT {IDENTIFIER_COLS} FROM identifiers WHERE manifestation_id = ?1 ORDER BY id"
            ),
            [manifestation_id.to_string()],
            row_identifier,
        )
    }

    fn insert_identifier(
        tx: &rusqlite::Transaction<'_>,
        identifier: &Identifier,
    ) -> PortResult<()> {
        tx.execute(
            "INSERT INTO identifiers (id, work_id, manifestation_id, identifier_type,
                                      identifier_value, source, verified_status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                identifier.id.to_string(),
                identifier.owner.work_id().map(|w| w.to_string()),
                identifier.owner.manifestation_id().map(|m| m.to_string()),
                identifier_type_text(identifier.identifier_type),
                identifier.value,
                identifier.source,
                match identifier.verified_status {
                    VerifiedStatus::Unverified => "unverified",
                    VerifiedStatus::FormatValid => "format_valid",
                    VerifiedStatus::SourceConfirmed => "source_confirmed",
                    VerifiedStatus::Conflicting => "conflicting",
                }
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn work_exists(conn: &Connection, id: &WorkId) -> PortResult<bool> {
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM works WHERE id = ?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        Ok(n > 0)
    }
}

impl LibraryStore for SqliteLibrary {
    fn create_work(
        &self,
        work: &Work,
        authors: &[AuthorEntry],
        identifiers: &[Identifier],
    ) -> PortResult<()> {
        work.validate()?;
        for entry in authors {
            entry.author.validate()?;
        }
        let mut conn = lock(&self.conn)?;
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute(
            "INSERT INTO works (id, title, subtitle, abstract, publication_year, language,
                                work_type, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                work.id.to_string(),
                work.title,
                work.subtitle,
                work.abstract_text,
                work.publication_year,
                work.language,
                work_type_text(work.work_type),
                work.created_at,
                work.updated_at
            ],
        )
        .map_err(db_err)?;
        for entry in authors {
            tx.execute(
                "INSERT INTO authors (id, display_name, given_name, family_name, orcid)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO NOTHING",
                params![
                    entry.author.id.to_string(),
                    entry.author.display_name,
                    entry.author.given_name,
                    entry.author.family_name,
                    entry.author.orcid
                ],
            )
            .map_err(db_err)?;
            tx.execute(
                "INSERT INTO work_authors (work_id, author_id, author_order, role)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    work.id.to_string(),
                    entry.author.id.to_string(),
                    entry.order,
                    entry.role
                ],
            )
            .map_err(db_err)?;
        }
        for identifier in identifiers {
            Self::insert_identifier(&tx, identifier)?;
        }
        let item = LibraryItem::new(work.id, work.created_at);
        tx.execute(
            "INSERT INTO library_items (id, work_id, reading_status, is_favorite, is_pinned, date_added, last_opened_at)
             VALUES (?1, ?2, 'pending', 0, 0, ?3, NULL)",
            params![item.id.to_string(), work.id.to_string(), item.date_added],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Self::rebuild_index_for_work(&conn, &work.id)
    }

    fn get_work(&self, id: &WorkId) -> PortResult<Option<WorkBundle>> {
        let conn = lock(&self.conn)?;
        Self::get_work_inner(&conn, id)
    }

    fn list_works(&self) -> PortResult<Vec<WorkBundle>> {
        let conn = lock(&self.conn)?;
        let ids = query_all(
            &conn,
            "SELECT id FROM works ORDER BY created_at, id",
            [],
            row_work_id,
        )?;
        let mut bundles = Vec::new();
        for id in ids {
            if let Some(bundle) = Self::get_work_inner(&conn, &id)? {
                bundles.push(bundle);
            }
        }
        Ok(bundles)
    }

    fn update_work(&self, work: &Work) -> PortResult<()> {
        work.validate()?;
        let conn = lock(&self.conn)?;
        let n = conn
            .execute(
                "UPDATE works SET title = ?2, subtitle = ?3, abstract = ?4,
                 publication_year = ?5, language = ?6, work_type = ?7, updated_at = ?8
                 WHERE id = ?1",
                params![
                    work.id.to_string(),
                    work.title,
                    work.subtitle,
                    work.abstract_text,
                    work.publication_year,
                    work.language,
                    work_type_text(work.work_type),
                    work.updated_at
                ],
            )
            .map_err(db_err)?;
        if n == 0 {
            return Err(PortError::not_found(format!("work {}", work.id)));
        }
        Self::rebuild_index_for_work(&conn, &work.id)
    }

    fn replace_work_authors(&self, work_id: &WorkId, authors: &[AuthorEntry]) -> PortResult<()> {
        for entry in authors {
            entry.author.validate()?;
        }
        let mut conn = lock(&self.conn)?;
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute(
            "DELETE FROM work_authors WHERE work_id = ?1",
            [work_id.to_string()],
        )
        .map_err(db_err)?;
        for entry in authors {
            tx.execute(
                "INSERT INTO authors (id, display_name, given_name, family_name, orcid)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO NOTHING",
                params![
                    entry.author.id.to_string(),
                    entry.author.display_name,
                    entry.author.given_name,
                    entry.author.family_name,
                    entry.author.orcid
                ],
            )
            .map_err(db_err)?;
            tx.execute(
                "INSERT INTO work_authors (work_id, author_id, author_order, role)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    work_id.to_string(),
                    entry.author.id.to_string(),
                    entry.order,
                    entry.role
                ],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Self::rebuild_index_for_work(&conn, work_id)
    }

    fn create_manifestation(&self, manifestation: &Manifestation) -> PortResult<()> {
        self.create_manifestation_with_identifiers(manifestation, &[])
    }

    fn create_manifestation_with_identifiers(
        &self,
        manifestation: &Manifestation,
        identifiers: &[Identifier],
    ) -> PortResult<()> {
        manifestation.validate()?;
        let mut conn = lock(&self.conn)?;
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute(
            "INSERT INTO manifestations (id, work_id, edition, version_label, publisher,
                                         publication_date, language, license, rights_status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                manifestation.id.to_string(),
                manifestation.work_id.to_string(),
                manifestation.edition,
                manifestation.version_label,
                manifestation.publisher,
                manifestation.publication_date,
                manifestation.language,
                manifestation.license,
                rights_text(manifestation.rights_status),
                manifestation.created_at
            ],
        )
        .map_err(db_err)?;
        for identifier in identifiers {
            Self::insert_identifier(&tx, identifier)?;
        }
        tx.commit().map_err(db_err)
    }

    fn get_manifestation(&self, id: &ManifestationId) -> PortResult<Option<Manifestation>> {
        let conn = lock(&self.conn)?;
        Ok(query_all(
            &conn,
            "SELECT id, work_id, edition, version_label, publisher, publication_date,
                    language, license, rights_status, created_at
             FROM manifestations WHERE id = ?1",
            [id.to_string()],
            row_manifestation,
        )?
        .into_iter()
        .next())
    }

    fn list_manifestations(&self, work_id: &WorkId) -> PortResult<Vec<Manifestation>> {
        let conn = lock(&self.conn)?;
        query_all(
            &conn,
            "SELECT id, work_id, edition, version_label, publisher, publication_date,
                    language, license, rights_status, created_at
             FROM manifestations WHERE work_id = ?1 ORDER BY created_at, id",
            [work_id.to_string()],
            row_manifestation,
        )
    }

    fn add_identifier(&self, identifier: &Identifier) -> PortResult<()> {
        let conn = lock(&self.conn)?;
        let tx = conn.unchecked_transaction().map_err(db_err)?;
        Self::insert_identifier(&tx, identifier)?;
        tx.commit().map_err(db_err)
    }

    fn identifiers_for_work(&self, work_id: &WorkId) -> PortResult<Vec<Identifier>> {
        let conn = lock(&self.conn)?;
        Self::identifiers_for_work_inner(&conn, work_id)
    }

    fn identifiers_for_manifestation(
        &self,
        manifestation_id: &ManifestationId,
    ) -> PortResult<Vec<Identifier>> {
        let conn = lock(&self.conn)?;
        Self::identifiers_for_manifestation_inner(&conn, manifestation_id)
    }

    fn find_identifiers(
        &self,
        identifier_type: IdentifierType,
        value: &str,
    ) -> PortResult<Vec<Identifier>> {
        let conn = lock(&self.conn)?;
        query_all(
            &conn,
            &format!(
                "SELECT {IDENTIFIER_COLS} FROM identifiers
                 WHERE identifier_type = ?1 AND identifier_value = ?2 ORDER BY id"
            ),
            params![identifier_type_text(identifier_type), value],
            row_identifier,
        )
    }

    fn create_asset(
        &self,
        asset: &DigitalAsset,
        object: &StorageObject,
        classes: &[StorageClass],
    ) -> PortResult<()> {
        asset.validate()?;
        object.validate()?;
        let mut conn = lock(&self.conn)?;
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute(
            "INSERT INTO storage_objects (cid, file_path, size_bytes, verification_status, last_verified_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(cid) DO NOTHING",
            params![
                object.cid.to_string(),
                object.file_path,
                object.size_bytes as i64,
                match object.verification_status {
                    VerificationStatus::Pending => "pending",
                    VerificationStatus::Verified => "verified",
                    VerificationStatus::Failed => "failed",
                    VerificationStatus::Missing => "missing",
                },
                object.last_verified_at,
                object.created_at
            ],
        )
        .map_err(db_err)?;
        tx.execute(
            "INSERT INTO digital_assets (id, manifestation_id, cid, format, size_bytes,
                                         original_filename, original_hash, processing_status,
                                         distribution_consent, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                asset.id.to_string(),
                asset.manifestation_id.to_string(),
                asset.cid.to_string(),
                match asset.format {
                    AssetFormat::Pdf => "pdf",
                    AssetFormat::Epub => "epub",
                },
                asset.size_bytes as i64,
                asset.original_filename,
                asset.original_hash,
                match asset.processing_status {
                    ProcessingStatus::Imported => "imported",
                    ProcessingStatus::Inspected => "inspected",
                    ProcessingStatus::Processed => "processed",
                    ProcessingStatus::Rejected => "rejected",
                },
                i64::from(asset.distribution_consent),
                asset.created_at
            ],
        )
        .map_err(db_err)?;
        for class in classes {
            tx.execute(
                "INSERT INTO storage_object_classes (cid, storage_class, assigned_at)
                 VALUES (?1, ?2, ?3) ON CONFLICT(cid, storage_class) DO NOTHING",
                params![
                    asset.cid.to_string(),
                    storage_class_text(*class),
                    asset.created_at
                ],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)
    }

    fn get_asset(&self, id: &AssetId) -> PortResult<Option<DigitalAsset>> {
        let conn = lock(&self.conn)?;
        Ok(query_all(
            &conn,
            &format!("SELECT {ASSET_COLS} FROM digital_assets WHERE id = ?1"),
            [id.to_string()],
            row_asset,
        )?
        .into_iter()
        .next())
    }

    fn set_distribution_consent(&self, asset_id: &AssetId, consent: bool) -> PortResult<()> {
        let conn = lock(&self.conn)?;
        let updated = conn
            .execute(
                "UPDATE digital_assets SET distribution_consent = ?2 WHERE id = ?1",
                params![asset_id.to_string(), i64::from(consent)],
            )
            .map_err(db_err)?;
        if updated == 0 {
            return Err(PortError::not_found(format!("asset {asset_id}")));
        }
        Ok(())
    }

    fn find_asset_by_cid(&self, cid: &Cid) -> PortResult<Option<DigitalAsset>> {
        let conn = lock(&self.conn)?;
        Ok(query_all(
            &conn,
            &format!(
                "SELECT {ASSET_COLS} FROM digital_assets WHERE cid = ?1
                 ORDER BY created_at, id LIMIT 1"
            ),
            [cid.to_string()],
            row_asset,
        )?
        .into_iter()
        .next())
    }

    fn list_assets_for_manifestation(
        &self,
        manifestation_id: &ManifestationId,
    ) -> PortResult<Vec<DigitalAsset>> {
        let conn = lock(&self.conn)?;
        query_all(
            &conn,
            &format!(
                "SELECT {ASSET_COLS} FROM digital_assets
                 WHERE manifestation_id = ?1 ORDER BY created_at, id"
            ),
            [manifestation_id.to_string()],
            row_asset,
        )
    }

    fn get_storage_object(&self, cid: &Cid) -> PortResult<Option<StorageObject>> {
        let conn = lock(&self.conn)?;
        Ok(query_all(
            &conn,
            "SELECT cid, file_path, size_bytes, verification_status, last_verified_at, created_at
             FROM storage_objects WHERE cid = ?1",
            [cid.to_string()],
            row_storage_object,
        )?
        .into_iter()
        .next())
    }

    fn list_storage_objects(&self) -> PortResult<Vec<StorageObject>> {
        let conn = lock(&self.conn)?;
        query_all(
            &conn,
            "SELECT cid, file_path, size_bytes, verification_status, last_verified_at, created_at
             FROM storage_objects ORDER BY cid",
            [],
            row_storage_object,
        )
    }

    fn save_content_blocks(&self, cid: &Cid, blocks: &[ContentBlock]) -> PortResult<()> {
        for block in blocks {
            block.validate()?;
            if &block.asset_cid != cid {
                return Err(PortError::invalid(format!(
                    "block belongs to {} not {cid}",
                    block.asset_cid
                )));
            }
        }
        let mut conn = lock(&self.conn)?;
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute(
            "DELETE FROM content_blocks WHERE asset_cid = ?1",
            [cid.to_string()],
        )
        .map_err(db_err)?;
        for block in blocks {
            tx.execute(
                "INSERT INTO content_blocks (asset_cid, block_index, block_hash, offset_bytes, length_bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    cid.to_string(),
                    block.index as i64,
                    block.block_hash,
                    block.offset as i64,
                    block.length as i64
                ],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)
    }

    fn content_blocks(&self, cid: &Cid) -> PortResult<Vec<ContentBlock>> {
        let conn = lock(&self.conn)?;
        query_all(
            &conn,
            "SELECT asset_cid, block_index, block_hash, offset_bytes, length_bytes
             FROM content_blocks WHERE asset_cid = ?1 ORDER BY block_index",
            [cid.to_string()],
            row_content_block,
        )
    }

    fn set_verification(&self, cid: &Cid, status: VerificationStatus, at: i64) -> PortResult<()> {
        let conn = lock(&self.conn)?;
        let text = match status {
            VerificationStatus::Pending => "pending",
            VerificationStatus::Verified => "verified",
            VerificationStatus::Failed => "failed",
            VerificationStatus::Missing => "missing",
        };
        let n = conn
            .execute(
                "UPDATE storage_objects SET verification_status = ?2, last_verified_at = ?3
                 WHERE cid = ?1",
                params![cid.to_string(), text, at],
            )
            .map_err(db_err)?;
        if n == 0 {
            return Err(PortError::not_found(format!("storage object {cid}")));
        }
        Ok(())
    }

    fn add_storage_class(&self, cid: &Cid, class: StorageClass, at: i64) -> PortResult<()> {
        let conn = lock(&self.conn)?;
        conn.execute(
            "INSERT INTO storage_object_classes (cid, storage_class, assigned_at)
             VALUES (?1, ?2, ?3) ON CONFLICT(cid, storage_class) DO NOTHING",
            params![cid.to_string(), storage_class_text(class), at],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn storage_classes(&self, cid: &Cid) -> PortResult<Vec<StorageClass>> {
        let conn = lock(&self.conn)?;
        query_all(
            &conn,
            "SELECT storage_class FROM storage_object_classes
             WHERE cid = ?1 ORDER BY storage_class",
            [cid.to_string()],
            row_storage_class,
        )
    }

    fn delete_manifestation(&self, manifestation_id: &ManifestationId) -> PortResult<()> {
        let conn = lock(&self.conn)?;
        let deleted = conn
            .execute(
                "DELETE FROM manifestations WHERE id = ?1",
                params![manifestation_id.to_string()],
            )
            .map_err(db_err)?;
        if deleted == 0 {
            return Err(PortError::not_found(format!(
                "manifestation {manifestation_id}"
            )));
        }
        Ok(())
    }

    fn delete_work(&self, work_id: &WorkId) -> PortResult<()> {
        let mut conn = lock(&self.conn)?;
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute(
            "DELETE FROM manifestations WHERE work_id = ?1",
            params![work_id.to_string()],
        )
        .map_err(db_err)?;
        tx.execute(
            "DELETE FROM library_items WHERE work_id = ?1",
            params![work_id.to_string()],
        )
        .map_err(db_err)?;
        let deleted = tx
            .execute(
                "DELETE FROM works WHERE id = ?1",
                params![work_id.to_string()],
            )
            .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        if deleted == 0 {
            return Err(PortError::not_found(format!("work {work_id}")));
        }
        Self::rebuild_index_for_work(&conn, work_id)
    }

    fn delete_asset(&self, asset_id: &AssetId) -> PortResult<()> {
        let conn = lock(&self.conn)?;
        let deleted = conn
            .execute(
                "DELETE FROM digital_assets WHERE id = ?1",
                [asset_id.to_string()],
            )
            .map_err(db_err)?;
        if deleted == 0 {
            return Err(PortError::not_found(format!("asset {asset_id}")));
        }
        Ok(())
    }

    fn delete_storage_object(&self, cid: &Cid) -> PortResult<()> {
        let mut conn = lock(&self.conn)?;
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute(
            "DELETE FROM content_blocks WHERE asset_cid = ?1",
            [cid.to_string()],
        )
        .map_err(db_err)?;
        tx.execute(
            "DELETE FROM storage_object_classes WHERE cid = ?1",
            [cid.to_string()],
        )
        .map_err(db_err)?;
        let deleted = tx
            .execute(
                "DELETE FROM storage_objects WHERE cid = ?1",
                [cid.to_string()],
            )
            .map_err(db_err)?;
        if deleted == 0 {
            return Err(PortError::not_found(format!("storage object {cid}")));
        }
        tx.commit().map_err(db_err)
    }

    fn get_library_item(&self, work_id: &WorkId) -> PortResult<Option<LibraryItem>> {
        let conn = lock(&self.conn)?;
        Ok(query_all(
            &conn,
            "SELECT id, work_id, reading_status, is_favorite, is_pinned, date_added, last_opened_at
             FROM library_items WHERE work_id = ?1",
            [work_id.to_string()],
            row_library_item,
        )?
        .into_iter()
        .next())
    }

    fn set_reading_status(&self, work_id: &WorkId, status: ReadingStatus) -> PortResult<()> {
        let text = match status {
            ReadingStatus::Pending => "pending",
            ReadingStatus::Reading => "reading",
            ReadingStatus::Read => "read",
            ReadingStatus::Abandoned => "abandoned",
        };
        self.update_library_item(work_id, &format!("reading_status = '{text}'"))
    }

    fn set_favorite(&self, work_id: &WorkId, favorite: bool) -> PortResult<()> {
        self.update_library_item(work_id, &format!("is_favorite = {}", i64::from(favorite)))
    }

    fn set_pinned(&self, work_id: &WorkId, pinned: bool) -> PortResult<()> {
        self.update_library_item(work_id, &format!("is_pinned = {}", i64::from(pinned)))
    }

    fn touch_opened(&self, work_id: &WorkId, at: i64) -> PortResult<()> {
        let conn = lock(&self.conn)?;
        let n = conn
            .execute(
                "UPDATE library_items SET last_opened_at = ?2 WHERE work_id = ?1",
                params![work_id.to_string(), at],
            )
            .map_err(db_err)?;
        if n == 0 {
            return Err(PortError::not_found(format!(
                "library item for work {work_id}"
            )));
        }
        Ok(())
    }

    fn save_progress(&self, progress: &ReadingProgress) -> PortResult<()> {
        progress.validate()?;
        let conn = lock(&self.conn)?;
        conn.execute(
            "INSERT INTO reading_progress (asset_id, position_data, percent, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(asset_id) DO UPDATE SET position_data = excluded.position_data,
                 percent = excluded.percent, updated_at = excluded.updated_at",
            params![
                progress.asset_id.to_string(),
                progress.position_data,
                progress.percent,
                progress.updated_at
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn get_progress(&self, asset_id: &AssetId) -> PortResult<Option<ReadingProgress>> {
        let conn = lock(&self.conn)?;
        Ok(query_all(
            &conn,
            "SELECT asset_id, position_data, percent, updated_at
             FROM reading_progress WHERE asset_id = ?1",
            [asset_id.to_string()],
            row_progress,
        )?
        .into_iter()
        .next())
    }

    fn add_annotation(&self, annotation: &Annotation) -> PortResult<()> {
        annotation.validate()?;
        let conn = lock(&self.conn)?;
        conn.execute(
            "INSERT INTO annotations (id, asset_id, page_number, anchor_data, annotation_type,
                                      content, color, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                annotation.id.to_string(),
                annotation.asset_id.to_string(),
                annotation.page_number,
                annotation.anchor_data,
                match annotation.annotation_type {
                    AnnotationType::Highlight => "highlight",
                    AnnotationType::Note => "note",
                    AnnotationType::Bookmark => "bookmark",
                },
                annotation.content,
                annotation.color,
                annotation.created_at,
                annotation.updated_at
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn list_annotations(&self, asset_id: &AssetId) -> PortResult<Vec<Annotation>> {
        let conn = lock(&self.conn)?;
        query_all(
            &conn,
            "SELECT id, asset_id, page_number, anchor_data, annotation_type,
                    content, color, created_at, updated_at
             FROM annotations WHERE asset_id = ?1 ORDER BY created_at, id",
            [asset_id.to_string()],
            row_annotation,
        )
    }

    fn delete_annotation(&self, id: &AnnotationId) -> PortResult<()> {
        let conn = lock(&self.conn)?;
        let n = conn
            .execute("DELETE FROM annotations WHERE id = ?1", [id.to_string()])
            .map_err(db_err)?;
        if n == 0 {
            return Err(PortError::not_found(format!("annotation {id}")));
        }
        Ok(())
    }

    fn create_collection(&self, collection: &Collection) -> PortResult<()> {
        collection.validate()?;
        let conn = lock(&self.conn)?;
        conn.execute(
            "INSERT INTO collections (id, name, description, visibility, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                collection.id.to_string(),
                collection.name,
                collection.description,
                match collection.visibility {
                    Visibility::Private => "private",
                    Visibility::Shared => "shared",
                    Visibility::Public => "public",
                },
                collection.created_at
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn list_collections(&self) -> PortResult<Vec<Collection>> {
        let conn = lock(&self.conn)?;
        query_all(
            &conn,
            "SELECT id, name, description, visibility, created_at
             FROM collections ORDER BY created_at, id",
            [],
            row_collection,
        )
    }

    fn add_collection_item(
        &self,
        collection_id: &CollectionId,
        work_id: &WorkId,
        position: i64,
    ) -> PortResult<()> {
        let conn = lock(&self.conn)?;
        conn.execute(
            "INSERT INTO collection_items (collection_id, work_id, position)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(collection_id, work_id) DO UPDATE SET position = excluded.position",
            params![collection_id.to_string(), work_id.to_string(), position],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn collection_works(&self, collection_id: &CollectionId) -> PortResult<Vec<WorkId>> {
        let conn = lock(&self.conn)?;
        query_all(
            &conn,
            "SELECT work_id FROM collection_items
             WHERE collection_id = ?1 ORDER BY position, work_id",
            [collection_id.to_string()],
            row_work_id,
        )
    }

    fn get_or_create_tag(&self, name: &str) -> PortResult<Tag> {
        let trimmed = name.trim();
        Tag {
            id: TagId::new_v7(),
            name: trimmed.to_string(),
        }
        .validate()?;
        let conn = lock(&self.conn)?;
        let existing = query_all(
            &conn,
            "SELECT id, name FROM tags WHERE lower(name) = lower(?1)",
            [trimmed],
            row_tag,
        )?
        .into_iter()
        .next();
        if let Some(tag) = existing {
            return Ok(tag);
        }
        let tag = Tag {
            id: TagId::new_v7(),
            name: trimmed.to_string(),
        };
        conn.execute(
            "INSERT INTO tags (id, name) VALUES (?1, ?2)",
            params![tag.id.to_string(), tag.name],
        )
        .map_err(db_err)?;
        Ok(tag)
    }

    fn tag_work(&self, work_id: &WorkId, tag_id: &TagId) -> PortResult<()> {
        let conn = lock(&self.conn)?;
        conn.execute(
            "INSERT INTO work_tags (work_id, tag_id) VALUES (?1, ?2)
             ON CONFLICT(work_id, tag_id) DO NOTHING",
            params![work_id.to_string(), tag_id.to_string()],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn untag_work(&self, work_id: &WorkId, tag_id: &TagId) -> PortResult<()> {
        let conn = lock(&self.conn)?;
        conn.execute(
            "DELETE FROM work_tags WHERE work_id = ?1 AND tag_id = ?2",
            params![work_id.to_string(), tag_id.to_string()],
        )
        .map_err(db_err)?;
        Ok(())
    }

    fn tags_for_work(&self, work_id: &WorkId) -> PortResult<Vec<Tag>> {
        let conn = lock(&self.conn)?;
        query_all(
            &conn,
            "SELECT t.id, t.name FROM work_tags wt
             JOIN tags t ON t.id = wt.tag_id
             WHERE wt.work_id = ?1 ORDER BY t.name COLLATE NOCASE",
            [work_id.to_string()],
            row_tag,
        )
    }

    fn merge_works(
        &self,
        source: &WorkId,
        target: &WorkId,
        reason: &str,
        now: i64,
    ) -> PortResult<WorkMerge> {
        let merge = WorkMerge {
            id: WorkMergeId::new_v7(),
            source_work_id: *source,
            target_work_id: *target,
            reason: reason.to_string(),
            merged_at: now,
            reverted_at: None,
        };
        merge.validate()?;
        let mut conn = lock(&self.conn)?;
        if !Self::work_exists(&conn, source)? {
            return Err(PortError::not_found(format!("source work {source}")));
        }
        if !Self::work_exists(&conn, target)? {
            return Err(PortError::not_found(format!("target work {target}")));
        }
        let active: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM work_merges
                 WHERE source_work_id = ?1 AND reverted_at IS NULL",
                [source.to_string()],
                |row| row.get(0),
            )
            .map_err(db_err)?;
        if active > 0 {
            return Err(PortError::conflict(format!(
                "work {source} already has an active merge"
            )));
        }
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute(
            "INSERT INTO work_merges (id, source_work_id, target_work_id, reason, merged_at, reverted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
            params![
                merge.id.to_string(),
                source.to_string(),
                target.to_string(),
                reason,
                now
            ],
        )
        .map_err(db_err)?;
        tx.execute(
            "INSERT INTO work_merge_manifestations (merge_id, manifestation_id)
             SELECT ?1, id FROM manifestations WHERE work_id = ?2",
            params![merge.id.to_string(), source.to_string()],
        )
        .map_err(db_err)?;
        tx.execute(
            "INSERT INTO work_merge_identifiers (merge_id, identifier_id)
             SELECT ?1, id FROM identifiers WHERE work_id = ?2",
            params![merge.id.to_string(), source.to_string()],
        )
        .map_err(db_err)?;
        tx.execute(
            "UPDATE manifestations SET work_id = ?2 WHERE work_id = ?1",
            params![source.to_string(), target.to_string()],
        )
        .map_err(db_err)?;
        tx.execute(
            "UPDATE identifiers SET work_id = ?2 WHERE work_id = ?1",
            params![source.to_string(), target.to_string()],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(merge)
    }

    fn unmerge_works(&self, merge_id: &WorkMergeId, now: i64) -> PortResult<WorkMerge> {
        let mut conn = lock(&self.conn)?;
        let merge = self
            .get_work_merge_inner(&conn, merge_id)?
            .ok_or_else(|| PortError::not_found(format!("work merge {merge_id}")))?;
        if merge.reverted_at.is_some() {
            return Err(PortError::conflict(format!(
                "work merge {merge_id} was already reverted"
            )));
        }
        let tx = conn.transaction().map_err(db_err)?;
        tx.execute(
            "UPDATE manifestations SET work_id = ?2
             WHERE id IN (SELECT manifestation_id FROM work_merge_manifestations WHERE merge_id = ?1)
               AND work_id = ?3",
            params![
                merge_id.to_string(),
                merge.source_work_id.to_string(),
                merge.target_work_id.to_string()
            ],
        )
        .map_err(db_err)?;
        tx.execute(
            "UPDATE identifiers SET work_id = ?2
             WHERE id IN (SELECT identifier_id FROM work_merge_identifiers WHERE merge_id = ?1)
               AND work_id = ?3",
            params![
                merge_id.to_string(),
                merge.source_work_id.to_string(),
                merge.target_work_id.to_string()
            ],
        )
        .map_err(db_err)?;
        tx.execute(
            "UPDATE work_merges SET reverted_at = ?2 WHERE id = ?1",
            params![merge_id.to_string(), now],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(WorkMerge {
            reverted_at: Some(now),
            ..merge
        })
    }

    fn get_work_merge(&self, id: &WorkMergeId) -> PortResult<Option<WorkMerge>> {
        let conn = lock(&self.conn)?;
        self.get_work_merge_inner(&conn, id)
    }
}

impl SqliteLibrary {
    fn update_library_item(&self, work_id: &WorkId, assignment: &str) -> PortResult<()> {
        // `assignment` is built only from internal constants above, never user input.
        let conn = lock(&self.conn)?;
        let sql = format!("UPDATE library_items SET {assignment} WHERE work_id = ?1");
        let n = conn.execute(&sql, [work_id.to_string()]).map_err(db_err)?;
        if n == 0 {
            return Err(PortError::not_found(format!(
                "library item for work {work_id}"
            )));
        }
        Ok(())
    }

    fn get_work_merge_inner(
        &self,
        conn: &Connection,
        id: &WorkMergeId,
    ) -> PortResult<Option<WorkMerge>> {
        Ok(query_all(
            conn,
            "SELECT id, source_work_id, target_work_id, reason, merged_at, reverted_at
             FROM work_merges WHERE id = ?1",
            [id.to_string()],
            row_work_merge,
        )?
        .into_iter()
        .next())
    }
}

fn matches_filters(bundle: &WorkBundle, filters: &SearchFilters) -> bool {
    if let Some(lang) = &filters.language {
        let work_lang = bundle.work.language.as_deref().unwrap_or_default();
        if !work_lang.eq_ignore_ascii_case(lang) {
            return false;
        }
    }
    if let Some(from) = filters.year_from {
        if bundle.work.publication_year.is_none_or(|y| y < from) {
            return false;
        }
    }
    if let Some(to) = filters.year_to {
        if bundle.work.publication_year.is_none_or(|y| y > to) {
            return false;
        }
    }
    if let Some(kind) = filters.work_type {
        if bundle.work.work_type != kind {
            return false;
        }
    }
    true
}

impl SearchIndex for SqliteLibrary {
    fn search(&self, query: &str, filters: SearchFilters) -> PortResult<Vec<WorkBundle>> {
        let tokens: Vec<String> = query
            .split_whitespace()
            .map(|t| {
                t.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
                    .to_lowercase()
            })
            .filter(|t| !t.is_empty())
            .collect();
        let conn = lock(&self.conn)?;
        let ids: Vec<WorkId> = if tokens.is_empty() {
            query_all(
                &conn,
                "SELECT id FROM works ORDER BY created_at, id",
                [],
                row_work_id,
            )?
        } else {
            let expr = tokens
                .iter()
                .map(|t| format!("\"{t}\"*"))
                .collect::<Vec<_>>()
                .join(" AND ");
            query_all(
                &conn,
                "SELECT work_id FROM works_fts
                 WHERE works_fts MATCH ?1 ORDER BY bm25(works_fts)",
                [expr],
                row_work_id,
            )?
        };
        let mut results = Vec::new();
        for id in ids {
            if let Some(bundle) = Self::get_work_inner(&conn, &id)? {
                if matches_filters(&bundle, &filters) {
                    results.push(bundle);
                }
            }
        }
        Ok(results)
    }

    fn rebuild(&self) -> PortResult<()> {
        let conn = lock(&self.conn)?;
        Self::rebuild_index_inner(&conn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_database_from_schema_3() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.sqlite");
        {
            let conn = Connection::open(&path).unwrap();
            for sql in [
                include_str!("../../../database/migrations/0001_initial.sql"),
                include_str!("../../../database/migrations/0002_work_merge_audit.sql"),
                include_str!("../../../database/migrations/0003_search_fts.sql"),
            ] {
                conn.execute_batch(sql).unwrap();
            }
            conn.execute(
                "INSERT INTO works (id, title, work_type, created_at, updated_at) VALUES ('018f0000-0000-7000-8000-000000000001', 'Old Title', 'book', 1, 1)",
                [],
            )
            .unwrap();
            // A real schema-3 database carries its applied-version
            // rows; without them the runner would retry migration 1.
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS schema_migrations (
                    version INTEGER PRIMARY KEY,
                    name TEXT NOT NULL,
                    applied_at INTEGER NOT NULL
                );
                INSERT INTO schema_migrations (version, name, applied_at) VALUES
                    (1, 'initial', 0), (2, 'work_merge_audit', 0), (3, 'search_fts', 0);",
            )
            .unwrap();
        }
        // Open applies migrations 4 (content blocks) and 5 (indexes).
        let store = SqliteLibrary::open(&path).unwrap();
        let works = store.list_works().unwrap();
        assert_eq!(works.len(), 1);
        assert_eq!(works[0].work.title, "Old Title");
        let conn = lock(&store.conn).unwrap();
        let index_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name IN ('idx_manifestations_work_id', 'idx_digital_assets_cid')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(index_count, 2);
        let applied: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(applied, 5);
    }
}
