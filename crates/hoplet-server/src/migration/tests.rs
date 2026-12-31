use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use reqwest::StatusCode;
use serde_json::{Value, json};

use super::{Applied, Coordinator, Effect, Observation, Outcome, StepContext};
use crate::state::{
    AppState,
    test_support::{TOKEN, serve, test_state},
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Apply,
    Fail,
    Unknown,
    /// Never returns, like a process that dies mid-effect.
    Hang,
}

#[derive(Default)]
struct Fake {
    modes: Mutex<HashMap<String, Mode>>,
    applied: Mutex<Vec<String>>,
    observed: Mutex<HashMap<String, bool>>,
}

impl Fake {
    fn set(&self, step: &str, mode: Mode) {
        self.modes.lock().unwrap().insert(step.into(), mode);
    }
    fn applied(&self) -> Vec<String> {
        self.applied.lock().unwrap().clone()
    }
}

#[async_trait]
impl Effect for Fake {
    async fn apply(&self, step: &StepContext) -> Outcome {
        let mode = *self
            .modes
            .lock()
            .unwrap()
            .get(&step.step_key)
            .unwrap_or(&Mode::Apply);
        self.applied.lock().unwrap().push(step.step_key.clone());
        match mode {
            Mode::Apply => Outcome::Applied(Applied::default()),
            Mode::Fail => Outcome::Failed("probe_failed"),
            Mode::Unknown => Outcome::Unknown,
            Mode::Hang => std::future::pending().await,
        }
    }
    async fn observe(&self, step: &StepContext) -> Observation {
        match self.observed.lock().unwrap().get(&step.step_key) {
            Some(true) => Observation::Applied(Applied::default()),
            Some(false) => Observation::NotApplied,
            None => Observation::Unknown,
        }
    }
}

struct Harness {
    _dir: tempfile::TempDir,
    state: AppState,
    base: String,
    fake: Arc<Fake>,
}

fn coordinator(fake: &Arc<Fake>) -> Arc<Coordinator> {
    Arc::new(Coordinator::with_effects([(
        "fake".to_string(),
        fake.clone() as Arc<dyn Effect>,
    )]))
}

async fn start(state: &AppState, c: Arc<Coordinator>) -> String {
    let (router, _) = crate::routes::migrations::router_with(c).split_for_parts();
    serve(router.with_state(state.clone())).await.0
}

async fn harness() -> Harness {
    let (dir, state, _) = test_state().await;
    let fake = Arc::new(Fake::default());
    let base = start(&state, coordinator(&fake)).await;
    Harness {
        _dir: dir,
        state,
        base,
        fake,
    }
}

pub(super) async fn call(
    base: &str,
    method: &str,
    path: &str,
    token: &str,
    body: Value,
) -> (StatusCode, Value) {
    let mut req = reqwest::Client::new()
        .request(
            method.parse().unwrap(),
            format!("{base}/api/v1/migrations{path}"),
        )
        .bearer_auth(token);
    if !body.is_null() {
        req = req.json(&body);
    }
    let res = req.send().await.unwrap();
    let status = res.status();
    (status, res.json().await.unwrap_or(Value::Null))
}

fn plan(mount: &str) -> Value {
    let steps: Vec<Value> = [
        ("copy", "prepare"),
        ("index", "prepare"),
        ("check", "verify"),
        ("switch", "cutover"),
        ("probe", "post_verify"),
        ("restore", "rollback"),
        ("cleanup", "finalize"),
    ]
    .iter()
    .map(|(key, phase)| json!({ "key": key, "phase": phase, "action": "fake" }))
    .collect();
    json!({
        "source_fingerprint": "sha256:abc",
        "targets": [{ "project_id": "project", "revision": 0 }],
        "resources": [{ "server_id": "s1", "environment": "production", "kind": "app",
                        "native_id": "42", "disposition": "migrate" }],
        "locks": [{ "kind": "mount", "key": mount }],
        "steps": steps,
        "required_bytes": 0
    })
}

impl Harness {
    async fn get(&self, id: &str) -> Value {
        call(&self.base, "GET", &format!("/{id}"), TOKEN, Value::Null)
            .await
            .1
    }

    async fn planned(&self, key: &str, plan: Value) -> Value {
        let (st, run) = call(
            &self.base,
            "POST",
            "",
            TOKEN,
            json!({ "name": "Move shop", "source_instance": "coolify.internal", "idempotency_key": key }),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED, "{run}");
        let id = run["id"].as_str().unwrap().to_owned();
        let (st, run) = call(
            &self.base,
            "POST",
            &format!("/{id}/plan"),
            TOKEN,
            json!({ "version": run["version"], "plan": plan }),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{run}");
        assert_eq!(run["state"], "planned");
        run
    }

    async fn act(&self, run: &Value, action: &str, key: &str) -> (StatusCode, Value) {
        call(
            &self.base,
            "POST",
            &format!("/{}/{action}", run["id"].as_str().unwrap()),
            TOKEN,
            json!({ "version": run["version"], "plan_digest": run["plan_digest"], "idempotency_key": key }),
        )
        .await
    }

    /// Waits until no task holds the run.
    async fn idle(&self, run: &Value) -> Value {
        let id = run["id"].as_str().unwrap();
        for _ in 0..300 {
            let detail = self.get(id).await;
            if detail["run"]["busy"] == false {
                return detail["run"].clone();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("run stayed busy");
    }

    async fn run(&self, run: &Value, action: &str, key: &str) -> Value {
        let (st, body) = self.act(run, action, key).await;
        assert_eq!(st, StatusCode::ACCEPTED, "{body}");
        self.idle(&body).await
    }

    async fn wait_applied(&self, step: &str) {
        for _ in 0..300 {
            if self.fake.applied().iter().any(|s| s == step) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("{step} never started");
    }

    async fn locks(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM migration_locks")
            .fetch_one(&self.state.db)
            .await
            .unwrap()
    }

    fn step<'a>(detail: &'a Value, key: &str) -> &'a Value {
        detail["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["key"] == key)
            .unwrap()
    }
}

#[tokio::test]
async fn actions_without_executors_are_refused_and_change_nothing() {
    let h = harness().await;
    let base = start(&h.state, Arc::new(Coordinator::default())).await;
    let run = h.planned("a", plan("vol")).await;
    let id = run["id"].as_str().unwrap();
    let (st, body) = call(
        &base,
        "POST",
        &format!("/{id}/prepare"),
        TOKEN,
        json!({ "version": run["version"], "plan_digest": run["plan_digest"], "idempotency_key": "k" }),
    )
    .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(h.get(id).await["run"], run);
    assert_eq!(h.locks().await, 0);
    let detail: String =
        sqlx::query_scalar("SELECT detail FROM audit_log WHERE action = 'migration.prepare'")
            .fetch_one(&h.state.db)
            .await
            .unwrap();
    assert!(detail.starts_with("refused"), "{detail}");
}

#[tokio::test]
async fn lifecycle_runs_each_step_once_and_releases_locks() {
    let h = harness().await;
    let planned = h.planned("a", plan("vol")).await;
    let (st, early) = h.act(&planned, "cutover", "x").await;
    assert_eq!(st, StatusCode::CONFLICT, "{early}");

    let prepared = h.run(&planned, "prepare", "p").await;
    assert_eq!(prepared["state"], "prepared");
    assert_eq!(h.locks().await, 2, "project and mount");
    // A repeated request returns the run without running anything again.
    let (st, again) = h.act(&planned, "prepare", "p").await;
    assert_eq!(st, StatusCode::OK, "{again}");
    let (st, reused) = h.act(&prepared, "verify", "p").await;
    assert_eq!(st, StatusCode::CONFLICT, "{reused}");
    let (st, unverified) = h.act(&prepared, "cutover", "c0").await;
    assert_eq!(st, StatusCode::CONFLICT, "{unverified}");

    let verified = h.run(&prepared, "verify", "v").await;
    assert_eq!(
        (&verified["state"], &verified["verified"]),
        (&json!("prepared"), &json!(true))
    );
    let switched = h.run(&verified, "cutover", "c").await;
    assert_eq!(switched["state"], "verifying");
    let active = h.run(&switched, "verify", "v2").await;
    assert_eq!(active["state"], "active");
    let done = h.run(&active, "finalize", "f").await;
    assert_eq!(done["state"], "finalized");
    assert_eq!(
        h.fake.applied(),
        ["copy", "index", "check", "switch", "probe", "cleanup"]
    );
    assert_eq!(h.locks().await, 0);
    let checkpoints: i64 = sqlx::query_scalar("SELECT count(*) FROM migration_checkpoints")
        .fetch_one(&h.state.db)
        .await
        .unwrap();
    assert_eq!(checkpoints, 6);
}

#[tokio::test]
async fn stale_approvals_are_refused() {
    let h = harness().await;
    let run = h.planned("a", plan("vol")).await;
    for (field, value) in [("version", json!(1)), ("plan_digest", json!("nope"))] {
        let mut stale = run.clone();
        stale[field] = value;
        let (st, body) = h.act(&stale, "prepare", field).await;
        assert_eq!(st, StatusCode::CONFLICT, "{body}");
    }
    sqlx::query("UPDATE projects SET spec_revision = 3 WHERE id = 'project'")
        .execute(&h.state.db)
        .await
        .unwrap();
    let (st, body) = h.act(&run, "prepare", "drift").await;
    assert_eq!(st, StatusCode::CONFLICT, "{body}");
    assert!(h.fake.applied().is_empty());
}

#[tokio::test]
async fn competing_runs_cannot_share_a_lock() {
    let h = harness().await;
    let first = h.planned("a", plan("vol")).await;
    let second = h.planned("b", plan("vol")).await;
    h.run(&first, "prepare", "p").await;
    let (st, body) = h.act(&second, "prepare", "p").await;
    assert_eq!(st, StatusCode::CONFLICT, "{body}");
    assert_eq!(h.get(second["id"].as_str().unwrap()).await["run"], second);
}

#[tokio::test]
async fn roles_tokens_and_organizations_are_enforced() {
    let h = harness().await;
    let run = h.planned("a", plan("vol")).await;
    for (id, token, role, kind) in [
        ("api", "hoplet_api_owner", "owner", "api"),
        ("admin", "hoplet_admin", "admin", "device"),
        ("dev", "hoplet_dev", "developer", "device"),
    ] {
        sqlx::query(
            "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
             VALUES (?, 'org', 'owner', ?, ?, 'hoplet_x', ?, ?)",
        )
        .bind(id)
        .bind(id)
        .bind(crate::crypto::hash_token(token))
        .bind(role)
        .bind(kind)
        .execute(&h.state.db)
        .await
        .unwrap();
    }
    let path = format!("/{}", run["id"].as_str().unwrap());
    let body = json!({ "version": run["version"], "plan_digest": run["plan_digest"], "idempotency_key": "k" });
    for token in ["hoplet_api_owner", "hoplet_admin"] {
        let (st, res) = call(
            &h.base,
            "POST",
            &format!("{path}/prepare"),
            token,
            body.clone(),
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{res}");
    }
    let (st, _) = call(&h.base, "GET", &path, "hoplet_dev", Value::Null).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (st, _) = call(&h.base, "GET", &path, "hoplet_admin", Value::Null).await;
    assert_eq!(st, StatusCode::OK);

    sqlx::raw_sql(
        "INSERT INTO organizations (id, name, slug) VALUES ('other', 'Other', 'other');
         INSERT INTO memberships (org_id, user_id, role) VALUES ('other', 'owner', 'owner')",
    )
    .execute(&h.state.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
         VALUES ('o', 'other', 'owner', 'o', ?, 'hoplet_x', 'owner', 'device')",
    )
    .bind(crate::crypto::hash_token("hoplet_other"))
    .execute(&h.state.db)
    .await
    .unwrap();
    let (st, _) = call(&h.base, "GET", &path, "hoplet_other", Value::Null).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn plans_reject_payloads_and_secret_shaped_values() {
    let h = harness().await;
    let (_, run) = call(
        &h.base,
        "POST",
        "",
        TOKEN,
        json!({ "name": "n", "source_instance": "host", "idempotency_key": "a" }),
    )
    .await;
    let path = format!("/{}/plan", run["id"].as_str().unwrap());
    let mut raw = plan("vol");
    raw["env"] = json!({ "TOKEN": "x" });
    let mut url = plan("https://user:secret@example.test/repo");
    url["required_bytes"] = json!(0);
    let mut missing = plan("vol");
    missing["steps"].as_array_mut().unwrap().pop();
    let mut foreign = plan("vol");
    foreign["targets"][0]["project_id"] = json!("elsewhere");
    for bad in [raw, url, missing, foreign] {
        let (st, body) = call(
            &h.base,
            "POST",
            &path,
            TOKEN,
            json!({ "version": 1, "plan": bad }),
        )
        .await;
        assert!(st.is_client_error(), "{st} {body}");
    }
}

#[tokio::test]
async fn revoked_access_stops_before_the_next_step() {
    let h = harness().await;
    let run = h.planned("a", plan("vol")).await;
    sqlx::query(
        "CREATE TRIGGER revoke AFTER UPDATE OF status ON migration_steps
         WHEN NEW.status = 'succeeded' BEGIN UPDATE api_tokens SET role = 'viewer' WHERE id = 'test'; END",
    )
    .execute(&h.state.db)
    .await
    .unwrap();
    let (st, body) = h.act(&run, "prepare", "p").await;
    assert_eq!(st, StatusCode::ACCEPTED, "{body}");
    for _ in 0..300 {
        let state: String = sqlx::query_scalar("SELECT state FROM migration_runs")
            .fetch_one(&h.state.db)
            .await
            .unwrap();
        if state == "paused" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(h.fake.applied(), ["copy"]);
    let code: String = sqlx::query_scalar(
        "SELECT code FROM migration_events WHERE state = 'paused' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&h.state.db)
    .await
    .unwrap();
    assert_eq!(code, "access_revoked");
}

#[tokio::test]
async fn failures_keep_the_source_in_charge_and_can_roll_back() {
    let h = harness().await;
    let run = h.planned("a", plan("vol")).await;
    h.fake.set("index", Mode::Fail);
    let failed = h.run(&run, "prepare", "p").await;
    assert_eq!(failed["state"], "failed");
    let detail = h.get(failed["id"].as_str().unwrap()).await;
    assert_eq!(Harness::step(&detail, "index")["code"], "probe_failed");
    // Something was applied, so cancel is not enough.
    let id = failed["id"].as_str().unwrap();
    let (st, body) = call(
        &h.base,
        "POST",
        &format!("/{id}/cancel"),
        TOKEN,
        json!({ "version": failed["version"] }),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT, "{body}");
    assert_eq!(h.locks().await, 2);
    let back = h.run(&failed, "rollback", "r").await;
    assert_eq!(back["state"], "rolled_back");
    assert_eq!(h.locks().await, 0);
}

#[tokio::test]
async fn cancel_takes_effect_at_the_next_safe_boundary() {
    let h = harness().await;
    let idle = h.planned("a", plan("a")).await;
    let id = idle["id"].as_str().unwrap();
    let (st, cancelled) = call(
        &h.base,
        "POST",
        &format!("/{id}/cancel"),
        TOKEN,
        json!({ "version": idle["version"] }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{cancelled}");
    assert_eq!(cancelled["state"], "cancelled");

    let run = h.planned("b", plan("b")).await;
    // The request arrives while the first step is being applied.
    sqlx::query(
        "CREATE TRIGGER stop AFTER UPDATE OF status ON migration_steps
         WHEN NEW.status = 'running' BEGIN UPDATE migration_runs SET cancel_requested = 1 WHERE id = NEW.run_id; END",
    )
    .execute(&h.state.db)
    .await
    .unwrap();
    let stopped = h.run(&run, "prepare", "p").await;
    assert_eq!(stopped["state"], "paused");
    assert_eq!(h.fake.applied(), ["copy"]);
}

#[tokio::test]
async fn crashes_reconcile_against_observed_state() {
    for (observed, state, step) in [
        (Some(true), "paused", "succeeded"),
        (Some(false), "paused", "pending"),
        (None, "reconciliation_required", "ambiguous"),
    ] {
        let h = harness().await;
        let run = h.planned("a", plan("vol")).await;
        h.fake.set("copy", Mode::Hang);
        let (st, body) = h.act(&run, "prepare", "p").await;
        assert_eq!(st, StatusCode::ACCEPTED, "{body}");
        h.wait_applied("copy").await;
        if let Some(applied) = observed {
            h.fake
                .observed
                .lock()
                .unwrap()
                .insert("copy".into(), applied);
        }
        // A new process takes over.
        coordinator(&h.fake).recover(&h.state).await.unwrap();
        let detail = h.get(run["id"].as_str().unwrap()).await;
        assert_eq!(detail["run"]["state"], state);
        assert_eq!(detail["run"]["busy"], false);
        assert_eq!(Harness::step(&detail, "copy")["status"], step);
        assert_eq!(
            h.fake.applied(),
            ["copy"],
            "recovery never re-runs an effect"
        );
        assert_eq!(h.locks().await, 2);
    }
}

#[tokio::test]
async fn ambiguous_steps_wait_for_reconcile() {
    let h = harness().await;
    let run = h.planned("a", plan("vol")).await;
    h.fake.set("copy", Mode::Unknown);
    let stuck = h.run(&run, "prepare", "p").await;
    assert_eq!(stuck["state"], "reconciliation_required");
    let (st, body) = h.act(&stuck, "prepare", "p2").await;
    assert_eq!(st, StatusCode::CONFLICT, "{body}");
    h.fake.observed.lock().unwrap().insert("copy".into(), true);
    let id = stuck["id"].as_str().unwrap();
    let (st, reconciled) = call(
        &h.base,
        "POST",
        &format!("/{id}/reconcile"),
        TOKEN,
        json!({ "version": stuck["version"] }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{reconciled}");
    assert_eq!(reconciled["state"], "paused");
    h.fake.set("copy", Mode::Apply);
    let prepared = h.run(&reconciled, "prepare", "p3").await;
    assert_eq!(prepared["state"], "prepared");
    assert_eq!(h.fake.applied(), ["copy", "index"]);
}

#[tokio::test]
async fn events_resume_after_an_id() {
    let h = harness().await;
    let run = h.planned("a", plan("vol")).await;
    let id = run["id"].as_str().unwrap().to_owned();
    let (st, cancelled) = call(
        &h.base,
        "POST",
        &format!("/{id}/cancel"),
        TOKEN,
        json!({ "version": run["version"] }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{cancelled}");
    let read = async |query: &str| {
        reqwest::Client::new()
            .get(format!("{}/api/v1/migrations/{id}/events{query}", h.base))
            .bearer_auth(TOKEN)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
    };
    let all = read("").await;
    let ids: Vec<i64> = all
        .lines()
        .filter_map(|l| l.strip_prefix("id: "))
        .map(|v| v.parse().unwrap())
        .collect();
    assert_eq!(ids.len(), 3, "created, planned, cancelled: {all}");
    assert!(all.contains("event: end"));
    let rest = read(&format!("?after={}", ids[1])).await;
    assert!(rest.contains(&format!("id: {}", ids[2])));
    assert!(!rest.contains(&format!("id: {}\n", ids[1])));
}

#[tokio::test]
async fn drift_never_blocks_a_rollback() {
    let h = harness().await;
    let run = h.planned("a", plan("vol")).await;
    let prepared = h.run(&run, "prepare", "p").await;
    sqlx::query("UPDATE projects SET spec_revision = 3 WHERE id = 'project'")
        .execute(&h.state.db)
        .await
        .unwrap();
    let back = h.run(&prepared, "rollback", "r").await;
    assert_eq!(back["state"], "rolled_back");
}

#[tokio::test]
async fn insufficient_disk_refuses_prepare_without_taking_locks() {
    let h = harness().await;
    let mut proposal = plan("vol");
    proposal["required_bytes"] = json!(i64::MAX);
    let planned = h.planned("disk-shortfall", proposal).await;
    let (status, body) = h.act(&planned, "prepare", "p").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body.to_string().contains("free disk"), "{body}");
    assert_eq!(h.locks().await, 0);
    let detail = h.get(planned["id"].as_str().unwrap()).await;
    assert_eq!(detail["run"], planned);
}
