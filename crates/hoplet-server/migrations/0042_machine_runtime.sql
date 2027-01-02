-- The runtime stream has its own session fence.
ALTER TABLE machine_state ADD COLUMN runtime_epoch INTEGER NOT NULL DEFAULT 0 CHECK (runtime_epoch >= 0);

-- What a runtime agent last advertised for its gateway, and what an operator
-- approved. The edge uses a gateway only while the two are identical.
CREATE TABLE machine_gateways (
    org_id             TEXT NOT NULL,
    server_id          TEXT NOT NULL,
    address            TEXT NOT NULL,
    certificate_pem    TEXT NOT NULL,
    certificate_sha256 TEXT NOT NULL,
    approved_address   TEXT,
    approved_sha256    TEXT,
    approved_by        TEXT,
    approved_at        INTEGER,
    PRIMARY KEY (org_id, server_id),
    FOREIGN KEY (org_id, server_id) REFERENCES machine_state(org_id, server_id) ON DELETE CASCADE,
    CHECK ((approved_address IS NULL) = (approved_sha256 IS NULL))
) WITHOUT ROWID;
