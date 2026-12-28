//! Read-only Coolify and Dokploy API discovery.
//!
//! Source responses carry raw secrets. Nothing is copied through: every output
//! field is extracted by name and environment values are reduced to a state.

mod coolify;
mod dokploy;
mod transport;

#[cfg(test)]
mod tests;

use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use transport::{Api, Failure};

const SCAN_TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Serialize, Debug)]
pub struct Inventory {
    pub schema_version: u32,
    pub platform: &'static str,
    /// Approved origin and base path. Never carries credentials.
    pub instance: String,
    pub version: Option<String>,
    pub coverage: Coverage,
    pub resources: Vec<Resource>,
}

#[derive(Serialize, Debug)]
pub struct Coverage {
    /// Nothing at all is unknown. API discovery alone cannot reach this.
    pub complete: bool,
    /// Every API probe was answered in a recognised shape.
    pub api_complete: bool,
    pub gaps: Vec<Gap>,
}

#[derive(Serialize, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Gap {
    pub code: &'static str,
    pub affected: String,
    pub remedy: &'static str,
}

#[derive(Serialize, Debug, Default)]
pub struct Resource {
    pub kind: String,
    pub native_id: String,
    pub name: String,
    pub project_id: Option<String>,
    pub environment_id: Option<String>,
    pub server_id: Option<String>,
    pub status: Option<String>,
    pub repository: Option<String>,
    pub branch: Option<String>,
    pub build_type: Option<String>,
    pub image: Option<String>,
    pub auto_deploy: Option<bool>,
    pub desired_replicas: Option<u64>,
    pub domains: Vec<String>,
    pub variables: Vec<Variable>,
    pub mounts: Vec<Mount>,
    pub schedules: Vec<Schedule>,
    /// Task counts per logical Swarm service, without task or container IDs.
    pub tasks: Vec<TaskGroup>,
    /// Reasons this resource needs a manual decision.
    pub manual: Vec<&'static str>,
}

#[derive(Serialize, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Variable {
    pub key: String,
    /// `present`, `empty`, `masked`, `hidden` or `reference`. Never the value.
    pub value: &'static str,
    pub build_time: Option<bool>,
    pub runtime: Option<bool>,
    pub preview: bool,
    pub references: Vec<String>,
}

#[derive(Serialize, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mount {
    pub kind: String,
    pub source: Option<String>,
    pub target: String,
}

#[derive(Serialize, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Schedule {
    pub name: String,
    pub cron: String,
    pub enabled: Option<bool>,
}

#[derive(Serialize, Debug)]
pub struct TaskGroup {
    pub service: String,
    pub running: usize,
    pub nodes: Vec<String>,
}

/// Discover what an existing installation holds. Sends `GET` requests only.
pub async fn scan(platform: &str, url: &str, token: &str) -> anyhow::Result<Inventory> {
    let platform = match platform {
        "coolify" => "coolify",
        "dokploy" => "dokploy",
        _ => anyhow::bail!("unsupported platform, expected coolify or dokploy"),
    };
    let api = Api::connect(platform, url, token).await?;
    let mut scan = Scan {
        api,
        version: None,
        gaps: Vec::new(),
        resources: Vec::new(),
        api_complete: true,
    };
    tokio::time::timeout(SCAN_TIMEOUT, async {
        match platform {
            "coolify" => coolify::scan(&mut scan).await,
            _ => dokploy::scan(&mut scan).await,
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("source scan timed out"))??;
    Ok(scan.finish(platform))
}

struct Scan {
    api: Api,
    version: Option<String>,
    gaps: Vec<Gap>,
    resources: Vec<Resource>,
    api_complete: bool,
}

impl Scan {
    fn gap(&mut self, code: &'static str, affected: impl Into<String>, remedy: &'static str) {
        self.gaps.push(Gap {
            code,
            affected: affected.into(),
            remedy,
        });
    }

    /// A probe that failed: a gap, unless the whole scan can no longer be trusted.
    fn failed(&mut self, failure: Failure, affected: &str) -> anyhow::Result<()> {
        let (code, remedy) = match failure {
            Failure::Auth | Failure::Redirect => return Err(failure.into()),
            Failure::Forbidden => ("access_denied", "grant read access to this token"),
            Failure::NotFound => ("not_available", "check the object and the source version"),
            Failure::RateLimited => ("rate_limited", "wait and scan again"),
            Failure::Unavailable => ("unreachable", "check the source and scan again"),
            Failure::TooLarge => ("response_too_large", "review this object manually"),
            Failure::Invalid => ("unexpected_response", "check the source version"),
            Failure::Limit => ("request_limit", "review the remaining objects manually"),
        };
        self.api_complete = false;
        self.gap(code, affected, remedy);
        Ok(())
    }

    async fn get(
        &mut self,
        path: &[&str],
        query: &[(&str, &str)],
        affected: &str,
    ) -> anyhow::Result<Option<Value>> {
        match self.api.get_json(path, query).await {
            Ok(value) => Ok(Some(value)),
            Err(failure) => self.failed(failure, affected).map(|()| None),
        }
    }

    /// A list response. Anything else, such as a paginated envelope, is unknown.
    async fn list(
        &mut self,
        path: &[&str],
        query: &[(&str, &str)],
        affected: &str,
    ) -> anyhow::Result<Vec<Value>> {
        match self.get(path, query, affected).await? {
            Some(Value::Array(items)) => Ok(items),
            Some(_) => self.failed(Failure::Invalid, affected).map(|()| Vec::new()),
            None => Ok(Vec::new()),
        }
    }

    fn finish(mut self, platform: &'static str) -> Inventory {
        self.gap(
            "runtime_not_inspected",
            "instance",
            "run a runtime scan on each server for volumes, sizes and unmanaged containers",
        );
        if self
            .resources
            .iter()
            .flat_map(|r| &r.variables)
            .any(|v| matches!(v.value, "masked" | "hidden"))
        {
            self.gap(
                "values_unreadable",
                "variables",
                "supply the masked or hidden values before migrating",
            );
        }
        for resource in &mut self.resources {
            resource.domains.sort();
            resource.domains.dedup();
            resource.variables.sort();
            resource.mounts.sort();
            resource.schedules.sort();
            resource.manual.sort();
            resource.manual.dedup();
            resource.tasks.sort_by(|a, b| a.service.cmp(&b.service));
        }
        self.resources
            .sort_by(|a, b| (&a.kind, &a.native_id).cmp(&(&b.kind, &b.native_id)));
        self.gaps.sort();
        self.gaps.dedup();
        Inventory {
            schema_version: 1,
            platform,
            instance: self.api.instance(),
            version: self.version,
            coverage: Coverage {
                complete: self.gaps.is_empty(),
                api_complete: self.api_complete,
                gaps: self.gaps,
            },
            resources: self.resources,
        }
    }
}

// Field extraction. Each helper returns only what it recognises.

fn clean(text: &str) -> Option<String> {
    let text: String = text.chars().filter(|c| !c.is_control()).take(256).collect();
    (!text.is_empty()).then_some(text)
}

fn text(value: &Value, field: &str) -> Option<String> {
    clean(value.get(field)?.as_str()?)
}

/// An identifier that is safe to put in a request path or query.
fn ident(value: &Value) -> Option<String> {
    let id = match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let safe = id.len() <= 128
        && id.chars().any(|c| c.is_ascii_alphanumeric())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    safe.then_some(id)
}

fn id_of(value: &Value, field: &str) -> Option<String> {
    ident(value.get(field)?)
}

fn items<'a>(value: &'a Value, field: &str) -> &'a [Value] {
    value
        .get(field)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Repository location without user info, query or fragment.
fn repository(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.contains("://") {
        let mut url = url::Url::parse(raw).ok()?;
        if !matches!(url.scheme(), "http" | "https" | "ssh" | "git") || url.host_str().is_none() {
            return None;
        }
        url.set_username("").ok()?;
        url.set_password(None).ok()?;
        url.set_query(None);
        url.set_fragment(None);
        return clean(url.as_str());
    }
    let bare = raw.rsplit('@').next()?.split(['?', '#']).next()?;
    clean(bare).filter(|s| !s.contains(char::is_whitespace))
}

fn image(raw: &str) -> Option<String> {
    let credentials = raw
        .split_once('@')
        .is_some_and(|(_, rest)| !rest.starts_with("sha256:"));
    if credentials || raw.contains("://") || raw.contains(char::is_whitespace) {
        return None;
    }
    clean(raw)
}

/// `scheme://host[:port]/path` for one configured domain.
fn domain(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let url = if raw.contains("://") {
        url::Url::parse(raw)
    } else {
        url::Url::parse(&format!("http://{raw}"))
    }
    .ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    clean(&format!(
        "{}://{}{port}{}",
        url.scheme(),
        url.host_str()?,
        url.path()
    ))
}

fn key(raw: &str) -> Option<String> {
    let valid = !raw.is_empty()
        && raw.len() <= 256
        && !raw.starts_with(|c: char| c.is_ascii_digit())
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
    valid.then(|| raw.to_string())
}

/// Shared-variable references such as `{{project.NAME}}`.
fn references(value: &str) -> Vec<String> {
    let mut found: Vec<String> = value
        .split("{{")
        .skip(1)
        .filter_map(|part| {
            let (scope, name) = part.split_once("}}")?.0.trim().split_once('.')?;
            matches!(scope, "team" | "project" | "environment" | "server")
                .then(|| Some(format!("{scope}.{}", key(name)?)))?
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

fn value_state(value: Option<&str>) -> (&'static str, Vec<String>) {
    let Some(value) = value else {
        return ("hidden", Vec::new());
    };
    let found = references(value);
    let trimmed = value.trim_matches(['"', '\'']);
    let state = if !found.is_empty() {
        "reference"
    } else if trimmed.is_empty() {
        "empty"
    } else if trimmed.chars().all(|c| matches!(c, '*' | '•'))
        || matches!(
            trimmed.to_ascii_lowercase().as_str(),
            "[redacted]" | "<redacted>" | "(redacted)" | "[hidden]" | "(hidden)"
        )
    {
        "masked"
    } else {
        "present"
    };
    (state, found)
}
