//! Joining a controller, and renewing the certificate it issued.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use hoplet_agent_protocol::*;
use rcgen::{CertificateParams, KeyPair};
use rustls::{
    DigitallySignedStruct, RootCertStore, SignatureScheme,
    client::{
        WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use sha2::{Digest, Sha256};

use crate::config::Config;

/// Renew once the certificate has less than this left.
pub const RENEW_BEFORE: Duration = Duration::from_secs(10 * 24 * 60 * 60);

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Trusts only a chain that ends at the CA named by the invitation.
#[derive(Debug)]
struct PinnedCa(String);

impl ServerCertVerifier for PinnedCa {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let ca = intermediates
            .iter()
            .find(|c| hex::encode(Sha256::digest(c)) == self.0)
            .ok_or_else(|| {
                rustls::Error::General("this is not the controller that sent the invitation".into())
            })?;
        let mut roots = RootCertStore::empty();
        roots.add(ca.clone().into_owned())?;
        WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider())
            .build()
            .map_err(|e| rustls::Error::General(e.to_string()))?
            .verify_server_cert(end_entity, &[], server_name, ocsp, now)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

async fn post<B: serde::Serialize>(
    tls: rustls::ClientConfig,
    url: String,
    body: &B,
) -> Result<IssuedIdentity> {
    let client = reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()?;
    let response = client
        .post(url)
        .header("content-type", "application/json")
        .body(serde_json::to_vec(body)?)
        .send()
        .await
        .context("contacting the controller")?;
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        bail!("the controller refused: the invitation or certificate is no longer valid");
    }
    if !status.is_success() {
        bail!("the controller answered {status}");
    }
    Ok(serde_json::from_slice(&response.bytes().await?)?)
}

/// `join` usually runs as root while the service runs as another user, so what
/// it creates takes its directory's owner and group.
#[cfg(unix)]
fn inherit_owner(path: &Path) -> Result<()> {
    use std::os::unix::fs::{MetadataExt, chown};
    let parent = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let (owner, current) = (fs::metadata(parent)?, fs::metadata(path)?);
    if (current.uid(), current.gid()) != (owner.uid(), owner.gid()) {
        chown(path, Some(owner.uid()), Some(owner.gid()))
            .with_context(|| format!("setting the owner of {}", path.display()))?;
    }
    Ok(())
}

/// Replace `path` in one step.
fn write(path: &Path, contents: &str, mode: u32) -> Result<()> {
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().context("missing identity directory")?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file()
            .set_permissions(fs::Permissions::from_mode(mode))?;
        inherit_owner(file.path())?;
    }
    file.write_all(contents.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path)
        .with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

fn expiry_file(config_cert: &Path) -> PathBuf {
    config_cert.with_extension("expires")
}

/// Redeem an invitation: generate a key here, have the controller certify it and
/// write the configuration at `config_path`. An existing file keeps its other
/// settings.
pub async fn join(
    controller_url: &str,
    invitation: &str,
    config_path: &Path,
    state_dir: &Path,
) -> Result<Config> {
    join_with_runtime(controller_url, invitation, config_path, state_dir, None).await
}

pub async fn join_with_runtime(
    controller_url: &str,
    invitation: &str,
    config_path: &Path,
    state_dir: &Path,
    runtime: Option<serde_json::Value>,
) -> Result<Config> {
    let invitation = Invitation::parse(invitation).context("that is not a machine invitation")?;
    let base = controller_url.trim_end_matches('/');
    if !base.starts_with("https://") {
        bail!("the controller URL must start with https://");
    }
    let dir = match config_path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let mut existing = match fs::read_to_string(config_path) {
        Ok(text) => serde_json::from_str(&text)
            .with_context(|| format!("parsing {}", config_path.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::Map::new(),
        Err(e) => return Err(e).with_context(|| format!("reading {}", config_path.display())),
    };

    // Refuse before redeeming the one-time invitation. Preserve existing limits.
    if let Some(runtime) = runtime {
        let mut settings = existing
            .remove("runtime")
            .filter(|v| !v.is_null())
            .unwrap_or_else(|| serde_json::json!({}));
        let fields = settings
            .as_object_mut()
            .context("runtime must be an object")?;
        fields.insert("gateway".into(), runtime["gateway"].clone());
        if !runtime["socket"].is_null() {
            fields.insert("socket".into(), runtime["socket"].clone());
        }
        let parsed: crate::runtime::RuntimeConfig = serde_json::from_value(settings.clone())?;
        parsed.validate()?;
        if parsed
            .gateway
            .allowed_peers
            .iter()
            .any(|ip| ip.is_unspecified() || ip.is_multicast())
        {
            bail!("each gateway peer must be an individual source address");
        }
        if parsed.gateway.listen.port() == 0 {
            bail!("choose a fixed gateway port for approval");
        }
        existing.insert("runtime".into(), settings);
    }
    let key = KeyPair::generate()?;
    let csr_pem = CertificateParams::default()
        .serialize_request(&key)?
        .pem()?;
    let tls = rustls::ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedCa(invitation.ca_sha256.clone())))
        .with_no_client_auth();
    let issued = post(
        tls,
        format!("{base}{JOIN_PATH}"),
        &JoinRequest {
            secret: invitation.secret,
            csr_pem,
        },
    )
    .await?;

    // Under the state directory, which the service can write to for renewal;
    // the configuration directory is read-only to it.
    let state_dir = existing
        .get("state_dir")
        .and_then(|v| v.as_str())
        .map_or_else(|| state_dir.to_path_buf(), PathBuf::from);
    let identity = state_dir.join("identity");
    fs::create_dir_all(&identity).with_context(|| format!("creating {}", identity.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&identity, fs::Permissions::from_mode(0o700))?;
        inherit_owner(&identity)?;
    }
    let ca_file = identity.join("ca.pem");
    let cert_file = identity.join("cert.pem");
    let key_file = identity.join("key.pem");
    write(&key_file, &key.serialize_pem(), 0o600)?;
    write(&ca_file, &issued.ca_pem, 0o600)?;
    write(&cert_file, &issued.certificate_pem, 0o600)?;
    write(
        &expiry_file(&cert_file),
        &issued.expires_at.to_string(),
        0o600,
    )?;

    let mut values = existing;
    for (name, value) in [
        ("controller_url", base.to_string()),
        ("machine_id", issued.machine_id),
        ("ca_file", ca_file.to_string_lossy().into_owned()),
        ("cert_file", cert_file.to_string_lossy().into_owned()),
        ("key_file", key_file.to_string_lossy().into_owned()),
    ] {
        values.insert(name.into(), value.into());
    }
    values
        .entry("state_dir")
        .or_insert_with(|| state_dir.to_string_lossy().into_owned().into());
    // Holds no secret, and the service's group must be able to read it.
    write(config_path, &serde_json::to_string_pretty(&values)?, 0o640)?;
    Config::load(config_path)
}

/// Whether the certificate is near its end. Hand-provisioned certificates have
/// no recorded expiry and are never renewed.
pub fn renewal_due(config: &Config, within: Duration) -> bool {
    let Ok(text) = fs::read_to_string(expiry_file(&config.cert_file)) else {
        return false;
    };
    let Ok(expires) = text.trim().parse::<u64>() else {
        return false;
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    expires < (now + within).as_secs()
}

/// Get a new certificate for the same key, using the current one. New TLS
/// connections pick it up; no restart is needed.
pub async fn renew(config: &Config, tls: &rustls::ClientConfig) -> Result<()> {
    let key = KeyPair::from_pem(&fs::read_to_string(&config.key_file)?)?;
    let csr_pem = CertificateParams::default()
        .serialize_request(&key)?
        .pem()?;
    let issued = post(
        tls.clone(),
        format!(
            "{}{RENEW_PATH}",
            config.controller_url.trim_end_matches('/')
        ),
        &RenewRequest { csr_pem },
    )
    .await?;
    write(&config.cert_file, &issued.certificate_pem, 0o600)?;
    write(
        &expiry_file(&config.cert_file),
        &issued.expires_at.to_string(),
        0o600,
    )
}

/// Renew ahead of expiry for as long as the agent runs. An expired certificate
/// cannot renew itself: join again with a new invitation.
pub async fn keep_renewed(config: Config, tls: Arc<rustls::ClientConfig>) {
    loop {
        if renewal_due(&config, RENEW_BEFORE)
            && let Err(e) = renew(&config, &tls).await
        {
            tracing::warn!("certificate renewal failed: {e:#}");
        }
        tokio::time::sleep(Duration::from_secs(60 * 60)).await;
    }
}
