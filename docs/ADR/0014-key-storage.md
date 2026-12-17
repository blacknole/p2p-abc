# ADR-0014 — Private-key storage — OPEN

- **Status:** Proposed
- **Date:** 2026-12-17
- **Related:** handbook §13 (risk 3), §16; Milestones 4, 8

## Context

Peer/device identity keys (Ed25519) must never be stored in plaintext, but
must be unlockable across desktop platforms with acceptable UX.

## Decision (proposed)

**Undecided:** operating-system keychain vs passphrase-derived encryption
(or platform-dependent combination). Established libraries only; no custom
cryptography.

## Consequences

Identity/sync milestones wait for acceptance here. Until then, no code
persists private keys anywhere.
