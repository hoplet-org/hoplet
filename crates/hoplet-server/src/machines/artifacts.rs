//! Controller side of a remote Dockerfile build (Machines plan task 6): archive
//! the pinned checkout, run it as an agent job, then verify what was pushed.
//!
//! `HOPLET_BUILD_REGISTRY` is `host[:port]/namespace`. Images are pushed to
//! `<that>/<project>/<app>`. Logins come from `docker login`, on each side:
//! agents push with their own service user's Docker config (the controller
//! never sends `Offer.credential`), and the controller verifies and pulls with
//! `$DOCKER_CONFIG/config.json` or `~/.docker/config.json`.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use base64::Engine;
use hoplet_agent_protocol::{
    BuildLimits, BuildPayload, Capability, FailureCode, JobResult, RegistryCredential,
    is_image_digest, is_repository,
};
use reqwest::{StatusCode, header};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::jobs::{self, MAX_ATTEMPTS, NewJob};
use crate::{runtime::LogSink, state::AppState};

pub const REGISTRY_ENV: &str = "HOPLET_BUILD_REGISTRY";

/// Shorter than the deployment timeout, so the job's own error is reported.
const BUILD_DEADLINE: Duration = Duration::from_secs(25 * 60);
/// Largest source tree sent to a builder; the agent may cap it lower.
const MAX_SOURCE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// The agent refuses archives with more files and directories than this.
const MAX_ENTRIES: usize = 100_000;
const MAX_MANIFEST_BYTES: usize = 4 * 1024 * 1024;
const MANIFEST_TYPES: &str = "application/vnd.oci.image.manifest.v1+json, \
     application/vnd.oci.image.index.v1+json, \
     application/vnd.docker.distribution.manifest.v2+json, \
     application/vnd.docker.distribution.manifest.list.v2+json";

/// Whether a build registry is set up. Without one, placed apps cannot deploy.
#[allow(dead_code)]
pub fn configured() -> bool {
    std::env::var(REGISTRY_ENV).is_ok_and(|value| Registry::parse(&value).is_ok())
}

#[derive(Clone, PartialEq, Eq)]
pub struct Login {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for Login {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Login(<redacted>)")
    }
}

#[derive(Debug, Clone)]
pub struct Registry {
    /// `host[:port]/namespace`.
    base: String,
    login: Option<Login>,
}

impl Registry {
    pub fn from_env() -> Result<Self> {
        let value = std::env::var(REGISTRY_ENV).with_context(|| {
            format!(
                "this app builds on a remote machine, which needs a registry. \
                 Set {REGISTRY_ENV}=host/namespace and restart Hoplet"
            )
        })?;
        let mut registry = Self::parse(&value)?;
        registry.login = load_login(host_of(&registry.base))?;
        Ok(registry)
    }

    fn parse(value: &str) -> Result<Self> {
        let base = value.trim_end_matches('/');
        ensure!(
            is_repository(base)
                && host_of(base) != "index.docker.io"
                && (host_of(base) != "docker.io" || base.matches('/').count() == 1),
            "{REGISTRY_ENV} must be host[:port]/namespace in lower case, with one namespace for Docker Hub"
        );
        Ok(Self {
            base: base.into(),
            login: None,
        })
    }

    /// One repository per app, so a push credential can be scoped to it.
    fn repository(&self, project_id: &str, app_id: &str) -> Result<String> {
        let repository = if host_of(&self.base) == "docker.io" {
            // Length prefix keeps ("a-b", "c") distinct from ("a", "b-c").
            format!("{}/p{}-{project_id}-{app_id}", self.base, project_id.len())
        } else {
            format!("{}/{project_id}/{app_id}", self.base)
        }
        .to_ascii_lowercase();
        ensure!(
            is_repository(&repository),
            "the build repository name is too long or invalid: {repository}"
        );
        Ok(repository)
    }
}

fn host_of(repository: &str) -> &str {
    repository
        .split_once('/')
        .map_or(repository, |(host, _)| host)
}

/// The login `docker login <host>` stored. Credential helpers are not read.
fn load_login(host: &str) -> Result<Option<Login>> {
    let dir = std::env::var_os("DOCKER_CONFIG")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".docker")));
    let Some(path) = dir.map(|dir| dir.join("config.json")) else {
        return Ok(None);
    };
    match fs::read_to_string(&path) {
        Ok(text) => parse_login(&text, host),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

fn parse_login(config: &str, host: &str) -> Result<Option<Login>> {
    let config: Value = serde_json::from_str(config).context("parsing the Docker config")?;
    let mut keys = vec![host.to_string(), format!("https://{host}")];
    if host == "docker.io" {
        keys.push("https://index.docker.io/v1/".into());
    }
    let entry = keys.iter().find_map(|key| {
        config["auths"][key.as_str()]["auth"]
            .as_str()
            .map(str::to_string)
    });
    let Some(entry) = entry else {
        return Ok(None);
    };
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(entry)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok());
    let (username, password) = decoded
        .as_deref()
        .and_then(|text| text.split_once(':'))
        .with_context(|| format!("the Docker login for {host} is not readable"))?;
    Ok(Some(Login {
        username: username.into(),
        password: password.into(),
    }))
}

/// Never forward an unrelated controller login for a user-selected image.
/// A separate pull-only config is explicit opt-in for external repositories.
pub fn credential_for(
    repository: &str,
    project: &str,
    app: &str,
) -> Result<Option<RegistryCredential>> {
    let host = host_of(repository);
    let login = if let Some(dir) = std::env::var_os("HOPLET_RUNTIME_DOCKER_CONFIG") {
        let path = PathBuf::from(dir).join("config.json");
        parse_login(
            &fs::read_to_string(path).context("reading runtime pull logins")?,
            host,
        )?
    } else if let Ok(value) = std::env::var(REGISTRY_ENV)
        && Registry::parse(&value)?.repository(project, app)? == repository
    {
        load_login(host)?
    } else {
        None
    };
    Ok(login.map(|login| RegistryCredential {
        registry: host.into(),
        username: login.username,
        password: login.password,
    }))
}

fn sha256(bytes: &[u8]) -> String {
    format!("sha256:{}", hex::encode(Sha256::digest(bytes)))
}

/// The machine pinned to build this app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub machine_id: String,
    /// From the app this one is a preview of.
    pub inherited: bool,
}

pub async fn placement(db: &sqlx::SqlitePool, app_id: &str) -> Result<Option<Placement>> {
    let row: Option<(String, bool)> = sqlx::query_as(
        "SELECT p.server_id, p.app_id != a.id FROM apps a
         JOIN app_build_placement p ON p.app_id IN (a.id, a.parent_app_id)
         WHERE a.id = ? ORDER BY p.app_id = a.id DESC LIMIT 1",
    )
    .bind(app_id)
    .fetch_optional(db)
    .await
    .context("reading the app's build placement")?;
    Ok(row.map(|(machine_id, inherited)| Placement {
        machine_id,
        inherited,
    }))
}

/// Every file and directory under `root` except Git data, in a stable order.
fn source_files(root: &Path, limit: u64) -> Result<Vec<(PathBuf, fs::Metadata)>> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    let mut bytes = 0u64;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            if entry.file_name() == ".git" {
                continue;
            }
            // Does not follow links.
            let meta = entry.metadata()?;
            let path = entry.path();
            let relative = path.strip_prefix(root)?.to_path_buf();
            if meta.is_dir() {
                pending.push(path);
            } else if meta.is_symlink() {
                ensure!(
                    hoplet_agent_protocol::safe_source_link(&relative, &fs::read_link(path)?),
                    "unsafe source link: {}",
                    relative.display()
                );
            } else if meta.is_file() {
                bytes = bytes.saturating_add(meta.len());
            } else {
                bail!(
                    "the source contains a link or special file: {}",
                    relative.display()
                );
            }
            found.push((relative, meta));
            ensure!(found.len() <= MAX_ENTRIES, "the source has too many files");
            ensure!(bytes <= limit, "the source is larger than {limit} bytes");
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(found)
}

/// Write `root` as a `tar.zst` the agent accepts. Returns its size and SHA-256.
fn archive(root: &Path, dest: &Path, limit: u64) -> Result<(u64, String)> {
    let encoder = zstd::Encoder::new(fs::File::create(dest)?, 3)?;
    let mut tar = tar::Builder::new(encoder);
    for (relative, meta) in source_files(root, limit)? {
        let mut header = tar::Header::new_gnu();
        header.set_mtime(0);
        if meta.is_symlink() {
            let link = fs::read_link(root.join(&relative))?;
            ensure!(
                hoplet_agent_protocol::safe_source_link(&relative, &link),
                "unsafe source link"
            );
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_mode(0o777);
            header.set_size(0);
            tar.append_link(&mut header, &relative, link)?;
        } else if meta.is_dir() {
            header.set_entry_type(tar::EntryType::Directory);
            header.set_mode(0o755);
            header.set_size(0);
            tar.append_data(&mut header, &relative, io::empty())?;
        } else {
            use std::os::unix::fs::PermissionsExt;
            let executable = meta.permissions().mode() & 0o111 != 0;
            header.set_mode(if executable { 0o755 } else { 0o644 });
            header.set_size(meta.len());
            let file = fs::File::open(root.join(&relative))?;
            tar.append_data(&mut header, &relative, file.take(meta.len()))?;
        }
    }
    tar.into_inner()?.finish()?;

    let mut file = fs::File::open(dest)?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0u8; 64 * 1024];
    let mut bytes = 0u64;
    loop {
        let read = file.read(&mut chunk)?;
        if read == 0 {
            return Ok((bytes, hex::encode(hash.finalize())));
        }
        hash.update(&chunk[..read]);
        bytes += read as u64;
    }
}

/// Read-only registry API (OCI distribution) access to one repository.
struct Remote {
    http: reqwest::Client,
    origin: String,
    name: String,
    login: Option<Login>,
}

impl Remote {
    fn new(repository: &str, login: Option<Login>) -> Result<Self> {
        let (host, name) = repository
            .split_once('/')
            .context("the repository has no registry host")?;
        let host = if host == "docker.io" {
            "registry-1.docker.io"
        } else {
            host
        };
        let hostname = host.split_once(':').map_or(host, |(name, _)| name);
        // Engines also treat loopback registries as plain HTTP.
        let loopback = hostname == "localhost"
            || hostname
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        let scheme = if loopback { "http" } else { "https" };
        Ok(Self {
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(60))
                .build()?,
            origin: format!("{scheme}://{host}"),
            name: name.into(),
            login,
        })
    }

    /// The token a `WWW-Authenticate: Bearer` challenge asks for.
    async fn token(&self, challenge: &str) -> Result<String> {
        let params: BTreeMap<&str, &str> = challenge
            .strip_prefix("Bearer ")
            .context("the registry refused the login")?
            .split("\",")
            .filter_map(|part| part.trim().split_once("=\""))
            .map(|(key, value)| (key, value.trim_end_matches('"')))
            .collect();
        let realm = *params
            .get("realm")
            .context("the registry named no token server")?;
        let mut url = url::Url::parse(realm)?;
        ensure!(
            (url.origin() == url::Url::parse(&self.origin)?.origin()
                || (self.origin == "https://registry-1.docker.io"
                    && realm == "https://auth.docker.io/token"
                    && params.get("service") == Some(&"registry.docker.io")))
                && url.username().is_empty()
                && url.password().is_none(),
            "registry authentication requires a token endpoint on the registry origin"
        );
        {
            let mut query = url.query_pairs_mut();
            if let Some(service) = params.get("service") {
                query.append_pair("service", service);
            }
            query.append_pair("scope", &format!("repository:{}:pull", self.name));
        }
        // A token endpoint must not redirect the credential-bearing request.
        let mut request = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .build()?
            .get(url);
        if let Some(login) = &self.login {
            request = request.basic_auth(&login.username, Some(&login.password));
        }
        let body: Value = request
            .send()
            .await?
            .error_for_status()
            .context("the registry refused the login")?
            .json()
            .await?;
        body["token"]
            .as_str()
            .or_else(|| body["access_token"].as_str())
            .map(str::to_string)
            .context("the registry returned no token")
    }

    /// Fetch `manifests/<digest>` or `blobs/<digest>`, checked against the digest.
    async fn get(&self, kind: &str, digest: &str) -> Result<Value> {
        ensure!(is_image_digest(digest), "not an image digest: {digest}");
        let url = format!("{}/v2/{}/{kind}/{digest}", self.origin, self.name);
        let request = || self.http.get(&url).header(header::ACCEPT, MANIFEST_TYPES);
        let mut first = request();
        if let Some(login) = &self.login {
            first = first.basic_auth(&login.username, Some(&login.password));
        }
        let mut response = first.send().await.context("reaching the registry")?;
        if response.status() == StatusCode::UNAUTHORIZED {
            let challenge = response
                .headers()
                .get(header::WWW_AUTHENTICATE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            let token = self.token(challenge).await?;
            response = request().bearer_auth(token).send().await?;
        }
        ensure!(
            response.status().is_success(),
            "the registry answered {} for {}@{digest}",
            response.status(),
            self.name
        );
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            body.extend_from_slice(&chunk);
            ensure!(
                body.len() <= MAX_MANIFEST_BYTES,
                "the registry answer is too large"
            );
        }
        ensure!(
            sha256(&body) == digest,
            "the registry returned content that does not match {digest}"
        );
        serde_json::from_slice(&body).context("reading the registry answer")
    }
}

/// Confirm the registry holds `digest` and that it is an image for `platform`.
async fn verify(
    repository: &str,
    digest: &str,
    platform: &str,
    login: Option<Login>,
) -> Result<()> {
    let remote = Remote::new(repository, login)?;
    let (os, arch) = platform.split_once('/').context("invalid platform")?;
    let mut manifest = remote.get("manifests", digest).await?;
    if let Some(entries) = manifest["manifests"].as_array() {
        let child = entries
            .iter()
            .find(|m| m["platform"]["os"] == os && m["platform"]["architecture"] == arch)
            .and_then(|m| m["digest"].as_str())
            .with_context(|| format!("the pushed image has no {platform} variant"))?
            .to_string();
        manifest = remote.get("manifests", &child).await?;
    }
    let config = manifest["config"]["digest"]
        .as_str()
        .context("the pushed manifest is not an image")?;
    let config = remote.get("blobs", config).await?;
    let found = format!(
        "{}/{}",
        config["os"].as_str().unwrap_or("?"),
        config["architecture"].as_str().unwrap_or("?")
    );
    ensure!(
        found == platform,
        "the pushed image is {found}, not {platform}"
    );
    Ok(())
}

/// The platform of this controller's engine, where the image will run.
fn local_platform() -> Result<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Ok("linux/amd64"),
        "aarch64" => Ok("linux/arm64"),
        other => bail!("remote builds are not supported on {other}"),
    }
}

/// Checked both during planning and just before packing the checkout.
pub(crate) async fn target_platform(
    db: &sqlx::SqlitePool,
    builder: &str,
    runtime: Option<&str>,
) -> Result<String> {
    async fn reported(db: &sqlx::SqlitePool, id: &str) -> Result<String> {
        sqlx::query_scalar::<_, Option<String>>(
            "SELECT platform FROM machine_state WHERE server_id=?",
        )
        .bind(id)
        .fetch_one(db)
        .await?
        .context("machine has not reported its platform")
    }
    let platform = match runtime {
        Some(id) => reported(db, id).await?,
        None => local_platform()?.to_owned(),
    };
    let actual = reported(db, builder).await?;
    ensure!(
        actual == platform,
        "builder platform {actual} does not match runtime {platform}"
    );
    Ok(platform)
}

pub struct BuildRequest<'a> {
    pub machine_id: &'a str,
    pub deployment_id: &'a str,
    pub project_id: &'a str,
    pub app_id: &'a str,
    /// A checkout of `commit`.
    pub checkout: &'a Path,
    /// Holds the archive until the build ends.
    pub work_dir: &'a Path,
    pub dockerfile: &'a str,
    pub commit: &'a str,
    /// Must be non-secret: they are stored and sent as they are.
    pub build_args: BTreeMap<String, String>,
}

/// Build on the pinned machine and return the verified `repository@digest`.
pub async fn build(
    state: &AppState,
    registry: &Registry,
    request: BuildRequest<'_>,
    log: &LogSink,
) -> Result<String> {
    // Explain missing grants before packing source. Enqueue rechecks under lock.
    let granted: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM machine_grants WHERE server_id = ? AND project_id = ?)",
    )
    .bind(request.machine_id)
    .bind(request.project_id)
    .fetch_one(&state.db)
    .await?;
    ensure!(
        granted,
        "this project has no grant for its build machine. Ask an owner to restore project access or select another builder"
    );
    ensure!(
        state
            .caches
            .machines
            .schedulable(request.machine_id, Capability::Build),
        "this app's build machine is not available (offline, draining or revoked). \
         Bring it back or change where the app builds"
    );
    let runtime: Option<String> =
        sqlx::query_scalar("SELECT server_id FROM app_run_placement WHERE app_id=?")
            .bind(request.app_id)
            .fetch_optional(&state.db)
            .await?;
    let target = target_platform(&state.db, request.machine_id, runtime.as_deref()).await?;
    let platform = target.as_str();
    let repository = registry.repository(request.project_id, request.app_id)?;

    // Agents download by path, and `--data-dir` may be relative.
    let path = fs::canonicalize(request.work_dir)?.join("source.tar.zst");
    let (from, to) = (request.checkout.to_path_buf(), path.clone());
    let (archive_bytes, archive_sha256) =
        tokio::task::spawn_blocking(move || archive(&from, &to, MAX_SOURCE_BYTES))
            .await?
            .context("archiving the source")?;
    let payload = BuildPayload {
        project_id: request.project_id.into(),
        source_commit: request.commit.into(),
        archive_sha256,
        archive_bytes,
        dockerfile: request.dockerfile.into(),
        platform: platform.into(),
        repository: repository.clone(),
        build_args: request.build_args,
        // The agent lowers these to its own limits.
        limits: BuildLimits {
            memory_mb: 4096,
            cpu_millis: 4000,
            timeout_ms: BUILD_DEADLINE.as_millis() as u64,
            max_source_bytes: MAX_SOURCE_BYTES,
        },
    };

    let mut attempt = 1;
    let artifact = loop {
        let job = jobs::enqueue(
            &state.db,
            NewJob {
                machine_id: request.machine_id.into(),
                deployment_id: request.deployment_id.into(),
                generation: 1,
                build: payload.clone(),
                source: path.clone(),
                deadline: BUILD_DEADLINE,
            },
        )
        .await
        .context("queuing the remote build")?;
        match follow(&state.db, &job, log).await? {
            JobResult::Succeeded { artifact } => break artifact,
            JobResult::Failed {
                code: FailureCode::Interrupted,
                message,
            } if attempt < MAX_ATTEMPTS => {
                log.line(
                    "build",
                    format!("Build interrupted ({message}); trying again"),
                )
                .await;
                attempt += 1;
            }
            JobResult::Failed { code, message } => {
                bail!("the remote build failed ({code:?}): {message}")
            }
            JobResult::Canceled => bail!("the remote build was canceled"),
        }
    };
    ensure!(
        artifact.repository == repository
            && artifact.platform == platform
            && artifact.source_commit == payload.source_commit,
        "the builder returned an image for a different request"
    );
    verify(
        &repository,
        &artifact.digest,
        platform,
        registry.login.clone(),
    )
    .await
    .context("verifying the pushed image")?;
    Ok(format!("{repository}@{}", artifact.digest))
}

/// Wait for a job, copying its log into the deployment's.
async fn follow(db: &sqlx::SqlitePool, job: &str, log: &LogSink) -> Result<JobResult> {
    let wait = jobs::wait(db, job);
    tokio::pin!(wait);
    let mut after = 0;
    loop {
        let done = tokio::select! {
            result = &mut wait => Some(result?),
            _ = tokio::time::sleep(Duration::from_millis(500)) => None,
        };
        let (_, lines) = jobs::logs(db, job, after).await?;
        for line in lines {
            after = line.seq;
            log.line("build", line.text).await;
        }
        if let Some(result) = done {
            return Ok(result);
        }
    }
}

/// Pull a built image by digest with this controller's registry login.
pub async fn pull(state: &AppState, image: &str, log: &LogSink) -> Result<()> {
    ensure!(
        image.contains("@sha256:"),
        "built images are pulled by digest only"
    );
    log.enter("pull");
    log.line("build", format!("Pulling {image}")).await;
    match load_login(host_of(image))? {
        Some(login) => {
            state
                .runtime
                .pull_with_login(image, &login.username, &login.password, log)
                .await
        }
        None => state.runtime.pull(image, log).await,
    }
}

/// Stop a finished deployment's remote work, so a late image cannot be used.
pub async fn cancel_jobs(db: &sqlx::SqlitePool, deployment_id: &str) {
    let live: Result<Vec<String>, _> = sqlx::query_scalar(
        "SELECT job_id FROM machine_jobs WHERE deployment_id = ?
         AND state IN ('queued','assigned','running','reconciling')",
    )
    .bind(deployment_id)
    .fetch_all(db)
    .await;
    let canceled = async {
        for job in live? {
            jobs::cancel(db, &job).await?;
        }
        anyhow::Ok(())
    };
    if let Err(e) = canceled.await {
        tracing::warn!("could not cancel a remote build: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::{
            Arc, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    use async_trait::async_trait;
    use axum::{
        extract::{Path as UrlPath, State},
        http::{HeaderMap, StatusCode, header},
        response::{IntoResponse, Response},
        routing::get,
    };
    use hoplet_agent::{
        identity,
        runner::{Agent, Executor, JobError, LogSink as AgentLog},
        source::{HttpSource, Source},
        transport,
    };
    use hoplet_agent_protocol::{Artifact, JobSpec, RegistryCredential};
    use hoplet_api::{MachineConnectivity, MachineRole};

    use super::*;
    use crate::{
        machines::{self, enrollment},
        state::test_support::test_state,
    };

    const AUTH: &str = "Basic dXNlcjpwYTpzcw=="; // user:pa:ss

    #[derive(Default)]
    struct FakeRegistry {
        /// `name/manifests/<digest>` or `name/blobs/<digest>`.
        objects: Mutex<HashMap<String, Vec<u8>>>,
    }

    impl FakeRegistry {
        fn put(&self, name: &str, kind: &str, body: &[u8]) -> String {
            let digest = sha256(body);
            self.objects
                .lock()
                .unwrap()
                .insert(format!("{name}/{kind}/{digest}"), body.to_vec());
            digest
        }

        fn image(&self, name: &str, arch: &str) -> String {
            let config = format!(r#"{{"os":"linux","architecture":"{arch}"}}"#);
            let config = self.put(name, "blobs", config.as_bytes());
            let manifest = format!(r#"{{"config":{{"digest":"{config}"}}}}"#);
            self.put(name, "manifests", manifest.as_bytes())
        }
    }

    /// A Bearer-token registry, the harder of the two auth schemes.
    async fn registry() -> (Arc<FakeRegistry>, String) {
        let fake = Arc::new(FakeRegistry::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let realm = format!("http://{host}/token");
        let router = axum::Router::new()
            .route(
                "/token",
                get(async |headers: HeaderMap| -> Response {
                    if headers
                        .get(header::AUTHORIZATION)
                        .is_some_and(|v| v == AUTH)
                    {
                        r#"{"token":"t0k"}"#.into_response()
                    } else {
                        StatusCode::UNAUTHORIZED.into_response()
                    }
                }),
            )
            .route(
                "/v2/{*path}",
                get(
                    move |State(fake): State<Arc<FakeRegistry>>,
                          headers: HeaderMap,
                          UrlPath(path): UrlPath<String>| {
                        let challenge = format!(r#"Bearer realm="{realm}",service="fake""#);
                        async move {
                            if !headers
                                .get(header::AUTHORIZATION)
                                .is_some_and(|v| v == "Bearer t0k")
                            {
                                return (
                                    StatusCode::UNAUTHORIZED,
                                    [(header::WWW_AUTHENTICATE, challenge)],
                                )
                                    .into_response();
                            }
                            match fake.objects.lock().unwrap().get(&path) {
                                Some(body) => body.clone().into_response(),
                                None => StatusCode::NOT_FOUND.into_response(),
                            }
                        }
                    },
                ),
            )
            .with_state(fake.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        (fake, host)
    }

    fn login() -> Option<Login> {
        Some(Login {
            username: "user".into(),
            password: "pa:ss".into(),
        })
    }

    #[tokio::test]
    async fn token_challenge_cannot_redirect_credentials_to_another_origin() {
        let remote = Remote::new(
            "127.0.0.1:5000/demo",
            Some(Login {
                username: "test".into(),
                password: "secret".into(),
            }),
        )
        .unwrap();
        for realm in [
            "https://other.invalid/token",
            "http://127.0.0.1:5001/token",
            "http://user@127.0.0.1:5000/token",
        ] {
            let error = remote
                .token(&format!(r#"Bearer realm="{realm}""#))
                .await
                .unwrap_err();
            assert!(error.to_string().contains("registry origin"));
        }
    }

    #[test]
    fn docker_hub_flat_names_and_login() {
        let hub = Registry::parse("docker.io/acme").unwrap();
        assert_eq!(
            hub.repository("p1", "web").unwrap(),
            "docker.io/acme/p2-p1-web"
        );
        assert_ne!(
            hub.repository("a-b", "c").unwrap(),
            hub.repository("a", "b-c").unwrap()
        );
        let config = r#"{"auths":{"https://index.docker.io/v1/":{"auth":"dTpw"}}}"#;
        assert!(parse_login(config, "docker.io").unwrap().is_some());
        assert!(parse_login(config, "another.example").unwrap().is_none());
    }

    #[test]
    fn registry_setting_needs_a_host_and_a_namespace() {
        for ok in [
            "ghcr.io/acme",
            "localhost:5000/hoplet/",
            "r.example.com/a/b",
        ] {
            assert!(Registry::parse(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "ghcr.io",
            "acme/images",
            "https://ghcr.io/acme",
            "ghcr.io/Acme",
            "ghcr.io/acme:tag",
            "docker.io/acme/nested",
        ] {
            assert!(Registry::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(
            Registry::parse("ghcr.io/acme/")
                .unwrap()
                .repository("P1", "a1")
                .unwrap(),
            "ghcr.io/acme/p1/a1"
        );
    }

    #[test]
    fn docker_logins_are_read_for_the_exact_host() {
        let config = r#"{"auths":{"ghcr.io":{"auth":"dXNlcjpwYTpzcw=="},
            "https://r.example.com":{"auth":"dXNlcjpwYTpzcw=="}}}"#;
        assert_eq!(parse_login(config, "ghcr.io").unwrap(), login());
        assert_eq!(parse_login(config, "r.example.com").unwrap(), login());
        assert_eq!(parse_login(config, "evil-ghcr.io").unwrap(), None);
        assert!(parse_login("not json", "ghcr.io").is_err());
    }

    #[test]
    fn archive_preserves_safe_links_and_excludes_git_data() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        let long = "n".repeat(160);
        std::fs::create_dir_all(src.join(".git")).unwrap();
        std::fs::create_dir_all(src.join("sub/.git")).unwrap();
        std::fs::write(src.join(".git/config"), "token").unwrap();
        std::fs::write(src.join("sub/.git/config"), "token").unwrap();
        std::fs::write(src.join("Dockerfile"), "FROM scratch").unwrap();
        std::fs::write(src.join("sub").join(&long), "x").unwrap();

        std::os::unix::fs::symlink("../Dockerfile", src.join("sub/config")).unwrap();
        let tar = dir.path().join("a.tar.zst");
        let (bytes, hash) = archive(&src, &tar, 1 << 20).unwrap();
        let written = std::fs::read(&tar).unwrap();
        assert_eq!(bytes, written.len() as u64);
        assert_eq!(format!("sha256:{hash}"), sha256(&written));
        // The agent's own extractor accepts it.
        let out = dir.path().join("out");
        std::fs::create_dir(&out).unwrap();
        hoplet_agent::source::unpack(&tar, &out, 1 << 20)
            .map_err(|e| e.message)
            .unwrap();
        assert!(out.join("Dockerfile").is_file() && out.join("sub").join(&long).is_file());
        assert_eq!(
            std::fs::read_link(out.join("sub/config")).unwrap(),
            Path::new("../Dockerfile")
        );
        assert!(!out.join(".git").exists() && !out.join("sub/.git").exists());

        assert!(archive(&src, &tar, 4).is_err(), "over the size limit");
        std::os::unix::fs::symlink("/etc/passwd", src.join("link")).unwrap();
        assert!(archive(&src, &tar, 1 << 20).is_err());
    }

    #[tokio::test]
    async fn verification_checks_digest_and_platform() {
        let (fake, host) = registry().await;
        let repo = format!("{host}/ns/app");
        let good = fake.image("ns/app", "amd64");
        let check = async |digest: &str, login| verify(&repo, digest, "linux/amd64", login).await;
        check(&good, login()).await.unwrap();
        assert!(check(&good, None).await.is_err(), "no login");

        let wrong = fake.image("ns/app", "arm64");
        let e = check(&wrong, login()).await.unwrap_err();
        assert!(e.to_string().contains("linux/arm64"), "{e:#}");

        // The registry answers a digest with different bytes.
        let lie = format!("sha256:{}", "0".repeat(64));
        let body = fake.objects.lock().unwrap()[&format!("ns/app/manifests/{good}")].clone();
        fake.objects
            .lock()
            .unwrap()
            .insert(format!("ns/app/manifests/{lie}"), body);
        assert!(check(&lie, login()).await.is_err());
        assert!(check("latest", login()).await.is_err());

        let index = format!(
            r#"{{"manifests":[{{"digest":"{good}","platform":{{"os":"linux","architecture":"amd64"}}}}]}}"#
        );
        let index = fake.put("ns/app", "manifests", index.as_bytes());
        check(&index, login()).await.unwrap();
    }

    /// Fetches and unpacks the real archive, then "pushes" to the fake registry.
    struct FakeBuilder {
        source: Arc<dyn Source>,
        registry: Arc<FakeRegistry>,
        runs: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl Executor for FakeBuilder {
        async fn execute(
            &self,
            job: &JobSpec,
            _: Option<RegistryCredential>,
            log: &AgentLog,
        ) -> Result<Artifact, JobError> {
            // The first run dies mid-job; a new attempt is safe.
            if self.runs.fetch_add(1, Ordering::SeqCst) == 0 {
                return Err(JobError::new(FailureCode::Interrupted, "agent stopped"));
            }
            let dir = tempfile::tempdir().unwrap();
            let tar = dir.path().join("s.tar.zst");
            self.source.fetch(&job.job_id, &job.build, &tar).await?;
            hoplet_agent::source::unpack(&tar, dir.path(), 1 << 20)?;
            let text = std::fs::read_to_string(dir.path().join(&job.build.dockerfile)).unwrap();
            log.line(hoplet_agent_protocol::LogStream::Build, &text);
            let name = job.build.repository.split_once('/').unwrap().1;
            let arch = job.build.platform.split_once('/').unwrap().1;
            Ok(Artifact {
                repository: job.build.repository.clone(),
                digest: self.registry.image(name, arch),
                platform: job.build.platform.clone(),
                source_commit: job.build.source_commit.clone(),
                job_id: job.job_id.clone(),
            })
        }

        async fn engine(&self) -> Option<String> {
            Some("test 1".into())
        }
    }

    #[tokio::test]
    async fn machines_remote_build_runs_on_a_real_agent() {
        let (_dir, state, _) = test_state().await;
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let url = format!("https://127.0.0.1:{port}");
        machines::listen(
            state.clone(),
            format!("127.0.0.1:{port}").parse().unwrap(),
            &url,
        )
        .await
        .unwrap();
        let id = machines::create(&state, "org", "build-1", &[MachineRole::Build])
            .await
            .unwrap();
        sqlx::query("INSERT INTO machine_grants (org_id, server_id, project_id) VALUES ('org', ?, 'project')")
            .bind(&id)
            .execute(&state.db)
            .await
            .unwrap();

        let (fake, host) = registry().await;
        let registry = Registry {
            login: login(),
            ..Registry::parse(&format!("{host}/ns")).unwrap()
        };
        let work = tempfile::tempdir().unwrap();
        let checkout = work.path().join("src");
        std::fs::create_dir(&checkout).unwrap();
        std::fs::write(checkout.join("Dockerfile"), "FROM scratch").unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        let log = LogSink::new(tx);
        let request = |deployment: &'static str| BuildRequest {
            machine_id: &id,
            deployment_id: deployment,
            project_id: "project",
            app_id: "app",
            checkout: &checkout,
            work_dir: work.path(),
            dockerfile: "Dockerfile",
            commit: "0123456789abcdef",
            build_args: Default::default(),
        };

        let offline = build(&state, &registry, request("d0"), &log).await;
        assert!(offline.unwrap_err().to_string().contains("not available"));

        let agent_dir = tempfile::tempdir().unwrap();
        let endpoint = state.caches.machines.endpoint().unwrap();
        let (invitation, _) = enrollment::invite(&state, &endpoint.ca, "org", &id, "owner")
            .await
            .map(|i| (i.0, ()))
            .unwrap();
        let config = identity::join(
            &url,
            &invitation,
            &agent_dir.path().join("agent.json"),
            &agent_dir.path().join("state"),
        )
        .await
        .unwrap();
        let tls = transport::tls_config(&config).unwrap();
        let runs = Arc::new(AtomicUsize::new(0));
        let executor = Arc::new(FakeBuilder {
            source: Arc::new(HttpSource::new(&config.controller_url, tls.clone()).unwrap()),
            registry: fake,
            runs: runs.clone(),
        });
        let agent = Agent::open(config, executor).await.unwrap();
        tokio::spawn(async move { transport::run(agent, tls).await.map(|_| ()) });
        for _ in 0..200 {
            let machine = machines::get(&state, "org", &id).await.unwrap();
            if machine.connectivity == MachineConnectivity::Ready {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }

        let image = tokio::time::timeout(
            Duration::from_secs(60),
            build(&state, &registry, request("d1"), &log),
        )
        .await
        .expect("build finishes")
        .unwrap();
        assert!(
            image.starts_with(&format!("{host}/ns/project/app@sha256:")),
            "{image}"
        );
        assert_eq!(runs.load(Ordering::SeqCst), 2, "one retry");
        let mut lines = Vec::new();
        while let Ok(msg) = rx.try_recv() {
            lines.push(msg.line);
        }
        assert!(lines.iter().any(|l| l == "FROM scratch"), "{lines:?}");

        // A canceled deployment's job can no longer win.
        sqlx::query("UPDATE machine_jobs SET state = 'queued', result_json = NULL WHERE deployment_id = 'd1'")
            .execute(&state.db)
            .await
            .unwrap();
        cancel_jobs(&state.db, "d1").await;
        let live: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM machine_jobs WHERE deployment_id = 'd1' AND state = 'queued'",
        )
        .fetch_one(&state.db)
        .await
        .unwrap();
        assert_eq!(live, 0);
    }
}
