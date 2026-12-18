# ADR-0013 — PDF engine: pdf.js in the webview

- **Status:** Accepted
- **Date:** 2026-12-18 (decision; originally proposed 2026-12-17)
- **Related:** handbook §13 (risk 2), §28–§34; TASK 007

## Context

The reader needs PDF rendering with navigation, search, bookmarks and
annotations, without script execution or unrestricted filesystem access.
The engine choice changes the security model.

## Decision

**pdf.js inside the Tauri webview** (`pdfjs-dist` 6.5.438 at adoption,
npm-verified), with bytes served by the backend object store. PDFium in
an isolated process is rejected for now: per-platform native binaries,
heavier builds, and annotation fidelity work that pdf.js already covers
(text layer, search, selection highlights). The viewer layer is the
only part a future engine swap would replace.

EPUB renders with epub.js 0.3.93 under the same provisional arrangement;
both are acceptable long-term under this ADR unless a concrete
requirement (performance, accessibility, DRM-free features) forces a
revisit via amendment.

## Consequences

- CI builds the reader on Linux/Windows/macOS with no native PDF deps.
- Document JavaScript is never executed by pdf.js rendering; external
  navigation from documents remains disabled by design.
- Remaining reader work (streaming bytes, drawn highlight rectangles)
  does not depend on the engine choice.
