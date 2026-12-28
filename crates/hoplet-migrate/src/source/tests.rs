use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    http::{HeaderMap, Method, StatusCode, Uri},
    response::IntoResponse,
};
use serde_json::{Value, json};

use super::{
    scan,
    transport::{check_addresses, parse_endpoint},
};

const CANARY: &str = "CANARY-s3cr3t";
const TOKEN: &str = "mock-token";

type Routes = Arc<Mutex<HashMap<String, Vec<(u16, String)>>>>;

struct Mock {
    url: String,
    routes: Routes,
    methods: Arc<Mutex<Vec<Method>>>,
}

impl Mock {
    /// Routes are keyed by path and query. Queued replies drain; the last repeats.
    async fn start(routes: Vec<(&str, Value)>) -> Self {
        let routes: Routes = Arc::new(Mutex::new(
            routes
                .into_iter()
                .map(|(k, v)| (k.to_string(), vec![(200, v.to_string())]))
                .collect(),
        ));
        let methods = Arc::new(Mutex::new(Vec::new()));
        let (served, seen) = (routes.clone(), methods.clone());
        let app = Router::new().fallback(move |method: Method, uri: Uri, headers: HeaderMap| {
            let (served, seen) = (served.clone(), seen.clone());
            async move {
                seen.lock().unwrap().push(method);
                let authorized = headers
                    .get("authorization")
                    .is_some_and(|v| v == &format!("Bearer {TOKEN}"))
                    || headers.get("x-api-key").is_some_and(|v| v == TOKEN);
                if !authorized {
                    return (StatusCode::UNAUTHORIZED, CANARY.to_string()).into_response();
                }
                let key = uri.path_and_query().unwrap().as_str().to_string();
                let mut served = served.lock().unwrap();
                let Some(queue) = served.get_mut(&key) else {
                    return (StatusCode::NOT_FOUND, CANARY.to_string()).into_response();
                };
                let (status, body) = if queue.len() > 1 {
                    queue.remove(0)
                } else {
                    queue[0].clone()
                };
                (
                    StatusCode::from_u16(status).unwrap(),
                    [
                        ("retry-after", "0"),
                        ("location", "http://169.254.169.254/"),
                    ],
                    body,
                )
                    .into_response()
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            url,
            routes,
            methods,
        }
    }

    fn set(&self, path: &str, replies: &[(u16, Value)]) {
        self.routes.lock().unwrap().insert(
            path.into(),
            replies.iter().map(|(s, v)| (*s, v.to_string())).collect(),
        );
    }
}

fn coolify_routes() -> Vec<(&'static str, Value)> {
    vec![
        ("/api/v1/version", json!("4.0.0-beta.400")),
        ("/api/v1/teams/current", json!({"id": 1, "name": "Root"})),
        ("/api/v1/teams", json!([{"id": 1}, {"id": 2}])),
        ("/api/v1/team/envs", json!([])),
        (
            "/api/v1/servers",
            json!([{"uuid": "srv1", "name": "main", "private_key": CANARY}]),
        ),
        ("/api/v1/servers/srv1/resources", json!([{"uuid": "app1"}])),
        ("/api/v1/servers/srv1/envs", json!([])),
        (
            "/api/v1/projects",
            json!([{"uuid": "p1", "name": "shop"}, {"uuid": "p2", "name": "private"}]),
        ),
        (
            "/api/v1/projects/p1/envs",
            json!([{"key": "REGION", "value": CANARY}]),
        ),
        (
            "/api/v1/projects/p1/environments",
            json!([{"id": 7, "uuid": "e1", "name": "production"}]),
        ),
        ("/api/v1/projects/p1/environments/e1/envs", json!([])),
        (
            "/api/v1/projects/p1/e1",
            json!({"applications": [{
                "uuid": "app1", "name": "web", "status": "running:healthy", "build_pack": "nixpacks",
                "git_repository": format!("https://x-access-token:{CANARY}@github.com/o/r.git?t={CANARY}"),
                "git_branch": "main",
                "fqdn": format!("https://u:{CANARY}@shop.example.com,http://www.example.com:8080/a"),
                "start_command": CANARY, "http_basic_auth_password": CANARY,
                "manual_webhook_secret_github": CANARY,
            }]}),
        ),
        (
            "/api/v1/applications/app1/envs",
            json!([
                {"key": "DATABASE_URL", "value": CANARY, "real_value": CANARY, "is_buildtime": true, "is_runtime": true},
                {"key": "API_KEY", "value": "********"},
                {"key": "ONCE", "is_shown_once": true},
                {"key": "SHARED", "value": "{{project.REGION}}"},
            ]),
        ),
        (
            "/api/v1/applications/app1/storages",
            json!({
                "persistent_storages": [{"name": "uploads", "mount_path": "/app/uploads"}],
                "file_storages": [{"mount_path": "/etc/app.conf", "content": CANARY}],
            }),
        ),
        (
            "/api/v1/applications/app1/scheduled-tasks",
            json!([{"name": "nightly", "frequency": "0 0 * * *", "command": CANARY, "enabled": true}]),
        ),
        (
            "/api/v1/applications",
            json!([{"uuid": "app1", "name": "web"}]),
        ),
        ("/api/v1/services", json!([])),
        (
            "/api/v1/databases",
            json!([{
                "uuid": "db1", "name": "cache", "database_type": "standalone-keydb",
                "environment_id": 7, "keydb_password": CANARY, "internal_db_url": CANARY,
            }]),
        ),
        ("/api/v1/databases/db1/envs", json!([])),
        ("/api/v1/databases/db1/storages", json!({})),
    ]
}

fn codes(inventory: &super::Inventory) -> Vec<(&str, &str)> {
    inventory
        .coverage
        .gaps
        .iter()
        .map(|g| (g.code, g.affected.as_str()))
        .collect()
}

#[tokio::test]
async fn coolify_reports_partial_coverage_without_secrets() {
    let mock = Mock::start(coolify_routes()).await;
    mock.set("/api/v1/projects/p2/envs", &[(403, json!(CANARY))]);
    mock.set("/api/v1/projects/p2/environments", &[(403, json!(CANARY))]);
    let inventory = scan("coolify", &mock.url, TOKEN).await.unwrap();
    let out = serde_json::to_string(&inventory).unwrap();
    assert!(!out.contains(CANARY), "{out}");
    assert!(!out.contains(TOKEN));

    assert_eq!(inventory.version.as_deref(), Some("4.0.0-beta.400"));
    let app = inventory
        .resources
        .iter()
        .find(|r| r.native_id == "app1")
        .unwrap();
    assert_eq!(
        app.repository.as_deref(),
        Some("https://github.com/o/r.git")
    );
    assert_eq!(
        app.domains,
        ["http://www.example.com:8080/a", "https://shop.example.com/"]
    );
    assert_eq!(app.environment_id.as_deref(), Some("e1"));
    assert_eq!(app.server_id.as_deref(), Some("srv1"));
    let states: Vec<_> = app
        .variables
        .iter()
        .map(|v| (v.key.as_str(), v.value))
        .collect();
    assert_eq!(
        states,
        [
            ("API_KEY", "masked"),
            ("DATABASE_URL", "present"),
            ("ONCE", "hidden"),
            ("SHARED", "reference")
        ]
    );
    assert_eq!(app.mounts.len(), 2);
    assert_eq!(app.schedules.len(), 1);
    // A type the environment detail omits is still found through the global list.
    let db = inventory
        .resources
        .iter()
        .find(|r| r.kind == "keydb")
        .unwrap();
    assert_eq!(db.project_id.as_deref(), Some("p1"));

    let codes = codes(&inventory);
    assert!(codes.contains(&("access_denied", "project p2")));
    assert!(codes.contains(&("team_not_scanned", "team 2")));
    assert!(codes.contains(&("server_unknown", "keydb db1")));
    assert!(codes.contains(&("values_unreadable", "variables")));
    assert!(!inventory.coverage.api_complete && !inventory.coverage.complete);
    assert!(
        mock.methods
            .lock()
            .unwrap()
            .iter()
            .all(|m| *m == Method::GET)
    );
}

#[tokio::test]
async fn expired_token_redirect_rate_limit_and_size() {
    let mock = Mock::start(coolify_routes()).await;
    let error = scan("coolify", &mock.url, "expired").await.unwrap_err();
    assert!(error.to_string().contains("expired"));
    assert!(!format!("{error:?}").contains(CANARY));

    // A token that expires part way through is fatal, not a partial result.
    mock.set("/api/v1/projects/p1/e1", &[(401, json!(CANARY))]);
    assert!(scan("coolify", &mock.url, TOKEN).await.is_err());

    mock.set("/api/v1/version", &[(302, json!(""))]);
    let error = scan("coolify", &mock.url, TOKEN).await.unwrap_err();
    assert!(error.to_string().contains("redirected"));

    let mock = Mock::start(coolify_routes()).await;
    mock.set("/api/v1/projects", &[(429, json!("")), (200, json!([]))]);
    mock.set("/api/v1/applications", &[(429, json!(""))]);
    mock.set(
        "/api/v1/services",
        &[(200, json!("x".repeat(9 * 1024 * 1024)))],
    );
    mock.set(
        "/api/v1/databases",
        &[(200, json!({"data": [], "next_page_url": "x"}))],
    );
    let inventory = scan("coolify", &mock.url, TOKEN).await.unwrap();
    let codes = codes(&inventory);
    assert!(codes.contains(&("rate_limited", "applications")));
    assert!(codes.contains(&("response_too_large", "services")));
    assert!(codes.contains(&("unexpected_response", "databases")));
    assert!(!codes.iter().any(|(_, a)| *a == "projects"));
}

#[tokio::test]
async fn endpoint_policy() {
    for url in [
        "ftp://example.com",
        "http://10.0.0.5:8000",
        "https://169.254.169.254",
        "https://[::ffff:169.254.169.254]",
        "https://[fd00:ec2::254]",
        "https://100.100.100.200",
        "https://metadata.google.internal.",
        "https://user:pw@example.com",
        "https://example.com/?token=x",
    ] {
        let error = scan("coolify", url, TOKEN).await.unwrap_err();
        assert!(!error.to_string().contains("pw@"), "{url}");
        assert!(
            !error.to_string().contains("reached"),
            "{url} was contacted: {error}"
        );
    }
    let private = parse_endpoint("https://10.0.0.5:8000").unwrap();
    assert!(check_addresses(private.scheme(), &["10.0.0.5:8000".parse().unwrap()]).is_ok());
    assert!(check_addresses("https", &["169.254.1.1:443".parse().unwrap()]).is_err());
}

fn dokploy_routes(tasks: Value) -> Vec<(&'static str, Value)> {
    let env = format!(
        "# note\nPLAIN={CANARY}\nPEM=\"-----BEGIN\n{CANARY}=\n-----END\"\nLINK=${{{{project.REGION}}}}\n"
    );
    vec![
        (
            "/api/project.all",
            json!([{"projectId": "p1", "name": "shop", "environments": [{
                "environmentId": "e1", "name": "production",
                "applications": [{"applicationId": "a1", "name": "api"}],
                "compose": [{"composeId": "c1", "name": "stack"}],
                "postgres": [{"postgresId": "pg1", "name": "db"}],
            }]}]),
        ),
        ("/api/settings.getDokployVersion", json!("v0.25.0")),
        (
            "/api/server.all",
            json!([{"serverId": "s2", "name": "remote"}]),
        ),
        (
            "/api/project.one?projectId=p1",
            json!({"env": format!("REGION={CANARY}")}),
        ),
        ("/api/environment.one?environmentId=e1", json!({"env": ""})),
        (
            "/api/application.one?applicationId=a1",
            json!({
                "appName": "api-x1", "env": env, "password": CANARY, "buildSecrets": CANARY,
                "buildType": "dockerfile", "replicas": 3, "autoDeploy": true,
                "customGitUrl": "git@git.example.com:o/r.git", "customGitBranch": "main",
                "domains": [{"host": "api.example.com", "https": true, "path": "/"}],
                "mounts": [{"type": "volume", "volumeName": "files", "mountPath": "/files", "content": CANARY}],
            }),
        ),
        (
            "/api/compose.one?composeId=c1",
            json!({
                "appName": "stack-y1", "composeType": "stack", "serverId": "s2", "env": "",
                "composeFile": format!("services:\n  web:\n    command: {CANARY}\nsecrets:\n  k:\n    external: true\n"),
            }),
        ),
        (
            "/api/postgres.one?postgresId=pg1",
            json!({"databasePassword": CANARY, "dockerImage": "postgres:17", "env": null}),
        ),
        (
            "/api/schedule.list?id=a1&scheduleType=application",
            json!([{"name": "job", "cronExpression": "* * * * *", "script": CANARY}]),
        ),
        ("/api/schedule.list?id=c1&scheduleType=compose", json!([])),
        ("/api/schedule.list?id=pg1&scheduleType=postgres", json!([])),
        (
            "/api/docker.getServiceContainersByAppName?appName=api-x1",
            tasks,
        ),
    ]
}

fn tasks(id: &str) -> Value {
    json!([
        {"containerId": id, "name": "api-x1.1", "state": "running", "node": "manager"},
        {"containerId": "old", "name": "\\_ api-x1.1", "state": "shutdown", "node": "manager"},
    ])
}

const STACK_TASKS: &str = "/api/docker.getStackContainersByAppName?appName=stack-y1&serverId=s2";

#[tokio::test]
async fn dokploy_reconciles_tasks_and_redacts() {
    let mock = Mock::start(dokploy_routes(tasks("first"))).await;
    mock.set(
        STACK_TASKS,
        &[(
            200,
            json!([
                {"name": "stack-y1_web.1", "state": "running", "node": "a"},
                {"name": "stack-y1_web.2", "state": "running", "node": "b"},
                {"name": "stack-y1_web.3", "state": "running", "node": "b"},
            ]),
        )],
    );
    let first = scan("dokploy", &format!("{}/api", mock.url), TOKEN)
        .await
        .unwrap();
    let out = serde_json::to_string(&first).unwrap();
    assert!(!out.contains(CANARY), "{out}");

    mock.set(
        "/api/docker.getServiceContainersByAppName?appName=api-x1",
        &[(200, tasks("replacement"))],
    );
    let second = scan("dokploy", &mock.url, TOKEN).await.unwrap();
    assert_eq!(out, serde_json::to_string(&second).unwrap());

    let find = |id: &str| first.resources.iter().find(|r| r.native_id == id).unwrap();
    let api = find("a1");
    assert_eq!(api.tasks.len(), 1);
    assert_eq!(
        (api.tasks[0].service.as_str(), api.tasks[0].running),
        ("api-x1", 1)
    );
    assert_eq!(api.desired_replicas, Some(3));
    let keys: Vec<_> = api
        .variables
        .iter()
        .map(|v| (v.key.as_str(), v.value))
        .collect();
    assert_eq!(
        keys,
        [
            ("LINK", "reference"),
            ("PEM", "present"),
            ("PLAIN", "present")
        ]
    );
    let stack = find("c1");
    assert_eq!(stack.desired_replicas, Some(3));
    assert_eq!(stack.tasks[0].service, "stack-y1_web");
    assert_eq!(stack.manual, ["multi_node", "swarm_secrets_unavailable"]);
    assert_eq!(find("pg1").image.as_deref(), Some("postgres:17"));
}

#[tokio::test]
async fn dokploy_unreachable_node_and_denied_service() {
    let mock = Mock::start(dokploy_routes(tasks("t"))).await;
    mock.set(STACK_TASKS, &[(200, json!([]))]);
    mock.set("/api/postgres.one?postgresId=pg1", &[(403, json!(CANARY))]);
    let inventory = scan("dokploy", &mock.url, TOKEN).await.unwrap();
    let codes = codes(&inventory);
    assert!(codes.contains(&("tasks_unknown", "compose c1")));
    assert!(codes.contains(&("access_denied", "postgres pg1")));
    // Denied details never remove the resource from the report.
    assert!(inventory.resources.iter().any(|r| r.native_id == "pg1"));
    assert!(scan("dokploy", &mock.url, "expired").await.is_err());
}

#[test]
fn scan_future_is_send() {
    fn send<T: Send>(_: T) {}
    send(scan("coolify", "https://example.com", TOKEN));
}
