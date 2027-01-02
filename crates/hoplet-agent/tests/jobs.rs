mod common;

use std::sync::atomic::Ordering;

use common::*;
use hoplet_agent::runner::{Agent, SessionCursor};
use hoplet_agent_protocol::*;

fn results(frames: &[AgentFrame]) -> usize {
    frames
        .iter()
        .filter(|f| matches!(f, AgentFrame::Result { .. }))
        .count()
}

#[tokio::test]
async fn machines_job_replay() {
    let dir = tempfile::tempdir().unwrap();
    let exec = Gated::new(10);
    let agent = Agent::open(config(dir.path(), 2), exec.clone())
        .await
        .unwrap();
    let mut cursor = SessionCursor::default();
    let job = spec("j1", payload());
    assert_eq!(rejected(agent.offer(offer(job.clone()), &mut cursor)), None);
    result_of(&agent, "j1").await;
    assert_eq!(results(&agent.pending(&mut cursor)), 1);
    assert!(
        agent.pending(&mut cursor).is_empty(),
        "sent once per session"
    );

    // Offered again: the recorded result comes back without a second run.
    assert_eq!(rejected(agent.offer(offer(job.clone()), &mut cursor)), None);
    assert_eq!(results(&agent.pending(&mut cursor)), 1);
    assert_eq!(exec.runs.load(Ordering::SeqCst), 1);

    let mut changed = job.clone();
    changed.build.source_commit = "1234567".into();
    changed.payload_hash = changed.build.hash();
    assert_eq!(
        rejected(agent.offer(offer(changed), &mut cursor)),
        Some(RejectCode::PayloadChanged)
    );
    let mut same_attempt = spec("j2", payload());
    same_attempt.deployment_id = job.deployment_id.clone();
    assert_eq!(
        rejected(agent.offer(offer(same_attempt.clone()), &mut cursor)),
        Some(RejectCode::PayloadChanged)
    );
    let mut newer = same_attempt.clone();
    newer.job_id = "j3".into();
    newer.attempt = 2;
    newer.generation = 2;
    assert_eq!(rejected(agent.offer(offer(newer), &mut cursor)), None);
    let mut old = same_attempt;
    old.job_id = "j4".into();
    old.attempt = 3;
    assert_eq!(
        rejected(agent.offer(offer(old), &mut cursor)),
        Some(RejectCode::Superseded)
    );
}

#[tokio::test]
async fn machines_lost_ack() {
    let dir = tempfile::tempdir().unwrap();
    let exec = Gated::new(1);
    let agent = Agent::open(config(dir.path(), 1), exec.clone())
        .await
        .unwrap();
    agent.offer(offer(spec("j1", payload())), &mut SessionCursor::default());
    let first = result_of(&agent, "j1").await;

    // Restart before the ack: the same result, not another build.
    drop(agent);
    let agent = Agent::open(config(dir.path(), 1), exec.clone())
        .await
        .unwrap();
    assert_eq!(result_of(&agent, "j1").await, first);
    let resumed = agent.pending(&mut SessionCursor::resume(&[LogCursor {
        job_id: "j1".into(),
        next_seq: 2,
    }]));
    assert!(
        !resumed
            .iter()
            .any(|f| matches!(f, AgentFrame::Progress { .. })),
        "logs resume after the cursor"
    );
    agent.ack("j1");
    assert!(agent.pending(&mut SessionCursor::default()).is_empty());
    assert_eq!(exec.runs.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_interrupted_job_is_reported_not_rerun() {
    let dir = tempfile::tempdir().unwrap();
    let exec = Gated::new(0);
    let agent = Agent::open(config(dir.path(), 1), exec.clone())
        .await
        .unwrap();
    let job = spec("j1", payload());
    agent.offer(offer(job.clone()), &mut SessionCursor::default());
    // The process "dies" here: the journal has an acceptance and no result.
    let restarted = Agent::open(config(dir.path(), 1), Gated::new(1))
        .await
        .unwrap();
    assert!(matches!(
        result_of(&restarted, "j1").await,
        JobResult::Failed {
            code: FailureCode::Interrupted,
            ..
        }
    ));
    assert_eq!(restarted.heartbeat().available_slots, 1);
    agent.cancel("j1");
}

#[tokio::test]
async fn machines_cancel_race() {
    let dir = tempfile::tempdir().unwrap();
    let exec = Gated::new(0);
    let agent = Agent::open(config(dir.path(), 1), exec.clone())
        .await
        .unwrap();
    let mut cursor = SessionCursor::default();

    agent.offer(offer(spec("j1", payload())), &mut cursor);
    agent.cancel("j1");
    exec.gate.add_permits(1); // the image arrives late
    assert_eq!(result_of(&agent, "j1").await, JobResult::Canceled);
    assert_eq!(agent.heartbeat().available_slots, 1);

    // Cancel first, offer second: never runs, even across a restart.
    agent.cancel("j2");
    drop(agent);
    let exec = Gated::new(1);
    let agent = Agent::open(config(dir.path(), 1), exec.clone())
        .await
        .unwrap();
    assert_eq!(
        rejected(agent.offer(offer(spec("j2", payload())), &mut cursor)),
        None
    );
    assert_eq!(result_of(&agent, "j2").await, JobResult::Canceled);
    assert_eq!(exec.runs.load(Ordering::SeqCst), 0);

    // Cancel after success changes nothing; the controller discards the image.
    agent.offer(offer(spec("j3", payload())), &mut cursor);
    let done = result_of(&agent, "j3").await;
    agent.cancel("j3");
    assert_eq!(result_of(&agent, "j3").await, done);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn machines_slot_race() {
    let dir = tempfile::tempdir().unwrap();
    let exec = Gated::new(0);
    let agent = Agent::open(config(dir.path(), 2), exec.clone())
        .await
        .unwrap();
    let offers: Vec<_> = (0..16)
        .map(|i| {
            let agent = agent.clone();
            tokio::spawn(async move {
                let job = spec(&format!("j{i}"), payload());
                rejected(agent.offer(offer(job), &mut SessionCursor::default()))
            })
        })
        .collect();
    let mut accepted = 0;
    for task in offers {
        match task.await.unwrap() {
            None => accepted += 1,
            Some(code) => assert_eq!(code, RejectCode::NoSlot),
        }
    }
    assert_eq!(accepted, 2);
    assert_eq!(agent.heartbeat().available_slots, 0);
    exec.gate.add_permits(2);
    let active = agent.heartbeat().active_jobs;
    for job in &active {
        result_of(&agent, job).await;
    }
    assert_eq!(agent.heartbeat().available_slots, 2, "no leaked slots");
}

#[tokio::test]
async fn refused_offers_and_deadlines() {
    let dir = tempfile::tempdir().unwrap();
    let agent = Agent::open(config(dir.path(), 1), Gated::new(0))
        .await
        .unwrap();
    let mut cursor = SessionCursor::default();

    let mut foreign = spec("j1", payload());
    foreign.machine_id = "m2".into();
    assert_eq!(
        rejected(agent.offer(offer(foreign), &mut cursor)),
        Some(RejectCode::WrongMachine)
    );
    let mut other = payload();
    other.platform = if Agent::platform() == "linux/amd64" {
        "linux/arm64".into()
    } else {
        "linux/amd64".into()
    };
    assert_eq!(
        rejected(agent.offer(offer(spec("j1", other)), &mut cursor)),
        Some(RejectCode::WrongPlatform)
    );

    let mut quick = payload();
    quick.limits.timeout_ms = 20;
    agent.offer(offer(spec("j2", quick)), &mut cursor);
    assert!(matches!(
        result_of(&agent, "j2").await,
        JobResult::Failed {
            code: FailureCode::Timeout,
            ..
        }
    ));
}

#[tokio::test]
async fn log_retention_reports_a_gap_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut journal = hoplet_agent::journal::Journal::open(dir.path()).unwrap();
    journal.accept(spec("j1", payload())).unwrap();
    for i in 0..5000 {
        journal.append_log("j1", LogStream::Stdout, &format!("line {i}"));
    }
    drop(journal);
    let journal = hoplet_agent::journal::Journal::open(dir.path()).unwrap();
    let (gap, lines) = journal.log_from("j1", 1, 10);
    assert!(gap);
    assert_eq!(lines[0].seq, 3001);
    let (gap, lines) = journal.log_from("j1", 5000, 10);
    assert!(!gap);
    assert_eq!((lines.len(), lines[0].text.as_str()), (1, "line 4999"));
}
