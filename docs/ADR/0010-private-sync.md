# ADR-0010 — Private synchronisation

- **Status:** Accepted (implemented; see STATUS.md)
- **Date:** 2026-12-17
- **Related:** handbook §7 (F-008); Milestone 8

## Context

Users with several devices need library sync that never exposes the private
library to other network participants or central services.

## Decision (proposed)

Pairing of authorised devices with revocation, end-to-end encrypted
event transport, deterministic conflict resolution and recovery export.
Independent of the catalog/preservation protocols.

## Consequences

Cryptographic design (key exchange, device keys) must be specified here
before Milestone 8, reusing ADR-014's key-storage decision. Revocation must
cut off a device's future access.
