//! Runtime inventory deliberately excludes environment, commands and label values.
pub mod apps;
pub mod plan;
pub mod source;
#[cfg(target_os = "linux")]
pub mod transfer;
use serde::Serialize;
use serde_json::Value;

pub fn blocked<'a>(name: &str, image: &str, keys: impl IntoIterator<Item = &'a str>) -> bool {
    let repo = image
        .rsplit('/')
        .next()
        .unwrap_or("")
        .split([':', '@'])
        .next()
        .unwrap_or("");
    matches!(
        repo,
        "traefik" | "coolify" | "dokploy" | "coolify-realtime" | "coolify-sentinel"
    ) || matches!(
        name.trim_start_matches('/'),
        "coolify"
            | "coolify-db"
            | "coolify-redis"
            | "coolify-proxy"
            | "coolify-realtime"
            | "dokploy"
            | "dokploy-traefik"
            | "dokploy-postgres"
            | "dokploy-redis"
    ) || keys.into_iter().any(|k| {
        k.starts_with("com.docker.swarm.")
            || k.starts_with("com.docker.stack.")
            || k.starts_with("io.kubernetes.")
    })
}

#[derive(Serialize, Debug)]
pub struct Resource {
    pub id: String,
    pub name: String,
    pub source: &'static str,
    pub state: String,
    pub status: &'static str,
    pub mounts: usize,
    pub writable_mounts: usize,
    pub networks: usize,
}
pub fn inspect(v: &Value) -> Option<Resource> {
    let field = |path: &str| v.pointer(path)?.as_str();
    let id = field("/Id").or_else(|| field("/ID"))?;
    let name = field("/Name")?.trim_start_matches('/');
    let image = field("/Config/Image").or_else(|| field("/ImageName"))?;
    let labels = v.pointer("/Config/Labels")?;
    if !labels.is_null() && !labels.is_object() {
        return None;
    }
    let keys = labels
        .as_object()
        .into_iter()
        .flat_map(|m| m.keys().map(String::as_str));
    let has = |prefix: &str| keys.clone().any(|k| k.starts_with(prefix));
    let source = if has("coolify.") {
        "coolify"
    } else if has("dokploy.") {
        "dokploy"
    } else if has("com.docker.swarm.") || has("com.docker.stack.") {
        "swarm"
    } else if has("com.docker.compose.") {
        "compose"
    } else {
        "unknown"
    };
    let mounts = v.get("Mounts")?.as_array()?;
    let status = if has("hoplet.system") || has("hoplet.managed") || name == "hoplet-caddy" {
        "excluded"
    } else if blocked(name, image, keys) {
        "blocked"
    } else {
        "review"
    };
    Some(Resource {
        id: id.into(),
        name: name.into(),
        source,
        state: field("/State/Status")?.into(),
        status,
        mounts: mounts.len(),
        writable_mounts: mounts.iter().filter(|m| m["RW"] != false).count(),
        networks: v.pointer("/NetworkSettings/Networks")?.as_object()?.len(),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn swarm_is_blocked() {
        assert!(blocked("api", "org/api", ["com.docker.swarm.service.id"]));
        assert!(!blocked("api", "org/api", ["coolify.managed"]));
    }
}
