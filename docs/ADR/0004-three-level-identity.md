# ADR-0004 — Three-level document identity

- **Status:** Accepted (implemented; see STATUS.md)
- **Date:** 2026-12-17
- **Related:** handbook §7 (F-002), §12; TASK 002

## Context

"Book vs edition vs file" conflation breaks bibliographic correctness:
several editions per work, several files per edition, fuzzy title matching
must never merge versions automatically.

## Decision (proposed)

Model Work, Manifestation and DigitalAsset as separate entities (content
blocks below them from Milestone 3). Bibliographic similarity only produces
duplicate *candidates* for human review; merging is an explicit, audited,
reversible act (`work_merges`).

## Consequences

Strongly typed IDs per level; no merge-by-title anywhere; dedup uses
normalised identifiers + CID + human review (handbook §13).
