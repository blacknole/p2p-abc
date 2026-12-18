# ADR-0007 — Manifest protocol

- **Status:** Proposed
- **Date:** 2026-12-17
- **Related:** handbook §7 (F-002, F-007), §24; Milestones 2–3, 7

## Context

Announcing, transferring and preserving content needs a signed, verifiable
description linking bibliographic identity to content hashes — without
trusting peer-supplied metadata.

## Decision (proposed)

Define manifests as versioned, signable documents produced by the import
pipeline (`… → Hash → Manifest → Publish if Authorized`), exchanged via the
`/abc/*/1.0.0` protocols in deterministic CBOR with CDDL schemas.

## Consequences

No manifest is trusted until signatures/schema/limits validate; publishing
still requires distribution consent + permitting rights (ADR-012). Schema
work starts at Milestone 3, not before.

## Implementation note (2026-12-18, status remains Proposed)

Milestone 3 landed locally: `abc-metadata` builds manifests (asset +
1 MiB content blocks with SHA-256 digests), encodes them with ciborium
CBOR and signs via the `Signer` port; `LocalIdentity` (abc-storage)
holds an Ed25519 seed only age-encrypted under a passphrase. Envelope
verification is covered by tests (tamper detection). Pending: strict
RFC 8949 §4.2 canonical map ordering (current encoding follows struct
field order consistently on both sides), CDDL schemas under
`protocols/`, keychain custody (ADR-014) and network exchange
(Milestone 4, `abc-protocol`).
