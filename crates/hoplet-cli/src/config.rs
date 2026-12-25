//! Saved servers ("contexts") in `~/.config/hoplet/config.toml`.
//!
//! The file holds API tokens, so it is written with mode 0600.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::Context as _;
use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::error::{CliError, CliResult};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
    pub url: String,
    pub token: String,
    /// Optional SHA-256 leaf certificate fingerprint for self-signed / `--tls internal` servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_tls_sha256: Option<String>,
    /// Optional metadata captured at `hoplet login`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

impl Context {
    pub fn basic(url: String, token: String) -> Self {
        Self {
            url,
            token,
            pinned_tls_sha256: None,
            user: None,
            org: None,
            role: None,
        }
    }
}

impl From<Context> for hoplet_client::ClientOptions {
    fn from(ctx: Context) -> Self {
        Self {
            base_url: ctx.url,
            token: Some(ctx.token),
            pinned_tls_sha256: ctx.pinned_tls_sha256,
            user_agent: concat!("hoplet-cli/", env!("CARGO_PKG_VERSION")).into(),
            verbose: false,
            warn_skew: true,
            extra_headers: Vec::new(),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Config {
    pub current: Option<String>,
    #[serde(default)]
    pub contexts: BTreeMap<String, Context>,
}

/// Overrides accepted by every server-talking command (flags + env vars).
#[derive(Debug, Clone, Default)]
pub struct ResolveOptions<'a> {
    pub context: Option<&'a str>,
    pub server: Option<&'a str>,
    pub token: Option<&'a str>,
    pub insecure: bool,
}

pub(crate) fn path() -> CliResult<PathBuf> {
    if let Some(explicit) = std::env::var_os("HOPLET_CONFIG") {
        return Ok(PathBuf::from(explicit));
    }
    let dir =
        dirs::config_dir().context("could not find your config directory. Set HOPLET_CONFIG")?;
    Ok(dir.join("hoplet").join("config.toml"))
}

impl Config {
    pub fn load() -> CliResult<Self> {
        let path = path()?;
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text)
                .with_context(|| format!("{} is not valid. Fix or delete it", path.display()))
                .map_err(CliError::from),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(anyhow::Error::from(e)
                .context(format!("could not read {}", path.display()))
                .into()),
        }
    }

    pub fn save(&self) -> CliResult<()> {
        let path = path()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(self)?;
        // Write a private temp file and rename it, so the token is never
        // readable by others and a crash cannot leave half a config.
        let tmp = path.with_extension("toml.tmp");
        {
            use std::io::Write;
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&tmp)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            }
            file.write_all(text.as_bytes())?;
        }
        std::fs::rename(&tmp, &path)
            .with_context(|| format!("could not write {}", path.display()))?;
        Ok(())
    }

    /// The context to use: `--server`/`HOPLET_URL` (with `HOPLET_TOKEN` or a matching saved context),
    /// else `--context`/`HOPLET_CONTEXT`, else `hoplet.toml`, else the current context.
    /// When `HOPLET_TOKEN` is set, it overrides the saved token on the resolved context.
    pub fn resolve_with(&self, opts: &ResolveOptions<'_>) -> CliResult<Context> {
        let token_override = opts.token.map(str::trim).filter(|t| !t.is_empty());

        if let Some(raw_server) = opts.server.map(str::trim).filter(|s| !s.is_empty()) {
            let url = normalize_url(raw_server, opts.insecure)?;
            let normalized = url.to_string();
            let matched = self
                .contexts
                .values()
                .find(|c| c.url.trim_end_matches('/') == normalized.trim_end_matches('/'));
            let token = token_override
                .map(str::to_owned)
                .or_else(|| matched.map(|c| c.token.clone()));
            let Some(token) = token else {
                return Err(CliError::auth(format!(
                    "no token for {normalized}. Set HOPLET_TOKEN or run: hoplet login {normalized}"
                )));
            };
            let mut ctx = Context::basic(normalized, token);
            ctx.pinned_tls_sha256 = matched.and_then(|c| c.pinned_tls_sha256.clone());
            return Ok(ctx);
        }

        let mut ctx = if opts.context.is_none()
            && let Ok(Some((_, link))) = crate::link::discover()
        {
            if let Some(ctx_name) = link
                .context
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                && self.contexts.contains_key(ctx_name)
            {
                self.resolve(Some(ctx_name))?
            } else if let Some(srv) = link
                .server
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let norm = normalize_url(srv, opts.insecure)?.to_string();
                if let Some(found) = self
                    .contexts
                    .values()
                    .find(|c| c.url.trim_end_matches('/') == norm.trim_end_matches('/'))
                {
                    found.clone()
                } else {
                    self.resolve(opts.context)?
                }
            } else {
                self.resolve(opts.context)?
            }
        } else {
            self.resolve(opts.context)?
        };

        if let Some(tok) = token_override {
            ctx.token = tok.to_owned();
        }
        Ok(ctx)
    }

    /// The saved context to use: the named one, else the current one.
    pub fn resolve(&self, name: Option<&str>) -> CliResult<Context> {
        let name = match name.or(self.current.as_deref()) {
            Some(n) => n,
            None => return Err(CliError::auth("not signed in. Run: hoplet login <url>")),
        };
        self.contexts.get(name).cloned().ok_or_else(|| {
            CliError::auth(format!(
                "there is no context called {name}. See: hoplet context"
            ))
        })
    }

    pub fn select(&mut self, name: &str) -> CliResult<()> {
        if !self.contexts.contains_key(name) {
            return Err(CliError::not_found(format!(
                "there is no context called {name}. See: hoplet context"
            )));
        }
        self.current = Some(name.to_string());
        Ok(())
    }

    pub fn rename(&mut self, old: &str, new_name: &str) -> CliResult<()> {
        let new_name = new_name.trim();
        if new_name.is_empty() {
            return Err(CliError::message("context name cannot be empty"));
        }
        if !self.contexts.contains_key(old) {
            return Err(CliError::not_found(format!(
                "there is no context called {old}. See: hoplet context"
            )));
        }
        if old == new_name {
            return Ok(());
        }
        if self.contexts.contains_key(new_name) {
            return Err(CliError::message(format!(
                "a context called {new_name} already exists"
            )));
        }
        if let Some(ctx) = self.contexts.remove(old) {
            self.contexts.insert(new_name.to_string(), ctx);
        }
        if self.current.as_deref() == Some(old) {
            self.current = Some(new_name.to_string());
        }
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> CliResult<()> {
        if self.contexts.remove(name).is_none() {
            return Err(CliError::not_found(format!(
                "there is no context called {name}. See: hoplet context"
            )));
        }
        if self.current.as_deref() == Some(name) {
            self.current = self.contexts.keys().next().cloned();
        }
        Ok(())
    }
}

/// Accepts `hoplet.example.com` or a full URL. Plain HTTP would send the token
/// in the clear, so it is only allowed to this machine unless `insecure`.
pub fn normalize_url(input: &str, insecure: bool) -> CliResult<Url> {
    let input = input.trim();
    let with_scheme = if input.contains("://") {
        input.to_string()
    } else {
        format!("https://{input}")
    };
    let mut url =
        Url::parse(&with_scheme).with_context(|| format!("{input} is not a valid address"))?;
    let host = url.host_str().unwrap_or_default().to_string();
    if host.is_empty() {
        return Err(CliError::message(format!("{input} is not a valid address")));
    }
    match url.scheme() {
        "https" => {}
        "http" => {
            let local = host == "localhost"
                || host
                    .trim_matches(['[', ']'])
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback());
            if !local && !insecure {
                return Err(CliError::message(format!(
                    "{input} uses plain HTTP, which would send your token unencrypted. Use https://, or pass --insecure on a network you trust"
                )));
            }
        }
        other => {
            return Err(CliError::message(format!(
                "{other}:// is not supported. Use https://"
            )));
        }
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(CliError::message(
            "put the token in HOPLET_TOKEN, not in the address",
        ));
    }
    url.set_path("");
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(
            normalize_url("hoplet.example.com", false).unwrap().as_str(),
            "https://hoplet.example.com/"
        );
        assert_eq!(
            normalize_url("https://hoplet.example.com/x?y#z", false)
                .unwrap()
                .as_str(),
            "https://hoplet.example.com/"
        );
        assert!(normalize_url("http://127.0.0.1:7460", false).is_ok());
        assert!(normalize_url("http://localhost:7460", false).is_ok());
        assert!(normalize_url("http://[::1]:7460", false).is_ok());
        assert!(normalize_url("http://hoplet.example.com", false).is_err());
        assert!(normalize_url("http://hoplet.example.com", true).is_ok());
        assert!(normalize_url("ftp://hoplet.example.com", false).is_err());
        assert!(normalize_url("https://user:pw@hoplet.example.com", false).is_err());
    }

    #[test]
    fn contexts() {
        let mut config = Config::default();
        assert_eq!(config.resolve(None).unwrap_err().exit_code(), 3);
        for name in ["a", "b"] {
            config.contexts.insert(
                name.into(),
                Context::basic(format!("https://{name}/"), "t".into()),
            );
        }
        config.select("b").unwrap();
        assert_eq!(config.resolve(None).unwrap().url, "https://b/");
        assert_eq!(config.resolve(Some("a")).unwrap().url, "https://a/");
        assert_eq!(config.select("zzz").unwrap_err().exit_code(), 4);
        config.rename("b", "beta").unwrap();
        assert_eq!(config.current.as_deref(), Some("beta"));
        assert!(config.contexts.contains_key("beta"));
        assert!(!config.contexts.contains_key("b"));
        config.remove("beta").unwrap();
        assert_eq!(config.current.as_deref(), Some("a"));
    }

    #[test]
    fn stateless_server_and_token_override() {
        let mut config = Config::default();
        let ctx = config
            .resolve_with(&ResolveOptions {
                server: Some("http://127.0.0.1:7460"),
                token: Some("hoplet_secret"),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ctx.url, "http://127.0.0.1:7460/");
        assert_eq!(ctx.token, "hoplet_secret");

        // Server without token falls back to saved context matching that URL.
        config.contexts.insert(
            "local".into(),
            Context::basic("http://127.0.0.1:7460/".into(), "saved_tok".into()),
        );
        let ctx = config
            .resolve_with(&ResolveOptions {
                server: Some("http://127.0.0.1:7460"),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ctx.token, "saved_tok");

        // Token override applies to saved contexts even without --server / HOPLET_URL.
        config.select("local").unwrap();
        let ctx = config
            .resolve_with(&ResolveOptions {
                context: Some("local"),
                token: Some("hoplet_override"),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(ctx.url, "http://127.0.0.1:7460/");
        assert_eq!(ctx.token, "hoplet_override");

        // Unknown server without token fails with exit code 3 (Auth).
        let err = config
            .resolve_with(&ResolveOptions {
                server: Some("https://other.example.com"),
                ..Default::default()
            })
            .unwrap_err();
        assert_eq!(err.exit_code(), 3);
    }
}
