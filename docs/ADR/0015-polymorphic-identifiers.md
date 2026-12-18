# ADR-0015 — Polymorphic bibliographic identifiers

- **Status:** Accepted (implemented; see STATUS.md)
- **Date:** 2026-12-17
- **Related:** handbook corrections C1, §12; TASK 002, TASK 003

## Context

v1.0.0 hung all identifiers from `works` with global uniqueness, which
broke reality: an ISBN identifies an edition (Manifestation), two editions
of one work legitimately hold different ISBNs, and two works can carry the
same erroneous DOI on record.

## Decision (proposed)

An identifier belongs to exactly one owner — a Work **or** a Manifestation
(DB `CHECK` + per-owner partial unique indexes). Values are stored
normalised (ISBN-13 without hyphens, DOI lowercased). Global coincidences
surface as duplicate *candidates* for human review, never auto-merges.

## Consequences

TASK 002 models `IdentifierOwner`; TASK 003 enforces it in SQL and tests
both-editions and both/neither-owner rejection cases.
