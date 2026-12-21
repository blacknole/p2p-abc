# NETWORK

Summary of handbook Part V (§14–§19). Implemented in `abc-network` /
`abc-protocol` (Milestones 4–6, 8): libp2p node with manual bootstrap +
mDNS + identify, catalog announce/query, verified transfer, live sync,
preservation passes and restricted Kad (ADR-006 Accepted).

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
Restricted Kad (ADR-006) is implemented: CID-only provider records in
server mode with a per-CID lookup cooldown. **Three-node campaign
verified 2026-12-18 (in-process):** provider A ↔ intermediate B ↔
seeker C, where C bootstraps only from B (never dials A directly) and
still discovers A as provider — this required feeding the Kad routing
table with listen addresses learned via Identify (inbound connections
arrive from ephemeral ports). Provider records are republished on an
optional interval (`kad_republish_interval_secs` /
`P2P_ABC_KAD_REPUBLISH_SECS`) plus at startup and on each new
connection. **Update (ADR-012 addendum, 18/12/2026):** by explicit
owner decision there are no distribution gates — every held asset is
announced/provided/served regardless of consent or rights declaration,
and received/preserved copies are themselves distributable.

**Post-PR#7 real PC↔NAS re-verification 2026-12-18** (release musl
`node_demo2` on NAS `/volume1/docker/p2p-abc-test/`, fresh data dirs,
Tailscale/DERP): (1) catalog query + verified fetch from NAS
(consent 0); (2) DHT lookup from a fresh PC node bootstrapping only
the NAS returned exactly the NAS peer as provider of the demo CID;
(3) **live auto-sync**: with mutual `devices.json` pairing (seed keys
derived from the Ed25519 peer ids) and `P2P_ABC_AUTO_SYNC` on both
sides, the fresh PC received the demo work metadata on connect —
title present, 0 assets (metadata-only, no fetch). NAS node stopped
afterwards; data remains in `node-nas-verify/`.

## First contact: connect codes

A node address can be shared as a short `P2P-XXXX-…` code instead of
the full multiaddr: binary multiaddr + CRC-16 checksum, base32
grouped in fours (`abc-network/src/connect_code.rs`). This is
encoding, not encryption — addresses/peer ids are public rendezvous
information; the checksum exists to catch transcription errors when
the code is typed or dictated. Codes are accepted wherever a node
address is entered (shell «Conectar» field, persisted
`bootstrap.txt`, `node_demo --connect`); the canonical multiaddr is
what gets persisted. The desktop node listens on fixed TCP 4001 by
default (ephemeral fallback when busy) so its address/code stay
stable across launches. Verified 21/12/2026 with three local
processes (relay server + seeder + external searcher): the searcher,
given only the relay's code, discovered the seeder through the
tracker rendezvous and downloaded the document; a one-character
typo in the code is rejected by the checksum. Once connected, nodes
keep finding each other without the code (mDNS, DHT, tracker).
