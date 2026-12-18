-- 0003_search_fts.sql — offline FTS5 catalog index (TASK 005).
-- Derived table: fully rebuildable from works/work_authors/authors
-- (see SqliteLibrary::rebuild_search_index). work_id is UNINDEXED.

CREATE VIRTUAL TABLE works_fts USING fts5(
    work_id UNINDEXED,
    title,
    subtitle,
    abstract,
    authors_text
);
