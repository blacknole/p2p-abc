# ADR-0012 — Document rights model

- **Status:** Accepted (implemented; see STATUS.md)
- **Date:** 2026-12-17
- **Related:** handbook §12, §27; TASK 002–006

## Context

Importing a file privately is legally and technically different from
distributing it. The system must never infer permission from possession.

## Decision (proposed)

`rights_status ∈ {private, public_domain, open_license,
authorized_distribution, unknown, restricted}` per Manifestation, plus
explicit per-asset `distribution_consent`. Publishing/announcing requires
consent **and** a permitting status; `unknown` never permits. The system
records user/source declarations — it does not determine licences.

## Consequences

Defaults stay `unknown`/`0`. Any future distribution feature must check
both gates; provenance of the declaration is preserved.
