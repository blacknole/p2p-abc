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
filename fallback without rejecting the import. Worker-based
normalization/rebuild (`--normalize`) is implemented.

**Baseline hardening v2 (2026-12-18, no `unsafe`, all platforms):** the
parent spawns the worker with an empty environment (except `SYSTEMROOT`
on Windows), CWD = OS temp dir, stdin/stdout piped and stdout drained
concurrently with an output cap (1 MiB inspection / 100 MiB normalize —
the concurrent drain also fixes a pipe-buffer deadlock for large
normalized outputs), plus the existing 10 s kill-on-timeout. The worker
itself enforces a 128 MiB input ceiling and output ceiling,
independently of the parent. Remaining ADR scope: true syscall-level
sandboxing per platform (seccomp/landlock on Linux, sandbox profiles on
macOS, AppContainer/job objects on Windows) and privilege dropping —
those need platform mechanisms/`unsafe` that the workspace currently
forbids, so they stay future work under this ADR. The worker still runs
as the invoking user; process isolation + the limits above are the
accepted interim baseline (owner deferral, 18/12/2026).
