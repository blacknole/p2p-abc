# ADR-0009 — Preservation model (replica diversity TBD)

- **Status:** Accepted (diversity definition)
- **Date:** 2026-12-18 (decision; originally proposed 2026-12-17)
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

## Evaluation (2026-12-18, status remains Proposed)

Implemented: deterministic `assess()` in `abc-preservation` (scarcity of
verified copies dominates; observations never count as copies; quota
and pin rules; task state machine requires `Storing -> Verified`) and a
network preservation pass that fetches + verifies scarce catalog assets
(real PC↔NAS pass verified 18/12/2026). Proposed operationalisation of
"diversity" for owner acceptance:

- **Independent copy** = verified copy whose holder presents a distinct
  Ed25519 signer key (peer ids / IPs do not count). Two devices sharing
  one identity collapse to one copy, per handbook §20–§23.
- **Observations** decay with a 7-day half-life and only modulate risk
  confidence; they never increment the copy count.
- **Known weakness (accepted explicitly if adopted):** keys are cheap,
  so signer-key diversity is a Sybil-weak signal. Mitigations available
  later: weight copies by signer age, community-collection endorsements
  (M7 signed collections), and long-lived peer history.
- **Thresholds (current engine):** preserve when verified copies <= 2
  (or pinned), monitor at risk >= 3.0, ignore otherwise; quota always
  gates fetching.

## Decision (accepted 2026-12-18)

Adopt the evaluation's definition: independent copies are counted by
distinct Ed25519 signer keys; observations carry a 7-day half-life
decay and never count as copies. The deterministic `assess()` engine
and thresholds (preserve at <=2 copies or pinned, monitor at risk
>= 3.0, quota-gated fetching) are the accepted v1 behaviour. The
Sybil weakness (cheap keys) is accepted explicitly; integrity never
depends on these estimates because bytes are always verified.
