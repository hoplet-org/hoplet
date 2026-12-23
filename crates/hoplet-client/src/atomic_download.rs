//! Atomic streaming HTTP response downloads via a sibling temporary file.
//!
//! Writes incoming response chunks to a private temporary file in the same
//! directory as the destination, verifies any known `Content-Length` after EOF,
//! flushes and syncs to disk, and only then atomically renames into place.
//! On any network error, truncation, I/O failure, or future cancellation, the
//! temporary file is removed automatically and any pre-existing file at `dest`
//! remains untouched.

use std::path::Path;

use anyhow::Context as _;
use reqwest::header;
use tokio::io::{AsyncWriteExt, BufWriter};

use crate::error::{ClientError, ClientResult};

const WRITE_BUFFER_BYTES: usize = 256 * 1024;

/// Streams `response` into a sibling temporary file and atomically finalizes it
/// at `dest` once EOF and any known `Content-Length` check pass.
///
/// Invokes `progress(bytes_written, expected_total)` as chunks are written.
pub(crate) async fn save(
    mut response: reqwest::Response,
    dest: &Path,
    mut progress: impl FnMut(u64, Option<u64>),
) -> ClientResult<u64> {
    if dest.file_name().is_none() || dest.is_dir() {
        return Err(ClientError::message(format!(
            "invalid download destination {}",
            dest.display()
        )));
    }

    let parent = match dest.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    if parent != Path::new(".") {
        tokio::fs::create_dir_all(parent)
            .await
            .with_context(|| format!("creating {}", parent.display()))?;
    }

    // Only enforce Content-Length when the response body is not transfer-encoded
    // by a content coding (e.g. gzip) whose wire length differs from decoded bytes.
    let is_encoded = response
        .headers()
        .get(header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| !v.eq_ignore_ascii_case("identity"));
    let expected_len = if is_encoded {
        None
    } else {
        response.content_length().or_else(|| {
            response
                .headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
        })
    };

    let tmp = tempfile::Builder::new()
        .prefix(".hoplet-download-")
        .suffix(".part")
        .tempfile_in(parent)
        .with_context(|| format!("creating temporary file in {}", parent.display()))?;
    let (std_file, temp_path) = tmp.into_parts();
    let mut writer =
        BufWriter::with_capacity(WRITE_BUFFER_BYTES, tokio::fs::File::from_std(std_file));

    let mut total: u64 = 0;
    let mut reported = false;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| ClientError::network(format!("download interrupted: {}", e.without_url())))?
    {
        if chunk.is_empty() {
            continue;
        }
        writer
            .write_all(&chunk)
            .await
            .with_context(|| format!("writing temporary download for {}", dest.display()))?;
        total = total.saturating_add(chunk.len() as u64);
        progress(total, expected_len);
        reported = true;
    }

    if !reported {
        progress(0, expected_len);
    }

    if let Some(expected) = expected_len
        && total != expected
    {
        return Err(ClientError::network(format!(
            "download incomplete: expected {expected} bytes, received {total} bytes"
        )));
    }

    writer
        .flush()
        .await
        .with_context(|| format!("flushing temporary download for {}", dest.display()))?;
    let file = writer.into_inner();
    file.sync_all()
        .await
        .with_context(|| format!("syncing temporary download for {}", dest.display()))?;
    drop(file);

    temp_path.persist(dest).map_err(|e| {
        ClientError::Other(
            anyhow::Error::from(e.error)
                .context(format!("finalizing download at {}", dest.display())),
        )
    })?;

    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Client, ClientOptions};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn list_part_files(dir: &Path) -> Vec<std::ffi::OsString> {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name())
            .filter(|name| name.to_string_lossy().ends_with(".part"))
            .collect()
    }

    async fn spawn_raw_http_server(raw_response: Vec<u8>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = sock.read(&mut buf).await;
            let _ = sock.write_all(&raw_response).await;
            let _ = sock.shutdown().await;
        });
        addr
    }

    #[tokio::test]
    async fn save_writes_atomically_reports_progress_and_cleans_up() {
        let body = b"hello atomic backup payload";
        let resp = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/octet-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        let mut raw = resp.into_bytes();
        raw.extend_from_slice(body);
        let addr = spawn_raw_http_server(raw).await;

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("nested").join("backup.dump");
        let res = reqwest::get(format!("http://{addr}/backup")).await.unwrap();

        let mut events = Vec::new();
        let written = save(res, &dest, |seen, total| events.push((seen, total)))
            .await
            .unwrap();

        assert_eq!(written, body.len() as u64);
        assert_eq!(std::fs::read(&dest).unwrap(), body);
        assert!(!events.is_empty());
        assert_eq!(
            *events.last().unwrap(),
            (body.len() as u64, Some(body.len() as u64))
        );
        assert!(list_part_files(dest.parent().unwrap()).is_empty());
    }

    #[tokio::test]
    async fn interrupted_download_preserves_existing_file_and_cleans_temp() {
        // Advertise 500 bytes, send only 12, then close the connection.
        let raw = b"HTTP/1.1 200 OK\r\ncontent-type: application/octet-stream\r\ncontent-length: 500\r\nconnection: close\r\n\r\npartial-data".to_vec();
        let addr = spawn_raw_http_server(raw).await;

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("existing.dump");
        std::fs::write(&dest, b"ORIGINAL_GOOD_BACKUP").unwrap();

        let client = Client::build(ClientOptions::new(format!("http://{addr}"))).unwrap();
        let err = client
            .download("/api/v1/backups/b1/download", Some(&dest))
            .await
            .unwrap_err();
        assert!(
            matches!(err, ClientError::Network(_)),
            "expected network error on truncated download, got {err:?}"
        );
        assert_eq!(
            std::fs::read(&dest).unwrap(),
            b"ORIGINAL_GOOD_BACKUP",
            "existing destination file must not be truncated or overwritten on failure"
        );
        assert!(
            list_part_files(dir.path()).is_empty(),
            "temporary sibling file must be removed on failure"
        );
    }

    #[tokio::test]
    async fn interrupted_download_leaves_absent_destination_absent() {
        let raw = b"HTTP/1.1 200 OK\r\ncontent-type: application/octet-stream\r\ncontent-length: 256\r\nconnection: close\r\n\r\nshort".to_vec();
        let addr = spawn_raw_http_server(raw).await;

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("new-backup.rdb");
        assert!(!dest.exists());

        let client = Client::build(ClientOptions::new(format!("http://{addr}"))).unwrap();
        let err = client
            .download("/api/v1/backups/b2/download", Some(&dest))
            .await
            .unwrap_err();
        assert!(matches!(err, ClientError::Network(_)));
        assert!(!dest.exists(), "failed download must not create final path");
        assert!(list_part_files(dir.path()).is_empty());
    }

    #[tokio::test]
    async fn chunked_download_succeeds_and_truncated_chunked_preserves_existing() {
        // 1. Valid chunked transfer without Content-Length replaces existing file.
        let ok_raw = b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n".to_vec();
        let ok_addr = spawn_raw_http_server(ok_raw).await;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("chunked.sql");
        std::fs::write(&dest, b"OLD_SQL").unwrap();

        let res = reqwest::get(format!("http://{ok_addr}/ok")).await.unwrap();
        let mut saw_none_total = false;
        let written = save(res, &dest, |_, total| {
            if total.is_none() {
                saw_none_total = true;
            }
        })
        .await
        .unwrap();
        assert_eq!(written, 11);
        assert!(saw_none_total);
        assert_eq!(std::fs::read(&dest).unwrap(), b"hello world");
        assert!(list_part_files(dir.path()).is_empty());

        // 2. Truncated chunked transfer (no terminating 0 chunk) preserves existing file.
        let bad_raw = b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n5\r\nbroke\r\n".to_vec();
        let bad_addr = spawn_raw_http_server(bad_raw).await;
        let res = reqwest::get(format!("http://{bad_addr}/bad"))
            .await
            .unwrap();
        let err = save(res, &dest, |_, _| {}).await.unwrap_err();
        assert!(matches!(err, ClientError::Network(_)));
        assert_eq!(std::fs::read(&dest).unwrap(), b"hello world");
        assert!(list_part_files(dir.path()).is_empty());
    }

    #[tokio::test]
    async fn save_handles_zero_length_and_rejects_directory_dest() {
        let dir = tempfile::tempdir().unwrap();

        let empty_raw =
            b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_vec();
        let addr = spawn_raw_http_server(empty_raw).await;
        let dest = dir.path().join("empty.bin");
        let res = reqwest::get(format!("http://{addr}/empty")).await.unwrap();
        let mut events = Vec::new();
        let written = save(res, &dest, |seen, total| events.push((seen, total)))
            .await
            .unwrap();
        assert_eq!(written, 0);
        assert_eq!(std::fs::read(&dest).unwrap(), b"");
        assert_eq!(events, vec![(0, Some(0))]);

        let raw = b"HTTP/1.1 200 OK\r\ncontent-length: 3\r\nconnection: close\r\n\r\nabc".to_vec();
        let addr2 = spawn_raw_http_server(raw).await;
        let res2 = reqwest::get(format!("http://{addr2}/dir")).await.unwrap();
        let err = save(res2, dir.path(), |_, _| {}).await.unwrap_err();
        assert!(matches!(err, ClientError::Other(_)));
        assert!(list_part_files(dir.path()).is_empty());
    }
}
