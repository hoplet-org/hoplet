//! Optional static IPv4 slots outside Docker's dynamic allocation range.
//! Never persist a lease obtained from Docker's dynamic pool in Caddy.
use super::DockerRuntime;
use crate::deploy::{LABEL_APP, LABEL_DEPLOYMENT, LABEL_MANAGED};
use bollard::models::{ContainerInspectResponse, NetworkInspect};
use ipnet::Ipv4Net;
use std::{
    collections::{HashMap, HashSet},
    net::Ipv4Addr,
    time::Duration,
};

pub(super) type Slots = HashMap<String, Vec<Ipv4Addr>>;

pub(super) fn parse(raw: &str) -> anyhow::Result<Slots> {
    let slots: Slots = serde_json::from_str(raw)?;
    let mut seen = HashSet::new();
    for ips in slots.values() {
        for ip in ips {
            anyhow::ensure!(
                ip.is_private() && seen.insert(ip),
                "direct routing requires unique private IPv4 slots"
            );
        }
    }
    Ok(slots)
}

fn reserved(n: &NetworkInspect, ip: Ipv4Addr) -> Option<()> {
    if n.driver.as_deref()? != "bridge"
        || n.scope.as_deref()? != "local"
        || n.labels.as_ref()?.get(LABEL_MANAGED)? != "true"
    {
        return None;
    }
    let configs = n.ipam.as_ref()?.config.as_ref()?;
    let [pool] = configs.as_slice() else {
        return None;
    };
    let subnet: Ipv4Net = pool.subnet.as_ref()?.parse().ok()?;
    let dynamic: Ipv4Net = pool.ip_range.as_ref()?.parse().ok()?;
    (ip.is_private()
        && subnet.contains(&ip)
        && subnet.contains(&dynamic)
        && !dynamic.contains(&ip)
        && ip != subnet.network()
        && ip != subnet.broadcast()
        && pool.gateway.as_ref()?.parse::<Ipv4Addr>().ok()? != ip
        && !pool
            .auxiliary_addresses
            .iter()
            .flat_map(|m| m.values())
            .any(|s| s.parse() == Ok(ip)))
    .then_some(())
}

fn endpoint(
    c: &ContainerInspectResponse,
    app: &str,
    deployment: &str,
    network: &str,
    port: u16,
    host: u16,
) -> Option<Ipv4Addr> {
    let labels = c.config.as_ref()?.labels.as_ref()?;
    if labels.get(LABEL_MANAGED)? != "true"
        || labels.get(LABEL_APP)? != app
        || labels.get(LABEL_DEPLOYMENT)? != deployment
        || c.state.as_ref()?.running != Some(true)
    {
        return None;
    }
    let settings = c.network_settings.as_ref()?;
    let bindings = settings
        .ports
        .as_ref()?
        .get(&format!("{port}/tcp"))?
        .as_ref()?;
    if !bindings.iter().any(|b| {
        b.host_ip.as_deref() == Some("127.0.0.1")
            && b.host_port.as_deref().and_then(|s| s.parse().ok()) == Some(host)
    }) {
        return None;
    }
    let ep = settings.networks.as_ref()?.get(network)?;
    let ip = ep.ip_address.as_ref()?.parse().ok()?;
    (ep.ipam_config.as_ref()?.ipv4_address.as_ref()?.parse() == Ok(ip)).then_some(ip)
}

impl DockerRuntime {
    async fn direct_network(&self, name: &str) -> Option<NetworkInspect> {
        if !cfg!(target_os = "linux") || self.is_podman().await.ok()? {
            return None;
        }
        let info = self.api.info().await.ok()?;
        if info.os_type.as_deref()? != "linux"
            || info
                .security_options?
                .iter()
                .any(|s| s.contains("rootless"))
        {
            return None;
        }
        self.api.inspect_network(name, None).await.ok()
    }

    pub(super) async fn available_slot(&self, spec: &super::ContainerSpec) -> Option<Ipv4Addr> {
        let slots = self.direct.get(spec.labels.get(LABEL_APP)?)?;
        let n = self.direct_network(spec.network.as_deref()?).await?;
        let used = n.containers.as_ref()?;
        slots.iter().copied().find(|ip| {
            reserved(&n, *ip).is_some()
                && !used.values().any(|ep| {
                    ep.ipv4_address
                        .as_deref()
                        .and_then(|s| s.split('/').next()?.parse().ok())
                        == Some(*ip)
                })
        })
    }

    pub(super) async fn resolve_direct(
        &self,
        id: &str,
        app: &str,
        dep: &str,
        network: &str,
        port: u16,
        host: u16,
    ) -> Option<Ipv4Addr> {
        let slots = self.direct.get(app)?;
        let c = self.api.inspect_container(id, None).await.ok()?;
        if c.id.as_deref()? != id {
            return None;
        }
        let ip = endpoint(&c, app, dep, network, port, host)?;
        if !slots.contains(&ip) {
            return None;
        }
        let n = self.direct_network(network).await?;
        reserved(&n, ip)?;
        let ep = c
            .network_settings
            .as_ref()?
            .networks
            .as_ref()?
            .get(network)?;
        if ep.network_id.as_ref()? != n.id.as_ref()?
            || n.containers.as_ref()?.get(id)?.endpoint_id.as_ref()? != ep.endpoint_id.as_ref()?
        {
            return None;
        }
        tokio::time::timeout(
            Duration::from_millis(200),
            tokio::net::TcpStream::connect((ip, port)),
        )
        .await
        .ok()?
        .ok()?;
        Some(ip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_matching_static_endpoint_and_deployment() {
        let mut c: ContainerInspectResponse = serde_json::from_value(serde_json::json!({
            "Config":{"Labels":{"hoplet.managed":"true","hoplet.app":"app","hoplet.deployment":"deploy"}},
            "State":{"Running":true},
            "NetworkSettings":{
                "Ports":{"80/tcp":[{"HostIp":"127.0.0.1","HostPort":"23456"}]},
                "Networks":{"project":{"IPAddress":"10.1.0.5","IPAMConfig":{"IPv4Address":"10.1.0.5"}},
                            "other":{"IPAddress":"10.1.0.6"}}
            }
        })).unwrap();
        assert_eq!(
            endpoint(&c, "app", "deploy", "project", 80, 23456),
            Some(Ipv4Addr::new(10, 1, 0, 5))
        );
        for (app, dep, net, port, host) in [
            ("wrong", "deploy", "project", 80, 23456),
            ("app", "old", "project", 80, 23456),
            ("app", "deploy", "other", 80, 23456),
            ("app", "deploy", "project", 81, 23456),
            ("app", "deploy", "project", 80, 23457),
        ] {
            assert!(endpoint(&c, app, dep, net, port, host).is_none());
        }
        c.state.as_mut().unwrap().running = Some(false);
        assert!(endpoint(&c, "app", "deploy", "project", 80, 23456).is_none());
    }

    #[test]
    fn reject_unreserved_or_duplicate_addresses() {
        assert!(parse(r#"{"a":["10.1.0.5"],"b":["10.1.0.5"]}"#).is_err());
        assert!(parse(r#"{"a":["127.0.0.1"]}"#).is_err());
        let mut n:NetworkInspect=serde_json::from_value(serde_json::json!({
            "Driver":"bridge","Scope":"local","Labels":{"hoplet.managed":"true"},
            "IPAM":{"Config":[{"Subnet":"10.1.0.0/24","IPRange":"10.1.0.128/25","Gateway":"10.1.0.1"}]}
        })).unwrap();
        assert!(reserved(&n, "10.1.0.5".parse().unwrap()).is_some());
        for bad in ["10.1.0.1", "10.1.0.175", "10.2.0.3"] {
            assert!(reserved(&n, bad.parse().unwrap()).is_none());
        }
        n.labels = None;
        assert!(reserved(&n, "10.1.0.5".parse().unwrap()).is_none());
    }
}
