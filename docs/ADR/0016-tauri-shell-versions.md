# ADR-0016 — Tauri 2 desktop shell and pinned versions

- **Status:** Accepted
- **Date:** 2026-12-17
- **Related:** handbook §2, §9; TASK 001b; ADR-0002

## Context

TASK 001b requires the Tauri 2 + React + TypeScript desktop shell with a
proven frontend → application-command path (`ping`), with current stable
versions verified first and recorded here.

## Decision

- **Shell:** Tauri 2 (`apps/desktop/src-tauri`, own package excluded from
  the root Cargo workspace) + React 19 + TypeScript strict + Vite.
- **Boundary:** the shell is a thin presentation adapter. It depends only
  on `abc-application` by path; `ping` resolves in
  `abc_application::ping()` (handbook §9). Future commands delegate to
  `abc-library` services; the frontend never touches SQLite/filesystem.
- **Verified versions (registries checked 2026-12-17):**
  - Rust crate `tauri` 2.13.1 (resolved via `version = "2"`; CLI matches)
  - `@tauri-apps/api` 2.13.0, `@tauri-apps/cli` 2.13.1,
    `@tauri-apps/plugin-opener` 2.7.3
  - `react`/`react-dom` 19.3.1, `vite` 8.4.4, `typescript` 6.0.3
  - Node v24.22.1; system: `webkit2gtk-4.1` 2.52.6 (Ubuntu 24.04 dev packages)
  - Generator: `create-tauri-app` 4.7.5 (react-ts template, strict TS)
- Exact frontend versions are locked in `package-lock.json`; Rust versions
  in `apps/desktop/src-tauri/Cargo.lock`.

## Consequences

App starts and answers `ping` behind explicit loading/error UI states.
Linux CI job builds the shell; macOS/Windows jobs remain pending until
verified on those runners. Upgrades go through `cargo update` / `npm
update` with CI as the gate, recorded here when major.
