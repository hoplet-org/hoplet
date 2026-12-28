//! Dokploy `/api`. Detail responses carry raw env text and passwords.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{
    Mount, Resource, Scan, Schedule, TaskGroup, Variable, domain, id_of, image, items, key,
    repository, text, transport::Failure, value_state,
};

/// Service array in `project.all`, router name, ID field.
const SERVICES: [(&str, &str, &str); 8] = [
    ("applications", "application", "applicationId"),
    ("compose", "compose", "composeId"),
    ("postgres", "postgres", "postgresId"),
    ("mysql", "mysql", "mysqlId"),
    ("mariadb", "mariadb", "mariadbId"),
    ("mongo", "mongo", "mongoId"),
    ("redis", "redis", "redisId"),
    ("libsql", "libsql", "libsqlId"),
];

pub(super) async fn scan(scan: &mut Scan) -> anyhow::Result<()> {
    // The first request proves the endpoint and token, so any failure is fatal.
    let projects = scan.api.get_json(&["project.all"], &[]).await?;
    let projects = projects.as_array().ok_or(Failure::Invalid)?;

    if let Some(version) = scan
        .get(&["settings.getDokployVersion"], &[], "version")
        .await?
    {
        scan.version = version.as_str().and_then(super::clean);
    }
    for server in scan.list(&["server.all"], &[], "servers").await? {
        if let Some(id) = id_of(&server, "serverId") {
            let mut resource = base("server", &id, &server);
            resource.status = text(&server, "serverStatus");
            scan.resources.push(resource);
        }
    }
    // Members see only what they were granted, and the API does not say what is left out.
    scan.gap(
        "visibility_unverified",
        "projects",
        "use an owner or admin API key and compare with the dashboard",
    );

    for project in projects {
        let Some(project_id) = id_of(project, "projectId") else {
            scan.failed(Failure::Invalid, "projects")?;
            continue;
        };
        let affected = format!("project {project_id}");
        let mut resource = base("project", &project_id, project);
        if let Some(detail) = scan
            .get(&["project.one"], &[("projectId", &project_id)], &affected)
            .await?
        {
            resource.variables = variables(&detail["env"]);
        }
        scan.resources.push(resource);

        if !project["environments"].is_array() {
            scan.failed(Failure::Invalid, &affected)?;
        }
        for environment in items(project, "environments") {
            let Some(env_id) = id_of(environment, "environmentId") else {
                scan.failed(Failure::Invalid, &affected)?;
                continue;
            };
            let affected = format!("environment {env_id}");
            let mut resource = base("environment", &env_id, environment);
            resource.project_id = Some(project_id.clone());
            if let Some(detail) = scan
                .get(
                    &["environment.one"],
                    &[("environmentId", &env_id)],
                    &affected,
                )
                .await?
            {
                resource.variables = variables(&detail["env"]);
            }
            scan.resources.push(resource);

            for (field, kind, id_field) in SERVICES {
                for summary in items(environment, field) {
                    let Some(id) = id_of(summary, id_field) else {
                        scan.failed(Failure::Invalid, &affected)?;
                        continue;
                    };
                    let mut resource = base(kind, &id, summary);
                    resource.project_id = Some(project_id.clone());
                    resource.environment_id = Some(env_id.clone());
                    resource.status = text(summary, "composeStatus")
                        .or_else(|| text(summary, "applicationStatus"));
                    service(scan, kind, id_field, &id, &mut resource).await?;
                    scan.resources.push(resource);
                }
            }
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

async fn service(
    scan: &mut Scan,
    kind: &str,
    id_field: &str,
    id: &str,
    resource: &mut Resource,
) -> anyhow::Result<()> {
    let affected = format!("{kind} {id}");
    let Some(detail) = scan
        .get(&[&format!("{kind}.one")], &[(id_field, id)], &affected)
        .await?
    else {
        // The listed service stays visible even though nothing else is known.
        return Ok(());
    };
    resource.server_id = id_of(&detail, "serverId");
    resource.variables = variables(&detail["env"]);
    resource.repository = [
        "customGitUrl",
        "repository",
        "gitlabRepository",
        "giteaRepository",
        "bitbucketRepository",
        "azureDevopsRepository",
    ]
    .iter()
    .find_map(|f| detail[*f].as_str().and_then(repository))
    .map(|repo| match text(&detail, "owner") {
        Some(owner) if !repo.contains('/') => format!("{owner}/{repo}"),
        _ => repo,
    });
    resource.branch = [
        "customGitBranch",
        "branch",
        "gitlabBranch",
        "giteaBranch",
        "bitbucketBranch",
        "azureDevopsBranch",
    ]
    .iter()
    .find_map(|f| text(&detail, f));
    resource.build_type = text(&detail, "buildType").or_else(|| text(&detail, "composeType"));
    resource.image = detail["dockerImage"].as_str().and_then(image);
    resource.auto_deploy = detail["autoDeploy"].as_bool();
    resource.desired_replicas = detail
        .pointer("/modeSwarm/Replicated/Replicas")
        .or_else(|| detail.get("replicas"))
        .and_then(Value::as_u64);

    for entry in items(&detail, "domains") {
        if let Some(host) = entry["host"].as_str() {
            let scheme = if entry["https"] == true {
                "https"
            } else {
                "http"
            };
            let path = entry["path"].as_str().unwrap_or("/");
            let path = path.split(['?', '#']).next().unwrap_or("/");
            resource.domains.extend(domain(&format!(
                "{scheme}://{host}/{}",
                path.trim_start_matches('/')
            )));
        }
    }
    for mount in items(&detail, "mounts") {
        if let Some(target) = text(mount, "mountPath") {
            resource.mounts.push(Mount {
                kind: text(mount, "type").unwrap_or_default(),
                source: text(mount, "hostPath")
                    .or_else(|| text(mount, "volumeName"))
                    .or_else(|| text(mount, "filePath")),
                target,
            });
        }
    }
    for task in scan
        .list(
            &["schedule.list"],
            &[("id", id), ("scheduleType", kind)],
            &affected,
        )
        .await?
    {
        resource.schedules.push(Schedule {
            name: text(&task, "name").unwrap_or_default(),
            cron: text(&task, "cronExpression").unwrap_or_default(),
            enabled: task["enabled"].as_bool(),
        });
    }

    placement(scan, kind, &detail, resource, &affected).await
}

/// Tell ordinary Compose, replicated, global and multi-node services apart.
async fn placement(
    scan: &mut Scan,
    kind: &str,
    detail: &Value,
    resource: &mut Resource,
    affected: &str,
) -> anyhow::Result<()> {
    if detail
        .pointer("/modeSwarm/Global")
        .is_some_and(|v| !v.is_null())
    {
        resource.manual.push("global_service");
    }
    if detail
        .pointer("/placementSwarm/Constraints")
        .and_then(Value::as_array)
        .is_some_and(|c| !c.is_empty())
    {
        resource.manual.push("placement_constraints");
    }
    let stack = kind == "compose" && detail["composeType"] == "stack";
    if kind == "compose" {
        match detail["composeFile"].as_str().filter(|f| !f.is_empty()) {
            Some(file) => {
                for (section, reason) in [
                    ("configs:", "external_or_swarm_configs"),
                    ("secrets:", "swarm_secrets_unavailable"),
                ] {
                    if file.lines().any(|l| l.starts_with(section)) {
                        resource.manual.push(reason);
                    }
                }
            }
            None => scan.gap(
                "compose_file_unavailable",
                affected,
                "review the Compose file from its repository",
            ),
        }
    }
    let route = match kind {
        "application" => "docker.getServiceContainersByAppName",
        "compose" if stack => "docker.getStackContainersByAppName",
        _ => return Ok(()),
    };
    // Dokploy puts the name in a shell command, so only a plain name is sent.
    let Some(app_name) = id_of(detail, "appName") else {
        return scan.failed(Failure::Invalid, affected);
    };
    let mut query = vec![("appName", app_name.as_str())];
    if let Some(server) = &resource.server_id {
        query.push(("serverId", server));
    }
    let listed = scan.list(&[route], &query, affected).await?;

    let mut groups: BTreeMap<String, (usize, BTreeSet<String>)> = BTreeMap::new();
    for task in &listed {
        // Task names are `service.slot`; replaced tasks keep a `shutdown` entry.
        let Some(name) = text(task, "name") else {
            continue;
        };
        if task["state"] != "running" {
            continue;
        }
        let service = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
        let service = service.trim_start_matches(['\\', '_', ' ']);
        let group = groups.entry(service.to_string()).or_default();
        group.0 += 1;
        group.1.extend(text(task, "node"));
    }
    if listed.is_empty() {
        // Dokploy answers an unreachable node with an empty list, not an error.
        scan.gap(
            "tasks_unknown",
            affected,
            "check that the node is reachable and the service is deployed",
        );
    }
    let nodes: BTreeSet<&String> = groups.values().flat_map(|g| &g.1).collect();
    if nodes.len() > 1 {
        resource.manual.push("multi_node");
    }
    if stack && !groups.is_empty() {
        resource.desired_replicas = Some(groups.values().map(|g| g.0 as u64).sum());
    }
    resource.tasks = groups
        .into_iter()
        .map(|(service, (running, nodes))| TaskGroup {
            service,
            running,
            nodes: nodes.into_iter().collect(),
        })
        .collect();
    Ok(())
}

/// Keys from dotenv text. Lines inside a multiline quoted value are skipped so
/// fragments of a secret are never read as keys.
fn variables(env: &Value) -> Vec<Variable> {
    let mut found = Vec::new();
    let mut lines = env.as_str().unwrap_or("").lines();
    while let Some(line) = lines.next() {
        let line = line.trim_start();
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        if line.starts_with('#') {
            continue;
        }
        let value = value.trim();
        if let Some(quote) = value.chars().next().filter(|c| "\"'`".contains(*c))
            && !value[1..].contains(quote)
        {
            for next in lines.by_ref() {
                if next.contains(quote) {
                    break;
                }
            }
        }
        let Some(name) = key(name.trim()) else {
            continue;
        };
        let (state, references) = value_state(Some(value));
        found.push(Variable {
            key: name,
            value: state,
            build_time: None,
            runtime: Some(true),
            preview: false,
            references,
        });
    }
    found
}
