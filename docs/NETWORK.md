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

## Test topology (verified 2026-12-17)

Two-node testing uses this PC and the NAS MiNube as the second node,
reachable both on the home LAN and from other networks via Tailscale:

| Node | LAN (home) | Tailscale |
|---|---|---|
| PC (`david-system-product-name`) | — | `100.107.180.79` |
| NAS MiNube (DS423+) | `192.168.1.205` (`minube.local`) | `100.98.129.89` |

Verified from different networks: `tailscale ping` both ways answered
(via DERP Madrid, ~70 ms), SSH to the NAS works over its Tailscale IP,
and a demo library copied to `/volume1/docker/p2p-abc-test/library-v1`
passed SQLite integrity + object-hash verification on the NAS.

For Milestone 4 tests, the NAS Tailscale IP will be used as a **manual
test bootstrap peer** entered by the tester — a harness choice, never a
hardcoded production bootstrap address (AGENTS.md §11).

**Real two-machine transfer verified 2026-12-18:** a musl-static
`node_demo` binary (PC-built, 16 MB) ran on the NAS
(`/volume1/docker/p2p-abc-test/node_demo`, peer
`12D3KooWBJiUTMLpLjUbDmh7Ln54cZ5TofZ9JKUfahcx3CR5WqmK`, listening on
`0.0.0.0:4001`) from different networks; the PC node connected via
`100.98.129.89`, queried the catalog, fetched CID
`bafkreihk333…` and verified CID+blocks before storage (receiver DB:
work `(recibido) …`, consent 0, object `verified`, 1 content block).
Both nodes were stopped after the test; NAS data remains under
`/volume1/docker/p2p-abc-test/node-nas`. The NAS has no git/rustc;
the static-binary route avoids needing them there.

**Preservation pass verified 2026-12-18:** with the same NAS node
seeding, a fresh PC node ran `--preservation`: catalog showed the asset
as `observed`, the M6 assessment decided Preserve (0 verified copies),
and the PC fetched + verified it (preserved=[CID], 1 block persisted).
A zero-quota node in the in-process test skips without fetching.
Discovery beyond manual bootstrap/mDNS (Kad) awaits the ADR-006
privacy decision — see the evaluation appended to that ADR.
