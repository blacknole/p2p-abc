# database/migrations

Numbered SQLite migrations (`NNNN_nombre.sql`) implementing handbook §12.

Conventions (handbook §11, AGENTS.md §8):

- Migrations never delete user data; foreign keys stay ON; compound
  operations run in transactions.
- Every schema change is a new numbered file; published migrations are
  never edited in place.
- Each migration ships with a test from the previous schema
  (init-from-empty and seeded-data cases).

**No migrations exist yet.** TASK 003 creates `0001_…` with the exact §12
schema (including `identifiers` owner CHECK + partial unique indexes,
`storage_object_classes`, `work_merges`, tags, `reading_progress`) and the
migration runner with its version table.
