# P2P Academic & Book Commons (P2P ABC)

An open-source, local-first, peer-to-peer digital library and distributed
preservation platform for books, papers, journals, theses and documents.

Every installation is an autonomous library that works **fully offline**.
Networking, distributed catalog, preservation and private sync are optional
layers added only after the local foundation passes its acceptance tests
(handbook §35–§42, AGENTS.md §20).

> **Status:** Milestones 1–8 cores merged (PRs #1–#34): offline-first
> library (SQLite + FTS5, CIDv1 store, PDF/EPUB import + reader with
> annotations), libp2p networking (mDNS/tracker/DHT discovery, verified
> transfer, preservation engine), encrypted device sync — with a Tauri
> desktop shell (Linux verified; Windows CI-green). Try it:
> `cargo test --workspace` or launch the desktop app from `apps/desktop`.
> See `STATUS.md` for details, verified topologies and open limitations.

## Principles (handbook §2–§3)

- Local-first, no mandatory central backend, no mandatory cloud account.
- Rust core · Tauri 2 + React + TypeScript desktop · SQLite + FTS5 · rust-libp2p.
- Content-addressed storage: SHA-256, CIDv1 (raw, sha2-256). A hash proves
  integrity, never bibliographic authenticity.
- Work ≠ Manifestation ≠ Digital asset ≠ Content block. Identifiers belong to
  a Work **or** a Manifestation, never both (ADR-015). Editions are never
  auto-merged because titles look similar.
- Free circulation by owner policy (ADR-012 addendum 18/12/2026):
  distribution consent is presumed always and the network does not gate
  announcement/serving on rights declarations — scientific information
  is meant to flow freely between nodes; no telemetry, no blockchain,
  no financial incentives, no mandatory accounts or central servers.

## Repository layout

| Path | What is there |
|---|---|
| `crates/abc-domain` | Domain model (TASK 002). No SQLite/Tauri/libp2p/filesystem deps. |
| `crates/abc-storage` | Content-addressed object store + persistence adapters (TASK 003/006). |
| `crates/abc-library` | Local library services (TASK 004). |
| `crates/abc-application` | Use cases, commands, ports (traits) (TASK 003/004). |
| `database/migrations/` | Numbered SQLite migrations (start in TASK 003). |
| `docs/` | PRODUCT, ARCHITECTURE, DATABASE, NETWORK, PRESERVATION, DOCUMENT_PROCESSING, SYNC, UX, ROADMAP, ADR/. |
| `apps/desktop/` | Tauri 2 + React shell — desktop app (TASK 001b, done). |
| `workers/`, `protocols/`, `tests/` | Created at their milestones (see handbook §8/§10). |

Crates for later milestones (`abc-network`, `abc-protocol`, `abc-preservation`,
`abc-identity`, `abc-sync`, `abc-document`, `abc-metadata`, `abc-search`) are
deliberately **not** created yet: no speculative abstractions (AGENTS.md §18).

## Build & test (Rust workspace only, for now)

Requires a Rust toolchain; `rust-toolchain.toml` pins the channel and
components, so plain `cargo` picks them up automatically:

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Documentation map

- `MASTER_PROJECT_HANDBOOK.md` (v1.1.0) — functional/architectural source of truth.
- `AGENTS.md` — permanent instructions for development agents.
- `DEVELOPMENT_TASKS.md` — ordered tasks for Milestones 0–1.
- `STATUS.md` — current task, completed work, known issues, pending decisions.
- `docs/ARCHITECTURE.md`, `docs/DATABASE.md` — layers, dependency rules, data model.
- `docs/ADR/` — ADR-001…ADR-015, all *Proposed* (none accepted yet).

If code and handbook ever disagree, stop and report — do not silently change either.
