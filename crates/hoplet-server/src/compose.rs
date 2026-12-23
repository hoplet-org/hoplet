//! Docker Compose / Podman Compose stack deployment and lifecycle support.
//!
//! Each compose-backed app has a persistent staging directory at:
//!   `<data_dir>/compose/<app_id>/`
//! containing its checked-out/uploaded source, `.hoplet.env` (0600), and
//! `.hoplet.compose.override.json` (valid YAML 1.2).
//!
//! Hoplet inspects the user's compose file via `<engine> compose config --format json`,
//! selects the primary ingress service (explicit `compose_service` or auto-detected),
//! attaches Hoplet labels to every service so stop/delete/recovery track the whole stack,
//! connects the ingress service to Hoplet's project network (preserving all compose networks),
//! and publishes a dedicated `127.0.0.1:<port>` loopback binding for Caddy.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::{
    deploy::{LABEL_APP, LABEL_DEPLOYMENT, LABEL_MANAGED, project_network, validate_relative_path},
    runtime::{LogSink, docker::allocate_loopback_port},
    state::AppState,
};

pub const DEFAULT_COMPOSE_FILE: &str = "docker-compose.yml";

pub const COMPOSE_CANDIDATES: &[&str] = &[
    "docker-compose.yml",
    "docker-compose.yaml",
    "compose.yml",
    "compose.yaml",
];

pub const LABEL_COMPOSE_PROJECT: &str = "hoplet.compose.project";
pub const LABEL_COMPOSE_SERVICE: &str = "hoplet.compose.service";

const OVERRIDE_FILENAME: &str = ".hoplet.compose.override.json";
const ENV_FILENAME: &str = ".hoplet.env";
const SERVICES_META_FILENAME: &str = ".hoplet.compose.services.json";
const COMPOSE_CONFIG_TIMEOUT: Duration = Duration::from_secs(60);
const COMPOSE_UP_TIMEOUT: Duration = Duration::from_secs(25 * 60);
const COMPOSE_DOWN_TIMEOUT: Duration = Duration::from_secs(120);
const COMPOSE_ACTION_TIMEOUT: Duration = Duration::from_secs(120);

/// Deterministic, engine-safe Compose project name derived from `app_id`.
pub fn compose_project_name(app_id: &str) -> String {
    let clean: String = app_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let suffix = if clean.is_empty() {
        "app".to_string()
    } else {
        clean
    };
    format!("hoplet-{suffix}")
}

/// Persistent staging directory for a compose-backed app.
pub fn app_compose_dir(data_dir: &Path, app_id: &str) -> PathBuf {
    data_dir.join("compose").join(app_id)
}

/// Validate an optional explicit compose service name.
pub fn validate_compose_service(name: &str) -> Result<(), &'static str> {
    let name = name.trim();
    if name.is_empty() || name.len() > 128 {
        return Err("the compose service name must be between 1 and 128 characters");
    }
    if name.starts_with('-') {
        return Err("the compose service name cannot start with a dash");
    }
    if name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        Ok(())
    } else {
        Err("the compose service name may only use letters, digits, dots, dashes, and underscores")
    }
}

/// Resolve the compose file inside `root`. When `requested` is the default
/// (`docker-compose.yml`), also checks `docker-compose.yaml`, `compose.yml`,
/// and `compose.yaml` in order. Refuses symbolic links.
pub async fn resolve_compose_file(root: &Path, requested: &str) -> Result<String> {
    let req = requested.trim();
    let req = if req.is_empty() {
        DEFAULT_COMPOSE_FILE
    } else {
        req
    };
    validate_relative_path(req).map_err(|m| anyhow!(m))?;

    let candidates: Vec<&str> = if req == DEFAULT_COMPOSE_FILE {
        COMPOSE_CANDIDATES.to_vec()
    } else {
        vec![req]
    };

    for candidate in candidates {
        match tokio::fs::symlink_metadata(root.join(candidate)).await {
            Ok(m) if m.file_type().is_symlink() => {
                bail!("the compose file {candidate} cannot be a symbolic link");
            }
            Ok(m) if m.is_file() => return Ok(candidate.to_string()),
            _ => {}
        }
    }

    if req == DEFAULT_COMPOSE_FILE {
        bail!(
            "no Docker Compose file found (checked {}). Set the compose file path in app settings",
            COMPOSE_CANDIDATES.join(", ")
        );
    }
    bail!("no Docker Compose file found at {req} in the repository")
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ParsedComposeConfig {
    #[serde(default)]
    pub services: BTreeMap<String, ParsedComposeService>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ParsedComposeService {
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub ports: Vec<ParsedComposePort>,
    #[serde(default)]
    pub expose: Vec<Value>,
    #[serde(default)]
    pub networks: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ParsedComposePort {
    #[serde(default)]
    pub target: Option<u16>,
}

impl ParsedComposeService {
    pub fn declared_ports(&self) -> Vec<u16> {
        let mut out = Vec::new();
        for p in &self.ports {
            if let Some(t) = p.target
                && t > 0
                && !out.contains(&t)
            {
                out.push(t);
            }
        }
        for v in &self.expose {
            let parsed = match v {
                Value::Number(n) => n.as_u64().and_then(|u| u16::try_from(u).ok()),
                Value::String(s) => s.split('/').next().unwrap_or(s).trim().parse::<u16>().ok(),
                _ => None,
            };
            if let Some(t) = parsed
                && t > 0
                && !out.contains(&t)
            {
                out.push(t);
            }
        }
        out.sort_unstable();
        out
    }

    fn exposes_port(&self, port: u16) -> bool {
        self.declared_ports().contains(&port)
    }

    fn has_any_port(&self) -> bool {
        !self.ports.is_empty() || !self.expose.is_empty()
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, Deserialize)]
struct StagedComposeMeta {
    pub resolved_file: String,
    pub primary_service: String,
    pub services: BTreeMap<String, StagedServiceMeta>,
}

#[derive(Debug, Clone, Default, serde::Serialize, Deserialize)]
struct StagedServiceMeta {
    pub image: Option<String>,
    pub ports: Vec<u16>,
}

/// Pick the compose service that receives HTTP/domain traffic and health checks.
pub fn select_primary_service(
    config: &ParsedComposeConfig,
    explicit: Option<&str>,
    app_port: u16,
    app_slug: &str,
    app_name: &str,
) -> Result<String> {
    if config.services.is_empty() {
        bail!("the Docker Compose file defines no services");
    }

    if let Some(wanted) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        if config.services.contains_key(wanted) {
            return Ok(wanted.to_string());
        }
        let available: Vec<&str> = config.services.keys().map(String::as_str).collect();
        bail!(
            "compose service `{wanted}` was not found in the compose file (available services: {})",
            available.join(", ")
        );
    }

    if config.services.len() == 1 {
        return Ok(config.services.keys().next().unwrap().clone());
    }

    // 1. Service exposing the configured app port.
    if let Some((name, _)) = config
        .services
        .iter()
        .find(|(_, svc)| svc.exposes_port(app_port))
    {
        return Ok(name.clone());
    }

    // 2. Service matching the app's name/slug or conventional web names.
    let preferred_names = [
        app_slug.to_ascii_lowercase(),
        app_name.to_ascii_lowercase(),
        "app".into(),
        "web".into(),
        "api".into(),
        "frontend".into(),
        "server".into(),
        "backend".into(),
    ];
    for candidate in &preferred_names {
        if let Some((name, _)) = config
            .services
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(candidate))
        {
            return Ok(name.clone());
        }
    }

    // 3. First service with any ports or expose declarations.
    if let Some((name, _)) = config.services.iter().find(|(_, svc)| svc.has_any_port()) {
        return Ok(name.clone());
    }

    // 4. Deterministic fallback: first service alphabetically.
    Ok(config.services.keys().next().unwrap().clone())
}

/// Format environment variables into a dotenv file compatible with `docker compose --env-file`
/// and service `env_file:`.
pub fn format_env_file(env: &[(String, String)]) -> String {
    let mut out = String::new();
    for (k, v) in env {
        let needs_quotes = v.is_empty()
            || v.chars().any(|c| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '\\' | '#' | '$' | '`' | '=')
            });
        if needs_quotes {
            let escaped = v
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\r', "\\r");
            out.push_str(&format!("{k}=\"{escaped}\"\n"));
        } else {
            out.push_str(&format!("{k}={v}\n"));
        }
    }
    out
}

pub struct OverrideParams<'a> {
    pub app_id: &'a str,
    pub app_slug: &'a str,
    pub deployment_id: &'a str,
    pub compose_project: &'a str,
    pub project_net: &'a str,
    pub primary_service: &'a str,
    pub container_port: u16,
    pub host_port: u16,
    pub env_file_path: Option<&'a Path>,
    /// Additional `(service_name, container_port, host_port)` loopback bindings for multi-service domain routing.
    pub extra_ports: &'a [(String, u16, u16)],
}

/// Build the Hoplet Compose override document (serialized as JSON, which is valid YAML 1.2).
///
/// - Labels every service in `config` with `hoplet.managed`, `hoplet.app`, `hoplet.deployment`,
///   `hoplet.compose.project`, and `hoplet.compose.service`.
/// - Attaches `primary_service` (and any service targeted by a domain) to Hoplet's external `project_net`,
///   preserving every existing network so inter-service DNS inside the compose stack keeps working.
/// - Publishes `127.0.0.1:<host_port>:<container_port>/tcp` on `primary_service` and for any
///   additional `(service, container_port)` pairs targeted by domains.
/// - Optionally attaches `env_file` to `primary_service`.
pub fn build_hoplet_override(config: &ParsedComposeConfig, params: &OverrideParams<'_>) -> Value {
    let mut services_map = Map::new();

    for (svc_name, svc) in &config.services {
        let mut svc_obj = Map::new();
        svc_obj.insert(
            "labels".into(),
            json!({
                LABEL_MANAGED: "true",
                LABEL_APP: params.app_id,
                LABEL_DEPLOYMENT: params.deployment_id,
                LABEL_COMPOSE_PROJECT: params.compose_project,
                LABEL_COMPOSE_SERVICE: svc_name,
            }),
        );

        let is_primary = svc_name == params.primary_service;
        let mut ports_list: Vec<Value> = Vec::new();
        let mut seen_targets: Vec<u16> = Vec::new();

        if is_primary {
            seen_targets.push(params.container_port);
            ports_list.push(json!({
                "mode": "ingress",
                "target": params.container_port,
                "published": params.host_port.to_string(),
                "host_ip": "127.0.0.1",
                "protocol": "tcp",
            }));
        }

        for (target_svc, cport, hport) in params.extra_ports {
            if target_svc == svc_name && !seen_targets.contains(cport) {
                seen_targets.push(*cport);
                ports_list.push(json!({
                    "mode": "ingress",
                    "target": *cport,
                    "published": hport.to_string(),
                    "host_ip": "127.0.0.1",
                    "protocol": "tcp",
                }));
            }
        }

        if is_primary {
            // Preserve all existing compose networks (defaulting to `default`) so adding
            // Hoplet's external project network never disconnects sibling compose services.
            let mut nets = Map::new();
            if svc.networks.is_empty() {
                nets.insert("default".into(), json!({}));
            } else {
                for net_name in svc.networks.keys() {
                    nets.insert(net_name.clone(), json!({}));
                }
            }
            nets.insert(
                "hoplet_project".into(),
                json!({ "aliases": [params.app_slug] }),
            );
            svc_obj.insert("networks".into(), Value::Object(nets));

            if let Some(env_file) = params.env_file_path {
                svc_obj.insert("env_file".into(), json!([env_file.display().to_string()]));
            }
        }

        if !ports_list.is_empty() {
            svc_obj.insert("ports".into(), Value::Array(ports_list));
        }

        services_map.insert(svc_name.clone(), Value::Object(svc_obj));
    }

    json!({
        "networks": {
            "hoplet_project": {
                "name": params.project_net,
                "external": true,
            }
        },
        "services": services_map,
    })
}

pub struct ComposeUpOutcome {
    pub primary_service: String,
    pub primary_container_id: String,
    pub host_port: u16,
    pub resolved_file: String,
    pub service_names: Vec<String>,
}

/// Prepare a `docker compose` or `podman compose` command pinned to Hoplet's engine socket.
fn compose_command(
    engine_name: &str,
    socket: Option<&str>,
    workdir: &Path,
) -> tokio::process::Command {
    let bin = if engine_name == "podman" {
        "podman"
    } else {
        "docker"
    };
    let mut cmd = tokio::process::Command::new(bin);
    cmd.arg("compose").current_dir(workdir);
    if let Some(sock) = socket {
        let uri = if sock.starts_with("unix://") {
            sock.to_string()
        } else {
            format!("unix://{sock}")
        };
        if engine_name == "podman" {
            cmd.env("CONTAINER_HOST", &uri);
        }
        cmd.env("DOCKER_HOST", &uri);
    }
    cmd.env("COMPOSE_IGNORE_ORPHANS", "false")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    cmd
}

async fn write_env_file_0600(path: &Path, content: &str) -> Result<()> {
    tokio::fs::write(path, content)
        .await
        .with_context(|| format!("writing {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).await?;
    }
    Ok(())
}

/// Inspect, generate Hoplet's override, and bring up a compose stack in `work_dir`.
#[allow(clippy::too_many_arguments)]
pub async fn compose_up(
    state: &AppState,
    work_dir: &Path,
    compose_path: &str,
    compose_service: Option<&str>,
    app_id: &str,
    app_name: &str,
    app_slug: &str,
    project_id: &str,
    deployment_id: &str,
    container_port: u16,
    env: &[(String, String)],
    build_images: bool,
    log: &LogSink,
) -> Result<ComposeUpOutcome> {
    let engine = state.runtime.info().await?;
    let socket = state.runtime.socket_path();
    let project_name = compose_project_name(app_id);
    let resolved_file = resolve_compose_file(work_dir, compose_path).await?;
    let compose_file_abs = work_dir.join(&resolved_file);
    let compose_base_dir = compose_file_abs.parent().unwrap_or(work_dir);

    let env_file_path = work_dir.join(ENV_FILENAME);
    let env_content = format_env_file(env);
    write_env_file_0600(&env_file_path, &env_content).await?;

    log.line(
        "build",
        format!("Validating Docker Compose file `{resolved_file}` (project `{project_name}`)"),
    )
    .await;

    // 1. Validate & resolve compose config as JSON.
    let mut cfg_cmd = compose_command(&engine.name, socket, compose_base_dir);
    cfg_cmd
        .args(["-p", &project_name, "-f"])
        .arg(&compose_file_abs)
        .arg("--env-file")
        .arg(&env_file_path)
        .args(["config", "--format", "json"]);
    let cfg_out = tokio::time::timeout(COMPOSE_CONFIG_TIMEOUT, cfg_cmd.output())
        .await
        .map_err(|_| anyhow!("`compose config` timed out after 60s"))?
        .with_context(|| {
            format!(
                "running `{} compose config`. Ensure Docker Compose v2 (or podman compose) is installed on the server",
                engine.name
            )
        })?;
    if !cfg_out.status.success() {
        let stderr = String::from_utf8_lossy(&cfg_out.stderr);
        for line in stderr.lines() {
            log.line("build", line).await;
        }
        bail!(
            "Docker Compose config validation failed for `{resolved_file}`: {}",
            stderr.trim()
        );
    }

    let parsed: ParsedComposeConfig = serde_json::from_slice(&cfg_out.stdout)
        .context("parsing `compose config --format json` output")?;
    let service_names: Vec<String> = parsed.services.keys().cloned().collect();
    let primary_service =
        select_primary_service(&parsed, compose_service, container_port, app_slug, app_name)?;

    log.line(
        "build",
        format!(
            "Compose services: {} · ingress service: `{primary_service}` (port {container_port})",
            service_names.join(", ")
        ),
    )
    .await;

    // 2. Ensure Hoplet's project network exists so compose can attach to it as external.
    let proj_net = project_network(project_id);
    state.runtime.ensure_network(&proj_net).await?;

    // 3. Pick stable loopback ports for the primary service AND any additional services/ports
    //    referenced by attached domains (so multi-service Caddy routes use pinned loopback ports).
    let pinned_port = allocate_loopback_port()
        .context("could not allocate a free loopback port for compose ingress")?;
    let domain_targets: Vec<(Option<String>, Option<i64>)> =
        sqlx::query_as("SELECT service_name, container_port FROM domains WHERE app_id = ?")
            .bind(app_id)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();
    let mut extra_ports: Vec<(String, u16, u16)> = Vec::new();
    for (svc_opt, cport_opt) in domain_targets {
        let target_svc = svc_opt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&primary_service);
        if !parsed.services.contains_key(target_svc) {
            continue;
        }
        let target_port = cport_opt
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p > 0)
            .or_else(|| {
                parsed
                    .services
                    .get(target_svc)
                    .and_then(|s| s.declared_ports().first().copied())
            })
            .unwrap_or(container_port);
        if target_svc == primary_service && target_port == container_port {
            continue;
        }
        if extra_ports
            .iter()
            .any(|(s, p, _)| s == target_svc && *p == target_port)
        {
            continue;
        }
        if let Some(hp) = allocate_loopback_port() {
            extra_ports.push((target_svc.to_string(), target_port, hp));
        }
    }

    let override_doc = build_hoplet_override(
        &parsed,
        &OverrideParams {
            app_id,
            app_slug,
            deployment_id,
            compose_project: &project_name,
            project_net: &proj_net,
            primary_service: &primary_service,
            container_port,
            host_port: pinned_port,
            // Catalog recipes explicitly map variables per service. Never forward
            // database administration credentials to the public container.
            env_file_path: (!env.is_empty()
                && crate::catalog_stacks::recipe(compose_path).is_none())
            .then_some(env_file_path.as_path()),
            extra_ports: &extra_ports,
        },
    );
    let override_path = work_dir.join(OVERRIDE_FILENAME);
    tokio::fs::write(&override_path, serde_json::to_vec_pretty(&override_doc)?)
        .await
        .context("writing Hoplet compose override file")?;

    // Persist parsed service metadata so the UI can inspect services/ports even when stopped.
    let meta = StagedComposeMeta {
        resolved_file: resolved_file.clone(),
        primary_service: primary_service.clone(),
        services: parsed
            .services
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    StagedServiceMeta {
                        image: v.image.clone(),
                        ports: v.declared_ports(),
                    },
                )
            })
            .collect(),
    };
    let _ = tokio::fs::write(
        work_dir.join(SERVICES_META_FILENAME),
        serde_json::to_vec_pretty(&meta).unwrap_or_default(),
    )
    .await;

    // 4. Bring the compose stack up, streaming output into deployment logs.
    log.line(
        "deploy",
        format!(
            "Running `{} compose up -d{}`",
            engine.name,
            if build_images { " --build" } else { "" }
        ),
    )
    .await;
    let mut up_cmd = compose_command(&engine.name, socket, compose_base_dir);
    up_cmd
        .args(["-p", &project_name, "-f"])
        .arg(&compose_file_abs)
        .arg("-f")
        .arg(&override_path)
        .arg("--env-file")
        .arg(&env_file_path)
        .args(["up", "-d", "--remove-orphans"]);
    if build_images {
        up_cmd.arg("--build");
    }
    run_compose_logged(up_cmd, COMPOSE_UP_TIMEOUT, log).await?;

    // 5. Find the primary service's container ID and bound loopback port.
    let primary_container_id = resolve_primary_container_id(
        state,
        &engine.name,
        socket,
        compose_base_dir,
        &project_name,
        &compose_file_abs,
        &override_path,
        &env_file_path,
        &primary_service,
        app_id,
    )
    .await?;

    let host_port = state
        .runtime
        .published_port(&primary_container_id, container_port)
        .await?
        .unwrap_or(pinned_port);

    Ok(ComposeUpOutcome {
        primary_service,
        primary_container_id,
        host_port,
        resolved_file,
        service_names,
    })
}

#[allow(clippy::too_many_arguments)]
async fn resolve_primary_container_id(
    state: &AppState,
    engine_name: &str,
    socket: Option<&str>,
    compose_base_dir: &Path,
    project_name: &str,
    compose_file: &Path,
    override_path: &Path,
    env_file: &Path,
    primary_service: &str,
    app_id: &str,
) -> Result<String> {
    let mut ps_cmd = compose_command(engine_name, socket, compose_base_dir);
    ps_cmd
        .args(["-p", project_name, "-f"])
        .arg(compose_file)
        .arg("-f")
        .arg(override_path)
        .arg("--env-file")
        .arg(env_file)
        .args(["ps", "-q", primary_service]);
    if let Ok(out) = tokio::time::timeout(Duration::from_secs(15), ps_cmd.output()).await
        && let Ok(out) = out
        && out.status.success()
        && let Some(cid) = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
    {
        return Ok(cid.to_string());
    }

    // Fallback: inspect containers carrying hoplet.app=<app_id> and matching hoplet.compose.service.
    for cid in state.runtime.list_by_label(LABEL_APP, app_id).await? {
        if let Ok(Some(info)) = state.runtime.inspect_container_full(&cid).await
            && info
                .labels
                .get(LABEL_COMPOSE_SERVICE)
                .is_some_and(|s| s == primary_service)
        {
            return Ok(cid);
        }
    }

    bail!(
        "compose service `{primary_service}` did not start a container. Check the deployment log above"
    )
}

/// Find the running (or latest) container ID for one service in a compose app.
pub async fn resolve_service_container(
    state: &AppState,
    app_id: &str,
    service: &str,
) -> Result<Option<String>> {
    let cids = state.runtime.list_by_label(LABEL_APP, app_id).await?;
    let mut fallback = None;
    for cid in cids {
        if let Ok(Some(info)) = state.runtime.inspect_container_full(&cid).await
            && info
                .labels
                .get(LABEL_COMPOSE_SERVICE)
                .is_some_and(|s| s == service)
        {
            if info.state == "running" {
                return Ok(Some(cid));
            }
            if fallback.is_none() {
                fallback = Some(cid);
            }
        }
    }
    Ok(fallback)
}

/// Return `(service_name, container_id)` pairs for every container belonging to a compose app.
pub async fn list_service_containers(
    state: &AppState,
    app_id: &str,
) -> Result<Vec<(String, String)>> {
    let cids = state.runtime.list_by_label(LABEL_APP, app_id).await?;
    let mut out = Vec::new();
    for cid in cids {
        if let Ok(Some(info)) = state.runtime.inspect_container_full(&cid).await {
            let svc = info
                .labels
                .get(LABEL_COMPOSE_SERVICE)
                .cloned()
                .unwrap_or_else(|| info.name.clone());
            out.push((svc, cid));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// Returns the service names from staged compose metadata if the stack has been deployed at least once.
pub async fn known_services(state: &AppState, app_id: &str) -> Option<Vec<String>> {
    let dir = app_compose_dir(&state.config.data_dir, app_id);
    let bytes = tokio::fs::read(dir.join(SERVICES_META_FILENAME))
        .await
        .ok()?;
    let meta: StagedComposeMeta = serde_json::from_slice(&bytes).ok()?;
    let names: Vec<String> = meta.services.keys().cloned().collect();
    (!names.is_empty()).then_some(names)
}

/// List all services in a Docker Compose app, merging staged compose metadata with live
/// container health, ports, and resource usage.
pub async fn list_services(
    state: &AppState,
    app_id: &str,
    configured_primary: Option<&str>,
) -> Result<Vec<hoplet_api::ComposeServiceStatus>> {
    let dir = app_compose_dir(&state.config.data_dir, app_id);
    let meta: Option<StagedComposeMeta> = tokio::fs::read(dir.join(SERVICES_META_FILENAME))
        .await
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());

    let primary_name = configured_primary
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| meta.as_ref().map(|m| m.primary_service.clone()));

    let mut by_service: BTreeMap<String, hoplet_api::ComposeServiceStatus> = BTreeMap::new();
    if let Some(m) = &meta {
        for (name, sm) in &m.services {
            by_service.insert(
                name.clone(),
                hoplet_api::ComposeServiceStatus {
                    name: name.clone(),
                    image: sm.image.clone(),
                    container_id: None,
                    status: "stopped".into(),
                    ports: sm.ports.clone(),
                    published_ports: Vec::new(),
                    restart_count: 0,
                    cpu_percent: None,
                    memory_bytes: None,
                    memory_limit: None,
                    is_primary: primary_name.as_deref() == Some(name.as_str()),
                },
            );
        }
    }

    let cids = state
        .runtime
        .list_by_label(LABEL_APP, app_id)
        .await
        .unwrap_or_default();
    for cid in cids {
        let Ok(Some(info)) = state.runtime.inspect_container_full(&cid).await else {
            continue;
        };
        let svc_name = info
            .labels
            .get(LABEL_COMPOSE_SERVICE)
            .cloned()
            .unwrap_or_else(|| info.name.clone());
        let health = state.runtime.health(&cid).await.ok().flatten();
        let usage = if info.state == "running" {
            state.runtime.usage(&cid).await.ok().flatten()
        } else {
            None
        };

        let mut ports: Vec<u16> = by_service
            .get(&svc_name)
            .map(|s| s.ports.clone())
            .unwrap_or_default();
        let mut published_ports = Vec::new();
        for p in &info.ports {
            if p.container_port > 0 && !ports.contains(&p.container_port) {
                ports.push(p.container_port);
            }
            if let Some(hp) = p.host_port
                && hp > 0
            {
                published_ports.push(hoplet_api::ComposePublishedPort {
                    container_port: p.container_port,
                    host_port: hp,
                    host_ip: p.host_ip.clone(),
                });
            }
        }
        ports.sort_unstable();

        let status = match health.as_ref().map(|h| &h.state) {
            Some(crate::runtime::ContainerState::Running) => "running".to_string(),
            Some(crate::runtime::ContainerState::Exited(_)) => "exited".to_string(),
            Some(crate::runtime::ContainerState::Other(s)) => s.to_ascii_lowercase(),
            Some(crate::runtime::ContainerState::Missing) => "stopped".to_string(),
            None => info.state.to_ascii_lowercase(),
        };

        by_service.insert(
            svc_name.clone(),
            hoplet_api::ComposeServiceStatus {
                name: svc_name.clone(),
                image: Some(info.image),
                container_id: Some(cid),
                status,
                ports,
                published_ports,
                restart_count: health.map(|h| h.restart_count).unwrap_or(0),
                cpu_percent: usage.map(|u| u.cpu_percent),
                memory_bytes: usage.map(|u| u.memory_bytes),
                memory_limit: usage.filter(|u| u.memory_limit > 0).map(|u| u.memory_limit),
                is_primary: primary_name.as_deref() == Some(svc_name.as_str()),
            },
        );
    }

    let mut out: Vec<_> = by_service.into_values().collect();
    out.sort_by(|a, b| {
        b.is_primary
            .cmp(&a.is_primary)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(out)
}

/// Start, stop, or restart a single service inside a deployed Docker Compose stack.
pub async fn service_action(
    state: &AppState,
    app_id: &str,
    compose_path: &str,
    service: &str,
    action: &str,
) -> Result<()> {
    validate_compose_service(service).map_err(|m| anyhow!(m))?;
    if !matches!(action, "start" | "stop" | "restart") {
        bail!("unsupported compose service action `{action}` (expected start, stop, or restart)");
    }
    let dir = app_compose_dir(&state.config.data_dir, app_id);
    if !dir.is_dir() {
        bail!("this compose stack has not been deployed yet. Deploy it first");
    }
    let resolved_file = resolve_compose_file(&dir, compose_path).await?;
    let compose_file_abs = dir.join(&resolved_file);
    let compose_base_dir = compose_file_abs.parent().unwrap_or(&dir);
    let override_path = dir.join(OVERRIDE_FILENAME);
    let env_file_path = dir.join(ENV_FILENAME);

    let engine = state.runtime.info().await?;
    let project_name = compose_project_name(app_id);
    let mut cmd = compose_command(&engine.name, state.runtime.socket_path(), compose_base_dir);
    cmd.args(["-p", &project_name, "-f"]).arg(&compose_file_abs);
    if override_path.is_file() {
        cmd.arg("-f").arg(&override_path);
    }
    if env_file_path.is_file() {
        cmd.arg("--env-file").arg(&env_file_path);
    }
    cmd.arg(action).arg(service);

    let out = tokio::time::timeout(COMPOSE_ACTION_TIMEOUT, cmd.output())
        .await
        .map_err(|_| anyhow!("compose {action} `{service}` timed out"))?
        .with_context(|| format!("running `{} compose {action} {service}`", engine.name))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        bail!(
            "could not {action} compose service `{service}`: {}",
            stderr.trim()
        );
    }
    Ok(())
}

/// Read the staged compose file content for display in the dashboard.
pub async fn read_compose_file(
    state: &AppState,
    app_id: &str,
    compose_path: &str,
) -> Result<hoplet_api::ComposeFileView> {
    let dir = app_compose_dir(&state.config.data_dir, app_id);
    if !dir.is_dir() {
        bail!("compose file is not available until the stack has been deployed");
    }
    let resolved = resolve_compose_file(&dir, compose_path).await?;
    let full = dir.join(&resolved);
    let bytes = tokio::fs::read(&full)
        .await
        .with_context(|| format!("reading {}", full.display()))?;
    let truncated = if bytes.len() > 256 * 1024 {
        String::from_utf8_lossy(&bytes[..256 * 1024]).to_string()
    } else {
        String::from_utf8_lossy(&bytes).to_string()
    };
    let services: Vec<String> = tokio::fs::read(dir.join(SERVICES_META_FILENAME))
        .await
        .ok()
        .and_then(|b| serde_json::from_slice::<StagedComposeMeta>(&b).ok())
        .map(|m| m.services.keys().cloned().collect())
        .unwrap_or_default();
    Ok(hoplet_api::ComposeFileView {
        path: resolved,
        content: truncated,
        services,
    })
}

/// Tear down a compose app's containers (and optionally remove its staging directory & volumes).
pub async fn compose_down(state: &AppState, app_id: &str, remove_volumes: bool) -> Result<()> {
    let dir = app_compose_dir(&state.config.data_dir, app_id);
    if dir.is_dir()
        && let Ok(engine) = state.runtime.info().await
    {
        let project_name = compose_project_name(app_id);
        let mut cmd = compose_command(&engine.name, state.runtime.socket_path(), &dir);
        cmd.args(["-p", &project_name, "down", "--remove-orphans"]);
        if remove_volumes {
            cmd.arg("--volumes");
        }
        let _ = tokio::time::timeout(COMPOSE_DOWN_TIMEOUT, cmd.output()).await;
    }
    if remove_volumes && dir.exists() {
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
    Ok(())
}

async fn run_compose_logged(
    mut cmd: tokio::process::Command,
    limit: Duration,
    log: &LogSink,
) -> Result<()> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().context("starting compose CLI")?;
    let out = child.stdout.take().expect("stdout piped");
    let err = child.stderr.take().expect("stderr piped");
    let pump = |reader: Box<dyn tokio::io::AsyncRead + Send + Unpin>, log: LogSink| async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            log.line("build", line).await;
        }
    };
    let work = async {
        let (_, _, status) = tokio::join!(
            pump(Box::new(out), log.clone()),
            pump(Box::new(err), log.clone()),
            child.wait()
        );
        status
    };
    let status = tokio::time::timeout(limit, work)
        .await
        .map_err(|_| anyhow!("docker compose timed out after {}s", limit.as_secs()))??;
    if !status.success() {
        bail!("docker compose failed ({status}). See the build log above");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_name_is_deterministic_and_safe() {
        assert_eq!(compose_project_name("019A-BC_123"), "hoplet-019abc123");
        assert_eq!(compose_project_name(""), "hoplet-app");
    }

    #[test]
    fn service_name_validation() {
        for ok in ["web", "api-v2", "my_svc.1"] {
            assert!(validate_compose_service(ok).is_ok(), "{ok}");
        }
        for bad in ["", "-web", "a b", "a/b", "web;rm"] {
            assert!(validate_compose_service(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn selects_primary_service_smartly() {
        let cfg: ParsedComposeConfig = serde_json::from_value(json!({
            "services": {
                "postgres": { "ports": [{"target": 5432}] },
                "redis": {},
                "worker": {},
                "api": { "ports": [{"target": 8080}] }
            }
        }))
        .unwrap();

        // Explicit match
        assert_eq!(
            select_primary_service(&cfg, Some("worker"), 8080, "myapp", "My App").unwrap(),
            "worker"
        );
        // Unknown explicit fails with helpful list
        let err = select_primary_service(&cfg, Some("nope"), 8080, "myapp", "My App").unwrap_err();
        assert!(err.to_string().contains("api") && err.to_string().contains("postgres"));
        // Port match wins over alphabetical
        assert_eq!(
            select_primary_service(&cfg, None, 8080, "myapp", "My App").unwrap(),
            "api"
        );
        // Conventional name wins when port doesn't match
        assert_eq!(
            select_primary_service(&cfg, None, 3000, "myapp", "My App").unwrap(),
            "api"
        );
    }

    #[test]
    fn override_preserves_compose_networks_and_labels_all_services() {
        let cfg: ParsedComposeConfig = serde_json::from_value(json!({
            "services": {
                "web": {
                    "ports": [{"target": 3000}],
                    "networks": { "frontend": null, "backend": null }
                },
                "db": {
                    "networks": { "backend": null }
                }
            }
        }))
        .unwrap();

        let env_path = PathBuf::from("/var/lib/hoplet/compose/app1/.hoplet.env");
        let doc = build_hoplet_override(
            &cfg,
            &OverrideParams {
                app_id: "app1",
                app_slug: "my-web",
                deployment_id: "dep1",
                compose_project: "hoplet-app1",
                project_net: "hoplet-proj123",
                primary_service: "web",
                container_port: 3000,
                host_port: 24567,
                env_file_path: Some(&env_path),
                extra_ports: &[],
            },
        );

        // Both services get Hoplet labels
        assert_eq!(doc["services"]["web"]["labels"]["hoplet.app"], "app1");
        assert_eq!(doc["services"]["db"]["labels"]["hoplet.app"], "app1");
        assert_eq!(
            doc["services"]["db"]["labels"]["hoplet.compose.service"],
            "db"
        );

        // Primary service preserves existing networks AND joins hoplet_project with slug alias
        let web_nets = doc["services"]["web"]["networks"].as_object().unwrap();
        assert!(web_nets.contains_key("frontend"));
        assert!(web_nets.contains_key("backend"));
        assert_eq!(web_nets["hoplet_project"]["aliases"], json!(["my-web"]));

        // Primary service binds pinned loopback port; db does not
        assert_eq!(doc["services"]["web"]["ports"][0]["host_ip"], "127.0.0.1");
        assert_eq!(doc["services"]["web"]["ports"][0]["published"], "24567");
        assert_eq!(doc["services"]["web"]["ports"][0]["target"], 3000);
        assert!(doc["services"]["db"].get("ports").is_none());
        assert_eq!(
            doc["services"]["web"]["env_file"],
            json!(["/var/lib/hoplet/compose/app1/.hoplet.env"])
        );
    }

    #[test]
    fn env_file_escapes_special_values() {
        let text = format_env_file(&[
            ("SIMPLE".into(), "hello".into()),
            ("WITH_SPACE".into(), "hello world".into()),
            ("WITH_QUOTE".into(), "a\"b$c\nd".into()),
        ]);
        assert!(text.contains("SIMPLE=hello\n"));
        assert!(text.contains("WITH_SPACE=\"hello world\"\n"));
        assert!(text.contains("WITH_QUOTE=\"a\\\"b$c\\nd\"\n"));
    }

    #[tokio::test]
    async fn resolves_compose_candidates_and_rejects_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("compose.yaml"),
            "services:\n  web:\n    image: nginx\n",
        )
        .unwrap();
        assert_eq!(
            resolve_compose_file(dir.path(), DEFAULT_COMPOSE_FILE)
                .await
                .unwrap(),
            "compose.yaml"
        );
        assert!(
            resolve_compose_file(dir.path(), "custom/compose.yml")
                .await
                .is_err()
        );

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/hosts", dir.path().join("evil.yml")).unwrap();
            assert!(resolve_compose_file(dir.path(), "evil.yml").await.is_err());
        }
    }
}
