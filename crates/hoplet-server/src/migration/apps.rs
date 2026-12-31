//! Private preparation of app drafts.
//!
//! `app_draft` creates one Git or image app through [`spec_service`], as a
//! committed spec revision with optional staged hosts and no deployment.
//! `app_draft_discard` removes a run's drafts while they are still untouched.
//! Both mark their revisions with an origin naming the run and step, so an
//! interrupted step is recognised instead of repeated.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use async_trait::async_trait;
use hoplet_api::{
    BudgetSeverity, HealthSpec, MemorySpec, MigrationAppDraft, MigrationAppSource,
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
    let mut effects = HashMap::from([
        (CREATE.to_string(), Arc::new(Create) as Arc<dyn Effect>),
        (DISCARD.to_string(), Arc::new(Discard) as Arc<dyn Effect>),
    ]);
    for name in [
        "app_verify",
        "app_cutover",
        "app_post_verify",
        "app_finalize",
    ] {
        effects.insert(name.to_string(), Arc::new(lifecycle::Lifecycle));
    }
    effects
}

mod lifecycle;

fn invalid(message: &str) -> ApiError {
    ApiError::validation(message.to_string())
}

/// Ties every draft to one step, one project and one migrating resource, and
/// keeps plans that create drafts able to discard them.
pub fn validate(plan: &MigrationPlan) -> ApiResult<()> {
    let managed = !plan.apps.is_empty();
    if managed
        && (!hoplet_migrate::apps::fingerprint(&plan.source_fingerprint)
            || plan.required_bytes != 0
            || plan.resources.len() != plan.apps.len()
            || plan.targets.len() != 1
            || plan.steps.len() != plan.apps.len() + 5)
    {
        return Err(invalid(
            "expected one stateless app project and a SHA-256 fingerprint",
        ));
    }
    let mut hosts = HashSet::new();
    let mut steps = HashSet::new();
    let mut names = HashSet::new();
    let mut resources = HashSet::new();
    for draft in &plan.apps {
        hoplet_migrate::apps::check(draft).map_err(invalid)?;
        if draft
            .route_host
            .as_ref()
            .is_some_and(|host| !hosts.insert(host))
        {
            return Err(invalid("duplicate route host"));
        }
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
        use MigrationPhase::*;
        let expected = match step.phase {
            Prepare => CREATE,
            Verify => "app_verify",
            Cutover => "app_cutover",
            PostVerify => "app_post_verify",
            Finalize => "app_finalize",
            Rollback => DISCARD,
        };
        if (managed && step.action != expected) || (!managed && step.action.starts_with("app_")) {
            return Err(invalid("unexpected app action for this phase"));
        }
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
        domains: draft.route_host.iter().cloned().collect(),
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
        let id: Option<String> = sqlx::query_scalar::<_, Option<String>>(
            "SELECT observed_ref FROM migration_checkpoints WHERE run_id = ? AND step_key = ?",
        )
        .bind(&step.run_id)
        .bind(&step.step_key)
        .fetch_optional(&step.state.db)
        .await?
        .flatten();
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

fn retained() -> Outcome {
    let mut applied = Applied::default();
    applied.checkpoint.observed_ref = Some("drafts_retained".into());
    Outcome::Applied(applied)
}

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
                        (auto_deploy <> 0 OR status <> 'idle' OR current_deployment_id IS NOT NULL
                         OR updated_at <> created_at OR name <> ?2 OR project_id <> ?3))
                  + (SELECT count(*) FROM deployments WHERE app_id = ?1)
                  + (SELECT count(*) FROM domains WHERE app_id = ?1 AND
                     (host IS NOT ?4 OR tls_mode <> 'off' OR access <> 'public' OR path <> '/'
                      OR port IS NOT NULL OR container_port IS NOT NULL))
                  + (SELECT count(*) FROM env_vars WHERE app_id = ?1)
                  + (SELECT count(*) FROM app_volumes WHERE app_id = ?1)",
        )
        .bind(id)
        .bind(name)
        .bind(project)
        .bind(head.services.get(name).and_then(|s| s.domains.first()))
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
        if crate::proxy::restore_migration(&step.state, &step.run_id)
            .await
            .is_err()
        {
            return Outcome::Failed("restore_required");
        }
        // Never rewrite a project that drifted, even to discard one service.
        if journal::drifted(&step.state.db, &step.org_id, &step.run_id)
            .await
            .unwrap_or(true)
        {
            return retained();
        }
        let before = Self::remaining(step).await.map(|r| r.len());
        let result = Self::discard(step).await;
        match (result, before, Self::remaining(step).await) {
            (_, _, Ok(left)) if left.is_empty() => Outcome::Applied(Applied::default()),
            // Private cleanup is optional. After a successful routing restore,
            // keep drafts whenever deletion cannot be proven safe.
            (Ok(Err(_)), Ok(before), Ok(left)) if left.len() == before => retained(),
            _ => Outcome::Unknown,
        }
    }

    async fn observe(&self, _step: &StepContext) -> Observation {
        // Even when every app vanished, a saved ingress may still need restoring.
        Observation::NotApplied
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
        with_ingress(None).await
    }

    async fn with_ingress(ingress: Option<Arc<Ingress>>) -> Server {
        let (dir, mut state, proxy) = test_state().await;
        if let Some(ingress) = ingress {
            state.proxy = ingress;
            crate::proxy::stage_routing(&state.db).await.unwrap();
        }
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
            steps.push(json!({ "key": phase, "phase": phase, "action": format!("app_{phase}") }));
        }
        steps.push(json!({ "key": "discard", "phase": "rollback", "action": "app_draft_discard" }));
        let resource = |id: &str| {
            json!({ "server_id": "s1", "environment": "production", "kind": "application",
                    "native_id": id, "disposition": "migrate" })
        };
        json!({
            "source_fingerprint": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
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

    struct Ingress {
        port: u16,
        active: std::sync::atomic::AtomicBool,
        reject: std::sync::atomic::AtomicBool,
    }

    #[async_trait::async_trait]
    impl crate::proxy::Proxy for Ingress {
        async fn ready(&self) -> bool {
            true
        }
        fn ports(&self) -> (u16, u16) {
            (self.port, 443)
        }
        async fn snapshot(&self) -> anyhow::Result<Value> {
            assert!(!self.active.load(Ordering::SeqCst));
            Ok(json!({"source": "private-baseline"}))
        }
        async fn restore(&self, config: &Value) -> anyhow::Result<()> {
            assert_eq!(config["source"], "private-baseline");
            self.active.store(false, Ordering::SeqCst);
            Ok(())
        }
        async fn apply(
            &self,
            routes: &[crate::proxy::Route],
            _: Option<&hoplet_api::DashboardDomain>,
            _: &[String],
        ) -> anyhow::Result<()> {
            anyhow::ensure!(!self.reject.load(Ordering::SeqCst), "rejected");
            assert_eq!(routes.len(), 2);
            self.active.store(true, Ordering::SeqCst);
            Ok(())
        }
    }

    async fn verified() -> (Server, Arc<Ingress>, Value, tokio::task::JoinHandle<()>) {
        let (base, handle) =
            serve(axum::Router::new().route("/", axum::routing::get(|| async { "ok" }))).await;
        let port = url::Url::parse(&base).unwrap().port().unwrap();
        let ingress = Arc::new(Ingress {
            port,
            active: false.into(),
            reject: false.into(),
        });
        let s = with_ingress(Some(ingress.clone())).await;
        let mut input = plan();
        input["apps"][0]["route_host"] = json!("web.example.com");
        input["apps"][1]["route_host"] = json!("api.example.com");
        let (_, planned) = submit(&s, input).await;
        let prepared = run(&s, &planned, "prepare", "p").await;
        assert_eq!(prepared["run"]["state"], "prepared", "{prepared}");
        sqlx::query(
            "INSERT INTO deployments(id,org_id,app_id,status,host_port)
                     SELECT 'dep-' || id, org_id, id, 'running', ? FROM apps",
        )
        .bind(i64::from(port))
        .execute(&s.state.db)
        .await
        .unwrap();
        sqlx::query("UPDATE apps SET status='running', current_deployment_id='dep-' || id")
            .execute(&s.state.db)
            .await
            .unwrap();
        let checked = run(&s, &prepared["run"], "verify", "v").await;
        assert_eq!(checked["run"]["verified"], true, "{checked}");
        assert_eq!(
            act(&s, &checked["run"], "cutover", "unconfirmed").await.0,
            StatusCode::CONFLICT
        );
        (s, ingress, checked["run"].clone(), handle)
    }

    async fn switch(s: &Server, run: &Value, key: &str) -> Value {
        let id = run["id"].as_str().unwrap();
        let (status, body) = call(
            &s.base,
            "POST",
            &format!("/{id}/cutover"),
            TOKEN,
            json!({"version":run["version"], "plan_digest":run["plan_digest"],
                   "idempotency_key":key, "confirm_cutover":id}),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        idle(s, id).await
    }

    #[tokio::test]
    async fn changed_deployment_cannot_take_traffic_with_old_approval() {
        let (s, proxy, checked, handle) = verified().await;
        sqlx::query(
            "INSERT INTO deployments(id,org_id,app_id,status,host_port)
                     SELECT 'replacement', org_id, id, 'running', ? FROM apps WHERE name='web'",
        )
        .bind(i64::from(proxy.port))
        .execute(&s.state.db)
        .await
        .unwrap();
        sqlx::query("UPDATE apps SET current_deployment_id='replacement' WHERE name='web'")
            .execute(&s.state.db)
            .await
            .unwrap();
        let failed = switch(&s, &checked, "changed").await;
        assert_eq!(failed["run"]["state"], "paused", "{failed}");
        assert!(!proxy.active.load(Ordering::SeqCst));
        let back = run(&s, &failed["run"], "rollback", "r").await;
        assert_eq!(back["run"]["state"], "rolled_back", "{back}");
        assert_eq!(count(&s, "SELECT count(*) FROM deployments").await, 3);
        handle.abort();
    }

    #[tokio::test]
    async fn rejected_switch_retries_then_finalizes_and_forgets_baseline() {
        let (s, proxy, checked, handle) = verified().await;
        proxy.reject.store(true, Ordering::SeqCst);
        let failed = switch(&s, &checked, "c").await;
        assert_eq!(failed["run"]["state"], "paused", "{failed}");
        assert!(!proxy.active.load(Ordering::SeqCst));
        proxy.reject.store(false, Ordering::SeqCst);
        let switched = switch(&s, &failed["run"], "retry").await;
        assert!(proxy.active.load(Ordering::SeqCst));
        let active = run(&s, &switched["run"], "verify", "post").await;
        let done = run(&s, &active["run"], "finalize", "f").await;
        assert_eq!(done["run"]["state"], "finalized", "{done}");
        assert_eq!(count(&s, "SELECT count(*) FROM migration_locks").await, 0);
        assert_eq!(
            count(
                &s,
                "SELECT count(*) FROM settings WHERE key LIKE 'migration_proxy:%'"
            )
            .await,
            0
        );
        handle.abort();
    }

    #[tokio::test]
    async fn crash_after_load_can_return_to_the_original_ingress() {
        let (s, proxy, checked, handle) = verified().await;
        let switched = switch(&s, &checked, "c").await;
        assert_eq!(switched["run"]["state"], "verifying", "{switched}");
        for sql in [
            "UPDATE migration_steps SET status='running' WHERE action='app_cutover'",
            "UPDATE migration_runs SET state='switching', lease_owner='dead', lease_expires_at='2000-01-01'",
        ] {
            sqlx::query(sql).execute(&s.state.db).await.unwrap();
        }
        Coordinator::default().recover(&s.state).await.unwrap();
        assert!(!proxy.active.load(Ordering::SeqCst));
        let paused = idle(&s, checked["id"].as_str().unwrap()).await;
        let back = run(&s, &paused["run"], "rollback", "r").await;
        assert_eq!(back["run"]["state"], "rolled_back", "{back}");
        assert!(!proxy.active.load(Ordering::SeqCst));
        assert_eq!(count(&s, "SELECT count(*) FROM deployments").await, 2);
        assert_eq!(count(&s, "SELECT count(*) FROM migration_locks").await, 0);
        handle.abort();
    }

    #[tokio::test]
    async fn failed_post_check_restores_traffic_and_keeps_data() {
        let (s, proxy, checked, handle) = verified().await;
        let switched = switch(&s, &checked, "c").await;
        handle.abort();
        let _ = handle.await;
        let back = run(&s, &switched["run"], "verify", "post").await;
        assert_eq!(back["run"]["state"], "rolled_back", "{back}");
        assert!(!proxy.active.load(Ordering::SeqCst));
        assert_eq!(count(&s, "SELECT count(*) FROM apps").await, 2);
        assert_eq!(count(&s, "SELECT count(*) FROM migration_locks").await, 0);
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

        let detail = run(&s, &detail["run"], "rollback", "r").await;
        assert_eq!(detail["run"]["state"], "rolled_back", "{detail}");
        assert_eq!(count(&s, "SELECT count(*) FROM apps").await, 0);
        assert_eq!(count(&s, "SELECT count(*) FROM migration_locks").await, 0);
        assert_eq!(s.proxy.1.load(Ordering::SeqCst), synced);
    }

    #[tokio::test]
    async fn drafts_refuse_what_they_cannot_carry() {
        let s = server().await;
        let cases: [(&str, Value); 13] = [
            ("/source_fingerprint", json!("bad")),
            (
                "/apps/0/route_host",
                json!("https://u:canary-secret@example.com"),
            ),
            ("/steps/2/action", json!("app_cutover")),
            ("/required_bytes", json!(1)),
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
        bad["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"] = json!("unknown");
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
        assert_eq!(detail["run"]["state"], "rolled_back", "{detail}");
        assert_eq!(
            detail["steps"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["key"] == "discard")
                .unwrap()["checkpoint"]["observed_ref"],
            "drafts_retained"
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
