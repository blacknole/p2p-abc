# ADR-0003 — SQLite (+ FTS5) as the local database

- **Status:** Accepted (implemented; see STATUS.md)
- **Date:** 2026-12-17
- **Related:** handbook §2, §11–§12; TASK 003, TASK 005

## Context

Local metadata needs an embedded, zero-admin store with transactional
integrity, full-text search and single-file portability/backup.

## Decision (proposed)

SQLite with `PRAGMA foreign_keys=ON`, WAL where suitable, numbered
migrations, and FTS5 for offline catalog search. Documents themselves are
never stored in SQLite — only references to the object store.

## Consequences

Schema per handbook §12 (v1.1.0 corrections included). Migration tests are
mandatory; FTS index must be rebuildable from base tables.
