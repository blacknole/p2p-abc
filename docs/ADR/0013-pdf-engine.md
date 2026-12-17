# ADR-0013 — PDF engine (reader) — OPEN

- **Status:** Proposed
- **Date:** 2026-12-17
- **Related:** handbook §13 (risk 2), §28–§34; TASK 007

## Context

The reader needs PDF rendering with navigation, search, bookmarks and
annotations, without script execution or unrestricted filesystem access.
The engine choice changes the security model.

## Decision (proposed)

**Undecided:** pdf.js inside the webview vs PDFium in an isolated process
(possibly hybrid per platform). Criteria: sandboxability (ADR-008),
annotation fidelity, offline behaviour, maintenance health.

## Consequences

TASK 007's engine work waits for acceptance here. EPUB rendering still
needs its own no-scripts/no-external-navigation constraints regardless.
