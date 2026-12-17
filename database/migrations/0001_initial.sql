-- 0001_initial.sql — MVP schema, MASTER_PROJECT_HANDBOOK.md v1.1.0 section 12.
-- Corrections C1, C3, C4, C5, C6, C10, C11 are baked in. Never edit after release;
-- schema changes are new numbered migrations.

CREATE TABLE works (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL CHECK(length(title) > 0),
    subtitle TEXT,
    abstract TEXT,
    publication_year INTEGER CHECK(publication_year IS NULL OR publication_year BETWEEN -3000 AND 3000),
    language TEXT,
    work_type TEXT NOT NULL CHECK(work_type IN
        ('book','article','journal','thesis','report','chapter','other')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE work_merges (
    id TEXT PRIMARY KEY,
    source_work_id TEXT NOT NULL REFERENCES works(id),
    target_work_id TEXT NOT NULL REFERENCES works(id),
    reason TEXT NOT NULL,
    merged_at INTEGER NOT NULL,
    reverted_at INTEGER,
    CHECK(source_work_id <> target_work_id)
);

CREATE TABLE authors (
    id TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    given_name TEXT,
    family_name TEXT,
    orcid TEXT
);

CREATE TABLE work_authors (
    work_id TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    author_id TEXT NOT NULL REFERENCES authors(id),
    author_order INTEGER NOT NULL CHECK(author_order >= 0),
    role TEXT NOT NULL DEFAULT 'author',
    PRIMARY KEY (work_id, author_id, role)
);

CREATE TABLE manifestations (
    id TEXT PRIMARY KEY,
    work_id TEXT NOT NULL REFERENCES works(id),
    edition TEXT,
    version_label TEXT,
    publisher TEXT,
    publication_date TEXT,
    language TEXT,
    license TEXT,
    rights_status TEXT NOT NULL DEFAULT 'unknown' CHECK(rights_status IN
        ('private','public_domain','open_license','authorized_distribution','unknown','restricted')),
    created_at INTEGER NOT NULL
);

-- C1: an identifier belongs to a work OR a manifestation, never both.
CREATE TABLE identifiers (
    id TEXT PRIMARY KEY,
    work_id TEXT REFERENCES works(id) ON DELETE CASCADE,
    manifestation_id TEXT REFERENCES manifestations(id) ON DELETE CASCADE,
    identifier_type TEXT NOT NULL CHECK(identifier_type IN
        ('doi','isbn10','isbn13','issn','arxiv','pmid','orcid','oclc','url','other')),
    identifier_value TEXT NOT NULL,
    source TEXT,
    verified_status TEXT NOT NULL DEFAULT 'unverified' CHECK(verified_status IN
        ('unverified','format_valid','source_confirmed','conflicting')),
    CHECK((work_id IS NULL) <> (manifestation_id IS NULL))
);
CREATE UNIQUE INDEX ux_identifiers_work ON identifiers(work_id, identifier_type, identifier_value)
    WHERE work_id IS NOT NULL;
CREATE UNIQUE INDEX ux_identifiers_manifestation ON identifiers(manifestation_id, identifier_type, identifier_value)
    WHERE manifestation_id IS NOT NULL;
CREATE INDEX ix_identifiers_lookup ON identifiers(identifier_type, identifier_value);

CREATE TABLE storage_objects (
    cid TEXT PRIMARY KEY,
    file_path TEXT NOT NULL,
    size_bytes INTEGER NOT NULL CHECK(size_bytes >= 0),
    verification_status TEXT NOT NULL CHECK(verification_status IN
        ('pending','verified','failed','missing')),
    last_verified_at INTEGER,
    created_at INTEGER NOT NULL
);

-- C4: storage classes are independent; a CID may hold several.
CREATE TABLE storage_object_classes (
    cid TEXT NOT NULL REFERENCES storage_objects(cid),
    storage_class TEXT NOT NULL CHECK(storage_class IN
        ('PERSONAL','PINNED','PRESERVATION','CACHE','TEMPORARY')),
    assigned_at INTEGER NOT NULL,
    PRIMARY KEY (cid, storage_class)
);

CREATE TABLE digital_assets (
    id TEXT PRIMARY KEY,
    manifestation_id TEXT NOT NULL REFERENCES manifestations(id),
    cid TEXT NOT NULL REFERENCES storage_objects(cid),
    format TEXT NOT NULL CHECK(format IN ('pdf','epub')),
    size_bytes INTEGER NOT NULL CHECK(size_bytes >= 0),
    original_filename TEXT,
    original_hash TEXT,
    processing_status TEXT NOT NULL CHECK(processing_status IN
        ('imported','inspected','processed','rejected')),
    distribution_consent INTEGER NOT NULL DEFAULT 0 CHECK(distribution_consent IN (0,1)),
    created_at INTEGER NOT NULL,
    UNIQUE(manifestation_id, cid)
);
-- C3: no verification_status here; integrity truth lives in storage_objects.

CREATE TABLE library_items (
    id TEXT PRIMARY KEY,
    work_id TEXT NOT NULL UNIQUE REFERENCES works(id),
    reading_status TEXT NOT NULL DEFAULT 'pending' CHECK(reading_status IN
        ('pending','reading','read','abandoned')),
    is_favorite INTEGER NOT NULL DEFAULT 0 CHECK(is_favorite IN (0,1)),
    is_pinned INTEGER NOT NULL DEFAULT 0 CHECK(is_pinned IN (0,1)),
    date_added INTEGER NOT NULL,
    last_opened_at INTEGER
);

CREATE TABLE reading_progress (
    asset_id TEXT PRIMARY KEY REFERENCES digital_assets(id) ON DELETE CASCADE,
    position_data TEXT NOT NULL,
    percent REAL CHECK(percent IS NULL OR (percent >= 0 AND percent <= 100)),
    updated_at INTEGER NOT NULL
);

CREATE TABLE collections (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK(length(name) > 0),
    description TEXT,
    visibility TEXT NOT NULL DEFAULT 'private' CHECK(visibility IN ('private','shared','public')),
    created_at INTEGER NOT NULL
);

CREATE TABLE collection_items (
    collection_id TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    work_id TEXT NOT NULL REFERENCES works(id),
    position INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(collection_id, work_id)
);

CREATE TABLE tags (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);
CREATE TABLE work_tags (
    work_id TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (work_id, tag_id)
);

CREATE TABLE annotations (
    id TEXT PRIMARY KEY,
    asset_id TEXT NOT NULL REFERENCES digital_assets(id) ON DELETE CASCADE,
    page_number INTEGER CHECK(page_number IS NULL OR page_number >= 0),
    anchor_data TEXT,
    annotation_type TEXT NOT NULL CHECK(annotation_type IN ('highlight','note','bookmark')),
    content TEXT,
    color TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE transfer_jobs (
    id TEXT PRIMARY KEY,
    asset_cid TEXT NOT NULL,
    direction TEXT NOT NULL CHECK(direction IN ('download','upload')),
    status TEXT NOT NULL CHECK(status IN
        ('pending','running','paused','verifying','completed','cancelled','failed')),
    bytes_transferred INTEGER NOT NULL DEFAULT 0 CHECK(bytes_transferred >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
