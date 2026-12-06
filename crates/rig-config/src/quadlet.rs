//! Podman Quadlet (`.container`, `.network`, `.volume`) unit export from `rig.toml` v2.

use std::collections::BTreeSet;

use rig_api::{ProjectSpec, ServiceKind, ServiceSourceSpec};

use crate::{canonical::normalize, units::format_bytes};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuadletFile {
    pub filename: String,
    pub content: String,
}

fn slug(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// Export systemd Quadlet `.network`, `.volume`, and `.container` unit files for `spec`.
pub fn export_quadlet(spec: &ProjectSpec, service_filter: Option<&str>) -> Vec<QuadletFile> {
    let norm = normalize(spec);
    let proj_slug = {
        let s = slug(&norm.project.name);
        if s.is_empty() { "project".into() } else { s }
    };
    let net_name = format!("rig-{proj_slug}");
    let mut files = Vec::new();
    let mut volumes = BTreeSet::new();

    files.push(QuadletFile {
        filename: format!("{net_name}.network"),
        content: format!(
            "# {net_name}.network (Podman Quadlet)\n\
             [Unit]\n\
             Description=Rig private network for {proj}\n\n\
             [Network]\n\
             NetworkName={net_name}\n\
             Label=rig.managed=true\n",
            proj = norm.project.name
        ),
    });

    for (name, svc) in &norm.services {
        if let Some(filter) = service_filter
            && filter != name
        {
            continue;
        }
        if svc.kind == Some(ServiceKind::Static) || svc.static_site.is_some() {
            continue;
        }
        let svc_slug = slug(name);
        let image = match (&svc.source, &svc.from) {
            (Some(ServiceSourceSpec::Image { image }), _) => image.clone(),
            (_, Some(from_svc)) => format!("rig-{proj_slug}-{}:latest", slug(from_svc)),
            _ => format!("rig-{proj_slug}-{svc_slug}:latest"),
        };
        let port = svc.port.unwrap_or(3000);

        let mut c = String::new();
        c.push_str(&format!("# rig-{proj_slug}-{svc_slug}.container (Podman Quadlet)\n"));
        c.push_str("[Unit]\n");
        c.push_str(&format!(
            "Description=Rig service {name} ({proj})\n",
            proj = norm.project.name
        ));
        c.push_str("After=network-online.target\n\n");
        c.push_str("[Container]\n");
        c.push_str(&format!("ContainerName=rig-{proj_slug}-{svc_slug}\n"));
        c.push_str(&format!("Image={image}\n"));
        c.push_str(&format!("Network={net_name}.network\n"));
        c.push_str(&format!("NetworkAlias={name}\n"));
        c.push_str(&format!("PublishPort=127.0.0.1::{port}\n"));
        c.push_str("Label=rig.managed=true\n");
        c.push_str(&format!("Label=rig.service={name}\n"));
        c.push_str("NoNewPrivileges=true\n");
        c.push_str("DropCapability=NET_RAW\n");
        c.push_str("PidsLimit=512\n");

        if let Some(rt) = &svc.runtime {
            if let Some(shm) = rt.shm_size_bytes {
                c.push_str(&format!("ShmSize={}\n", format_bytes(shm)));
            }
            if rt.read_only == Some(true) {
                c.push_str("ReadOnly=true\n");
            }
            if rt.init == Some(true) {
                c.push_str("RunInit=true\n");
            }
            if let Some(user) = &rt.user {
                c.push_str(&format!("User={user}\n"));
            }
            if let Some(sig) = &rt.stop_signal {
                c.push_str(&format!("StopSignal={sig}\n"));
            }
            if let Some(timeout) = rt.stop_timeout_secs {
                c.push_str(&format!("StopTimeout={timeout}\n"));
            }
            for cap in &rt.cap_add {
                c.push_str(&format!("AddCapability={cap}\n"));
            }
            for tmpfs in &rt.tmpfs {
                c.push_str(&format!("Tmpfs={tmpfs}\n"));
            }
            for (k, v) in &rt.ulimits {
                c.push_str(&format!("Ulimit={k}={v}\n"));
            }
        }

        if let Some(health) = &svc.health
            && let Some(path) = &health.path
        {
            c.push_str(&format!(
                "HealthCmd=curl -fsS http://127.0.0.1:{port}{path} || exit 1\n"
            ));
            c.push_str("HealthInterval=15s\n");
            if let Some(grace) = health.grace_secs
                && grace > 0
            {
                c.push_str(&format!("HealthStartPeriod={grace}s\n"));
            }
        }

        for vol in &svc.volumes {
            if let Some((src, rest)) = vol.split_once(':') {
                if !src.starts_with('/') {
                    let vname = format!("rig-{proj_slug}-{}", slug(src));
                    volumes.insert(vname.clone());
                    c.push_str(&format!("Volume={vname}.volume:{rest}\n"));
                } else {
                    c.push_str(&format!("Volume={vol}\n"));
                }
            } else {
                let vname = format!("rig-{proj_slug}-{svc_slug}-data");
                volumes.insert(vname.clone());
                c.push_str(&format!("Volume={vname}.volume:{vol}\n"));
            }
        }

        for (k, v) in &svc.env {
            if let Some(vault_path) = v.strip_prefix("vault:") {
                let sec_name = format!("rig-{proj_slug}-{}", slug(vault_path));
                c.push_str(&format!("Secret={sec_name},type=env,target={k}\n"));
            } else {
                c.push_str(&format!("Environment={k}={v}\n"));
            }
        }
        if let Some(start) = &svc.start {
            c.push_str(&format!("Exec={start}\n"));
        }

        c.push_str("\n[Service]\n");
        c.push_str("Restart=always\n");
        if let Some(mem) = &svc.memory {
            if let Some(max) = mem.max_bytes {
                c.push_str(&format!("MemoryMax={}\n", format_bytes(max)));
            }
            if let Some(high) = mem.high_bytes {
                c.push_str(&format!("MemoryHigh={}\n", format_bytes(high)));
            }
        }
        if let Some(cpu) = svc.cpu {
            c.push_str(&format!("CPUQuota={:.0}%\n", cpu * 100.0));
        }
        c.push_str("\n[Install]\nWantedBy=default.target\n");

        files.push(QuadletFile {
            filename: format!("rig-{proj_slug}-{svc_slug}.container"),
            content: c,
        });
    }

    for vname in volumes {
        files.push(QuadletFile {
            filename: format!("{vname}.volume"),
            content: format!(
                "# {vname}.volume (Podman Quadlet)\n\
                 [Volume]\n\
                 VolumeName={vname}\n\
                 Label=rig.managed=true\n"
            ),
        });
    }

    files
}
