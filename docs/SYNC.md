# SYNC

Summary of handbook F-008/§14 and ADR-010. **Milestone 8 core is
implemented** (in `abc-library` sync + `abc-network` live protocol; no
separate `abc-sync` crate).

Private, end-to-end encrypted sync between the user's own authorised devices:

- **Signed bundles**: Ed25519-signed, age-encrypted payloads carrying
  works/manifestations/assets metadata and collections. Import verifies
  the signature and that the signer is a paired (trusted, not revoked)
  device; conflicts resolve last-write-wins by `updated_at`. Metadata
  only — document bytes move through the verified M4 transfer path.
- **Device registry** (`devices.json`): pair/revoke by Ed25519 public
  key. Revocation takes effect on the next import/auto-sync decision.
- **Live push** (`/abc/sync/1.0.0`): a node can push its bundle
  directly to a connected peer; the receiver applies the same trust
  checks before importing.
- **Auto-sync on connect** (opt-in, `auto_sync_on_connect` /
  `P2P_ABC_AUTO_SYNC=1` / demo `--auto-sync`): when a paired peer
  connects, each side pushes its bundle once (30 s per-peer cooldown;
  the peer's key is recovered from its Ed25519 peer id). Unpaired
  peers never trigger a push. Manual push and bundle export/import
  remain available.

Sync never exposes the private library to other network participants and is
independent of the P2P catalog/preservation protocols.
