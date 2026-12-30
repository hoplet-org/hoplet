//! HTTP routes for local folder/binary deploys (`hoplet up`):
//! - Content-addressed blob cache check & zstd streaming uploads
//! - Local OCI image deploy (reassemble from cached+uploaded layers -> `Runtime::load_image`)
//! - Remote delta source deploy (materialize context -> build Dockerfile/Containerfile/Railpack)
//! - Direct Linux binary deploy (zero-Dockerfile scratch/distroless wrap)

use std::io::Read;

use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode, header},
    routing::{post, put},
};
use bytes::Bytes;
use futures_util::StreamExt;
use hoplet_api::{
    BinaryDeployRequest, CheckBlobsRequest, CheckBlobsResponse, Deployment, ErrorBody,
    LocalImageDeployRequest, LocalSourceDeployRequest, StoredBlob, StoredBlobBatch,
};
use tokio::sync::mpsc;
use tower_http::limit::RequestBodyLimitLayer;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{Auth, Developer},
    deploy::validate_relative_path,
    error::{ApiError, ApiResult},
    routes::apps::{load_app, require_app, start_deployment_with, start_deployment_with_logs},
    runtime::{LogMsg, LogSink, Runtime},
    state::{AppState, new_id, now},
    uploads::{self, MAX_BLOB_BYTES},
};

const MAX_UPLOAD_BODY_BYTES: usize = 512 * 1024 * 1024;

/// JSON endpoints for `hoplet up` (covered by the standard 2 MiB JSON limit).
pub fn json_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(check_blobs))
        .routes(routes!(deploy_local_image))
        .routes(routes!(deploy_local_source))
        .routes(routes!(deploy_binary))
}

/// Large streaming upload endpoints (up to 512 MiB compressed body).
pub fn streaming_router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/uploads/blobs/{sha256}", put(upload_blob))
        .route("/api/v1/uploads/blobs/batch", post(upload_blob_batch))
        .layer(DefaultBodyLimit::max(MAX_UPLOAD_BODY_BYTES))
        .layer(RequestBodyLimitLayer::new(MAX_UPLOAD_BODY_BYTES))
}

/// Check which SHA-256 content blobs are already cached on the server.
#[utoipa::path(
    post,
    path = "/api/v1/uploads/blobs/check",
    tag = "uploads",
    request_body = CheckBlobsRequest,
    responses((status = 200, body = CheckBlobsResponse), (status = 422, body = ErrorBody))
)]
async fn check_blobs(
    State(state): State<AppState>,
    _auth: Auth<Developer>,
    Json(req): Json<CheckBlobsRequest>,
) -> ApiResult<Json<CheckBlobsResponse>> {
    if req.hashes.len() > uploads::MAX_CONTEXT_FILES {
        return Err(ApiError::validation("too many hashes in one check request"));
    }
    let data_dir = state.config.data_dir.clone();
    let hashes = req.hashes;
    let (present, missing) =
        tokio::task::spawn_blocking(move || uploads::check_blobs(&data_dir, &hashes))
            .await
            .map_err(|e| ApiError::Internal(e.into()))?
            .map_err(|e| ApiError::validation(format!("{e:#}")))?;
    Ok(Json(CheckBlobsResponse { present, missing }))
}

async fn require_upload_space(state: &AppState) -> ApiResult<()> {
    crate::deploy::ensure_disk_space(state)
        .await
        .map_err(|e| ApiError::Unavailable(e.to_string()))
}

/// Stream a single blob (optionally `zstd`-compressed via `Content-Type: application/zstd`
/// or `Content-Encoding: zstd`) into the server's content-addressed blob cache.
async fn upload_blob(
    State(state): State<AppState>,
    _auth: Auth<Developer>,
    Path(sha256): Path<String>,
    headers: HeaderMap,
    body: Body,
) -> ApiResult<(StatusCode, Json<StoredBlob>)> {
    uploads::validate_sha256(&sha256).map_err(|e| ApiError::validation(format!("{e:#}")))?;
    require_upload_space(&state).await?;
    let is_zstd = is_zstd_request(&headers);

    let data_dir = state.config.data_dir.clone();
    let sha_clone = sha256.clone();
    let size = stream_body_into_blocking(body, MAX_BLOB_BYTES, move |reader| {
        uploads::store_blob_from_reader(&data_dir, &sha_clone, reader, is_zstd)
    })
    .await?;

    Ok((StatusCode::CREATED, Json(StoredBlob { sha256, size })))
}

/// Stream a `zstd`-compressed delta tarball whose entries are named `<sha256>`.
async fn upload_blob_batch(
    State(state): State<AppState>,
    _auth: Auth<Developer>,
    body: Body,
) -> ApiResult<(StatusCode, Json<StoredBlobBatch>)> {
    require_upload_space(&state).await?;
    let data_dir = state.config.data_dir.clone();
    let (stored, bytes) =
        stream_body_into_blocking(body, uploads::MAX_BATCH_BYTES, move |reader| {
            uploads::store_blob_batch_zstd(&data_dir, reader)
        })
        .await?;

    Ok((StatusCode::CREATED, Json(StoredBlobBatch { stored, bytes })))
}

/// Resolves the loaded image tag and ID across the requested `image_ref`,
/// engine-normalized prefixes (`localhost/`, `docker.io/`), and any `RepoTags`
/// declared inside the uploaded archive's `manifest.json`.
async fn resolve_loaded_image(
    runtime: &dyn Runtime,
    image_ref: &str,
    manifest_tags: &[String],
) -> ApiResult<Option<(String, String)>> {
    let mut candidates: Vec<String> = Vec::with_capacity(3 + manifest_tags.len());
    let mut push_unique = |cand: String| {
        if !cand.is_empty() && !candidates.iter().any(|c| c == &cand) {
            candidates.push(cand);
        }
    };
    push_unique(image_ref.to_owned());
    if !image_ref.starts_with("localhost/") {
        push_unique(format!("localhost/{image_ref}"));
    }
    if !image_ref.starts_with("docker.io/") {
        push_unique(format!("docker.io/{image_ref}"));
    }
    for t in manifest_tags {
        push_unique(t.clone());
    }

    for candidate in candidates {
        if let Some(id) = runtime
            .image_id(&candidate)
            .await
            .map_err(|e| ApiError::Unavailable(format!("inspecting loaded image: {e:#}")))?
        {
            return Ok(Some((candidate, id)));
        }
    }
    Ok(None)
}

fn spawn_log_collector(
    mut rx: mpsc::Receiver<LogMsg>,
) -> tokio::task::JoinHandle<Vec<(String, String)>> {
    tokio::spawn(async move {
        let mut lines = Vec::new();
        while let Some(msg) = rx.recv().await {
            if lines.len() < 512 {
                lines.push((msg.stream.to_owned(), msg.line));
            }
        }
        lines
    })
}

fn format_error_with_logs(prefix: &str, err: anyhow::Error, logs: &[(String, String)]) -> String {
    let tail: Vec<&str> = logs
        .iter()
        .rev()
        .take(6)
        .map(|(_, line)| line.as_str())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if tail.is_empty() {
        format!("{prefix}: {err:#}")
    } else {
        format!("{prefix}: {err:#}\n{}", tail.join("\n"))
    }
}

/// Deploy a locally built OCI/Docker image by reassembling cached + uploaded layers,
/// loading it into the server's container engine, and triggering a zero-downtime swap.
#[utoipa::path(
    post,
    path = "/api/v1/apps/{id}/deploy/local-image",
    tag = "uploads",
    params(("id" = String, Path)),
    request_body = LocalImageDeployRequest,
    responses(
        (status = 202, body = Deployment),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
async fn deploy_local_image(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
    Json(req): Json<LocalImageDeployRequest>,
) -> ApiResult<(StatusCode, Json<Deployment>)> {
    require_app(&state, &auth.org_id, &id).await?;
    require_upload_space(&state).await?;
    let image_ref = req.image_ref.trim();
    if image_ref.is_empty() || image_ref.len() > 255 {
        return Err(ApiError::validation("image_ref is required"));
    }

    let (tx, rx) = mpsc::channel(128);
    let collector = spawn_log_collector(rx);
    let log = LogSink::new(tx);
    let loaded = uploads::load_reassembled_image(
        &state.config.data_dir,
        state.runtime.as_ref(),
        &req.entries,
        &log,
    )
    .await;
    drop(log);
    let captured_logs = collector.await.unwrap_or_default();
    let manifest_tags = loaded.map_err(|e| {
        ApiError::validation(format_error_with_logs(
            "loading uploaded image",
            e,
            &captured_logs,
        ))
    })?;

    let (resolved_ref, resolved_id) =
        resolve_loaded_image(state.runtime.as_ref(), image_ref, &manifest_tags)
            .await?
            .ok_or_else(|| {
                ApiError::validation(format!(
                    "loaded image `{image_ref}` was not found in the container engine after load"
                ))
            })?;

    let msg = req
        .label
        .as_deref()
        .map(|l| format!("Local image deploy ({l})"))
        .unwrap_or_else(|| "Local image deploy".into());
    let initial_logs: Vec<(&str, &str)> = captured_logs
        .iter()
        .map(|(s, l)| (s.as_str(), l.as_str()))
        .collect();
    let dep = start_deployment_with_logs(
        &state,
        &auth,
        &id,
        "local",
        Some(&resolved_ref),
        Some(&resolved_id),
        None,
        Some(&msg),
        &initial_logs,
    )
    .await?;
    auth.audit(&state, "app.deploy.local_image", Some(&id), Some(&dep.id))
        .await?;
    Ok((StatusCode::ACCEPTED, Json(dep)))
}

/// Materialize a local project directory from uploaded blobs and queue a remote build.
#[utoipa::path(
    post,
    path = "/api/v1/apps/{id}/deploy/local-source",
    tag = "uploads",
    params(("id" = String, Path)),
    request_body = LocalSourceDeployRequest,
    responses(
        (status = 202, body = Deployment),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
async fn deploy_local_source(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
    Json(req): Json<LocalSourceDeployRequest>,
) -> ApiResult<(StatusCode, Json<Deployment>)> {
    require_app(&state, &auth.org_id, &id).await?;
    require_upload_space(&state).await?;
    let validated_df = req
        .dockerfile
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(df) = validated_df.as_deref() {
        validate_relative_path(df).map_err(ApiError::validation)?;
    }

    // Validate and materialize all blobs BEFORE mutating any app columns.
    let staging_id = new_id();
    let data_dir = state.config.data_dir.clone();
    let files = req.files;
    let staged = tokio::task::spawn_blocking(move || {
        uploads::materialize_context(&data_dir, &staging_id, &files)
    })
    .await
    .map_err(|e| ApiError::Internal(e.into()))?
    .map_err(|e| ApiError::validation(format!("{e:#}")))?;

    if let Some(df) = validated_df.as_deref() {
        if let Err(e) = sqlx::query(
            "UPDATE apps SET dockerfile_path = ?, updated_at = ? WHERE id = ? AND org_id = ?",
        )
        .bind(df)
        .bind(now())
        .bind(&id)
        .bind(&auth.org_id)
        .execute(&state.db)
        .await
        {
            uploads::remove_context(&state.config.data_dir, &staged).await;
            return Err(e.into());
        }
    }

    let staged_str = staged.to_string_lossy().into_owned();
    let msg = req
        .label
        .as_deref()
        .map(|l| format!("Local source deploy ({l})"))
        .unwrap_or_else(|| "Local source deploy".into());
    let dep = match start_deployment_with(
        &state,
        &auth,
        &id,
        "local",
        None,
        None,
        Some(&staged_str),
        Some(&msg),
    )
    .await
    {
        Ok(d) => d,
        Err(e) => {
            uploads::remove_context(&state.config.data_dir, &staged).await;
            return Err(e);
        }
    };
    auth.audit(&state, "app.deploy.local_source", Some(&id), Some(&dep.id))
        .await?;
    Ok((StatusCode::ACCEPTED, Json(dep)))
}

/// Wrap an uploaded Linux ELF binary in a minimal `scratch` or `distroless` OCI image
/// and queue a zero-downtime deployment — zero Dockerfile required.
#[utoipa::path(
    post,
    path = "/api/v1/apps/{id}/deploy/binary",
    tag = "uploads",
    params(("id" = String, Path)),
    request_body = BinaryDeployRequest,
    responses(
        (status = 202, body = Deployment),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody),
        (status = 422, body = ErrorBody),
        (status = 503, body = ErrorBody)
    )
)]
async fn deploy_binary(
    State(state): State<AppState>,
    auth: Auth<Developer>,
    Path(id): Path<String>,
    Json(req): Json<BinaryDeployRequest>,
) -> ApiResult<(StatusCode, Json<Deployment>)> {
    let app = load_app(&state, &auth.org_id, &id).await?;
    uploads::validate_sha256(&req.sha256).map_err(|e| ApiError::validation(format!("{e:#}")))?;
    let base_image = req
        .base_image
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(base) = base_image {
        let valid = base.len() <= 255
            && base
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-/:@".contains(c));
        if !valid {
            return Err(ApiError::validation("invalid base_image reference"));
        }
    }
    let port = match req.port {
        Some(0) => return Err(ApiError::validation("port must be between 1 and 65535")),
        Some(p) => p,
        None => app.port,
    };

    // Validate blob presence, ELF header, and server CPU architecture BEFORE mutating DB or wrapping.
    {
        let data_dir = state.config.data_dir.clone();
        let sha = req.sha256.clone();
        tokio::task::spawn_blocking(move || uploads::inspect_binary_blob(&data_dir, &sha))
            .await
            .map_err(|e| ApiError::Internal(e.into()))?
            .map_err(|e| ApiError::validation(format!("{e:#}")))?;
    }

    require_upload_space(&state).await?;
    let tag = format!("hoplet/{}:bin-{}", app.slug, &req.sha256[..12]);
    let (tx, rx) = mpsc::channel(128);
    let collector = spawn_log_collector(rx);
    let log = LogSink::new(tx);
    let elf = uploads::wrap_binary_into_image(
        &state.config.data_dir,
        state.runtime.as_ref(),
        &app.id,
        &req.sha256,
        &tag,
        port,
        &req.args,
        base_image,
        &log,
    )
    .await;
    drop(log);
    let captured_logs = collector.await.unwrap_or_default();
    let elf = elf.map_err(|e| {
        ApiError::validation(format_error_with_logs(
            "wrapping binary image",
            e,
            &captured_logs,
        ))
    })?;

    let (resolved_tag, resolved_id) = resolve_loaded_image(state.runtime.as_ref(), &tag, &[])
        .await?
        .ok_or_else(|| {
            ApiError::validation(format!(
                "wrapped binary image `{tag}` was not found in the container engine"
            ))
        })?;

    if let Some(p) = req.port {
        sqlx::query("UPDATE apps SET port = ?, updated_at = ? WHERE id = ? AND org_id = ?")
            .bind(i64::from(p))
            .bind(now())
            .bind(&id)
            .bind(&auth.org_id)
            .execute(&state.db)
            .await?;
    }

    let base_label = base_image.unwrap_or(if elf.is_static {
        "scratch"
    } else {
        "distroless"
    });
    let msg = format!(
        "Direct binary deploy: {} (linux/{}, {})",
        req.filename, elf.arch, base_label
    );
    let initial_logs: Vec<(&str, &str)> = captured_logs
        .iter()
        .map(|(s, l)| (s.as_str(), l.as_str()))
        .collect();
    let dep = start_deployment_with_logs(
        &state,
        &auth,
        &id,
        "local",
        Some(&resolved_tag),
        Some(&resolved_id),
        None,
        Some(&msg),
        &initial_logs,
    )
    .await?;
    auth.audit(&state, "app.deploy.binary", Some(&id), Some(&req.filename))
        .await?;
    Ok((StatusCode::ACCEPTED, Json(dep)))
}

fn is_zstd_request(headers: &HeaderMap) -> bool {
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let ce = headers
        .get(header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    ct.contains("zstd") || ce.eq_ignore_ascii_case("zstd")
}

/// Bridges an async HTTP body stream directly into a blocking `std::io::Read` consumer
/// without writing an intermediate temp file or blocking the Tokio reactor.
struct ChannelReader {
    rx: mpsc::Receiver<std::io::Result<Bytes>>,
    current: Bytes,
    pos: usize,
}

impl Read for ChannelReader {
    fn read(&mut self, dst: &mut [u8]) -> std::io::Result<usize> {
        while self.pos >= self.current.len() {
            match self.rx.blocking_recv() {
                Some(Ok(chunk)) => {
                    self.current = chunk;
                    self.pos = 0;
                }
                Some(Err(err)) => return Err(err),
                None => return Ok(0),
            }
        }
        let avail = &self.current[self.pos..];
        let n = avail.len().min(dst.len());
        dst[..n].copy_from_slice(&avail[..n]);
        self.pos += n;
        Ok(n)
    }
}

async fn stream_body_into_blocking<T, F>(body: Body, max_bytes: u64, consumer: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce(ChannelReader) -> anyhow::Result<T> + Send + 'static,
{
    let (tx, rx) = mpsc::channel::<std::io::Result<Bytes>>(16);
    let worker = tokio::task::spawn_blocking(move || {
        consumer(ChannelReader {
            rx,
            current: Bytes::new(),
            pos: 0,
        })
    });

    let mut stream = body.into_data_stream();
    let mut written = 0u64;
    let mut body_err: Option<ApiError> = None;
    while let Some(chunk) = stream.next().await {
        let bytes = match chunk {
            Ok(b) => b,
            Err(e) => {
                let msg = format!("reading upload body: {e}");
                let _ = tx
                    .send(Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        msg.clone(),
                    )))
                    .await;
                body_err = Some(ApiError::validation(msg));
                break;
            }
        };
        written = written.saturating_add(bytes.len() as u64);
        if written > max_bytes {
            let msg = format!("upload exceeds limit of {} MiB", max_bytes / (1024 * 1024));
            let _ = tx
                .send(Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    msg.clone(),
                )))
                .await;
            body_err = Some(ApiError::validation(msg));
            break;
        }
        if tx.send(Ok(bytes)).await.is_err() {
            // Consumer returned early (e.g. blob already cached or checksum/format error).
            break;
        }
    }
    drop(tx);

    let res = worker.await.map_err(|e| ApiError::Internal(e.into()))?;
    if let Some(err) = body_err {
        return Err(err);
    }
    res.map_err(|e| ApiError::validation(format!("{e:#}")))
}
