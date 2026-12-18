# DATABASE

Summary of handbook §11–§13. Migrations live in `database/migrations/`
(`0001_initial.sql` = §12 exact, `0002_work_merge_audit.sql` = additive
reversible-merge snapshots, `0003_search_fts.sql` = FTS5 index,
`0004_content_blocks.sql` = Milestone 3 block digests), applied by
`SqliteLibrary` with a `schema_migrations` version table.

## Conventions (§11)

- SQLite; `PRAGMA foreign_keys = ON` on every connection; WAL where suitable.
- Numbered migrations `NNNN_nombre.sql`; a migration never destroys existing data.
- Timestamps: `INTEGER` Unix seconds (UTC). Local entity IDs: UUID v7 (text).
  Content IDs: CID text (multibase base32). Filenames are never identity.
- Transactions for compound operations; `CHECK` constraints for all states/categories.
- PDFs/EPUBs are never BLOBs in the main database — references only.

## MVP schema (§12, corrected v1.1.0)

Tables: `works`, `work_merges`, `authors`, `work_authors`, `manifestations`,
`identifiers`, `digital_assets`, `storage_objects`, `storage_object_classes`,
`library_items`, `reading_progress`, `collections`, `collection_items`,
`tags`, `work_tags`, `annotations`, `transfer_jobs`, plus FTS5 virtual table
`works_fts` (TASK 005).

Corrections baked into the schema (handbook p. "Correcciones respecto a 1.0.0"):

- **C1** `identifiers` hangs from a Work **or** a Manifestation
  (`CHECK` exactly-one-owner) with per-owner partial unique indexes; global
  matches are duplicate *candidates*, never auto-merged.
- **C3** Integrity truth is `storage_objects.verification_status`;
  `digital_assets` does not duplicate it.
- **C4** Storage classes are independent rows in `storage_object_classes`.
- **C5** No `works.canonical_id`; merges live in `work_merges`.
- **C10** `library_items.work_id` is `UNIQUE`.

The full normative SQL is handbook §12. TASK 003 acceptance includes:
init-from-empty, FK/CHECK negative tests, both-ISBN-editions case,
identifier-owner rejection, backup/restore round-trip, migration-from-seeded-data.
