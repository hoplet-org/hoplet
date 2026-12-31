use hoplet_api::{McpActionRule, McpCapability, McpEnvironment, McpPolicyPreset, McpScopePolicy};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::{
    crypto, remote_mcp,
    state::{AppState, now, test_support, ts},
};

struct Server {
    _dir: tempfile::TempDir,
    state: AppState,
    base: String,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

const SCHEMA: &str = "
    INSERT INTO projects (id, org_id, name, slug) VALUES ('other', 'org', 'Other', 'other');
    INSERT INTO apps (id, org_id, project_id, name, slug, environment, source_kind, image, port, status, webhook_secret, memory_mb)
      VALUES ('prod', 'org', 'project', 'web', 'web', 'production', 'image', 'nginx', 80, 'stopped', 'x', 256),
             ('stage', 'org', 'project', 'stage', 'stage', 'staging', 'image', 'nginx', 80, 'stopped', 'x', 256),
             ('secret', 'org', 'other', 'secret', 'secret', 'production', 'image', 'nginx', 80, 'stopped', 'x', 256);
    INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, image, port, status, webhook_secret, parent_app_id, preview_name)
      VALUES ('pre', 'org', 'project', 'web-pr', 'web-pr', 'image', 'nginx', 80, 'stopped', 'x', 'prod', 'pr');
    INSERT INTO oauth_clients (client_id, source, name, redirect_uris, auth_method, created_at)
      VALUES ('client', 'dynamic', 'Agent', '[\"https://client.example/cb\"]', 'none', '2026-01-01T00:00:00.000Z');
";

async fn server() -> Server {
    server_with_mode(hoplet_api::ServerMode::Headless).await
}

async fn server_with_mode(mode: hoplet_api::ServerMode) -> Server {
    let (dir, mut state, _, listener) = test_support::test_state_with_listener().await;
    std::sync::Arc::make_mut(&mut state.config).mode = mode;
    sqlx::raw_sql(SCHEMA).execute(&state.db).await.unwrap();
    remote_mcp::set_enabled(&state.db, true).await.unwrap();
    let (base, task) = test_support::serve_on(listener, crate::routes::app(state.clone()));
    Server {
        _dir: dir,
        state,
        base,
        task,
    }
}

impl Server {
    /// An OAuth connection with `role` and `policy`; returns its access token.
    async fn connect(&self, id: &str, role: &str, policy: Option<&McpScopePolicy>) -> String {
        let token = format!("hoplet_oa_{}", crypto::random_token(16));
        let exp = ts(time::OffsetDateTime::now_utc() + time::Duration::hours(1));
        sqlx::query(
            "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
             VALUES (?, 'org', 'owner', ?, ?, 'hoplet_mcp', ?, 'oauth')",
        )
        .bind(id)
        .bind(id)
        .bind(format!("oauth:{id}"))
        .bind(role)
        .execute(&self.state.db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO oauth_connections (token_id, client_id, client_host, resource, scope_policy)
             VALUES (?, 'client', 'client.example', ?, ?)",
        )
        .bind(id)
        .bind(format!("{}/mcp", self.base))
        .bind(policy.map(|p| serde_json::to_string(p).unwrap()))
        .execute(&self.state.db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO oauth_tokens (token_hash, token_id, kind, expires_at, created_at)
             VALUES (?, ?, 'access', ?, ?)",
        )
        .bind(crypto::hash_token(&token))
        .bind(id)
        .bind(exp)
        .bind(now())
        .execute(&self.state.db)
        .await
        .unwrap();
        token
    }

    /// A REST call as the MCP loopback client makes it.
    async fn call(
        &self,
        token: &str,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = reqwest::Client::new()
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(token)
            .header(remote_mcp::INTERNAL_HEADER, remote_mcp::internal_secret());
        if let Some(body) = body {
            req = req.json(&body);
        }
        let res = req.send().await.unwrap();
        let status = res.status();
        let text = res.text().await.unwrap();
        (
            status,
            serde_json::from_str(&text).unwrap_or(Value::String(text)),
        )
    }

    async fn sql(&self, sql: &'static str) {
        sqlx::raw_sql(sql).execute(&self.state.db).await.unwrap();
    }

    async fn get(&self, token: &str, path: &str) -> (StatusCode, Value) {
        self.call(token, Method::GET, path, None).await
    }

    async fn mcp(&self, token: &str, method: &str, params: Value) -> (StatusCode, Value) {
        let res = reqwest::Client::new()
            .post(format!("{}/mcp", self.base))
            .bearer_auth(token)
            .header("accept", "application/json")
            .json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
            .send()
            .await
            .unwrap();
        (res.status(), res.json().await.unwrap())
    }
}

fn policy(preset: McpPolicyPreset, projects: &[&str]) -> McpScopePolicy {
    crate::scope::expand(McpScopePolicy {
        preset,
        project_ids: Some(projects.iter().map(|p| p.to_string()).collect()),
        environments: vec![],
        capabilities: vec![],
        approvals: Default::default(),
        preview_ram_limit_mb: None,
        max_previews: None,
        expires_at: None,
    })
}

fn denied(res: &(StatusCode, Value)) -> bool {
    res.0 == StatusCode::FORBIDDEN && res.1["error"]["code"] == "insufficient_scope"
}

fn ids(res: &(StatusCode, Value)) -> Vec<String> {
    let mut ids: Vec<String> = res
        .1
        .as_array()
        .unwrap_or_else(|| panic!("not a list: {res:?}"))
        .iter()
        .map(|v| v["id"].as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn observer_reads_its_project_and_changes_nothing() {
    let s = server().await;
    let p = policy(McpPolicyPreset::Observer, &["project"]);
    let t = s.connect("c", "admin", Some(&p)).await;
    assert_eq!(
        ids(&s.get(&t, "/api/v1/apps").await),
        ["pre", "prod", "stage"]
    );
    assert_eq!(ids(&s.get(&t, "/api/v1/projects").await), ["project"]);
    assert_eq!(s.get(&t, "/api/v1/apps/prod").await.0, StatusCode::OK);
    for (m, path) in [
        (Method::POST, "/api/v1/apps/prod/deploy"),
        (Method::POST, "/api/v1/apps/prod/restart"),
        (Method::DELETE, "/api/v1/apps/pre"),
        (Method::POST, "/api/v1/apps/prod/previews"),
    ] {
        let res = s.call(&t, m, path, Some(json!({}))).await;
        assert!(denied(&res), "{path}: {res:?}");
    }
}

#[tokio::test]
async fn project_scope_cannot_be_escaped() {
    let s = server().await;
    let p = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    let t = s.connect("c", "admin", Some(&p)).await;
    assert!(!ids(&s.get(&t, "/api/v1/apps").await).contains(&"secret".to_owned()));
    assert!(
        denied(&s.get(&t, "/api/v1/apps?project_id=other").await)
            || ids(&s.get(&t, "/api/v1/apps?project_id=other").await).is_empty()
    );
    for path in [
        "/api/v1/apps/secret",
        "/api/v1/apps/secret/env",
        "/api/v1/apps/secret/logs",
        "/api/v1/apps/secret/previews",
        "/api/v1/projects/other/spec",
        "/api/v1/projects/other/secrets",
    ] {
        let res = s.get(&t, path).await;
        assert!(denied(&res), "{path}: {res:?}");
    }
    let create =
        json!({"project_id":"other","name":"x","source_kind":"image","image":"nginx","port":80});
    assert!(denied(
        &s.call(&t, Method::POST, "/api/v1/apps", Some(create)).await
    ));
    let db = json!({"project_id":"other","name":"x","engine":"redis"});
    assert!(denied(
        &s.call(&t, Method::POST, "/api/v1/databases", Some(db))
            .await
    ));
    let plan = json!({"toml":"version = 2\n"});
    assert!(denied(
        &s.call(
            &t,
            Method::POST,
            "/api/v1/projects/other/spec/plan",
            Some(plan)
        )
        .await
    ));
}

#[tokio::test]
async fn routes_without_a_rule_are_denied() {
    let s = server().await;
    let mut p = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    p.approvals.destructive = McpActionRule::Allow;
    let t = s.connect("c", "admin", Some(&p)).await;
    for (m, path) in [
        (Method::GET, "/api/v1/tokens"),
        (Method::GET, "/api/v1/audit"),
        (Method::GET, "/api/v1/members"),
        (Method::GET, "/api/v1/events"),
        (Method::GET, "/api/v1/mcp/connections"),
        (Method::PATCH, "/api/v1/mcp/connections/c"),
        (Method::PUT, "/api/v1/system/mcp-policy"),
        (Method::GET, "/api/v1/apps/prod/webhook"),
        (Method::POST, "/api/v1/apps/prod/env/KEY/reveal"),
        (Method::POST, "/api/v1/projects/project/secrets/reveal/a"),
        (
            Method::POST,
            "/api/v1/projects/project/spec/plans/x/approve",
        ),
        (
            Method::POST,
            "/api/v1/projects/project/spec/plans/x/approve-and-apply",
        ),
        (Method::POST, "/api/v1/system/snapshot/restore"),
    ] {
        let res = s.call(&t, m.clone(), path, Some(json!({}))).await;
        assert!(denied(&res), "{m} {path}: {res:?}");
    }
}

#[tokio::test]
async fn environment_filter_and_live_edit() {
    let s = server().await;
    let mut p = policy(McpPolicyPreset::Custom, &["project"]);
    p.capabilities = vec![McpCapability::AppsRead, McpCapability::AppsRestart];
    p.environments = vec![McpEnvironment::Staging];
    let t = s.connect("c", "admin", Some(&p)).await;
    assert_eq!(ids(&s.get(&t, "/api/v1/apps").await), ["stage"]);
    assert!(denied(
        &s.call(&t, Method::POST, "/api/v1/apps/prod/restart", None)
            .await
    ));
    assert!(denied(&s.get(&t, "/api/v1/apps/pre").await));
    assert_eq!(s.get(&t, "/api/v1/apps/stage").await.0, StatusCode::OK);

    p.environments = vec![McpEnvironment::Production];
    sqlx::query("UPDATE oauth_connections SET scope_policy = ? WHERE token_id = 'c'")
        .bind(serde_json::to_string(&p).unwrap())
        .execute(&s.state.db)
        .await
        .unwrap();
    assert!(denied(&s.get(&t, "/api/v1/apps/stage").await));
    assert_eq!(s.get(&t, "/api/v1/apps/prod").await.0, StatusCode::OK);
}

#[tokio::test]
async fn unreadable_policy_fails_closed() {
    let s = server().await;
    let p = policy(McpPolicyPreset::Observer, &["project"]);
    let t = s.connect("c", "admin", Some(&p)).await;
    sqlx::query("UPDATE oauth_connections SET scope_policy = '{}'")
        .execute(&s.state.db)
        .await
        .unwrap();
    assert!(!s.get(&t, "/api/v1/apps").await.0.is_success());
}

#[tokio::test]
async fn connections_without_a_policy_keep_role_access() {
    let s = server().await;
    let t = s.connect("c", "admin", None).await;
    assert_eq!(ids(&s.get(&t, "/api/v1/apps").await).len(), 4);
}

#[tokio::test]
async fn preview_sandbox_manages_previews_only() {
    let s = server().await;
    let mut p = policy(McpPolicyPreset::PreviewSandbox, &["project"]);
    p.preview_ram_limit_mb = Some(512);
    let t = s.connect("c", "developer", Some(&p)).await;
    s.sql("UPDATE apps SET preview_connection_id = 'c' WHERE id = 'pre'")
        .await;
    for (path, body) in [
        ("/api/v1/apps/prod", json!({"memory_mb": 128})),
        ("/api/v1/apps/pre", json!({"memory_mb": 4096})),
        ("/api/v1/apps/pre", json!({"volumes": ["/data"]})),
    ] {
        let res = s.call(&t, Method::PATCH, path, Some(body)).await;
        assert!(denied(&res), "{path}: {res:?}");
    }
    let env = json!({"key":"A","value":"b"});
    assert!(denied(
        &s.call(&t, Method::PUT, "/api/v1/apps/prod/env", Some(env.clone()))
            .await
    ));
    // The sandbox holds no env:write, not even on its own preview.
    assert!(denied(
        &s.call(&t, Method::PUT, "/api/v1/apps/pre/env", Some(env))
            .await
    ));
    let domain = json!({"host":"evil.example.com"});
    assert!(denied(
        &s.call(&t, Method::POST, "/api/v1/apps/pre/domains", Some(domain))
            .await
    ));
    assert!(!denied(&s.get(&t, "/api/v1/previews/pre").await));
}

#[tokio::test]
async fn sensitive_actions_follow_the_rules() {
    let s = server().await;
    let mut p = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    let t = s.connect("c", "admin", Some(&p)).await;
    let res = s.call(&t, Method::DELETE, "/api/v1/apps/prod", None).await;
    assert!(denied(&res), "{res:?}");
    assert!(
        res.1["error"]["message"]
            .as_str()
            .unwrap()
            .contains("approval")
    );
    let ram = json!({"memory_mb": 1024});
    assert!(denied(
        &s.call(&t, Method::PATCH, "/api/v1/apps/prod", Some(ram.clone()))
            .await
    ));

    p.approvals.destructive = McpActionRule::Allow;
    p.approvals.ram_increase = McpActionRule::Allow;
    p.approvals.prod_deploy = McpActionRule::Block;
    sqlx::query("UPDATE oauth_connections SET scope_policy = ?")
        .bind(serde_json::to_string(&p).unwrap())
        .execute(&s.state.db)
        .await
        .unwrap();
    assert!(denied(
        &s.call(&t, Method::POST, "/api/v1/apps/prod/deploy", None)
            .await
    ));
    assert!(denied(
        &s.call(&t, Method::DELETE, "/api/v1/apps/prod", None).await
    ));
    assert!(!denied(
        &s.call(&t, Method::PATCH, "/api/v1/apps/stage", Some(ram))
            .await
    ));
}

#[tokio::test]
async fn plans_cannot_reach_what_the_policy_excludes() {
    let s = server().await;
    let mut p = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    let t = s.connect("c", "admin", Some(&p)).await;
    // Remove the production service `web` from the head spec.
    let spec = s.get(&t, "/api/v1/projects/project/spec").await.1;
    let mut proposed = spec["spec"].clone();
    proposed["services"].as_object_mut().unwrap().remove("web");
    let path = "/api/v1/projects/project/spec/plan";
    let res = s
        .call(
            &t,
            Method::POST,
            path,
            Some(json!({"spec": proposed, "origin": "mcp"})),
        )
        .await;
    assert_eq!(res.0, StatusCode::OK, "{res:?}");
    assert_eq!(res.1["requires_approval"], true);
    let plan_id = res.1["id"].clone();

    // Tightening after planning still applies at apply time.
    p.approvals.destructive = McpActionRule::Block;
    sqlx::query("UPDATE oauth_connections SET scope_policy = ?")
        .bind(serde_json::to_string(&p).unwrap())
        .execute(&s.state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE spec_plans SET approval_status = 'approved'")
        .execute(&s.state.db)
        .await
        .unwrap();
    let apply = json!({"plan_id": plan_id, "expected_head": res.1["head_revision"]});
    let res = s
        .call(
            &t,
            Method::POST,
            "/api/v1/projects/project/spec/apply",
            Some(apply),
        )
        .await;
    assert!(denied(&res), "{res:?}");
    let res = s
        .call(
            &t,
            Method::POST,
            path,
            Some(json!({"spec": proposed, "origin": "mcp"})),
        )
        .await;
    assert!(denied(&res), "{res:?}");
}

#[tokio::test]
async fn discovery_and_calls_follow_the_policy() {
    let s = server().await;
    let p = policy(McpPolicyPreset::Observer, &["project"]);
    let t = s.connect("c", "admin", Some(&p)).await;
    let (_, list) = s.mcp(&t, "tools/list", json!({})).await;
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"list_apps"), "{names:?}");
    for hidden in [
        "deploy_app",
        "delete_database",
        "restore_server_snapshot",
        "set_env",
    ] {
        assert!(!names.contains(&hidden), "{hidden} is listed");
    }
    let (status, res) = s
        .mcp(
            &t,
            "tools/call",
            json!({"name":"deploy_app","arguments":{"app":"prod"}}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{res}");
    assert!(
        res["error"]["message"]
            .as_str()
            .unwrap()
            .contains("apps:deploy"),
        "{res}"
    );

    let mut logs = p.clone();
    logs.preset = McpPolicyPreset::Custom;
    logs.capabilities = vec![McpCapability::AppsRead];
    let t = s.connect("d", "admin", Some(&logs)).await;
    let (_, list) = s.mcp(&t, "resources/templates/list", json!({})).await;
    let text = list["result"]["resourceTemplates"].to_string();
    assert!(
        text.contains("/status") && !text.contains("/logs"),
        "{text}"
    );
}

#[test]
fn presets_are_server_defined() {
    let mut p = policy(McpPolicyPreset::Observer, &["project"]);
    p.capabilities.push(McpCapability::EnvWrite);
    let p = crate::scope::expand(p);
    assert!(!p.capabilities.contains(&McpCapability::EnvWrite));
    assert_eq!(p.approvals.destructive, McpActionRule::Block);
    let dev = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    assert_eq!(dev.approvals.destructive, McpActionRule::RequireApproval);
}

#[tokio::test]
async fn expired_connections_stop_working_and_cannot_refresh() {
    let s = server().await;
    let t = s.connect("c", "admin", None).await;
    sqlx::query("UPDATE api_tokens SET expires_at = '2020-01-01T00:00:00.000Z' WHERE id = 'c'")
        .execute(&s.state.db)
        .await
        .unwrap();
    assert_eq!(s.get(&t, "/api/v1/apps").await.0, StatusCode::UNAUTHORIZED);
    sqlx::query(
        "INSERT INTO oauth_tokens (token_hash, token_id, kind, expires_at, created_at)
         VALUES (?, 'c', 'refresh', '2099-01-01T00:00:00.000Z', ?)",
    )
    .bind(crypto::hash_token("refresh"))
    .bind(now())
    .execute(&s.state.db)
    .await
    .unwrap();
    let client = crate::oauth::authenticate_client(&s.state.db, "client", "none", None)
        .await
        .unwrap();
    let res = crate::oauth::exchange_refresh_token(
        &s.state, &client, "refresh", None, None, &s.base, None,
    )
    .await;
    assert!(res.is_err(), "{res:?}");
}

#[tokio::test]
async fn previews_of_other_clients_and_legacy_previews_are_read_only() {
    let s = server().await;
    let p = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    let t = s.connect("c", "admin", Some(&p)).await;
    s.connect("other", "admin", None).await;
    for owner in [None, Some("other")] {
        sqlx::query("UPDATE apps SET preview_connection_id = ? WHERE id = 'pre'")
            .bind(owner)
            .execute(&s.state.db)
            .await
            .unwrap();
        for (m, path) in [
            (Method::POST, "/api/v1/apps/pre/deploy"),
            (Method::POST, "/api/v1/apps/pre/restart"),
            (Method::PATCH, "/api/v1/apps/pre"),
            (Method::DELETE, "/api/v1/apps/pre"),
            (Method::PUT, "/api/v1/apps/pre/env"),
            (Method::DELETE, "/api/v1/apps/pre/env/A"),
            (Method::POST, "/api/v1/apps/pre/domains"),
            (Method::POST, "/api/v1/previews/pre/extend"),
            (Method::DELETE, "/api/v1/previews/pre"),
        ] {
            let res = s.call(&t, m.clone(), path, Some(json!({}))).await;
            assert!(denied(&res), "{owner:?} {m} {path}: {res:?}");
        }
    }
}

#[tokio::test]
async fn partial_environments_cannot_read_project_wide_data() {
    let s = server().await;
    let mut p = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    p.preset = McpPolicyPreset::Custom;
    p.environments = vec![McpEnvironment::Staging];
    let t = s.connect("c", "admin", Some(&p)).await;
    for path in [
        "/api/v1/projects/project/spec",
        "/api/v1/projects/project/spec/revisions",
        "/api/v1/projects/project/spec/revisions/1",
        "/api/v1/projects/project/spec/plans",
        "/api/v1/projects/project/drift",
        "/api/v1/projects/project/secrets",
    ] {
        let res = s.get(&t, path).await;
        assert!(denied(&res), "{path}: {res:?}");
    }
    let plan = json!({"toml":"version = 2\n"});
    let res = s
        .call(
            &t,
            Method::POST,
            "/api/v1/projects/project/spec/plan",
            Some(plan),
        )
        .await;
    assert!(denied(&res), "{res:?}");
}

#[tokio::test]
async fn a_missing_or_expired_connection_never_becomes_unscoped() {
    let s = server().await;
    let mut p = policy(McpPolicyPreset::Observer, &["project"]);
    let t = s.connect("c", "admin", Some(&p)).await;
    p.expires_at = Some("2020-01-01T00:00:00.000Z".into());
    sqlx::query("UPDATE oauth_connections SET scope_policy = ?")
        .bind(serde_json::to_string(&p).unwrap())
        .execute(&s.state.db)
        .await
        .unwrap();
    assert_eq!(s.get(&t, "/api/v1/apps").await.0, StatusCode::UNAUTHORIZED);
    s.sql("DELETE FROM oauth_connections").await;
    assert_eq!(s.get(&t, "/api/v1/apps").await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_task_cannot_point_at_another_projects_plan() {
    let s = server().await;
    let p = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    let t = s.connect("c", "admin", Some(&p)).await;
    s.sql("INSERT INTO spec_plans (id, project_id, base_revision, head_revision, spec_json, ops_json, budget_json, validation_json, rendered_diff, requires_approval, approval_status, created_by, origin, created_at, expires_at, destructive_ops_json, rebuild_services_json)
           VALUES ('theirs', 'other', 0, 0, '{}', '[]', '{}', '[]', '', 1, 'pending', 'owner', 'mcp', '2026-01-01T00:00:00.000Z', '2099-01-01T00:00:00.000Z', '[]', '[]')").await;
    let body = json!({"tool":"hoplet_apply_config","plan_id":"theirs"});
    let res = s
        .call(&t, Method::POST, "/api/v1/mcp/tasks", Some(body))
        .await;
    assert!(denied(&res), "{res:?}");
}

#[tokio::test]
async fn approval_rules_queue_a_plan() {
    let s = server().await;
    let p = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    let t = s.connect("c", "admin", Some(&p)).await;
    // Give the head spec the services that exist in the database.
    let res = s.get(&t, "/api/v1/projects/project/spec").await;
    assert_eq!(res.0, StatusCode::OK, "{res:?}");
    let res = s.call(&t, Method::DELETE, "/api/v1/apps/prod", None).await;
    assert!(denied(&res), "{res:?}");
    let message = res.1["error"]["message"].as_str().unwrap();
    assert!(message.contains("queued as plan pln_"), "{message}");
    let queued: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM spec_plans WHERE project_id = 'project' AND approval_status = 'pending'",
    )
    .fetch_one(&s.state.db)
    .await
    .unwrap();
    assert_eq!(queued, 1);
}

fn custom(capabilities: &[McpCapability]) -> McpScopePolicy {
    let mut p = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    p.preset = McpPolicyPreset::Custom;
    p.capabilities = capabilities.to_vec();
    p
}

fn plan_body(spec: &Value) -> Option<Value> {
    Some(json!({"spec": spec, "origin": "mcp"}))
}

const PLAN: &str = "/api/v1/projects/project/spec/plan";

#[tokio::test]
async fn environment_values_need_env_write() {
    let s = server().await;
    let p = custom(&[McpCapability::AppsRead, McpCapability::AppsDeploy]);
    let t = s.connect("c", "admin", Some(&p)).await;
    let base =
        json!({"project_id":"project","name":"n","source_kind":"image","image":"nginx","port":80});
    for (field, value) in [
        ("env", json!([{"key":"A","value":"${db.DATABASE_URL}"}])),
        ("build_env", json!({"A":"vault:prod/KEY"})),
    ] {
        let mut body = base.clone();
        body[field] = value;
        let res = s.call(&t, Method::POST, "/api/v1/apps", Some(body)).await;
        assert!(denied(&res), "{field}: {res:?}");
    }
    let patch = json!({"build_env":{"A":"${db.DATABASE_URL}"}});
    let res = s
        .call(&t, Method::PATCH, "/api/v1/apps/stage", Some(patch))
        .await;
    assert!(denied(&res), "{res:?}");

    let head = s.get(&t, "/api/v1/projects/project/spec").await.1;
    for field in ["env", "build_env"] {
        let mut spec = head["spec"].clone();
        spec["services"]["stage"][field] = json!({"A":"b"});
        let res = s.call(&t, Method::POST, PLAN, plan_body(&spec)).await;
        assert!(denied(&res), "{field}: {res:?}");
        let message = res.1["error"]["message"].as_str().unwrap();
        assert!(message.contains("env:write"), "{message}");
    }
}

#[tokio::test]
async fn ram_increases_compare_effective_limits() {
    let s = server().await;
    let mut p = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    p.approvals.ram_increase = McpActionRule::Block;
    let t = s.connect("c", "admin", Some(&p)).await;
    s.sql("UPDATE apps SET memory_mb = NULL WHERE id = 'stage'")
        .await;
    // NULL is the 512 MB default; zero is no limit at all.
    for memory in [1024, 0] {
        let body = json!({"memory_mb": memory});
        let res = s
            .call(&t, Method::PATCH, "/api/v1/apps/stage", Some(body))
            .await;
        assert!(denied(&res), "{memory}: {res:?}");
    }
    let body = json!({"memory_mb": 512});
    let res = s
        .call(&t, Method::PATCH, "/api/v1/apps/stage", Some(body))
        .await;
    assert!(!denied(&res), "{res:?}");

    // Dropping a limit below the default in a plan is an increase too.
    s.sql("UPDATE apps SET memory_mb = 128 WHERE id = 'stage'")
        .await;
    let mut spec = s.get(&t, "/api/v1/projects/project/spec").await.1["spec"].clone();
    spec["services"]["stage"]
        .as_object_mut()
        .unwrap()
        .remove("memory");
    let res = s.call(&t, Method::POST, PLAN, plan_body(&spec)).await;
    assert!(denied(&res), "{res:?}");

    let db = json!({"project_id":"project","name":"big","engine":"redis","memory_mb":4096});
    let res = s
        .call(&t, Method::POST, "/api/v1/databases", Some(db))
        .await;
    assert!(denied(&res), "{res:?}");
}

#[tokio::test]
async fn preview_memory_cannot_be_patched() {
    let s = server().await;
    let p = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    let t = s.connect("c", "admin", Some(&p)).await;
    s.sql("UPDATE apps SET preview_connection_id = 'c' WHERE id = 'pre'")
        .await;
    for body in [json!({"memory_mb":64}), json!({"memory_high_mb":64})] {
        let res = s
            .call(&t, Method::PATCH, "/api/v1/apps/pre", Some(body))
            .await;
        assert!(denied(&res), "{res:?}");
        let message = res.1["error"]["message"].as_str().unwrap();
        assert!(message.contains("create_ephemeral_preview"), "{message}");
    }
}

#[tokio::test]
async fn scoped_restore_requests_human_review_before_touching_the_database() {
    let s = server_with_mode(hoplet_api::ServerMode::Full).await;
    s.sql("INSERT INTO databases (id, org_id, project_id, name, slug, engine, version, volume, db_name, username, password_enc, status)
        VALUES ('db1', 'org', 'project', 'records', 'records', 'postgres', '17', 'data', 'records', 'records', 'enc', 'running');
        INSERT INTO backups (id, org_id, database_id, status, path, size_bytes, finished_at)
        VALUES ('b1','org','db1','ok','unused.dump',42,'2026-12-25T01:00:00.000Z');").await;
    let policy = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    let scoped = s.connect("reviewer", "developer", Some(&policy)).await;
    let legacy = s.connect("legacy", "developer", None).await;
    let args = json!({"name":"restore_backup","arguments":{"backup_id":"b1"}});
    let (status, _) = s.mcp(&legacy, "tools/call", args.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, list) = s.mcp(&scoped, "tools/list", json!({})).await;
    let tools = list["result"]["tools"].as_array().unwrap();
    let restore = tools
        .iter()
        .find(|t| t["name"] == "restore_backup")
        .unwrap();
    assert_eq!(restore["securitySchemes"][0]["scopes"][0], "mcp:write");
    assert!(tools.iter().all(|t| t["name"] != "delete_backup"));
    let (_, result) = s.mcp(&scoped, "tools/call", args).await;
    let pending = &result["result"]["structuredContent"];
    assert_eq!(pending["status"], "pending_approval", "{result:?}");
    assert_eq!(pending["backup_id"], "b1");
    let id = pending["plan_id"].as_str().unwrap();
    assert!(
        pending["approval_url"]
            .as_str()
            .unwrap()
            .ends_with(&format!("/approvals/{id}"))
    );
    let (status, _) = s
        .call(
            &scoped,
            Method::POST,
            &format!("/api/v1/approvals/{id}/decide"),
            Some(json!({"decision":"approve"})),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let card = crate::approvals::get(&s.state, "org", id).await.unwrap();
    assert_eq!(card.status, hoplet_api::ApprovalStatus::Pending);
    assert!(!card.destructive_ops.is_empty());
    // A tracked retry sees the same decision, without creating another request.
    let (_, started) = s
        .mcp(
            &scoped,
            "tools/call",
            json!({
                "name":"restore_backup","arguments":{"backup_id":"b1"},"task":{}
            }),
        )
        .await;
    let tid = started["result"]["task"]["taskId"]
        .as_str()
        .unwrap_or_else(|| panic!("{started}"));
    let waiting = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let (_, reply) = s.mcp(&scoped, "tasks/get", json!({"taskId":tid})).await;
            if reply["result"]["status"] != "working" {
                break reply;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(waiting["result"]["status"], "input_required", "{waiting}");
    assert_eq!(waiting["result"]["approval_url"], pending["approval_url"]);
    assert_eq!(waiting["result"]["plan_id"], id);
    let (status, decision) = s
        .call(
            test_support::TOKEN,
            Method::POST,
            &format!("/api/v1/approvals/{id}/decide"),
            Some(json!({"decision":"reject","reason":"Wrong recovery point"})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{decision}");
    let (_, rejected) = s.mcp(&scoped, "tasks/get", json!({"taskId":tid})).await;
    assert_eq!(rejected["result"]["status"], "failed", "{rejected}");
    assert_eq!(
        rejected["result"]["reason"], "Wrong recovery point",
        "{rejected}"
    );
    let (_, retry) = s
        .mcp(
            &scoped,
            "tools/call",
            json!({"name":"restore_backup","arguments":{"backup_id":"b1","approval_id":id}}),
        )
        .await;
    assert_eq!(retry["result"]["isError"], true, "{retry}");
    assert!(
        retry.to_string().contains("Wrong recovery point"),
        "{retry}"
    );
    // Production changes can independently trigger human review.
    let mut production = policy.clone();
    production.preset = McpPolicyPreset::Custom;
    production.approvals.destructive = McpActionRule::Allow;
    production.approvals.prod_deploy = McpActionRule::RequireApproval;
    production.environments = vec![McpEnvironment::Production];
    let prod = s.connect("prod-only", "developer", Some(&production)).await;
    let (_, reply) = s
        .mcp(
            &prod,
            "tools/call",
            json!({"name":"restore_backup","arguments":{"backup_id":"b1"}}),
        )
        .await;
    assert_eq!(
        reply["result"]["structuredContent"]["status"], "pending_approval",
        "{reply}"
    );
    let busy: Option<String> = sqlx::query_scalar("SELECT busy_op FROM databases WHERE id='db1'")
        .fetch_one(&s.state.db)
        .await
        .unwrap();
    assert_eq!(busy, None);
}

#[test]
fn discovery_omits_tools_with_no_permitted_environment() {
    let mut p = policy(McpPolicyPreset::ProjectDeveloper, &["project"]);
    p.environments = vec![McpEnvironment::Staging];
    for name in [
        "create_ephemeral_preview",
        "extend_preview_ttl",
        "delete_preview",
        "restore_backup",
        "list_databases",
    ] {
        assert!(!super::tool_allowed(&p, name), "{name}");
    }
    p.environments = vec![McpEnvironment::Production];
    assert!(super::tool_allowed(&p, "restore_backup"));
    p.approvals.prod_deploy = McpActionRule::Block;
    assert!(!super::tool_allowed(&p, "restore_backup"));
    p.environments = vec![McpEnvironment::Preview];
    assert!(super::tool_allowed(&p, "create_ephemeral_preview"));
}

#[tokio::test]
async fn env_read_keys_does_not_return_plain_values() {
    let s = server().await;
    sqlx::query("INSERT INTO env_vars (id, org_id, app_id, key, value_enc, is_secret) VALUES ('e', 'org', 'prod', 'COLOR', ?, 0)")
        .bind(s.state.vault.encrypt("blue").unwrap()).execute(&s.state.db).await.unwrap();
    let p = policy(McpPolicyPreset::Observer, &["project"]);
    let scoped = s.connect("scoped", "viewer", Some(&p)).await;
    let legacy = s.connect("legacy", "viewer", None).await;
    let path = "/api/v1/apps/prod/env";
    let (status, vars) = s.get(&scoped, path).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(vars[0]["key"], "COLOR");
    assert!(vars[0]["value"].is_null());
    assert_eq!(s.get(&legacy, path).await.1[0]["value"], "blue");
}

#[path = "isolation_tests.rs"]
mod isolation;
