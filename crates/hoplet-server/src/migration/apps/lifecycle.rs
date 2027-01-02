//! A managed run owns one dedicated ingress. The source platform is never
//! stopped. The saved Caddy configuration remains available until settlement.
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use async_trait::async_trait;
use hoplet_api::MigrationAppDraft;
use sha2::{Digest, Sha256};

use super::{Applied, Effect, Observation, Outcome, StepContext, drafts, journal};
use crate::{auth, proxy, routes::apps::start_deployment};

pub(super) struct Lifecycle;

async fn deployment(
    step: &StepContext,
    draft: &MigrationAppDraft,
    deploy: bool,
) -> Result<(String, u16)> {
    let db = &step.state.db;
    let id: String = sqlx::query_scalar(
        "SELECT a.id FROM apps a JOIN migration_checkpoints c ON c.observed_ref = a.id
         WHERE c.run_id = ? AND c.step_key = ? AND a.org_id = ? AND a.project_id = ?
           AND a.name = ? AND a.auto_deploy = 0 AND a.sleeping = 0
           AND NOT EXISTS(SELECT 1 FROM app_volumes WHERE app_id = a.id)
           AND NOT EXISTS(SELECT 1 FROM env_vars WHERE app_id = a.id)",
    )
    .bind(&step.run_id)
    .bind(&draft.step_key)
    .bind(&step.org_id)
    .bind(&draft.project_id)
    .bind(&draft.name)
    .fetch_one(db)
    .await?;
    let host = draft
        .route_host
        .as_deref()
        .context("missing reviewed host")?;
    let domains: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT host, tls_mode, path FROM domains WHERE app_id = ? AND access = 'public'
         AND port IS NULL AND container_port IS NULL AND service_name IS NULL
         AND internal_path IS NULL AND strip_path = 0",
    )
    .bind(&id)
    .fetch_all(db)
    .await?;
    ensure!(
        domains == vec![(host.to_owned(), "off".into(), "/".into())],
        "route drift"
    );

    // Rejoin an interrupted build. A failed build can be retried only by
    // another explicit verify request, never by the observation path.
    let mut started = !deploy;
    for _ in 0..540 {
        let live: Option<(String, i64)> = sqlx::query_as(
            "SELECT d.id, d.host_port FROM deployments d JOIN apps a ON a.current_deployment_id = d.id
             WHERE a.id = ? AND d.app_id = a.id AND a.status = 'running' AND d.status = 'running'
               AND d.host_port IS NOT NULL")
            .bind(&id).fetch_optional(db).await?;
        if let Some((release, port)) = live {
            let port = u16::try_from(port)?;
            ensure!(port > 0, "invalid upstream");
            return Ok((release, port));
        }
        let building: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM deployments WHERE app_id = ? AND status IN ('queued','building','deploying'))")
            .bind(&id).fetch_one(db).await?;
        if !building {
            ensure!(!started, "deployment unavailable");
            let auth = step.actor.as_deref().context("missing requester")?;
            ensure!(
                auth::verify_still_valid(&step.state, &auth.snapshot(), hoplet_api::Role::Admin)
                    .await,
                "access revoked"
            );
            start_deployment(&step.state, auth, &id, "manual", None, None)
                .await
                .map_err(|_| anyhow::anyhow!("deployment refused"))?;
        }
        started = true;
        ensure!(deploy, "deployment changed");
        tokio::time::sleep(Duration::from_secs(1)).await;
        ensure!(!cancelled(step).await?, "cancelled");
    }
    anyhow::bail!("deployment timed out")
}

async fn cancelled(step: &StepContext) -> Result<bool> {
    Ok(
        sqlx::query_scalar("SELECT cancel_requested FROM migration_runs WHERE id = ?")
            .bind(&step.run_id)
            .fetch_one(&step.state.db)
            .await?,
    )
}

async fn probe(client: &reqwest::Client, port: u16, host: &str, path: &str) -> Result<()> {
    let response = client
        .get(format!("http://127.0.0.1:{port}{path}"))
        .header(reqwest::header::HOST, host)
        .send()
        .await?;
    ensure!(response.status().is_success(), "health check failed");
    Ok(())
}

async fn ready(step: &StepContext, deploy: bool, routed: bool) -> Result<String> {
    let db = &step.state.db;
    let apps = drafts(step)
        .await
        .map_err(|_| anyhow::anyhow!("missing plan"))?;
    ensure!(!apps.is_empty(), "no apps");
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM domains")
        .fetch_one(db)
        .await?;
    ensure!(count == apps.len() as i64, "ingress must be dedicated");
    ensure!(
        proxy::dashboard_domain(db).await?.is_none(),
        "dashboard domain present"
    );
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()?;
    let mut releases = Sha256::new();
    for app in apps {
        ensure!(!cancelled(step).await?, "cancelled");
        let (release, port) = deployment(step, &app, deploy).await?;
        let host = app.route_host.as_deref().context("missing host")?;
        let path = app.health_path.as_deref().unwrap_or("/");
        probe(&client, port, host, path).await?;
        if routed {
            probe(&client, step.state.proxy.ports().0, host, path).await?;
        }
        releases.update(release.as_bytes());
        releases.update(port.to_be_bytes());
    }
    let digest = hex::encode(releases.finalize());
    if !deploy {
        let approved: String = sqlx::query_scalar(
            "SELECT c.observed_digest FROM migration_checkpoints c JOIN migration_steps s
             USING(run_id,step_key) WHERE c.run_id = ? AND s.action = 'app_verify'",
        )
        .bind(&step.run_id)
        .fetch_one(db)
        .await?;
        ensure!(digest == approved, "deployment changed");
    }
    ensure!(
        !journal::drifted(db, &step.org_id, &step.run_id)
            .await
            .map_err(|_| anyhow::anyhow!("target unavailable"))?,
        "revision changed"
    );
    ensure!(!cancelled(step).await?, "cancelled");
    Ok(digest)
}

async fn run(step: &StepContext) -> Result<Applied> {
    let state = &step.state;
    let staged = proxy::routing_staged(&state.db).await?;
    let digest = match step.action.as_str() {
        "app_verify" => {
            ensure!(staged, "routing is not staged");
            ready(step, true, false).await?
        }
        "app_cutover" => {
            ready(step, false, false).await?;
            let actor = step.actor.as_deref().context("missing requester")?;
            ensure!(
                auth::verify_still_valid(state, &actor.snapshot(), hoplet_api::Role::Owner).await,
                "access revoked"
            );
            proxy::switch_migration(state, &step.run_id).await?;
            // Check before returning control to the operator as well as at
            // the later, independently requested post-switch checkpoint.
            ready(step, false, true).await?
        }
        "app_post_verify" | "app_finalize" => {
            let saved: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM settings WHERE key = ?)")
                    .bind(format!("migration_proxy:{}", step.run_id))
                    .fetch_one(&state.db)
                    .await?;
            ensure!(!staged && saved, "routing is not owned");
            ready(step, false, true).await?
        }
        _ => anyhow::bail!("unknown action"),
    };
    let mut applied = Applied::default();
    applied.checkpoint.observed_digest = Some(digest);
    Ok(applied)
}

#[async_trait]
impl Effect for Lifecycle {
    async fn apply(&self, step: &StepContext) -> Outcome {
        match run(step).await {
            Ok(applied) => Outcome::Applied(applied),
            Err(_) if step.action == "app_verify" => Outcome::Failed("target_not_ready"),
            Err(_) => {
                if proxy::restore_migration(&step.state, &step.run_id)
                    .await
                    .is_err()
                {
                    Outcome::Failed("restore_required")
                } else if step.action == "app_cutover" {
                    Outcome::Failed("cutover_refused")
                } else {
                    Outcome::Failed("traffic_reverted")
                }
            }
        }
    }

    async fn observe(&self, _step: &StepContext) -> Observation {
        // Re-probe on explicit resume. Enqueue joins existing jobs and a
        // repeated switch reuses the original encrypted rollback snapshot.
        Observation::NotApplied
    }
}
