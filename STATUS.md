# STATUS — P2P Academic & Book Commons

Current task, completed work, known issues and pending decisions.
Handbook: `MASTER_PROJECT_HANDBOOK.md` v1.1.0. Plan: `DEVELOPMENT_TASKS.md`.

## Current task

**Milestones 1–3 done locally; Milestone 2 (reader) substantially done.**
M3 landed 18/12/2026: signed manifests (Ed25519+CBOR), 1 MiB content
blocks persisted (migration 0004), verification sweeps. Next milestone:
M4 P2P foundation (libp2p) — needs ADR-006 privacy + ADR-014 key custody
decisions first.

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
- [x] **TASK 006 remainder — isolated inspection** (18/12/2026):
  `workers/pdf-inspector` binary (lopdf Info dict / EPUB OPF) spawned by
  the import service with a 10 s timeout; fills missing title/author,
  filename fallback on any failure; malformed-garbage import test passes.
  Per-platform sandbox hardening (seccomp/landlock/AppContainer) remains
  ADR-008 scope.
- [x] **TASK 007 reader growth (M1/M2)** (18/12/2026): PDF text layer +
  in-document search, selection→highlight annotations, EPUB rendering
  (epub.js 0.3.93) with CFI progress restore. Provisional engines;
  ADR-013 remains *Proposed*.
- [x] **TASK 008 — Export and Backup** (17–18/12/2026): per-work JSON
  export + re-import, BibTeX/RIS, annotation JSON export, SQLite online
  backup/restore and age-passphrase encrypted backup (wrong passphrase
  rejected in tests).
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

- [x] **Milestone 3 — manifests, blocks, sweeps** (18/12/2026): new
  `abc-metadata` crate (1 MiB chunking, CBOR manifests, Ed25519
  sign/verify with tamper tests); migration `0004_content_blocks`;
  `content_blocks`/`list_storage_objects` ports in both adapters;
  `LocalIdentity` in abc-storage (seed only age-encrypted at rest);
  `verification_sweep` service (verified/failed/missing lifecycle
  tested incl. tamper + deletion). Versions verified 18/12/2026:
  ed25519-dalek 3.0.0, ciborium 0.2.2 (+ lopdf 0.48.0, zip 9.10.0,
  age 0.13.0 from the previous block).

- [x] **Milestones 4–5 — P2P foundation + distributed catalog** (18/12/2026):
  new `abc-protocol` (versioned CBOR catalog/transfer messages, size
  limits) and `abc-network` (libp2p node; identity derived from the local
  Ed25519 identity; announce-on-connect, catalog query with TTL records
  and §17 state derivation, verified transfer gating on
  consent+rights). Two-node in-process test: discover → query → fetch →
  verify → store → restart-recover; non-distributable assets refused.
  Real PC↔NAS transfer over Tailscale **verified 18/12/2026**: musl
  static demo binary on the NAS seeded a public-domain asset; the PC
  node connected via `100.98.129.89`, queried, fetched and verified it
  (receiver persists manifest blocks; nodes stopped after the test).
  Details in `docs/NETWORK.md`.
- [x] **Milestone 6 — preservation engine + execution** (18/12/2026): new
  `abc-preservation` crate — deterministic explainable risk assessment
  (verified independent copies only; announcements/reservations never
  count, quota + pin rules) and the task state machine
  (`Accepted` never transitions directly to `Verified`). The network
  preservation pass fetches scarce catalog assets under quota/consent
  gates with verification; **real PC↔NAS pass verified 18/12/2026**
  (considered=1, preserved=[demo CID]), plus an autopass interval mode
  tested end-to-end. ADR-009 diversity definition **Accepted** by the
  owner 18/12/2026 (signer-key counting, 7-day observation decay).
- [x] **Milestone 7 — signed community collections (core)** (18/12/2026):
  `CollectionEnvelope` sign/verify in abc-metadata; library export of a
  signed collection (asset CIDs) and verified local import on another
  instance (unknown CIDs skipped+counted, tamper rejected).
- [x] **Milestone 8 — private sync (v2 + live)** (18/12/2026): signed
  age-encrypted sync bundles (Ed25519 signature over payload; import
  verifies signature + paired-signer trust, last-write-wins by
  `updated_at`; metadata only, bytes via M4 transfer), device registry
  (pair/revoke/trusted pubkeys persisted in `devices.json`), live
  push protocol `/abc/sync/1.0.0` between paired devices (tested:
  paired accepted, unpaired refused), and the desktop shell embeds the
  P2P node (bootstrap/quota/sync passphrase via env) with
  device/preservation/sync UI. Manifest encoding is version 2
  (canonical CBOR; v1 envelopes rejected — pre-release skew guard,
  found via a real stale-binary NAS test). Restricted Kad (ADR-006
  Accepted) verified cross-machine: DHT lookup found the NAS provider
  over Tailscale, then fetched the asset.

Dependency versions (crates.io, verified 17/12/2026): serde 1.0.230,
serde_json 1.0.157, uuid 1.29.3 (v7), rusqlite 0.44.0 (bundled+backup),
sha2 0.11.3, cid 0.11.4, multihash 0.19.5, tempfile 3.27.0 (dev).

## Known issues / limitations

- Reader engines are pdf.js + epub.js in the webview (ADR-013
  Accepted): asset bytes prefer the Tauri asset protocol (scoped to
  the objects store) with whole-file invoke fallback; highlights are
  selection-text annotations (no drawn rectangles yet), EPUB layout is
  epub.js defaults.
- Metadata extraction is basic (PDF Info dict / EPUB OPF dc fields via
  the isolated worker); shell imports leave title empty so extraction
  wins, falling back to the file stem. Per-platform sandbox hardening
  (ADR-008) and document normalization/rebuild are not implemented.
- Desktop CI matrix verified green on Ubuntu/Windows/macOS runners
  (18/12/2026, run 50260386310); only Node-20 deprecation warnings on
  the pinned actions remain.
- Manifest CBOR is canonical (RFC 8949 §4.2 core deterministic, tested)
  and CDDL schemas live in `protocols/`; protocol (catalog/transfer)
  messages still use struct-order encoding pending the same treatment.
  Identity passphrase custody is the interim age-file (ADR-014 pending
  keychain decision); decryption accepts scrypt logN up to 22 because
  age's calibration can otherwise reject our own files encrypted under
  different machine load (found by the desktop smoke launch, 18/12/2026).
  DHT/Kad discovery deliberately not implemented:
  ADR-006 privacy design (DHT queries leak interests) must come first;
  manual bootstrap + mDNS cover the verified two-node flows.
- If registering an imported asset fails after the object was stored, an
  orphan object file may remain in the store (harmless, unreferenced;
  garbage collection belongs to a later milestone).
- `update_work` changes bibliographic fields but not author links.
- The in-memory adapter does not enforce DB foreign keys (service layer
  guards the main paths); SQLite is the correctness reference.
- Licence decided (AGPL-3.0-only, ADR-011 Accepted, `LICENSE` in repo)
  but the GitHub repository stays **private until the owner says
  publish** — do not flip visibility without that order.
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

1. Accept or replace ADR-013 (owner decision); accept ADR-008's
   implemented process-isolation baseline and schedule sandbox hardening.
2. Milestone 4 (when approved): `abc-protocol` (CBOR schemas) +
   `abc-network` (libp2p) two-node transfer PC↔NAS over Tailscale —
   needs ADR-006 (DHT privacy) design work first.
3. Verify macOS/Windows shell builds in CI; stream asset bytes to the
   reader instead of whole-file fetch.
