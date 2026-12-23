//! Local `.env` parser and diff engine for drag-and-drop import (§9.2).
//!
//! Runs completely locally in Rust using the shared quote-aware multiline `.env`
//! parser in `hoplet-config`. Existing secret values are NEVER returned by the Hoplet
//! server, so diffs mark overwriting an existing secret explicitly while keeping
//! secret values masked in previews.

use std::collections::{HashMap, HashSet};

use hoplet_api::{BulkSetEnvRequest, EnvVar, SetEnvVarRequest};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedEnvEntry {
    pub key: String,
    pub value: String,
    pub is_secret: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnvDiffKind {
    Added,
    Changed,
    SecretOverwrite,
    Unchanged,
    ServerOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvDiffItem {
    pub key: String,
    pub kind: EnvDiffKind,
    pub current_value: Option<String>,
    pub current_is_secret: bool,
    pub incoming_preview: String,
    pub incoming_is_secret: bool,
    /// Actual incoming value kept for one-click apply; redacted in logs.
    pub incoming_value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvDiffPreview {
    pub items: Vec<EnvDiffItem>,
    pub added: usize,
    pub changed: usize,
    pub secret_overwrites: usize,
    pub unchanged: usize,
    pub server_only: usize,
    pub skipped_lines: usize,
}

/// Heuristic matching `hoplet-config`'s secret classifier for newly added or updated keys.
pub fn looks_like_secret(key: &str, value: &str) -> bool {
    if hoplet_config::classify_secret_env(key, value).is_some() {
        return true;
    }
    let upper = key.to_ascii_uppercase();
    [
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "TOKEN",
        "API_KEY",
        "APIKEY",
        "PRIVATE_KEY",
        "DATABASE_URL",
        "REDIS_URL",
        "DSN",
        "AUTH",
        "SIGNING",
        "CREDENTIAL",
        "CERT",
    ]
    .iter()
    .any(|kw| upper.contains(kw))
}

/// Parses `.env` content using the shared quote-aware multiline parser in `hoplet-config`.
/// Duplicate keys keep the last occurrence.
pub fn parse_dotenv(content: &str) -> (Vec<ParsedEnvEntry>, usize) {
    let (raw_entries, skipped) = hoplet_config::parse_dotenv_lenient(content);
    let entries = raw_entries
        .into_iter()
        .map(|(key, value)| {
            let is_secret = looks_like_secret(&key, &value);
            ParsedEnvEntry {
                key,
                value,
                is_secret,
            }
        })
        .collect();
    (entries, skipped)
}

pub fn mask_preview(value: &str) -> String {
    if value.is_empty() {
        return "(empty)".into();
    }
    "••••••••".into()
}

/// Computes a diff between parsed `.env` entries and the server's current `EnvVar`s.
pub fn diff_env(content: &str, current: &[EnvVar]) -> EnvDiffPreview {
    let (entries, skipped_lines) = parse_dotenv(content);
    let existing: HashMap<&str, &EnvVar> = current.iter().map(|e| (e.key.as_str(), e)).collect();
    let incoming_keys: HashSet<String> = entries.iter().map(|e| e.key.clone()).collect();

    let mut items = Vec::with_capacity(entries.len() + current.len());
    let mut added = 0;
    let mut changed = 0;
    let mut secret_overwrites = 0;
    let mut unchanged = 0;
    let mut server_only = 0;

    for entry in entries {
        match existing.get(entry.key.as_str()) {
            None => {
                added += 1;
                let preview = if entry.is_secret {
                    mask_preview(&entry.value)
                } else {
                    entry.value.clone()
                };
                items.push(EnvDiffItem {
                    key: entry.key,
                    kind: EnvDiffKind::Added,
                    current_value: None,
                    current_is_secret: false,
                    incoming_preview: preview,
                    incoming_is_secret: entry.is_secret,
                    incoming_value: entry.value,
                });
            }
            Some(cur) if cur.is_secret => {
                // Server never returns secret values, so we cannot compare equality;
                // always flag as a masked secret overwrite and keep is_secret=true.
                secret_overwrites += 1;
                items.push(EnvDiffItem {
                    key: entry.key,
                    kind: EnvDiffKind::SecretOverwrite,
                    current_value: None,
                    current_is_secret: true,
                    incoming_preview: mask_preview(&entry.value),
                    incoming_is_secret: true,
                    incoming_value: entry.value,
                });
            }
            Some(cur) => {
                let cur_val = cur.value.as_deref().unwrap_or("");
                if cur_val == entry.value {
                    unchanged += 1;
                    items.push(EnvDiffItem {
                        key: entry.key,
                        kind: EnvDiffKind::Unchanged,
                        current_value: cur.value.clone(),
                        current_is_secret: false,
                        incoming_preview: entry.value.clone(),
                        incoming_is_secret: false,
                        incoming_value: entry.value,
                    });
                } else {
                    changed += 1;
                    let preview = if entry.is_secret {
                        mask_preview(&entry.value)
                    } else {
                        entry.value.clone()
                    };
                    items.push(EnvDiffItem {
                        key: entry.key,
                        kind: EnvDiffKind::Changed,
                        current_value: cur.value.clone(),
                        current_is_secret: false,
                        incoming_preview: preview,
                        incoming_is_secret: entry.is_secret,
                        incoming_value: entry.value,
                    });
                }
            }
        }
    }

    let mut remote_only_vars: Vec<&EnvVar> = current
        .iter()
        .filter(|cur| !incoming_keys.contains(&cur.key))
        .collect();
    remote_only_vars.sort_by(|a, b| a.key.cmp(&b.key));
    for cur in remote_only_vars {
        server_only += 1;
        items.push(EnvDiffItem {
            key: cur.key.clone(),
            kind: EnvDiffKind::ServerOnly,
            current_value: if cur.is_secret {
                None
            } else {
                cur.value.clone()
            },
            current_is_secret: cur.is_secret,
            incoming_preview: if cur.is_secret {
                "•••••••• (server only)".into()
            } else {
                cur.value.clone().unwrap_or_default()
            },
            incoming_is_secret: cur.is_secret,
            incoming_value: String::new(),
        });
    }

    EnvDiffPreview {
        items,
        added,
        changed,
        secret_overwrites,
        unchanged,
        server_only,
        skipped_lines,
    }
}

/// Converts selected diff items into a single `BulkSetEnvRequest` (skipping unchanged and server-only).
pub fn to_bulk_request(items: &[EnvDiffItem]) -> BulkSetEnvRequest {
    BulkSetEnvRequest {
        replace: false,
        vars: items
            .iter()
            .filter(|i| !matches!(i.kind, EnvDiffKind::Unchanged | EnvDiffKind::ServerOnly))
            .map(|i| SetEnvVarRequest {
                key: i.key.clone(),
                value: i.incoming_value.clone(),
                is_secret: i.incoming_is_secret || i.current_is_secret,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dotenv_and_masks_secret_diffs() {
        let dotenv = r#"
# comment
export PORT=8080 # inline comment
APP_NAME="My Cool App" # trailing comment after quotes
API_SECRET='top-secret-123'
PLAIN_TO_SECRET="sk_live_synthetic_999999"
PEM_KEY="-----BEGIN KEY-----
LINE1
-----END KEY-----" # pem comment
NEW_FLAG=true
INVALID LINE
"#;
        let current = vec![
            EnvVar {
                key: "PORT".into(),
                value: Some("8080".into()),
                is_secret: false,
                updated_at: "2026-11-24T00:00:00Z".into(),
            },
            EnvVar {
                key: "APP_NAME".into(),
                value: Some("Old Name".into()),
                is_secret: false,
                updated_at: "2026-11-24T00:00:00Z".into(),
            },
            EnvVar {
                key: "API_SECRET".into(),
                value: None,
                is_secret: true,
                updated_at: "2026-11-24T00:00:00Z".into(),
            },
            EnvVar {
                key: "PLAIN_TO_SECRET".into(),
                value: Some("placeholder".into()),
                is_secret: false,
                updated_at: "2026-11-24T00:00:00Z".into(),
            },
            EnvVar {
                key: "REMOTE_ONLY".into(),
                value: Some("server-val".into()),
                is_secret: false,
                updated_at: "2026-11-24T00:00:00Z".into(),
            },
        ];

        let diff = diff_env(dotenv, &current);
        assert_eq!(diff.unchanged, 1);
        assert_eq!(diff.changed, 2);
        assert_eq!(diff.secret_overwrites, 1);
        assert_eq!(diff.added, 2);
        assert_eq!(diff.server_only, 1);
        assert_eq!(diff.skipped_lines, 1);

        let app_name = diff.items.iter().find(|i| i.key == "APP_NAME").unwrap();
        assert_eq!(app_name.incoming_value, "My Cool App");

        let pem = diff.items.iter().find(|i| i.key == "PEM_KEY").unwrap();
        assert_eq!(
            pem.incoming_value,
            "-----BEGIN KEY-----\nLINE1\n-----END KEY-----"
        );
        assert!(pem.incoming_is_secret);

        let promoted = diff
            .items
            .iter()
            .find(|i| i.key == "PLAIN_TO_SECRET")
            .unwrap();
        assert_eq!(promoted.kind, EnvDiffKind::Changed);
        assert!(promoted.incoming_is_secret);
        assert_eq!(promoted.incoming_preview, "••••••••");

        let sec = diff.items.iter().find(|i| i.key == "API_SECRET").unwrap();
        assert_eq!(sec.kind, EnvDiffKind::SecretOverwrite);
        assert_eq!(sec.incoming_preview, "••••••••");
        assert!(sec.incoming_is_secret);

        let remote = diff.items.iter().find(|i| i.key == "REMOTE_ONLY").unwrap();
        assert_eq!(remote.kind, EnvDiffKind::ServerOnly);

        let bulk = to_bulk_request(&diff.items);
        // Added (2) + Changed (2) + SecretOverwrite (1) = 5; excludes Unchanged and ServerOnly
        assert_eq!(bulk.vars.len(), 5);
        assert!(bulk.vars.iter().all(|v| v.key != "REMOTE_ONLY"));
    }
}
