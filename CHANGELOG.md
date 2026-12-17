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

### Deferred

- TASK 001b: Tauri 2 + React/TypeScript desktop shell (`apps/desktop/`).
