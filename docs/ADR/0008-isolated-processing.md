# ADR-0008 — Isolated document processing (sandboxing model TBD)

- **Status:** Proposed
- **Date:** 2026-12-17
- **Related:** handbook §13 (risk 1), §24–§26; TASK 006

## Context

Imported PDFs/EPUBs are untrusted and must never run with user privileges:
no network, no general filesystem, bounded memory/time (handbook §24).
The cross-platform mechanism is the hard part.

## Decision (proposed)

Process documents in separate worker processes (`workers/`) with the
minimal privileges each platform allows. The per-platform model — Linux
(seccomp/landlock/namespaces), macOS (sandbox profiles), Windows
(AppContainer/job objects) — must be spelled out and accepted here before
TASK 006 builds any worker.

## Consequences

TASK 006 cannot start its worker until this ADR is accepted with a concrete
minimum model per platform. Until then: format identification by magic
bytes and hashing only, no parsing of untrusted content in-process.
