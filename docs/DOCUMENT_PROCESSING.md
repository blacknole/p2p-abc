# DOCUMENT_PROCESSING

Summary of handbook Part VII (§24–§27). Import lands in TASK 006; the
isolated worker model needs ADR-008 first. Workers under `workers/` are
created at that milestone.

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
