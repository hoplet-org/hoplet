//! `hoplet status`.

use serde_json::json;

use crate::api::Client;
use crate::error::CliResult;
use crate::ops;
use crate::output::{OutputOpts, bytes, label, print_structured, style_status};

pub async fn run(api: &Client, out: OutputOpts) -> CliResult<()> {
    let snap = ops::system::status(api).await?;
    if out.is_structured() {
        return print_structured(
            &json!({
                "server": api.base(),
                "me": snap.me,
                "system": snap.system,
                "meta": snap.meta,
                "network": snap.network,
            }),
            out.format,
        );
    }
    if out.is_name() {
        println!("{}", snap.me.org.name);
        return Ok(());
    }
    crate::telemetry::show_server_notice(api).await;
    let me = snap.me;
    let sys = snap.system;
    println!(
        "{} ({}) in {}, as {}",
        me.user.name,
        me.user.email,
        me.org.name,
        label(&me.role)
    );
    println!("Server   {} · Hoplet {}", api.base(), sys.version);
    let mode_str = snap.meta.as_ref().and_then(|m| m.mode).map(|m| m.as_str());
    let access_str = snap
        .meta
        .as_ref()
        .and_then(|m| m.access)
        .or_else(|| snap.network.as_ref().map(|n| n.dashboard_access))
        .map(|a| a.as_str());
    match (mode_str, access_str) {
        (Some(m), Some(a)) => println!("Mode     {m} · access: {a}"),
        (Some(m), None) => println!("Mode     {m}"),
        (None, Some(a)) => println!("Access   {a}"),
        (None, None) => {}
    }
    if let Some(d) = snap
        .network
        .as_ref()
        .and_then(|n| n.dashboard_domain.as_ref())
    {
        let scheme = if d.tls_mode == hoplet_api::TlsMode::Off {
            "http"
        } else {
            "https"
        };
        let tls = match d.tls_mode {
            hoplet_api::TlsMode::Auto => "auto",
            hoplet_api::TlsMode::Internal => "internal",
            hoplet_api::TlsMode::Tailscale => "tailscale",
            hoplet_api::TlsMode::Off => "off",
        };
        println!("Domain   {scheme}://{} (TLS: {tls})", d.host);
    }
    match (&sys.engine, &sys.engine_version) {
        (Some(engine), Some(version)) => println!("Engine   {engine} {version}"),
        _ => println!("Engine   {}", style_status("not reachable")),
    }
    let proxy_line = if !sys.proxy_ready {
        style_status("not reachable")
    } else if sys.proxy_sync_ok == Some(false) {
        match sys.proxy_sync_error.as_deref() {
            Some(err) => format!("{} ({err})", style_status("sync error")),
            None => style_status("sync error"),
        }
    } else {
        style_status("ready")
    };
    println!("Proxy    {proxy_line}");
    println!(
        "Apps     {} running of {}",
        sys.apps_running, sys.apps_total
    );
    println!(
        "Load     CPU {:.0}% · memory {} of {} · disk {} of {}",
        sys.cpu_percent,
        bytes(sys.memory_used),
        bytes(sys.memory_total),
        bytes(sys.disk_used),
        bytes(sys.disk_total)
    );
    Ok(())
}
