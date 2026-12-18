# DOCUMENT_PROCESSING

Summary of handbook Part VII (§24–§27). Import (TASK 006 core) identifies
format by magic bytes and stores by CID. The first isolated worker now
exists: `workers/pdf-inspector` extracts title/author/page-count (PDF via
lopdf Info dictionary, EPUB via OPF) in a separate process with a parent
timeout; failures fall back to caller/filename metadata. Full per-platform
sandboxing remains ADR-008 scope.

## Pipeline

```
Import → Identify Format → Inspect → Sandboxed Processing → Rebuild/Normalize
       → Validate → Hash → Manifest → Publish if Authorized
```

- Format is identified by magic bytes, never by extension (TASK 006).
- Processing is isolated: no network, no general filesystem access, bounded
  memory/time, protection against decompression bombs and malformed input.
- The CID identifies the **final stored** content. If Rebuild/Normalize
  alters the file, `original_hash` is preserved and the original stays
  recoverable until the user discards it (handbook §24 clarification).
- Nothing enters permanent storage before validation. Imported assets
  default to `rights_status = unknown`, `distribution_consent = 0`.

## Rights (ADR-012)

`private, public_domain, open_license, authorized_distribution, unknown,
restricted`. `unknown` is never permission. Publishing requires explicit
`distribution_consent = 1` **and** a permitting `rights_status`. Private
storage ≠ public distribution. The system records declarations; it does not
determine licences.
