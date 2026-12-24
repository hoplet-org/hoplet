# Off-site backups to S3-compatible storage

## Goal
A lost or wiped server must not mean lost databases. Connect one S3-compatible bucket and every
database backup is also copied there, encrypted, and can be restored on a *different* server.

## Goals / non-goals / anti-goals
- **In scope:** every managed-database backup (manual and scheduled); restore fallback; recovery on a
  new server; API, CLI, MCP, web dashboard, Desktop, docs.
- **Out of scope for now:** pushing full server snapshots to the bucket, volume backups, several
  destinations, separate remote retention.
- **Would be a failure even if it "works":** copies nobody can decrypt once `master.key` is gone; a
  storage outage failing or delaying local backups; silently stale off-site copies; storage
  credentials passing through an agent's context.

## Approach
Local first, then a reconciler. The dump lands on disk exactly as today; a single worker makes the
bucket match. Ruled out: streaming the dump straight to S3 (an outage would lose the backup) and
uploading inside the backup job (no durable retry, and it would hold the database's backup lock).

## How it works
- **One destination per organization** (`backup_storage`). Connect probes write, read, list and delete
  before saving. No delete permission is allowed (append-only buckets) and reported.
- **Encryption:** objects use the existing `HOPBK1` chunked AEAD under a key derived from a 256-bit
  **recovery key** plus the backup id, never `master.key`. The recovery key is shown on connect and
  can be revealed later (interactive admins, audited).
- **Bucket marker** `hoplet-backups.json` holds the key's fingerprint. Connecting to a bucket that
  already has Hoplet backups needs the matching recovery key, so two keys never mix.
- **Self-describing keys:** `<prefix>databases/<project>/<database>/<engine>/<stamp>-<backup id>.<ext>.hopbk`.
  A new server can list and import them with no other metadata.
- **Reconciler:** backups with status `ok` and no off-site state are pending. Newest first, multipart
  over 16 MiB, per-request retries, size verified after upload.
  - Remote trouble backs off the whole destination (30 s doubling to 1 h), never marks a backup
    failed, and alerts once per day through `backup.failed`.
  - A missing or damaged local file marks only that backup failed.
  - Restart: interrupted uploads are aborted and queued again.
- **Deletes** are tombstones, so pruning works while storage is down. Deleting a *database* keeps its
  off-site copies: that is the last line of defence against a mistaken delete. They are listed and
  can be deleted on their own.
- **Restore** first decrypts the local file end to end. If it is missing or damaged, Hoplet fetches the
  off-site copy, checks it, and restores that. Nothing is applied from a truncated file.
- **Import** creates a normal backup row on a chosen database of the same engine. Deleting an
  imported row never deletes the bucket object, which may belong to another server.
- **Network:** private addresses are allowed (NAS, LAN MinIO); loopback, link-local and cloud metadata
  are refused unless `--allow-local-storage`. No redirects. Presigned URLs never reach logs or errors.
- **Permissions:** status Viewer; list, import, check, delete copy Admin; connect, disconnect and
  reveal key Admin + interactive. Agents therefore can operate storage but never see its secrets.
