//! The machine CA, single-use invitations and client certificates.

use std::{
    fs,
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};

use anyhow::{Context, Result};
use hoplet_agent_protocol::{Invitation, IssuedIdentity};
use rcgen::{
    BasicConstraints, CertificateParams, CertificateSigningRequestParams, DnType,
    ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair, KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, pem::PemObject};
use sha2::{Digest, Sha256};
use sqlx::Row;
use time::{Duration, OffsetDateTime};

use crate::{
    auth::{AuditEvent, insert_audit},
    crypto,
    error::{ApiError, ApiResult},
    state::AppState,
};

pub const INVITATION_MINUTES: i64 = 10;
/// Client certificate lifetime. The agent renews well before the end.
pub const CERTIFICATE_DAYS: i64 = 30;

pub fn unix_now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

pub fn fingerprint(der: &[u8]) -> String {
    hex::encode(Sha256::digest(der))
}

/// Signs machine certificates. Kept in the data directory, outside the database,
/// so a portable snapshot never carries it.
pub struct Ca {
    pub pem: String,
    pub der: CertificateDer<'static>,
    issuer: Issuer<'static, KeyPair>,
}

fn params(name: &str, days: i64) -> CertificateParams {
    let mut params = CertificateParams::default();
    params.distinguished_name = rcgen::DistinguishedName::new();
    params.distinguished_name.push(DnType::CommonName, name);
    params.not_before = OffsetDateTime::now_utc() - Duration::minutes(5);
    params.not_after = OffsetDateTime::now_utc() + Duration::days(days);
    params
}

pub(super) fn write_new(path: &Path, contents: &str) -> Result<()> {
    let temp = path.with_extension("tmp");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temp)?;
    file.write_all(contents.as_bytes())?;
    file.sync_all()?;
    fs::rename(temp, path)?;
    Ok(())
}

impl Ca {
    pub fn open(data_dir: &Path) -> Result<Self> {
        let dir = data_dir.join("machines");
        fs::create_dir_all(&dir)?;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        // One file, so a crash cannot leave a certificate without its key.
        let path = dir.join("ca.pem");
        if !path.exists() {
            let key = KeyPair::generate()?;
            let mut ca = params("Hoplet machine CA", 3650);
            ca.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
            ca.key_usages = vec![KeyUsagePurpose::KeyCertSign];
            let cert = ca.self_signed(&key)?;
            write_new(&path, &format!("{}{}", key.serialize_pem(), cert.pem()))?;
        }
        let text = fs::read_to_string(&path).with_context(|| path.display().to_string())?;
        let der = CertificateDer::from_pem_slice(text.as_bytes()).context("machine CA")?;
        let split = text.find("-----BEGIN CERTIFICATE").context("machine CA")?;
        let (key, pem) = text.split_at(split);
        let issuer = Issuer::from_ca_cert_pem(pem, KeyPair::from_pem(key)?)?;
        Ok(Self {
            pem: pem.to_string(),
            der,
            issuer,
        })
    }

    pub fn fingerprint(&self) -> String {
        fingerprint(&self.der)
    }

    /// The listener's own certificate, for the host agents connect to.
    pub fn server_identity(
        &self,
        host: &str,
    ) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
        let key = KeyPair::generate()?;
        let mut leaf = params("Hoplet controller", 825);
        leaf.subject_alt_names = CertificateParams::new(vec![host.to_string()])?.subject_alt_names;
        leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        let cert = leaf.signed_by(&key, &self.issuer)?;
        Ok((
            vec![cert.der().clone(), self.der.clone()],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
        ))
    }

    /// Sign the request's public key. Everything else in the request is ignored,
    /// so it cannot ask for a name, lifetime or usage.
    fn issue(&self, csr_pem: &str, machine_id: &str) -> ApiResult<Issued> {
        let mut csr = CertificateSigningRequestParams::from_pem(csr_pem)
            .map_err(|_| ApiError::validation("invalid certificate request"))?;
        csr.params = params(machine_id, CERTIFICATE_DAYS);
        csr.params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
        csr.params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        let expires_at = csr.params.not_after.unix_timestamp();
        let cert = csr
            .signed_by(&self.issuer)
            .map_err(|e| ApiError::Internal(e.into()))?;
        Ok(Issued {
            fingerprint: fingerprint(cert.der()),
            identity: IssuedIdentity {
                machine_id: machine_id.to_string(),
                certificate_pem: cert.pem(),
                ca_pem: self.pem.clone(),
                expires_at,
            },
        })
    }
}

struct Issued {
    fingerprint: String,
    identity: IssuedIdentity,
}

async fn record_certificate(
    tx: &mut sqlx::SqliteConnection,
    org_id: &str,
    id: &str,
    issued: &Issued,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO machine_certificates (fingerprint, org_id, server_id, serial, expires_at)
         SELECT ?1, ?2, ?3, COALESCE(MAX(serial), 0) + 1, ?4
         FROM machine_certificates WHERE org_id = ?2 AND server_id = ?3",
    )
    .bind(&issued.fingerprint)
    .bind(org_id)
    .bind(id)
    .bind(issued.identity.expires_at)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE machine_state SET identity_serial = ? WHERE org_id = ? AND server_id = ?")
        .bind(&issued.fingerprint)
        .bind(org_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// A new invitation for a machine, replacing any unused one. Also how an
/// enrolled machine whose certificate expired is let back in. Returns the
/// encoded invitation and its expiry.
pub async fn invite(
    state: &AppState,
    ca: &Ca,
    org_id: &str,
    id: &str,
    user_id: &str,
) -> ApiResult<(String, i64)> {
    let secret = crypto::random_token(32);
    let expires_at = unix_now() + INVITATION_MINUTES * 60;
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM machine_invitations WHERE org_id = ? AND server_id = ?")
        .bind(org_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let inserted = sqlx::query(
        "INSERT INTO machine_invitations (token_hash, org_id, server_id, expires_at, created_by)
         SELECT ?, m.org_id, m.server_id, ?, ? FROM machine_state m
         JOIN servers s ON s.org_id = m.org_id AND s.id = m.server_id
         WHERE m.org_id = ? AND m.server_id = ? AND s.kind = 'remote' AND m.lifecycle != 'revoked'",
    )
    .bind(crypto::hash_token(&secret))
    .bind(expires_at)
    .bind(user_id)
    .bind(org_id)
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Err(ApiError::Conflict(
            "a revoked or local machine cannot be invited".into(),
        ));
    }
    tx.commit().await?;
    let invitation = Invitation {
        ca_sha256: ca.fingerprint(),
        secret,
    };
    Ok((invitation.encode(), expires_at))
}

/// Consume an invitation and issue the machine's certificate, replacing any
/// earlier identity. Exactly one redemption of an invitation succeeds.
pub async fn redeem(
    state: &AppState,
    ca: &Ca,
    secret: &str,
    csr_pem: &str,
    ip: Option<&str>,
) -> ApiResult<IssuedIdentity> {
    // Reject a bad request before it can use up the invitation.
    CertificateSigningRequestParams::from_pem(csr_pem)
        .map_err(|_| ApiError::validation("invalid certificate request"))?;
    let hash = crypto::hash_token(secret);
    let now = unix_now();
    let mut tx = state.db.begin().await?;
    // The first statement writes, so concurrent redemptions are serialized.
    let claimed = sqlx::query(
        "UPDATE machine_invitations SET consumed_at = ?1
         WHERE token_hash = ?2 AND consumed_at IS NULL AND expires_at > ?1
         RETURNING org_id, server_id",
    )
    .bind(now)
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(claimed) = claimed else {
        drop(tx);
        audit_refused(state, &hash, ip).await?;
        return Err(ApiError::Unauthorized);
    };
    let org_id: String = claimed.get("org_id");
    let id: String = claimed.get("server_id");
    let enrolled = sqlx::query(
        "UPDATE machine_state SET lifecycle = 'ready'
         WHERE org_id = ? AND server_id = ? AND lifecycle = 'pending'",
    )
    .bind(&org_id)
    .bind(&id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let issued = ca.issue(csr_pem, &id)?;
    sqlx::query("DELETE FROM machine_certificates WHERE org_id = ? AND server_id = ?")
        .bind(&org_id)
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    record_certificate(&mut tx, &org_id, &id, &issued).await?;
    insert_audit(
        &mut *tx,
        &AuditEvent {
            org_id: Some(&org_id),
            user_id: None,
            actor: "machine enrollment",
            action: "machine.enroll",
            target: Some(&id),
            detail: Some(if enrolled == 1 {
                "enrolled"
            } else {
                "re-enrolled"
            }),
            ip,
        },
        None,
    )
    .await?;
    tx.commit().await?;
    // A re-enrolled machine's old connection must not outlive its identity.
    state.caches.machines.changed();
    Ok(issued.identity)
}

/// Audit a used or expired invitation. An unknown secret names no machine.
async fn audit_refused(state: &AppState, hash: &str, ip: Option<&str>) -> ApiResult<()> {
    let row = sqlx::query(
        "SELECT org_id, server_id, consumed_at FROM machine_invitations WHERE token_hash = ?",
    )
    .bind(hash)
    .fetch_optional(&state.db)
    .await?;
    let Some(row) = row else {
        tracing::warn!("refused an unknown machine invitation");
        return Ok(());
    };
    let org_id: String = row.get("org_id");
    let id: String = row.get("server_id");
    let used = row.get::<Option<i64>, _>("consumed_at").is_some();
    insert_audit(
        &state.db,
        &AuditEvent {
            org_id: Some(&org_id),
            user_id: None,
            actor: "machine enrollment",
            action: "machine.enroll_refused",
            target: Some(&id),
            detail: Some(if used { "already used" } else { "expired" }),
            ip,
        },
        None,
    )
    .await
}

/// Issue a successor to the certificate `presented`. That one keeps working
/// until the new one is first used, so a lost response is harmless.
pub async fn renew(
    state: &AppState,
    ca: &Ca,
    presented: &str,
    csr_pem: &str,
) -> ApiResult<IssuedIdentity> {
    let mut tx = state.db.begin().await?;
    // Write first so two renewals cannot interleave.
    let row = sqlx::query(
        "UPDATE machine_certificates SET serial = serial
         WHERE fingerprint = ? AND expires_at > ?
           AND EXISTS (SELECT 1 FROM machine_state m
                       WHERE m.org_id = machine_certificates.org_id
                         AND m.server_id = machine_certificates.server_id
                         AND m.lifecycle IN ('ready', 'draining'))
         RETURNING org_id, server_id",
    )
    .bind(presented)
    .bind(unix_now())
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::Unauthorized)?;
    let org_id: String = row.get("org_id");
    let id: String = row.get("server_id");
    let issued = ca.issue(csr_pem, &id)?;
    sqlx::query(
        "DELETE FROM machine_certificates WHERE org_id = ? AND server_id = ? AND fingerprint != ?",
    )
    .bind(&org_id)
    .bind(&id)
    .bind(presented)
    .execute(&mut *tx)
    .await?;
    record_certificate(&mut tx, &org_id, &id, &issued).await?;
    insert_audit(
        &mut *tx,
        &AuditEvent {
            org_id: Some(&org_id),
            user_id: None,
            actor: "machine agent",
            action: "machine.certificate_renew",
            target: Some(&id),
            detail: None,
            ip: None,
        },
        None,
    )
    .await?;
    tx.commit().await?;
    Ok(issued.identity)
}
