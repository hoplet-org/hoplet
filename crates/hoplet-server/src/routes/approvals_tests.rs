use std::sync::{Arc, Mutex};

use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use axum::http::{HeaderMap, StatusCode};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::state::{AppState, test_support::*};

const HUMAN: &str = "hoplet_human_device_token";
const AGENT: &str = "hoplet_agent_api_token";

type Inbox = Arc<Mutex<Vec<(HeaderMap, Vec<u8>)>>>;

struct Harness {
    _dir: tempfile::TempDir,
    state: AppState,
    base: String,
    hook: String,
    inbox: Inbox,
}

async fn harness() -> Harness {
    let (dir, mut state, _) = test_state().await;
    state.config = Arc::new(crate::state::Config {
        allow_private_alerts: true,
        mode: hoplet_api::ServerMode::Full,
        ..(*state.config).clone()
    });
    for (id, name, token, kind) in [
        ("human", "laptop", HUMAN, "device"),
        ("agent", "Claude", AGENT, "api"),
    ] {
        sqlx::query(
            "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
             VALUES (?, 'org', 'owner', ?, ?, 'hoplet_x', 'owner', ?)",
        )
        .bind(id)
        .bind(name)
        .bind(crate::crypto::hash_token(token))
        .bind(kind)
        .execute(&state.db)
        .await
        .unwrap();
    }
    let inbox: Inbox = Default::default();
    let sink = inbox.clone();
    let receiver = axum::Router::new()
        .route(
            "/hook",
            axum::routing::post(move |headers: HeaderMap, body: axum::body::Bytes| {
                let sink = sink.clone();
                async move {
                    sink.lock().unwrap().push((headers, body.to_vec()));
                }
            })
            // What Discord returns for a webhook an application owns.
            .get(|| async { axum::Json(json!({ "application_id": "1" })) }),
        )
        .route(
            "/plain",
            axum::routing::get(|| async { axum::Json(json!({ "application_id": null })) }),
        );
    let (hook, _) = serve(receiver).await;
    let (base, _) = serve(crate::routes::app(state.clone())).await;
    Harness {
        _dir: dir,
        state,
        base,
        hook: format!("{hook}/hook"),
        inbox,
    }
}

impl Harness {
    async fn call(
        &self,
        method: &str,
        path: &str,
        token: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let mut req = reqwest::Client::new()
            .request(method.parse().unwrap(), format!("{}{path}", self.base))
            .bearer_auth(token);
        if !body.is_null() {
            req = req.json(&body);
        }
        let res = req.send().await.unwrap();
        let status = res.status();
        (status, res.json().await.unwrap_or(Value::Null))
    }

    async fn raw(
        &self,
        path: &str,
        headers: &[(&str, String)],
        body: String,
    ) -> (StatusCode, Value) {
        let mut req = reqwest::Client::new()
            .post(format!("{}{path}", self.base))
            .body(body);
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        let res = req.send().await.unwrap();
        let status = res.status();
        (status, res.json().await.unwrap_or(Value::Null))
    }

    /// An agent plan waiting for a person.
    async fn pending_plan(&self) -> Value {
        let toml = "version = 2\n[project]\nname = \"Demo\"\n[services.web]\nimage = \"nginx:alpine\"\nport = 80\n";
        let (st, plan) = self
            .call(
                "POST",
                "/api/v1/projects/project/spec/plan",
                AGENT,
                json!({ "toml": toml, "base_revision": 0, "origin": "mcp" }),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "{plan}");
        assert_eq!(plan["requires_approval"], true, "{plan}");
        plan
    }

    async fn status(&self, plan: &str) -> String {
        sqlx::query_scalar("SELECT approval_status FROM spec_plans WHERE id = ?")
            .bind(plan)
            .fetch_one(&self.state.db)
            .await
            .unwrap()
    }

    async fn audit_detail(&self, action: &str) -> String {
        sqlx::query_scalar("SELECT detail FROM audit_log WHERE action = ?")
            .bind(action)
            .fetch_one(&self.state.db)
            .await
            .unwrap()
    }

    async fn channel(&self, config: Value) -> String {
        let (st, made) = self
            .call(
                "POST",
                "/api/v1/alerts/channels",
                HUMAN,
                json!({ "name": "ops", "url": self.hook, "events": ["app_crashed"] }),
            )
            .await;
        assert_eq!(st, StatusCode::CREATED, "{made}");
        let id = made["channel"]["id"].as_str().unwrap().to_owned();
        let (st, saved) = self
            .call(
                "PUT",
                &format!("/api/v1/alerts/channels/{id}/approvals"),
                HUMAN,
                config,
            )
            .await;
        assert_eq!(st, StatusCode::OK, "{saved}");
        id
    }

    async fn delivered(&self) -> (HeaderMap, Value) {
        for _ in 0..100 {
            if let Some((h, b)) = self.inbox.lock().unwrap().first().cloned() {
                return (h, serde_json::from_slice(&b).unwrap());
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("no approval message was delivered");
    }
}

#[tokio::test]
async fn agent_tokens_cannot_decide_or_configure_approvals() {
    let h = harness().await;
    let plan = h.pending_plan().await;
    let id = plan["id"].as_str().unwrap();
    sqlx::query(
        "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
         VALUES ('app', 'org', 'owner', 'ChatGPT', ?, 'hoplet_o', 'admin', 'oauth')",
    )
    .bind(crate::crypto::hash_token("hoplet_oauth_token"))
    .execute(&h.state.db)
    .await
    .unwrap();
    let plans = format!("/api/v1/projects/project/spec/plans/{id}");
    for path in [
        format!("/api/v1/approvals/{id}/decide"),
        format!("{plans}/approve"),
        format!("{plans}/approve-and-apply"),
        format!("{plans}/reject"),
    ] {
        let body = if path.ends_with("decide") {
            json!({ "decision": "approve" })
        } else {
            Value::Null
        };
        let (st, res) = h.call("POST", &path, AGENT, body.clone()).await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{path}: {res}");
        // Even from the loopback MCP bridge, an OAuth app cannot decide.
        let mut req = reqwest::Client::new()
            .post(format!("{}{path}", h.base))
            .bearer_auth("hoplet_oauth_token")
            .header(
                crate::remote_mcp::INTERNAL_HEADER,
                crate::remote_mcp::internal_secret(),
            );
        if !body.is_null() {
            req = req.json(&body);
        }
        let st = req.send().await.unwrap().status();
        assert_eq!(st, StatusCode::FORBIDDEN, "oauth {path}");
    }
    let (st, made) = h
        .call(
            "POST",
            "/api/v1/alerts/channels",
            AGENT,
            json!({ "name": "mine", "url": h.hook, "events": ["app_crashed"] }),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    let path = format!(
        "/api/v1/alerts/channels/{}/approvals",
        made["channel"]["id"].as_str().unwrap()
    );
    let (st, _) = h
        .call("PUT", &path, AGENT, json!({ "platform": "webhook" }))
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(h.status(id).await, "pending");
    // A channel nobody enabled for approvals never receives a token.
    h.pending_plan().await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(h.inbox.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_person_rejects_with_a_reason_the_agent_receives() {
    let h = harness().await;
    let mut events = h.state.events.subscribe();
    let plan = h.pending_plan().await;
    let id = plan["id"].as_str().unwrap();
    assert!(plan["approval_url"].is_null() || plan["approval_url"].as_str().unwrap().ends_with(id));
    let asked = events.recv().await.unwrap().event;
    assert_eq!(asked.kind, "plan.approval_requested");
    assert_eq!(asked.plan_id.as_deref(), Some(id));

    let (st, task) = h
        .call(
            "POST",
            "/api/v1/mcp/tasks",
            AGENT,
            json!({ "tool": "hoplet_apply_config", "plan_id": id }),
        )
        .await;
    assert!(st.is_success(), "{task}");

    let (st, list) = h.call("GET", "/api/v1/approvals", HUMAN, Value::Null).await;
    assert_eq!(st, StatusCode::OK, "{list}");
    assert_eq!(list[0]["plan_id"], id);
    assert_eq!(list[0]["requester"]["name"], "Claude");
    assert_eq!(list[0]["status"], "pending");
    assert!(
        list[0]["summary"]
            .as_str()
            .unwrap()
            .contains("Claude wants to apply a plan on `Demo`")
    );

    let (st, done) = h
        .call(
            "POST",
            &format!("/api/v1/approvals/{id}/decide"),
            HUMAN,
            json!({ "decision": "reject", "reason": "use the staging project" }),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{done}");
    assert_eq!(done["status"], "rejected");
    assert_eq!(done["decision"]["source"], "desktop");
    assert_eq!(done["decision"]["actor"], "owner@example.test");
    assert_eq!(
        events.recv().await.unwrap().event.kind,
        "plan.approval_decided"
    );

    let task_path = format!("/api/v1/mcp/tasks/{}", task["taskId"].as_str().unwrap());
    let (_, task) = h.call("GET", &task_path, AGENT, Value::Null).await;
    assert_eq!(task["status"], "failed", "{task}");
    assert_eq!(task["reason"], "use the staging project");
    let audit = h.audit_detail("spec.plan_reject").await;
    assert!(
        audit.contains("desktop") && audit.contains("use the staging project"),
        "{audit}"
    );

    let (st, _) = h
        .call(
            "POST",
            &format!("/api/v1/approvals/{id}/decide"),
            HUMAN,
            json!({ "decision": "approve" }),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
}

#[tokio::test]
async fn webhook_tokens_are_bound_single_use_and_need_a_current_admin() {
    let h = harness().await;
    h.channel(json!({ "platform": "webhook" })).await;
    let plan = h.pending_plan().await;
    let id = plan["id"].as_str().unwrap();
    let (headers, msg) = h.delivered().await;
    assert!(headers.contains_key("x-hoplet-signature"));
    assert_eq!(msg["plan_id"], id);
    let token = msg["token"].as_str().unwrap();
    let path = format!("/api/v1/approvals/{id}/callback");
    let decide = |t: &str| json!({ "token": t, "decision": "approve" }).to_string();
    let json_header = [("content-type", "application/json".to_owned())];

    let mut forged = token.to_owned();
    forged.pop();
    forged.push(if token.ends_with('0') { '1' } else { '0' });
    let (st, _) = h.raw(&path, &json_header, decide(&forged)).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let other = h.pending_plan().await;
    let wrong = format!(
        "/api/v1/approvals/{}/callback",
        other["id"].as_str().unwrap()
    );
    let (st, _) = h.raw(&wrong, &json_header, decide(token)).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    sqlx::query("UPDATE memberships SET role = 'developer' WHERE user_id = 'owner'")
        .execute(&h.state.db)
        .await
        .unwrap();
    let (st, _) = h.raw(&path, &json_header, decide(token)).await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    sqlx::query("UPDATE memberships SET role = 'owner' WHERE user_id = 'owner'")
        .execute(&h.state.db)
        .await
        .unwrap();

    let (st, res) = h.raw(&path, &json_header, decide(token)).await;
    assert_eq!(st, StatusCode::OK, "{res}");
    assert_eq!(h.status(id).await, "approved");
    assert!(
        h.audit_detail("spec.plan_approve")
            .await
            .contains("webhook")
    );
    let (st, _) = h.raw(&path, &json_header, decide(token)).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn slack_clicks_need_a_fresh_signature_and_a_mapped_admin() {
    let h = harness().await;
    let secret = "slack-signing-secret";
    let channel = h
        .channel(json!({
            "platform": "slack",
            "slack_signing_secret": secret,
            "approvers": [{ "external_id": "U1", "user_id": "owner" }],
        }))
        .await;
    let plan = h.pending_plan().await;
    let id = plan["id"].as_str().unwrap();
    let (_, msg) = h.delivered().await;
    let button = &msg["blocks"][1]["elements"][1];
    assert_eq!(button["action_id"], "hoplet_reject");
    let path = format!("/api/v1/approvals/slack/{channel}");
    let click = |user: &str| {
        url::form_urlencoded::Serializer::new(String::new())
            .append_pair(
                "payload",
                &json!({
                    "type": "block_actions",
                    "user": { "id": user },
                    "actions": [{ "action_id": "hoplet_reject", "value": button["value"] }],
                })
                .to_string(),
            )
            .finish()
    };
    let signed = |body: &str, ts: i64, key: &str| {
        let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).unwrap();
        mac.update(format!("v0:{ts}:{body}").as_bytes());
        [
            ("x-slack-request-timestamp", ts.to_string()),
            (
                "x-slack-signature",
                format!("v0={}", hex::encode(mac.finalize().into_bytes())),
            ),
        ]
    };
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let body = click("U1");
    for headers in [
        signed(&body, now, "wrong"),
        signed(&body, now - 600, secret),
    ] {
        let (st, _) = h.raw(&path, &headers, body.clone()).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);
    }
    let stranger = click("U2");
    let (st, _) = h
        .raw(&path, &signed(&stranger, now, secret), stranger.clone())
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(h.status(id).await, "pending");

    let (st, res) = h
        .raw(&path, &signed(&body, now, secret), body.clone())
        .await;
    assert_eq!(st, StatusCode::OK, "{res}");
    assert_eq!(h.status(id).await, "rejected");
    assert!(h.audit_detail("spec.plan_reject").await.contains("slack"));
}

#[tokio::test]
async fn discord_clicks_are_verified_with_ed25519() {
    let h = harness().await;
    let key = Ed25519KeyPair::from_seed_unchecked(&[7u8; 32]).unwrap();
    let channel = h
        .channel(json!({
            "platform": "discord",
            "discord_public_key": hex::encode(key.public_key().as_ref()),
            "approvers": [{ "external_id": "42", "user_id": "owner" }],
        }))
        .await;
    let plan = h.pending_plan().await;
    let id = plan["id"].as_str().unwrap();
    let (_, msg) = h.delivered().await;
    let custom_id = msg["components"][0]["components"][0]["custom_id"]
        .as_str()
        .unwrap();
    assert!(custom_id.len() <= 100);
    let path = format!("/api/v1/approvals/discord/{channel}");
    let ts = time::OffsetDateTime::now_utc().unix_timestamp().to_string();
    let signed = |body: &str| {
        [
            ("x-signature-timestamp", ts.clone()),
            (
                "x-signature-ed25519",
                hex::encode(key.sign(format!("{ts}{body}").as_bytes()).as_ref()),
            ),
        ]
    };
    let ping = json!({ "type": 1 }).to_string();
    let (st, pong) = h.raw(&path, &signed(&ping), ping.clone()).await;
    assert_eq!((st, pong["type"].as_i64()), (StatusCode::OK, Some(1)));
    let (st, _) = h.raw(&path, &signed("{}"), ping.clone()).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    let click = json!({
        "type": 3,
        "member": { "user": { "id": "42" } },
        "data": { "custom_id": custom_id },
    })
    .to_string();
    let (st, res) = h.raw(&path, &signed(&click), click.clone()).await;
    assert_eq!(st, StatusCode::OK, "{res}");
    assert_eq!(res["type"], 7);
    assert_eq!(h.status(id).await, "approved");
    assert!(
        h.audit_detail("spec.plan_approve")
            .await
            .contains("discord")
    );
}

#[tokio::test]
async fn saving_the_channel_again_cancels_buttons_already_sent() {
    let h = harness().await;
    let channel = h.channel(json!({ "platform": "webhook" })).await;
    let plan = h.pending_plan().await;
    let id = plan["id"].as_str().unwrap();
    let (_, msg) = h.delivered().await;
    let (st, _) = h
        .call(
            "PUT",
            &format!("/api/v1/alerts/channels/{channel}/approvals"),
            HUMAN,
            json!({ "platform": "webhook" }),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = h
        .call(
            "POST",
            &format!("/api/v1/approvals/{id}/callback"),
            "",
            json!({ "token": msg["token"], "decision": "approve" }),
        )
        .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(h.status(id).await, "pending");
}

#[tokio::test]
async fn discord_needs_a_webhook_an_application_owns() {
    let h = harness().await;
    let url = h.hook.replace("/hook", "/plain");
    let (_, made) = h
        .call(
            "POST",
            "/api/v1/alerts/channels",
            HUMAN,
            json!({ "name": "plain", "url": url, "events": ["app_crashed"] }),
        )
        .await;
    let path = format!(
        "/api/v1/alerts/channels/{}/approvals",
        made["channel"]["id"].as_str().unwrap()
    );
    let config = json!({
        "platform": "discord",
        "discord_public_key": "ab".repeat(32),
        "approvers": [{ "external_id": "42", "user_id": "owner" }],
    });
    let (st, res) = h.call("PUT", &path, HUMAN, config).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{res}");
}
