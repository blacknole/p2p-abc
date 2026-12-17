# ADR-0009 — Preservation model (replica diversity TBD)

- **Status:** Proposed
- **Date:** 2026-12-17
- **Related:** handbook §13 (risk 5), Part VI; Milestone 6

## Context

Preservation decisions need an operational definition of "estimated node
diversity": copies held by correlated nodes (e.g. two devices of one
identity) must not count as independent replicas.

## Decision (proposed)

Deterministic, explainable engine (no AI initially): verified copies only
count; announcements and reservations never count; every decision records
its reasons. The concrete diversity metric (identity/independence notion,
observation decay, Sybil resistance) is specified here before Milestone 6.

## Consequences

Until accepted, no code may claim a document is "preserved" — states stay
at proposed/queued/verifying. Pin respect and quotas are non-negotiable.
