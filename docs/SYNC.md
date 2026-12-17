# SYNC

Summary of handbook F-008/§14 and ADR-010. **Milestone 8** — not implemented;
no `abc-sync` crate exists yet.

Private, end-to-end encrypted sync between the user's own authorised devices:

- Device pairing and revocation (a revoked device loses access).
- Event-based changes with conflict resolution.
- Recovery export.

Sync never exposes the private library to other network participants and is
independent of the P2P catalog/preservation protocols.
