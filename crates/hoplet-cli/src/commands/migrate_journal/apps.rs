//! `hoplet migrate apps`: private app drafts from a reviewed input file.
//!
//! A draft is an undeployed, unrouted Git or image app. The input is exactly
//! what the server's plan can hold; anything else is refused, never dropped.

use std::{
    collections::HashSet,
    io::{IsTerminal, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use hoplet_api::{
    BuildType, CreateMigrationRequest, MigrationActionRequest, MigrationAppDraft,
    MigrationAppSource, MigrationDisposition, MigrationPhase, MigrationPlan, MigrationPlanStep,
    MigrationResourceRef, MigrationRunDetail, MigrationRunState, MigrationStepStatus,
    MigrationTargetRevision, SubmitMigrationPlanRequest,
};
use hoplet_client::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{clean, print_detail};
use crate::error::{CliError, CliResult};
use crate::output::{OutputOpts, label};

const CREATE: &str = "app_draft";
const DISCARD: &str = "app_draft_discard";
const POLLS: u32 = 1200;

#[derive(clap::Subcommand, Debug)]
pub enum AppsAction {
    /// Show what would be drafted. Changes nothing.
    Preview(Target),
    /// Create the previewed drafts, undeployed and unrouted (owner, at a terminal).
    Prepare {
        #[command(flatten)]
        target: Target,
        /// Digest printed by `preview`.
        #[arg(long)]
        digest: String,
    },
    /// Resume a stopped preparation by run ID.
    Resume { run: String },
    /// Deploy privately and check health, or check the switched ingress.
    Verify { run: String },
    /// Publish the reviewed HTTP routes after checking data readiness.
    Cutover {
        run: String,
        #[arg(long)]
        digest: String,
    },
    /// Accept the switched routes and release locks.
    Finalize { run: String },
    /// Stop before the next step.
    Cancel { run: String },
    /// Inspect a run interrupted during a step.
    Reconcile { run: String },
    /// Remove a run's untouched drafts (owner, at a terminal).
    Rollback {
        /// Run id from `hoplet migrate list`.
        run: String,
    },
}

#[derive(clap::Args, Debug)]
pub struct Target {
    /// Reviewed JSON file: name, source_instance, source_fingerprint and apps.
    #[arg(long, value_name = "FILE")]
    input: PathBuf,
    /// Empty target project (name or id).
    #[arg(long)]
    project: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    name: String,
    source_instance: String,
    source_fingerprint: String,
    apps: Vec<App>,
}

/// [`MigrationAppDraft`] without what the CLI fills in.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct App {
    server_id: String,
    environment: String,
    native_id: String,
    name: String,
    source: MigrationAppSource,
    port: u16,
    build_type: Option<BuildType>,
    dockerfile: Option<String>,
    memory_bytes: Option<u64>,
    health_path: Option<String>,
    route_host: Option<String>,
}

#[derive(Serialize)]
struct Preview {
    project_id: String,
    revision: i64,
    digest: String,
    plan: MigrationPlan,
}

/// Errors give a position only, since the file's content may be secret.
fn read(path: &Path) -> CliResult<Input> {
    let bytes = std::fs::read(path)
        .map_err(|e| CliError::message(format!("cannot read the input file: {}", e.kind())))?;
    let input: Input = serde_json::from_slice(&bytes).map_err(|e| {
        CliError::message(format!(
            "invalid input file at line {} column {}: a field is missing, unknown or of the wrong type",
            e.line(),
            e.column()
        ))
    })?;
    if input.apps.is_empty() || input.apps.len() > 495 {
        return Err(CliError::message("the input file must list 1 to 495 apps"));
    }
    if !hoplet_migrate::apps::fingerprint(&input.source_fingerprint)
        || input.name.trim().is_empty()
        || input.name.len() > 100
        || input.name.chars().any(char::is_control)
        || input.source_instance.is_empty()
        || input.source_instance.len() > 256
        || !input
            .source_instance
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " ._:/-".contains(c))
        || hoplet_migrate::apps::looks_like_token(&input.source_instance)
        || hoplet_migrate::apps::looks_like_token(&input.name)
    {
        return Err(CliError::message(
            "invalid migration identity or SHA-256 fingerprint",
        ));
    }
    let mut hosts = HashSet::new();
    let mut ids = HashSet::new();
    for draft in plan(&input, "", 1).apps {
        hoplet_migrate::apps::check(&draft).map_err(CliError::message)?;
        if draft.route_host.is_some_and(|host| !hosts.insert(host))
            || !ids.insert((draft.server_id, draft.environment, draft.native_id))
        {
            return Err(CliError::message("duplicate resource or route"));
        }
    }
    let mut names = HashSet::new();
    for app in &input.apps {
        if !names.insert(&app.name) {
            return Err(CliError::message("app names must be unique"));
        }
    }
    Ok(input)
}

fn plan(input: &Input, project_id: &str, revision: i64) -> MigrationPlan {
    let step = |key: String, phase, action: &str| MigrationPlanStep {
        key,
        phase,
        action: action.into(),
    };
    let apps: Vec<MigrationAppDraft> = input
        .apps
        .iter()
        .map(|a| MigrationAppDraft {
            step_key: format!("draft-{}", a.name),
            project_id: project_id.into(),
            server_id: a.server_id.clone(),
            environment: a.environment.clone(),
            native_id: a.native_id.clone(),
            name: a.name.clone(),
            source: a.source.clone(),
            port: a.port,
            build_type: a.build_type,
            dockerfile: a.dockerfile.clone(),
            memory_bytes: a.memory_bytes,
            health_path: a.health_path.clone(),
            route_host: a.route_host.clone(),
        })
        .collect();
    let mut steps: Vec<_> = apps
        .iter()
        .map(|a| step(a.step_key.clone(), MigrationPhase::Prepare, CREATE))
        .collect();
    use MigrationPhase as P;
    for (key, phase) in [
        ("verify", P::Verify),
        ("cutover", P::Cutover),
        ("post_verify", P::PostVerify),
        ("finalize", P::Finalize),
    ] {
        steps.push(step(key.into(), phase, &format!("app_{key}")));
    }
    steps.push(step("discard".into(), P::Rollback, DISCARD));
    MigrationPlan {
        source_fingerprint: input.source_fingerprint.clone(),
        targets: vec![MigrationTargetRevision {
            project_id: project_id.into(),
            revision,
        }],
        resources: apps
            .iter()
            .map(|a| MigrationResourceRef {
                server_id: a.server_id.clone(),
                environment: a.environment.clone(),
                kind: "application".into(),
                native_id: a.native_id.clone(),
                disposition: MigrationDisposition::Migrate,
            })
            .collect(),
        // Bind the origin and run label to the digest as well as the app settings.
        locks: vec![hoplet_api::MigrationLockRef {
            kind: hoplet_api::MigrationLockKind::Service,
            key: format!(
                "source:{}",
                sha256(format!("{}\0{}", input.source_instance, input.name).as_bytes())
            ),
        }],
        steps,
        required_bytes: 0,
        apps,
    }
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The plan against the project as it is now, with the digest the server will
/// give it.
async fn preview(client: &Client, input: &Input, project: &str) -> CliResult<Preview> {
    let projects = client.list_projects().await?;
    let mut matches: Vec<_> = projects.iter().filter(|p| p.id == project).collect();
    if matches.is_empty() {
        matches = projects
            .iter()
            .filter(|p| p.slug.eq_ignore_ascii_case(project) || p.name == project)
            .collect();
    }
    let id = match matches.as_slice() {
        [one] => one.id.clone(),
        [] => return Err(CliError::not_found("target project not found")),
        _ => {
            return Err(CliError::message(
                "several projects match that name; pass the project id",
            ));
        }
    };
    let head = client.get_project_spec(&id).await?;
    if !head.spec.services.is_empty() || !head.spec.databases.is_empty() {
        return Err(CliError::message(
            "the target project is not empty; drafts need a project of their own",
        ));
    }
    let plan = plan(input, &id, head.revision);
    let digest = sha256(serde_json::to_string(&plan)?.as_bytes());
    Ok(Preview {
        project_id: id,
        revision: head.revision,
        digest,
        plan,
    })
}

/// Every setting that will be written, one app per block.
fn describe(apps: &[MigrationAppDraft]) -> String {
    let mut text = String::new();
    for app in apps {
        let value = serde_json::to_value(app).unwrap_or_default();
        text.push_str(&format!("\n{}\n", clean(&app.name)));
        for (key, value) in value.as_object().into_iter().flatten() {
            if !matches!(key.as_str(), "name" | "step_key" | "project_id") {
                // JSON text escapes control characters.
                text.push_str(&format!("  {key}: {}\n", clean(&value.to_string())));
            }
        }
    }
    text
}

fn at_terminal(prompt: &str) -> CliResult<()> {
    if !std::io::stdin().is_terminal() {
        return Err(CliError::message(
            "this change is confirmed by a person; run it in a terminal",
        ));
    }
    eprint!("{prompt} [y/N]: ");
    std::io::stderr().flush().ok();
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer)?;
    if matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        Ok(())
    } else {
        Err(CliError::message("cancelled; nothing was changed"))
    }
}

/// Waits for the server to finish the phase it accepted.
async fn settled(client: &Client, id: &str) -> CliResult<MigrationRunDetail> {
    for _ in 0..POLLS {
        let detail = client.get_migration(id).await?;
        if !detail.run.busy {
            return Ok(detail);
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err(CliError::message(format!(
        "run {} is still working; check `hoplet migrate status`",
        clean(id)
    )))
}

fn report(detail: &MigrationRunDetail, want: MigrationRunState, out: OutputOpts) -> CliResult<()> {
    if out.is_structured() {
        out.print_value(detail)?;
    } else if out.is_name() {
        println!("{}", clean(&detail.run.id));
    } else {
        print_detail(detail, out);
    }
    if !out.is_structured()
        && !out.is_name()
        && detail.steps.iter().any(|step| {
            step.checkpoint
                .as_ref()
                .and_then(|c| c.observed_ref.as_deref())
                == Some("drafts_retained")
        })
    {
        eprintln!("Drafts retained. Review the project before removing deployments or data.");
    }
    if detail.run.state == want {
        return Ok(());
    }
    let code = detail
        .steps
        .iter()
        .filter(|s| s.status != MigrationStepStatus::Succeeded)
        .find_map(|s| s.code.as_deref())
        .unwrap_or("no code");
    Err(CliError::message(format!(
        "run {} ended {} ({})",
        clean(&detail.run.id),
        label(&detail.run.state),
        clean(code)
    )))
}

async fn prepare(
    client: &Client,
    target: &Target,
    reviewed: &str,
    out: OutputOpts,
    confirm: impl FnOnce(&str) -> CliResult<()>,
) -> CliResult<()> {
    let input = read(&target.input)?;
    let Preview {
        digest,
        plan,
        revision,
        ..
    } = preview(client, &input, &target.project).await?;
    if digest != reviewed {
        return Err(CliError::message(
            "the input or target project changed since that digest; preview again",
        ));
    }
    eprintln!("{}", describe(&plan.apps));
    confirm(&format!(
        "Create {} private app draft(s) in {} at revision {revision}?",
        plan.apps.len(),
        clean(&target.project)
    ))?;

    // The same review finds its run again after an interrupted attempt.
    let key = sha256(format!("{}\0{}\0{digest}", input.name, input.source_instance).as_bytes());
    let run = client
        .create_migration(&CreateMigrationRequest {
            name: input.name.clone(),
            source_instance: input.source_instance.clone(),
            idempotency_key: format!("cli-apps:{key}"),
        })
        .await?;
    if !matches!(
        run.state,
        MigrationRunState::Draft | MigrationRunState::Planned
    ) {
        return Err(CliError::message(format!(
            "this review is already run {}, now {}; check `hoplet migrate status`",
            clean(&run.id),
            label(&run.state)
        )));
    }
    let planned = client
        .plan_migration(
            &run.id,
            &SubmitMigrationPlanRequest {
                version: run.version,
                plan,
            },
        )
        .await?;
    if planned.plan_digest.as_deref() != Some(digest.as_str()) {
        return Err(CliError::message(format!(
            "the server stored a different plan for run {}; update the CLI or server",
            clean(&planned.id)
        )));
    }
    client
        .prepare_migration(
            &planned.id,
            &MigrationActionRequest {
                confirm_cutover: None,
                version: planned.version,
                plan_digest: digest,
                idempotency_key: format!("cli-prepare:{}", planned.version),
            },
        )
        .await?;
    let detail = settled(client, &planned.id).await?;
    report(&detail, MigrationRunState::Prepared, out)
}

async fn rollback(
    client: &Client,
    id: &str,
    out: OutputOpts,
    confirm: impl FnOnce(&str) -> CliResult<()>,
) -> CliResult<()> {
    let detail = client.get_migration(id).await?;
    let run = &detail.run;
    // Other kinds of run roll back more than drafts.
    let drafts_only = detail.plan.as_ref().filter(|p| {
        !p.apps.is_empty()
            && p.steps
                .iter()
                .filter(|s| s.phase == MigrationPhase::Rollback)
                .all(|s| s.action == DISCARD)
    });
    let (Some(plan), Some(digest)) = (drafts_only, run.plan_digest.clone()) else {
        return Err(CliError::message("that run is not an app draft run"));
    };
    eprintln!("{}", describe(&plan.apps));
    confirm(&format!(
        "Restore prior routing and remove only untouched drafts of run {} ({})?",
        clean(&run.id),
        clean(&run.name)
    ))?;
    // The version read above: the server refuses if the run moved on since.
    client
        .rollback_migration(
            &run.id,
            &MigrationActionRequest {
                confirm_cutover: None,
                version: run.version,
                plan_digest: digest,
                idempotency_key: format!("cli-rollback:{}", run.version),
            },
        )
        .await?;
    let detail = settled(client, &run.id).await?;
    report(&detail, MigrationRunState::RolledBack, out)
}

async fn advance(client: &Client, action: AppsAction, out: OutputOpts) -> CliResult<()> {
    use AppsAction::*;
    use MigrationRunState as S;
    let (id, verb) = match &action {
        Resume { run } => (run, "prepare"),
        Verify { run } => (run, "verify"),
        Cutover { run, .. } => (run, "cutover"),
        Finalize { run } => (run, "finalize"),
        Cancel { run } => (run, "cancel"),
        Reconcile { run } => (run, "reconcile"),
        _ => unreachable!(),
    };
    let detail = client.get_migration(id).await?;
    let run = &detail.run;
    let version = hoplet_api::MigrationVersionRequest {
        version: run.version,
    };
    if matches!(&action, Cancel { .. } | Reconcile { .. }) {
        at_terminal(&format!("{verb} migration {}?", clean(id)))?;
        if verb == "cancel" {
            client.cancel_migration(id, &version).await?;
        } else {
            client.reconcile_migration(id, &version).await?;
        }
        let result = settled(client, id).await?;
        return report(&result, result.run.state, out);
    }
    let plan = detail
        .plan
        .as_ref()
        .filter(|p| !p.apps.is_empty())
        .ok_or_else(|| CliError::message("expected an app migration"))?;
    let digest = run
        .plan_digest
        .clone()
        .ok_or_else(|| CliError::message("missing digest"))?;
    if sha256(serde_json::to_string(plan)?.as_bytes()) != digest {
        return Err(CliError::message("stored plan digest mismatch"));
    }
    eprintln!("{}", describe(&plan.apps));
    let mut req = MigrationActionRequest {
        version: run.version,
        plan_digest: digest,
        idempotency_key: format!("cli-{verb}:{}", run.version),
        confirm_cutover: None,
    };
    if let Cutover { digest, .. } = &action {
        if digest != &req.plan_digest {
            return Err(CliError::message("cutover requires the reviewed digest"));
        }
        at_terminal(
            "Source writers stopped, data verified and ready to replace the dedicated proxy configuration?",
        )?;
        req.confirm_cutover = Some(id.clone());
    } else {
        at_terminal(&format!("{verb} migration {}?", clean(id)))?;
    }
    let want = match verb {
        "prepare" => {
            client.prepare_migration(id, &req).await?;
            S::Prepared
        }
        "verify" => {
            client.verify_migration(id, &req).await?;
            if run.state == S::Verifying || run.phase == Some(MigrationPhase::PostVerify) {
                S::Active
            } else {
                S::Prepared
            }
        }
        "cutover" => {
            client.cutover_migration(id, &req).await?;
            S::Verifying
        }
        "finalize" => {
            client.finalize_migration(id, &req).await?;
            S::Finalized
        }
        _ => unreachable!(),
    };
    report(&settled(client, id).await?, want, out)
}

pub async fn run(client: &Client, action: AppsAction, out: OutputOpts) -> CliResult<()> {
    if out.yes && !matches!(action, AppsAction::Preview(_)) {
        return Err(CliError::message(
            "--yes does not apply: a person confirms migration changes",
        ));
    }
    match action {
        AppsAction::Preview(target) => {
            let input = read(&target.input)?;
            let shown = preview(client, &input, &target.project).await?;
            if out.is_structured() {
                return out.print_value(&shown);
            }
            if out.is_name() {
                println!("{}", shown.digest);
                return Ok(());
            }
            println!(
                "Project:  {} (revision {})",
                clean(&shown.project_id),
                shown.revision
            );
            println!("Digest:   {}", shown.digest);
            print!("{}", describe(&shown.plan.apps));
            println!(
                "\nDrafts are not deployed, routed or auto-deployed. Hosts stay staged. No variables, volumes or commands are carried.\nTo create them, run `prepare` with the same flags and --digest {}.",
                shown.digest
            );
            Ok(())
        }
        AppsAction::Prepare { target, digest } => {
            prepare(client, &target, &digest, out, at_terminal).await
        }
        AppsAction::Rollback { run } => rollback(client, &run, out, at_terminal).await,
        other => advance(client, other, out).await,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::{
        Json, Router,
        extract::State,
        http::{Method, StatusCode, Uri},
        response::{IntoResponse, Response},
    };
    use hoplet_client::ClientOptions;
    use serde_json::{Value, json};

    use super::*;

    /// One run, advanced the way the server advances it.
    #[derive(Default)]
    struct Fake {
        version: i64,
        state: String,
        plan: Value,
        digest: Value,
        writes: Vec<(String, Value)>,
        /// Refuse actions as if the run changed under the caller.
        stale: bool,
    }

    type Shared = Arc<Mutex<Fake>>;

    fn wire_run(f: &Fake) -> Value {
        json!({ "id": "m-1", "name": "Old box", "source_instance": "coolify.example",
                "state": f.state, "phase": null, "version": f.version, "plan_digest": f.digest,
                "verified": false, "busy": false, "cancel_requested": false,
                "created_at": "2030-01-01T00:00:00Z", "updated_at": "2030-01-01T00:00:00Z" })
    }

    async fn handle(
        State(fake): State<Shared>,
        method: Method,
        uri: Uri,
        body: String,
    ) -> Response {
        let mut f = fake.lock().unwrap();
        let body: Value = serde_json::from_str(&body).unwrap_or_default();
        if method == Method::POST {
            f.writes.push((uri.path().to_string(), body.clone()));
        }
        match uri.path() {
            "/api/v1/projects" => Json(json!([{ "id": "p-1", "name": "moved", "slug": "moved",
                "description": "", "app_count": 0, "created_at": "2030-01-01T00:00:00Z" }]))
            .into_response(),
            "/api/v1/projects/p-1/spec" => Json(json!({ "project_id": "p-1", "revision": 4,
                "hash": "h", "spec": { "version": 2, "project": { "name": "moved" },
                "services": {} } }))
            .into_response(),
            "/api/v1/migrations" => {
                if f.state.is_empty() {
                    (f.state, f.version) = ("draft".into(), 1);
                }
                Json(wire_run(&f)).into_response()
            }
            "/api/v1/migrations/m-1" => {
                let steps: [Value; 0] = [];
                Json(json!({ "run": wire_run(&f), "plan": f.plan, "steps": steps })).into_response()
            }
            "/api/v1/migrations/m-1/plan" => {
                let plan: MigrationPlan = serde_json::from_value(body["plan"].clone()).unwrap();
                // As the server computes it.
                f.digest = sha256(serde_json::to_string(&plan).unwrap().as_bytes()).into();
                f.plan = body["plan"].clone();
                (f.state, f.version) = ("planned".into(), f.version + 1);
                Json(wire_run(&f)).into_response()
            }
            "/api/v1/migrations/m-1/prepare" | "/api/v1/migrations/m-1/rollback" => {
                if f.stale || body["version"] != f.version {
                    return (StatusCode::CONFLICT, "the migration changed").into_response();
                }
                f.state = if uri.path().ends_with("prepare") {
                    "prepared".into()
                } else {
                    "rolled_back".into()
                };
                f.version += 1;
                (StatusCode::ACCEPTED, Json(wire_run(&f))).into_response()
            }
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    }

    async fn serve() -> (Client, Shared) {
        let fake = Shared::default();
        let app = Router::new().fallback(handle).with_state(fake.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (Client::build(ClientOptions::new(base)).unwrap(), fake)
    }

    async fn reviewed(client: &Client) -> (tempfile::TempDir, Target, String) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("apps.json");
        std::fs::write(
            &path,
            json!({ "name": "Old box", "source_instance": "coolify.example",
                    "source_fingerprint": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "apps": [{
                        "server_id": "s1", "environment": "production", "native_id": "1",
                        "name": "web", "port": 80,
                        "source": { "type": "image", "image": "nginx:1.27" } }] })
            .to_string(),
        )
        .unwrap();
        let target = Target {
            input: path,
            project: "moved".into(),
        };
        let input = read(&target.input).unwrap();
        let digest = preview(client, &input, "moved").await.unwrap().digest;
        (dir, target, digest)
    }

    fn paths(fake: &Shared) -> Vec<String> {
        fake.lock()
            .unwrap()
            .writes
            .iter()
            .map(|(path, _)| path.clone())
            .collect()
    }

    fn no(_: &str) -> CliResult<()> {
        Err(CliError::message("cancelled"))
    }

    fn yes(_: &str) -> CliResult<()> {
        Ok(())
    }

    #[tokio::test]
    async fn prepare_then_rollback_send_the_reviewed_plan_and_current_version() {
        let (client, fake) = serve().await;
        let (_dir, target, digest) = reviewed(&client).await;
        let out = OutputOpts::default();

        assert!(prepare(&client, &target, &digest, out, no).await.is_err());
        assert!(paths(&fake).is_empty());

        prepare(&client, &target, &digest, out, yes).await.unwrap();
        assert_eq!(
            paths(&fake),
            [
                "/api/v1/migrations",
                "/api/v1/migrations/m-1/plan",
                "/api/v1/migrations/m-1/prepare",
            ]
        );
        let sent = fake.lock().unwrap().writes[2].1.clone();
        assert_eq!(sent["version"], 2);
        assert_eq!(sent["plan_digest"], digest.as_str());

        // Running the same review again must not start anything.
        assert!(prepare(&client, &target, &digest, out, yes).await.is_err());
        assert_eq!(paths(&fake).last().unwrap(), "/api/v1/migrations");

        assert!(rollback(&client, "m-1", out, no).await.is_err());
        rollback(&client, "m-1", out, yes).await.unwrap();
        let (path, sent) = fake.lock().unwrap().writes.last().unwrap().clone();
        assert_eq!(path, "/api/v1/migrations/m-1/rollback");
        assert_eq!(sent["version"], 3);
    }

    #[tokio::test]
    async fn a_run_that_moved_on_is_refused() {
        let (client, fake) = serve().await;
        let (_dir, target, digest) = reviewed(&client).await;
        fake.lock().unwrap().stale = true;
        let out = OutputOpts::default();
        assert!(prepare(&client, &target, &digest, out, yes).await.is_err());
        assert!(rollback(&client, "m-1", out, yes).await.is_err());
        assert_eq!(fake.lock().unwrap().state, "planned");
    }

    #[tokio::test]
    async fn rollback_leaves_other_kinds_of_run_alone() {
        let (client, fake) = serve().await;
        {
            let mut f = fake.lock().unwrap();
            (f.state, f.version, f.digest) = ("paused".into(), 5, "d".into());
        }
        let out = OutputOpts::default();
        assert!(rollback(&client, "m-1", out, yes).await.is_err());
        assert!(paths(&fake).is_empty());
    }
}
