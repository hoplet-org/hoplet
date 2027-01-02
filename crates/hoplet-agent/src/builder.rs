//! Dockerfile builds in a resource-limited BuildKit container per project,
//! pushed straight to the registry. Build steps never see the engine socket or
//! the registry credential.

use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
};

use async_trait::async_trait;
use base64::Engine;
use hoplet_agent_protocol::*;
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
};

use crate::{
    config::Config,
    runner::{Executor, JobError, LogSink},
    source::{self, Source},
};

const BUILDER_PREFIX: &str = "hoplet-agent-";

pub struct DockerBuilder {
    config: Config,
    source: Arc<dyn Source>,
    /// Serializes builder creation.
    creating: tokio::sync::Mutex<()>,
}

fn build_error(message: impl Into<String>) -> JobError {
    JobError::new(FailureCode::Build, message)
}

/// One builder, and so one cache, per project and resource limit.
pub fn builder_name(project_id: &str, memory_mb: u32, cpu_millis: u32) -> String {
    let project = hex::encode(Sha256::digest(project_id.as_bytes()));
    format!(
        "{BUILDER_PREFIX}{}-{memory_mb}-{cpu_millis}",
        &project[..16]
    )
}

/// `docker buildx build` arguments for a validated job.
pub fn build_args(
    job: &JobSpec,
    builder: &str,
    context: &Path,
    metadata: &Path,
    insecure_registry: bool,
) -> Vec<String> {
    let b = &job.build;
    let mut output = format!(
        "type=image,name={}:{},push=true",
        b.repository,
        job.image_tag()
    );
    if insecure_registry {
        output.push_str(",registry.insecure=true");
    }
    let path = |p: &Path| p.to_string_lossy().into_owned();
    let mut args: Vec<String> = [
        "buildx",
        "build",
        "--builder",
        builder,
        "--platform",
        &b.platform,
        "--progress",
        "plain",
        "--provenance=false",
        "--sbom=false",
        "--output",
        &output,
        "--metadata-file",
        &path(metadata),
        "--file",
        &path(&context.join(&b.dockerfile)),
    ]
    .map(str::to_string)
    .to_vec();
    for (key, value) in &b.build_args {
        args.push("--build-arg".into());
        args.push(format!("{key}={value}"));
    }
    args.push("--".into());
    args.push(path(context));
    args
}

fn is_registry_failure(line: &str) -> bool {
    [
        "failed to push",
        "failed to authorize",
        "unauthorized",
        "insufficient_scope",
        "authorization failed",
    ]
    .iter()
    .any(|needle| line.contains(needle))
}

impl DockerBuilder {
    pub fn new(config: &Config, source: Arc<dyn Source>) -> Self {
        Self {
            config: config.clone(),
            source,
            creating: tokio::sync::Mutex::new(()),
        }
    }

    fn work_dir(&self) -> PathBuf {
        self.config.state_dir.join("work")
    }

    fn docker(&self, docker_config: Option<&Path>) -> Command {
        let mut cmd = Command::new("docker");
        cmd.env("BUILDX_CONFIG", self.config.state_dir.join("buildx"))
            .stdin(Stdio::null())
            .kill_on_drop(true);
        if let Some(dir) = docker_config {
            cmd.env("DOCKER_CONFIG", dir);
        }
        cmd
    }

    async fn output(&self, args: &[&str]) -> Option<String> {
        let out = self.docker(None).args(args).output().await.ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    async fn ensure_builder(
        &self,
        name: &str,
        memory_mb: u32,
        cpu_millis: u32,
    ) -> Result<(), JobError> {
        let _creating = self.creating.lock().await;
        if self.output(&["buildx", "inspect", name]).await.is_some() {
            return Ok(());
        }
        let mut cmd = self.docker(None);
        cmd.args([
            "buildx",
            "create",
            "--name",
            name,
            "--driver",
            "docker-container",
        ])
        .arg("--driver-opt")
        .arg(format!("memory={memory_mb}m"))
        .arg("--driver-opt")
        .arg(format!("memory-swap={memory_mb}m"))
        .args(["--driver-opt", "cpu-period=100000", "--driver-opt"])
        .arg(format!("cpu-quota={}", u64::from(cpu_millis) * 100));
        if let Some(network) = &self.config.builder_network {
            cmd.arg("--driver-opt").arg(format!("network={network}"));
        }
        let out = cmd
            .output()
            .await
            .map_err(|e| build_error(format!("starting container engine: {e}")))?;
        if !out.status.success() {
            return Err(build_error(format!(
                "could not create a builder: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        Ok(())
    }

    /// A private Docker config holding only this job's credential.
    fn credential_dir(
        &self,
        work: &Path,
        repository: &str,
        credential: &RegistryCredential,
    ) -> Result<PathBuf, JobError> {
        if repository.split('/').next() != Some(credential.registry.as_str()) {
            return Err(JobError::new(
                FailureCode::Registry,
                "the credential is for another registry",
            ));
        }
        let dir = work.join("docker");
        let auth = base64::engine::general_purpose::STANDARD
            .encode(format!("{}:{}", credential.username, credential.password));
        let auths = BTreeMap::from([(&credential.registry, BTreeMap::from([("auth", auth)]))]);
        let json = serde_json::json!({ "auths": auths }).to_string();
        crate::journal::create_private_dir(&dir)
            .and_then(|_| crate::journal::atomic_write(&dir.join("config.json"), json.as_bytes()))
            .map_err(|e| build_error(format!("writing the registry credential: {e}")))?;
        Ok(dir)
    }

    fn podman(&self) -> Option<Command> {
        let socket = self.config.runtime.as_ref()?.socket.as_deref()?;
        let path = socket.trim_start_matches("unix://");
        if !path.ends_with("/podman.sock") || !path.starts_with('/') {
            return None;
        }
        let mut cmd = Command::new("podman");
        if let Some(home) = std::env::var_os("HOME") {
            let file = PathBuf::from(home).join(".config/containers/auth.json");
            if file.is_file() {
                cmd.env("REGISTRY_AUTH_FILE", file);
            }
        }
        cmd.args(["--remote", "--url"])
            .arg(format!("unix://{path}"))
            .stdin(Stdio::null())
            .kill_on_drop(true);
        Some(cmd)
    }

    async fn build_podman(
        &self,
        job: &JobSpec,
        context: &Path,
        work: &Path,
        credentials: Option<&Path>,
        log: &LogSink,
    ) -> Result<Artifact, JobError> {
        let b = &job.build;
        let tag = format!("{}:{}", b.repository, job.image_tag());
        let digest_file = work.join("digest");
        let command = || {
            self.podman()
                .ok_or_else(|| build_error("Podman socket unavailable"))
        };
        let mut build = command()?;
        // No shared build cache across projects. Never mount a socket or an auth file.
        build
            .args([
                "build",
                "--no-cache",
                "--layers=false",
                "--force-rm",
                "--pull=always",
            ])
            .arg("--memory")
            .arg(format!(
                "{}m",
                b.limits.memory_mb.min(self.config.max_memory_mb)
            ))
            .arg("--cpu-period=100000")
            .arg("--cpu-quota")
            .arg((u64::from(b.limits.cpu_millis.min(self.config.max_cpu_millis)) * 100).to_string())
            .arg("--platform")
            .arg(&b.platform)
            .arg("--tag")
            .arg(&tag)
            .arg("--file")
            .arg(context.join(&b.dockerfile));
        for (key, value) in &b.build_args {
            build.arg("--build-arg").arg(format!("{key}={value}"));
        }
        build.arg(context);
        self.run_build(build, log).await?;
        let mut push = command()?;
        push.arg("push").arg("--digestfile").arg(&digest_file);
        if let Some(dir) = credentials {
            push.arg("--authfile").arg(dir.join("config.json"));
        }
        if self.config.insecure_registry {
            push.arg("--tls-verify=false");
        }
        push.arg(&tag);
        let result = self.run_build(push, log).await;
        let _ = command()?.args(["image", "rm", &tag]).output().await;
        result?;
        let digest = std::fs::read_to_string(digest_file)
            .unwrap_or_default()
            .trim()
            .to_owned();
        if !is_image_digest(&digest) {
            return Err(JobError::new(
                FailureCode::Registry,
                "Podman did not report a digest",
            ));
        }
        Ok(Artifact {
            repository: b.repository.clone(),
            digest,
            platform: b.platform.clone(),
            source_commit: b.source_commit.clone(),
            job_id: job.job_id.clone(),
        })
    }

    async fn run_build(&self, mut cmd: Command, log: &LogSink) -> Result<(), JobError> {
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| build_error(format!("starting docker: {e}")))?;
        let tail = Mutex::new(VecDeque::new());
        let pump = async |pipe: Box<dyn tokio::io::AsyncRead + Send + Unpin>, stream| {
            let mut reader = BufReader::new(pipe);
            let mut line = Vec::new();
            loop {
                line.clear();
                // Bounded even for output without newlines.
                let mut limited = tokio::io::AsyncReadExt::take(&mut reader, MAX_LOG_LINE as u64);
                if limited.read_until(b'\n', &mut line).await.unwrap_or(0) == 0 {
                    break;
                }
                let text = String::from_utf8_lossy(&line);
                let text = text.trim_end();
                if text.is_empty() {
                    continue;
                }
                log.line(stream, text);
                let mut tail = tail.lock().unwrap_or_else(PoisonError::into_inner);
                tail.push_back(text.to_string());
                if tail.len() > 20 {
                    tail.pop_front();
                }
            }
        };
        let stdout = Box::new(child.stdout.take().expect("piped"));
        let stderr = Box::new(child.stderr.take().expect("piped"));
        let (_, _, status) = tokio::join!(
            pump(stdout, LogStream::Stdout),
            pump(stderr, LogStream::Stderr),
            child.wait()
        );
        let status =
            status.map_err(|e| build_error(format!("waiting for container engine: {e}")))?;
        if status.success() {
            return Ok(());
        }
        let tail = tail.into_inner().unwrap_or_else(PoisonError::into_inner);
        let code = if tail.iter().any(|l| is_registry_failure(l)) {
            FailureCode::Registry
        } else {
            FailureCode::Build
        };
        Err(JobError::new(
            code,
            format!("container build or push failed ({status}). See the build log"),
        ))
    }
}

#[async_trait]
impl Executor for DockerBuilder {
    async fn execute(
        &self,
        job: &JobSpec,
        credential: Option<RegistryCredential>,
        log: &LogSink,
    ) -> Result<Artifact, JobError> {
        let b = &job.build;
        if b.archive_bytes > self.config.max_archive_bytes {
            return Err(JobError::new(
                FailureCode::Source,
                "source archive is over this machine's limit",
            ));
        }
        crate::journal::create_private_dir(&self.work_dir())
            .map_err(|e| build_error(format!("creating the workspace: {e}")))?;
        // Removed when this future finishes or is dropped.
        // Unpacking cannot be aborted, so its thread owns this until it is done.
        let work = tempfile::tempdir_in(self.work_dir())
            .map_err(|e| build_error(format!("creating the workspace: {e}")))?;
        let archive = work.path().join("source.tar.zst");
        let context = work.path().join("src");
        log.line(
            LogStream::Build,
            &format!("Fetching source {}", b.source_commit),
        );
        self.source.fetch(&job.job_id, b, &archive).await?;

        let max_bytes = b.limits.max_source_bytes.min(self.config.max_source_bytes);
        let (from, to) = (archive.clone(), context.clone());
        let work = tokio::task::spawn_blocking(move || {
            std::fs::create_dir(&to)
                .map_err(|e| JobError::new(FailureCode::Source, e.to_string()))?;
            source::unpack(&from, &to, max_bytes)?;
            Ok::<_, JobError>(work)
        })
        .await
        .map_err(|e| build_error(e.to_string()))??;
        if !context.join(&b.dockerfile).is_file() {
            return Err(build_error(format!("no Dockerfile at {}", b.dockerfile)));
        }

        if self.podman().is_some() {
            let credentials = credential
                .map(|c| self.credential_dir(work.path(), &b.repository, &c))
                .transpose()?;
            return self
                .build_podman(job, &context, work.path(), credentials.as_deref(), log)
                .await;
        }
        let memory = b.limits.memory_mb.min(self.config.max_memory_mb);
        let cpu = b.limits.cpu_millis.min(self.config.max_cpu_millis);
        let builder = builder_name(&b.project_id, memory, cpu);
        self.ensure_builder(&builder, memory, cpu).await?;

        let docker_config = credential
            .map(|c| self.credential_dir(work.path(), &b.repository, &c))
            .transpose()?;
        let metadata = work.path().join("metadata.json");
        let mut cmd = self.docker(docker_config.as_deref());
        cmd.args(build_args(
            job,
            &builder,
            &context,
            &metadata,
            self.config.insecure_registry,
        ));
        log.line(
            LogStream::Build,
            &format!("Building on machine {}", self.config.machine_id),
        );
        let built = self.run_build(cmd, log).await;
        let keep = self.config.max_cache_bytes.to_string();
        self.output(&[
            "buildx",
            "prune",
            "--builder",
            &builder,
            "--force",
            "--max-used-space",
            &keep,
        ])
        .await;
        built?;

        let digest = std::fs::read(&metadata)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|m| m["containerimage.digest"].as_str().map(str::to_string))
            .filter(|d| is_image_digest(d))
            .ok_or_else(|| {
                JobError::new(FailureCode::Registry, "the push reported no image digest")
            })?;
        log.line(
            LogStream::Build,
            &format!("Pushed {}@{digest}", b.repository),
        );
        Ok(Artifact {
            repository: b.repository.clone(),
            digest,
            platform: b.platform.clone(),
            source_commit: b.source_commit.clone(),
            job_id: job.job_id.clone(),
        })
    }

    /// Stopping a builder ends any solve a dead agent left running.
    async fn cleanup_orphans(&self) {
        let _ = std::fs::remove_dir_all(self.work_dir());
        if self.podman().is_some() {
            return;
        }
        let Some(names) = self
            .output(&["buildx", "ls", "--format", "{{.Name}}"])
            .await
        else {
            return;
        };
        for name in names.lines().filter(|n| n.starts_with(BUILDER_PREFIX)) {
            self.output(&["buildx", "stop", name.trim_end_matches('*')])
                .await;
        }
    }

    async fn engine(&self) -> Option<String> {
        if let Some(mut podman) = self.podman() {
            let output = podman
                .args(["version", "--format", "{{.Server.Version}}"])
                .output()
                .await
                .ok()?;
            return output
                .status
                .success()
                .then(|| format!("podman {}", String::from_utf8_lossy(&output.stdout).trim()));
        }
        self.output(&["buildx", "version"]).await?;
        let version = self
            .output(&["version", "--format", "{{.Server.Version}}"])
            .await?;
        Some(format!("docker {version}"))
    }
}
