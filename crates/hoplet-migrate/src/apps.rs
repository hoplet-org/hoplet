//! Shared validation before displaying, exporting or accepting managed app settings.
use hoplet_api::{BuildType, MigrationAppDraft, MigrationAppSource};

pub fn fingerprint(value: &str) -> bool {
    let hash = value.strip_prefix("sha256:").unwrap_or(value);
    hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit())
}

fn name_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 40
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn plain(value: &str, extra: &str) -> bool {
    !value.is_empty()
        && value.len() <= 512
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

pub fn looks_like_token(value: &str) -> bool {
    [
        "ghp_",
        "gho_",
        "ghs_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "sk_live_",
        "AKIA",
        "eyJ",
    ]
    .iter()
    .any(|p| value.contains(p))
}

/// Messages name the field and never repeat its value.
pub fn check(draft: &MigrationAppDraft) -> Result<(), &'static str> {
    if [&draft.server_id, &draft.environment, &draft.native_id]
        .iter()
        .any(|id| id.len() > 256 || !plain(id, " ._:/-") || looks_like_token(id))
        || [
            Some(&draft.name),
            draft.dockerfile.as_ref(),
            draft.health_path.as_ref(),
        ]
        .into_iter()
        .flatten()
        .any(|s| looks_like_token(s))
    {
        return Err("invalid resource identifier or sensitive app setting");
    }
    if draft.route_host.as_deref().is_some_and(|host| {
        host.len() > 253
            || !host.contains('.')
            || looks_like_token(host)
            || host.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            })
    }) {
        return Err("route_host must be a lowercase DNS name");
    }
    if !name_ok(&draft.name) {
        return Err("an app name must be 1 to 40 lowercase letters, digits and hyphens");
    }
    if draft.port == 0 {
        return Err("an app port must be between 1 and 65535");
    }
    let git = match &draft.source {
        MigrationAppSource::Git { url, branch } => {
            let ok = url::Url::parse(url).is_ok_and(|u| {
                u.scheme() == "https"
                    && u.has_host()
                    && u.username().is_empty()
                    && u.password().is_none()
                    && u.query().is_none()
                    && u.fragment().is_none()
            });
            if !ok || !plain(url, "._~:/-") || looks_like_token(url) {
                return Err("a Git address must be HTTPS without credentials, query or fragment");
            }
            if branch
                .as_ref()
                .is_some_and(|b| !plain(b, "._/-") || looks_like_token(b) || b.starts_with('-'))
            {
                return Err("a branch name has unsupported characters");
            }
            true
        }
        MigrationAppSource::Image { image } => {
            let at_ok = image.split_once('@').is_none_or(|(name, digest)| {
                !name.is_empty()
                    && digest.strip_prefix("sha256:").is_some_and(|hash| {
                        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
                    })
            });
            if image.starts_with('-')
                || !plain(image, "._:/-@")
                || !at_ok
                || image.contains("://")
                || looks_like_token(image)
            {
                return Err("an image must be a registry reference");
            }
            false
        }
    };
    let build_ok = match draft.build_type {
        None => true,
        Some(BuildType::Auto | BuildType::Dockerfile | BuildType::Railpack) => git,
        Some(_) => false,
    };
    if !build_ok {
        return Err("build_type must be auto, dockerfile or railpack, on a Git source");
    }
    if draft.dockerfile.as_ref().is_some_and(|path| {
        draft.build_type != Some(BuildType::Dockerfile)
            || !plain(path, "._/-")
            || path.starts_with('/')
            || path.split('/').any(|part| part == "..")
    }) {
        return Err("dockerfile must be a repository path on a dockerfile build");
    }
    if draft
        .health_path
        .as_ref()
        .is_some_and(|p| !p.starts_with('/') || !plain(p, "._/-"))
    {
        return Err("health_path must be a plain absolute path");
    }
    Ok(())
}
