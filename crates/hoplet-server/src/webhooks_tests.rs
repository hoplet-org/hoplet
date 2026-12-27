use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU16, Ordering},
};

use axum::{
    Json, Router,
    body::Bytes,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use reqwest::dns::Resolve;
use serde_json::{Value, json};

use super::*;
use crate::state::test_support::{TOKEN, serve, test_state};

type Seen = Arc<Mutex<Vec<(String, HeaderMap, Bytes)>>>;

async fn add_app(state: &AppState, id: &str) {
    sqlx::query(
        "INSERT INTO apps (id, org_id, project_id, name, slug, source_kind, git_url, webhook_secret)
         VALUES (?, 'org', 'project', ?, ?, 'git', 'https://github.com/acme/site.git', 'x')",
    )
    .bind(id)
    .bind(id)
    .bind(id)
    .execute(&state.db)
    .await
    .unwrap();
}

async fn add_hook(state: &AppState, id: &str, url: &str, events: &[WebhookEvent]) {
    sqlx::query(
        "INSERT INTO event_webhooks
           (id, org_id, name, kind, url_enc, secret_enc, events_json, filter_json,
            cooldown_seconds, max_per_hour, created_at)
         VALUES (?, 'org', ?, 'json', ?, ?, ?, '{}', 300, 12, ?)",
    )
    .bind(id)
    .bind(id)
    .bind(state.vault.encrypt(url).unwrap())
    .bind(state.vault.encrypt("shh").unwrap())
    .bind(serde_json::to_string(events).unwrap())
    .bind(now())
    .execute(&state.db)
    .await
    .unwrap();
}

/// (event_type, status, attempts, error), oldest first.
async fn deliveries(state: &AppState) -> Vec<(String, String, i64, Option<String>)> {
    sqlx::query_as(
        "SELECT event_type, status, attempts, error FROM webhook_deliveries ORDER BY rowid",
    )
    .fetch_all(&state.db)
    .await
    .unwrap()
}

/// Make every pending retry due now.
async fn run_queue(state: &AppState) {
    sqlx::query("UPDATE webhook_deliveries SET next_attempt_at = ? WHERE status = 'pending'")
        .bind(now())
        .execute(&state.db)
        .await
        .unwrap();
    process_due(state).await.unwrap();
}

async fn age(state: &AppState, by: time::Duration) {
    sqlx::query("UPDATE webhook_deliveries SET created_at = ?")
        .bind(ts(time::OffsetDateTime::now_utc() - by))
        .execute(&state.db)
        .await
        .unwrap();
}

async fn receiver(status: Arc<AtomicU16>) -> (String, Seen) {
    let seen: Seen = Default::default();
    let log = seen.clone();
    let router = Router::new().route(
        "/{*path}",
        post(
            move |uri: axum::http::Uri, h: HeaderMap, body: Bytes| async move {
                log.lock().unwrap().push((uri.path().to_owned(), h, body));
                StatusCode::from_u16(status.load(Ordering::SeqCst)).unwrap()
            },
        ),
    );
    let (url, _task) = serve(router).await;
    (url, seen)
}

fn trust(base: &str) {
    TEST_RECEIVERS.lock().unwrap().push(base.to_owned());
}

#[tokio::test]
async fn a_crash_loop_wakes_once_per_cooldown_and_app() {
    let (_dir, state, _) = test_state().await;
    add_app(&state, "a").await;
    add_app(&state, "b").await;
    add_hook(
        &state,
        "h",
        "https://hooks.example.com/x",
        &[WebhookEvent::AppCrashed],
    )
    .await;

    dispatch(&state, "org", &Event::crash("a", false, Some(1)))
        .await
        .unwrap();
    dispatch(&state, "org", &Event::crash("a", false, Some(1)))
        .await
        .unwrap();
    // An OOM kill of the same app is the same incident family.
    dispatch(&state, "org", &Event::crash("a", true, Some(137)))
        .await
        .unwrap();
    assert_eq!(deliveries(&state).await.len(), 1);
    dispatch(&state, "org", &Event::crash("b", false, Some(1)))
        .await
        .unwrap();
    assert_eq!(deliveries(&state).await.len(), 2);

    age(&state, time::Duration::seconds(301)).await;
    dispatch(&state, "org", &Event::crash("a", false, Some(1)))
        .await
        .unwrap();
    assert_eq!(deliveries(&state).await.len(), 3);
}

#[tokio::test]
async fn the_hourly_limit_holds_across_apps_and_concurrent_events() {
    let (_dir, state, _) = test_state().await;
    add_hook(
        &state,
        "h",
        "https://hooks.example.com/x",
        &[WebhookEvent::AppCrashed],
    )
    .await;
    sqlx::query("UPDATE event_webhooks SET max_per_hour = 3")
        .execute(&state.db)
        .await
        .unwrap();
    let mut events = Vec::new();
    for n in 0..8 {
        add_app(&state, &format!("app{n}")).await;
        events.push(Event::crash(&format!("app{n}"), false, None));
    }
    let all = events.iter().map(|e| dispatch(&state, "org", e));
    for done in futures_util::future::join_all(all).await {
        done.unwrap();
    }
    assert_eq!(deliveries(&state).await.len(), 3);
    age(&state, time::Duration::minutes(61)).await;
    dispatch(&state, "org", &events[0]).await.unwrap();
    assert_eq!(deliveries(&state).await.len(), 4);
}

#[tokio::test]
async fn subscriptions_and_filters_choose_what_is_sent() {
    let (_dir, state, _) = test_state().await;
    add_app(&state, "a").await;
    add_hook(
        &state,
        "general",
        "https://hooks.example.com/1",
        &[WebhookEvent::AppCrashed],
    )
    .await;
    add_hook(
        &state,
        "exact",
        "https://hooks.example.com/2",
        &[WebhookEvent::AppCrashed, WebhookEvent::AppOomKilled],
    )
    .await;
    add_hook(
        &state,
        "elsewhere",
        "https://hooks.example.com/3",
        &[WebhookEvent::AppCrashed],
    )
    .await;
    sqlx::query("UPDATE event_webhooks SET filter_json = ? WHERE id = 'elsewhere'")
        .bind(r#"{"project_ids":["other"]}"#)
        .execute(&state.db)
        .await
        .unwrap();
    add_hook(
        &state,
        "deploys",
        "https://hooks.example.com/4",
        &[WebhookEvent::DeployFailed],
    )
    .await;

    dispatch(&state, "org", &Event::crash("a", true, Some(137)))
        .await
        .unwrap();
    let got: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT webhook_id, event_type, payload FROM webhook_deliveries ORDER BY webhook_id",
    )
    .fetch_all(&state.db)
    .await
    .unwrap();
    let kinds: Vec<_> = got.iter().map(|g| (g.0.as_str(), g.1.as_str())).collect();
    assert_eq!(
        kinds,
        [("exact", "app.oom_killed"), ("general", "app.crashed")]
    );
    let p: WebhookPayload = serde_json::from_str(&got[0].2).unwrap();
    assert_eq!(p.app.unwrap().id, "a");
    assert_eq!(p.project.unwrap().id, "project");
    assert_eq!(
        p.resource_uri.as_deref(),
        Some("hoplet://apps/a/incidents/latest")
    );
    assert!(p.incident_id.unwrap().starts_with("inc_a_"));
    let crash = p.crash.unwrap();
    assert!(crash.oom_killed);
    assert_eq!(crash.exit_code, Some(137));

    // A failed health check reaches the general deploy subscriber.
    dispatch(&state, "org", &Event::deploy_failed("a", true))
        .await
        .unwrap();
    assert_eq!(deliveries(&state).await.last().unwrap().0, "deploy.failed");
}

#[tokio::test]
async fn agent_previews_are_not_reported_as_production() {
    let (_dir, state, _) = test_state().await;
    add_app(&state, "parent").await;
    add_app(&state, "preview").await;
    // A preview made by an agent has a parent but no pull request.
    sqlx::query("UPDATE apps SET parent_app_id = 'parent' WHERE id = 'preview'")
        .execute(&state.db)
        .await
        .unwrap();
    add_hook(
        &state,
        "prod",
        "https://hooks.example.com/1",
        &[WebhookEvent::AppCrashed],
    )
    .await;
    add_hook(
        &state,
        "previews",
        "https://hooks.example.com/2",
        &[WebhookEvent::AppCrashed],
    )
    .await;
    for (id, env) in [("prod", "production"), ("previews", "preview")] {
        sqlx::query("UPDATE event_webhooks SET filter_json = ? WHERE id = ?")
            .bind(json!({ "environments": [env] }).to_string())
            .bind(id)
            .execute(&state.db)
            .await
            .unwrap();
    }
    dispatch(&state, "org", &Event::crash("preview", false, Some(1)))
        .await
        .unwrap();
    let got: Vec<String> = sqlx::query_scalar("SELECT webhook_id FROM webhook_deliveries")
        .fetch_all(&state.db)
        .await
        .unwrap();
    assert_eq!(got, ["previews"]);
}

#[tokio::test]
async fn delivery_is_signed_and_retries_only_what_can_recover() {
    let (_dir, state, _) = test_state().await;
    add_app(&state, "a").await;
    let status = Arc::new(AtomicU16::new(503));
    let (url, seen) = receiver(status.clone()).await;
    trust(&url);
    add_hook(
        &state,
        "h",
        &format!("{url}/hook"),
        &[WebhookEvent::AppCrashed],
    )
    .await;
    let headers = vec![WebhookHeader {
        name: "authorization".into(),
        value: "Bearer runner".into(),
    }];
    sqlx::query("UPDATE event_webhooks SET headers_enc = ?")
        .bind(
            state
                .vault
                .encrypt(&serde_json::to_string(&headers).unwrap())
                .unwrap(),
        )
        .execute(&state.db)
        .await
        .unwrap();

    dispatch(&state, "org", &Event::crash("a", false, Some(1)))
        .await
        .unwrap();
    process_due(&state).await.unwrap();
    let d = &deliveries(&state).await[0];
    assert_eq!((d.1.as_str(), d.2), ("pending", 1));
    // Backed off: not due again yet.
    process_due(&state).await.unwrap();
    assert_eq!(seen.lock().unwrap().len(), 1);
    {
        let seen = seen.lock().unwrap();
        let (_, h, body) = &seen[0];
        assert_eq!(h["x-hoplet-signature-256"], sign("shh", body));
        assert_eq!(h["x-hoplet-event"], "app.crashed");
        assert_eq!(h["authorization"], "Bearer runner");
    }
    for _ in 0..6 {
        run_queue(&state).await;
    }
    let d = &deliveries(&state).await[0];
    assert_eq!((d.1.as_str(), d.2), ("failed", i64::from(MAX_ATTEMPTS)));
    assert_eq!(seen.lock().unwrap().len(), MAX_ATTEMPTS as usize);

    status.store(400, Ordering::SeqCst);
    age(&state, time::Duration::hours(2)).await;
    dispatch(&state, "org", &Event::crash("a", false, Some(1)))
        .await
        .unwrap();
    process_due(&state).await.unwrap();
    let d = deliveries(&state).await.pop().unwrap();
    assert_eq!((d.1.as_str(), d.2), ("failed", 1));
}

#[tokio::test]
async fn private_targets_are_refused_at_send_time() {
    let (_dir, mut state, _) = test_state().await;
    // The alert setting for private targets does not apply to webhooks.
    Arc::make_mut(&mut state.config).allow_private_alerts = true;
    let (url, seen) = receiver(Arc::new(AtomicU16::new(200))).await;
    let port = url.rsplit(':').next().unwrap();
    // Stored rows are checked again, whatever the form of the address.
    for (i, target) in [
        url.clone(),
        format!("http://localhost:{port}"),
        format!("http://2130706433:{port}"),
        format!("http://[::ffff:127.0.0.1]:{port}"),
        "http://169.254.169.254/latest/meta-data".to_owned(),
    ]
    .iter()
    .enumerate()
    {
        let id = format!("h{i}");
        add_hook(
            &state,
            &id,
            &format!("{target}/x"),
            &[WebhookEvent::AppCrashed],
        )
        .await;
        send_test(&state, "org", &id).await.unwrap();
    }
    for d in deliveries(&state).await {
        assert_eq!(d.1, "failed");
        assert_eq!(d.3.as_deref(), Some("target address is not allowed"));
    }
    assert!(seen.lock().unwrap().is_empty());
    // A public name that resolves to a private address is stopped at connect.
    let Err(e) = SafeDnsResolver.resolve("localhost".parse().unwrap()).await else {
        panic!("loopback must not resolve");
    };
    assert!(e.to_string().contains("target address is not allowed"));
}

#[tokio::test]
async fn redirects_are_not_followed() {
    let (_dir, state, _) = test_state().await;
    let (inner, seen) = receiver(Arc::new(AtomicU16::new(200))).await;
    let to = format!("{inner}/secret");
    let (outer, _task) = serve(Router::new().route(
        "/x",
        post(move || async move { (StatusCode::TEMPORARY_REDIRECT, [("location", to)]) }),
    ))
    .await;
    trust(&outer);
    add_hook(
        &state,
        "h",
        &format!("{outer}/x"),
        &[WebhookEvent::AppCrashed],
    )
    .await;
    send_test(&state, "org", "h").await.unwrap();
    assert_eq!(deliveries(&state).await[0].1, "failed");
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn github_gets_a_repository_dispatch_with_a_narrow_token() {
    let (_dir, mut state, _) = test_state().await;
    add_app(&state, "a").await;
    sqlx::query(
        "INSERT INTO github_apps (org_id, app_id, slug, name, html_url, owner, client_id,
                                  client_secret, webhook_secret, private_key)
         VALUES ('org', 1, 's', 'n', 'u', 'acme', 'c', ?, ?, ?)",
    )
    .bind(state.vault.encrypt("x").unwrap())
    .bind(state.vault.encrypt("x").unwrap())
    .bind(
        state
            .vault
            .encrypt(crate::github::tests::test_key())
            .unwrap(),
    )
    .execute(&state.db)
    .await
    .unwrap();
    let bodies: Arc<Mutex<Vec<Value>>> = Default::default();
    let (token_log, dispatch_log) = (bodies.clone(), bodies.clone());
    let mock = Router::new()
        .route(
            "/repos/acme/site/installation",
            get(|| async { Json(json!({ "id": 7 })) }),
        )
        .route(
            "/app/installations/7/access_tokens",
            post(move |Json(b): Json<Value>| async move {
                token_log.lock().unwrap().push(b);
                Json(json!({ "token": "ghs" }))
            }),
        )
        .route(
            "/repos/acme/site/dispatches",
            post(move |h: HeaderMap, Json(b): Json<Value>| async move {
                assert_eq!(h["authorization"], "Bearer ghs");
                dispatch_log.lock().unwrap().push(b);
                StatusCode::NO_CONTENT
            }),
        );
    let (api, _task) = serve(mock).await;
    Arc::make_mut(&mut state.config).github_api = api;
    add_hook(
        &state,
        "h",
        "https://unused.example.com",
        &[WebhookEvent::AppCrashed],
    )
    .await;
    sqlx::query("UPDATE event_webhooks SET kind = 'github', github_json = ?")
        .bind(r#"{"mode":"repository_dispatch"}"#)
        .execute(&state.db)
        .await
        .unwrap();

    dispatch(&state, "org", &Event::crash("a", false, Some(1)))
        .await
        .unwrap();
    process_due(&state).await.unwrap();
    assert_eq!(deliveries(&state).await[0].1, "delivered");
    {
        let bodies = bodies.lock().unwrap();
        assert_eq!(
            bodies[0],
            json!({ "repositories": ["site"], "permissions": { "contents": "write" } })
        );
        assert_eq!(bodies[1]["event_type"], "hoplet.app.crashed");
        let client = bodies[1]["client_payload"].as_object().unwrap();
        assert!(client.len() <= 10);
        assert_eq!(client["app"]["id"], "a");
    }

    // With no repository set, a test borrows one from an app in scope.
    let sent = send_test(&state, "org", "h").await.unwrap();
    assert!(sent.is_some());
    assert_eq!(deliveries(&state).await.pop().unwrap().1, "delivered");
}

#[tokio::test]
async fn tests_are_rate_limited() {
    let (_dir, state, _) = test_state().await;
    add_hook(
        &state,
        "h",
        "http://10.0.0.1/x",
        &[WebhookEvent::AppCrashed],
    )
    .await;
    sqlx::query("UPDATE event_webhooks SET max_per_hour = 2")
        .execute(&state.db)
        .await
        .unwrap();
    assert!(send_test(&state, "org", "h").await.unwrap().is_some());
    assert!(send_test(&state, "org", "h").await.unwrap().is_none());
    age(&state, time::Duration::seconds(11)).await;
    assert!(send_test(&state, "org", "h").await.unwrap().is_some());
    age(&state, time::Duration::seconds(11)).await;
    assert!(send_test(&state, "org", "h").await.unwrap().is_none());
    // Another organization cannot fire it at all.
    age(&state, time::Duration::hours(2)).await;
    assert!(send_test(&state, "other", "h").await.unwrap().is_none());
}

#[tokio::test]
async fn crash_facts_survive_when_the_incident_cannot_be_built() {
    let (_dir, state, _) = test_state().await;
    let gone = Subject {
        app: Some(WebhookRef {
            id: "gone".into(),
            name: "gone".into(),
        }),
        ..Default::default()
    };
    let p = payload(&state, "org", &Event::crash("gone", true, Some(137)), &gone)
        .await
        .unwrap();
    assert!(p.incident_id.is_none());
    let crash = p.crash.unwrap();
    assert_eq!((crash.exit_code, crash.oom_killed), (Some(137), true));
}

#[tokio::test]
async fn the_api_checks_targets_scope_and_role_and_hides_secrets() {
    let (_dir, state, _) = test_state().await;
    sqlx::raw_sql(
        "INSERT INTO organizations (id, name, slug) VALUES ('other', 'Other', 'other');
         INSERT INTO projects (id, org_id, name, slug) VALUES ('theirs', 'other', 'T', 't');",
    )
    .execute(&state.db)
    .await
    .unwrap();
    let (base, _task) = serve(crate::routes::app(state.clone())).await;
    let http = reqwest::Client::new();
    let create = async |body: Value| {
        http.post(format!("{base}/api/v1/webhooks"))
            .bearer_auth(TOKEN)
            .json(&body)
            .send()
            .await
            .unwrap()
    };
    let good = json!({
        "name": "triage", "kind": "json", "url": "https://hooks.example.com/t0ken",
        "events": ["app.crashed"], "headers": [{ "name": "Authorization", "value": "Bearer s3cret" }]
    });
    for (field, value, status) in [
        ("url", json!("http://127.0.0.1:2019/stop"), 422),
        ("url", json!("http://10.0.0.4/hook"), 422),
        ("headers", json!([{ "name": "Host", "value": "x" }]), 422),
        (
            "headers",
            json!([{ "name": "a", "value": "x\r\ny: z" }]),
            422,
        ),
        ("cooldown_seconds", json!(0), 422),
        ("max_per_hour", json!(1000), 422),
        ("events", json!([]), 422),
        ("filter", json!({ "project_ids": ["theirs"] }), 404),
    ] {
        let mut body = good.clone();
        body[field] = value;
        assert_eq!(create(body).await.status(), status, "{field}");
    }
    let res = create(good).await;
    assert_eq!(res.status(), 201);
    let text = res.text().await.unwrap();
    assert!(!text.contains("t0ken") && !text.contains("s3cret"));
    let created: hoplet_api::CreatedWebhook = serde_json::from_str(&text).unwrap();
    assert!(created.signing_secret.is_some());
    assert_eq!(created.webhook.header_names, ["Authorization"]);

    // The receiver is fixed: only its path can change.
    let url = format!("{base}/api/v1/webhooks/{}", created.webhook.id);
    let patch = async |body: Value| {
        http.patch(&url)
            .bearer_auth(TOKEN)
            .json(&body)
            .send()
            .await
            .unwrap()
            .status()
    };
    for moved in [
        "https://elsewhere.example.net/x",
        "http://hooks.example.com/x",
        "https://hooks.example.com:8443/x",
    ] {
        let body = json!({ "url": moved, "headers": [] });
        assert_eq!(patch(body).await, 422, "{moved}");
    }
    assert_eq!(
        patch(json!({ "url": "https://hooks.example.com/new" })).await,
        200
    );

    // An API token may read, but not change or fire a target.
    sqlx::query("UPDATE api_tokens SET kind = 'api'")
        .execute(&state.db)
        .await
        .unwrap();
    assert_eq!(patch(json!({ "enabled": false })).await, 403);
    for (method, path) in [("POST", format!("{url}/test")), ("DELETE", url.clone())] {
        let res = http
            .request(method.parse().unwrap(), path)
            .bearer_auth(TOKEN)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 403, "{method}");
    }
    let res = http.get(&url).bearer_auth(TOKEN).send().await.unwrap();
    assert_eq!(res.status(), 200);

    sqlx::query("UPDATE api_tokens SET role = 'developer'")
        .execute(&state.db)
        .await
        .unwrap();
    let res = http.get(&url).bearer_auth(TOKEN).send().await.unwrap();
    assert_eq!(res.status(), 403);
}
