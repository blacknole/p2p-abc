# STATUS — P2P Academic & Book Commons

Current task, completed work, known issues and pending decisions.
Handbook: `MASTER_PROJECT_HANDBOOK.md` v1.1.0. Plan: `DEVELOPMENT_TASKS.md`.

## Current task

**TASK 001b done; Milestone 1 core done (TASK 002–006, 008 partial).**
Next decisions: ADR-013 (PDF engine) before TASK 007 reader, and ADR-008
(sandbox model) before TASK 006 remainder (metadata extraction).

## Completed

- [x] **TASK 001 — Repository Foundation** (17/12/2026): workspace with
  `abc-domain`, `abc-storage`, `abc-library`, `abc-application` (compiling
  skeletons, zero external dependencies); toolchain/fmt/clippy config with
  workspace lints (`unsafe_code = forbid`, Clippy `all = deny`); `docs/`
  structure, ADR template and ADR-001…ADR-015 as *Proposed*;
  `README`/`CONTRIBUTING`/`SECURITY`/`CHANGELOG`/`STATUS`; CI
  (fmt + clippy + test). Toolchain Rust 1.100.1 pinned in
  `rust-toolchain.toml` (verified via rustup on install, 17/12/2026).
  Verified with `cargo fmt --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` — all clean.
- [x] **TASK 002 — Domain Model** (17/12/2026): `abc-domain` with typed UUID-v7
  IDs, Work/Author/Manifestation/Identifier (owner = Work or Manifestation,
  ADR-015)/DigitalAsset/ContentBlock type, Collection/Tag/Annotation, value
  objects (DOI/ISBN-10/13/ISSN/ORCID/arXiv normalisation + checksums, BCP 47
  light validation, rights gates). 13 unit tests.
- [x] **TASK 003 — Database and Migrations** (17/12/2026): migrations
  `0001_initial.sql` (handbook §12 exact), `0002_work_merge_audit.sql`
  (additive snapshot tables making merges reversible, C5),
  `0003_search_fts.sql`; runner with `schema_migrations`; `SqliteLibrary`
  and `InMemoryLibrary` adapters of `abc-application` ports; file and
  in-memory content-addressed object stores (CIDv1 via `cid` crate).
  5 storage integration tests (init-from-empty, FK rejection, two-ISBN
  editions, backup/restore).
- [x] **TASK 004 — Local Library services** (17/12/2026): create work with
  authors/identifiers, manifestations, duplicate candidates (never merged),
  reading status/favorites/pins, collections, tags, progress, annotations,
  explicit merge/unmerge.
- [x] **TASK 005 — Search** (17/12/2026): SQLite FTS5 over
  title/subtitle/abstract/authors with bm25 ranking, language/year/type
  filters, full index rebuild; in-memory substring equivalent.
- [x] **TASK 006 — Document Import (core)** (17/12/2026): magic-byte format
  identification (PDF/EPUB), 100 MiB limit, SHA-256 `original_hash`, CIDv1
  object store with atomic temp-write + verify-before-publish, duplicate
  detection by CID, safe defaults (`unknown` rights, no consent).
  **Not done:** metadata extraction and sandboxed parsing (ADR-008 worker).
- [~] **TASK 008 — Export and Backup (partial)** (17/12/2026): per-work JSON
  export + re-import, BibTeX and RIS export, SQLite online backup/restore.
  **Not done:** annotation export, optional encrypted backup.
- Runnable proof: `cargo run --example minimal_library -p abc-library`
  (import → dedup → search → progress → BibTeX → verify). 23 tests total,
  fmt/clippy `-D warnings` clean.

- [x] **Desktop growth: metadata/annotations/reader** (17/12/2026): shell
  commands `update_work_metadata`, `get_library_item`,
  `set_reading_status`, `set_favorite`, `add/read/delete` annotations and
  `read_asset_bytes`; React detail panel (title/year edit, reading status,
  favorite, annotation list/create/delete) and a provisional pdf.js PDF
  reader (`pdfjs-dist` 6.5.438, npm-verified; ADR-013 remains *Proposed*)
  with page navigation feeding reading progress. EPUB rendering pending.
  Verified headless: frontend strict build, shell tests/clippy, app launch.
- [x] **Desktop library UI (post-001b)** (17/12/2026): shell commands
  `list_works`/`search` via `list_works(query)`, `work_assets`,
  `import_bytes`, `open_work`, `get_progress`/`save_progress` backed by
  `LibraryService` over SQLite+object store in the app-data dir; minimal
  React screen (search, import picker, works list, reading progress) with
  explicit states. Shell unit test covers import→list→search→progress.
  Imported work titles come from file names until metadata editing exists.
- [x] **TASK 001b — Desktop shell** (17/12/2026): Tauri 2 + React 19 +
  TypeScript strict + Vite 8 in `apps/desktop` (own package, excluded from
  the root workspace), one `ping` command resolving in
  `abc_application::ping()` with explicit UI states. Frontend builds
  (`npm run build`), shell builds (`cargo build`), app launched and stayed
  up on DISPLAY :0. CI gained a Linux desktop job; macOS/Windows jobs are
  pending verification on those runners. Versions recorded in ADR-0016
  (tauri crate 2.13.1, @tauri-apps/api 2.13.0, react 19.3.1, vite 8.4.4,
  typescript 6.0.3, node v24.22.1 — all registry-verified 17/12/2026).

Dependency versions (crates.io, verified 17/12/2026): serde 1.0.230,
serde_json 1.0.157, uuid 1.29.3 (v7), rusqlite 0.44.0 (bundled+backup),
sha2 0.11.3, cid 0.11.4, multihash 0.19.5, tempfile 3.27.0 (dev).

## Known issues / limitations

- PDF reader is provisional (pdf.js in webview, ADR-013 not accepted):
  page navigation + progress only, no text layer/search/highlight
  drawing; EPUB not rendered yet. A future PDFium engine would replace
  only the viewer layer.
- Import does not extract metadata or parse documents (ADR-008 worker
  pending); shell-imported titles come from file names. Asset bytes are
  fetched whole into the webview (`read_asset_bytes` as number[]) — fine
  for typical PDFs, streaming/asset-protocol is future work.
- Desktop CI verifies Linux only so far; macOS/Windows shell builds are
  unverified (no fake matrix).
- If registering an imported asset fails after the object was stored, an
  orphan object file may remain in the store (harmless, unreferenced;
  garbage collection belongs to a later milestone).
- `update_work` changes bibliographic fields but not author links.
- The in-memory adapter does not enforce DB foreign keys (service layer
  guards the main paths); SQLite is the correctness reference.
- No `LICENSE` file: licence choice is pending ADR-011.
- GitHub repo created 17/12/2026: `blacknole/p2p-abc` (private until the
  licence ADR-011 is decided). `main` = TASK 001 foundation commit;
  `agente/repository-foundation` and `agente/minimal-local-library` pushed.
- Two-node test topology verified 17/12/2026 (see `docs/NETWORK.md`):
  PC (`100.107.180.79`) ↔ NAS MiNube (`100.98.129.89`) over Tailscale
  (~70 ms via DERP Madrid while on different networks); a demo library
  copied to `/volume1/docker/p2p-abc-test/library-v1` on the NAS verified
  there (SQLite integrity + object hash). NAS has no git/rustc yet.

## Decisions pending (ADR — all currently *Proposed*)

- ADR-008 sandboxing model per platform · ADR-011 licence · ADR-012 rights model.
- ADR-013 PDF engine (pdf.js vs PDFium) · ADR-014 key storage (keychain vs passphrase).
- ADR-006 DHT privacy · ADR-009 replica diversity / anti-Sybil definition.
- Exact dependency versions are chosen per task after registry verification
  (AGENTS.md §5) — none selected yet, by design.

## Next steps

1. Accept or replace ADR-013 (owner decision): the provisional pdf.js
   reader works; PDFium would swap only the viewer layer.
2. EPUB rendering for the reader; TASK 007 remainder (text search in doc,
   highlight drawing tied to annotations).
3. ADR-008 sandbox model → TASK 006 remainder (isolated inspection/extraction).
4. Verify macOS/Windows shell builds in CI.
