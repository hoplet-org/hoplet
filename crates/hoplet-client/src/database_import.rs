//! Importing an external PostgreSQL dump into a new database.

use std::path::Path;
use std::time::Duration;

use anyhow::Context as _;
use hoplet_api::DatabaseImport;
use reqwest::header;
use tokio_util::io::ReaderStream;

use crate::{Client, ClientError, ClientResult, decode, map_error_response};

/// The server answers after the upload and a restore it allows six hours for.
const TIMEOUT: Duration = Duration::from_secs(12 * 60 * 60);

impl Client {
    /// Uploads a `pg_dump --format=custom` file and waits until it is restored into a
    /// new database called `name`. Sent once: the server finishes a restore even if
    /// this connection drops, so a lost answer does not mean nothing happened.
    pub async fn import_database(
        &self,
        dump: &Path,
        project_id: &str,
        name: &str,
        version: Option<&str>,
        sha256: Option<&str>,
    ) -> ClientResult<DatabaseImport> {
        let opening = || format!("opening {}", dump.display());
        // Checked before opening: opening a pipe would block.
        let meta = tokio::fs::metadata(dump).await.with_context(opening)?;
        if !meta.is_file() {
            return Err(anyhow::anyhow!("{} is not a file", dump.display()).into());
        }
        let file = tokio::fs::File::open(dump).await.with_context(opening)?;

        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query.append_pair("project_id", project_id);
        query.append_pair("name", name);
        if let Some(version) = version {
            query.append_pair("version", version);
        }
        if let Some(sha256) = sha256 {
            query.append_pair("sha256", sha256);
        }

        let mut request = self
            .http
            .post(format!(
                "{}/api/v1/databases/import?{}",
                self.base,
                query.finish()
            ))
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .header(header::CONTENT_LENGTH, meta.len())
            .timeout(TIMEOUT)
            .body(reqwest::Body::wrap_stream(ReaderStream::with_capacity(
                file,
                256 * 1024,
            )));
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        let response = request.send().await.map_err(|error| {
            self.take_tls_mismatch().unwrap_or_else(|| {
                if error.is_connect() {
                    ClientError::network(format!("could not reach {}", self.base))
                } else {
                    ClientError::network(format!(
                        "no answer from {} ({}). The import may still be running or done: \
                         check `hoplet db ls` before trying again",
                        self.base,
                        error.without_url()
                    ))
                }
            })
        })?;
        if response.status().is_success() {
            decode(response).await.map_err(|_| {
                ClientError::message(
                    "the server reported success but the validation results could not be read. Check `hoplet db ls` before trying again",
                )
            })
        } else {
            Err(map_error_response(response, &self.base, self.token.is_some()).await)
        }
    }
}
