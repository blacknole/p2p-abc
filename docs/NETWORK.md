# NETWORK

Summary of handbook Part V (§14–§19). **Not implemented**: networking starts
only after the local foundation (Milestones 0–1) passes acceptance
(AGENTS.md §20). No `abc-network`/`abc-protocol` crate exists yet.

## Protocols (§14)

| Protocol | Identifier |
|---|---|
| Identity | `/abc/identity/1.0.0` |
| Catalog | `/abc/catalog/1.0.0` |
| Transfer | `/abc/transfer/1.0.0` |
| Preservation | `/abc/preservation/1.0.0` |
| Collections | `/abc/collections/1.0.0` |
| Sync | `/abc/sync/1.0.0` |

## Rules (§15, AGENTS.md §11)

- Every message: version, type, typed payload, size limits, field validation,
  expiry where relevant, signature where required. Schemas in CDDL under `protocols/`.
- Never expose reading history or private library contents; never trust peer
  metadata; validate everything; handle disconnections.
- An announcement is **not** proof of a copy; nothing enters permanent storage
  before integrity verification. No mandatory endpoint, no hardcoded
  production bootstrap addresses.
- Distributed catalog states: `unknown, announced, observed, available,
  partial, unavailable, expired` — always with observation timestamps.

Open risks requiring ADRs before implementation: DHT privacy (ADR-006).
