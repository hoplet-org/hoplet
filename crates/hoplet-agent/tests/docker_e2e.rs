//! Real BuildKit build and push to a disposable registry.
//!
//! `HOPLET_AGENT_E2E=localhost:5000 cargo test -p hoplet-agent --test docker_e2e -- --ignored`
//! with a throwaway registry listening there. Needs Docker with buildx. Set
//! `HOPLET_AGENT_E2E_AUTH=user:password` if it requires basic auth.
mod common;

use std::{path::Path, sync::Arc};

use async_trait::async_trait;
use common::*;
use hoplet_agent::{
    builder::{DockerBuilder, builder_name},
    runner::{Agent, JobError, SessionCursor},
    source::Source,
};
use hoplet_agent_protocol::*;
use sha2::{Digest, Sha256};

struct Fixed(Vec<u8>);

#[async_trait]
impl Source for Fixed {
    async fn fetch(&self, _: &str, _: &BuildPayload, dest: &Path) -> Result<(), JobError> {
        std::fs::write(dest, &self.0).unwrap();
        Ok(())
    }
}

fn source(dockerfile: &str) -> Vec<u8> {
    let mut header = tar::Header::new_gnu();
    header.set_size(dockerfile.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    let mut tar = tar::Builder::new(Vec::new());
    tar.append_data(&mut header, "Dockerfile", dockerfile.as_bytes())
        .unwrap();
    zstd::encode_all(tar.into_inner().unwrap().as_slice(), 1).unwrap()
}

#[tokio::test]
#[ignore = "needs Docker and a disposable registry; set HOPLET_AGENT_E2E"]
async fn machines_remote_build() {
    let registry = std::env::var("HOPLET_AGENT_E2E").expect("registry host:port");
    let dir = tempfile::tempdir().unwrap();
    let mut config = config(dir.path(), 1);
    config.builder_network = Some("host".into());
    config.insecure_registry = true;
    let auth = std::env::var("HOPLET_AGENT_E2E_AUTH").ok();
    let credential = |password: Option<&str>| {
        auth.as_deref().map(|a| {
            let (user, real) = a.split_once(':').expect("user:password");
            RegistryCredential {
                registry: registry.clone(),
                username: user.into(),
                password: password.unwrap_or(real).into(),
            }
        })
    };

    let mut names = Vec::new();
    let ok = "FROM busybox:1.37\nRUN test ! -e /var/run/docker.sock\n";
    let mut cases = vec![
        ("ok", ok, None, None),
        (
            "bad",
            "FROM busybox:1.37\nRUN false\n",
            None,
            Some(FailureCode::Build),
        ),
    ];
    if auth.is_some() {
        cases.push(("denied", ok, Some("expired"), Some(FailureCode::Registry)));
    }
    for (job_id, dockerfile, password, failure) in cases {
        let bytes = source(dockerfile);
        let mut build = payload();
        build.project_id = "e2e".into();
        build.repository = format!("{registry}/e2e/web");
        build.archive_bytes = bytes.len() as u64;
        build.archive_sha256 = hex::encode(Sha256::digest(&bytes));
        names.push(builder_name("e2e", 512, 1000));
        let builder = Arc::new(DockerBuilder::new(&config, Arc::new(Fixed(bytes))));
        let agent = Agent::open(config.clone(), builder).await.unwrap();
        let mut request = offer(spec(job_id, build));
        request.credential = credential(password);
        agent.offer(request, &mut SessionCursor::default());
        let result = loop {
            let done = agent
                .pending(&mut SessionCursor::default())
                .into_iter()
                .find_map(|f| match f {
                    AgentFrame::Result {
                        job_id: id, result, ..
                    } if id == job_id => Some(result),
                    _ => None,
                });
            if let Some(result) = done {
                break result;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        };
        for frame in agent.pending(&mut SessionCursor::default()) {
            if let AgentFrame::Progress { lines, .. } = frame {
                for line in lines {
                    eprintln!("{}", line.text);
                }
            }
        }
        match (result, failure) {
            (JobResult::Succeeded { artifact }, None) => {
                // The digest the agent reports is the one the registry serves.
                let url = format!("http://{registry}/v2/e2e/web/manifests/ok-a1");
                let mut head = reqwest::Client::new().head(url);
                if let Some(c) = credential(None) {
                    head = head.basic_auth(c.username, Some(c.password));
                }
                let head = head
                    .header(
                        "accept",
                        "application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json",
                    )
                    .send()
                    .await
                    .unwrap();
                assert_eq!(
                    head.headers()["docker-content-digest"],
                    artifact.digest.as_str()
                );
            }
            (JobResult::Failed { code, .. }, Some(expected)) => assert_eq!(code, expected),
            (other, _) => panic!("{job_id}: {other:?}"),
        }
    }
    let container = format!("buildx_buildkit_{}0", names[0]);
    let docker = |args: &[&str]| {
        let out = std::process::Command::new("docker")
            .args(args)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let limits = docker(&[
        "inspect",
        "--format",
        "{{.HostConfig.Memory}} {{.HostConfig.CpuQuota}}",
        &container,
    ]);
    assert_eq!(limits.trim(), "536870912 100000");

    // Cancel stops the running step, not just the client.
    let bytes = source("FROM busybox:1.37\nRUN sleep 297\n");
    let mut build = payload();
    build.project_id = "e2e".into();
    build.repository = format!("{registry}/e2e/web");
    build.archive_bytes = bytes.len() as u64;
    build.archive_sha256 = hex::encode(Sha256::digest(&bytes));
    let builder = Arc::new(DockerBuilder::new(&config, Arc::new(Fixed(bytes))));
    let agent = Agent::open(config.clone(), builder).await.unwrap();
    let mut request = offer(spec("slow", build));
    request.credential = credential(None);
    agent.offer(request, &mut SessionCursor::default());
    let wait_for = async |running: bool| {
        for _ in 0..150 {
            if docker(&["top", &container]).contains("sleep 297") == running {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        panic!("build step running should be {running}");
    };
    wait_for(true).await;
    agent.cancel("slow");
    wait_for(false).await;
    assert_eq!(result_of(&agent, "slow").await, JobResult::Canceled);

    let _ = std::process::Command::new("docker")
        .env("BUILDX_CONFIG", dir.path().join("buildx"))
        .args(["buildx", "rm", "--force", &names[0]])
        .status();
}
