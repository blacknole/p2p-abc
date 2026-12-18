-- 0002_work_merge_audit.sql — reversible-merge snapshot (handbook C5).
-- work_merges (0001) records the decision; these tables record exactly
-- which rows the merge moved, so unmerge can move precisely those back.
-- Additive only: no section-12 table is altered.

CREATE TABLE work_merge_manifestations (
    merge_id TEXT NOT NULL REFERENCES work_merges(id) ON DELETE CASCADE,
    manifestation_id TEXT NOT NULL REFERENCES manifestations(id),
    PRIMARY KEY (merge_id, manifestation_id)
);

CREATE TABLE work_merge_identifiers (
    merge_id TEXT NOT NULL REFERENCES work_merges(id) ON DELETE CASCADE,
    identifier_id TEXT NOT NULL REFERENCES identifiers(id),
    PRIMARY KEY (merge_id, identifier_id)
);
