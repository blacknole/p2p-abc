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

## Implementation note (2026-12-17, status remains Proposed)

A provisional TASK 007 viewer was built with **pdf.js** (`pdfjs-dist`
6.5.438, npm-verified): pages render in the webview from bytes served by
the backend (`read_asset_bytes`), with a text layer (selectable text),
in-document search, selection-to-highlight annotations and page
navigation wired to reading progress. EPUB renders provisionally with
epub.js 0.3.93 (CFI-based progress). This does not accept this ADR: if
the owner chooses PDFium (or a hybrid), only the viewer layer changes —
the service layer, progress and annotation model are engine-independent.
