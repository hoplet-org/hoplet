#![cfg(unix)]
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn scan_is_read_only_redacted_and_reports_incomplete_inventory() {
    let dir = tempfile::tempdir().unwrap();
    let id = "a".repeat(64);
    for engine in ["docker", "podman"] {
        let path = dir.path().join(engine);
        fs::write(&path,r#"#!/bin/sh
echo "$*" >> "$HOME/calls"
case "$*" in
 "ps -aq --no-trunc") echo "$ID";;
 "container inspect $ID")
 if [ "$FAIL" = yes ]; then echo CANARY >&2; exit 1; fi
 echo '[{"Id":"'"$ID"'","Name":"/app","Config":{"Image":"api","Labels":{"coolify.managed":"CANARY"},"Env":["PASSWORD=CANARY"]},"State":{"Status":"running"},"Mounts":[{"RW":true}],"NetworkSettings":{"Networks":{}}}]';;
 *) exit 99;;
esac
"#).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        for fail in ["no", "yes"] {
            let calls = dir.path().join("calls");
            fs::write(&calls, "").unwrap();
            let result = Command::new(env!("CARGO_BIN_EXE_hoplet"))
                .env_clear()
                .env("HOME", dir.path())
                .env("PATH", dir.path())
                .env("ID", &id)
                .env("FAIL", fail)
                .args(["migrate", "scan", "--engine", engine, "--json"])
                .output()
                .unwrap();
            assert_eq!(
                result.status.success(),
                fail == "no",
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert_eq!(
                fs::read_to_string(calls).unwrap(),
                format!("ps -aq --no-trunc\ncontainer inspect {id}\n")
            );
            for bytes in [&result.stdout, &result.stderr] {
                assert!(!String::from_utf8_lossy(bytes).contains("CANARY"))
            }
            let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
            if fail == "yes" {
                assert_eq!(report["uninspected"][0], id)
            } else {
                assert_eq!(report["resources"][0]["source"], "coolify");
                assert_eq!(report["resources"][0]["writable_mounts"], 1);
            }
        }
    }
}

#[test]
fn platform_scan_rejects_redirects_without_printing_token() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        process::Stdio,
        time::Duration,
    };
    for (source, header) in [
        ("coolify", "authorization: bearer canary"),
        ("dokploy", "x-api-key: canary"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let mut child = Command::new(env!("CARGO_BIN_EXE_hoplet"))
            .env_clear()
            .args([
                "migrate",
                "scan",
                "--source",
                source,
                "--url",
                &url,
                "--token-stdin",
                "--json",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"CANARY\n").unwrap();
        listener.set_nonblocking(true).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let mut stream = loop {
            if let Ok((stream, _)) = listener.accept() {
                break stream;
            }
            if child.try_wait().unwrap().is_some() || std::time::Instant::now() > deadline {
                let _ = child.kill();
                panic!(
                    "no request for {source}: {:?}",
                    child.wait_with_output().unwrap()
                );
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        use std::io::{BufRead, BufReader};
        let mut reader = BufReader::new(&mut stream).take(8192);
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n") {
            assert!(reader.read_until(10, &mut bytes).unwrap() > 0);
        }

        assert!(
            String::from_utf8_lossy(&bytes)
                .to_ascii_lowercase()
                .contains(header)
        );
        stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/CANARY\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(err.contains("redirect") && !err.contains("CANARY"), "{err}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn plan_and_export_write_private_redacted_files() {
    use axum::{Json, Router, http::Uri};
    use serde_json::json;
    use std::{io::Write, process::Stdio};

    let app = Router::new().fallback(|uri: Uri| async move {
        Json(match uri.path() {
            "/api/v1/version" => json!("4.0.0"),
            "/api/v1/teams/current" => json!({"id": 1, "name": "Root"}),
            "/api/v1/teams" => json!([{"id": 1}]),
            "/api/v1/projects" => json!([{"uuid": "p1", "name": "shop"}]),
            "/api/v1/projects/p1/environments" => {
                json!([{"id": 7, "uuid": "e1", "name": "production"}])
            }
            "/api/v1/projects/p1/e1" => json!({"applications": [{
                "uuid": "app1", "name": "web", "build_pack": "dockerfile",
                "git_repository": "https://x:CANARY@github.com/o/r.git?t=CANARY",
                "git_branch": "main", "fqdn": "https://shop.example.com",
                "custom_docker_run_options": "CANARY", "install_command": "echo CANARY",
            }]}),
            "/api/v1/applications/app1/envs" => {
                json!([{"key": "API_KEY", "value": "CANARY"}])
            }
            "/api/v1/applications/app1/storages" => {
                json!({"persistent_storages": [], "file_storages": [
                    {"mount_path": "/app/.env", "content": "CANARY"}
                ]})
            }
            _ => json!([]),
        })
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("export");
    let inputs = dir.path().join("inputs.json");
    fs::write(&inputs, r#"{"ports":{"app1":3000}}"#).unwrap();
    let run = |args: &[&str]| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_hoplet"))
            .env_clear()
            .env("HOME", dir.path())
            .args(["migrate"])
            .args(args)
            .args(["--source", "coolify", "--url", &url, "--token-stdin"])
            .arg("--inputs")
            .arg(&inputs)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"token\n").unwrap();
        child.wait_with_output().unwrap()
    };

    let planned = run(&["plan", "--json"]);
    assert!(planned.status.success(), "{planned:?}");
    assert!(!String::from_utf8_lossy(&planned.stdout).contains("CANARY"));
    let plan: serde_json::Value = serde_json::from_slice(&planned.stdout).unwrap();
    assert_eq!(plan["status"], "input_required");

    let exported = run(&["export", "--dir", output.to_str().unwrap()]);
    assert!(exported.status.success(), "{exported:?}");
    assert_eq!(
        fs::metadata(&output).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let mut names = Vec::new();
    for entry in fs::read_dir(&output).unwrap() {
        let entry = entry.unwrap();
        assert_eq!(
            entry.metadata().unwrap().permissions().mode() & 0o777,
            0o600
        );
        let text = fs::read_to_string(entry.path()).unwrap();
        assert!(!text.contains("CANARY"), "{text}");
        names.push(entry.file_name().into_string().unwrap());
    }
    names.sort();
    assert_eq!(
        names,
        [
            "README.md",
            "report.json",
            "shop-production.hoplet.toml",
            "variables.env.template"
        ]
    );
    let toml = fs::read_to_string(output.join("shop-production.hoplet.toml")).unwrap();
    assert!(toml.contains("vault:web/API_KEY"), "{toml}");

    let again = run(&["export", "--dir", output.to_str().unwrap()]);
    assert!(!again.status.success());
    assert!(String::from_utf8_lossy(&again.stderr).contains("not empty"));
}
