//! Anonymous usage and error reports. `hoplet_telemetry::schema` lists every field; this module
//! only gathers them. Nothing here may read a name, address, message or other text people wrote.

use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

use anyhow::Result;
use axum::{
    extract::{MatchedPath, Request},
    middleware::Next,
    response::Response,
};
use hoplet_telemetry::{
    Report, ReportBuilder, Source, Store, count, count_band, duration_band, schema, size_band,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::state::AppState;

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Counts reach the disk this often, so a restart loses little.
const FLUSH: Duration = Duration::from_secs(60);

static STARTED_IN: OnceLock<Duration> = OnceLock::new();

pub fn store(state: &AppState) -> Store {
    Store::new(&state.config.data_dir)
}

/// Starts or stops counting to match the saved choice.
pub fn refresh(state: &AppState) {
    hoplet_telemetry::set_collecting(store(state).should_collect());
}

/// Call before the other workers start, so their first errors are counted.
pub fn init(state: &AppState) {
    if hoplet_telemetry::endpoint().is_none() {
        return;
    }
    refresh(state);
    hoplet_telemetry::install_panic_hook(state.config.data_dir.clone());
    hoplet_telemetry::take_crashes(&state.config.data_dir);
}

pub fn started_in(d: Duration) {
    let _ = STARTED_IN.set(d);
}

pub async fn worker(state: AppState) {
    let Some(url) = hoplet_telemetry::endpoint() else {
        return;
    };
    let store = store(&state);
    let mut tick = tokio::time::interval(FLUSH);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        flush(&state);
        if !store.claim() {
            continue;
        }
        let mut builder = match describe(&state).await {
            Ok(b) => b,
            Err(e) => {
                tracing::debug!("gathering a telemetry report: {e:#}");
                continue;
            }
        };
        let counted = store.fill(&mut builder);
        // Turned off while the report was being gathered.
        if store.status().enabled && hoplet_telemetry::send(&url, &builder.build()).await {
            let _ = store.sent(&counted);
        }
    }
}

/// Writes counts to disk. The choice may also have been changed by a console command.
pub fn flush(state: &AppState) {
    let store = store(state);
    let on = store.should_collect();
    if on && hoplet_telemetry::collecting() {
        let _ = store.record(VERSION, hoplet_telemetry::take_counts());
    }
    if on != hoplet_telemetry::collecting() {
        hoplet_telemetry::set_collecting(on);
    }
}

/// The report that would be sent now.
pub async fn preview(state: &AppState) -> Result<Report> {
    flush(state);
    let mut builder = describe(state).await?;
    store(state).fill(&mut builder);
    Ok(builder.build())
}

/// `hoplet-server telemetry <action>`.
pub fn run_command(data_dir: &std::path::Path, action: &str) -> Result<()> {
    let store = Store::new(data_dir);
    match action {
        "on" => store.set_enabled(true)?,
        "off" => store.set_enabled(false)?,
        // From install.sh, after it printed the notice to a terminal.
        "notice-shown" => return Ok(store.notice_shown()?),
        _ => {}
    }
    let status = store.status();
    println!(
        "{}",
        match (status.available, status.locked_by, status.enabled) {
            (false, ..) => "Telemetry is not part of this build. Nothing is sent.".to_owned(),
            (_, Some(var), _) => format!("Telemetry is off. {var} turns it off."),
            (.., true) => format!(
                "Telemetry is on. What's sent: {}",
                hoplet_telemetry::DOCS_URL
            ),
            (.., false) => "Telemetry is off.".to_owned(),
        }
    );
    Ok(())
}

// ------------------------------------------------------------------ gathering

async fn describe(state: &AppState) -> Result<ReportBuilder> {
    let mut r = ReportBuilder::new(Source::Server, VERSION);
    describe_host(state, &mut r).await?;
    describe_size(&state.db, &mut r).await?;
    describe_apps(&state.db, &mut r).await?;
    describe_recent(&state.db, &mut r).await?;
    Ok(r)
}

async fn describe_host(state: &AppState, r: &mut ReportBuilder) -> Result<()> {
    if let Ok(snap) = crate::metrics::cached_system_snapshot(state).await {
        r.set("memory", size_band(snap.memory_total));
        r.set("disk", size_band(snap.disk_total));
        match &snap.engine {
            Some(e) => {
                let name = e.name.to_ascii_lowercase();
                r.set(
                    "engine",
                    if matches!(name.as_str(), "docker" | "podman") {
                        name.as_str()
                    } else {
                        "other"
                    },
                );
                r.set("engine_major", major(&e.version));
            }
            None => r.set("engine", "none"),
        }
    }
    if let Ok(n) = std::thread::available_parallelism() {
        r.set("cpus", count_band(n.get() as i64));
    }
    r.set(
        "mode",
        if state.config.mode == hoplet_api::ServerMode::Full {
            "full"
        } else {
            "headless"
        },
    );
    r.set("access", state.access.get().as_str());
    let domain = crate::proxy::dashboard_domain(&state.db)
        .await
        .ok()
        .flatten();
    r.set_bool("dashboard_domain", domain.is_some());
    if let Some(d) = domain {
        r.set("dashboard_tls", d.tls_mode.as_str());
    }
    r.set_bool(
        "remote_mcp",
        crate::remote_mcp::is_enabled(&state.db).await?,
    );
    if let Some(d) = STARTED_IN.get() {
        r.set("startup", duration_band(*d));
    }
    Ok(())
}

async fn describe_size(db: &sqlx::SqlitePool, r: &mut ReportBuilder) -> Result<()> {
    let totals: Vec<(String, i64)> = sqlx::query_as(
        "SELECT 'projects', COUNT(*) FROM projects
         UNION ALL SELECT 'apps', COUNT(*) FROM apps WHERE parent_app_id IS NULL
         UNION ALL SELECT 'previews', COUNT(*) FROM apps WHERE parent_app_id IS NOT NULL
         UNION ALL SELECT 'databases', COUNT(*) FROM databases
         UNION ALL SELECT 'domains', COUNT(*) FROM domains
         UNION ALL SELECT 'members', COUNT(*) FROM memberships
         UNION ALL SELECT 'devices', COUNT(*) FROM api_tokens WHERE kind = 'device'",
    )
    .fetch_all(db)
    .await?;
    for (key, n) in &totals {
        r.set(key, count_band(*n));
    }
    let (github, offsite): (i64, i64) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM github_apps), EXISTS (SELECT 1 FROM backup_storage)",
    )
    .fetch_one(db)
    .await?;
    r.set_bool("github", github == 1);
    r.set_bool("offsite_backups", offsite == 1);

    let setup: Option<String> = sqlx::query_scalar("SELECT MIN(created_at) FROM organizations")
        .fetch_one(db)
        .await?;
    let Some(setup) = setup else { return Ok(()) };
    r.set("installed", setup.get(..7).unwrap_or_default());
    // Deleted things don't count, so these are "still has, and since when".
    let firsts: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT 'first_app', MIN(created_at) FROM apps
         UNION ALL SELECT 'first_deploy', MIN(finished_at) FROM deployments
                    WHERE status IN ('running', 'superseded')
         UNION ALL SELECT 'first_domain', MIN(created_at) FROM domains
         UNION ALL SELECT 'first_database', MIN(created_at) FROM databases
         UNION ALL SELECT 'first_backup', MIN(created_at) FROM backups WHERE status = 'ok'
         UNION ALL SELECT 'first_teammate',
                    (SELECT created_at FROM memberships ORDER BY created_at LIMIT 1 OFFSET 1)
         UNION ALL SELECT 'first_device', MIN(created_at) FROM api_tokens WHERE kind = 'device'",
    )
    .fetch_all(db)
    .await?;
    for (key, at) in &firsts {
        r.set(key, since_setup(&setup, at.as_deref()));
    }
    Ok(())
}

async fn describe_apps(db: &sqlx::SqlitePool, r: &mut ReportBuilder) -> Result<()> {
    let mixes: Vec<(String, Option<String>, i64)> = sqlx::query_as(
        "SELECT 'apps.source', source_kind, COUNT(*) FROM apps GROUP BY 2
         UNION ALL SELECT 'apps.build', build_type, COUNT(*) FROM apps GROUP BY 2
         UNION ALL SELECT 'apps.framework', framework, COUNT(*) FROM apps
                    WHERE framework IS NOT NULL GROUP BY 2
         UNION ALL SELECT 'domains.tls', tls_mode, COUNT(*) FROM domains GROUP BY 2
         UNION ALL SELECT 'apps.feature', 'replicas', COUNT(*) FROM apps WHERE replicas > 1
         UNION ALL SELECT 'apps.feature', 'sleep', COUNT(*) FROM apps WHERE sleep_after_secs > 0
         UNION ALL SELECT 'apps.feature', 'health_check', COUNT(*) FROM apps WHERE health_path != ''
         UNION ALL SELECT 'apps.feature', 'release_command', COUNT(*) FROM apps WHERE release_cmd != ''
         UNION ALL SELECT 'apps.feature', 'auto_deploy', COUNT(*) FROM apps WHERE auto_deploy = 1
         UNION ALL SELECT 'apps.feature', 'adopted', COUNT(*) FROM apps WHERE adopted_from IS NOT NULL
         UNION ALL SELECT 'apps.feature', 'volumes', COUNT(DISTINCT app_id) FROM app_volumes",
    )
    .fetch_all(db)
    .await?;
    for (group, name, n) in &mixes {
        let mut name = name.as_deref().unwrap_or_default();
        // People can type any framework name into hoplet.toml.
        if group == "apps.framework" && !schema::FRAMEWORKS.contains(&name) {
            name = "other";
        }
        r.add(group, name, *n);
    }

    let engines: Vec<(String, String, i64)> =
        sqlx::query_as("SELECT engine, version, COUNT(*) FROM databases GROUP BY 1, 2")
            .fetch_all(db)
            .await?;
    for (engine, version, n) in &engines {
        if hoplet_api::DatabaseEngine::parse(engine).is_none() {
            continue;
        }
        r.add(
            "databases.engine",
            &format!("{engine}-{}", major(version)),
            *n,
        );
    }

    // Only names that are in Hoplet's own catalog.
    let images: Vec<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT image, compose_path FROM apps")
            .fetch_all(db)
            .await?;
    for t in crate::routes::catalog::catalog_templates() {
        let recipe = format!("hoplet-catalog-{}.yml", t.id);
        let n = images
            .iter()
            .filter(|(image, compose)| {
                compose.as_deref() == Some(recipe.as_str())
                    || image.as_deref() == Some(t.image.as_str())
            })
            .count();
        r.add("apps.template", &t.id, n as i64);
    }
    Ok(())
}

/// Deploys and backups of the last day, read from the tables that already record them.
async fn describe_recent(db: &sqlx::SqlitePool, r: &mut ReportBuilder) -> Result<()> {
    let since = crate::state::ts(OffsetDateTime::now_utc() - time::Duration::days(1));
    let deploys: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT status, trigger, started_at, finished_at FROM deployments
          WHERE finished_at >= ? AND status NOT IN ('queued', 'building', 'deploying')",
    )
    .bind(&since)
    .fetch_all(db)
    .await?;
    for (status, trigger, started, finished) in &deploys {
        let result = match status.as_str() {
            "failed" => "failed",
            "cancelled" => "cancelled",
            _ => "succeeded",
        };
        r.add("deploy.result", result, 1);
        r.add("deploy.trigger", trigger, 1);
        if result == "succeeded"
            && let Some(took) = between(started.as_deref(), finished.as_deref())
        {
            r.add("deploy.time", duration_band(took), 1);
        }
    }
    let backups: Vec<(String, i64, Option<String>)> = sqlx::query_as(
        "SELECT status, scheduled, offsite_status FROM backups WHERE finished_at >= ?",
    )
    .bind(&since)
    .fetch_all(db)
    .await?;
    for (status, scheduled, offsite) in &backups {
        r.add("backup.result", status, 1);
        r.add(
            "backup.kind",
            if *scheduled == 1 {
                "scheduled"
            } else {
                "manual"
            },
            1,
        );
        match offsite.as_deref() {
            Some("stored") => r.add("backup.result", "offsite_ok", 1),
            Some("failed") => r.add("backup.result", "offsite_failed", 1),
            _ => {}
        }
    }
    Ok(())
}

fn major(version: &str) -> String {
    version
        .trim_start_matches('v')
        .chars()
        .take_while(char::is_ascii_digit)
        .collect()
}

fn between(from: Option<&str>, to: Option<&str>) -> Option<Duration> {
    let parse = |s: Option<&str>| OffsetDateTime::parse(s?, &Rfc3339).ok();
    (parse(to)? - parse(from)?).try_into().ok()
}

fn since_setup(setup: &str, at: Option<&str>) -> &'static str {
    let Some(at) = at else { return "never" };
    // Something restored from a snapshot can be older than this server.
    match between(Some(setup), Some(at)).unwrap_or_default().as_secs() {
        0..3_600 => "<1h",
        3_600..86_400 => "<1d",
        86_400..604_800 => "<1w",
        604_800..2_592_000 => "<1mo",
        _ => "later",
    }
}

// ------------------------------------------------------------------ requests

/// Left on a response by `ApiError::Internal`, for [`observe`] to pair with its route.
#[derive(Clone, Copy)]
pub struct InternalError(pub &'static str);

/// Counts response times, and server errors by route template. Never looks at the real address.
pub async fn observe(req: Request, next: Next) -> Response {
    if !hoplet_telemetry::collecting() {
        return next.run(req).await;
    }
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map(|p| p.as_str().to_owned())
        .filter(|p| p.starts_with("/api/v1/") || p == "/mcp");
    let method = req.method().clone();
    let started = Instant::now();
    let res = next.run(req).await;
    if let Some(route) = route {
        let took = started.elapsed();
        count("api.time", duration_band(took));
        if took >= Duration::from_secs(2) {
            let area = route.trim_start_matches("/api/v1/").trim_start_matches('/');
            count("api.slow", area.split('/').next().unwrap_or_default());
        }
        if let Some(InternalError(kind)) = res.extensions().get() {
            count("error.api", &format!("{method} {route} {kind}"));
        }
    }
    res
}

/// What sort of failure this is, from the types in its chain.
pub fn error_kind(e: &anyhow::Error) -> &'static str {
    for cause in e.chain() {
        if let Some(e) = cause.downcast_ref::<sqlx::Error>() {
            return match e {
                sqlx::Error::PoolTimedOut => "sqlite_busy",
                sqlx::Error::RowNotFound => "sqlite_no_row",
                sqlx::Error::ColumnDecode { .. } | sqlx::Error::Decode(_) => "sqlite_decode",
                _ => "sqlite",
            };
        }
        if let Some(e) = cause.downcast_ref::<bollard::errors::Error>() {
            return match e {
                bollard::errors::Error::DockerResponseServerError { .. } => "engine_response",
                _ => "engine",
            };
        }
        if let Some(e) = cause.downcast_ref::<reqwest::Error>() {
            return if e.is_timeout() {
                "http_timeout"
            } else {
                "http"
            };
        }
        if let Some(e) = cause.downcast_ref::<std::io::Error>() {
            return match e.kind() {
                std::io::ErrorKind::NotFound => "io_not_found",
                std::io::ErrorKind::PermissionDenied => "io_denied",
                std::io::ErrorKind::StorageFull => "io_no_space",
                _ => "io",
            };
        }
        if cause.is::<serde_json::Error>() {
            return "json";
        }
        if cause.is::<tokio::time::error::Elapsed>() {
            return "timeout";
        }
    }
    "other"
}

// ------------------------------------------------------------------- actions

/// Counts an audit log entry by its action and how it was made.
pub fn action(name: &str, token: Option<hoplet_api::TokenKind>) {
    let group = match token {
        None => "action.dashboard",
        Some(hoplet_api::TokenKind::Device) => "action.device",
        Some(hoplet_api::TokenKind::Api) => "action.api",
        Some(hoplet_api::TokenKind::Oauth) => "action.oauth",
    };
    count(group, name);
}

/// Counts a failed deploy by stage and a reason code. The message itself is only searched.
pub fn deploy_failed(stage: &str, message: &str) {
    count(
        "error.deploy",
        &format!("{stage}.{}", deploy_reason(message)),
    );
}

fn deploy_reason(message: &str) -> &'static str {
    let m = message.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| m.contains(w));
    if has(&["oom-killed", "exit 137", "code 137", "out of memory"]) {
        "oom"
    } else if has(&["no space left", "mb free on the disk"]) {
        "no_space"
    } else if has(&["timed out", "longer than", "nothing answered", "deadline"]) {
        "timeout"
    } else if has(&[
        "unauthorized",
        "authentication",
        "access denied",
        "permission denied",
        "forbidden",
    ]) {
        "auth"
    } else if has(&["engine is not reachable", "docker.sock", "podman.sock"]) {
        "engine"
    } else if has(&[
        "no dockerfile",
        "is not set",
        "no image set",
        "invalid",
        "not allowed",
        "cannot be",
    ]) {
        "config"
    } else if has(&["not found", "no such", "does not exist", "manifest unknown"]) {
        "not_found"
    } else if has(&["resolve", "connection refused", "network", "tls", "dns"]) {
        "network"
    } else if has(&["exited", "exit code", "exit status", "returned http"]) {
        "exit_nonzero"
    } else {
        "other"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deploy_reasons_and_stages_are_listed() {
        for (message, reason) in [
            (
                "the container exited with code 137 before it became healthy",
                "oom",
            ),
            (
                "only 12 MB free on the disk that holds /var/lib/hoplet",
                "no_space",
            ),
            (
                "git clone failed: exited with exit status: 128",
                "exit_nonzero",
            ),
            ("nothing answered on port 3000 within 60s", "timeout"),
            ("no Dockerfile found at Dockerfile", "config"),
            ("pull access denied for acme/private", "auth"),
            ("something for acme@example.com", "other"),
        ] {
            assert_eq!(deploy_reason(message), reason, "{message}");
            assert!(schema::REASONS.contains(&reason));
        }
    }

    /// Every text column of every table holds a marker, except the few whose words are matched
    /// against a fixed list. No marker may reach the report.
    #[tokio::test]
    async fn nothing_people_typed_reaches_a_report() {
        const MARK: &str = "zqmarker";
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("t.db").display());
        let db = crate::state::open_db(&url).await.unwrap();
        let mut conn = db.acquire().await.unwrap();
        for sql in [
            "PRAGMA foreign_keys = OFF",
            "PRAGMA ignore_check_constraints = ON",
            "INSERT INTO organizations (id, name, slug) VALUES ('o', 'o', 'o')",
            "INSERT INTO users (id, email, name, password_hash) VALUES ('u', 'u', 'u', 'u')",
            "INSERT INTO memberships (org_id, user_id, role) VALUES ('o', 'u', 'owner')",
            "INSERT INTO projects (id, org_id, name, slug) VALUES ('p', 'o', 'p', 'p')",
            "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, port, webhook_secret,
                               framework, replicas, auto_deploy)
             VALUES ('a', 'o', 'p', 'a', 'a', 'git', 80, 'w', 'nextjs', 2, 1)",
            "INSERT INTO deployments (id, org_id, app_id, status, trigger, started_at, finished_at)
             VALUES ('d', 'o', 'a', 'failed', 'manual', 'x', 'x')",
            "INSERT INTO databases (id, org_id, project_id, name, slug, engine, version, volume,
                                    db_name, username, password_enc)
             VALUES ('b', 'o', 'p', 'b', 'b', 'postgres', '17', 'v', 'b', 'b', 'b')",
            "INSERT INTO backups (id, org_id, database_id, status, finished_at)
             VALUES ('k', 'o', 'b', 'ok', 'x')",
            "INSERT INTO domains (id, org_id, app_id, host) VALUES ('m', 'o', 'a', 'h')",
            "INSERT INTO app_volumes (id, app_id, name, mount_path, created_at)
             VALUES ('v', 'a', 'v', '/v', 'x')",
            "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
             VALUES ('t', 'o', 'u', 't', 't', 't', 'owner', 'device')",
        ] {
            sqlx::query(sql)
                .execute(&mut *conn)
                .await
                .unwrap_or_else(|e| panic!("{sql}: {e}"));
        }
        let columns: Vec<(String, String)> = sqlx::query_as(
            "SELECT m.name, c.name FROM sqlite_master m JOIN pragma_table_info(m.name) c
              WHERE m.type = 'table' AND m.name NOT LIKE 'sqlite_%' AND m.name NOT LIKE '_sqlx%'
                AND c.type = 'TEXT'",
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert!(columns.len() > 100);
        for (table, column) in &columns {
            // `finished_at` sorts after any date, so the rows still count as recent.
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE {table} SET {column} = '{MARK}'"
            )))
            .execute(&mut *conn)
            .await
            .unwrap_or_else(|e| panic!("{table}.{column}: {e}"));
        }
        drop(conn);

        let mut r = ReportBuilder::new(Source::Server, VERSION);
        describe_size(&db, &mut r).await.unwrap();
        describe_apps(&db, &mut r).await.unwrap();
        describe_recent(&db, &mut r).await.unwrap();
        let report = r.build();
        // Its parent_app_id is a marker too, which makes it a preview.
        assert_eq!(report.props["previews"], "1");
        assert_eq!(report.counts["apps.framework/other"], 1);
        let json = serde_json::to_string(&report).unwrap();
        assert!(!json.contains(MARK), "{json}");
    }

    #[test]
    fn time_since_setup() {
        let setup = "2026-12-01T00:00:00.000Z";
        assert_eq!(since_setup(setup, None), "never");
        assert_eq!(since_setup(setup, Some("2026-11-01T00:00:00.000Z")), "<1h");
        assert_eq!(since_setup(setup, Some("2026-12-01T00:59:00.000Z")), "<1h");
        assert_eq!(since_setup(setup, Some("2026-12-05T00:00:00.000Z")), "<1w");
        assert_eq!(
            since_setup(setup, Some("2027-12-05T00:00:00.000Z")),
            "later"
        );
    }

    #[tokio::test]
    async fn server_errors_are_counted_by_route_template() {
        use crate::error::ApiError;
        use tower::ServiceExt as _;
        let app = axum::Router::new()
            .route(
                "/api/v1/apps/{id}",
                axum::routing::get(|| async {
                    ApiError::Internal(anyhow::anyhow!("zqmarker is broken"))
                }),
            )
            .layer(axum::middleware::from_fn(observe));
        hoplet_telemetry::set_collecting(true);
        let req = Request::get("/api/v1/apps/zqmarker?token=zqmarker")
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(app.oneshot(req).await.unwrap().status(), 500);
        let counts = hoplet_telemetry::take_counts();
        hoplet_telemetry::set_collecting(false);
        assert_eq!(
            counts.get("error.api/GET /api/v1/apps/{id} other"),
            Some(&1),
            "{counts:?}"
        );
        assert!(!format!("{counts:?}").contains("zqmarker"));
    }

    #[test]
    fn error_kinds_come_from_types() {
        let e = anyhow::Error::from(sqlx::Error::PoolTimedOut).context("loading acme");
        assert_eq!(error_kind(&e), "sqlite_busy");
        assert_eq!(error_kind(&anyhow::anyhow!("acme broke")), "other");
    }
}
