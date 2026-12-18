# ROADMAP

Handbook §35. Tasks for Milestones 0–1 are in `DEVELOPMENT_TASKS.md`;
current progress is in `STATUS.md`.

| Milestone | Title | Status |
|---|---|---|
| 0 | Project Foundation (TASK 001, 001b) | Done (shell CI Linux-only) |
| 1 | Local Library (TASK 002–008) | Done (006/008 remainders incl. inspector worker, annotation export, encrypted backup) |
| 2 | Reader hardening | In progress (PDF text layer/search, EPUB, selection highlights done; streaming/fuzz hardening pending) |
| 3 | Document Identity (manifests, content blocks, verification sweeps) | Done locally (signed manifests, 1 MiB blocks, sweeps; network exchange is M4) |
| 4 | P2P Foundation (libp2p, transfers) | Done (in-process two-node test; CDDL/DHT pending) |
| 5 | Distributed Catalog | Core done (announce/query + states; DHT pending) |
| 6 | Preservation Engine | Core done (deterministic assessment; ADR-009 pending) |
| 7 | Community Preservation (signed collections) | Core done (sign/verify/import) |
| 8 | Private Sync | Core done (encrypted bundle sync; pairing/revocation pending) |
| 9 | Mobile | Not started |

Execution rule: sequential; a later milestone never starts while an earlier
one has failing critical tests. Networking (Milestone 4+) waits until the
local foundation passes acceptance (AGENTS.md §20).
