//! Coolify `/api/v1`. A token sees one team; its list endpoints are unpaginated.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{
    Mount, Resource, Scan, Schedule, Variable, domain, id_of, image, items, key, repository, text,
    transport::Failure, value_state,
};

/// Environment detail array, resource kind.
const GROUPS: [(&str, &str); 7] = [
    ("applications", "application"),
    ("services", "service"),
    ("postgresqls", "postgresql"),
    ("mysqls", "mysql"),
    ("mariadbs", "mariadb"),
    ("mongodbs", "mongodb"),
    ("redis", "redis"),
];

pub(super) async fn scan(scan: &mut Scan) -> anyhow::Result<()> {
    match scan.api.get(&["version"], &[]).await {
        Ok(body) => {
            let version = String::from_utf8_lossy(&body);
            let version = version.trim().trim_matches('"');
            let plausible = version.len() <= 32
                && version
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-+".contains(c));
            scan.version = (plausible && !version.is_empty()).then(|| version.to_string());
        }
        Err(failure @ (Failure::Forbidden | Failure::NotFound)) => {
            scan.failed(failure, "version")?;
        }
        Err(failure) => return Err(failure.into()),
    }

    teams(scan).await?;

    let mut servers = BTreeMap::new();
    for server in scan.list(&["servers"], &[], "servers").await? {
        let Some(id) = id_of(&server, "uuid") else {
            continue;
        };
        let affected = format!("server {id}");
        for hosted in scan
            .list(&["servers", &id, "resources"], &[], &affected)
            .await?
        {
            if let Some(uuid) = id_of(&hosted, "uuid") {
                servers.insert(uuid, id.clone());
            }
        }
        let mut resource = base("server", &id, &server);
        resource.variables = variables(scan, &["servers", &id, "envs"], &affected).await?;
        scan.resources.push(resource);
    }

    let mut seen = BTreeSet::new();
    let mut environments = BTreeMap::new();
    for project in scan.list(&["projects"], &[], "projects").await? {
        let Some(project_id) = id_of(&project, "uuid") else {
            scan.failed(Failure::Invalid, "projects")?;
            continue;
        };
        let affected = format!("project {project_id}");
        let mut resource = base("project", &project_id, &project);
        resource.variables = variables(scan, &["projects", &project_id, "envs"], &affected).await?;
        scan.resources.push(resource);

        let listed = scan
            .list(&["projects", &project_id, "environments"], &[], &affected)
            .await?;
        for environment in listed {
            let Some(env_id) = id_of(&environment, "uuid").or_else(|| id_of(&environment, "id"))
            else {
                scan.failed(Failure::Invalid, &affected)?;
                continue;
            };
            let affected = format!("environment {env_id}");
            if let Some(numeric) = id_of(&environment, "id") {
                environments.insert(numeric, (project_id.clone(), env_id.clone()));
            }
            let mut resource = base("environment", &env_id, &environment);
            resource.project_id = Some(project_id.clone());
            resource.variables = variables(
                scan,
                &["projects", &project_id, "environments", &env_id, "envs"],
                &affected,
            )
            .await?;
            scan.resources.push(resource);

            let Some(detail) = scan
                .get(&["projects", &project_id, &env_id], &[], &affected)
                .await?
            else {
                continue;
            };
            for (field, kind) in GROUPS {
                for item in items(&detail, field) {
                    let place = Some((project_id.clone(), env_id.clone()));
                    workload(scan, kind, item, place, &servers, &mut seen).await?;
                }
            }
        }
    }

    // Catches types that environment details omit, and anything in a denied project.
    for (path, kind) in [
        ("applications", "application"),
        ("services", "service"),
        ("databases", "database"),
    ] {
        for item in scan.list(&[path], &[], path).await? {
            if id_of(&item, "uuid").is_some_and(|id| seen.contains(&id)) {
                continue;
            }
            let place =
                id_of(&item, "environment_id").and_then(|id| environments.get(&id).cloned());
            if place.is_none() {
                let id = id_of(&item, "uuid").unwrap_or_default();
                scan.gap(
                    "unassigned_resource",
                    format!("{kind} {id}"),
                    "grant read access to its project and environment",
                );
            }
            workload(scan, kind, &item, place, &servers, &mut seen).await?;
        }
    }
    Ok(())
}

async fn teams(scan: &mut Scan) -> anyhow::Result<()> {
    let current = scan.get(&["teams", "current"], &[], "current team").await?;
    let current_id = current.as_ref().and_then(|t| id_of(t, "id"));
    if let (Some(team), Some(id)) = (&current, &current_id) {
        let mut resource = base("team", id, team);
        resource.variables = variables(scan, &["team", "envs"], "team variables").await?;
        scan.resources.push(resource);
    }
    for team in scan.list(&["teams"], &[], "teams").await? {
        if let Some(id) = id_of(&team, "id")
            && Some(&id) != current_id.as_ref()
        {
            scan.gap(
                "team_not_scanned",
                format!("team {id}"),
                "scan again with a token created in that team",
            );
        }
    }
    Ok(())
}

fn base(kind: &str, id: &str, value: &Value) -> Resource {
    Resource {
        kind: kind.into(),
        native_id: id.into(),
        name: text(value, "name").unwrap_or_else(|| id.into()),
        ..Default::default()
    }
}

async fn workload(
    scan: &mut Scan,
    kind: &str,
    item: &Value,
    place: Option<(String, String)>,
    servers: &BTreeMap<String, String>,
    seen: &mut BTreeSet<String>,
) -> anyhow::Result<()> {
    let Some(id) = id_of(item, "uuid") else {
        return scan.failed(Failure::Invalid, kind);
    };
    if !seen.insert(id.clone()) {
        return Ok(());
    }
    let kind = match text(item, "database_type") {
        Some(t) if kind == "database" => t.trim_start_matches("standalone-").to_string(),
        _ => kind.to_string(),
    };
    let mut resource = base(&kind, &id, item);
    (resource.project_id, resource.environment_id) = place.unzip();
    resource.server_id = servers.get(&id).cloned();
    if resource.server_id.is_none() {
        scan.gap(
            "server_unknown",
            format!("{kind} {id}"),
            "confirm which server runs this resource",
        );
    }
    resource.status = text(item, "status");
    resource.repository = item["git_repository"].as_str().and_then(repository);
    resource.branch = text(item, "git_branch");
    resource.build_type = text(item, "build_pack").or_else(|| text(item, "service_type"));
    resource.image = match text(item, "docker_registry_image_name") {
        Some(name) => image(&match text(item, "docker_registry_image_tag") {
            Some(tag) => format!("{name}:{tag}"),
            None => name,
        }),
        None => item["image"].as_str().and_then(image),
    };
    resource.desired_replicas = item["swarm_replicas"].as_u64();
    resource.auto_deploy = item
        .pointer("/settings/is_auto_deploy_enabled")
        .and_then(Value::as_bool);
    domains(item, &mut resource.domains);
    for part in items(item, "applications") {
        domains(part, &mut resource.domains);
    }

    let group = match kind.as_str() {
        "application" => "applications",
        "service" => "services",
        _ => "databases",
    };
    let affected = format!("{kind} {id}");
    resource.variables = variables(scan, &[group, &id, "envs"], &affected).await?;
    if let Some(storages) = scan.get(&[group, &id, "storages"], &[], &affected).await? {
        for (field, mount_kind) in [("persistent_storages", "volume"), ("file_storages", "file")] {
            for storage in items(&storages, field) {
                if let Some(target) = text(storage, "mount_path") {
                    resource.mounts.push(Mount {
                        kind: if storage["host_path"].as_str().is_some_and(|p| !p.is_empty()) {
                            "bind".into()
                        } else {
                            mount_kind.into()
                        },
                        source: text(storage, "host_path")
                            .or_else(|| text(storage, "name"))
                            .or_else(|| text(storage, "fs_path")),
                        target,
                    });
                }
            }
        }
    }
    if group != "databases" {
        for task in scan
            .list(&[group, &id, "scheduled-tasks"], &[], &affected)
            .await?
        {
            resource.schedules.push(Schedule {
                name: text(&task, "name").unwrap_or_default(),
                cron: text(&task, "frequency").unwrap_or_default(),
                enabled: task["enabled"].as_bool(),
            });
        }
    }
    scan.resources.push(resource);
    Ok(())
}

fn domains(item: &Value, out: &mut Vec<String>) {
    if let Some(list) = item["fqdn"].as_str() {
        out.extend(list.split(',').filter_map(domain));
    }
    // A JSON string (or object) of service name to `{ "domain": "a,b" }`.
    let compose = match &item["docker_compose_domains"] {
        Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
        other => other.clone(),
    };
    for entry in compose.as_object().into_iter().flat_map(|m| m.values()) {
        if let Some(list) = entry["domain"].as_str() {
            out.extend(list.split(',').filter_map(domain));
        }
    }
}

async fn variables(
    scan: &mut Scan,
    path: &[&str],
    affected: &str,
) -> anyhow::Result<Vec<Variable>> {
    let listed = scan.list(path, &[], affected).await?;
    Ok(listed
        .iter()
        .filter_map(|env| {
            let (mut state, references) = value_state(env["value"].as_str());
            if env["is_shown_once"] == true && state != "reference" {
                state = "hidden";
            }
            Some(Variable {
                key: key(env["key"].as_str()?)?,
                value: state,
                build_time: env["is_buildtime"].as_bool(),
                runtime: env["is_runtime"].as_bool(),
                preview: env["is_preview"] == true,
                references,
            })
        })
        .collect())
}
