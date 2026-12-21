# STATUS — P2P Academic & Book Commons

Current task, completed work, known issues and pending decisions.
Handbook: `MASTER_PROJECT_HANDBOOK.md` v1.1.0. Plan: `DEVELOPMENT_TASKS.md`.

## Current task

**Milestones 1–8 cores done and merged to `main` (PRs #1–#7);
Milestone 2 (reader) remainder done.** All owner decisions are
recorded (AGPL-3.0, pdf.js, keychain custody, restricted Kad,
signer-key diversity). Remaining: M9 mobile (deferred).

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

- [x] **Reader remainder — drawn highlights, EPUB TOC/search**
  (18/12/2026): `add_annotation` now carries a validated `anchor_data`
  (PDF page-relative rects `{v:1,kind:"pdf-rects"}` or EPUB CFI ranges
  `{v:1,kind:"epub-cfi"}`, rejected if malformed/out of range —
  abc-library tests). The PDF reader reports text-layer selections with
  rects and draws stored highlights as overlays on the current page;
  the EPUB reader reports epub.js `selected` CFI ranges, draws them
  with `rendition.annotations.highlight`, navigates via the book TOC
  (`loaded.navigation`) and searches the spine (capped at 100 hits,
  click-to-jump). Frontend strict build + shell smoke launch verified.

- [x] **Auto-sync on connect** (18/12/2026, local branch): opt-in
  `NodeConfig.auto_sync_on_connect` (shell `P2P_ABC_AUTO_SYNC=1`,
  demo `--auto-sync`) pushes a signed bundle on `ConnectionEstablished`
  to peers whose Ed25519 key (recovered from the inline-multihash peer
  id) is in the local trusted registry, with a 30 s per-peer cooldown.
  Integration test: paired B receives A's work with no manual push;
  unpaired C receives nothing.

- [x] **Multi-node Kad campaign + republication** (18/12/2026, local
  branch): optional `kad_republish_interval_secs` ticker re-provides
  local CIDs and re-bootstraps the routing table; Identify
  `Received` events now feed listen addresses into `kad.add_address`
  (inbound connections arrive from ephemeral ports — without this,
  peers discovered through an intermediate node cannot be dialed).
  In-process 3-node test: A provider ↔ B intermediate ↔ C seeker
  (C bootstraps only from B, never dials A directly) discovers A via
  DHT in ~7 s. Preservation coordination boundary documented in
  `docs/NETWORK.md`: non-consented preserved copies are not announced.

- [x] **PDF Rebuild/Normalize** (18/12/2026, local branch): worker
  `--normalize` mode (lopdf parse → compress → re-serialize, panics
  contained, no partial output on failure); `normalize_pdf_asset`
  validates by independent re-inspection (same page count) and
  registers a new `Processed` asset (new CID, consent reset,
  `original_hash` = earliest original) leaving the source recoverable;
  idempotent via `original_hash` dedupe. Shell button “Normalizar
  PDF”. Worker + service tests included.

- [x] **ADR-008 baseline hardening v2** (18/12/2026, local stacked
  branch): worker spawn now uses an empty environment (except
  `SYSTEMROOT` on Windows), temp-dir CWD, concurrently drained stdout
  with per-mode output caps (fixes a >64 KiB pipe-buffer deadlock in
  normalize — regression-tested with a ~190 KiB incompressible PDF);
  the worker enforces its own 128 MiB input/output ceilings.
  Syscall-level sandboxing (seccomp/landlock/AppContainer) remains
  future ADR scope (needs `unsafe`-forbidden mechanisms by design).

- [x] **Free-distribution policy (owner decision, ADR-012 addendum)**
  (18/12/2026, local stacked branch): distribution consent is presumed
  `true` on import/receive/normalize, and announcement, Kad providing
  and transfer serving no longer gate on consent or `rights_status`
  (rights kept as provenance). The previously-refused private-rights
  asset is now announced and fetched (test rewritten accordingly);
  handbook §27 divergence recorded in the ADR, handbook untouched.

- [x] **Simple flow: manual download from title-search hits; platform
  priority** (19/12/2026, local stacked branch): search hits now carry
  a «Descargar» button (`download_network_hit` →
  `fetch_asset_with_title`, received work keeps the announced title);
  UI clarified («Buscar en mi biblioteca», «Mi biblioteca» heading,
  preservation/DHT under an «Avanzado» disclosure, devices/sync
  labelled advanced). Automatic preservation of scarce documents is
  deferred by the owner (backend retained). CI matrices drop macOS:
  Linux primary, Windows secondary, macOS later (owner decision).

- [x] **Connect codes for first contact (`P2P-XXXX-…`)** (21/12/2026):
  `abc_network::encode_connect_code` / `decode_connect_code` /
  `parse_node_address` (binary multiaddr + CRC-16 checksum, base32
  grouped in fours; encoding, not encryption — addresses are public
  rendezvous data, the checksum catches transcription errors). The
  shell connect field, `bootstrap.txt` loading and `node_demo
  --connect` accept a code or a full address (canonical multiaddr
  is persisted); the shell shows its own code in Avanzado and now
  listens on fixed port 4001 with ephemeral fallback. Verified with
  three local processes: a searcher knowing only the relay's code
  discovered the seeder via the tracker and downloaded; a mistyped
  code is rejected by checksum.

- [x] **Docker stress test 40+40 + discovery robustness fixes**
  (21/12/2026, local branch): all-in-Docker run (1 relay/tracker +
  40 seeders + 40 seekers knowing only the relay's connect code;
  image `FROM scratch` + musl `node_demo`). Baseline: 16/40
  downloads (16 zero-hit start races, 8 fetch panics). Fixes from
  the findings: `search_by_title` waits ≤15 s for the first peer;
  whole-fetch retries ×3 with pauses; tracker registrations
  throttled to 30 s; republish/bootstrap tick defaults to 60 s
  (retries transiently failed first dials, refreshes tracker
  entries inside their TTL); transfer refusals retry the next peer
  like connection failures. Final run: **40/40 downloaded, 0
  zero-hits, 0 panics** (avg 25.8 peers reached per seeker,
  ~7.9 MB RAM per container at peak snapshot, ~450 MB total).

- [x] **Big Docker stress test (80 seeders × 2,250 files + 70 seekers)**
  (21/12/2026): 240 unique PDFs (~25 KB–321 KB) distributed scarce
  (30 docs ×1 seeder), few (60 ×2), common (150 ×14); seekers knew
  only the relay connect code. Five iterations, each fix diagnosed
  from logs: best run 61/70 downloads with 0 panics (common titles
  40/40; last run scarce 25/30, preservation 5/6 nodes × 27
  preserved copies). Residual misses are tail latency under
  deliberate CPU saturation (150+ processes on 6 cores), not
  protocol errors (tracker answered hits=1/14 in ~97% of queries).
  Harness + seeded libraries kept in /tmp/opencode/stress-big2/.

Dependency versions (crates.io, verified 17/12/2026): serde 1.0.230,
serde_json 1.0.157, uuid 1.29.3 (v7), rusqlite 0.44.0 (bundled+backup),
sha2 0.11.3, cid 0.11.4, multihash 0.19.5, tempfile 3.27.0 (dev).

## Known issues / limitations

- Reader engines are pdf.js + epub.js in the webview (ADR-013
  Accepted): asset bytes prefer the Tauri asset protocol (scoped to
  the objects store) with whole-file invoke fallback; highlights are
  drawn — PDF page-relative rects and EPUB CFI ranges stored in
  `anchor_data` (validated server-side) and rendered as overlays /
  epub.js highlights. EPUB layout is epub.js defaults.
- Metadata extraction is basic (PDF Info dict / EPUB OPF dc fields via
  the isolated worker); shell imports leave title empty so extraction
  wins, falling back to the file stem. Per-platform sandbox hardening
  (ADR-008) is not implemented; PDF normalization exists as an
  explicit action (not automatic on import).
- Desktop CI matrix verified green on Ubuntu/Windows/macOS runners
  (18/12/2026, run 50260386310); only Node-20 deprecation warnings on
  the pinned actions remain.
- CBOR is canonical (RFC 8949 §4.2) for signed manifests and protocol
  messages; CDDL schemas live in `protocols/`. Restricted Kad
  (ADR-006 Accepted) is implemented: CID-only provider records,
  server mode, 10 s lookup cooldown, verified against the NAS.
  Identity custody (ADR-014 Accepted): OS keychain primary with
  age-file fallback; decryption accepts scrypt logN up to 22 because
  age's calibration can otherwise reject our own files encrypted under
  different machine load (found by the desktop smoke launch, 18/12/2026).
- Orphan object files (import stored bytes but DB registration failed)
  are reclaimed by the manual GC sweep (`gc_orphans` service + shell
  button); the in-memory adapter does not enforce DB foreign keys
  (service layer guards the main paths); SQLite is the correctness
  reference.
- Licence decided (AGPL-3.0-only, ADR-011 Accepted, `LICENSE` in repo).
  The GitHub repository was made **public by explicit owner order
  18/12/2026** (resolving $0 Actions budgets that blocked CI on the
  private repo; public standard runners are free). `main` contains
  everything through PR #7 (autosync + Kad multi-node + PDF normalize;
  real PC↔NAS re-verification of all three passed 18/12/2026, see
  `docs/NETWORK.md`); `agente/*` branches remain as history.
- Two-node test topology verified 17-18/12/2026 (see `docs/NETWORK.md`):
  PC (`100.107.180.79`) ↔ NAS MiNube (`100.98.129.89`) over Tailscale
  (~70 ms via DERP Madrid while on different networks); demo library,
  real transfers, preservation pass and DHT lookup all verified
  cross-machine. NAS has no git/rustc; nodes run there as musl-static
  binaries.

## Decisions pending

- ADR-008 syscall-level sandboxing (process-isolation + limits
  baseline implemented and accepted by owner deferral 18/12/2026;
  seccomp/landlock/AppContainer are future work).
- All other ADRs are Accepted: 001–007, 009–016 (008 remains Proposed
  only for the hardening roadmap).

## Next steps

1. M9 mobile when the owner un-defers it.
2. ADR-008 syscall-level sandboxing when scheduled by the owner.
