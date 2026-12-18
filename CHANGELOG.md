# Changelog

Format follows [Keep a Changelog](https://keepachangelog.com/). Dates are ISO 8601.

## [Unreleased]

### Added

- **TASK 001 — Repository Foundation** (2026-12-17): Cargo workspace with the
  four Milestone-1 crates (`abc-domain`, `abc-storage`, `abc-library`,
  `abc-application`) as compiling skeletons; `rust-toolchain.toml`,
  `rustfmt.toml`, `clippy.toml` and workspace lints (`unsafe_code = forbid`,
  Clippy `all = deny`); documentation structure under `docs/` with ADR
  template and ADR-001…ADR-015 as *Proposed*; `README`, `CONTRIBUTING`,
  `SECURITY`, `CHANGELOG`, `STATUS`; GitHub Actions CI (fmt, clippy, test).
- No external Rust dependencies yet (added per task, registry-verified).
  Toolchain pinned and verified: Rust 1.100.1 (`rust-toolchain.toml`).

### Added (Milestone 1 core, 2026-12-17)

- **TASK 002**: `abc-domain` — entities, typed UUID-v7 IDs, identifier
  normalisation/validation (DOI, ISBN, ISSN, ORCID checksums), rights gates.
- **TASK 003**: SQLite migrations `0001_initial` (handbook §12), `0002`
  merge-audit snapshots, `0003` FTS5; `SqliteLibrary`/`InMemoryLibrary`
  repository adapters; content-addressed file/in-memory object stores.
- **TASK 004/005**: library services (works, manifestations, collections,
  tags, progress, annotations, merges) and offline FTS5 search with filters.
- **TASK 006 (core)**: PDF/EPUB import by magic bytes, SHA-256 + CIDv1,
  atomic verified storage, CID duplicate detection.
- **TASK 008 (partial)**: JSON export/re-import, BibTeX, RIS, SQLite backup.
- Runnable example: `cargo run --example minimal_library -p abc-library`.

### Added (Milestones 4–8 cores, 2026-12-18)

- `abc-protocol` + `abc-network`: libp2p node, catalog announce/query
  with signed manifests, verified CID transfer; two-node test +
  PC↔NAS-over-Tailscale manual demo.
- `abc-preservation`: deterministic risk assessment + task state machine.
- Signed community collections (export/import with verification).
- Age-encrypted private sync bundles (metadata, last-write-wins).

### Added (Milestone 3, 2026-12-18)

- Signed manifests (`abc-metadata`: CBOR + Ed25519), 1 MiB content
  blocks persisted via migration `0004_content_blocks`, local identity
  with age-encrypted seed, and verification sweeps
  (verified/failed/missing) in the library service.

### Added (Milestone 1 completion + reader, 2026-12-18)

- Isolated `pdf-inspector` worker (lopdf/zip): import fills missing
  title/author from document metadata with filename fallback.
- Annotation JSON export; age-passphrase encrypted backup/restore.
- Reader: PDF text layer + in-document search + selection highlights;
  EPUB rendering (epub.js 0.3.93) with CFI progress. Engines remain
  provisional (ADR-013 *Proposed*).

### Added (desktop growth, 2026-12-17)

- Shell commands for metadata editing, reading status/favorite,
  annotations CRUD and asset byte reads; React detail panel plus a
  provisional pdf.js PDF reader (page navigation tied to reading
  progress; `pdfjs-dist` 6.5.438). ADR-013 remains *Proposed*; EPUB
  rendering pending.

### Added (desktop library UI, 2026-12-17)

- Shell library commands (`list_works`, `work_assets`, `import_bytes`,
  `open_work`, `get_progress`, `save_progress`) backed by SQLite + CID
  object store in the app-data dir, plus a minimal React library screen
  (search, import, works list, reading progress). Document rendering
  (reader) still pending TASK 007/ADR-013.

### Added (TASK 001b, 2026-12-17)

- Tauri 2 + React 19 + TypeScript (strict) + Vite 8 desktop shell in
  `apps/desktop/` with a proven `ping` application command
  (`abc_application::ping()`), explicit UI states, Linux CI build job,
  and versions recorded in ADR-0016.

### Deferred

- TASK 007 reader UI/engine (needs ADR-013); macOS/Windows shell CI jobs
  (pending verification on those runners).
- TASK 007 reader UI/engine; ADR-008 sandboxed metadata extraction;
  annotation export and encrypted backup (TASK 008 remainder).
