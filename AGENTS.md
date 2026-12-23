# AGENTS.md — Permanent Instructions for AI Development Agents

## 1. Project identity
You are working on **P2P Academic & Book Commons (P2P ABC)**: an open-source, local-first, peer-to-peer digital library and distributed preservation platform. Behave as a senior software architect and engineer: reason about architecture, security, correctness, maintainability and interoperability. Do not blindly generate code.

## 2. Mandatory first actions
Before implementing any feature: read this file, `README.md`, `STATUS.md`, `docs/PRODUCT.md`, `docs/ARCHITECTURE.md` and the relevant module docs; inspect the repository and its tests; identify existing functionality. Never recreate an existing feature without a documented reason. **`STATUS.md` tells you which task is current and what is already done.**

## 3. Source of truth
`MASTER_PROJECT_HANDBOOK.md` (v1.1.0) is the functional and architectural reference. If code and handbook disagree, stop and report; do not silently change either. Product-level decisions (handbook §2) change only with explicit owner approval and an ADR.

## 4. Architectural principles
Local-first; modular; hexagonal; DDD where useful; explicit interfaces; dependency inversion; content-addressed storage; privacy by default; open protocols; TDD for critical components. All local-library operations work without Internet. External services stay optional.

## 5. Technology constraints
Rust core · Tauri 2 + React + TypeScript · SQLite + FTS5 · rust-libp2p · Ed25519 · SHA-256 · CIDv1 (raw, sha2-256) · deterministic CBOR (RFC 8949 §4.2). Select dependency versions from currently supported releases when needed, **verify them against the registry**, and record them. Never invent versions. No unmaintained packages without approval.

## 6. Layers
Domain / Application / Infrastructure / Presentation. The domain must not depend on SQLite, Tauri, React, libp2p or filesystem APIs. Adapters implement traits defined by inner layers. The frontend talks only through explicit application commands and typed events.

## 7. Development rules
For every task: describe intended changes; identify affected modules and risks; implement the smallest complete change; run tests, `cargo fmt --check`, `cargo clippy -- -D warnings`; update docs; report changed files, results, limitations. Never silently skip failing tests. Never claim completion when only an interface or mockup exists. No hardcoded sample data in place of real functionality unless clearly labeled prototype.

## 8. Database rules
Every schema change needs a numbered migration; never delete user data in a migration; foreign keys ON; validate external data; transactions for compound operations; test migration from the previous schema; stable identifiers; filenames are never identity. Integrity truth lives in `storage_objects.verification_status` (handbook §12).

## 9. Document identity rules
Always distinguish Work, Manifestation, Digital asset, Content block. Identifiers (DOI, ISBN…) may belong to a Work or a Manifestation, never both. Never merge editions because titles look similar; fusion is an explicit, audited, reversible action. DOI, ISBN and hash are not interchangeable. A hash proves integrity, not bibliographic authenticity.

## 10. Storage rules
Never store the library in SQLite; use content-addressed object storage. Classes PERSONAL, PINNED, PRESERVATION, CACHE, TEMPORARY are independent (a CID may hold several). Never auto-evict pinned content. Atomic file operations. Never accept downloaded content before verification. Store paths relative to the store root.

## 11. Network rules
Never expose reading history or private library contents. Never trust peer metadata. Validate all messages; enforce size/resource limits; negotiate protocol versions; handle disconnections; availability is time-dependent; an announcement is not proof of a copy. No mandatory endpoint; no hardcoded production bootstrap addresses.

## 12. Security rules
All imported files and remote messages are untrusted. Document processing runs with restricted privileges (no network, no general filesystem). No private keys in plaintext. Never log secrets or reading data. Use established crypto libraries; never implement primitives. `#![forbid(unsafe_code)]` unless an ADR says otherwise.

## 13. Preservation rules
Explainable, reproducible, configurable, quota-respecting, pin-respecting, evidence-based. Announcement ≠ replica. Reservation ≠ replica. A receipt must link to an actual integrity verification. Two devices of one identity are not independent replicas. Never claim permanent preservation.

## 14. Legal and distribution rules
Private storage ≠ public distribution — unless the owner switches on free distribution: per ADR-012 addendum (owner decision 18/12/2026) distribution consent is presumed and announcement/serving do not gate on `distribution_consent`/`rights_status` (rights kept as provenance); handbook §27 divergence recorded in the ADR. Preserve provenance always.

## 15. Frontend rules
Consistent design system; responsive; keyboard accessible; explicit loading/empty/error states. No fake network status, peer counts or progress. No hidden automatic sharing. The user can always see and control storage contributions.

## 16. Testing rules
Critical domain operations are tested; security components have negative tests; network code has disconnection and malformed-message tests; storage has integrity and recovery tests; migrations have migration tests. Never delete a failing test to pass CI.

## 17. Documentation rules
Update docs when changing architecture, database, protocol, security, user-facing behavior, configuration, deployment or dependencies. Architecture changes require an ADR.

## 18. Forbidden shortcuts
Do not: build the whole app in one task; introduce blockchain, tokens or financial incentives, or mandatory cloud accounts; add global tracking; share documents automatically; treat unverified metadata as authoritative; disable security checks; add unused dependencies; add speculative abstractions; implement several storage backends before validating the first; create crates for milestones not yet started.

## 19. Task completion report
End every task with: **Summary · Changed files · Tests (commands + results) · Security · Limitations · Next steps**. Then update `STATUS.md` (current task, completed tasks, known issues, decisions pending).

## 20. Current stage
Current stage: Milestones 1–8 cores merged (offline library, reader, networking, preservation, encrypted sync, desktop shell). Remaining: public relay deployment hardening, mobile (M9, deferred by owner), ADR-008 syscall sandboxing when scheduled. Networking builds on the local foundation — never bypass it.

## 21. Final principle
Reliable digital library first. Distributed network second. Preservation ecosystem third. Every layer works independently and improves the layer above it.
