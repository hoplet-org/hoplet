//! Fine-grained limits on remote MCP connections (`McpScopePolicy`).
//!
//! Every MCP tool, resource and task reaches the server through loopback REST with
//! the connection's own token, so [`enforce`] is the one gate. It denies any route
//! without a rule in [`rule`]: a new endpoint stays closed to policy connections
//! until someone adds it. Spec plans are also checked change by change in
//! [`check_plan`], because one plan can touch many resources.

use std::collections::BTreeSet;

use axum::{
    body::{Body, to_bytes},
    extract::{FromRequestParts, MatchedPath, RawPathParams, Request, State},
    http::{Method, header, request::Parts},
    middleware::Next,
    response::{IntoResponse, Response},
};
use hoplet_api::{
    McpActionRule as ActionRule, McpApprovalRules, McpCapability as Cap, McpEnvironment as Env,
    McpPolicyPreset as Preset, McpScopePolicy as Policy, SpecChange, SpecPlanRequest, TokenKind,
    spec::ProjectSpec,
};
use serde_json::Value;
use sqlx::Row;

use crate::{
    auth::{Auth, Developer},
    crypto,
    databases::DEFAULT_DATABASE_MEMORY_MB,
    deploy::DEFAULT_APP_MEMORY_MB,
    error::{ApiError, ApiResult},
    state::{AppState, now, ts},
};

const MAX_REQUEST_BYTES: usize = 2 * 1024 * 1024;
const MAX_LIST_BYTES: usize = 16 * 1024 * 1024;

/// Any of these lets a connection see the apps and projects in its scope.
const APP_ANY: &[Cap] = &[
    Cap::AppsRead,
    Cap::AppsDeploy,
    Cap::AppsRestart,
    Cap::PreviewsManage,
    Cap::LogsRead,
    Cap::EnvReadKeys,
    Cap::EnvWrite,
];
const DB_ANY: &[Cap] = &[
    Cap::DatabasesRead,
    Cap::DatabasesBackup,
    Cap::DatabasesMutate,
    Cap::StorageManage,
];
const DEPLOY_ANY: &[Cap] = &[Cap::AppsDeploy, Cap::PreviewsManage];
const PLAN_ANY: &[Cap] = &[Cap::AppsDeploy, Cap::EnvWrite, Cap::DatabasesMutate];
const ALL_ENVS: [Env; 3] = [Env::Preview, Env::Staging, Env::Production];

/// Preview fields a `previews:manage` connection may patch without `apps:deploy`.
const PREVIEW_PATCH_FIELDS: &[&str] = &[
    "git_branch",
    "port",
    "health_path",
    "memory_mb",
    "cpu_millis",
    "sleep_after_secs",
    "build_env",
];

// ---------------------------------------------------------------- policies

/// Fill in what a preset stands for. `custom` is kept as sent.
pub fn expand(mut p: Policy) -> Policy {
    use Cap::*;
    let read = [AppsRead, LogsRead, EnvReadKeys, DatabasesRead, SystemRead];
    let (capabilities, approvals) = match p.preset {
        Preset::Custom => {
            p.capabilities.sort();
            p.capabilities.dedup();
            p.environments.sort();
            p.environments.dedup();
            return p;
        }
        Preset::Observer => (read.to_vec(), McpApprovalRules::default()),
        Preset::PreviewSandbox => (
            [&read[..], &[PreviewsManage]].concat(),
            McpApprovalRules::default(),
        ),
        Preset::ProjectDeveloper => (
            [
                &read[..],
                &[
                    AppsDeploy,
                    AppsRestart,
                    PreviewsManage,
                    EnvWrite,
                    DatabasesBackup,
                    DatabasesMutate,
                ],
            ]
            .concat(),
            McpApprovalRules {
                destructive: ActionRule::RequireApproval,
                prod_deploy: ActionRule::Allow,
                ram_increase: ActionRule::RequireApproval,
            },
        ),
    };
    p.capabilities = capabilities;
    p.capabilities.sort();
    p.environments = ALL_ENVS.to_vec();
    p.approvals = approvals;
    p
}

/// Check a policy a person chose, before it is stored.
pub async fn validate(state: &AppState, org_id: &str, policy: Policy) -> ApiResult<Policy> {
    let mut p = expand(policy);
    if p.capabilities.is_empty() || p.environments.is_empty() {
        return Err(ApiError::validation(
            "a policy needs at least one capability and one environment",
        ));
    }
    if p.preset == Preset::ProjectDeveloper && p.project_ids.is_none() {
        return Err(ApiError::validation(
            "choose the projects a Project Developer may work in",
        ));
    }
    if let Some(ids) = &mut p.project_ids {
        ids.sort();
        ids.dedup();
        if ids.is_empty() {
            return Err(ApiError::validation("choose at least one project"));
        }
        for id in ids.iter() {
            let found: Option<i64> =
                sqlx::query_scalar("SELECT 1 FROM projects WHERE id = ? AND org_id = ?")
                    .bind(id)
                    .bind(org_id)
                    .fetch_optional(&state.db)
                    .await?;
            if found.is_none() {
                return Err(ApiError::NotFound("project"));
            }
        }
    }
    if p.preview_ram_limit_mb.is_some_and(|limit| limit < 64) {
        return Err(ApiError::validation(
            "preview memory must be at least 64 MB",
        ));
    }
    if p.max_previews == Some(0) {
        return Err(ApiError::validation("preview limits must be above zero"));
    }
    if let Some(raw) = &p.expires_at {
        let at = hoplet_api::parse_timestamp(raw)
            .map_err(|_| ApiError::validation("expires_at must be an RFC 3339 time"))?;
        // Stored times are compared as text, so they must share one format.
        let at = ts(at.to_offset(time::UtcOffset::UTC));
        if at <= now() {
            return Err(ApiError::validation("expires_at must be in the future"));
        }
        p.expires_at = Some(at);
    }
    Ok(p)
}

/// Read the policy of an OAuth connection. `Ok(None)` only for a connection that
/// exists and has none: a missing, expired or unreadable one is an error.
async fn connection_policy(state: &AppState, token_id: &str) -> ApiResult<Option<Policy>> {
    let stored: Option<Option<String>> =
        sqlx::query_scalar("SELECT scope_policy FROM oauth_connections WHERE token_id = ?")
            .bind(token_id)
            .fetch_optional(&state.db)
            .await?;
    let Some(json) = stored.ok_or(ApiError::Unauthorized)? else {
        return Ok(None);
    };
    let policy: Policy = serde_json::from_str(&json)
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("reading a connection's policy: {e}")))?;
    if policy.expires_at.as_ref().is_some_and(|at| *at <= now()) {
        return Err(ApiError::Unauthorized);
    }
    Ok(Some(policy))
}

/// The policy of the calling connection. `None` means its role is the only limit.
pub async fn policy_for(
    state: &AppState,
    kind: Option<TokenKind>,
    token_id: Option<&str>,
) -> ApiResult<Option<Policy>> {
    match (kind, token_id) {
        (Some(TokenKind::Oauth), Some(id)) => connection_policy(state, id).await,
        (Some(TokenKind::Oauth), None) => Err(ApiError::Unauthorized),
        _ => Ok(None),
    }
}

// ---------------------------------------------------------------- decisions

fn deny(msg: impl Into<String>) -> ApiError {
    ApiError::PolicyDenied(format!(
        "insufficient_scope: {}. The user can change this connection's access in Hoplet under Settings → Connections.",
        msg.into()
    ))
}

fn names(caps: &[Cap]) -> String {
    let names: Vec<String> = caps
        .iter()
        .filter_map(|c| serde_json::to_value(c).ok())
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    names.join(" or ")
}

fn need(p: &Policy, any: &[Cap]) -> ApiResult<()> {
    if any.iter().any(|c| p.capabilities.contains(c)) {
        Ok(())
    } else {
        Err(deny(format!("this needs {}", names(any))))
    }
}

fn in_project(p: &Policy, project_id: &str) -> bool {
    p.project_ids
        .as_ref()
        .is_none_or(|ids| ids.iter().any(|id| id == project_id))
}

fn need_project(p: &Policy, project_id: &str) -> ApiResult<()> {
    if in_project(p, project_id) {
        Ok(())
    } else {
        Err(deny("that project is outside this connection's scope"))
    }
}

fn need_env(p: &Policy, env: Env) -> ApiResult<()> {
    if p.environments.contains(&env) {
        Ok(())
    } else {
        let env = serde_json::to_value(env).unwrap_or_default();
        Err(deny(format!(
            "{} is outside this connection's environments",
            env.as_str().unwrap_or("that environment")
        )))
    }
}

/// Specs, plans and vault secrets span every environment of a project.
fn need_whole_project(p: &Policy, project_id: &str) -> ApiResult<()> {
    need_project(p, project_id)?;
    ALL_ENVS.iter().try_for_each(|env| need_env(p, *env))
}

fn need_all_projects(p: &Policy) -> ApiResult<()> {
    if p.project_ids.is_none() {
        Ok(())
    } else {
        Err(deny("this is server-wide and needs access to all projects"))
    }
}

/// For a direct call, `require_approval` also refuses: only spec plans can wait.
fn direct(rule: ActionRule, action: &str) -> ApiResult<()> {
    match rule {
        ActionRule::Allow => Ok(()),
        ActionRule::Block => Err(deny(format!("its policy blocks {action}"))),
        ActionRule::RequireApproval => Err(deny(format!(
            "{action} needs human approval. Propose it with hoplet_plan_config and hoplet_apply_config, or ask a person to do it in Hoplet"
        ))),
    }
}

struct Target {
    project_id: String,
    env: Env,
    /// A preview this connection did not create. It can read it, never change it:
    /// previews run with their parent's secrets.
    foreign: bool,
}

fn app_env(preview: bool, environment: &str) -> Env {
    match environment {
        _ if preview => Env::Preview,
        "staging" => Env::Staging,
        _ => Env::Production,
    }
}

impl Target {
    fn check(&self, p: &Policy) -> ApiResult<()> {
        need_project(p, &self.project_id)?;
        need_env(p, self.env)
    }

    /// A change to an app. `previews:manage` stands in for `cap` on previews when
    /// `preview_ok`; `deploys` marks changes that reach what production runs.
    fn change(
        &self,
        p: &Policy,
        cap: Cap,
        preview_ok: bool,
        deploys: bool,
        destructive: bool,
    ) -> ApiResult<()> {
        self.check(p)?;
        if self.foreign {
            return Err(deny(
                "this preview was not created by this connection, so it can only be read",
            ));
        }
        if preview_ok && self.env == Env::Preview && p.capabilities.contains(&Cap::PreviewsManage) {
            return Ok(());
        }
        need(p, &[cap])?;
        if destructive {
            direct(p.approvals.destructive, "destructive changes")?;
        }
        if deploys && self.env == Env::Production {
            direct(p.approvals.prod_deploy, "production changes")?;
        }
        Ok(())
    }
}

async fn app_target(state: &AppState, caller: &Caller, id: &str) -> ApiResult<Target> {
    let row = sqlx::query(
        "SELECT project_id, environment, parent_app_id, preview_connection_id
           FROM apps WHERE id = ? AND org_id = ?",
    )
    .bind(id)
    .bind(&caller.org_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| deny("that app is outside this connection's scope"))?;
    let preview = row.get::<Option<String>, _>("parent_app_id").is_some();
    let owner: Option<String> = row.get("preview_connection_id");
    Ok(Target {
        project_id: row.get("project_id"),
        env: app_env(preview, row.get("environment")),
        foreign: preview && owner.as_deref() != Some(caller.token_id.as_str()),
    })
}

async fn database_target(state: &AppState, caller: &Caller, id: &str) -> ApiResult<Target> {
    let row = sqlx::query(
        "SELECT d.project_id, d.preview_app_id, a.preview_connection_id
           FROM databases d LEFT JOIN apps a ON a.id = d.preview_app_id
          WHERE d.id = ? AND d.org_id = ?",
    )
    .bind(id)
    .bind(&caller.org_id)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| deny("that database is outside this connection's scope"))?;
    let preview = row.get::<Option<String>, _>("preview_app_id").is_some();
    Ok(Target {
        project_id: row.get("project_id"),
        // Databases carry no environment, so all but preview ones count as production.
        env: app_env(preview, "production"),
        foreign: preview
            && row
                .get::<Option<String>, _>("preview_connection_id")
                .as_deref()
                != Some(caller.token_id.as_str()),
    })
}

/// Check a restore of `database_id`. Returns whether a person has to approve it
/// first; a block refuses it.
pub async fn check_restore(
    state: &AppState,
    p: &Policy,
    org_id: &str,
    token_id: &str,
    database_id: &str,
) -> ApiResult<bool> {
    let caller = Caller {
        token_id: token_id.to_owned(),
        org_id: org_id.to_owned(),
        policy: p.clone(),
    };
    let target = database_target(state, &caller, database_id).await?;
    target.check(p)?;
    if target.foreign {
        return Err(deny(
            "this preview was not created by this connection, so it can only be read",
        ));
    }
    need(p, &[Cap::DatabasesMutate])?;
    let mut approval = false;
    under(
        p.approvals.destructive,
        "destructive changes",
        &mut approval,
    )?;
    if target.env == Env::Production {
        under(p.approvals.prod_deploy, "production changes", &mut approval)?;
    }
    Ok(approval)
}

async fn lookup(state: &AppState, sql: &'static str, org_id: &str, id: &str) -> ApiResult<String> {
    sqlx::query_scalar(sql)
        .bind(id)
        .bind(org_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| deny("that resource is outside this connection's scope"))
}

// ---------------------------------------------------------------- routes

/// Which list a response holds, to drop the entries outside the scope.
#[derive(Clone, Copy)]
enum List {
    Projects,
    Apps,
    /// One app, from `/apps/resolve`.
    App,
    Databases,
}

/// Check one REST call. Returns the response filter it needs, if any.
async fn rule(
    state: &AppState,
    caller: &Caller,
    p: &Policy,
    method: &Method,
    route: &str,
    params: &[(String, String)],
    body: &Value,
) -> ApiResult<Option<List>> {
    let param = |name: &str| {
        params
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
            .unwrap_or_default()
    };
    let org = caller.org_id.as_str();
    let id = param("id");
    let body_project = || {
        body.get("project_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
    };
    let m = method.as_str();
    let get = m == "GET" || m == "HEAD";
    let route = route.strip_prefix("/api/v1").unwrap_or_default();

    match route {
        "/meta" | "/auth/me" if get => {}
        // Tasks are already private to the credential that created them.
        "/mcp/tasks" if m == "POST" => {
            // A task reports on its plan, so the plan has to be in scope.
            // A restore approval is private to the connection that asked for it.
            if let Some(plan) = body.get("plan_id").and_then(Value::as_str)
                && !crate::restore_approval::owns(state, plan.trim(), &caller.token_id).await?
            {
                let project = lookup(
                    state,
                    "SELECT sp.project_id FROM spec_plans sp JOIN projects pr ON pr.id = sp.project_id
                      WHERE sp.id = ? AND pr.org_id = ?",
                    org,
                    plan.trim(),
                )
                .await?;
                if crate::restore_approval::is_restore(state, plan.trim()).await? {
                    return Err(deny("that restore was asked for by another connection"));
                }
                need_whole_project(p, &project)?;
            }
        }
        "/mcp/tasks" | "/mcp/tasks/{id}" | "/mcp/tasks/{id}/cancel" => {}
        "/system/mcp-policy" if get => {}
        "/system" | "/system/metrics" | "/system/network" if get => need(p, &[Cap::SystemRead])?,
        "/system/budget" if get => {
            need(p, &[Cap::SystemRead])?;
            need_all_projects(p)?;
        }
        "/catalog" if get => need(p, &[Cap::AppsRead])?,
        "/detect" => need(p, &[Cap::AppsRead])?,
        "/github" if get => need(p, &[Cap::AppsRead])?,
        "/github/repos" | "/github/repos/{owner}/{repo}/branches" if get => {
            need(p, &[Cap::AppsDeploy])?;
            need_all_projects(p)?;
        }

        "/projects" if get => {
            need(p, &[APP_ANY, DB_ANY].concat())?;
            return Ok(Some(List::Projects));
        }
        "/apps" if get => {
            need(p, APP_ANY)?;
            return Ok(Some(List::Apps));
        }
        "/apps/resolve" if get => {
            need(p, APP_ANY)?;
            return Ok(Some(List::App));
        }
        "/databases" if get => {
            need(p, DB_ANY)?;
            return Ok(Some(List::Databases));
        }
        "/databases/engines" if get => need(p, DB_ANY)?,

        "/apps" if m == "POST" => {
            Target {
                project_id: body_project().to_owned(),
                env: Env::Production,
                foreign: false,
            }
            .change(p, Cap::AppsDeploy, false, true, false)?;
            need_env_write(p, body)?;
            new_resource_ram(p, body, DEFAULT_APP_MEMORY_MB)?;
        }
        "/apps/{id}" if get => {
            need(p, APP_ANY)?;
            app_target(state, caller, id).await?.check(p)?;
        }
        "/apps/{id}" if m == "PATCH" => patch_app(state, caller, p, id, body).await?,
        "/apps/{id}" if m == "DELETE" => {
            app_target(state, caller, id)
                .await?
                .change(p, Cap::AppsDeploy, true, true, true)?
        }
        "/apps/{id}/deploy"
        | "/apps/{id}/deploy/local-image"
        | "/apps/{id}/deploy/local-source"
        | "/apps/{id}/deploy/binary" => {
            app_target(state, caller, id)
                .await?
                .change(p, Cap::AppsDeploy, true, true, false)?
        }
        "/deployments/{id}/rollback" | "/deployments/{id}/cancel" => {
            let app = lookup(
                state,
                "SELECT app_id FROM deployments WHERE id = ? AND org_id = ?",
                org,
                id,
            )
            .await?;
            app_target(state, caller, &app)
                .await?
                .change(p, Cap::AppsDeploy, true, true, false)?;
        }
        "/apps/{id}/start"
        | "/apps/{id}/stop"
        | "/apps/{id}/restart"
        | "/apps/{id}/wake"
        | "/apps/{id}/compose/services/{service}/{action}" => app_target(state, caller, id)
            .await?
            .change(p, Cap::AppsRestart, true, false, false)?,
        "/apps/{id}/deployments" | "/apps/{id}/domains" | "/apps/{id}/compose/services" if get => {
            need(p, APP_ANY)?;
            app_target(state, caller, id).await?.check(p)?;
        }
        // Compose files can hold literal environment values.
        "/apps/{id}/compose/file" if get => {
            need(p, &[Cap::AppsDeploy])?;
            app_target(state, caller, id).await?.check(p)?;
        }
        "/apps/{id}/metrics" if get => {
            need(p, &[Cap::AppsRead, Cap::SystemRead])?;
            app_target(state, caller, id).await?.check(p)?;
        }
        "/apps/{id}/logs" | "/apps/{id}/incident-bundle" if get => {
            need(p, &[Cap::LogsRead])?;
            app_target(state, caller, id).await?.check(p)?;
        }
        "/deployments/{id}" | "/deployments/{id}/logs" | "/deployments/{id}/logs/history"
            if get =>
        {
            need(
                p,
                if route.ends_with("{id}") {
                    APP_ANY
                } else {
                    &[Cap::LogsRead]
                },
            )?;
            let app = lookup(
                state,
                "SELECT app_id FROM deployments WHERE id = ? AND org_id = ?",
                org,
                id,
            )
            .await?;
            app_target(state, caller, &app).await?.check(p)?;
        }
        "/incidents/{incident_id}" if get => {
            need(p, &[Cap::LogsRead])?;
            let app = lookup(
                state,
                "SELECT app_id FROM incidents WHERE id = ? AND org_id = ?",
                org,
                param("incident_id"),
            )
            .await?;
            app_target(state, caller, &app).await?.check(p)?;
        }
        "/apps/{id}/env" if get => {
            need(p, &[Cap::EnvReadKeys])?;
            app_target(state, caller, id).await?.check(p)?;
        }
        "/apps/{id}/env" | "/apps/{id}/env/bulk" | "/apps/{id}/env/{key}"
            if m == "PUT" || m == "DELETE" =>
        {
            app_target(state, caller, id)
                .await?
                .change(p, Cap::EnvWrite, false, true, false)?
        }
        // Domains claim public hostnames, so previews get no shortcut.
        "/apps/{id}/domains" | "/apps/{id}/domains/{domain_id}" if !get => {
            app_target(state, caller, id)
                .await?
                .change(p, Cap::AppsDeploy, false, true, false)?
        }
        "/uploads/blobs/check" | "/uploads/blobs/batch" | "/uploads/blobs/{sha256}" => {
            need(p, DEPLOY_ANY)?
        }

        // Previews live in their parent's project, whatever the parent's environment.
        "/apps/{id}/previews" | "/apps/{id}/previews/{name}" => {
            need(
                p,
                if get {
                    &[Cap::AppsRead, Cap::PreviewsManage]
                } else {
                    &[Cap::PreviewsManage]
                },
            )?;
            let parent = app_target(state, caller, id).await?;
            Target {
                project_id: parent.project_id,
                env: Env::Preview,
                foreign: false,
            }
            .check(p)?;
        }
        "/previews/{id}" | "/previews/{id}/extend" => {
            need(
                p,
                if get {
                    &[Cap::AppsRead, Cap::PreviewsManage]
                } else {
                    &[Cap::PreviewsManage]
                },
            )?;
            let target = app_target(state, caller, id).await?;
            if target.env != Env::Preview {
                return Err(deny("that is not a preview"));
            }
            target.check(p)?;
            if !get && target.foreign {
                return Err(deny("this preview was not created by this connection"));
            }
        }

        "/databases" if m == "POST" => {
            Target {
                project_id: body_project().to_owned(),
                env: Env::Production,
                foreign: false,
            }
            .change(p, Cap::DatabasesMutate, false, true, false)?;
            new_resource_ram(p, body, DEFAULT_DATABASE_MEMORY_MB)?;
        }
        "/databases/{id}" | "/databases/{id}/backups" | "/databases/{id}/metrics" if get => {
            need(p, DB_ANY)?;
            database_target(state, caller, id).await?.check(p)?;
        }
        "/databases/{id}" if m == "DELETE" => database_target(state, caller, id).await?.change(
            p,
            Cap::DatabasesMutate,
            false,
            true,
            true,
        )?,
        "/databases/{id}/start" | "/databases/{id}/stop" => database_target(state, caller, id)
            .await?
            .change(p, Cap::DatabasesMutate, false, true, false)?,
        "/databases/{id}/backups" if m == "POST" => database_target(state, caller, id)
            .await?
            .change(p, Cap::DatabasesBackup, false, false, false)?,
        "/databases/{id}/backups/import" => database_target(state, caller, id).await?.change(
            p,
            Cap::StorageManage,
            false,
            false,
            false,
        )?,
        "/backups/{id}/restore" if m == "POST" => {
            let database = lookup(
                state,
                "SELECT database_id FROM backups WHERE id = ? AND org_id = ?",
                org,
                id,
            )
            .await?;
            check_restore(state, p, org, &caller.token_id, &database).await?;
        }
        "/backups/{id}" if !get => {
            let database = lookup(
                state,
                "SELECT database_id FROM backups WHERE id = ? AND org_id = ?",
                org,
                id,
            )
            .await?;
            database_target(state, caller, &database).await?.change(
                p,
                Cap::DatabasesMutate,
                false,
                true,
                true,
            )?;
        }
        "/backup-storage" if get => need(p, DB_ANY)?,
        "/backup-storage/check" => need(p, &[Cap::StorageManage])?,
        "/backup-storage/copies" if get => {
            need(p, &[Cap::StorageManage])?;
            need_all_projects(p)?;
        }

        "/projects/{id}/spec"
        | "/projects/{id}/spec/revisions"
        | "/projects/{id}/spec/revisions/{rev}"
        | "/projects/{id}/spec/plans"
        | "/projects/{id}/drift"
            if get =>
        {
            need(p, APP_ANY)?;
            need_whole_project(p, id)?;
        }
        // What a plan changes is checked in `check_plan`.
        "/projects/{id}/spec/plan" | "/projects/{id}/spec/merge" | "/projects/{id}/spec/apply" => {
            need(p, PLAN_ANY)?;
            need_whole_project(p, id)?;
        }
        "/projects/{id}/secrets" if get => {
            need(p, &[Cap::EnvReadKeys])?;
            need_whole_project(p, id)?;
        }
        // Vault secrets are shared by every environment, production included.
        "/projects/{id}/secrets/{*path}" if m == "PUT" || m == "DELETE" => {
            need_whole_project(p, id)?;
            Target {
                project_id: id.to_owned(),
                env: Env::Production,
                foreign: false,
            }
            .change(p, Cap::EnvWrite, false, true, false)?
        }

        _ => return Err(deny("remote MCP connections with a policy cannot use this")),
    }
    Ok(None)
}

async fn patch_app(
    state: &AppState,
    caller: &Caller,
    p: &Policy,
    id: &str,
    body: &Value,
) -> ApiResult<()> {
    let target = app_target(state, caller, id).await?;
    let fields: Vec<&str> = body
        .as_object()
        .map(|o| {
            o.iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, _)| k.as_str())
                .collect()
        })
        .unwrap_or_default();
    if target.env == Env::Preview {
        // A patch would skip the preview's RAM cap, count and host budget.
        if fields
            .iter()
            .any(|f| matches!(*f, "memory_mb" | "memory_high_mb"))
        {
            return Err(deny(
                "a preview's memory is set with create_ephemeral_preview, which checks the RAM limits; call it again with the same name",
            ));
        }
        if !p.capabilities.contains(&Cap::AppsDeploy)
            && let Some(field) = fields.iter().find(|f| !PREVIEW_PATCH_FIELDS.contains(f))
        {
            return Err(deny(format!("changing `{field}` needs apps:deploy")));
        }
    }
    let drops_volumes = match body.get("volumes").and_then(Value::as_array) {
        Some(new) => {
            let paths: Vec<String> =
                sqlx::query_scalar("SELECT mount_path FROM app_volumes WHERE app_id = ?")
                    .bind(id)
                    .fetch_all(&state.db)
                    .await?;
            paths.iter().any(|path| {
                !new.iter()
                    .filter_map(Value::as_str)
                    .any(|v| v.split(':').any(|part| part == path))
            })
        }
        None => false,
    };
    target.change(p, Cap::AppsDeploy, true, true, drops_volumes)?;
    need_env_write(p, body)?;
    if let Some(new) = body.get("memory_mb").and_then(Value::as_i64) {
        let current: Option<i64> = sqlx::query_scalar("SELECT memory_mb FROM apps WHERE id = ?")
            .bind(id)
            .fetch_one(&state.db)
            .await?;
        if effective_mb(Some(new), DEFAULT_APP_MEMORY_MB)
            > effective_mb(current, DEFAULT_APP_MEMORY_MB)
        {
            direct(p.approvals.ram_increase, "raising RAM limits")?;
        }
    }
    Ok(())
}

/// Setting runtime or build variables needs `env:write`: their values can name
/// vault secrets and database URLs that the server fills in.
fn need_env_write(p: &Policy, body: &Value) -> ApiResult<()> {
    let sets = ["env", "build_env"].iter().any(|key| match body.get(*key) {
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
        _ => false,
    });
    if sets {
        need(p, &[Cap::EnvWrite])?;
    }
    Ok(())
}

/// The limit a container really gets: unset is the default, zero is no limit.
fn effective_mb(stored: Option<i64>, default: u32) -> i64 {
    match stored {
        None => i64::from(default),
        Some(0) => i64::MAX,
        Some(mb) => mb,
    }
}

/// A new app or database asking for more RAM than the default.
fn new_resource_ram(p: &Policy, body: &Value, default: u32) -> ApiResult<()> {
    let asked = body.get("memory_mb").and_then(Value::as_i64);
    if effective_mb(asked, default) > i64::from(default) {
        direct(p.approvals.ram_increase, "raising RAM limits")?;
    }
    Ok(())
}

async fn filter(
    state: &AppState,
    p: &Policy,
    org: &str,
    list: List,
    value: Value,
) -> ApiResult<Value> {
    let visible: BTreeSet<String> = match list {
        List::Projects => {
            let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM projects WHERE org_id = ?")
                .bind(org)
                .fetch_all(&state.db)
                .await?;
            ids.into_iter().filter(|id| in_project(p, id)).collect()
        }
        List::Apps | List::App => {
            let rows: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
                "SELECT id, project_id, environment, parent_app_id FROM apps WHERE org_id = ?",
            )
            .bind(org)
            .fetch_all(&state.db)
            .await?;
            rows.into_iter()
                .filter(|(_, project, env, parent)| {
                    in_project(p, project)
                        && p.environments.contains(&app_env(parent.is_some(), env))
                })
                .map(|r| r.0)
                .collect()
        }
        List::Databases => {
            let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
                "SELECT id, project_id, preview_app_id FROM databases WHERE org_id = ?",
            )
            .bind(org)
            .fetch_all(&state.db)
            .await?;
            rows.into_iter()
                .filter(|(_, project, preview)| {
                    in_project(p, project)
                        && p.environments
                            .contains(&app_env(preview.is_some(), "production"))
                })
                .map(|r| r.0)
                .collect()
        }
    };
    let keep = |v: &Value| {
        v.get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| visible.contains(id))
    };
    match (list, value) {
        (List::App, v) if keep(&v) => Ok(v),
        (List::App, _) => Err(deny("that app is outside this connection's scope")),
        (_, Value::Array(items)) => Ok(Value::Array(items.into_iter().filter(keep).collect())),
        _ => Err(deny("unexpected list response")),
    }
}

/// A connection that has a policy.
struct Caller {
    token_id: String,
    org_id: String,
    policy: Policy,
}

/// The connection behind an OAuth access token, if a policy limits it.
async fn connection(state: &AppState, token: &str) -> ApiResult<Option<Caller>> {
    let found: Option<(String, String)> = sqlx::query_as(
        "SELECT ot.token_id, t.org_id
           FROM oauth_tokens ot
           JOIN api_tokens t ON t.id = ot.token_id
          WHERE ot.token_hash = ? AND ot.kind = 'access'",
    )
    .bind(crypto::hash_token(token))
    .fetch_optional(&state.db)
    .await?;
    let Some((token_id, org_id)) = found else {
        return Ok(None);
    };
    Ok(connection_policy(state, &token_id)
        .await?
        .map(|policy| Caller {
            token_id,
            org_id,
            policy,
        }))
}

async fn gate(state: &AppState, req: Request, next: Next) -> ApiResult<Response> {
    let path = req.uri().path();
    // Not API calls: MCP checks its own tools, and wake traffic belongs to the apps.
    let exempt = path == crate::remote_mcp::MCP_PATH
        || ["/__hoplet/", "/oauth/", "/.well-known/"]
            .iter()
            .any(|p| path.starts_with(p));
    let Some(token) = crate::auth::bearer(req.headers()).filter(|_| !exempt) else {
        return Ok(next.run(req).await);
    };
    let Some(caller) = connection(state, token).await? else {
        return Ok(next.run(req).await);
    };

    let (mut parts, body) = req.into_parts();
    let route = parts
        .extensions
        .get::<MatchedPath>()
        .map(|m| m.as_str().to_owned())
        .ok_or_else(|| deny("remote MCP connections with a policy cannot use this"))?;
    let params: Vec<(String, String)> = RawPathParams::from_request_parts(&mut parts, state)
        .await
        .map(|p| {
            p.iter()
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect()
        })
        .unwrap_or_default();
    // Only these rules read the body; uploads stay streamed.
    let reads_body = matches!(
        (parts.method.as_str(), route.as_str()),
        (
            "POST",
            "/api/v1/apps" | "/api/v1/databases" | "/api/v1/mcp/tasks"
        ) | ("PATCH", "/api/v1/apps/{id}")
    );
    let (body, json) = if reads_body {
        let bytes = to_bytes(body, MAX_REQUEST_BYTES)
            .await
            .map_err(|_| ApiError::validation("request body is too large"))?;
        let json = serde_json::from_slice(&bytes)
            .map_err(|_| ApiError::validation("request body is not valid JSON"))?;
        (Body::from(bytes), json)
    } else {
        (body, Value::Null)
    };

    let policy = &caller.policy;
    let list = match rule(
        state,
        &caller,
        policy,
        &parts.method,
        &route,
        &params,
        &json,
    )
    .await
    {
        Ok(list) => list,
        Err(refused) => {
            // Queue it when waiting for a person is the only thing in the way.
            let mut lenient = policy.clone();
            for rule in [
                &mut lenient.approvals.destructive,
                &mut lenient.approvals.prod_deploy,
                &mut lenient.approvals.ram_increase,
            ] {
                if *rule == ActionRule::RequireApproval {
                    *rule = ActionRule::Allow;
                }
            }
            if lenient == *policy
                || rule(
                    state,
                    &caller,
                    &lenient,
                    &parts.method,
                    &route,
                    &params,
                    &json,
                )
                .await
                .is_err()
            {
                return Err(refused);
            }
            return Err(queue(state, &caller, &mut parts, &route, &params, &json)
                .await?
                .unwrap_or(refused));
        }
    };
    let res = next.run(Request::from_parts(parts, body)).await;
    let Some(list) = list.filter(|_| res.status().is_success()) else {
        return Ok(res);
    };
    let (mut parts, body) = res.into_parts();
    let bytes = to_bytes(body, MAX_LIST_BYTES)
        .await
        .map_err(|e| ApiError::Internal(e.into()))?;
    let value = serde_json::from_slice(&bytes).map_err(|e| ApiError::Internal(e.into()))?;
    let value = filter(state, policy, &caller.org_id, list, value).await?;
    parts.headers.remove(header::CONTENT_LENGTH);
    Ok(Response::from_parts(parts, Body::from(value.to_string())))
}

/// Turn a refused direct call into a spec plan waiting for a person. Only changes
/// a plan can carry out are queued: removing an app or database, and raising an
/// app's RAM limit. Returns the answer for the caller, or `None` if not queued.
async fn queue(
    state: &AppState,
    caller: &Caller,
    parts: &mut Parts,
    route: &str,
    params: &[(String, String)],
    body: &Value,
) -> ApiResult<Option<ApiError>> {
    let database = route == "/api/v1/databases/{id}";
    let redeploy = route == "/api/v1/apps/{id}/deploy" && parts.method == Method::POST;
    if !database && !redeploy && route != "/api/v1/apps/{id}" {
        return Ok(None);
    }
    // A policy check runs before the route's normal extractor. Authenticate
    // before even reading the head, which can initialize the first revision.
    let auth = Auth::<Developer>::from_request_parts(parts, state).await?;
    let id = params
        .iter()
        .find(|(k, _)| k == "id")
        .map(|(_, v)| v.as_str())
        .unwrap_or_default();
    let sql = if database {
        "SELECT project_id, name FROM databases WHERE id = ? AND org_id = ? AND preview_app_id IS NULL"
    } else {
        "SELECT project_id, name FROM apps WHERE id = ? AND org_id = ? AND parent_app_id IS NULL"
    };
    let Some((project_id, name)) = sqlx::query_as::<_, (String, String)>(sql)
        .bind(id)
        .bind(&caller.org_id)
        .fetch_optional(&state.db)
        .await?
    else {
        return Ok(None);
    };
    let mut spec = crate::spec_service::get_head(state, &caller.org_id, &project_id)
        .await?
        .spec;
    let mut changed_sources = Vec::new();
    let changed = match parts.method.as_str() {
        "POST" if redeploy && spec.services.contains_key(&name) => {
            changed_sources.push(name.clone());
            true
        }
        "DELETE" if database => spec.databases.remove(&name).is_some(),
        "DELETE" => spec.services.remove(&name).is_some(),
        // Only a pure RAM change: anything else in the call would be lost.
        "PATCH" => match (
            body.as_object()
                .filter(|o| o.iter().all(|(k, v)| k == "memory_mb" || v.is_null())),
            body.get("memory_mb")
                .and_then(Value::as_u64)
                .filter(|mb| *mb > 0),
            spec.services.get_mut(&name),
        ) {
            (Some(_), Some(mb), Some(service)) => {
                let memory = service.memory.get_or_insert_default();
                let mb =
                    u32::try_from(mb).map_err(|_| ApiError::validation("invalid memory_mb"))?;
                memory.max_bytes = (mb > 0).then(|| hoplet_config::units::mb_to_bytes(mb));
                true
            }
            _ => false,
        },
        _ => false,
    };
    if !changed {
        return Ok(None);
    }
    let request = SpecPlanRequest {
        spec: Some(spec),
        changed_sources,
        origin: Some("mcp".into()),
        ..Default::default()
    };
    let plan = crate::spec_service::create_plan(state, &auth, &project_id, &request).await?;
    if !plan.requires_approval || !plan.errors.is_empty() {
        return Ok(None);
    }
    Ok(Some(ApiError::PolicyDenied(format!(
        "pending_approval: queued as plan {} in project {project_id}. approval_url: {}. After a person approves it in Hoplet, apply it with hoplet_apply_config (expected_head {}).",
        plan.id,
        plan.approval_url
            .as_deref()
            .unwrap_or("unavailable on headless servers"),
        plan.head_revision
    ))))
}

/// Refuse what the calling connection's policy does not allow, before any handler runs.
pub async fn enforce(State(state): State<AppState>, req: Request, next: Next) -> Response {
    gate(&state, req, next)
        .await
        .unwrap_or_else(IntoResponse::into_response)
}

// ---------------------------------------------------------------- plans

fn under(rule: ActionRule, action: &str, approval: &mut bool) -> ApiResult<()> {
    match rule {
        ActionRule::Allow => {}
        ActionRule::RequireApproval => *approval = true,
        ActionRule::Block => return Err(deny(format!("its policy blocks {action}"))),
    }
    Ok(())
}

/// Check every change applying `spec` makes. Returns whether the policy asks a
/// person first. Apply rewrites the whole project from `spec`, so it is compared
/// with the live rows as well as with the plan's own changes.
pub async fn check_plan(
    state: &AppState,
    p: &Policy,
    project_id: &str,
    spec: &ProjectSpec,
    changes: &[SpecChange],
    rebuild: &[String],
) -> ApiResult<bool> {
    need(p, PLAN_ANY)?;
    need_whole_project(p, project_id)?;
    let live = crate::spec_service::synthesize_spec_from_db(state, project_id)
        .await
        .map_err(ApiError::Internal)?;
    let indirect = hoplet_config::diff(&live, spec);
    let apps: Vec<(String, String, String, Option<i64>)> = sqlx::query_as(
        "SELECT id, name, environment, memory_mb FROM apps
          WHERE project_id = ? AND parent_app_id IS NULL",
    )
    .bind(project_id)
    .fetch_all(&state.db)
    .await?;
    let service_env = |name: &str| {
        apps.iter()
            .find(|a| a.1 == name)
            .map_or(Env::Production, |a| app_env(false, &a.2))
    };
    let mut approval = false;
    let touch = |env: Env, cap: Cap, approval: &mut bool| -> ApiResult<()> {
        need_env(p, env)?;
        need(p, &[cap])?;
        if env == Env::Production {
            under(p.approvals.prod_deploy, "production changes", approval)?;
        }
        Ok(())
    };

    for name in rebuild {
        touch(service_env(name), Cap::AppsDeploy, &mut approval)?;
    }
    for change in changes.iter().chain(&indirect) {
        let mut parts = change.path.splitn(3, '.');
        let (section, name, field) = (
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
        );
        let variable = |f: &str| f.starts_with("env.") || f.starts_with("build_env.");
        let (env, cap) = match section {
            "previews" if matches!(name, "env" | "build_env") => (Env::Production, Cap::EnvWrite),
            "services" if variable(field) => (service_env(name), Cap::EnvWrite),
            "services" => (service_env(name), Cap::AppsDeploy),
            "databases" => (Env::Production, Cap::DatabasesMutate),
            _ => (Env::Production, Cap::AppsDeploy),
        };
        touch(env, cap, &mut approval)?;
    }

    let mut destructive = false;
    let mut raises = false;
    let larger = |old: Option<i64>, new: Option<u64>, default: u32| {
        let new = new.map(|b| i64::from(hoplet_config::units::bytes_to_mb(b)));
        effective_mb(new, default) > effective_mb(old, default)
    };
    for (id, name, environment, memory) in &apps {
        let Some(service) = spec.services.get(name) else {
            touch(app_env(false, environment), Cap::AppsDeploy, &mut approval)?;
            destructive = true;
            continue;
        };
        let new = service.memory.as_ref().and_then(|m| m.max_bytes);
        raises |= larger(*memory, new, DEFAULT_APP_MEMORY_MB);
        let mounts: Vec<String> =
            sqlx::query_scalar("SELECT mount_path FROM app_volumes WHERE app_id = ?")
                .bind(id)
                .fetch_all(&state.db)
                .await?;
        destructive |= mounts.iter().any(|m| {
            !service
                .volumes
                .iter()
                .any(|v| v.split(':').any(|part| part == m))
        });
    }
    // New resources count from the default they would otherwise get.
    for (name, service) in &spec.services {
        if !apps.iter().any(|a| &a.1 == name) {
            let new = service.memory.as_ref().and_then(|m| m.max_bytes);
            raises |= larger(None, new, DEFAULT_APP_MEMORY_MB);
        }
    }
    let databases: Vec<(String, Option<i64>)> = sqlx::query_as(
        "SELECT name, memory_mb FROM databases WHERE project_id = ? AND preview_app_id IS NULL",
    )
    .bind(project_id)
    .fetch_all(&state.db)
    .await?;
    for (name, memory) in &databases {
        let Some(database) = spec.databases.get(name) else {
            touch(Env::Production, Cap::DatabasesMutate, &mut approval)?;
            destructive = true;
            continue;
        };
        let new = database.memory.as_ref().and_then(|m| m.max_bytes);
        raises |= larger(*memory, new, DEFAULT_DATABASE_MEMORY_MB);
    }
    for (name, database) in &spec.databases {
        if !databases.iter().any(|d| &d.0 == name) {
            let new = database.memory.as_ref().and_then(|m| m.max_bytes);
            raises |= larger(None, new, DEFAULT_DATABASE_MEMORY_MB);
        }
    }
    if destructive {
        under(
            p.approvals.destructive,
            "destructive changes",
            &mut approval,
        )?;
    }
    if raises {
        under(
            p.approvals.ram_increase,
            "raising RAM limits",
            &mut approval,
        )?;
    }
    Ok(approval)
}

// ---------------------------------------------------------------- discovery

/// Capabilities of which a tool needs one. `None` for tools no policy allows.
fn tool_caps(name: &str) -> Option<&'static [Cap]> {
    use Cap::*;
    Some(match name {
        "system_status" => &[SystemRead],
        "list_projects" | "list_apps" | "get_app" | "list_deployments" | "list_domains"
        | "hoplet_read_config" | "hoplet_check_drift" => APP_ANY,
        "list_catalog" | "github_status" => &[AppsRead],
        "list_github_repos" | "list_github_branches" | "add_domain" | "remove_domain" => {
            &[AppsDeploy]
        }
        "deploy_app" | "rollback_app" | "cancel_deployment" => DEPLOY_ANY,
        "start_app" | "restart_app" | "stop_app" | "wake_app" => &[AppsRestart, PreviewsManage],
        "deployment_logs" | "app_logs" | "diagnose_app" => &[LogsRead],
        "list_env" => &[EnvReadKeys],
        "set_env" => &[EnvWrite],
        "get_metrics" => &[AppsRead, SystemRead],
        "list_databases" | "list_backups" | "get_backup_storage" => DB_ANY,
        "create_database" | "start_database" | "stop_database" | "delete_database"
        | "restore_backup" | "delete_backup" => &[DatabasesMutate],
        "create_backup" => &[DatabasesBackup],
        "check_backup_storage" | "list_offsite_backups" | "import_offsite_backup" => {
            &[StorageManage]
        }
        "hoplet_plan_config" | "hoplet_apply_config" => PLAN_ANY,
        "list_previews" => &[AppsRead, PreviewsManage],
        "create_preview" | "create_ephemeral_preview" | "extend_preview_ttl" | "delete_preview" => {
            &[PreviewsManage]
        }
        _ => return None,
    })
}

/// Whether a connection could ever run `name`, so others are not listed.
pub fn tool_allowed(p: &Policy, name: &str) -> bool {
    let Some(caps) = tool_caps(name) else {
        return false;
    };
    let server_wide = matches!(
        name,
        "list_github_repos" | "list_github_branches" | "list_offsite_backups"
    );
    // Deleting a backup cannot wait for a person, so anything short of `allow`
    // refuses it. A restore can, and so can a database's removal.
    let destructive = p.approvals.destructive;
    let previews = p.environments.contains(&Env::Preview);
    let production = p.environments.contains(&Env::Production);
    let refused = match name {
        "list_previews"
        | "create_preview"
        | "create_ephemeral_preview"
        | "extend_preview_ttl"
        | "delete_preview" => !previews,
        "list_databases" | "list_backups" | "create_backup" | "start_database"
        | "stop_database" => !production && !previews,
        "create_database" => !production || p.approvals.prod_deploy == ActionRule::Block,
        "restore_backup" => {
            destructive == ActionRule::Block
                || !(previews || (production && p.approvals.prod_deploy != ActionRule::Block))
        }
        "delete_backup" => destructive != ActionRule::Allow,
        "delete_database" => destructive == ActionRule::Block || (!production && !previews),
        _ => false,
    };
    let project_wide = matches!(
        name,
        "hoplet_read_config" | "hoplet_check_drift" | "hoplet_plan_config" | "hoplet_apply_config"
    );
    need(p, caps).is_ok()
        && (!project_wide || ALL_ENVS.iter().all(|e| p.environments.contains(e)))
        && (!server_wide || p.project_ids.is_none())
        && !refused
}

/// Why `name` is refused.
pub fn tool_denial(name: &str) -> String {
    match tool_caps(name) {
        Some(caps) => format!(
            "insufficient_scope: this connection's policy does not allow `{name}` (it needs {}, and may also need all projects or allowed destructive changes)",
            names(caps)
        ),
        None => {
            format!("insufficient_scope: `{name}` is not available to connections with a policy")
        }
    }
}

/// Whether a resource URI or URI template is worth listing.
pub fn resource_allowed(p: &Policy, uri: &str) -> bool {
    let caps: &[Cap] = if uri.contains("/server/") {
        &[Cap::SystemRead]
    } else if uri.contains("/logs") || uri.contains("/incidents/") {
        &[Cap::LogsRead]
    } else if uri.contains("://databases/") {
        DB_ANY
    } else if uri.contains("://catalog") {
        &[Cap::AppsRead]
    } else {
        APP_ANY
    };
    need(p, caps).is_ok()
        && (!uri.contains("/spec") || ALL_ENVS.iter().all(|e| p.environments.contains(e)))
}

#[cfg(test)]
#[path = "scope_tests.rs"]
mod tests;
