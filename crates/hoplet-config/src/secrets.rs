//! Shared plaintext secret classifier and build-env public-prefix guard.
//!
//! Used by `hoplet-config` validation (`hoplet plan`, `hoplet apply`, `hoplet config validate`)
//! and `hoplet-server` container adoption (`adopt.rs`).

/// Public build-time environment variable prefixes whose values are compiled into
/// client-side JavaScript bundles and therefore must NEVER hold `vault:` secrets.
pub const PUBLIC_BUILD_ENV_PREFIXES: &[&str] = &[
    "NEXT_PUBLIC_",
    "VITE_",
    "PUBLIC_",
    "REACT_APP_",
    "NUXT_PUBLIC_",
    "ASTRO_PUBLIC_",
    "SVELTE_PUBLIC_",
];

/// Returns true if `key` starts with a client-exposed public build env prefix.
pub fn is_public_build_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    PUBLIC_BUILD_ENV_PREFIXES
        .iter()
        .any(|prefix| upper.starts_with(prefix))
}

/// Returns true if `value` is a safe symbolic reference (`vault:...`, `${services...}`, `${databases...}`)
/// rather than a raw literal secret.
pub fn is_reference_value(value: &str) -> bool {
    let v = value.trim();
    v.starts_with("vault:")
        || (v.contains("${services.") && v.contains('}'))
        || (v.contains("${databases.") && v.contains('}'))
}

/// Returns true ONLY when the entire trimmed `value` is a single validated symbolic
/// reference (`vault:<path>`, `${services.<name>.<field>}`, or `${databases.<name>.<field>}`)
/// with no surrounding literal text that could smuggle a secret.
pub fn is_pure_reference_value(value: &str) -> bool {
    let v = value.trim();
    if let Some(vault_path) = v.strip_prefix("vault:") {
        let clean = vault_path.trim();
        return !clean.is_empty()
            && clean.len() <= 160
            && !clean.contains("..")
            && clean.split('/').all(|seg| {
                !seg.is_empty()
                    && seg
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            });
    }
    if let Some(inner) = v.strip_prefix("${").and_then(|s| s.strip_suffix('}')) {
        let expr = inner.trim();
        if expr.contains("${") || expr.contains('}') {
            return false;
        }
        let rest = expr
            .strip_prefix("services.")
            .or_else(|| expr.strip_prefix("databases."));
        if let Some(rest) = rest {
            let mut parts = rest.split('.');
            let first = parts.next();
            let second = parts.next();
            if let (Some(a), Some(b)) = (first, second)
                && parts.next().is_none()
            {
                let valid = |s: &str| {
                    !s.is_empty()
                        && s.chars()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
                };
                return valid(a) && valid(b);
            }
        }
    }
    false
}

/// Heuristic classifier identifying env vars that look like plaintext secrets.
/// Returns `Some(reason)` when the entry should be stored in Hoplet's vault instead of `hoplet.toml`.
pub fn classify_secret_env(key: &str, value: &str) -> Option<&'static str> {
    if value.trim().is_empty() || is_reference_value(value) {
        return None;
    }

    let upper = key.to_ascii_uppercase();
    const SENSITIVE_PARTS: &[(&str, &str)] = &[
        ("PASSWORD", "key contains PASSWORD"),
        ("PASSWD", "key contains PASSWD"),
        ("SECRET", "key contains SECRET"),
        ("TOKEN", "key contains TOKEN"),
        ("API_KEY", "key contains API_KEY"),
        ("APIKEY", "key contains APIKEY"),
        ("PRIVATE_KEY", "key contains PRIVATE_KEY"),
        ("PRIV_KEY", "key contains PRIV_KEY"),
        ("ACCESS_KEY", "key contains ACCESS_KEY"),
        ("AUTH", "key contains AUTH"),
        ("CREDENTIAL", "key contains CREDENTIAL"),
        ("COOKIE_KEY", "key contains COOKIE_KEY"),
        ("SIGNING_KEY", "key contains SIGNING_KEY"),
        ("ENCRYPTION_KEY", "key contains ENCRYPTION_KEY"),
        ("MASTER_KEY", "key contains MASTER_KEY"),
        ("JWT", "key contains JWT"),
        ("WEBHOOK", "key contains WEBHOOK"),
        ("DATABASE_URL", "database connection string"),
        ("REDIS_URL", "redis connection string"),
        ("MONGO_URL", "database connection string"),
        ("DSN", "key contains DSN"),
        ("CONNECTION_STRING", "connection string"),
        ("CLIENT_SECRET", "OAuth client secret"),
        ("STRIPE", "payment key"),
        ("OPENAI", "AI provider key"),
        ("ANTHROPIC", "AI provider key"),
        ("AWS_", "AWS credential"),
    ];
    for (needle, reason) in SENSITIVE_PARTS {
        if upper.contains(needle) {
            return Some(reason);
        }
    }
    if upper.ends_with("_KEY") || upper.ends_with("_PASS") || upper.ends_with("_PWD") {
        return Some("key name suggests a secret");
    }
    // URLs containing embedded credentials (`scheme://user:pass@host`).
    if let Some((_, rest)) = value.split_once("://")
        && let Some((userinfo, _)) = rest.split_once('@')
        && userinfo.contains(':')
        && !userinfo.contains('/')
    {
        return Some("value contains URL credentials");
    }
    // PEM private keys or known token prefixes.
    if value.contains("-----BEGIN ")
        || value.starts_with("sk-")
        || value.starts_with("sk_live_")
        || value.starts_with("sk_test_")
        || value.starts_with("ghp_")
        || value.starts_with("gho_")
        || value.starts_with("glpat-")
        || value.starts_with("xoxb-")
        || value.starts_with("hoplet_")
    {
        return Some("value matches known secret format");
    }
    // High-entropy opaque strings (>= 32 chars, no spaces, not a URL/path).
    if looks_high_entropy(value) {
        return Some("value looks like a high-entropy secret");
    }
    None
}

fn looks_high_entropy(value: &str) -> bool {
    let s = value.trim();
    if s.len() < 32
        || s.contains(' ')
        || s.starts_with("http://")
        || s.starts_with("https://")
        || s.starts_with('/')
        || s.starts_with("./")
    {
        return false;
    }
    let mut counts = [0u32; 256];
    for &b in s.as_bytes() {
        counts[b as usize] += 1;
    }
    let len = s.len() as f64;
    let entropy: f64 = counts
        .iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let p = c as f64 / len;
            -p * p.log2()
        })
        .sum();
    let has_upper = s.bytes().any(|b| b.is_ascii_uppercase());
    let has_lower = s.bytes().any(|b| b.is_ascii_lowercase());
    let has_digit = s.bytes().any(|b| b.is_ascii_digit());
    entropy >= 4.2 && has_digit && (has_upper || has_lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_vault_and_interpolations() {
        assert_eq!(classify_secret_env("STRIPE_KEY", "vault:prod/stripe"), None);
        assert_eq!(
            classify_secret_env("DATABASE_URL", "${databases.db.url}"),
            None
        );
        assert_eq!(classify_secret_env("NODE_ENV", "production"), None);
    }

    #[test]
    fn catches_plaintext_secrets_and_high_entropy() {
        assert!(classify_secret_env("STRIPE_KEY", "sk_live_1234567890abcdef").is_some());
        assert!(
            classify_secret_env("DATABASE_URL", "postgres://admin:s3cret@db:5432/app").is_some()
        );
        assert!(classify_secret_env("OPAQUE", "aB3dE9fG2hJ5kL8mN1pQ4rS7tU0vW3xY6zZ9").is_some());
    }

    #[test]
    fn identifies_public_build_env_keys() {
        assert!(is_public_build_env_key("NEXT_PUBLIC_API_URL"));
        assert!(is_public_build_env_key("VITE_STRIPE_PK"));
        assert!(!is_public_build_env_key("STRIPE_SECRET_KEY"));
    }

    #[test]
    fn pure_reference_value_blocks_embedded_secret_smuggling() {
        assert!(is_pure_reference_value("vault:prod/stripe_key"));
        assert!(is_pure_reference_value("  vault:prod/stripe_key  "));
        assert!(is_pure_reference_value("${databases.db.url}"));
        assert!(is_pure_reference_value("${services.api.url}"));
        assert!(!is_pure_reference_value("whsec_${leak_me_123}"));
        assert!(!is_pure_reference_value(
            "sk_live_secret_${services.api.url}"
        ));
        assert!(!is_pure_reference_value(
            "${databases.db.url}?password=secret"
        ));
        assert!(!is_pure_reference_value("vault:"));
        assert!(!is_pure_reference_value("vault:../escape"));
    }
}
