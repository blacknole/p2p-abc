-- 0004_content_blocks.sql — addressable content blocks (handbook section 12.1, Milestone 3).
-- One row per fixed-size block of a stored object; hashes let verification
-- sweeps check content partially and let manifests reference block digests.
-- Additive only.

CREATE TABLE content_blocks (
    asset_cid TEXT NOT NULL REFERENCES storage_objects(cid),
    block_index INTEGER NOT NULL CHECK(block_index >= 0),
    block_hash TEXT NOT NULL,
    offset_bytes INTEGER NOT NULL CHECK(offset_bytes >= 0),
    length_bytes INTEGER NOT NULL CHECK(length_bytes > 0),
    PRIMARY KEY (asset_cid, block_index)
);
