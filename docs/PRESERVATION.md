# PRESERVATION

Summary of handbook Part VI (§20–§23) and ADR-009. **Milestone 6** — not
implemented; no preservation crate exists yet.

## Goal

Assign voluntary storage to documents whose estimated availability is
insufficient, combining automatic risk, community priorities and personal
preferences — deterministically and explainably (no AI in the initial engine).

## Hard rules (AGENTS.md §13)

- Never auto-evict pinned content; respect quotas and size limits.
- Announcement ≠ replica. Reservation ≠ replica. A receipt must link to an
  actual integrity verification.
- Two devices of one identity/installation are **not** independent replicas.
- Every decision records its reasons; contribution can be disabled;
  disconnections are never penalised; no economic obligations.
- Never claim permanent preservation.

## States (§19)

`proposed, queued, accepted, storing, verified, expired, released, failed`.

## Pending definitions

ADR-009 must operationalise "estimated node diversity" (anti-Sybil) before
the engine is built.
