# ADR-0011 — Project licence: AGPL-3.0-only

- **Status:** Accepted
- **Date:** 2026-12-18 (decision; originally proposed 2026-12-17)
- **Related:** handbook §2, §13 (risk 7); STATUS.md

## Context

The project is fully open source by design: anyone may use, study,
share and modify it freely — but nobody may enclose it (sell proprietary
derivatives or offer it as a closed network service) without giving the
source back under the same terms. That "commons can't be privatised"
property is the owner's stated requirement.

## Decision

**GNU AGPL v3 (AGPL-3.0-only)** for all code and documentation:

- `LICENSE` at the repository root carries the official GNU text.
- Every crate declares `license.workspace = true`
  (`license = "AGPL-3.0-only"` in the workspace); the Tauri shell and
  the npm package declare it directly.
- The GitHub repository is public under these terms.

Note on wording: AGPL still permits charging for copies/services when
the copyleft obligations are met. A literal "no selling at all" rule
would not be open source; AGPL is the standard open-source licence
that prevents proprietary enclosure, which is the owner's intent.
Relicensing later (e.g. to AGPL-3.0-or-later) remains possible while
all contributors agree.

## Consequences

External contributions can be accepted under AGPL-3.0-only. Anyone
distributing modified versions or running modified versions over a
network must make the corresponding source available. This unblocks
public distribution.
