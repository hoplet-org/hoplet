use std::sync::{Arc, Mutex};

use hoplet_api::{McpActionRule, McpPolicyPreset, McpScopePolicy};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::{
    crypto,
    data_safety_tests::{Engine, server},
    remote_mcp,
    state::{AppState, now, ts},
};

const HUMAN: &str = "hoplet_human_device_token";

struct Harness {
    _dir: tempfile::TempDir,
    state: AppState,
    engine: Arc<Mutex<Engine>>,
    base: String,
    backup: String,
}

fn policy() -> McpScopePolicy {
    crate::scope::expand(McpScopePolicy {
        preset: McpPolicyPreset::ProjectDeveloper,
        project_ids: Some(vec!["p1".into()]),
        environments: vec![],
        capabilities: vec![],
        approvals: Default::default(),
        preview_ram_limit_mb: None,
        max_previews: None,
        expires_at: None,
    })
}

async fn harness() -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let (state, engine) = server(dir.path()).await;
    for sql in [
        "INSERT INTO users (id, email, name, password_hash) VALUES ('owner', 'o@example.test', 'O', 'x')",
        "INSERT INTO memberships (org_id, user_id, role) VALUES ('org1', 'owner', 'owner')",
        "INSERT INTO oauth_clients (client_id, source, name, redirect_uris, auth_method, created_at)
         VALUES ('client', 'dynamic', 'Agent', '[]', 'none', '2026-01-01T00:00:00.000Z')",
    ] {
        sqlx::query(sql).execute(&state.db).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO databases (id, org_id, project_id, name, slug, engine, version, volume,
                                db_name, username, password_enc, status, container_id, created_at)
         VALUES ('db1', 'org1', 'p1', 'records', 'records', 'postgres', '17', 'v', 'records',
                 'records', ?, 'running', 'c1', '2026-01-01T00:00:00.000Z')",
    )
    .bind(state.vault.encrypt("pw").unwrap())
    .execute(&state.db)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
         VALUES ('human', 'org1', 'owner', 'laptop', ?, 'hoplet_x', 'owner', 'device')",
    )
    .bind(crypto::hash_token(HUMAN))
    .execute(&state.db)
    .await
    .unwrap();
    remote_mcp::set_enabled(&state.db, true).await.unwrap();
    let (base, _) = crate::state::test_support::serve(crate::routes::app(state.clone())).await;
    let mut h = Harness {
        _dir: dir,
        state,
        engine,
        base,
        backup: String::new(),
    };
    let (status, made) = h
        .call(HUMAN, Method::POST, "/api/v1/databases/db1/backups", None)
        .await;
    assert!(status.is_success(), "{made}");
    h.backup = made["id"].as_str().unwrap().to_owned();
    for _ in 0..200 {
        let status: String = sqlx::query_scalar("SELECT status FROM backups WHERE id = ?")
            .bind(&h.backup)
            .fetch_one(&h.state.db)
            .await
            .unwrap();
        if status == "ok" {
            return h;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the backup did not finish");
}

impl Harness {
    async fn connect(&self, id: &str, policy: Option<&McpScopePolicy>) -> String {
        let token = format!("hoplet_oa_{}", crypto::random_token(16));
        sqlx::query(
            "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
             VALUES (?, 'org1', 'owner', ?, ?, 'hoplet_mcp', 'developer', 'oauth')",
        )
        .bind(id)
        .bind(id)
        .bind(format!("oauth:{id}"))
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
        .bind(ts(
            time::OffsetDateTime::now_utc() + time::Duration::hours(1)
        ))
        .bind(now())
        .execute(&self.state.db)
        .await
        .unwrap();
        token
    }

    async fn set_policy(&self, policy: &McpScopePolicy) {
        sqlx::query("UPDATE oauth_connections SET scope_policy = ?")
            .bind(serde_json::to_string(policy).unwrap())
            .execute(&self.state.db)
            .await
            .unwrap();
    }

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
        (status, res.json().await.unwrap_or(Value::Null))
    }

    async fn restore(&self, token: &str, approval: Option<&str>) -> (StatusCode, Value) {
        let query = approval
            .map(|id| format!("?approval_id={id}"))
            .unwrap_or_default();
        let path = format!("/api/v1/backups/{}/restore{query}", self.backup);
        self.call(token, Method::POST, &path, None).await
    }

    async fn request(&self, token: &str) -> String {
        let (status, body) = self.restore(token, None).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        assert_eq!(body["status"], "pending_approval");
        body["plan_id"].as_str().unwrap().to_owned()
    }

    async fn decide(&self, plan: &str, decision: &str) {
        let (status, body) = self
            .call(
                HUMAN,
                Method::POST,
                &format!("/api/v1/approvals/{plan}/decide"),
                Some(json!({ "decision": decision, "reason": "checked" })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    fn restored(&self) -> bool {
        self.engine.lock().unwrap().restored.is_some()
    }
}

#[tokio::test]
async fn an_approved_restore_runs_once_for_the_connection_that_asked() {
    let h = harness().await;
    let agent = h.connect("agent", Some(&policy())).await;
    let other = h.connect("other", Some(&policy())).await;
    let plan = h.request(&agent).await;
    assert_eq!(h.request(&agent).await, plan, "an open request is reused");
    assert!(super::owns(&h.state, &plan, "agent").await.unwrap());
    assert!(!super::owns(&h.state, &plan, "other").await.unwrap());
    let (status, _) = h.restore(&agent, Some(&plan)).await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // It is not a config plan, even for a person.
    let (_, plans) = h
        .call(HUMAN, Method::GET, "/api/v1/projects/p1/spec/plans", None)
        .await;
    assert_eq!(plans, json!([]));
    let (status, body) = h
        .call(
            HUMAN,
            Method::POST,
            &format!("/api/v1/projects/p1/spec/plans/{plan}/approve-and-apply"),
            Some(json!({})),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let card = crate::approvals::get(&h.state, "org1", &plan)
        .await
        .unwrap();
    assert!(card.summary.contains("restore database `records`"));
    assert!(card.summary.contains(&h.backup));
    assert_eq!(card.destructive_ops.len(), 1);

    h.decide(&plan, "approve").await;
    // Another backup of the same database is a different restore.
    sqlx::query(
        "INSERT INTO backups (id, org_id, database_id, status, path, size_bytes, created_at, finished_at)
         SELECT 'swapped', org_id, database_id, status, path, size_bytes, created_at, finished_at
           FROM backups WHERE id = ?",
    )
    .bind(&h.backup)
    .execute(&h.state.db)
    .await
    .unwrap();
    let swapped = format!("/api/v1/backups/swapped/restore?approval_id={plan}");
    let (status, body) = h.call(&agent, Method::POST, &swapped, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(!h.restored());
    assert_eq!(
        h.restore(&other, Some(&plan)).await.0,
        StatusCode::FORBIDDEN
    );
    assert!(!h.restored());

    let (a, b) = tokio::join!(
        h.restore(&agent, Some(&plan)),
        h.restore(&agent, Some(&plan))
    );
    let mut statuses = [a.0, b.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::NO_CONTENT, StatusCode::CONFLICT]);
    assert!(h.restored());
    assert_eq!(h.restore(&agent, Some(&plan)).await.0, StatusCode::CONFLICT);
    let card = crate::approvals::get(&h.state, "org1", &plan)
        .await
        .unwrap();
    assert_eq!(card.status, hoplet_api::ApprovalStatus::Applied);
}

#[tokio::test]
async fn rejection_expiry_and_live_policy_stop_a_restore() {
    let h = harness().await;
    let agent = h.connect("agent", Some(&policy())).await;

    let rejected = h.request(&agent).await;
    h.decide(&rejected, "reject").await;
    let (status, body) = h.restore(&agent, Some(&rejected)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("checked")
    );

    let expired = h.request(&agent).await;
    h.decide(&expired, "approve").await;
    sqlx::query("UPDATE spec_plans SET expires_at = '2020-01-01T00:00:00.000Z' WHERE id = ?")
        .bind(&expired)
        .execute(&h.state.db)
        .await
        .unwrap();
    assert_eq!(
        h.restore(&agent, Some(&expired)).await.0,
        StatusCode::CONFLICT
    );

    let approved = h.request(&agent).await;
    h.decide(&approved, "approve").await;
    let mut tightened = policy();
    tightened.approvals.destructive = McpActionRule::Block;
    h.set_policy(&tightened).await;
    assert_eq!(
        h.restore(&agent, Some(&approved)).await.0,
        StatusCode::FORBIDDEN
    );

    // Without an approval to wait for, restoring stays an admin's job.
    let mut relaxed = policy();
    relaxed.approvals.destructive = McpActionRule::Allow;
    relaxed.approvals.prod_deploy = McpActionRule::Allow;
    h.set_policy(&relaxed).await;
    assert_eq!(h.restore(&agent, None).await.0, StatusCode::FORBIDDEN);
    let legacy = h.connect("legacy", None).await;
    assert_eq!(h.restore(&legacy, None).await.0, StatusCode::FORBIDDEN);
    assert!(!h.restored());
}

#[tokio::test]
async fn a_failed_request_rolls_back_and_a_retry_can_notify() {
    let h = harness().await;
    let agent = h.connect("agent", Some(&policy())).await;
    sqlx::query("CREATE TRIGGER fail_restore_audit BEFORE INSERT ON audit_log
        WHEN NEW.action = 'backup.restore_request' BEGIN SELECT RAISE(ABORT, 'audit unavailable'); END")
        .execute(&h.state.db).await.unwrap();
    assert_eq!(
        h.restore(&agent, None).await.0,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert!(
        crate::approvals::pending(&h.state, "org1")
            .await
            .unwrap()
            .is_empty()
    );
    sqlx::query("DROP TRIGGER fail_restore_audit")
        .execute(&h.state.db)
        .await
        .unwrap();
    let id = h.request(&agent).await;
    let cards = crate::approvals::pending(&h.state, "org1").await.unwrap();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].plan_id, id);
    assert!(!h.restored());
}

#[tokio::test]
async fn busy_database_preserves_approval_but_failed_restore_spends_it() {
    let h = harness().await;
    let agent = h.connect("agent", Some(&policy())).await;
    let id = h.request(&agent).await;
    h.decide(&id, "approve").await;
    sqlx::query("UPDATE databases SET busy_op='restoring' WHERE id='db1'")
        .execute(&h.state.db)
        .await
        .unwrap();
    assert_eq!(h.restore(&agent, Some(&id)).await.0, StatusCode::CONFLICT);
    assert_eq!(
        crate::approvals::get(&h.state, "org1", &id)
            .await
            .unwrap()
            .status,
        hoplet_api::ApprovalStatus::Approved
    );
    sqlx::query("UPDATE databases SET busy_op=NULL WHERE id='db1'")
        .execute(&h.state.db)
        .await
        .unwrap();
    // The backup file is owned by this test's temporary server.
    let path: String = sqlx::query_scalar("SELECT path FROM backups WHERE id=?")
        .bind(&h.backup)
        .fetch_one(&h.state.db)
        .await
        .unwrap();
    assert!(std::path::Path::new(&path).starts_with(h._dir.path()));
    tokio::fs::remove_file(path).await.unwrap();
    assert_eq!(h.restore(&agent, Some(&id)).await.0, StatusCode::CONFLICT);
    assert_eq!(
        crate::approvals::get(&h.state, "org1", &id)
            .await
            .unwrap()
            .status,
        hoplet_api::ApprovalStatus::Consumed
    );
    let (st, body) = h.restore(&agent, Some(&id)).await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("already been used")
    );
    assert!(!h.restored());
}
