//! Reading a release that runs on a remote machine. Such a deployment has no
//! `container_id`, so anything that would ask the local engine asks here first.

use std::{collections::VecDeque, time::Duration};

use anyhow::{Result, anyhow, bail};
use futures_util::{StreamExt, stream};
use hoplet_agent_protocol::{MAX_LOG_TAIL, ReleaseStats, RuntimeAction, RuntimeReply};
use sqlx::SqlitePool;

use crate::{
    runtime::{ContainerState, Health, LogMsg, LogStream},
    state::AppState,
};

const FOLLOW_EVERY: Duration = Duration::from_secs(2);

/// The release serving an app from a remote machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub app_id: String,
    pub release_id: String,
    pub machine_id: String,
}

/// `None` when the app's live deployment, if any, runs on this controller. An
/// app placed on a machine but not yet deployed there is still local.
pub async fn current(db: &SqlitePool, app_id: &str) -> sqlx::Result<Option<Target>> {
    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT r.deployment_id, r.server_id FROM apps a
         JOIN machine_releases r ON r.app_id = a.id AND r.deployment_id = a.current_deployment_id
         WHERE a.id = ? AND r.state = 'active'",
    )
    .bind(app_id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(release_id, machine_id)| Target {
        app_id: app_id.to_owned(),
        release_id,
        machine_id,
    }))
}

async fn execute(state: &AppState, target: &Target, action: RuntimeAction) -> Result<RuntimeReply> {
    super::runtime_session::execute(state, &target.machine_id, action).await
}

pub async fn tail(state: &AppState, target: &Target, lines: u32) -> Result<Vec<String>> {
    let action = RuntimeAction::Logs {
        service_id: target.app_id.clone(),
        release_id: target.release_id.clone(),
        tail: lines.clamp(1, MAX_LOG_TAIL),
    };
    match execute(state, target, action).await? {
        RuntimeReply::Logs { lines, .. } => Ok(lines),
        _ => bail!("the machine sent an unexpected reply"),
    }
}

pub async fn stats(state: &AppState, target: &Target) -> Result<ReleaseStats> {
    let action = RuntimeAction::Stats {
        service_id: target.app_id.clone(),
        release_id: target.release_id.clone(),
    };
    match execute(state, target, action).await? {
        RuntimeReply::Stats(stats) => Ok(stats),
        _ => bail!("the machine sent an unexpected reply"),
    }
}

/// The release's container in the local engine's terms. `None` if it is gone.
pub async fn health(state: &AppState, target: &Target) -> Result<Option<Health>> {
    let action = RuntimeAction::Inspect {
        service_id: Some(target.app_id.clone()),
    };
    let RuntimeReply::Inventory { releases, .. } = execute(state, target, action).await? else {
        bail!("the machine sent an unexpected reply");
    };
    use hoplet_agent_protocol::ContainerState as Remote;
    Ok(releases
        .into_iter()
        .find(|r| r.release_id == target.release_id)
        .map(|r| Health {
            state: match r.state {
                Remote::Running => ContainerState::Running,
                Remote::Stopped => ContainerState::Exited(r.exit_code),
                Remote::Created => ContainerState::Other("created".into()),
                Remote::Restarting => ContainerState::Other("restarting".into()),
            },
            // The agent does not report restarts or OOM kills.
            restart_count: 0,
            oom_killed: false,
            exit_code: r.exit_code,
            host_port: None,
            previous_uptime_secs: None,
        }))
}

/// The lines of `next` that were not in `previous`: agents only send tails, so
/// the two are joined on the longest end of one that starts the other.
fn unseen<'a>(previous: &[String], next: &'a [String]) -> &'a [String] {
    let overlap = (1..=previous.len().min(next.len()))
        .rev()
        .find(|&n| previous[previous.len() - n..] == next[..n])
        .unwrap_or(0);
    &next[overlap..]
}

struct Follow {
    state: AppState,
    target: Target,
    previous: Vec<String>,
    pending: VecDeque<String>,
    first: Option<u32>,
    follow: bool,
    done: bool,
}

/// The release's output: the last `lines`, then what appears while it stays the
/// live release if `follow`. Following polls, so a burst longer than the
/// agent's largest tail loses its middle.
pub fn logs(state: AppState, target: Target, lines: u32, follow: bool) -> LogStream {
    let start = Follow {
        state,
        target,
        previous: Vec::new(),
        pending: VecDeque::new(),
        first: Some(lines),
        follow,
        done: false,
    };
    stream::unfold(start, |mut f| async move {
        loop {
            if let Some(line) = f.pending.pop_front() {
                let msg = LogMsg {
                    stream: "stdout",
                    line,
                    ts: None,
                };
                return Some((Ok(msg), f));
            }
            if f.done {
                return None;
            }
            if f.first.is_none() {
                if !f.follow {
                    return None;
                }
                tokio::time::sleep(FOLLOW_EVERY).await;
                match current(&f.state.db, &f.target.app_id).await {
                    Ok(Some(live)) if live == f.target => {}
                    Ok(_) => return None,
                    Err(e) => {
                        f.done = true;
                        return Some((Err(anyhow!(e)), f));
                    }
                }
            }
            match tail(&f.state, &f.target, MAX_LOG_TAIL).await {
                Ok(next) => {
                    let new = match f.first.take() {
                        Some(n) => &next[next.len().saturating_sub(n as usize)..],
                        None => unseen(&f.previous, &next),
                    };
                    f.pending = new.iter().cloned().collect();
                    f.previous = next;
                }
                Err(e) => {
                    f.done = true;
                    return Some((Err(e), f));
                }
            }
        }
    })
    .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::test_support::test_state;

    fn lines(all: &[&str]) -> Vec<String> {
        all.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn following_emits_only_new_lines() {
        let seen = lines(&["a", "b", "b"]);
        assert!(unseen(&seen, &seen).is_empty());
        assert_eq!(unseen(&seen, &lines(&["b", "b", "c"])), ["c"]);
        assert_eq!(unseen(&seen, &lines(&["x", "y"])), ["x", "y"]);
        assert_eq!(unseen(&[], &lines(&["a"])), ["a"]);
    }

    #[tokio::test]
    async fn only_the_live_remote_release_is_routed_to_its_machine() {
        let (_dir, state, _) = test_state().await;
        sqlx::raw_sql(
            "INSERT INTO servers (id, org_id, name, kind) VALUES ('m1', 'org', 'run-1', 'remote');
             INSERT INTO machine_state (org_id, server_id, lifecycle, can_run)
                 VALUES ('org', 'm1', 'ready', 1);
             INSERT INTO machine_grants (org_id, server_id, project_id)
                 VALUES ('org', 'm1', 'project');
             INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, image, webhook_secret)
                 VALUES ('a1', 'org', 'project', 'web', 'web', 'image', 'x', 's');
             INSERT INTO deployments (id, org_id, app_id, status, trigger, created_at)
                 VALUES ('d1', 'org', 'a1', 'running', 'manual', 'now');
             UPDATE apps SET current_deployment_id = 'd1';
             INSERT INTO app_run_placement (app_id, server_id, generation) VALUES ('a1', 'm1', 1);",
        )
        .execute(&state.db)
        .await
        .unwrap();
        // Placed there, but what runs is still the local deployment.
        assert_eq!(current(&state.db, "a1").await.unwrap(), None);

        sqlx::query(
            "INSERT INTO machine_releases (deployment_id, app_id, server_id, generation,
                 image_ref, route_name, state)
             VALUES ('d1', 'a1', 'm1', 1, 'i', 'r', 'active')",
        )
        .execute(&state.db)
        .await
        .unwrap();
        let target = current(&state.db, "a1").await.unwrap().unwrap();
        assert_eq!(
            (target.machine_id.as_str(), target.release_id.as_str()),
            ("m1", "d1")
        );

        // No agent is connected, so the read fails instead of going local.
        let mut stream = logs(state.clone(), target, 10, true);
        assert!(stream.next().await.unwrap().is_err());
        assert!(stream.next().await.is_none());
    }
}
