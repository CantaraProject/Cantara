-- How much has been handed over for a shared presentation. Counted as it comes
-- and never taken off: content that is replaced stays on the disk until it is
-- collected.
ALTER TABLE sessions ADD COLUMN media_bytes bigint NOT NULL DEFAULT 0;
