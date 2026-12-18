# ADR-0002 — Rust as the core language

- **Status:** Accepted (implemented; see STATUS.md)
- **Date:** 2026-12-17
- **Related:** handbook §2; AGENTS.md §5, §12

## Context

Core logic (domain, storage, future P2P/crypto) needs memory safety, strong
typing and performance without garbage-collection, across desktop platforms.

## Decision (proposed)

Rust core for all backend crates; `#![forbid(unsafe_code)]` workspace-wide
unless a later ADR justifies an exception. Desktop presentation is Tauri 2.

## Consequences

Toolchain pinned in `rust-toolchain.toml`; fmt/clippy/test gate every change.
Unsafe code requires an explicit ADR.
