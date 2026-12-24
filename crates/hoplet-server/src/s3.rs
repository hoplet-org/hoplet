//! A small client for S3-compatible object storage. `rusty_s3` signs the URLs; this adds
//! retries, resumable downloads, multipart uploads and errors a person can act on.
//!
//! Signed URLs are credentials for as long as they last, so no URL ever reaches an error or a log.

use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, LazyLock},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use bytes::Bytes;
use reqwest::{
    Method, Response, StatusCode,
    dns::{Addrs, Name, Resolve, Resolving},
    header,
};
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle, actions::CreateMultipartUpload};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio_util::io::StreamReader;
use url::Url;

const SIGNATURE_TTL: Duration = Duration::from_secs(15 * 60);
/// Tries per request, with 0.5 s, 1 s and 2 s between them.
const ATTEMPTS: u32 = 4;
/// Files up to this size go up in one request.
const SINGLE_PUT_MAX: u64 = 16 * 1024 * 1024;
/// S3 refuses parts under 5 MiB (except the last) and more than 10,000 of them.
const MIN_PART: u64 = 8 * 1024 * 1024;
const TARGET_PARTS: u64 = 9_000;
/// Listings stop here, so a huge shared bucket cannot exhaust memory.
const MAX_LISTED: usize = 20_000;

/// What went wrong talking to storage.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct S3Error {
    pub message: String,
    pub kind: ErrorKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Unreachable, overloaded or rate limited. Trying again later may work.
    Transient,
    /// The object does not exist.
    NoSuchKey,
    /// The credentials work but may not do this.
    Denied,
    /// Someone has to change something first.
    Permanent,
}

pub type S3Result<T> = std::result::Result<T, S3Error>;

impl S3Error {
    fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind,
        }
    }

    fn from_reqwest(e: reqwest::Error) -> Self {
        let reason = if e.is_timeout() {
            "storage did not answer in time".to_owned()
        } else {
            // The useful part, such as a refused connection or bad certificate, is the last cause.
            let e = e.without_url();
            let mut cause: &dyn std::error::Error = &e;
            while let Some(next) = cause.source() {
                cause = next;
            }
            format!("could not reach storage ({cause})")
        };
        Self::new(ErrorKind::Transient, reason)
    }

    fn from_status(status: StatusCode, body: &str) -> Self {
        let code = tag(body, "Code").unwrap_or_default();
        let retry = status.is_server_error()
            || matches!(
                status,
                StatusCode::TOO_MANY_REQUESTS | StatusCode::REQUEST_TIMEOUT
            )
            || matches!(
                code,
                "SlowDown" | "RequestTimeout" | "InternalError" | "OperationAborted"
            );
        if retry {
            return Self::new(
                ErrorKind::Transient,
                format!("storage is having trouble ({})", describe(status, code)),
            );
        }
        let (kind, message) = match code {
            "NoSuchKey" => (ErrorKind::NoSuchKey, "no such object in the bucket".into()),
            "NoSuchBucket" => (ErrorKind::Permanent, "the bucket does not exist".into()),
            "InvalidAccessKeyId" => (
                ErrorKind::Permanent,
                "storage does not know this access key id".into(),
            ),
            "SignatureDoesNotMatch" => (
                ErrorKind::Permanent,
                "storage rejected the signature. Check the secret access key and region".into(),
            ),
            "RequestTimeTooSkewed" => (
                ErrorKind::Permanent,
                "this server's clock is wrong, so storage rejects its requests".into(),
            ),
            "AuthorizationHeaderMalformed"
            | "AuthorizationQueryParametersError"
            | "PermanentRedirect"
            | "IllegalLocationConstraintException" => (
                ErrorKind::Permanent,
                match tag(body, "Region") {
                    Some(r) if is_plain(r) => {
                        format!("the bucket is in region {r}. Set that region and its endpoint")
                    }
                    _ => "the region or endpoint does not match the bucket".into(),
                },
            ),
            _ if status == StatusCode::FORBIDDEN || status == StatusCode::UNAUTHORIZED => (
                ErrorKind::Denied,
                format!("storage denied access ({})", describe(status, code)),
            ),
            // HEAD answers carry no body, so a bare 404 is a missing object.
            _ if status == StatusCode::NOT_FOUND => {
                (ErrorKind::NoSuchKey, "no such object in the bucket".into())
            }
            _ if status.is_redirection() => (
                ErrorKind::Permanent,
                "storage answered with a redirect. Check the endpoint and region".into(),
            ),
            _ => (
                ErrorKind::Permanent,
                format!("storage refused the request ({})", describe(status, code)),
            ),
        };
        Self::new(kind, message)
    }
}

fn is_plain(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The status plus the error code, when it looks like one. Nothing else the endpoint says is repeated.
fn describe(status: StatusCode, code: &str) -> String {
    if is_plain(code) {
        format!("HTTP {}, {code}", status.as_u16())
    } else {
        format!("HTTP {}", status.as_u16())
    }
}

/// The text of the first `<name>` element in an S3 error document.
fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find('<')? + start;
    Some(xml[start..end].trim())
}

/// Addresses that are this machine or a cloud metadata service. Private networks are fine:
/// a NAS on the LAN is a good place for backups.
fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_broadcast()
                || v4.octets()[0] == 0
                || v4.octets() == [100, 100, 100, 200]
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_forbidden_ip(v4.into());
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                || v6.segments() == [0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254]
        }
    }
}

const FORBIDDEN: &str = "that address is this server itself. Backups need to live somewhere else";

struct StorageResolver;

impl Resolve for StorageResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> =
                tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            if addrs.iter().any(|a| is_forbidden_ip(a.ip())) {
                return Err(std::io::Error::other(FORBIDDEN).into());
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

fn http(allow_local: bool) -> &'static reqwest::Client {
    fn build(allow_local: bool) -> reqwest::Client {
        let mut b = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            // Between reads, so long downloads are fine but stalled ones are not.
            .read_timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("hoplet/", env!("CARGO_PKG_VERSION")));
        if !allow_local {
            // A proxy would resolve the name itself and skip the check.
            b = b.no_proxy().dns_resolver(Arc::new(StorageResolver));
        }
        b.build().expect("building the storage HTTP client")
    }
    static GUARDED: LazyLock<reqwest::Client> = LazyLock::new(|| build(false));
    static OPEN: LazyLock<reqwest::Client> = LazyLock::new(|| build(true));
    if allow_local { &OPEN } else { &GUARDED }
}

/// Clean up and check an endpoint someone typed.
pub fn parse_endpoint(raw: &str, allow_local: bool) -> Result<Url> {
    let raw = raw.trim();
    let with_scheme = if raw.contains("://") {
        raw.to_owned()
    } else {
        format!("https://{raw}")
    };
    let mut url = Url::parse(&with_scheme).context("the endpoint is not a valid URL")?;
    if !matches!(url.scheme(), "http" | "https") {
        bail!("the endpoint must start with https:// or http://");
    }
    if !url.username().is_empty() || url.password().is_some() {
        bail!("leave credentials out of the endpoint");
    }
    if url.path() != "/" {
        bail!(
            "the endpoint must not include a path. Put `{}` in the bucket or folder field",
            url.path().trim_matches('/')
        );
    }
    url.set_query(None);
    url.set_fragment(None);
    let ip: Option<IpAddr> = match url.host() {
        None => bail!("the endpoint needs a host"),
        Some(url::Host::Domain(_)) => None,
        Some(url::Host::Ipv4(ip)) => Some(ip.into()),
        Some(url::Host::Ipv6(ip)) => Some(ip.into()),
    };
    // The resolver never sees literal addresses.
    if !allow_local && ip.is_some_and(is_forbidden_ip) {
        bail!(FORBIDDEN);
    }
    Ok(url)
}

/// The region an endpoint implies, for providers that put it in the host name.
pub fn guess_region(endpoint: &Url) -> String {
    let host = endpoint.host_str().unwrap_or_default();
    let labels: Vec<&str> = host.split('.').collect();
    let region = if host.ends_with(".r2.cloudflarestorage.com") {
        Some("auto")
    } else if host.ends_with(".digitaloceanspaces.com") || host.ends_with(".your-objectstorage.com")
    {
        labels.first().copied()
    } else if let ["s3", region, _, ..] = labels[..]
        && [
            ".amazonaws.com",
            ".backblazeb2.com",
            ".wasabisys.com",
            ".scw.cloud",
        ]
        .iter()
        .any(|d| host.ends_with(d))
        && region != "amazonaws"
        && region != "wasabisys"
    {
        Some(region)
    } else {
        None
    };
    region.unwrap_or("us-east-1").to_owned()
}

fn url_style(endpoint: &Url) -> UrlStyle {
    let host = endpoint.host_str().unwrap_or_default();
    // Everyone else accepts the bucket in the path, which also works with plain IPs.
    if host.ends_with(".aliyuncs.com") || host.ends_with(".myqcloud.com") {
        UrlStyle::VirtualHost
    } else {
        UrlStyle::Path
    }
}

pub struct Object {
    pub key: String,
    pub size: u64,
}

#[derive(Clone)]
pub struct S3 {
    bucket: Bucket,
    credentials: Credentials,
    http: &'static reqwest::Client,
}

impl S3 {
    pub fn new(
        endpoint: &str,
        region: &str,
        bucket: &str,
        access_key_id: &str,
        secret: &str,
        allow_local: bool,
    ) -> Result<Self> {
        let endpoint = parse_endpoint(endpoint, allow_local)?;
        let style = url_style(&endpoint);
        Ok(Self {
            bucket: Bucket::new(endpoint, style, bucket.to_owned(), region.to_owned())
                .context("the endpoint and bucket do not form a valid address")?,
            credentials: Credentials::new(access_key_id, secret),
            http: http(allow_local),
        })
    }

    /// Send a request, retrying trouble that tends to pass. `url` signs afresh for each try.
    async fn send(
        &self,
        method: Method,
        url: impl Fn() -> Url,
        body: Option<Bytes>,
        range_from: Option<u64>,
    ) -> S3Result<Response> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            let mut req = self.http.request(method.clone(), url());
            if let Some(body) = &body {
                // Slow uplinks are normal; a part that takes this long is not.
                req = req.body(body.clone()).timeout(Duration::from_secs(15 * 60));
            }
            if let Some(from) = range_from {
                req = req.header(header::RANGE, format!("bytes={from}-"));
            }
            let err = match req.send().await {
                Ok(res) if res.status().is_success() => return Ok(res),
                Ok(res) => {
                    let status = res.status();
                    S3Error::from_status(status, &error_body(res).await)
                }
                Err(e) => S3Error::from_reqwest(e),
            };
            if err.kind != ErrorKind::Transient || attempt >= ATTEMPTS {
                return Err(err);
            }
            let base = 500u64 << (attempt - 1);
            let jitter = rand::random::<u64>() % (base / 2);
            tokio::time::sleep(Duration::from_millis(base + jitter)).await;
        }
    }

    pub async fn put(&self, key: &str, body: Bytes) -> S3Result<()> {
        let action = self.bucket.put_object(Some(&self.credentials), key);
        self.send(Method::PUT, || action.sign(SIGNATURE_TTL), Some(body), None)
            .await
            .map(drop)
    }

    /// Read a small object whole.
    pub async fn get_small(&self, key: &str, limit: usize) -> S3Result<Vec<u8>> {
        let mut res = self.get_from(key, None).await?;
        let mut out = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(S3Error::from_reqwest)? {
            if out.len() + chunk.len() > limit {
                return Err(S3Error::new(
                    ErrorKind::Permanent,
                    format!("{key} is larger than expected"),
                ));
            }
            out.extend_from_slice(&chunk);
        }
        Ok(out)
    }

    async fn get_from(&self, key: &str, from: Option<u64>) -> S3Result<Response> {
        let action = self.bucket.get_object(Some(&self.credentials), key);
        self.send(Method::GET, || action.sign(SIGNATURE_TTL), None, from)
            .await
    }

    /// Stream an object. A connection that drops half way picks up where it stopped.
    pub async fn get(&self, key: &str) -> S3Result<impl AsyncRead + Send + Unpin + 'static> {
        struct Cursor {
            s3: S3,
            key: String,
            res: Response,
            offset: u64,
            resumes: u32,
        }
        let res = self.get_from(key, None).await?;
        let cursor = Cursor {
            s3: self.clone(),
            key: key.to_owned(),
            res,
            offset: 0,
            resumes: 0,
        };
        let stream = futures_util::stream::try_unfold(cursor, |mut c| async move {
            loop {
                let err = match c.res.chunk().await {
                    Ok(Some(chunk)) => {
                        c.offset += chunk.len() as u64;
                        return Ok(Some((chunk, c)));
                    }
                    Ok(None) => return Ok(None),
                    Err(e) => S3Error::from_reqwest(e),
                };
                c.resumes += 1;
                if c.resumes > 5 {
                    return Err(std::io::Error::other(err));
                }
                let res =
                    c.s3.get_from(&c.key, Some(c.offset))
                        .await
                        .map_err(std::io::Error::other)?;
                if c.offset > 0 && res.status() != StatusCode::PARTIAL_CONTENT {
                    return Err(std::io::Error::other(err));
                }
                c.res = res;
            }
        });
        Ok(StreamReader::new(Box::pin(stream)))
    }

    pub async fn size(&self, key: &str) -> S3Result<u64> {
        let action = self.bucket.head_object(Some(&self.credentials), key);
        let res = self
            .send(Method::HEAD, || action.sign(SIGNATURE_TTL), None, None)
            .await?;
        res.headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| {
                S3Error::new(
                    ErrorKind::Transient,
                    "storage did not say how large the object is",
                )
            })
    }

    /// Delete an object. Deleting one that is already gone succeeds.
    pub async fn delete(&self, key: &str) -> S3Result<()> {
        let action = self.bucket.delete_object(Some(&self.credentials), key);
        match self
            .send(Method::DELETE, || action.sign(SIGNATURE_TTL), None, None)
            .await
        {
            Err(e) if e.kind != ErrorKind::NoSuchKey => Err(e),
            _ => Ok(()),
        }
    }

    pub async fn list(&self, prefix: &str) -> S3Result<Vec<Object>> {
        let mut out = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut action = self.bucket.list_objects_v2(Some(&self.credentials));
            action.with_prefix(prefix);
            if let Some(t) = &token {
                action.with_continuation_token(t.as_str());
            }
            let res = self
                .send(Method::GET, || action.sign(SIGNATURE_TTL), None, None)
                .await?;
            let text = res.text().await.map_err(S3Error::from_reqwest)?;
            let page = rusty_s3::actions::ListObjectsV2::parse_response(&text).map_err(|_| {
                S3Error::new(
                    ErrorKind::Permanent,
                    "the endpoint did not answer like S3 storage. Check the address",
                )
            })?;
            out.extend(page.contents.into_iter().map(|o| Object {
                key: o.key,
                size: o.size.unwrap_or(0),
            }));
            match page.next_continuation_token {
                Some(next) if out.len() < MAX_LISTED => token = Some(next),
                _ => return Ok(out),
            }
        }
    }

    pub async fn abort_upload(&self, key: &str, upload_id: &str) -> S3Result<()> {
        let action = self
            .bucket
            .abort_multipart_upload(Some(&self.credentials), key, upload_id);
        self.send(Method::DELETE, || action.sign(SIGNATURE_TTL), None, None)
            .await
            .map(drop)
    }

    async fn start_upload(&self, key: &str) -> S3Result<String> {
        let action = self
            .bucket
            .create_multipart_upload(Some(&self.credentials), key);
        let res = self
            .send(Method::POST, || action.sign(SIGNATURE_TTL), None, None)
            .await?;
        let text = res.text().await.map_err(S3Error::from_reqwest)?;
        CreateMultipartUpload::parse_response(&text)
            .map(|r| r.upload_id().to_owned())
            .map_err(|_| {
                S3Error::new(
                    ErrorKind::Permanent,
                    "storage did not start a multipart upload",
                )
            })
    }

    async fn upload_parts(
        &self,
        key: &str,
        upload_id: &str,
        first: Bytes,
        part_size: usize,
        reader: &mut (impl AsyncRead + Unpin),
    ) -> std::result::Result<u64, UploadError> {
        let mut etags: Vec<String> = Vec::new();
        let mut total = 0u64;
        let mut part = first;
        while !part.is_empty() {
            let number = u16::try_from(etags.len() + 1)
                .ok()
                .filter(|n| *n <= 10_000)
                .ok_or_else(|| {
                    S3Error::new(ErrorKind::Permanent, "the backup is too large to upload")
                })?;
            let len = part.len();
            let action = self
                .bucket
                .upload_part(Some(&self.credentials), key, number, upload_id);
            let res = self
                .send(Method::PUT, || action.sign(SIGNATURE_TTL), Some(part), None)
                .await?;
            let etag = res
                .headers()
                .get(header::ETAG)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    S3Error::new(ErrorKind::Permanent, "storage did not confirm a part")
                })?;
            etags.push(etag.to_owned());
            total += len as u64;
            part = if len < part_size {
                Bytes::new()
            } else {
                read_up_to(reader, part_size)
                    .await
                    .map_err(UploadError::Source)?
            };
        }
        let action = self.bucket.complete_multipart_upload(
            Some(&self.credentials),
            key,
            upload_id,
            etags.iter().map(String::as_str),
        );
        let url = action.clone();
        let res = self
            .send(
                Method::POST,
                || url.sign(SIGNATURE_TTL),
                Some(action.body().into()),
                None,
            )
            .await?;
        // S3 can report a failure here with status 200.
        let text = res.text().await.map_err(S3Error::from_reqwest)?;
        if text.contains("<Error>") {
            return Err(S3Error::new(
                ErrorKind::Transient,
                "storage could not put the uploaded parts together",
            )
            .into());
        }
        Ok(total)
    }

    /// Upload everything `reader` yields. `estimate` only picks the part size.
    /// `on_multipart` receives the upload id before the first part, so that an interrupted
    /// upload can be aborted later.
    pub async fn upload<F>(
        &self,
        key: &str,
        reader: &mut (impl AsyncRead + Unpin),
        estimate: u64,
        on_multipart: impl FnOnce(String) -> F,
    ) -> std::result::Result<u64, UploadError>
    where
        F: Future<Output = ()>,
    {
        let part_size = if estimate <= SINGLE_PUT_MAX {
            SINGLE_PUT_MAX
        } else {
            (estimate / TARGET_PARTS).max(MIN_PART)
        } as usize;
        let first = read_up_to(reader, part_size)
            .await
            .map_err(UploadError::Source)?;
        let total = if first.len() < part_size {
            let len = first.len() as u64;
            self.put(key, first).await?;
            len
        } else {
            let upload_id = self.start_upload(key).await?;
            on_multipart(upload_id.clone()).await;
            match self
                .upload_parts(key, &upload_id, first, part_size, reader)
                .await
            {
                Ok(total) => total,
                Err(e) => {
                    let _ = self.abort_upload(key, &upload_id).await;
                    return Err(e);
                }
            }
        };
        let stored = self.size(key).await?;
        if stored != total {
            return Err(S3Error::new(
                ErrorKind::Transient,
                format!("storage holds {stored} bytes of a {total} byte upload"),
            )
            .into());
        }
        Ok(total)
    }
}

/// Which side of an upload broke.
#[derive(Debug, thiserror::Error)]
pub enum UploadError {
    #[error(transparent)]
    Storage(#[from] S3Error),
    #[error("{0}")]
    Source(std::io::Error),
}

async fn read_up_to(reader: &mut (impl AsyncRead + Unpin), limit: usize) -> std::io::Result<Bytes> {
    let mut buf = Vec::new();
    reader.take(limit as u64).read_to_end(&mut buf).await?;
    Ok(buf.into())
}

/// The start of an error answer. Endpoints that are not S3 can send anything.
async fn error_body(mut res: Response) -> String {
    let mut out = Vec::new();
    while out.len() < 16 * 1024 {
        match res.chunk().await {
            Ok(Some(chunk)) => out.extend_from_slice(&chunk),
            _ => break,
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_are_cleaned_and_checked() {
        let ok = |s: &str| parse_endpoint(s, false).unwrap().to_string();
        assert_eq!(
            ok("s3.eu-west-1.amazonaws.com"),
            "https://s3.eu-west-1.amazonaws.com/"
        );
        // A NAS on the LAN is fine.
        assert_eq!(ok("http://192.168.1.5:9000/"), "http://192.168.1.5:9000/");
        for bad in [
            "http://127.0.0.1:9000",
            "http://[::1]:9000",
            "http://[::ffff:127.0.0.1]:9000",
            "http://169.254.169.254",
            "http://0.0.0.0",
            "ftp://example.com",
            "https://key:secret@example.com",
            "https://acct.r2.cloudflarestorage.com/my-bucket",
        ] {
            assert!(parse_endpoint(bad, false).is_err(), "{bad}");
        }
        assert!(parse_endpoint("http://127.0.0.1:9000", true).is_ok());
    }

    #[test]
    fn regions_come_from_the_endpoint() {
        for (endpoint, region) in [
            ("s3.eu-west-1.amazonaws.com", "eu-west-1"),
            ("s3.amazonaws.com", "us-east-1"),
            ("abc.r2.cloudflarestorage.com", "auto"),
            ("s3.us-west-004.backblazeb2.com", "us-west-004"),
            ("s3.eu-central-1.wasabisys.com", "eu-central-1"),
            ("s3.wasabisys.com", "us-east-1"),
            ("fra1.digitaloceanspaces.com", "fra1"),
            ("fsn1.your-objectstorage.com", "fsn1"),
            ("http://192.168.1.5:9000", "us-east-1"),
        ] {
            assert_eq!(
                guess_region(&parse_endpoint(endpoint, false).unwrap()),
                region,
                "{endpoint}"
            );
        }
    }

    #[test]
    fn errors_are_sorted_and_never_repeat_the_endpoint() {
        let e = |status: u16, body: &str| {
            S3Error::from_status(StatusCode::from_u16(status).unwrap(), body)
        };
        assert_eq!(e(503, "").kind, ErrorKind::Transient);
        assert_eq!(
            e(400, "<Error><Code>RequestTimeout</Code></Error>").kind,
            ErrorKind::Transient
        );
        assert_eq!(
            e(404, "<Error><Code>NoSuchBucket</Code></Error>").kind,
            ErrorKind::Permanent
        );
        assert_eq!(e(404, "").kind, ErrorKind::NoSuchKey);
        assert_eq!(
            e(403, "<Error><Code>AccessDenied</Code></Error>").kind,
            ErrorKind::Denied
        );
        let leak = e(418, "<Code>internal admin page says hunter2</Code>");
        assert!(!leak.message.contains("hunter2"), "{}", leak.message);
        let region = e(
            400,
            "<Error><Code>AuthorizationHeaderMalformed</Code><Region>eu-west-3</Region></Error>",
        );
        assert!(region.message.contains("eu-west-3"));
    }
}
