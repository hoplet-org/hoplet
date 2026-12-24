//! App listing and resolution shared across CLI commands, adding local
//! `hoplet.toml` and Git `origin` resolution on top of `hoplet_mcp::ops::apps`.

use hoplet_api::App;
pub use hoplet_mcp::ops::apps::{list_apps, looks_like_uuid, match_app, resolve_app};

use crate::api::Client;
use crate::error::{CliError, CliResult};
use crate::link;

/// How [`resolve_app_or_linked_detailed`] found the target app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveSource {
    Explicit,
    HopletToml,
    GitOrigin {
        origin_url: String,
        branch: Option<String>,
    },
}

/// Resolved app together with how it was matched.
#[derive(Debug, Clone)]
pub struct ResolvedApp {
    pub app: App,
    pub via: ResolveSource,
}

/// Resolves an explicit `<app>` argument, nearest `hoplet.toml`, or exact Git `origin`
/// remote match against deployed non-preview apps on the active server.
pub async fn resolve_app_or_linked_detailed(
    api: &Client,
    wanted: Option<&str>,
) -> CliResult<ResolvedApp> {
    if let Some(w) = wanted.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(ResolvedApp {
            app: resolve_app(api, w).await?,
            via: ResolveSource::Explicit,
        });
    }
    if let Some((_, link)) = link::discover()? {
        let app_ref = link.require_single_app()?;
        return Ok(ResolvedApp {
            app: resolve_app(api, &app_ref).await?,
            via: ResolveSource::HopletToml,
        });
    }
    if let Ok(cwd) = std::env::current_dir()
        && let Some(origin_url) = link::read_origin_url(&cwd)
    {
        let branch = link::read_current_branch(&cwd);
        let apps = api.list_apps(None).await?;
        if let Some(app) = match_app_by_git_origin(apps, &origin_url, branch.as_deref())? {
            return Ok(ResolvedApp {
                app,
                via: ResolveSource::GitOrigin { origin_url, branch },
            });
        }
        return Err(CliError::message(format!(
            "no app on this server matches git origin `{origin_url}`. Specify an app, or link this directory with: hoplet link <app>"
        )));
    }
    Err(CliError::message(
        "specify an app, or link this directory with: hoplet link <app>",
    ))
}

/// Resolves an explicit `<app>` argument, nearest `hoplet.toml`, or exact Git `origin` match.
pub async fn resolve_app_or_linked(api: &Client, wanted: Option<&str>) -> CliResult<App> {
    Ok(resolve_app_or_linked_detailed(api, wanted).await?.app)
}

/// Strictly matches a local Git `origin` URL against non-preview server apps.
///
/// - 0 matches → `Ok(None)`
/// - 1 match → `Ok(Some(app))`
/// - >1 matches → narrows by `app.git_branch == current_branch`; if still ambiguous, errors
///   instead of guessing so a user never accidentally deploys to the wrong environment/service.
pub fn match_app_by_git_origin(
    apps: Vec<App>,
    origin_url: &str,
    branch: Option<&str>,
) -> CliResult<Option<App>> {
    let Some(want) = link::normalize_git_url(origin_url) else {
        return Ok(None);
    };
    let mut hits: Vec<App> = apps
        .into_iter()
        .filter(|a| {
            a.parent_app_id.is_none()
                && a.git_url
                    .as_deref()
                    .and_then(link::normalize_git_url)
                    .is_some_and(|u| u == want)
        })
        .collect();

    if hits.is_empty() {
        return Ok(None);
    }
    if hits.len() == 1 {
        return Ok(Some(hits.remove(0)));
    }
    if let Some(b) = branch.map(str::trim).filter(|s| !s.is_empty()) {
        let mut by_branch: Vec<App> = hits
            .iter()
            .filter(|a| a.git_branch.as_deref() == Some(b))
            .cloned()
            .collect();
        if by_branch.len() == 1 {
            return Ok(Some(by_branch.remove(0)));
        }
    }
    let names: Vec<String> = hits
        .iter()
        .map(|a| match a.git_branch.as_deref() {
            Some(b) => format!("{}/{} ({b})", a.project_name, a.name),
            None => format!("{}/{}", a.project_name, a.name),
        })
        .collect();
    Err(CliError::message(format!(
        "git origin `{want}` matches several apps: {}. Run `hoplet link <project/app>` or pass the app name explicitly",
        names.join(", ")
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hoplet_api::{AppStatus, SourceKind};

    fn fake_app(id: &str, project_id: &str, project_name: &str, name: &str, slug: &str) -> App {
        App {
            id: id.into(),
            project_id: project_id.into(),
            project_name: project_name.into(),
            name: name.into(),
            slug: slug.into(),
            source_kind: SourceKind::Image,
            build_type: hoplet_api::BuildType::Auto,
            image: Some("nginx:alpine".into()),
            git_url: None,
            git_branch: None,
            dockerfile_path: "Dockerfile".into(),
            compose_path: "docker-compose.yml".into(),
            compose_service: None,
            port: 80,
            memory_mb: None,
            cpu_millis: None,
            health_path: None,
            status: AppStatus::Running,
            current_deployment_id: None,
            host_port: None,
            domains: vec![],
            primary_url: None,
            volumes: vec![],
            last_crash: None,
            auto_deploy: false,
            framework: None,
            service_kind: hoplet_api::ServiceKind::Server,
            static_site: None,
            build_cmd: None,
            start_cmd: None,
            release_cmd: None,
            from_service: None,
            memory_high_mb: None,
            sleep_after_secs: None,
            sleeping: false,
            last_request_at: None,
            parent_app_id: None,
            preview_name: None,
            preview_expires_at: None,
            secrets_restart_needed: false,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn matches_app_by_git_origin_with_branch_disambiguation_and_preview_filtering() {
        let mut prod = fake_app("1", "p1", "Prod", "portfolio", "portfolio");
        prod.source_kind = SourceKind::Git;
        prod.git_url = Some("https://github.com/acme/portfolio.git".into());
        prod.git_branch = Some("main".into());

        let mut preview = fake_app("2", "p1", "Prod", "portfolio--pr-1", "portfolio--pr-1");
        preview.source_kind = SourceKind::Git;
        preview.git_url = Some("https://github.com/acme/portfolio.git".into());
        preview.git_branch = Some("main".into());
        preview.parent_app_id = Some("1".into());

        // Single non-preview match works across SSH vs HTTPS forms.
        let found = match_app_by_git_origin(
            vec![prod.clone(), preview.clone()],
            "git@github.com:Acme/Portfolio.git",
            Some("feat/new"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(found.id, "1");

        // Two non-preview apps sharing one repo disambiguate cleanly by branch.
        let mut staging = fake_app("3", "p2", "Staging", "portfolio-stg", "portfolio-stg");
        staging.source_kind = SourceKind::Git;
        staging.git_url = Some("https://github.com/acme/portfolio".into());
        staging.git_branch = Some("staging".into());

        let found_stg = match_app_by_git_origin(
            vec![prod.clone(), staging.clone()],
            "git@github.com:acme/portfolio.git",
            Some("staging"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(found_stg.id, "3");

        // Unmatched branch with multiple apps refuses to guess.
        let err = match_app_by_git_origin(
            vec![prod, staging],
            "git@github.com:acme/portfolio.git",
            Some("feature-x"),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("matches several apps"));
    }
}
