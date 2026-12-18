# ADR-0014 — Private-key storage: OS keychain with age fallback

- **Status:** Accepted
- **Date:** 2026-12-18 (decision; originally proposed 2026-12-17)
- **Related:** handbook §13 (risk 3), §16; Milestones 4, 8

## Context

Peer/device identity keys (Ed25519) must never be stored in plaintext, but
must be unlockable across desktop platforms with acceptable UX.

## Decision

**Operating-system keychain first, age-encrypted file as fallback**
(both maintained):

- Primary: OS credential store via the `keyring` crate (v4, default
  `v1` features: GNOME Secret Service/zbus on Linux, macOS Keychain,
  Windows Credential Manager). Entry
  `service="p2p-abc"`, `username="identity-seed-v1"` holds the seed hex.
- Fallback: the existing age-encrypted seed file (passphrase from
  `P2P_ABC_PASSPHRASE`; the desktop UI prompts later). The file is
  always written/maintained so the identity survives keychain absence
  (headless Linux, CI). `P2P_ABC_KEYCHAIN=off` forces file-only mode.
- Decryption accepts scrypt logN up to 22 for our own files (age
  calibration drift; see STATUS.md) — inputs are the user's own
  files/backups, explicitly provided.

Established libraries only; no custom cryptography.
`LocalIdentity::load_or_create_keychain` in `abc-storage` implements
this order; `load_or_create` remains the file-only variant used by
tests and fallback paths.
