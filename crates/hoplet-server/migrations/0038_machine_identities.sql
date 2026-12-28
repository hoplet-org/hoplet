-- Single-use enrollment invitations. Only the hash of the secret is kept.
CREATE TABLE machine_invitations (
    token_hash  TEXT PRIMARY KEY,
    org_id      TEXT NOT NULL,
    server_id   TEXT NOT NULL,
    expires_at  INTEGER NOT NULL,
    consumed_at INTEGER,
    created_by  TEXT NOT NULL,
    FOREIGN KEY (org_id, server_id) REFERENCES machine_state(org_id, server_id) ON DELETE CASCADE
) WITHOUT ROWID;

-- Certificates a machine may currently connect with, by SHA-256 of the DER.
-- Two exist only between a renewal and the first use of the new one.
CREATE TABLE machine_certificates (
    fingerprint TEXT PRIMARY KEY,
    org_id      TEXT NOT NULL,
    server_id   TEXT NOT NULL,
    serial      INTEGER NOT NULL,
    expires_at  INTEGER NOT NULL,
    FOREIGN KEY (org_id, server_id) REFERENCES machine_state(org_id, server_id) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX idx_machine_certificates_machine ON machine_certificates(org_id, server_id);
