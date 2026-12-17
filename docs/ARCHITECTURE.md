# ARCHITECTURE

Summary of handbook Part III (§8–§13). Normative text: `MASTER_PROJECT_HANDBOOK.md`.

## Layers and dependency rule (§9)

```
Frontend → Application → Domain ← Ports (traits) ← Infrastructure adapters
```

- **Domain** (`abc-domain`): entities, value objects, identifiers, rules,
  states. No SQLite, Tauri, React, libp2p or filesystem APIs.
- **Application** (`abc-application`): use cases, coordination, permissions,
  events; defines the ports (traits) other layers program against.
- **Infrastructure** (`abc-storage` for the object store; SQLite adapters
  land in TASK 003): implements the ports (`SqliteWorkRepository`,
  `InMemoryWorkRepository`, …). The domain never knows which is in use.
- **Presentation** (Tauri shell, TASK 001b): talks only through explicit
  application commands and typed events; never touches SQLite or the
  filesystem directly.

## Crates (§8) and creation order

| Crate | Responsibility | Created |
|---|---|---|
| `abc-domain` | Entities, value objects, IDs, rules, states | TASK 001 (skeleton), TASK 002 (model) |
| `abc-storage` | Content-addressed store, quotas, integrity, recovery | TASK 001 (skeleton), TASK 003/006 |
| `abc-library` | Personal library, collections, tags, progress, annotations | TASK 001 (skeleton), TASK 004 |
| `abc-application` | Use cases, commands, ports, events | TASK 001 (skeleton), TASK 003/004 |
| `abc-document`, `abc-metadata`, `abc-search` | Import/inspection, bibliographic models, search | Milestone 1, later tasks |
| `abc-protocol` | Message types, CBOR schemas, versioning (libp2p-independent) | Milestone 4 |
| `abc-network`, `abc-preservation`, `abc-identity`, `abc-sync` | libp2p/DHT, preservation engine, crypto identity, private sync | Milestones 4–8 |

Later-milestone crates are **not created early** (AGENTS.md §18).

## Identity model (§12, F-002)

`Work` → many `Manifestation` (editions) → many `DigitalAsset` (files) →
`ContentBlock`s (Milestone 3+). Bibliographic identifiers (DOI, ISBN…)
belong to a Work **or** a Manifestation (ADR-015). A hash proves integrity,
never authenticity. Merges are explicit, audited, reversible (`work_merges`).

## Storage (§10–§11)

SQLite holds metadata and references only — never the documents. Files live
in a content-addressed object store (CIDv1 raw/sha2-256); classes
(PERSONAL, PINNED, PRESERVATION, CACHE, TEMPORARY) are independent and a
CID may hold several (table `storage_object_classes`). Integrity truth is
`storage_objects.verification_status`.

## Constraints

Rust core · Tauri 2 + React + TypeScript · SQLite + FTS5 · rust-libp2p ·
Ed25519 · SHA-256 · CIDv1 · deterministic CBOR (RFC 8949 §4.2).
Dependency versions are verified against the registry when first needed
and recorded here/`STATUS.md`; none are selected in TASK 001.
