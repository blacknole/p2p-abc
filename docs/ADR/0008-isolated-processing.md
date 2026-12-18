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

## Implementation note (2026-12-18, status remains Proposed)

A first worker exists: `workers/pdf-inspector` (separate binary process,
lopdf for PDF / zip+OPF scan for EPUB). It reads one document from stdin,
writes metadata JSON to stdout, has no network code and no filesystem
access; the parent (`abc-library`) enforces a 10 s timeout, the 100 MiB
import limit applies before spawning, and any worker failure degrades to
filename fallback without rejecting the import. Remaining ADR scope:
per-platform sandbox hardening (seccomp/landlock, macOS profiles,
Windows AppContainer) and worker-based normalization/rebuild.
