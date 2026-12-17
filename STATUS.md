# STATUS — P2P Academic & Book Commons

Current task, completed work, known issues and pending decisions.
Handbook: `MASTER_PROJECT_HANDBOOK.md` v1.1.0. Plan: `DEVELOPMENT_TASKS.md`.

## Current task

**TASK 002 — Domain Model** (`abc-domain`): next, not started.
TASK 001 (Repository Foundation) is complete; TASK 001b (Tauri desktop shell)
is deferred until registry/desktop verification is available.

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

## Known issues / limitations

- Crate `lib.rs` files are skeletons with a placeholder smoke test only —
  no domain, storage, library or application functionality exists yet.
- Inter-crate dependencies are intentionally undeclared until code uses them
  (avoids unused dependencies, AGENTS.md §18); wiring lands in TASK 002–004.
- No `LICENSE` file: licence choice is pending ADR-011.
- No git remote yet: repository initialised locally; create the private
  GitHub repo and add `origin` before the first push of `agente/*` branches.
- Tauri shell, frontend, migrations, reader: not started (by design).

## Decisions pending (ADR — all currently *Proposed*)

- ADR-008 sandboxing model per platform · ADR-011 licence · ADR-012 rights model.
- ADR-013 PDF engine (pdf.js vs PDFium) · ADR-014 key storage (keychain vs passphrase).
- ADR-006 DHT privacy · ADR-009 replica diversity / anti-Sybil definition.
- Exact dependency versions are chosen per task after registry verification
  (AGENTS.md §5) — none selected yet, by design.

## Next steps

1. TASK 002 — implement `abc-domain` (entities, typed IDs, identifiers with
   Work-or-Manifestation ownership, validation, serde round-trip tests).
2. TASK 001b — Tauri 2 + React/TS strict shell with a proven `ping` command.
