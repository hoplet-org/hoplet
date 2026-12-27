//! End-to-end integration tests for preview filtering, preview CLI ergonomics,
//! `apps create --auto-deploy` / `apps set --auto-deploy`, disconnected GitHub hint,
//! and MCP parity for previews & read-only GitHub discovery.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get},
};
use hoplet_api::{
    App, AppStatus, CreateAppRequest, CreatePreviewRequest, ErrorBody, ErrorDetail, GithubAppInfo,
    GithubBranch, GithubRepo, GithubStatus, PreviewInfo, Project, SourceKind, UpdateAppRequest,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::process::Command;

const TOKEN: &str = "hoplet_batch2a_token";
const PROJ_ID: &str = "01940000-0000-7000-8000-0000000000a1";
const APP_PROD_ID: &str = "01940000-0000-7000-8000-000000001001";
const APP_PREVIEW_ID: &str = "01940000-0000-7000-8000-000000001099";

#[derive(Default)]
struct MockState {
    github_connected: Mutex<bool>,
    created_app_auto_deploys: Mutex<Vec<Option<bool>>>,
    updated_app_auto_deploys: Mutex<Vec<Option<bool>>>,
    created_previews: Mutex<Vec<(String, CreatePreviewRequest)>>,
    deleted_previews: Mutex<Vec<(String, String)>>,
    previews: Mutex<Vec<PreviewInfo>>,
}

fn api_error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(ErrorBody {
            error: ErrorDetail {
                code: code.into(),
                message: message.into(),
                challenge_token: None,
            },
        }),
    )
        .into_response()
}

fn check_auth(headers: &HeaderMap) -> Option<Response> {
    let ok = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == format!("Bearer {TOKEN}"));
    if ok {
        None
    } else {
        Some(api_error(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "invalid token",
        ))
    }
}

fn prod_app() -> App {
    App {
        id: APP_PROD_ID.into(),
        project_id: PROJ_ID.into(),
        project_name: "Alpha".into(),
        name: "web".into(),
        slug: "web".into(),
        source_kind: SourceKind::Git,
        build_type: hoplet_api::BuildType::Auto,
        image: None,
        git_url: Some("https://github.com/acme/web.git".into()),
        git_branch: Some("main".into()),
        dockerfile_path: "Dockerfile".into(),
        compose_path: "docker-compose.yml".into(),
        compose_service: None,
        port: 3000,
        memory_mb: Some(256),
        cpu_millis: Some(500),
        health_path: Some("/health".into()),
        status: AppStatus::Running,
        current_deployment_id: None,
        host_port: Some(41001),
        domains: vec!["web.example.com".into()],
        primary_url: Some("https://web.example.com".into()),
        volumes: vec![],
        last_crash: None,
        auto_deploy: false,
        framework: None,
        service_kind: hoplet_api::ServiceKind::default(),
        static_site: None,
        build_cmd: None,
        start_cmd: None,
        release_cmd: None,
        from_service: None,
        memory_high_mb: None,
        sleep_after_secs: None,
        sleeping: false,
        last_request_at: None,
        secrets_restart_needed: false,
        parent_app_id: None,
        preview_name: None,
        preview_expires_at: None,
        created_at: "2026-11-20T00:00:00Z".into(),
        updated_at: "2026-11-22T00:00:00Z".into(),
    }
}

fn preview_app() -> App {
    let mut app = prod_app();
    app.id = APP_PREVIEW_ID.into();
    app.name = "web--pr-99-checkout".into();
    app.slug = "web--pr-99-checkout".into();
    app.git_branch = Some("PR/99_Checkout".into());
    app.domains = vec!["pr-99-checkout.preview.example.com".into()];
    app.parent_app_id = Some(APP_PROD_ID.into());
    app.preview_name = Some("pr-99-checkout".into());
    app
}

fn sample_preview() -> PreviewInfo {
    PreviewInfo {
        id: APP_PREVIEW_ID.into(),
        parent_app_id: APP_PROD_ID.into(),
        parent_app_name: "web".into(),
        project_id: PROJ_ID.into(),
        preview_name: "pr-99-checkout".into(),
        git_branch: Some("PR/99_Checkout".into()),
        pr_number: Some(99),
        status: AppStatus::Running,
        sleeping: false,
        last_request_at: None,
        url: Some("https://pr-99-checkout.preview.example.com".into()),
        domains: vec!["pr-99-checkout.preview.example.com".into()],
        memory_mb: Some(256),
        sleep_after_secs: None,
        expires_at: None,
        ttl_seconds: None,
        created_by_connection_id: None,
        created_by_client: None,
        ephemeral_db_id: None,
        database_engine: None,
        database_status: None,
        created_at: "2026-11-22T00:00:00Z".into(),
        updated_at: "2026-11-22T00:00:00Z".into(),
    }
}

#[derive(Deserialize)]
struct ResolveQ {
    #[serde(rename = "ref")]
    r#ref: String,
}

async fn start_server() -> (String, Arc<MockState>) {
    let st = Arc::new(MockState {
        github_connected: Mutex::new(true),
        previews: Mutex::new(vec![sample_preview()]),
        ..Default::default()
    });

    let app =
        Router::new()
            .route(
                "/api/v1/projects",
                get(|headers: HeaderMap| async move {
                    if let Some(r) = check_auth(&headers) {
                        return r;
                    }
                    Json(vec![Project {
                        id: PROJ_ID.into(),
                        name: "Alpha".into(),
                        slug: "alpha".into(),
                        description: String::new(),
                        app_count: 1,
                        spec_revision: None,
                        created_at: "2026-11-20T00:00:00Z".into(),
                    }])
                    .into_response()
                }),
            )
            .route(
                "/api/v1/apps/resolve",
                get(|headers: HeaderMap, Query(q): Query<ResolveQ>| async move {
                    if let Some(r) = check_auth(&headers) {
                        return r;
                    }
                    let r = q.r#ref.trim().to_ascii_lowercase();
                    if matches!(r.as_str(), "web" | "alpha/web") || q.r#ref == APP_PROD_ID {
                        Json(prod_app()).into_response()
                    } else {
                        api_error(StatusCode::NOT_FOUND, "not_found", "app not found")
                    }
                }),
            )
            .route(
                "/api/v1/apps",
                get(|headers: HeaderMap| async move {
                    if let Some(r) = check_auth(&headers) {
                        return r;
                    }
                    Json(vec![prod_app(), preview_app()]).into_response()
                })
                .post(
                    |State(st): State<Arc<MockState>>,
                     headers: HeaderMap,
                     Json(req): Json<CreateAppRequest>| async move {
                        if let Some(r) = check_auth(&headers) {
                            return r;
                        }
                        st.created_app_auto_deploys
                            .lock()
                            .unwrap()
                            .push(req.auto_deploy);
                        let mut created = prod_app();
                        created.id = "app-new".into();
                        created.name = req.name;
                        created.auto_deploy = req.auto_deploy.unwrap_or(false);
                        (StatusCode::CREATED, Json(created)).into_response()
                    },
                ),
            )
            .route(
                "/api/v1/apps/{id}",
                get(|headers: HeaderMap, Path(id): Path<String>| async move {
                    if let Some(r) = check_auth(&headers) {
                        return r;
                    }
                    if id == APP_PROD_ID {
                        Json(prod_app()).into_response()
                    } else if id == APP_PREVIEW_ID {
                        Json(preview_app()).into_response()
                    } else {
                        api_error(StatusCode::NOT_FOUND, "not_found", "app not found")
                    }
                })
                .patch(
                    |State(st): State<Arc<MockState>>,
                     headers: HeaderMap,
                     Path(_id): Path<String>,
                     Json(req): Json<UpdateAppRequest>| async move {
                        if let Some(r) = check_auth(&headers) {
                            return r;
                        }
                        st.updated_app_auto_deploys
                            .lock()
                            .unwrap()
                            .push(req.auto_deploy);
                        let mut app = prod_app();
                        if let Some(ad) = req.auto_deploy {
                            app.auto_deploy = ad;
                        }
                        if let Some(port) = req.port {
                            app.port = port;
                        }
                        Json(app).into_response()
                    },
                ),
            )
            .route(
                "/api/v1/apps/{id}/previews",
                get(
                    |State(st): State<Arc<MockState>>,
                     headers: HeaderMap,
                     Path(_id): Path<String>| async move {
                        if let Some(r) = check_auth(&headers) {
                            return r;
                        }
                        Json(st.previews.lock().unwrap().clone()).into_response()
                    },
                )
                .post(
                    |State(st): State<Arc<MockState>>,
                     headers: HeaderMap,
                     Path(app_id): Path<String>,
                     Json(req): Json<CreatePreviewRequest>| async move {
                        if let Some(r) = check_auth(&headers) {
                            return r;
                        }
                        st.created_previews
                            .lock()
                            .unwrap()
                            .push((app_id.clone(), req.clone()));
                        let slug = hoplet_api::spec::sanitize_preview_name(&req.preview_name);
                        let info = PreviewInfo {
                            id: APP_PREVIEW_ID.into(),
                            parent_app_id: app_id,
                            parent_app_name: "web".into(),
                            project_id: PROJ_ID.into(),
                            preview_name: slug.clone(),
                            git_branch: req.git_branch,
                            pr_number: req.pr_number,
                            status: AppStatus::Deploying,
                            sleeping: false,
                            last_request_at: None,
                            url: Some(format!("https://{slug}.preview.example.com")),
                            domains: vec![format!("{slug}.preview.example.com")],
                            memory_mb: Some(256),
                            sleep_after_secs: None,
                            expires_at: None,
                            ttl_seconds: None,
                            created_by_connection_id: None,
                            created_by_client: None,
                            ephemeral_db_id: None,
                            database_engine: None,
                            database_status: None,
                            created_at: "2026-11-22T00:00:00Z".into(),
                            updated_at: "2026-11-22T00:00:00Z".into(),
                        };
                        (StatusCode::CREATED, Json(info)).into_response()
                    },
                ),
            )
            .route(
                "/api/v1/apps/{id}/previews/{name}",
                delete(
                    |State(st): State<Arc<MockState>>,
                     headers: HeaderMap,
                     Path((app_id, name)): Path<(String, String)>| async move {
                        if let Some(r) = check_auth(&headers) {
                            return r;
                        }
                        st.deleted_previews.lock().unwrap().push((app_id, name));
                        StatusCode::NO_CONTENT.into_response()
                    },
                ),
            )
            .route(
                "/api/v1/github",
                get(
                    |State(st): State<Arc<MockState>>, headers: HeaderMap| async move {
                        if let Some(r) = check_auth(&headers) {
                            return r;
                        }
                        let app = (*st.github_connected.lock().unwrap()).then(|| GithubAppInfo {
                            name: "Hoplet Bot".into(),
                            slug: "hoplet-bot".into(),
                            html_url: "https://github.com/apps/hoplet-bot".into(),
                            owner: "acme".into(),
                            install_url: "https://github.com/apps/hoplet-bot/installations/new"
                                .into(),
                            created_at: "2026-11-20T00:00:00Z".into(),
                            events: Vec::new(),
                        });
                        Json(GithubStatus {
                            app,
                            poll_interval: 60,
                            webhook_url: "/api/v1/hooks/github/o1".into(),
                            github_web: None,
                            webhook_full_url: None,
                        })
                        .into_response()
                    },
                ),
            )
            .route(
                "/api/v1/github/repos",
                get(|headers: HeaderMap| async move {
                    if let Some(r) = check_auth(&headers) {
                        return r;
                    }
                    Json(vec![GithubRepo {
                        full_name: "acme/web".into(),
                        clone_url: "https://github.com/acme/web.git".into(),
                        default_branch: "main".into(),
                        private: true,
                    }])
                    .into_response()
                }),
            )
            .route(
                "/api/v1/github/repos/{owner}/{repo}/branches",
                get(
                    |headers: HeaderMap, Path((owner, repo)): Path<(String, String)>| async move {
                        if let Some(r) = check_auth(&headers) {
                            return r;
                        }
                        if owner != "acme" || repo != "web" {
                            return api_error(StatusCode::NOT_FOUND, "not_found", "repo not found");
                        }
                        Json(vec![
                            GithubBranch {
                                name: "main".into(),
                                default: true,
                                protected: true,
                            },
                            GithubBranch {
                                name: "feat/checkout".into(),
                                default: false,
                                protected: false,
                            },
                        ])
                        .into_response()
                    },
                ),
            )
            .with_state(Arc::clone(&st));

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), st)
}

fn hoplet_cmd(cfg: &std::path::Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_hoplet"));
    cmd.stdin(Stdio::null())
        .env("HOPLET_CONFIG", cfg)
        .env("HOPLET_TOKEN", TOKEN)
        .env_remove("HOPLET_CONTEXT")
        .env_remove("HOPLET_URL")
        .env_remove("HOPLET_INSECURE");
    cmd
}

#[tokio::test]
async fn apps_ls_filters_previews_by_default_and_shows_with_flag() {
    let (url, _st) = start_server().await;
    let dir = TempDir::new().unwrap();
    let cfg = dir.path().join("config.toml");

    // Default `hoplet apps ls` hides preview apps.
    let out = hoplet_cmd(&cfg)
        .args(["--server", &url, "--json", "apps", "ls"])
        .output()
        .await
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let apps: Vec<App> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0].id, APP_PROD_ID);

    // Bare `hoplet apps` also hides preview apps by default.
    let out = hoplet_cmd(&cfg)
        .args(["--server", &url, "--json", "apps"])
        .output()
        .await
        .unwrap();
    assert!(out.status.success());
    let apps: Vec<App> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(apps.len(), 1);

    // `hoplet apps ls --include-previews` returns both prod and preview apps.
    let out = hoplet_cmd(&cfg)
        .args([
            "--server",
            &url,
            "--json",
            "apps",
            "ls",
            "--include-previews",
        ])
        .output()
        .await
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let apps: Vec<App> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(apps.len(), 2);
    assert!(apps.iter().any(|a| a.id == APP_PREVIEW_ID));
}

#[tokio::test]
async fn previews_open_matches_unsanitized_name() {
    let (url, _st) = start_server().await;
    let dir = TempDir::new().unwrap();
    let cfg = dir.path().join("config.toml");

    // Clear PATH so `xdg-open` / `open` does not launch a real browser during tests.
    let out = hoplet_cmd(&cfg)
        .env("PATH", "")
        .args([
            "--server",
            &url,
            "previews",
            "open",
            "PR/99_Checkout",
            "--app",
            "web",
        ])
        .output()
        .await
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout.trim(), "https://pr-99-checkout.preview.example.com");
}

#[tokio::test]
async fn deploy_preview_passes_explicit_branch() {
    let (url, st) = start_server().await;
    let dir = TempDir::new().unwrap();
    let cfg = dir.path().join("config.toml");

    let out = hoplet_cmd(&cfg)
        .current_dir(dir.path())
        .args([
            "--server",
            &url,
            "--json",
            "deploy",
            "web",
            "--preview",
            "pr-99",
            "--branch",
            "feat/checkout",
        ])
        .output()
        .await
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );

    let recorded = st.created_previews.lock().unwrap().clone();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].0, APP_PROD_ID);
    assert_eq!(recorded[0].1.preview_name, "pr-99");
    assert_eq!(recorded[0].1.git_branch.as_deref(), Some("feat/checkout"));
    assert!(!recorded[0].1.defer_deploy);

    // Also verify `--preview --branch <branch>` (omitted preview name) passes the explicit branch.
    let out = hoplet_cmd(&cfg)
        .current_dir(dir.path())
        .args([
            "--server",
            &url,
            "--json",
            "deploy",
            "web",
            "--preview",
            "--branch",
            "feat/payments",
        ])
        .output()
        .await
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let recorded = st.created_previews.lock().unwrap().clone();
    assert_eq!(recorded.len(), 2);
    assert_eq!(recorded[1].1.git_branch.as_deref(), Some("feat/payments"));
}

#[tokio::test]
async fn apps_create_and_set_auto_deploy_and_disconnected_github_hint() {
    let (url, st) = start_server().await;
    let dir = TempDir::new().unwrap();
    let cfg = dir.path().join("config.toml");

    // `hoplet apps create --auto-deploy` sends `auto_deploy: Some(true)` atomically.
    let out = hoplet_cmd(&cfg)
        .args([
            "--server",
            &url,
            "--json",
            "apps",
            "create",
            "api",
            "--project",
            "Alpha",
            "--git",
            "https://github.com/acme/api.git",
            "--auto-deploy",
        ])
        .output()
        .await
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    {
        let reqs = st.created_app_auto_deploys.lock().unwrap();
        assert_eq!(reqs.as_slice(), &[Some(true)]);
    }

    // `hoplet apps set web --auto-deploy true` omits the misleading "next deploy" hint.
    let out = hoplet_cmd(&cfg)
        .args([
            "--server",
            &url,
            "apps",
            "set",
            "web",
            "--auto-deploy",
            "true",
        ])
        .output()
        .await
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        !stdout.contains("next deploy"),
        "unexpected next-deploy hint for auto-deploy-only update: {stdout}"
    );
    assert!(
        stdout.contains("Auto-deploy enabled (takes effect immediately)."),
        "stdout={stdout}"
    );

    // `hoplet apps set web --auto-deploy false` reports disabled immediately.
    let out = hoplet_cmd(&cfg)
        .args([
            "--server",
            &url,
            "apps",
            "set",
            "web",
            "--auto-deploy",
            "false",
        ])
        .output()
        .await
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("next deploy"), "stdout={stdout}");
    assert!(
        stdout.contains("Auto-deploy disabled (takes effect immediately)."),
        "stdout={stdout}"
    );

    // Updating a deploy-time field still prints the "next deploy" hint.
    let out = hoplet_cmd(&cfg)
        .args(["--server", &url, "apps", "set", "web", "--port", "8080"])
        .output()
        .await
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Changes apply on the next deploy: hoplet deploy web"),
        "stdout={stdout}"
    );

    // Disconnected `hoplet github status` mentions both Hoplet dashboard and Hoplet Desktop.
    *st.github_connected.lock().unwrap() = false;
    let out = hoplet_cmd(&cfg)
        .args(["--server", &url, "github", "status"])
        .output()
        .await
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("Connect one in the Hoplet dashboard or Hoplet Desktop."),
        "stdout={stdout}"
    );
}

#[tokio::test]
async fn mcp_list_apps_filtering_and_preview_github_tools_dispatch() {
    let (url, st) = start_server().await;
    let dir = TempDir::new().unwrap();
    let cfg = dir.path().join("config.toml");

    let mut child = hoplet_cmd(&cfg)
        .args(["--server", &url, "mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let calls = [
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_apps","arguments":{}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_apps","arguments":{"include_previews":true}}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"list_previews","arguments":{"app":"web"}}}),
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"create_preview","arguments":{"app":"web","name":"pr-101","branch":"feat/mcp","pr_number":101}}}),
        json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"delete_preview","arguments":{"app":"web","name":"pr-101"}}}),
        json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"github_status","arguments":{}}}),
        json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"list_github_repos","arguments":{}}}),
        json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"list_github_branches","arguments":{"owner":"acme","repo":"web"}}}),
    ];

    {
        let mut stdin = child.stdin.take().unwrap();
        for c in &calls {
            stdin.write_all(format!("{c}\n").as_bytes()).await.unwrap();
        }
    }

    let out = child.wait_with_output().await.unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );

    let replies: HashMap<i64, Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| {
            let v: Value = serde_json::from_str(l).unwrap();
            (v["id"].as_i64().unwrap(), v)
        })
        .collect();

    assert_eq!(replies.len(), calls.len());
    for id in 1..=calls.len() as i64 {
        assert_eq!(
            replies[&id]["result"]["isError"], false,
            "tool call id {id} failed: {}",
            replies[&id]
        );
    }

    // 1. Default list_apps hides previews.
    let default_apps = replies[&1]["result"]["structuredContent"]["items"]
        .as_array()
        .unwrap();
    assert_eq!(default_apps.len(), 1);
    assert_eq!(default_apps[0]["id"], APP_PROD_ID);

    // 2. list_apps with include_previews: true returns both.
    let all_apps = replies[&2]["result"]["structuredContent"]["items"]
        .as_array()
        .unwrap();
    assert_eq!(all_apps.len(), 2);

    // 3. list_previews
    let previews = replies[&3]["result"]["structuredContent"]["items"]
        .as_array()
        .unwrap();
    assert_eq!(previews.len(), 1);
    assert_eq!(previews[0]["preview_name"], "pr-99-checkout");

    // 4. create_preview
    assert_eq!(
        replies[&4]["result"]["structuredContent"]["preview_name"],
        "pr-101"
    );
    assert_eq!(
        replies[&4]["result"]["structuredContent"]["git_branch"],
        "feat/mcp"
    );
    assert_eq!(replies[&4]["result"]["structuredContent"]["pr_number"], 101);
    {
        let created = st.created_previews.lock().unwrap();
        assert_eq!(created.len(), 1);
        assert_eq!(created[0].1.preview_name, "pr-101");
        assert_eq!(created[0].1.git_branch.as_deref(), Some("feat/mcp"));
        assert_eq!(created[0].1.pr_number, Some(101));
        assert!(!created[0].1.defer_deploy);
    }

    // 5. delete_preview
    assert_eq!(
        replies[&5]["result"]["structuredContent"]["deleted"],
        "pr-101"
    );
    assert_eq!(
        st.deleted_previews.lock().unwrap().as_slice(),
        &[(APP_PROD_ID.to_string(), "pr-101".to_string())]
    );

    // 6. github_status
    assert_eq!(
        replies[&6]["result"]["structuredContent"]["app"]["slug"],
        "hoplet-bot"
    );

    // 7. list_github_repos
    let repos = replies[&7]["result"]["structuredContent"]["items"]
        .as_array()
        .unwrap();
    assert_eq!(repos.len(), 1);
    assert_eq!(repos[0]["full_name"], "acme/web");

    // 8. list_github_branches
    let branches = replies[&8]["result"]["structuredContent"]["items"]
        .as_array()
        .unwrap();
    assert_eq!(branches.len(), 2);
    assert_eq!(branches[1]["name"], "feat/checkout");
}
