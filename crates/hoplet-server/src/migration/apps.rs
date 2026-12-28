//! Private preparation of app drafts.
//!
//! `app_draft` creates one Git or image app through [`spec_service`], as a
//! committed spec revision with no domain, deployment or auto-deploy.
//! `app_draft_discard` removes a run's drafts while they are still untouched.
//! Both mark their revisions with an origin naming the run and step, so an
//! interrupted step is recognised instead of repeated.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use async_trait::async_trait;
use hoplet_api::{
    BudgetSeverity, BuildType, HealthSpec, MemorySpec, MigrationAppDraft, MigrationAppSource,
    MigrationCheckpoint, MigrationDisposition, MigrationPhase, MigrationPlan, ProjectSpec,
    ServiceSourceSpec, ServiceSpec, SpecPlanRequest,
};
use sqlx::Row;

use super::{Applied, Effect, Observation, Outcome, StepContext, journal};
use crate::{
    auth::Auth,
    error::{ApiError, ApiResult},
    spec_service,
};

const CREATE: &str = "app_draft";
const DISCARD: &str = "app_draft_discard";

pub fn effects() -> HashMap<String, Arc<dyn Effect>> {
    HashMap::from([
        (CREATE.to_string(), Arc::new(Create) as Arc<dyn Effect>),
        (DISCARD.to_string(), Arc::new(Discard) as Arc<dyn Effect>),
    ])
}

fn invalid(message: &str) -> ApiError {
    ApiError::validation(message.to_string())
}

fn name_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 40
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn plain(value: &str, extra: &str) -> bool {
    !value.is_empty()
        && value.len() <= 512
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

fn looks_like_token(value: &str) -> bool {
    [
        "ghp_",
        "gho_",
        "ghs_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "sk_live_",
        "AKIA",
        "eyJ",
    ]
    .iter()
    .any(|p| value.contains(p))
}

/// Messages name the field and never repeat its value.
fn check(draft: &MigrationAppDraft) -> ApiResult<()> {
    if !name_ok(&draft.name) {
        return Err(invalid(
            "an app name must be 1 to 40 lowercase letters, digits and hyphens",
        ));
    }
    if draft.port == 0 {
        return Err(invalid("an app port must be between 1 and 65535"));
    }
    let git = match &draft.source {
        MigrationAppSource::Git { url, branch } => {
            let ok = url::Url::parse(url).is_ok_and(|u| {
                u.scheme() == "https"
                    && u.has_host()
                    && u.username().is_empty()
                    && u.password().is_none()
                    && u.query().is_none()
                    && u.fragment().is_none()
            });
            if !ok || !plain(url, "._~:/-") || looks_like_token(url) {
                return Err(invalid(
                    "a Git address must be HTTPS without credentials, query or fragment",
                ));
            }
            if branch.as_ref().is_some_and(|b| !plain(b, "._/-")) {
                return Err(invalid("a branch name has unsupported characters"));
            }
            true
        }
        MigrationAppSource::Image { image } => {
            let at_ok = !image.contains('@') || image.contains("@sha256:");
            if !plain(image, "._:/-@") || !at_ok || image.contains("://") || looks_like_token(image)
            {
                return Err(invalid("an image must be a registry reference"));
            }
            false
        }
    };
    let build_ok = match draft.build_type {
        None => true,
        Some(BuildType::Auto | BuildType::Dockerfile | BuildType::Railpack) => git,
        Some(_) => false,
    };
    if !build_ok {
        return Err(invalid(
            "build_type must be auto, dockerfile or railpack, on a Git source",
        ));
    }
    if draft.dockerfile.as_ref().is_some_and(|path| {
        draft.build_type != Some(BuildType::Dockerfile)
            || !plain(path, "._/-")
            || path.starts_with('/')
            || path.split('/').any(|part| part == "..")
    }) {
        return Err(invalid(
            "dockerfile must be a repository path on a dockerfile build",
        ));
    }
    if draft
        .health_path
        .as_ref()
        .is_some_and(|p| !p.starts_with('/') || !plain(p, "._/-"))
    {
        return Err(invalid("health_path must be a plain absolute path"));
    }
    Ok(())
}

/// Ties every draft to one step, one project and one migrating resource, and
/// keeps plans that create drafts able to discard them.
pub fn validate(plan: &MigrationPlan) -> ApiResult<()> {
    let mut steps = HashSet::new();
    let mut names = HashSet::new();
    let mut resources = HashSet::new();
    for draft in &plan.apps {
        check(draft)?;
        let target = plan
            .targets
            .iter()
            .find(|t| t.project_id == draft.project_id)
            .ok_or_else(|| invalid("an app draft names a project that is not a target"))?;
        if target.revision < 1 {
            return Err(invalid(
                "a target project has no spec revision yet; read its spec and plan again",
            ));
        }
        let listed = plan.resources.iter().any(|r| {
            r.kind == "application"
                && r.server_id == draft.server_id
                && r.environment == draft.environment
                && r.native_id == draft.native_id
                && r.disposition == MigrationDisposition::Migrate
        });
        if !listed || !resources.insert((&draft.server_id, &draft.environment, &draft.native_id)) {
            return Err(invalid(
                "each app draft needs its own application resource marked migrate",
            ));
        }
        if !names.insert((&draft.project_id, &draft.name)) {
            return Err(invalid("app names must be unique in a project"));
        }
        if !steps.insert(draft.step_key.as_str()) {
            return Err(invalid("each app draft needs its own step"));
        }
    }
    for step in &plan.steps {
        let paired = steps.contains(step.key.as_str());
        let creates = step.action == CREATE;
        if creates != paired || (creates && step.phase != MigrationPhase::Prepare) {
            return Err(invalid(
                "app_draft prepare steps and app drafts must match one to one",
            ));
        }
        if step.action == DISCARD && step.phase != MigrationPhase::Rollback {
            return Err(invalid("app_draft_discard is a rollback step"));
        }
        if !plan.apps.is_empty() && step.phase == MigrationPhase::Rollback && step.action != DISCARD
        {
            return Err(invalid(
                "a plan with app drafts rolls back with app_draft_discard",
            ));
        }
    }
    if steps.len() != plan.steps.iter().filter(|s| s.action == CREATE).count() {
        return Err(invalid("an app draft names a step that does not exist"));
    }
    Ok(())
}

fn service(draft: &MigrationAppDraft) -> ServiceSpec {
    ServiceSpec {
        source: Some(match &draft.source {
            MigrationAppSource::Git { url, branch } => ServiceSourceSpec::Git {
                url: url.clone(),
                branch: branch.clone(),
            },
            MigrationAppSource::Image { image } => ServiceSourceSpec::Image {
                image: image.clone(),
            },
        }),
        port: Some(draft.port),
        build_type: draft.build_type,
        dockerfile: draft.dockerfile.clone(),
        memory: draft.memory_bytes.map(|max| MemorySpec {
            high_bytes: None,
            max_bytes: Some(max),
        }),
        health: draft.health_path.clone().map(|path| HealthSpec {
            path: Some(path),
            grace_secs: None,
        }),
        ..Default::default()
    }
}

fn origin(step: &StepContext) -> String {
    format!("migration:{}:{}", step.run_id, step.step_key)
}

async fn drafts(step: &StepContext) -> ApiResult<Vec<MigrationAppDraft>> {
    Ok(journal::plan(&step.state.db, &step.run_id)
        .await?
        .map(|p| p.apps)
        .unwrap_or_default())
}

/// The revision this step committed in `project`, if it did.
async fn committed(
    step: &StepContext,
    project: &str,
) -> ApiResult<Option<(i64, String, ProjectSpec)>> {
    let row = sqlx::query(
        "SELECT revision, hash, spec_json FROM spec_revisions
          WHERE project_id = ? AND origin = ? ORDER BY revision DESC LIMIT 1",
    )
    .bind(project)
    .bind(origin(step))
    .fetch_optional(&step.state.db)
    .await?;
    row.map(|r| {
        Ok((
            r.try_get("revision")?,
            r.try_get("hash")?,
            serde_json::from_str(&r.try_get::<String, _>("spec_json")?)
                .map_err(|e| ApiError::Internal(e.into()))?,
        ))
    })
    .transpose()
}

async fn app_id(step: &StepContext, project: &str, name: &str) -> ApiResult<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT id FROM apps WHERE project_id = ? AND org_id = ? AND name = ?")
            .bind(project)
            .bind(&step.org_id)
            .bind(name)
            .fetch_optional(&step.state.db)
            .await?,
    )
}

/// Commits `spec` as the next revision of `project`, touching only `names`.
/// The error is a fixed code.
async fn commit(
    step: &StepContext,
    auth: &Auth,
    project: &str,
    head: i64,
    spec: ProjectSpec,
    names: &[&str],
) -> Result<(), &'static str> {
    let request = SpecPlanRequest {
        spec: Some(spec),
        toml: None,
        patch: None,
        base_revision: Some(head),
        origin: Some(origin(step)),
        changed_sources: Vec::new(),
    };
    let plan = spec_service::create_plan(&step.state, auth, project, &request)
        .await
        .map_err(|_| "spec_refused")?;
    if !plan.errors.is_empty() {
        return Err("spec_invalid");
    }
    if plan.budget.status == BudgetSeverity::Warning {
        return Err("memory_budget");
    }
    if plan.requires_approval {
        return Err("approval_required");
    }
    let only_ours = plan.changes.iter().all(|change| {
        names.iter().any(|name| {
            change
                .path
                .strip_prefix("services.")
                .and_then(|rest| rest.strip_prefix(name))
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
    });
    if plan.head_revision != head || !only_ours {
        return Err("target_changed");
    }
    let applied = spec_service::apply_private_plan(&step.state, auth, project, &plan.id, head)
        .await
        .map_err(|_| "spec_refused")?;
    if applied.status != "applied" {
        return Err("approval_required");
    }
    Ok(())
}

struct Create;

impl Create {
    async fn observed(step: &StepContext) -> ApiResult<Observation> {
        let Some(draft) = drafts(step)
            .await?
            .into_iter()
            .find(|d| d.step_key == step.step_key)
        else {
            return Ok(Observation::Unknown);
        };
        let Some((revision, hash, _)) = committed(step, &draft.project_id).await? else {
            return Ok(Observation::NotApplied);
        };
        // The commit is what happened, even if the app was deleted since.
        let id = app_id(step, &draft.project_id, &draft.name).await?;
        Ok(Observation::Applied(Applied {
            checkpoint: MigrationCheckpoint {
                observed_ref: id,
                observed_digest: Some(hash),
            },
            revisions: vec![(draft.project_id, revision)],
        }))
    }

    async fn create(step: &StepContext) -> ApiResult<Result<(), &'static str>> {
        let Some(auth) = step.actor.as_deref() else {
            return Ok(Err("access_revoked"));
        };
        let all = drafts(step).await?;
        let Some(draft) = all.iter().find(|d| d.step_key == step.step_key) else {
            return Ok(Err("draft_missing"));
        };
        let project = draft.project_id.as_str();
        // Applying a spec rewrites every service in it, so the project may only
        // hold what this run created.
        let others: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM apps WHERE project_id = ?1 AND id NOT IN
                        (SELECT observed_ref FROM migration_checkpoints
                          WHERE run_id = ?2 AND observed_ref IS NOT NULL))
                  + (SELECT count(*) FROM databases WHERE project_id = ?1)",
        )
        .bind(project)
        .bind(&step.run_id)
        .fetch_one(&step.state.db)
        .await?;
        if others != 0 {
            return Ok(Err("target_not_empty"));
        }
        let head = spec_service::get_head(&step.state, &step.org_id, project).await?;
        let expected: i64 = sqlx::query_scalar(
            "SELECT revision FROM migration_targets WHERE run_id = ? AND project_id = ?",
        )
        .bind(&step.run_id)
        .bind(project)
        .fetch_one(&step.state.db)
        .await?;
        if head.revision != expected {
            return Ok(Err("target_changed"));
        }
        let mut spec = head.spec;
        if spec
            .services
            .insert(draft.name.clone(), service(draft))
            .is_some()
        {
            return Ok(Err("target_not_empty"));
        }
        Ok(commit(step, auth, project, head.revision, spec, &[&draft.name]).await)
    }
}

#[async_trait]
impl Effect for Create {
    async fn apply(&self, step: &StepContext) -> Outcome {
        let result = Self::create(step).await;
        // The revision is the evidence: an error after its commit still applied.
        match (Self::observed(step).await, result) {
            (Ok(Observation::Applied(applied)), _) => Outcome::Applied(applied),
            (Ok(Observation::NotApplied), Ok(Err(code))) => Outcome::Failed(code),
            (Ok(Observation::NotApplied), Err(_)) => Outcome::Failed("spec_refused"),
            _ => Outcome::Unknown,
        }
    }

    async fn observe(&self, step: &StepContext) -> Observation {
        Self::observed(step).await.unwrap_or(Observation::Unknown)
    }
}

/// One project's drafts that still exist.
type Remaining = BTreeMap<String, Vec<(String, String)>>;

struct Discard;

impl Discard {
    /// `(app id, name)` of every draft this run created and has not removed.
    async fn remaining(step: &StepContext) -> ApiResult<Remaining> {
        let mut found = Remaining::new();
        for draft in drafts(step).await? {
            let created = StepContext {
                state: step.state.clone(),
                actor: None,
                org_id: step.org_id.clone(),
                run_id: step.run_id.clone(),
                step_key: draft.step_key.clone(),
                action: CREATE.into(),
            };
            if committed(&created, &draft.project_id).await?.is_none() {
                continue;
            }
            // A different app under the same name is not ours.
            let ours: Option<String> = sqlx::query_scalar(
                "SELECT a.id FROM migration_checkpoints c JOIN apps a ON a.id = c.observed_ref
                  WHERE c.run_id = ? AND c.step_key = ? AND a.org_id = ?",
            )
            .bind(&step.run_id)
            .bind(&draft.step_key)
            .bind(&step.org_id)
            .fetch_optional(&step.state.db)
            .await?;
            if let Some(id) = ours {
                found
                    .entry(draft.project_id)
                    .or_default()
                    .push((id, draft.name));
            }
        }
        Ok(found)
    }

    /// Whether nobody has changed or used the draft since this run wrote it.
    async fn untouched(
        step: &StepContext,
        project: &str,
        id: &str,
        name: &str,
        head: &ProjectSpec,
    ) -> ApiResult<bool> {
        let used: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM apps WHERE id = ?1 AND
                        (auto_deploy <> 0 OR status <> 'idle' OR current_deployment_id IS NOT NULL))
                  + (SELECT count(*) FROM deployments WHERE app_id = ?1)
                  + (SELECT count(*) FROM domains WHERE app_id = ?1)
                  + (SELECT count(*) FROM env_vars WHERE app_id = ?1)
                  + (SELECT count(*) FROM app_volumes WHERE app_id = ?1)",
        )
        .bind(id)
        .fetch_one(&step.state.db)
        .await?;
        let written: Option<String> = sqlx::query_scalar(
            "SELECT spec_json FROM spec_revisions
              WHERE project_id = ? AND origin LIKE ? ORDER BY revision DESC LIMIT 1",
        )
        .bind(project)
        .bind(format!("migration:{}:%", step.run_id))
        .fetch_optional(&step.state.db)
        .await?;
        let written: Option<ProjectSpec> = written
            .map(|j| serde_json::from_str(&j).map_err(|e| ApiError::Internal(e.into())))
            .transpose()?;
        Ok(used == 0 && written.is_some_and(|w| w.services.get(name) == head.services.get(name)))
    }

    async fn discard(step: &StepContext) -> ApiResult<Result<(), &'static str>> {
        let Some(auth) = step.actor.as_deref() else {
            return Ok(Err("access_revoked"));
        };
        let mut work = Vec::new();
        // Every draft is checked before any project changes.
        for (project, apps) in Self::remaining(step).await? {
            let head = spec_service::get_head(&step.state, &step.org_id, &project).await?;
            for (id, name) in &apps {
                if !Self::untouched(step, &project, id, name, &head.spec).await? {
                    return Ok(Err("draft_in_use"));
                }
            }
            work.push((project, apps, head));
        }
        for (project, apps, head) in work {
            let mut spec = head.spec;
            for (_, name) in &apps {
                spec.services.remove(name);
            }
            let names: Vec<&str> = apps.iter().map(|(_, name)| name.as_str()).collect();
            if let Err(code) = commit(step, auth, &project, head.revision, spec, &names).await {
                return Ok(Err(code));
            }
        }
        Ok(Ok(()))
    }
}

#[async_trait]
impl Effect for Discard {
    async fn apply(&self, step: &StepContext) -> Outcome {
        let before = Self::remaining(step).await.map(|r| r.len());
        let result = Self::discard(step).await;
        match (result, before, Self::remaining(step).await) {
            (_, _, Ok(left)) if left.is_empty() => Outcome::Applied(Applied::default()),
            // Nothing was removed.
            (Ok(Err(code)), Ok(before), Ok(left)) if left.len() == before => Outcome::Failed(code),
            _ => Outcome::Unknown,
        }
    }

    async fn observe(&self, step: &StepContext) -> Observation {
        match Self::remaining(step).await {
            Ok(left) if left.is_empty() => Observation::Applied(Applied::default()),
            // Running it again removes only what is left.
            Ok(_) => Observation::NotApplied,
            Err(_) => Observation::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, atomic::Ordering},
        time::Duration,
    };

    use reqwest::StatusCode;
    use serde_json::{Value, json};

    use crate::{
        migration::Coordinator,
        state::{
            AppState,
            test_support::{RecordingProxy, TOKEN, serve, test_state},
        },
    };

    use super::super::tests::call;

    struct Server {
        _dir: tempfile::TempDir,
        state: AppState,
        proxy: Arc<RecordingProxy>,
        base: String,
    }

    /// A server with the shipped executors and one empty project at revision 1.
    async fn server() -> Server {
        let (dir, state, proxy) = test_state().await;
        crate::spec_service::get_head(&state, "org", "project")
            .await
            .unwrap();
        let (router, _) = crate::routes::migrations::router_with(Arc::new(Coordinator::default()))
            .split_for_parts();
        let base = serve(router.with_state(state.clone())).await.0;
        Server {
            _dir: dir,
            state,
            proxy,
            base,
        }
    }

    fn draft(step: &str, native: &str, name: &str, source: Value) -> Value {
        json!({ "step_key": step, "project_id": "project", "server_id": "s1",
                "environment": "production", "native_id": native, "name": name,
                "source": source, "port": 8080 })
    }

    fn plan() -> Value {
        let mut steps: Vec<Value> = [("web", "prepare"), ("api", "prepare")]
            .iter()
            .map(|(key, phase)| json!({ "key": key, "phase": phase, "action": "app_draft" }))
            .collect();
        for phase in ["verify", "cutover", "post_verify", "finalize"] {
            steps.push(json!({ "key": phase, "phase": phase, "action": "not_built" }));
        }
        steps.push(json!({ "key": "discard", "phase": "rollback", "action": "app_draft_discard" }));
        let resource = |id: &str| {
            json!({ "server_id": "s1", "environment": "production", "kind": "application",
                    "native_id": id, "disposition": "migrate" })
        };
        json!({
            "source_fingerprint": "sha256:abc",
            "targets": [{ "project_id": "project", "revision": 1 }],
            "resources": [resource("1"), resource("2")],
            "locks": [],
            "steps": steps,
            "apps": [
                draft("web", "1", "web", json!({ "type": "image", "image": "nginx:1.27" })),
                draft("api", "2", "api", json!({ "type": "git",
                    "url": "https://github.com/acme/api", "branch": "main" })),
            ],
            "required_bytes": 0
        })
    }

    async fn submit(s: &Server, plan: Value) -> (StatusCode, Value) {
        let (st, run) = call(
            &s.base,
            "POST",
            "",
            TOKEN,
            json!({ "name": "Move", "source_instance": "coolify.internal", "idempotency_key": "k" }),
        )
        .await;
        assert!(st.is_success(), "{run}");
        call(
            &s.base,
            "POST",
            &format!("/{}/plan", run["id"].as_str().unwrap()),
            TOKEN,
            json!({ "version": run["version"], "plan": plan }),
        )
        .await
    }

    async fn idle(s: &Server, id: &str) -> Value {
        for _ in 0..300 {
            let detail = call(&s.base, "GET", &format!("/{id}"), TOKEN, Value::Null)
                .await
                .1;
            if detail["run"]["busy"] == false {
                return detail;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("run stayed busy");
    }

    async fn act(s: &Server, run: &Value, action: &str, key: &str) -> (StatusCode, Value) {
        call(
            &s.base,
            "POST",
            &format!("/{}/{action}", run["id"].as_str().unwrap()),
            TOKEN,
            json!({ "version": run["version"], "plan_digest": run["plan_digest"],
                    "idempotency_key": key }),
        )
        .await
    }

    async fn run(s: &Server, run: &Value, action: &str, key: &str) -> Value {
        let (st, body) = act(s, run, action, key).await;
        assert_eq!(st, StatusCode::ACCEPTED, "{body}");
        idle(s, body["id"].as_str().unwrap()).await
    }

    async fn count(s: &Server, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&s.state.db)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn prepare_writes_private_drafts_and_rollback_discards_them() {
        let s = server().await;
        let (st, planned) = submit(&s, plan()).await;
        assert_eq!(st, StatusCode::OK, "{planned}");
        let synced = s.proxy.1.load(Ordering::SeqCst);
        let detail = run(&s, &planned, "prepare", "p").await;
        assert_eq!(detail["run"]["state"], "prepared", "{detail}");
        assert!(detail["steps"][0]["checkpoint"]["observed_ref"].is_string());
        assert_eq!(
            count(
                &s,
                "SELECT count(*) FROM apps WHERE status = 'idle' AND auto_deploy = 0"
            )
            .await,
            2
        );
        assert_eq!(count(&s, "SELECT count(*) FROM deployments").await, 0);
        assert_eq!(count(&s, "SELECT count(*) FROM domains").await, 0);
        assert_eq!(s.proxy.1.load(Ordering::SeqCst), synced);

        // Unbuilt phases stay refused.
        let (st, body) = act(&s, &detail["run"], "verify", "v").await;
        assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{body}");

        let detail = run(&s, &detail["run"], "rollback", "r").await;
        assert_eq!(detail["run"]["state"], "rolled_back", "{detail}");
        assert_eq!(count(&s, "SELECT count(*) FROM apps").await, 0);
        assert_eq!(count(&s, "SELECT count(*) FROM migration_locks").await, 0);
        assert_eq!(s.proxy.1.load(Ordering::SeqCst), synced);
    }

    #[tokio::test]
    async fn drafts_refuse_what_they_cannot_carry() {
        let s = server().await;
        let cases: [(&str, Value); 9] = [
            ("/apps/0/domains", json!(["a.example.com"])),
            ("/apps/0/env", json!({ "A": "canary-secret" })),
            ("/apps/0/volumes", json!(["data:/data"])),
            ("/apps/1/source/commit", json!("abc")),
            (
                "/apps/1/source/url",
                json!("https://u:canary-secret@github.com/acme/api"),
            ),
            (
                "/apps/1/source/url",
                json!("https://github.com/acme/api?token=canary-secret"),
            ),
            ("/apps/0/build_type", json!("dockerfile")),
            ("/apps/1/name", json!("web")),
            ("/apps/1/step_key", json!("web")),
        ];
        for (path, value) in cases {
            let mut bad = plan();
            let (parent, field) = path.rsplit_once('/').unwrap();
            bad.pointer_mut(parent).unwrap()[field] = value;
            let (st, body) = submit(&s, bad).await;
            assert!(st.is_client_error(), "{path}: {st} {body}");
            assert!(!body.to_string().contains("canary-secret"), "{body}");
        }
        let mut bad = plan();
        bad["targets"][0]["revision"] = json!(0);
        assert!(submit(&s, bad).await.0.is_client_error());
        let mut bad = plan();
        bad["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"] = json!("not_built");
        assert_eq!(submit(&s, bad).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[tokio::test]
    async fn a_project_with_other_services_is_left_alone() {
        let s = server().await;
        sqlx::query(
            "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, image, webhook_secret)
             VALUES ('other', 'org', 'project', 'other', 'other', 'image', 'nginx', 'x')",
        )
        .execute(&s.state.db)
        .await
        .unwrap();
        let (_, planned) = submit(&s, plan()).await;
        let detail = run(&s, &planned, "prepare", "p").await;
        assert_eq!(detail["run"]["state"], "failed", "{detail}");
        assert_eq!(detail["steps"][0]["code"], "target_not_empty");
        assert_eq!(count(&s, "SELECT count(*) FROM apps").await, 1);
        assert_eq!(count(&s, "SELECT spec_revision FROM projects").await, 1);
    }

    #[tokio::test]
    async fn rollback_keeps_a_draft_that_was_taken_into_use() {
        let s = server().await;
        let (_, planned) = submit(&s, plan()).await;
        let detail = run(&s, &planned, "prepare", "p").await;
        sqlx::query("UPDATE apps SET auto_deploy = 1 WHERE name = 'api'")
            .execute(&s.state.db)
            .await
            .unwrap();
        let detail = run(&s, &detail["run"], "rollback", "r").await;
        assert_eq!(detail["run"]["state"], "paused", "{detail}");
        assert_eq!(
            detail["steps"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["key"] == "discard")
                .unwrap()["code"],
            "draft_in_use"
        );
        assert_eq!(count(&s, "SELECT count(*) FROM apps").await, 2);
    }

    #[tokio::test]
    async fn a_commit_without_a_checkpoint_is_recognised_not_repeated() {
        let s = server().await;
        let (_, planned) = submit(&s, plan()).await;
        run(&s, &planned, "prepare", "p").await;
        let id = planned["id"].as_str().unwrap();
        // As if the process died after the second revision committed.
        for sql in [
            "DELETE FROM migration_checkpoints WHERE step_key = 'api'",
            "UPDATE migration_steps SET status = 'running' WHERE step_key = 'api'",
            "UPDATE migration_targets SET revision = 2",
            "UPDATE migration_runs SET state = 'preparing', lease_owner = 'dead',
                    lease_expires_at = '2000-01-01T00:00:00Z'",
        ] {
            sqlx::query(sql).execute(&s.state.db).await.unwrap();
        }
        Coordinator::default().recover(&s.state).await.unwrap();
        let detail = idle(&s, id).await;
        assert_eq!(detail["run"]["state"], "paused", "{detail}");
        assert_eq!(detail["steps"][1]["status"], "succeeded", "{detail}");
        assert_eq!(count(&s, "SELECT revision FROM migration_targets").await, 3);
        assert_eq!(count(&s, "SELECT count(*) FROM apps").await, 2);
    }
}
