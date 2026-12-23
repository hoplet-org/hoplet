//! `hoplet audit [--limit N] [--action A] [--actor U] [--search Q] [--since T] [--until T] [--before CURSOR]`.

use clap::Args;
use hoplet_api::AuditQuery;

use crate::api::Client;
use crate::error::CliResult;
use crate::output::{OutputOpts, print_names, print_structured, relative_time, table};

const DEFAULT_AUDIT_LIMIT: usize = 200;
const MAX_PAGE_SIZE: usize = 200;

#[derive(Args)]
pub struct AuditArgs {
    /// Maximum number of matching entries to show (paginates automatically past 200).
    #[arg(long)]
    pub limit: Option<usize>,
    /// Filter by action prefix/substring (case-insensitive).
    #[arg(long)]
    pub action: Option<String>,
    /// Filter by actor substring (case-insensitive).
    #[arg(long)]
    pub actor: Option<String>,
    /// Search across action, actor, target, detail, and IP (case-insensitive).
    #[arg(long, short = 'q')]
    pub search: Option<String>,
    /// Show entries at or after this time (YYYY-MM-DD, RFC 3339, or duration like 24h, 7d).
    #[arg(long)]
    pub since: Option<String>,
    /// Show entries at or before this time (YYYY-MM-DD or RFC 3339).
    #[arg(long)]
    pub until: Option<String>,
    /// Continue from an earlier pagination cursor or audit entry ID.
    #[arg(long)]
    pub before: Option<String>,
}

pub async fn run(api: &Client, args: AuditArgs, out: OutputOpts) -> CliResult<()> {
    let target_limit = args.limit.unwrap_or(DEFAULT_AUDIT_LIMIT);
    let mut entries = Vec::new();
    let mut cursor = args.before.clone();
    let mut last_cursor = None;
    while entries.len() < target_limit {
        let remaining = target_limit - entries.len();
        let page = api
            .query_audit(&AuditQuery {
                limit: Some(remaining.min(MAX_PAGE_SIZE) as u32),
                before: cursor.clone(),
                q: args.search.clone(),
                action: args.action.clone(),
                actor: args.actor.clone(),
                since: args.since.clone(),
                until: args.until.clone(),
            })
            .await?;
        if page.legacy_window {
            eprintln!("This server only supports searching the latest 200 events.");
        }
        let count = page.entries.len();
        entries.extend(page.entries.into_iter().take(remaining));
        last_cursor = page
            .next_cursor
            .filter(|c| page.has_more && Some(c) != cursor.as_ref());
        if last_cursor.is_none() || count == 0 {
            break;
        }
        cursor = last_cursor.clone();
    }

    if out.is_structured() {
        return print_structured(&entries, out.format);
    }
    if out.is_name() {
        let names: Vec<String> = entries.iter().map(|e| e.id.clone()).collect();
        print_names(&names);
        return Ok(());
    }
    let rows = entries
        .iter()
        .map(|e| {
            vec![
                relative_time(&e.created_at),
                match &e.token_name {
                    Some(token) => format!("{} (via {token})", e.actor),
                    None => e.actor.clone(),
                },
                e.action.clone(),
                e.target.clone().unwrap_or_default(),
                e.detail.clone().unwrap_or_default(),
            ]
        })
        .collect();
    table(
        &["WHEN", "ACTOR", "ACTION", "TARGET", "DETAIL"],
        rows,
        Some("No audit entries found."),
        out.wide,
    );
    if let Some(next) = last_cursor {
        eprintln!("For older entries, repeat this command with --before '{next}'");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Context;
    use crate::output::OutputFormat;
    use hoplet_api::AuditEntry;
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn paginates_bounded_requests_past_200_and_forwards_filters() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen_srv = seen.clone();

        let srv = tokio::spawn(async move {
            for page_idx in 0..2 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or_default().to_string();
                seen_srv.lock().unwrap().push(first_line);

                let (entries, has_more, next_cursor): (Vec<AuditEntry>, bool, Option<&str>) =
                    if page_idx == 0 {
                        let list = (0..200)
                            .map(|i| AuditEntry {
                                id: format!("aud-{i:03}"),
                                actor: "owner@example.test".into(),
                                action: "org.update".into(),
                                target: Some("Studio".into()),
                                detail: Some(format!("step {i}")),
                                ip: Some("127.0.0.1".into()),
                                created_at: "2026-11-22T12:00:00.000Z".into(),
                                token_id: None,
                                token_name: None,
                                token_kind: None,
                            })
                            .collect();
                        (list, true, Some("2026-11-22T12:00:00.000Z|aud-199"))
                    } else {
                        let list = (200..205)
                            .map(|i| AuditEntry {
                                id: format!("aud-{i:03}"),
                                actor: "owner@example.test".into(),
                                action: "org.update".into(),
                                target: Some("M14 Marker".into()),
                                detail: Some(format!("step {i}")),
                                ip: Some("127.0.0.1".into()),
                                created_at: "2026-11-21T12:00:00.000Z".into(),
                                token_id: None,
                                token_name: None,
                                token_kind: None,
                            })
                            .collect();
                        (list, false, None)
                    };
                let body = serde_json::to_string(&entries).unwrap();
                let mut headers = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nx-hoplet-has-more: {}\r\ncontent-length: {}\r\nconnection: close\r\n",
                    if has_more { "true" } else { "false" },
                    body.len()
                );
                if let Some(c) = next_cursor {
                    headers.push_str(&format!("x-hoplet-next-cursor: {c}\r\n"));
                }
                headers.push_str("\r\n");
                sock.write_all(headers.as_bytes()).await.unwrap();
                sock.write_all(body.as_bytes()).await.unwrap();
            }
        });

        let api = Client::new(Context::basic(
            format!("http://{addr}"),
            "hoplet_test".into(),
        ))
        .unwrap();
        let args = AuditArgs {
            limit: Some(250),
            action: Some("org.update".into()),
            actor: Some("owner".into()),
            search: None,
            since: Some("2026-11-01".into()),
            until: Some("2026-11-30".into()),
            before: None,
        };
        let out = OutputOpts {
            format: OutputFormat::Name,
            wide: false,
            yes: false,
        };
        run(&api, args, out).await.unwrap();
        srv.await.unwrap();

        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].contains("limit=200"));
        assert!(requests[0].contains("action=org.update"));
        assert!(requests[0].contains("actor=owner"));
        assert!(requests[0].contains("since=2026-11-01"));
        assert!(requests[0].contains("until=2026-11-30"));
        assert!(requests[1].contains("limit=50"));
        assert!(requests[1].contains("before=2026-11-22T12%3A00%3A00.000Z%7Caud-199"));
    }
}
