-- Performance indexes for hot lookup paths (zero-audit 23/12/2026):
-- manifestation-by-work listing and asset-by-CID resolution run on
-- every catalog/transfer/import operation.
CREATE INDEX IF NOT EXISTS idx_manifestations_work_id ON manifestations(work_id);
CREATE INDEX IF NOT EXISTS idx_digital_assets_cid ON digital_assets(cid);
