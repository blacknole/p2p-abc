# database/migrations

Numbered SQLite migrations (`NNNN_nombre.sql`) implementing handbook §12.

Conventions (handbook §11, AGENTS.md §8):

- Migrations never delete user data; foreign keys stay ON; compound
  operations run in transactions.
- Every schema change is a new numbered file; published migrations are
  never edited in place.
- Each migration ships with a test from the previous schema
  (init-from-empty and seeded-data cases).

Current migrations (TASK 003, applied by `SqliteLibrary` in order):

- `0001_initial.sql` — exact handbook §12 schema.
- `0002_work_merge_audit.sql` — additive snapshot tables
  (`work_merge_manifestations`, `work_merge_identifiers`) that make work
  merges precisely reversible (C5); alters no §12 table.
- `0003_search_fts.sql` — FTS5 `works_fts` derived index (TASK 005).
