# protocols — wire specifications (Milestone 4)

CDDL descriptions of the CBOR payloads exchanged by the
`/abc/catalog/1.0.0` and `/abc/transfer/1.0.0` request-response
protocols (handbook §14–§15). The Rust types live in
`crates/abc-protocol` (messages) and `crates/abc-metadata`
(manifests/collections); these files are the human-readable contract.

| File | Covers |
|---|---|
| `manifest.cddl` | Signed asset manifests + envelopes |
| `catalog.cddl` | Announce/Query requests and Ack/Found/NotFound responses |
| `transfer.cddl` | GetAsset request and Asset/Error responses |

Rules: every message carries `"version": 1` (protocol version);
frames are length-prefixed (4-byte BE) and capped at 110 MiB; asset
payloads at 100 MiB; CIDs are CIDv1 raw/sha2-256 base32 text.
Receivers validate version, sizes and shapes before use, verify
manifest signatures, and verify transferred bytes against CID +
block digests before storage.
