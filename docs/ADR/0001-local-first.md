# ADR-0001 — Local-first architecture

- **Status:** Accepted (implemented; see STATUS.md)
- **Date:** 2026-12-17
- **Related:** handbook §1–§3, §41; AGENTS.md §4, §20

## Context

The application must remain fully useful with no Internet, no account and no
central server; the P2P network is an optional layer, never a requirement.

## Decision (proposed)

Local-first: each installation is an autonomous library. All local-library
operations work offline; external services are optional and replaceable.

## Consequences

Offline-first sequencing (workspace → domain → DB → services → search →
import → reader → export) before any networking. Sync/network features must
degrade gracefully to pure local use.
