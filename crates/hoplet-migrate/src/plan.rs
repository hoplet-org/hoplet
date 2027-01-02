//! Turn an API inventory into a reviewable plan and a redacted export.
//!
//! Pure: nothing here talks to a source or a target. The inventory never holds
//! variable values, commands, ports, sizes or Compose content, so the plan
//! reports each of those as missing instead of guessing.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{bail, ensure};
use hoplet_api::{
    BuildType, DatabaseEngine, DatabaseSpec, ProjectMetaSpec, ProjectSpec, ServiceSourceSpec,
    ServiceSpec,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::source::{Gap, Inventory, Resource};

pub const LIMITATIONS: [&str; 6] = [
    "Built from the source API only. Runtime dependencies, volume sizes and unmanaged containers are not inspected.",
    "Variable values are discarded during discovery. Set every listed secret in Hoplet yourself.",
    "Supply ports explicitly. Commands, health checks, build paths and Compose content are not exported.",
    "No data is copied. Declared volumes and databases start empty.",
    "Connections between services are known only from shared variables, shared storage and your declared dependencies.",
    "Only isolated stateless Git and image applications support managed cutover.",
];

/// Disk needed per byte of source data: staging copy, live copy and one backup.
const DISK_FACTOR: u64 = 3;

/// Operator decisions. Resources are named by native ID or `kind:id`.
#[derive(Deserialize, Serialize, Default, Debug, Clone)]
#[serde(deny_unknown_fields, default)]
pub struct Inputs {
    /// Workload, project or environment IDs. Empty selects every workload.
    pub select: BTreeSet<String>,
    /// Unselected dependencies that stay on the source.
    pub retain: BTreeSet<String>,
    /// Unselected dependencies you replace yourself.
    pub replace: BTreeSet<String>,
    /// `[dependent, dependency]` pairs the API cannot show.
    pub depends: Vec<(String, String)>,
    /// Environment ID to Hoplet project name.
    pub project_names: BTreeMap<String, String>,
    /// Resource ID to Hoplet service or database name.
    pub service_names: BTreeMap<String, String>,
    pub ports: BTreeMap<String, u16>,
    pub data_bytes: BTreeMap<String, u64>,
    pub memory_bytes: BTreeMap<String, u64>,
    pub target: Target,
}

#[derive(Deserialize, Serialize, Default, Debug, Clone)]
#[serde(deny_unknown_fields, default)]
pub struct Target {
    pub revision: Option<String>,
    pub projects: BTreeSet<String>,
    pub domains: BTreeSet<String>,
    pub disk_free_bytes: Option<u64>,
    pub memory_free_bytes: Option<u64>,
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    Migrate,
    AwaitingInput,
    Blocked,
    Retained,
    Replaced,
    Excluded,
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Unsupported,
    Manual,
    InputRequired,
    Blocked,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    pub availability: Availability,
    pub code: &'static str,
    pub affected: String,
    pub consequence: &'static str,
    pub remedy: &'static str,
}

#[derive(Serialize, Debug)]
pub struct PlannedResource {
    pub id: String,
    pub name: String,
    pub disposition: Disposition,
    /// `project/name` in Hoplet, when selected.
    pub target: Option<String>,
}

#[derive(Serialize, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Dependency {
    pub from: String,
    pub to: String,
    /// `shared_variable`, `shared_storage` or `declared`.
    pub origin: &'static str,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct SecretReference {
    pub source: String,
    pub key: String,
    /// Project vault path, or `None` when it cannot be a runtime reference.
    pub vault: Option<String>,
    pub project: String,
}

#[derive(Serialize, Debug)]
pub struct StorageMapping {
    pub source: String,
    pub from: Option<String>,
    pub path: String,
    /// `None` when the mount cannot be declared and needs manual work.
    pub volume: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct Route {
    pub domain: String,
    pub source: String,
    pub target: String,
}

#[derive(Serialize, Debug)]
pub struct Plan {
    /// Only emitted as a separate, strict CLI input. Never include partial selections.
    #[serde(skip)]
    managed: Vec<hoplet_api::MigrationAppDraft>,
    pub schema_version: u32,
    pub platform: &'static str,
    pub instance: String,
    pub source_fingerprint: String,
    pub target_revision: Option<String>,
    /// Changes with the source, the inputs or the target.
    pub digest: String,
    /// `blocked` or `input_required`. An API inventory is never ready to apply.
    pub status: &'static str,
    pub resources: Vec<PlannedResource>,
    pub dependencies: Vec<Dependency>,
    /// Start order. Members of one group form a cycle and start together.
    pub start_groups: Vec<Vec<String>>,
    pub projects: BTreeMap<String, ProjectSpec>,
    pub secrets: Vec<SecretReference>,
    pub storage: Vec<StorageMapping>,
    pub routes: Vec<Route>,
    pub required_disk_bytes: Option<u64>,
    pub peak_memory_bytes: Option<u64>,
    pub outage_reasons: Vec<&'static str>,
    pub steps: Vec<&'static str>,
    pub approvals: Vec<&'static str>,
    pub recovery_boundaries: Vec<&'static str>,
    pub findings: Vec<Finding>,
    pub source_gaps: Vec<String>,
    pub limitations: [&'static str; 6],
}

fn is_scope(kind: &str) -> bool {
    matches!(kind, "team" | "server" | "project" | "environment")
}

fn engine(kind: &str) -> Option<DatabaseEngine> {
    Some(match kind {
        "postgres" | "postgresql" => DatabaseEngine::Postgres,
        "mysql" => DatabaseEngine::Mysql,
        "mariadb" => DatabaseEngine::Mariadb,
        "mongo" | "mongodb" => DatabaseEngine::Mongodb,
        "redis" => DatabaseEngine::Redis,
        _ => return None,
    })
}

fn key_of(r: &Resource) -> String {
    format!("{}:{}", r.kind, r.native_id)
}

/// Drop anything shaped like a credential from a string headed for output.
fn safe(text: &str) -> String {
    const PREFIXES: [&str; 9] = [
        "ghp_",
        "gho_",
        "ghs_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "sk_live_",
        "AKIA",
    ];
    let token = PREFIXES.iter().any(|p| text.contains(p)) || text.contains("eyJ");
    let userinfo = text
        .split_once("://")
        .is_some_and(|(_, rest)| rest.split('/').next().unwrap_or("").contains('@'));
    if token || userinfo {
        "[redacted]".into()
    } else {
        text.chars().filter(|c| !c.is_control()).collect()
    }
}

/// A repository URL without user info, query or fragment.
fn repository(raw: &str) -> Option<String> {
    let text = match url::Url::parse(raw) {
        Ok(mut url) if url.has_host() => {
            url.set_username("").ok()?;
            url.set_password(None).ok()?;
            url.set_query(None);
            url.set_fragment(None);
            safe(url.as_str())
        }
        _ => safe(raw),
    };
    (text != "[redacted]").then_some(text)
}

fn slug(text: &str, fallback: &str) -> String {
    let mut out = String::new();
    let text = safe(text);
    let text = if text == "[redacted]" {
        fallback
    } else {
        &text
    };
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(40);
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "item".into()
    } else {
        out.into()
    }
}

fn unique(base: String, taken: &mut BTreeSet<String>) -> String {
    let mut name = base.clone();
    let mut n = 1;
    while !taken.insert(name.clone()) {
        n += 1;
        name = format!("{base}-{n}");
    }
    name
}

fn hash(value: &impl Serialize) -> anyhow::Result<String> {
    Ok(hex::encode(Sha256::digest(serde_json::to_vec(value)?)))
}

/// Configuration only: status and running tasks change without being drift.
fn fingerprint(inventory: &Inventory) -> anyhow::Result<String> {
    let mut resources = serde_json::to_value(&inventory.resources)?;
    for resource in resources.as_array_mut().into_iter().flatten() {
        if let Some(map) = resource.as_object_mut() {
            map.remove("status");
            map.remove("tasks");
        }
    }
    hash(&(inventory.platform, &inventory.instance, resources))
}

struct Findings(BTreeSet<Finding>);

impl Findings {
    fn add(
        &mut self,
        availability: Availability,
        code: &'static str,
        affected: &str,
        consequence: &'static str,
        remedy: &'static str,
    ) {
        self.0.insert(Finding {
            availability,
            code,
            affected: affected.into(),
            consequence,
            remedy,
        });
    }
}

/// Every ID in `inputs` must name something, so a typo never widens a plan.
fn resolve<'a>(
    id: &str,
    all: &'a BTreeMap<String, &Resource>,
    workload: bool,
) -> anyhow::Result<Vec<&'a String>> {
    let found: Vec<&String> = all
        .iter()
        .filter(|(key, r)| {
            (!workload || !is_scope(&r.kind))
                && (key.as_str() == id
                    || r.native_id == id
                    || (workload
                        && (r.project_id.as_deref() == Some(id)
                            || r.environment_id.as_deref() == Some(id))))
        })
        .map(|(key, _)| key)
        .collect();
    ensure!(!found.is_empty(), "unknown resource ID `{}`", safe(id));
    Ok(found)
}

fn lookup<'a, T>(map: &'a BTreeMap<String, T>, r: &Resource) -> Option<&'a T> {
    map.get(&key_of(r)).or_else(|| map.get(&r.native_id))
}

/// Groups of mutually dependent nodes, dependencies first.
fn start_groups(nodes: &BTreeSet<String>, edges: &BTreeSet<(String, String)>) -> Vec<Vec<String>> {
    let mut reach: BTreeMap<&String, BTreeSet<&String>> = BTreeMap::new();
    for node in nodes {
        let mut seen = BTreeSet::new();
        let mut queue = vec![node];
        while let Some(at) = queue.pop() {
            for (from, to) in edges {
                if from == at && nodes.contains(to) && seen.insert(to) {
                    queue.push(to);
                }
            }
        }
        reach.insert(node, seen);
    }
    let mut groups: Vec<Vec<String>> = Vec::new();
    let mut placed = BTreeSet::new();
    for node in nodes {
        if placed.contains(node) {
            continue;
        }
        let group: Vec<String> = nodes
            .iter()
            .filter(|o| *o == node || (reach[node].contains(o) && reach[*o].contains(node)))
            .cloned()
            .collect();
        placed.extend(group.iter().cloned());
        groups.push(group);
    }
    // A dependency reaches strictly fewer nodes than what depends on it.
    groups.sort_by_key(|g| {
        let mut all: BTreeSet<&String> = reach[&g[0]].clone();
        all.extend(g.iter());
        (all.len(), g[0].clone())
    });
    groups
}

pub fn plan(inventory: &Inventory, inputs: &Inputs) -> anyhow::Result<Plan> {
    use Availability::*;

    let mut all: BTreeMap<String, &Resource> = BTreeMap::new();
    for r in &inventory.resources {
        if all.insert(key_of(r), r).is_some() {
            bail!("the inventory repeats a resource ID, scan again");
        }
    }
    let workloads: BTreeSet<String> = all
        .iter()
        .filter(|(_, r)| !is_scope(&r.kind))
        .map(|(k, _)| k.clone())
        .collect();

    let mut selected = BTreeSet::new();
    for id in &inputs.select {
        selected.extend(resolve(id, &all, true)?.into_iter().cloned());
    }
    if inputs.select.is_empty() {
        selected = workloads.clone();
    }
    let mut retained = BTreeSet::new();
    for id in &inputs.retain {
        retained.extend(resolve(id, &all, true)?.into_iter().cloned());
    }
    let mut replaced = BTreeSet::new();
    for id in &inputs.replace {
        replaced.extend(resolve(id, &all, true)?.into_iter().cloned());
    }
    ensure!(
        retained.is_disjoint(&replaced),
        "a resource cannot be both retained and replaced"
    );
    ensure!(
        inputs.select.is_empty()
            || (selected.is_disjoint(&retained) && selected.is_disjoint(&replaced)),
        "a selected resource cannot also be retained or replaced"
    );
    selected.retain(|k| !retained.contains(k) && !replaced.contains(k));
    for id in inputs
        .service_names
        .keys()
        .chain(inputs.ports.keys())
        .chain(inputs.data_bytes.keys())
        .chain(inputs.memory_bytes.keys())
    {
        resolve(id, &all, false)?;
    }
    ensure!(
        inputs.ports.values().all(|port| *port > 0),
        "ports must be between 1 and 65535"
    );
    for id in inputs.project_names.keys() {
        ensure!(
            all.values()
                .any(|r| r.environment_id.as_deref() == Some(id.as_str())),
            "unknown environment ID `{}`",
            safe(id)
        );
    }

    let mut findings = Findings(BTreeSet::new());
    if !inventory.coverage.api_complete {
        findings.add(
            Blocked,
            "source_scan_incomplete",
            "instance",
            "resources or settings may be missing from this plan",
            "fix the source gaps and plan again",
        );
    }

    // Dependencies.
    let mut dependencies = BTreeSet::new();
    for (key, r) in &all {
        for variable in &r.variables {
            for reference in &variable.references {
                let Some((scope, name)) = reference.split_once('.') else {
                    continue;
                };
                let holder = all.values().find(|h| {
                    h.kind == scope
                        && match scope {
                            "project" => Some(&h.native_id) == r.project_id.as_ref(),
                            "environment" => Some(&h.native_id) == r.environment_id.as_ref(),
                            "server" => Some(&h.native_id) == r.server_id.as_ref(),
                            _ => true,
                        }
                });
                match holder.filter(|h| h.variables.iter().any(|v| v.key == name)) {
                    Some(holder) if selected.contains(key) => {
                        dependencies.insert(Dependency {
                            from: key.clone(),
                            to: key_of(holder),
                            origin: "shared_variable",
                        });
                    }
                    None if selected.contains(key) => findings.add(
                        InputRequired,
                        "missing_reference",
                        &format!("{key} {}", variable.key),
                        "the referenced shared variable was not found",
                        "set the value in the project vault",
                    ),
                    _ => {}
                }
            }
        }
    }
    let mut storage_users: BTreeMap<(Option<&str>, &str), BTreeSet<&String>> = BTreeMap::new();
    for (key, r) in &all {
        for mount in r.mounts.iter().filter(|m| m.kind != "file") {
            if let Some(source) = &mount.source {
                storage_users
                    .entry((r.server_id.as_deref(), source))
                    .or_default()
                    .insert(key);
            }
        }
    }
    for users in storage_users.values() {
        for from in users {
            for to in users.iter().filter(|to| *to != from) {
                dependencies.insert(Dependency {
                    from: (*from).clone(),
                    to: (*to).clone(),
                    origin: "shared_storage",
                });
            }
        }
    }
    for (from, to) in &inputs.depends {
        for from in resolve(from, &all, true)? {
            for to in resolve(to, &all, true)? {
                dependencies.insert(Dependency {
                    from: from.clone(),
                    to: to.clone(),
                    origin: "declared",
                });
            }
        }
    }
    dependencies.retain(|d| selected.contains(&d.from));
    for d in &dependencies {
        if workloads.contains(&d.to)
            && !selected.contains(&d.to)
            && !retained.contains(&d.to)
            && !replaced.contains(&d.to)
        {
            findings.add(
                Blocked,
                "unselected_dependency",
                &format!("{} needs {}", d.from, d.to),
                "the moved service would lose a dependency",
                "select it, or list it under retain or replace",
            );
        }
    }

    // Project names, one per source environment.
    let scope_name =
        |kind: &str, id: Option<&str>| all.get(&format!("{kind}:{}", id?)).map(|r| r.name.as_str());
    let mut places: BTreeSet<(Option<&str>, Option<&str>)> = selected
        .iter()
        .map(|k| {
            (
                all[k].project_id.as_deref(),
                all[k].environment_id.as_deref(),
            )
        })
        .collect();
    let mut taken = BTreeSet::new();
    let mut project_of = BTreeMap::new();
    // Explicit names first, so a default never takes one of them.
    for place in places.clone() {
        let Some(name) = place.1.and_then(|e| inputs.project_names.get(e)) else {
            continue;
        };
        ensure!(
            *name == slug(name, "") && taken.insert(name.clone()),
            "project names must be distinct lowercase words joined by hyphens"
        );
        project_of.insert(place, name.clone());
        places.remove(&place);
    }
    for place in places {
        let project = scope_name("project", place.0).unwrap_or("unassigned");
        let base = match scope_name("environment", place.1) {
            Some(env) => format!("{}-{}", slug(project, "project"), slug(env, "environment")),
            None => slug(project, "project"),
        };
        project_of.insert(place, unique(base, &mut taken));
    }
    for name in project_of.values() {
        if inputs.target.projects.contains(name) {
            findings.add(
                Blocked,
                "project_exists",
                name,
                "the plan would change an existing Hoplet project",
                "choose another name under project_names",
            );
        }
    }

    // Services, databases, secrets, storage and routes.
    let mut projects: BTreeMap<String, ProjectSpec> = BTreeMap::new();
    let mut names: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut secrets = Vec::new();
    let mut storage = Vec::new();
    let mut routes: Vec<Route> = Vec::new();
    let mut targets = BTreeMap::new();
    let mut outage = BTreeSet::new();
    let mut hosts: BTreeMap<String, String> = BTreeMap::new();
    let mut volume_of = BTreeMap::new();
    let mut volume_names = BTreeSet::new();
    for key in &selected {
        let r = all[key];
        let project = project_of[&(r.project_id.as_deref(), r.environment_id.as_deref())].clone();
        if r.project_id.is_none() {
            findings.add(
                InputRequired,
                "unassigned_resource",
                key,
                "its project and environment are unknown",
                "grant the token access and scan again",
            );
        }
        let wanted = match lookup(&inputs.service_names, r) {
            Some(name) => {
                ensure!(
                    *name == slug(name, ""),
                    "service names must be lowercase words joined by hyphens"
                );
                name.clone()
            }
            None => slug(&r.name, &r.kind),
        };
        let name = unique(wanted.clone(), names.entry(project.clone()).or_default());
        if name != wanted {
            findings.add(
                Manual,
                "name_adjusted",
                key,
                "two resources share a name, so one got a suffix",
                "choose a name under service_names",
            );
        }
        targets.insert(key.clone(), format!("{project}/{name}"));
        let spec = projects
            .entry(project.clone())
            .or_insert_with(|| ProjectSpec {
                project: ProjectMetaSpec {
                    name: project.clone(),
                    ..Default::default()
                },
                ..Default::default()
            });

        for reason in &r.manual {
            findings.add(
                Unsupported,
                reason,
                key,
                "Hoplet cannot reproduce this from the inventory",
                "convert it by hand before migrating",
            );
        }
        if !r.schedules.is_empty() {
            findings.add(
                Manual,
                "scheduled_jobs",
                key,
                "scheduled jobs are not exported",
                "recreate them and disable the source jobs at switch",
            );
        }

        for variable in &r.variables {
            if variable.preview {
                continue;
            }
            let public = hoplet_config::is_public_build_env_key(&variable.key);
            let runtime = variable.runtime != Some(false)
                && !public
                && hoplet_config::is_valid_env_key(&variable.key);
            if !runtime {
                findings.add(
                    Manual,
                    "variable_not_referenced",
                    &format!("{key} {}", variable.key),
                    "a build-only, public or unusual key is not in hoplet.toml",
                    "set it by hand",
                );
            }
            secrets.push(SecretReference {
                source: key.clone(),
                key: safe(&variable.key),
                vault: runtime.then(|| format!("{name}/{}", safe(&variable.key))),
                project: project.clone(),
            });
        }
        if !r.variables.is_empty() {
            findings.add(
                InputRequired,
                "secret_values_required",
                key,
                "no variable values were exported",
                "set each listed secret in the project vault",
            );
        }

        let mut volumes = Vec::new();
        for (index, mount) in r.mounts.iter().enumerate() {
            let path = safe(&mount.target);
            if r.mounts[..index].iter().any(|m| m.target == mount.target) {
                findings.add(
                    Blocked,
                    "path_collision",
                    key,
                    "two mounts use one container path",
                    "fix the mounts on the source",
                );
            }
            let declare = mount.kind == "volume"
                && engine(&r.kind).is_none()
                && path.starts_with('/')
                && !path.contains(':');
            let volume = declare.then(|| {
                // One name per source volume, so shortening never merges two.
                let origin = match &mount.source {
                    Some(source) => (r.server_id.as_deref(), source.as_str()),
                    None => (Some(key.as_str()), mount.target.as_str()),
                };
                let base = volume_of
                    .entry(origin)
                    .or_insert_with(|| unique(slug(origin.1, "data"), &mut volume_names));
                format!("{base}:{path}")
            });
            if declare {
                volumes.extend(volume.clone());
            } else if engine(&r.kind).is_none() {
                findings.add(
                    Manual,
                    "mount_not_declared",
                    key,
                    "a bind or file mount is not in hoplet.toml",
                    "move its content and declare storage by hand",
                );
            }
            storage.push(StorageMapping {
                source: key.clone(),
                from: mount.source.as_deref().map(safe),
                path,
                volume,
            });
        }
        if engine(&r.kind).is_some() || !r.mounts.is_empty() {
            outage.insert("stop writes for the final data copy");
            findings.add(
                InputRequired,
                "data_not_moved",
                key,
                "the new volume or database starts empty",
                "dump, copy and verify the data yourself",
            );
        }

        let mut hostnames = Vec::new();
        for domain in &r.domains {
            let Ok(url) = url::Url::parse(domain) else {
                continue;
            };
            let Some(host) = url.host_str() else { continue };
            let host = safe(&host.to_ascii_lowercase());
            if url.path() != "/" || url.port().is_some() {
                findings.add(
                    Unsupported,
                    "path_or_port_route",
                    key,
                    "path and custom port routes are not exported",
                    "plan this route by hand",
                );
                continue;
            }
            let other = hosts
                .insert(host.clone(), key.clone())
                .filter(|other| other != key);
            if inputs.target.domains.contains(&host) || other.is_some() {
                for claimant in other.iter().chain([key]) {
                    findings.add(
                        Blocked,
                        "domain_conflict",
                        &format!("{claimant} {host}"),
                        "two services would claim one domain",
                        "keep one claim or select fewer resources",
                    );
                }
            }
            if !hostnames.contains(&host) {
                outage.insert("switch routing and certificates");
                routes.push(Route {
                    domain: host.clone(),
                    source: key.clone(),
                    target: format!("{project}/{name}"),
                });
                hostnames.push(host);
            }
        }

        if let Some(engine) = engine(&r.kind) {
            let version = r
                .image
                .as_deref()
                .and_then(|i| i.rsplit_once(':'))
                .map(|(_, tag)| tag)
                .filter(|t| !t.contains('/') && t.starts_with(|c: char| c.is_ascii_digit()))
                .map(str::to_string);
            if version.is_none() {
                findings.add(
                    InputRequired,
                    "database_version_unknown",
                    key,
                    "a different engine version may reject the data",
                    "set version in hoplet.toml",
                );
            }
            spec.databases.insert(
                name,
                DatabaseSpec {
                    engine,
                    version,
                    memory: None,
                    backups: None,
                },
            );
            continue;
        }
        if r.kind != "application"
            || matches!(
                r.build_type.as_deref(),
                Some("dockercompose" | "docker-compose")
            )
        {
            findings.add(
                Unsupported,
                "stack_not_exported",
                key,
                "Compose and service stacks are omitted and the export is incomplete",
                "review the original Compose file and declare it by hand",
            );
            continue;
        }

        let image = r.image.as_deref().map(safe).filter(|i| i != "[redacted]");
        let repository = r.repository.as_deref().and_then(repository);
        // A repository wins: the image name is then only where builds are pushed.
        let source = match (repository, image) {
            (Some(url), _) => {
                if !url.contains("://") {
                    findings.add(
                        InputRequired,
                        "repository_address",
                        key,
                        "the Git host is not known",
                        "replace the repository in hoplet.toml with its full URL",
                    );
                }
                findings.add(
                    InputRequired,
                    "git_access",
                    key,
                    "Git credentials are not exported",
                    "authorize Hoplet to read the repository",
                );
                ServiceSourceSpec::Git {
                    url,
                    branch: r.branch.as_deref().map(safe),
                }
            }
            (None, Some(image)) => ServiceSourceSpec::Image { image },
            (None, None) => {
                findings.add(
                    InputRequired,
                    "source_unknown",
                    key,
                    "the service is omitted from hoplet.toml",
                    "add its Git URL or image by hand",
                );
                continue;
            }
        };
        let build_type = match (&source, r.build_type.as_deref()) {
            (ServiceSourceSpec::Git { .. }, Some("dockerfile")) => Some(BuildType::Dockerfile),
            (ServiceSourceSpec::Git { .. }, Some("railpack")) => Some(BuildType::Railpack),
            (ServiceSourceSpec::Git { .. }, _) => {
                findings.add(
                    Manual,
                    "build_conversion",
                    key,
                    "the source build method has no exact equivalent",
                    "test a build and set build_type",
                );
                None
            }
            _ => None,
        };
        let port = lookup(&inputs.ports, r).copied();
        if port.is_none() {
            findings.add(
                InputRequired,
                "port_unknown",
                key,
                "routing needs the port the service listens on",
                "set it under ports",
            );
        }
        if r.desired_replicas.is_some_and(|n| n > 1) {
            findings.add(
                Unsupported,
                "replicas",
                key,
                "Hoplet runs one instance from this file",
                "accept one instance or keep the service on the source",
            );
        }
        volumes.sort();
        hostnames.sort();
        spec.services.insert(
            name.clone(),
            ServiceSpec {
                env: secrets
                    .iter()
                    .filter(|s| s.source == *key)
                    .filter_map(|s| Some((s.key.clone(), format!("vault:{}", s.vault.as_ref()?))))
                    .collect(),
                source: Some(source),
                build_type,
                port,
                // Keep public routes in the review report until deliberate cutover.
                domains: Vec::new(),
                volumes,
                memory: lookup(&inputs.memory_bytes, r).map(|b| hoplet_api::MemorySpec {
                    high_bytes: None,
                    max_bytes: Some(*b),
                }),
                ..Default::default()
            },
        );
    }
    projects.retain(|_, p| !p.services.is_empty() || !p.databases.is_empty());

    // Capacity. Unknown is never treated as enough.
    let total = |sizes: &BTreeMap<String, u64>, needed: &dyn Fn(&Resource) -> bool| {
        selected
            .iter()
            .map(|k| all[k])
            .filter(|r| needed(r))
            .try_fold(0u64, |sum, r| Some(sum.saturating_add(*lookup(sizes, r)?)))
    };
    let required_disk_bytes = total(&inputs.data_bytes, &|r| {
        engine(&r.kind).is_some() || !r.mounts.is_empty()
    })
    .map(|n| n.saturating_mul(DISK_FACTOR));
    let peak_memory_bytes = total(&inputs.memory_bytes, &|_| true);
    for (need, free, unknown, short) in [
        (
            required_disk_bytes,
            inputs.target.disk_free_bytes,
            "disk_unknown",
            "disk_shortfall",
        ),
        (
            peak_memory_bytes,
            inputs.target.memory_free_bytes,
            "memory_unknown",
            "memory_shortfall",
        ),
    ] {
        match (need, free) {
            (Some(need), Some(free)) if need > free => findings.add(
                Blocked,
                short,
                "target",
                "the target cannot hold the selection",
                "free capacity or select fewer resources",
            ),
            (Some(_), Some(_)) => {}
            _ => findings.add(
                InputRequired,
                unknown,
                "target",
                "capacity was not checked",
                "give resource sizes and target free space in the inputs",
            ),
        }
    }

    let resources = all
        .iter()
        .map(|(key, r)| {
            let has = |wanted: &[Availability]| {
                findings.0.iter().any(|f| {
                    wanted.contains(&f.availability)
                        && (f.affected == *key || f.affected.starts_with(&format!("{key} ")))
                })
            };
            let hosts_selected = selected.iter().any(|k| {
                let child = all[k];
                (r.kind == "project" && child.project_id.as_ref() == Some(&r.native_id))
                    || (r.kind == "environment"
                        && child.environment_id.as_ref() == Some(&r.native_id))
            });
            let disposition = if retained.contains(key) {
                Disposition::Retained
            } else if replaced.contains(key) {
                Disposition::Replaced
            } else if hosts_selected {
                Disposition::Migrate
            } else if !selected.contains(key) {
                Disposition::Excluded
            } else if has(&[Blocked, Unsupported]) {
                Disposition::Blocked
            } else if has(&[InputRequired, Manual]) {
                Disposition::AwaitingInput
            } else {
                Disposition::Migrate
            };
            PlannedResource {
                id: key.clone(),
                name: safe(&r.name),
                disposition,
                target: targets.get(key).cloned(),
            }
        })
        .collect();

    let edges = dependencies
        .iter()
        .map(|d| (d.from.clone(), d.to.clone()))
        .collect();
    let blocked = findings
        .0
        .iter()
        .any(|f| matches!(f.availability, Blocked | Unsupported));
    let mut managed = Vec::new();
    if inventory.coverage.api_complete && !blocked && projects.len() == 1 && dependencies.is_empty()
    {
        for key in &selected {
            let r = all[key];
            if r.kind != "application"
                || !r.variables.is_empty()
                || !r.mounts.is_empty()
                || !r.schedules.is_empty()
                || !r.manual.is_empty()
                || r.domains.len() > 1
            {
                continue;
            }
            let Some((project, name)) = targets.get(key).and_then(|s| s.split_once('/')) else {
                continue;
            };
            let Some(svc) = projects.get(project).and_then(|p| p.services.get(name)) else {
                continue;
            };
            let Some(port) = svc.port else { continue };
            let source = match &svc.source {
                Some(ServiceSourceSpec::Git { url, branch }) => {
                    hoplet_api::MigrationAppSource::Git {
                        url: url.clone(),
                        branch: branch.clone(),
                    }
                }
                Some(ServiceSourceSpec::Image { image }) if r.repository.is_none() => {
                    hoplet_api::MigrationAppSource::Image {
                        image: image.clone(),
                    }
                }
                _ => continue,
            };
            let route_host = routes
                .iter()
                .find(|route| route.source == *key)
                .map(|route| route.domain.clone());
            if !r.domains.is_empty() && route_host.is_none() {
                continue;
            }
            let app = hoplet_api::MigrationAppDraft {
                project_id: String::new(),
                step_key: String::new(),
                server_id: r
                    .server_id
                    .clone()
                    .unwrap_or_else(|| inventory.platform.to_owned()),
                environment: r
                    .environment_id
                    .clone()
                    .unwrap_or_else(|| project.to_owned()),
                native_id: r.native_id.clone(),
                name: name.to_owned(),
                source,
                port,
                build_type: svc.build_type,
                dockerfile: svc.dockerfile.clone(),
                memory_bytes: svc.memory.as_ref().and_then(|m| m.max_bytes),
                health_path: None,
                route_host,
            };
            if crate::apps::check(&app).is_ok() {
                managed.push(app);
            }
        }
    }
    if managed.len() != selected.len() {
        managed.clear();
    }
    let mut plan = Plan {
        managed,
        schema_version: 1,
        platform: inventory.platform,
        instance: safe(&inventory.instance),
        source_fingerprint: fingerprint(inventory)?,
        target_revision: inputs.target.revision.clone(),
        digest: String::new(),
        status: if blocked { "blocked" } else { "input_required" },
        resources,
        start_groups: start_groups(&selected, &edges),
        dependencies: dependencies.into_iter().collect(),
        projects,
        secrets,
        storage,
        routes,
        required_disk_bytes,
        peak_memory_bytes,
        outage_reasons: outage.into_iter().collect(),
        steps: vec![
            "resolve every finding and plan again",
            "set secrets in each project vault",
            "apply each hoplet.toml without its domains",
            "copy and verify data",
            "verify services privately",
            "stop source writers, copy the final data and switch domains",
        ],
        approvals: vec![
            "the reviewed plan digest",
            "the maintenance window",
            "removal of source resources, separately",
        ],
        recovery_boundaries: vec![
            "before the switch the source stays in charge",
            "after the target accepts writes, reconcile data before going back",
        ],
        findings: findings.0.into_iter().collect(),
        source_gaps: inventory
            .coverage
            .gaps
            .iter()
            .map(|Gap { code, affected, .. }| format!("{code} {}", safe(affected)))
            .collect(),
        limitations: LIMITATIONS,
    };
    plan.digest = hash(&(&plan, inputs))?;
    Ok(plan)
}

/// Export files as `(name, content)`. Every name is a plain file name.
pub fn export(plan: &Plan) -> anyhow::Result<Vec<(String, String)>> {
    let mut files = Vec::new();
    let mut readme = String::from(
        "# INCOMPLETE migration export\n\nDo not treat this as a full copy of the source. See report.json for every resource and finding.\n\nReview source domains in report.json. Eligible apps.json hosts stay staged until cutover.\n\n## Limitations\n\n",
    );
    for limitation in plan.limitations {
        readme.push_str(&format!("- {limitation}\n"));
    }
    files.push(("README.md".into(), readme));
    files.push((
        "report.json".into(),
        serde_json::to_string_pretty(plan)? + "\n",
    ));
    if !plan.managed.is_empty()
        && plan.instance != "[redacted]"
        && plan.instance.len() <= 256
        && !plan.instance.is_empty()
        && plan
            .instance
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " ._:/-".contains(c))
    {
        let mut apps = serde_json::to_value(&plan.managed)?;
        for item in apps.as_array_mut().into_iter().flatten() {
            if let Some(fields) = item.as_object_mut() {
                fields.remove("project_id");
                fields.remove("step_key");
            }
        }
        let input = serde_json::json!({
            "name": format!("{} migration", plan.platform),
            "source_instance": plan.instance,
            "source_fingerprint": plan.source_fingerprint,
            "apps": apps,
        });
        files.push((
            "apps.json".into(),
            serde_json::to_string_pretty(&input)? + "\n",
        ));
    }
    let mut variables =
        String::from("# Keys only. Set values in the project vault, not in this file.\n");
    for s in &plan.secrets {
        let place = match &s.vault {
            Some(path) => format!("project {} secret {path}", s.project),
            None => format!("project {} set by hand", s.project),
        };
        variables.push_str(&format!("\n# {} -> {place}\n{}=\n", s.source, s.key));
    }
    files.push(("variables.env.template".into(), variables));
    for (name, spec) in &plan.projects {
        files.push((
            format!("{name}.hoplet.toml"),
            hoplet_config::render_v2(spec),
        ));
    }
    Ok(files)
}
