# DEVELOPMENT TASKS — Milestones 0–1 (Foundation and Local Library)

Reference: `MASTER_PROJECT_HANDBOOK.md` v1.1.0. Current progress: see `STATUS.md`.

**Execution rule.** Execute tasks sequentially. Do not start a task while an earlier one has failing critical tests. If an architectural change is needed, stop and propose an ADR. End each task with the completion report defined in `AGENTS.md` §19 and update `STATUS.md`.

---

## TASK 001 — Repository Foundation
Create the initial Rust workspace and project structure.

Requirements
- Cargo workspace with only the crates needed for Milestone 1: `abc-domain`, `abc-storage`, `abc-library`, `abc-application` (add others at their milestone).
- `rust-toolchain.toml`, `rustfmt.toml`, workspace-level lints (`unsafe_code = forbid`, Clippy `-D warnings`).
- Documentation structure under `docs/` and ADR template; ADR-001…ADR-015 as *Proposed*.
- `README`, `CONTRIBUTING`, `SECURITY`, `CHANGELOG`, `STATUS`.
- CI workflow (fmt, clippy, test) — Rust now; frontend steps added when the frontend exists.
- **Deferred to TASK 001b** (needs network access to registries and a desktop session): Tauri 2 scaffold, React/TypeScript strict frontend, "desktop app starts" check.
- No networking, no preservation, no fake functionality.

Acceptance: workspace builds; `cargo test` runs; fmt/clippy clean; docs and ADRs exist; CI file is valid.

## TASK 001b — Desktop shell (Tauri 2 + React + TypeScript)
Scaffold `apps/desktop` with Tauri 2, React and TypeScript in strict mode; one command (`ping`) that proves the frontend → application-command path; frontend build and `tauri build --debug` in CI. Verify current stable versions first and record them in an ADR.

Acceptance: frontend builds; desktop app starts; CI runs on Linux/macOS/Windows.

## TASK 002 — Domain Model
Implement `abc-domain`.

Entities: Work, Author, Identifier (owner = Work **or** Manifestation), Manifestation, DigitalAsset, ContentBlock (type only; no persistence yet), Collection, Tag, Annotation, plus value objects (typed IDs, Cid, Doi, Isbn, Language, RightsStatus, StorageClass, enums for statuses).

Requirements: strongly typed IDs (UUID v7); explicit validation (ISBN-10/13 checksum, DOI format, year range, non-empty titles); normalization of identifiers; domain error types; serde round-trip tests; no I/O or DB dependencies.

Acceptance: unit tests for creation and validation; invalid states rejected; crate compiles independently; `unknown` rights never permit distribution.

## TASK 003 — Database and Migrations
Implement SQLite persistence (`abc-storage` for the object store ports; a persistence adapter crate/module for repositories).

Requirements: migrations numbered under `database/migrations/` implementing handbook §12 exactly (incl. `identifiers` with owner CHECK and partial unique indexes, `storage_object_classes`, `work_merges`, tags, reading_progress); `PRAGMA foreign_keys=ON`; migration runner with version table; repository traits (ports) in the application/domain side with `Sqlite*` and `InMemory*` implementations; backup and restore.

Acceptance: DB initializes from empty dir; all migrations run; CRUD tests pass; FK and CHECK constraints are exercised by negative tests; an identifier with both or neither owner is rejected; two editions of one work can each hold their own ISBN; backup/restore round-trips; no migration destroys data (test with seeded data).

## TASK 004 — Local Library services
Application services: import a bibliographic record; create work; add authors; add identifiers (to work or manifestation); create manifestations; add digital asset; update reading status; favorites; collections and items; tags; list recent documents; duplicate *candidates* by identifier (reported, never merged automatically); explicit merge/unmerge via `work_merges`.

Acceptance: all offline; persistence after restart; UI path only through application commands.

## TASK 005 — Search
SQLite FTS5 over title/subtitle/abstract/authors; DOI/ISBN lookup by normalized value; filters (language, year, type); relevance ordering; index rebuild from base tables.

Acceptance: offline; results link to correct records; duplicate identifiers handled; rebuild produces identical results.

## TASK 006 — Document Import
PDF and EPUB: format identification by magic bytes (not extension), size limits, SHA-256, CIDv1, duplicate detection, temp storage, atomic move into the object store after validation, metadata extraction, safe error handling. Parsing of untrusted files happens in a restricted worker process (see ADR-008).

Acceptance: valid files import; invalid rejected safely; duplicates detected; originals recoverable; nothing enters permanent storage before validation; imported assets default to `rights_status = unknown`, `distribution_consent = 0`.

## TASK 007 — Reader
PDF/EPUB viewing, navigation, progress, bookmarks, annotations, highlights, in-document search. No script execution, no automatic external navigation, no unrestricted filesystem access. Engine per ADR-013.

Acceptance: works offline; progress persists; annotations stay attached to their asset; malformed documents cannot compromise the app.

## TASK 008 — Export and Backup
JSON metadata export, BibTeX, RIS, SQLite backup, optional encrypted backup (established library, passphrase-derived key via a standard KDF), restore workflow, annotation export.

Acceptance: exported records re-import; annotations preserved; asset references valid; restore tested.

---

## Backlog after Milestone 1 (do not start before TASK 008 passes)
Milestone 2 hardening of the reader → Milestone 3 (manifests, content blocks, local verification sweeps) → Milestone 4 (libp2p, transfers) → … see handbook §35.
