//! Exercise the same encrypted rows through public HTTP interfaces.
use super::{
    McpPolicyPreset, Server, StatusCode, Value, json, policy, server_with_mode, test_support,
};
use crate::{auth, crypto};
use reqwest::{Client, RequestBuilder};

const PROD: &str = "synthetic-production-92831";
const PREVIEW: &str = "synthetic-preview-71821";
const OTHER: &str = "synthetic-other-87131";
const REVEAL: &str = "apps/prod/env/API_KEY/reveal";

async fn fixture() -> Server {
    let s = server_with_mode(hoplet_api::ServerMode::Full).await;
    for (app, value) in [("prod", PROD), ("pre", PREVIEW), ("secret", OTHER)] {
        sqlx::query(
            "INSERT INTO env_vars (id, org_id, app_id, key, value_enc, is_secret)
             VALUES (?, 'org', ?, 'API_KEY', ?, 1)",
        )
        .bind(app)
        .bind(app)
        .bind(s.state.vault.encrypt(value).unwrap())
        .execute(&s.state.db)
        .await
        .unwrap();
    }
    s
}

async fn browser(s: &Server) -> Client {
    let (cookie, csrf) = auth::create_session(&s.state, "owner", "org", None, None, false)
        .await
        .unwrap();
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        "cookie",
        format!("{}={}", cookie.name(), cookie.value())
            .parse()
            .unwrap(),
    );
    headers.insert("origin", s.base.parse().unwrap());
    headers.insert(auth::CSRF_HEADER, csrf.parse().unwrap());
    Client::builder().default_headers(headers).build().unwrap()
}

async fn api_token(s: &Server) -> String {
    let token = crypto::random_token(32);
    sqlx::query(
        "INSERT INTO api_tokens (id, org_id, user_id, name, token_hash, prefix, role, kind)
         VALUES ('ci', 'org', 'owner', 'ci', ?, 'hoplet_ci', 'admin', 'api')",
    )
    .bind(crypto::hash_token(&token))
    .execute(&s.state.db)
    .await
    .unwrap();
    token
}

fn assert_masked(text: &str) {
    for secret in [PROD, PREVIEW, OTHER] {
        assert!(!text.contains(secret), "unexpected environment value");
    }
}

async fn masked(req: RequestBuilder, expected: StatusCode) -> Value {
    let response = req.send().await.unwrap();
    assert_eq!(response.status(), expected);
    let text = response.text().await.unwrap();
    assert_masked(&text);
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn live_role_changes_apply_to_browser_device_and_api() {
    let s = fixture().await;
    let web = browser(&s).await;
    let http = Client::new();
    let api = api_token(&s).await;
    let base = format!("{}/api/v1", s.base);
    let url = format!("{base}/{REVEAL}");
    let device = || http.post(&url).bearer_auth(test_support::TOKEN);
    for role in ["owner", "admin", "developer", "viewer"] {
        sqlx::query("UPDATE memberships SET role = ? WHERE user_id = 'owner'")
            .bind(role)
            .execute(&s.state.db)
            .await
            .unwrap();
        let audit_status = if matches!(role, "owner" | "admin") {
            StatusCode::OK
        } else {
            StatusCode::FORBIDDEN
        };
        masked(
            http.get(format!("{base}/audit")).bearer_auth(&api),
            audit_status,
        )
        .await;
        masked(http.post(&url).bearer_auth(&api), StatusCode::FORBIDDEN).await;
        if role != "owner" {
            masked(
                web.post(format!("{base}/system/snapshot/export"))
                    .json(&json!({})),
                StatusCode::FORBIDDEN,
            )
            .await;
        }
        for request in [web.post(&url), device()] {
            if role == "viewer" {
                masked(request, StatusCode::FORBIDDEN).await;
            } else {
                let res = request.send().await.unwrap();
                assert_eq!(res.status(), StatusCode::OK);
                assert_eq!(res.json::<Value>().await.unwrap()["value"], PROD);
            }
        }
    }
    for app in ["prod", "pre"] {
        let path = format!("{base}/apps/{app}/env");
        for req in [
            web.get(&path),
            http.get(&path).bearer_auth(&api),
            http.get(&path).bearer_auth(test_support::TOKEN),
        ] {
            let vars = masked(req, StatusCode::OK).await;
            assert_eq!(vars[0]["key"], "API_KEY");
            assert_eq!(vars[0]["is_secret"], true);
            assert!(vars[0]["value"].is_null());
        }
    }
    s.sql("UPDATE memberships SET role = 'owner' WHERE user_id = 'owner'")
        .await;
    masked(
        web.post(&url).header(auth::CSRF_HEADER, "invalid"),
        StatusCode::FORBIDDEN,
    )
    .await;
    masked(
        web.post(format!("{base}/apps/prod/env/MISSING/reveal")),
        StatusCode::NOT_FOUND,
    )
    .await;
    let audit = masked(web.get(format!("{base}/audit")), StatusCode::OK).await;
    let reveals: Vec<_> = audit
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["action"] == "env.reveal")
        .collect();
    assert_eq!(reveals.len(), 6);
    assert_eq!(
        reveals
            .iter()
            .filter(|row| row["token_id"] == "test")
            .count(),
        3
    );
    assert_eq!(
        reveals
            .iter()
            .filter(|row| row["token_id"].is_null())
            .count(),
        3
    );
    for row in reveals {
        assert_eq!(row["actor"], "owner@example.test");
        assert_eq!(row["target"], "prod");
        assert_eq!(row["detail"], "API_KEY");
    }
}

#[tokio::test]
async fn revoked_credentials_fail_on_new_requests_from_existing_clients() {
    let s = fixture().await;
    let web = browser(&s).await;
    let http = Client::new();
    let api = api_token(&s).await;
    let base = format!("{}/api/v1", s.base);
    let reveal = format!("{base}/{REVEAL}");
    let audit = format!("{base}/audit");
    let device = || http.post(&reveal).bearer_auth(test_support::TOKEN).send();
    let browser = || web.post(&reveal).send();
    let ci = || http.get(&audit).bearer_auth(&api).send();
    let (a, b, c) = tokio::join!(device(), browser(), ci());
    for result in [a, b, c] {
        assert_eq!(result.unwrap().status(), StatusCode::OK);
    }
    for token in [&api[..], test_support::TOKEN] {
        masked(
            http.delete(format!("{base}/tokens/current"))
                .bearer_auth(token),
            StatusCode::OK,
        )
        .await;
    }
    assert_eq!(
        web.post(format!("{base}/auth/logout"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let (a, b, c) = tokio::join!(device(), browser(), ci());
    for result in [a, b, c] {
        let res = result.unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        assert_masked(&res.text().await.unwrap());
    }
}

#[tokio::test]
async fn scoped_mcp_lists_only_authorized_keys_until_disconnect() {
    let s = fixture().await;
    let p = policy(McpPolicyPreset::Observer, &["project"]);
    let token = s.connect("agent", "admin", Some(&p)).await;
    let args = |app: &str| json!({"name":"list_env","arguments":{"app":app}});
    let web = browser(&s).await;
    let base = format!("{}/api/v1", s.base);
    masked(
        Client::new()
            .get(format!("{base}/apps/prod/env"))
            .bearer_auth(&token),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let (status, body) = s.mcp(&token, "tools/call", args("prod")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["result"]["content"].to_string().contains("API_KEY"));
    assert_masked(&body.to_string());
    let (status, body) = s.mcp(&token, "tools/call", args("secret")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["result"]["isError"], true);
    assert!(!body.to_string().contains("API_KEY"));
    assert_masked(&body.to_string());
    assert_eq!(
        web.delete(format!("{base}/mcp/connections/agent"))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NO_CONTENT
    );
    let (status, body) = s.mcp(&token, "tools/call", args("prod")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_masked(&body.to_string());
}

#[tokio::test]
async fn foreign_tenant_looks_like_a_missing_app() {
    let s = fixture().await;
    s.sql(
        "INSERT INTO organizations (id,name,slug) VALUES ('foreign','Foreign','foreign');
           INSERT INTO projects (id,org_id,name,slug) VALUES ('far','foreign','Far','far');
           UPDATE apps SET org_id='foreign', project_id='far' WHERE id='secret';
           UPDATE env_vars SET org_id='foreign' WHERE app_id='secret';",
    )
    .await;
    let web = browser(&s).await;
    for id in ["secret", "missing"] {
        let app = format!("{}/api/v1/apps/{id}", s.base);
        for resource in ["env", "incident-bundle"] {
            masked(web.get(format!("{app}/{resource}")), StatusCode::NOT_FOUND).await;
        }
        masked(
            web.post(format!("{app}/env/API_KEY/reveal")),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
}
