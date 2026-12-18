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

## Addendum (2026-12-18) — owner decision: free distribution

**Explicit owner decision superseding the gates above:** the purpose
of P2P ABC is free circulation of scientific information for everyone.
Distribution consent is therefore **presumed always `true`** (set on
import, on receiving a copy from the network, and on normalization),
and the network layer (catalog announcement, Kad providing, transfer
serving) **does not gate** on `distribution_consent` or on
`rights_status`. The `rights_status` declaration is retained purely
as provenance/policy metadata; `RightsStatus::permits_distribution`
and `DigitalAsset::can_distribute` remain as historical
classification helpers and are no longer consulted by `abc-network`.

Consequences accepted by the owner: every held asset is announced
and served to any peer; received/preserved copies are themselves
distributable (replicas help availability). Legal responsibility for
each distributed copy rests with the distributor. Note: this
**diverges from handbook §27** by explicit owner approval (AGENTS.md
§3 path: owner decision + this ADR); the handbook text is left
unchanged and this addendum is the governing record.
