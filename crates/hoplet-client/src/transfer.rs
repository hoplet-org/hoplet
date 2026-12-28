//! Staged file transfer to a destination server. Every call needs an owner's
//! interactive (device) token; the server binds the session to it.

use std::time::Duration;

use anyhow::Context as _;
use hoplet_api::{
    CommitTransferRequest, CreateTransferRequest, TransferCommit, TransferManifest,
    TransferSession, TransferStatus,
};
use reqwest::{Method, RequestBuilder, Response};

use crate::{Client, ClientError, ClientResult, decode, map_error_response, segment};

/// Scanning, verifying and assembling a large tree takes a while.
const LONG: Duration = Duration::from_secs(30 * 60);
const CHUNK: Duration = Duration::from_secs(2 * 60);

fn base(run: &str) -> String {
    format!("/api/v1/migrations/{}/transfers", segment(run))
}

fn session_path(run: &str, session: &str) -> String {
    format!("{}/{}", base(run), segment(session))
}

impl Client {
    async fn transfer_send(
        &self,
        method: Method,
        path: &str,
        timeout: Duration,
        body: impl FnOnce(RequestBuilder) -> RequestBuilder,
    ) -> ClientResult<Response> {
        let mut request = self
            .http
            .request(method, format!("{}{path}", self.base))
            .timeout(timeout);
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        let response = body(request).send().await.map_err(|error| {
            self.take_tls_mismatch().unwrap_or_else(|| {
                if error.is_connect() || error.is_timeout() {
                    ClientError::network(format!("could not reach {}", self.base))
                } else {
                    error.into()
                }
            })
        })?;
        if response.status().is_success() {
            Ok(response)
        } else {
            Err(map_error_response(response, &self.base, self.token.is_some()).await)
        }
    }

    pub async fn create_transfer(
        &self,
        run: &str,
        project_id: &str,
        tree: &str,
    ) -> ClientResult<TransferSession> {
        let request = CreateTransferRequest {
            project_id: project_id.into(),
            tree: tree.into(),
        };
        self.post(&base(run), Some(&request)).await
    }

    /// Accepts a manifest into the session and lists the chunks to send.
    pub async fn transfer_manifest(
        &self,
        run: &str,
        session: &str,
        manifest: &TransferManifest,
    ) -> ClientResult<TransferStatus> {
        let path = format!("{}/manifest", session_path(run, session));
        let body = serde_json::to_vec(manifest).context("cannot encode the manifest")?;
        if body.len() > hoplet_api::TRANSFER_MAX_MANIFEST_BYTES {
            return Err(ClientError::message("the manifest is too large to send"));
        }
        let response = self
            .transfer_send(Method::PUT, &path, LONG, |r| {
                r.header(reqwest::header::CONTENT_TYPE, "application/json")
                    .body(body)
            })
            .await?;
        decode(response).await
    }

    pub async fn transfer_missing(
        &self,
        run: &str,
        session: &str,
        manifest_id: &str,
    ) -> ClientResult<TransferStatus> {
        let path = format!(
            "{}/missing?manifest_id={}",
            session_path(run, session),
            segment(manifest_id)
        );
        let response = self.transfer_send(Method::GET, &path, LONG, |r| r).await?;
        decode(response).await
    }

    /// Uploads one chunk. Sending it again is harmless.
    pub async fn transfer_chunk(
        &self,
        run: &str,
        session: &str,
        manifest_id: &str,
        hash: &str,
        data: Vec<u8>,
    ) -> ClientResult<()> {
        let path = format!(
            "{}/chunks/{}?manifest_id={}",
            session_path(run, session),
            segment(hash),
            segment(manifest_id)
        );
        self.transfer_send(Method::PUT, &path, CHUNK, |r| {
            r.header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
                .body(data)
        })
        .await
        .map(drop)
    }

    /// Assembles the tree in the destination's private staging only.
    pub async fn commit_transfer(
        &self,
        run: &str,
        session: &str,
        manifest_id: &str,
    ) -> ClientResult<TransferCommit> {
        let path = format!("{}/commit", session_path(run, session));
        let request = CommitTransferRequest {
            manifest_id: manifest_id.into(),
        };
        let response = self
            .transfer_send(Method::POST, &path, LONG, |r| r.json(&request))
            .await?;
        decode(response).await
    }

    /// Ends the session. Staged data is kept, so a new session can resume.
    pub async fn close_transfer(&self, run: &str, session: &str) -> ClientResult<()> {
        self.delete(&session_path(run, session)).await
    }
}
