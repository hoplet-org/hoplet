//! Every field a report may contain. The Worker's allowlist and the table on the public docs page
//! are generated from this file: `HOPLET_BLESS=1 cargo test -p hoplet-telemetry`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Server,
    Cli,
    Desktop,
}
use Source::{Cli, Desktop, Server};

/// What a value may look like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `yes` or `no`.
    Bool,
    /// One of these words.
    OneOf(&'static [&'static str]),
    /// A version number.
    Version,
    /// `2026-12`.
    Month,
    /// A name from Hoplet's own code: a command, tool, action, template or screen.
    Name,
    /// An API method and route template, such as `GET /api/v1/apps/{id}`, then an error kind.
    Route,
    /// A file or module in Hoplet's own code and a line number.
    Code,
}

impl Kind {
    pub fn allows(self, v: &str) -> bool {
        let is = |max: usize, extra: &str| {
            (1..=max).contains(&v.len())
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || extra.as_bytes().contains(&b))
        };
        match self {
            Kind::Bool => matches!(v, "yes" | "no"),
            Kind::OneOf(words) => words.contains(&v),
            Kind::Version => is(32, ".-+") && v.as_bytes()[0].is_ascii_digit(),
            Kind::Month => {
                v.len() == 7
                    && v.bytes().enumerate().all(|(i, b)| {
                        if i == 4 {
                            b == b'-'
                        } else {
                            b.is_ascii_digit()
                        }
                    })
            }
            Kind::Name => is(64, "._-"),
            Kind::Route => is(160, "/{}*._- ") && v.contains(" /"),
            Kind::Code => {
                is(160, "/._-:")
                    && v.rsplit(':')
                        .next()
                        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            }
        }
    }

    /// The same rule as a regular expression, for the Worker.
    fn pattern(self) -> String {
        match self {
            Kind::Bool => "^(yes|no)$".into(),
            Kind::OneOf(words) => format!(
                "^({})$",
                words
                    .iter()
                    .map(|w| w.replace('.', "\\.").replace('+', "\\+"))
                    .collect::<Vec<_>>()
                    .join("|")
            ),
            Kind::Version => "^[0-9][A-Za-z0-9.+-]{0,31}$".into(),
            Kind::Month => "^[0-9]{4}-[0-9]{2}$".into(),
            Kind::Name => "^[A-Za-z0-9._-]{1,64}$".into(),
            Kind::Route => "^(?=.{1,160}$)[A-Za-z0-9/{}*._ -]* /[A-Za-z0-9/{}*._ -]*$".into(),
            Kind::Code => "^(?=.{1,160}$)[A-Za-z0-9/._:-]*:[0-9]+$|^[0-9]{1,160}$".into(),
        }
    }
}

/// A single value describing the installation.
pub struct Prop {
    pub key: &'static str,
    pub from: &'static [Source],
    pub kind: Kind,
    pub about: &'static str,
}

/// A family of counters: `group/name = how many`.
pub struct Group {
    pub key: &'static str,
    pub from: &'static [Source],
    pub names: Kind,
    /// The Worker turns each counter into its own error event.
    pub error: bool,
    pub about: &'static str,
}

pub const COUNT_BANDS: &[&str] = &["0", "1", "2-5", "6-20", "21-50", "50+"];
pub const DURATION_BANDS: &[&str] = &[
    "<100ms", "<500ms", "<2s", "<10s", "<30s", "<2m", "<10m", "10m+",
];
pub const SIZE_BANDS: &[&str] = &[
    "<1GB", "<2GB", "<4GB", "<8GB", "<16GB", "<32GB", "<64GB", "<256GB", "<1TB", "1TB+",
];
/// How long after setup something first happened.
pub const SINCE_SETUP: &[&str] = &["never", "<1h", "<1d", "<1w", "<1mo", "later"];
pub const FRAMEWORKS: &[&str] = &[
    "astro",
    "cra",
    "django",
    "express",
    "fastapi",
    "fastify",
    "flask",
    "go",
    "nestjs",
    "nextjs",
    "node",
    "nuxt",
    "php",
    "python",
    "remix",
    "rust",
    "sveltekit",
    "unknown",
    "vite",
    "other",
];
pub const STAGES: &[&str] = &[
    "prepare",
    "clone",
    "detect",
    "pull",
    "build",
    "release_command",
    "start",
    "health_check",
    "route",
];
pub const REASONS: &[&str] = &[
    "timeout",
    "oom",
    "exit_nonzero",
    "auth",
    "not_found",
    "network",
    "no_space",
    "config",
    "engine",
    "other",
];

const ALL: &[Source] = &[Server, Cli, Desktop];
const COUNT: Kind = Kind::OneOf(COUNT_BANDS);
const SIZE: Kind = Kind::OneOf(SIZE_BANDS);
const FIRST: Kind = Kind::OneOf(SINCE_SETUP);

const fn prop(key: &'static str, from: &'static [Source], kind: Kind, about: &'static str) -> Prop {
    Prop {
        key,
        from,
        kind,
        about,
    }
}

const fn group(
    key: &'static str,
    from: &'static [Source],
    names: Kind,
    about: &'static str,
) -> Group {
    Group {
        key,
        from,
        names,
        error: false,
        about,
    }
}

const fn error(
    key: &'static str,
    from: &'static [Source],
    names: Kind,
    about: &'static str,
) -> Group {
    Group {
        key,
        from,
        names,
        error: true,
        about,
    }
}

#[rustfmt::skip]
pub const PROPS: &[Prop] = &[
    prop("version", ALL, Kind::Version, "Hoplet version"),
    prop("upgraded_from", ALL, Kind::Version, "Previous Hoplet version"),
    prop("os", ALL, Kind::OneOf(&["linux", "macos", "windows", "other"]), "Operating system"),
    prop("arch", ALL, Kind::OneOf(&["x86_64", "aarch64", "other"]), "Processor type"),
    prop("days", ALL, COUNT, "Days the report covers"),

    prop("engine", &[Server], Kind::OneOf(&["docker", "podman", "other", "none"]), "Container engine"),
    prop("engine_major", &[Server], Kind::Version, "Container engine major version"),
    prop("cpus", &[Server], COUNT, "Processor count, as a range"),
    prop("memory", &[Server], SIZE, "Memory, as a range"),
    prop("disk", &[Server], SIZE, "Disk size, as a range"),
    prop("mode", &[Server], Kind::OneOf(&["full", "headless"]), "Install mode"),
    prop("access", &[Server], Kind::OneOf(&["public", "lan", "tailscale", "local"]), "Who may open the dashboard"),
    prop("dashboard_domain", &[Server], Kind::Bool, "Whether the dashboard has its own domain"),
    prop("dashboard_tls", &[Server], Kind::OneOf(&["auto", "internal", "tailscale", "off"]), "How the dashboard gets its certificate"),
    prop("remote_mcp", &[Server], Kind::Bool, "Whether remote MCP is on"),
    prop("installed", &[Server], Kind::Month, "Month the server was set up"),
    prop("startup", &[Server], Kind::OneOf(DURATION_BANDS), "Start-up time, as a range"),

    prop("projects", &[Server], COUNT, "Number of projects, as a range"),
    prop("apps", &[Server], COUNT, "Number of apps, as a range"),
    prop("databases", &[Server], COUNT, "Number of databases, as a range"),
    prop("domains", &[Server], COUNT, "Number of domains, as a range"),
    prop("members", &[Server], COUNT, "Number of members, as a range"),
    prop("devices", &[Server], COUNT, "Number of paired devices, as a range"),
    prop("previews", &[Server], COUNT, "Number of preview apps, as a range"),
    prop("github", &[Server], Kind::Bool, "Whether a GitHub App is connected"),
    prop("offsite_backups", &[Server], Kind::Bool, "Whether off-site backups are connected"),

    prop("first_app", &[Server], FIRST, "Time from setup to the first app"),
    prop("first_deploy", &[Server], FIRST, "Time from setup to the first successful deploy"),
    prop("first_domain", &[Server], FIRST, "Time from setup to the first domain"),
    prop("first_database", &[Server], FIRST, "Time from setup to the first database"),
    prop("first_backup", &[Server], FIRST, "Time from setup to the first backup"),
    prop("first_teammate", &[Server], FIRST, "Time from setup to the second member"),
    prop("first_device", &[Server], FIRST, "Time from setup to the first paired device"),

    prop("package", &[Desktop], Kind::OneOf(&["appimage", "deb", "rpm", "dmg", "app", "nsis", "msi", "other"]), "How Desktop was packaged"),
    prop("servers", &[Desktop], COUNT, "Number of paired servers, as a range"),
];

#[rustfmt::skip]
pub const GROUPS: &[Group] = &[
    group("apps.source", &[Server], Kind::OneOf(&["image", "git", "compose", "local"]), "Apps by source"),
    group("apps.build", &[Server], Kind::OneOf(&["auto", "dockerfile", "railpack", "spa", "compose"]), "Apps by build type"),
    group("apps.framework", &[Server], Kind::OneOf(FRAMEWORKS), "Apps by detected framework"),
    group("apps.feature", &[Server], Kind::OneOf(&["replicas", "sleep", "health_check", "release_command", "auto_deploy", "adopted", "volumes"]), "Apps using each feature"),
    group("apps.template", &[Server], Kind::Name, "Apps from each template in Hoplet's catalog"),
    group("databases.engine", &[Server], Kind::Name, "Databases by engine and major version"),
    group("domains.tls", &[Server], Kind::OneOf(&["auto", "internal", "tailscale", "off"]), "Domains by certificate type"),
    group("deploy.result", &[Server], Kind::OneOf(&["succeeded", "failed", "cancelled"]), "Deploys by result"),
    group("deploy.trigger", &[Server], Kind::OneOf(&["manual", "webhook", "rollback", "api", "github", "poll", "local", "adopt"]), "Deploys by what started them"),
    group("deploy.time", &[Server], Kind::OneOf(DURATION_BANDS), "Successful deploys by duration"),
    group("backup.result", &[Server], Kind::OneOf(&["ok", "failed", "offsite_ok", "offsite_failed"]), "Backups by result"),
    group("backup.kind", &[Server], Kind::OneOf(&["scheduled", "manual"]), "Backups by how they started"),
    group("crash", &[Server], Kind::OneOf(&["oom", "exit", "gave_up"]), "App crashes by kind"),
    group("action.dashboard", &[Server], Kind::Name, "Actions taken in the dashboard, by audit log action"),
    group("action.device", &[Server], Kind::Name, "Actions from Desktop or a paired CLI"),
    group("action.api", &[Server], Kind::Name, "Actions with an API token"),
    group("action.oauth", &[Server], Kind::Name, "Actions from a connected AI app"),
    group("view", &[Server, Desktop], Kind::Name, "Screens opened"),
    group("mcp.call", &[Server, Cli], Kind::Name, "MCP tool calls, by tool"),
    group("mcp.failed", &[Server, Cli], Kind::Name, "Failed MCP tool calls, by tool"),
    group("api.time", &[Server], Kind::OneOf(DURATION_BANDS), "API requests by response time"),
    group("api.slow", &[Server], Kind::Name, "Requests over 2 seconds, by API area"),
    group("command", &[Cli], Kind::Name, "Commands run"),
    group("command.failed", &[Cli], Kind::Name, "Commands that failed, with the exit code"),
    group("command.time", &[Cli], Kind::OneOf(DURATION_BANDS), "Commands by duration"),
    group("flag", &[Cli], Kind::Name, "Flags and arguments given, by name, without their values"),
    group("terminal", &[Cli], Kind::OneOf(&["interactive", "piped"]), "Whether output went to a terminal"),
    group("connection", &[Desktop], Kind::OneOf(&["online", "offline", "unauthorized", "tls_pin_mismatch", "other"]), "Changes in server connection state"),

    error("error.deploy", &[Server], Kind::Name, "Failed deploys: the stage and a reason code"),
    error("error.api", &[Server], Kind::Route, "Server errors: the API route and kind of error"),
    error("error.log", &[Server, Desktop], Kind::Code, "Errors and warnings Hoplet logged: the line of Hoplet's code, not the message"),
    error("error.panic", ALL, Kind::Code, "Crashes of Hoplet itself: the line of code"),
    error("error.ui", &[Desktop], Kind::Code, "Desktop screen errors: the error class and place in Hoplet's code"),
    error("error.command", &[Desktop], Kind::Name, "Desktop actions that failed, by name"),
];

pub fn allows_prop(source: Source, key: &str, value: &str) -> bool {
    PROPS
        .iter()
        .any(|p| p.key == key && p.from.contains(&source) && p.kind.allows(value))
}

pub fn allows_count(group: &str, name: &str) -> bool {
    GROUPS
        .iter()
        .any(|g| g.key == group && g.names.allows(name))
}

pub(crate) fn find_group(source: Source, key: &str) -> Option<&'static Group> {
    let (group, name) = key.split_once('/')?;
    GROUPS
        .iter()
        .find(|g| g.key == group && g.from.contains(&source) && g.names.allows(name))
}

/// The Worker's allowlist.
pub fn to_json() -> String {
    let props: serde_json::Map<_, _> = PROPS
        .iter()
        .map(|p| {
            (
                p.key.to_owned(),
                serde_json::json!({ "from": p.from, "pattern": p.kind.pattern() }),
            )
        })
        .collect();
    let groups: serde_json::Map<_, _> = GROUPS
        .iter()
        .map(|g| {
            (
                g.key.to_owned(),
                serde_json::json!({ "from": g.from, "pattern": g.names.pattern(), "error": g.error }),
            )
        })
        .collect();
    let mut out = serde_json::to_string_pretty(&serde_json::json!({
        "props": props, "groups": groups,
    }))
    .expect("the schema is plain data");
    out.push('\n');
    out
}

/// The tables on the docs page.
pub fn to_markdown() -> String {
    let who = |from: &[Source]| {
        if from.len() == ALL.len() {
            return "All".to_owned();
        }
        from.iter()
            .map(|s| match s {
                Server => "Server",
                Cli => "CLI",
                Desktop => "Desktop",
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut out = String::from(
        "### About the installation\n\n| Field | Sent by | What it is |\n| --- | --- | --- |\n",
    );
    for p in PROPS {
        out += &format!("| `{}` | {} | {} |\n", p.key, who(p.from), p.about);
    }
    for (title, error) in [("Counts", false), ("Errors", true)] {
        out += &format!(
            "\n### {title}\n\n| Counter | Sent by | What it counts |\n| --- | --- | --- |\n"
        );
        for g in GROUPS.iter().filter(|g| g.error == error) {
            out += &format!("| `{}` | {} | {} |\n", g.key, who(g.from), g.about);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const BEGIN: &str = "{/* fields:begin */}";
    const END: &str = "{/* fields:end */}";

    fn check(path: &str, expected: impl Fn(&str) -> String) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(path);
        let current = std::fs::read_to_string(&path).unwrap_or_default();
        let expected = expected(&current);
        if std::env::var_os("HOPLET_BLESS").is_some() {
            std::fs::write(&path, expected).unwrap();
        } else {
            assert!(
                current == expected,
                "{} is stale. Run: HOPLET_BLESS=1 cargo test -p hoplet-telemetry",
                path.display()
            );
        }
    }

    #[test]
    fn worker_allowlist_matches() {
        check("crates/hoplet-telemetry/schema.json", |_| to_json());
    }

    #[test]
    fn docs_page_matches() {
        check("docs/content/docs/operations/telemetry.mdx", |page| {
            let (head, rest) = page.split_once(BEGIN).expect("begin marker");
            let (_, tail) = rest.split_once(END).expect("end marker");
            format!("{head}{BEGIN}\n\n{}\n{END}{tail}", to_markdown())
        });
    }

    #[test]
    fn kinds_refuse_personal_looking_values() {
        for v in ["me@example.com", "https://x.y", "/home/ana/app", "a b", ""] {
            assert!(!Kind::Name.allows(v), "{v}");
        }
        assert!(Kind::Route.allows("GET /api/v1/apps/{id} sqlite"));
        assert!(!Kind::Route.allows("GET /api/v1/apps?token=x"));
        assert!(Kind::Code.allows("crates/hoplet-server/src/deploy.rs:12"));
        assert!(!Kind::Code.allows("crates/hoplet-server/src/deploy.rs"));
    }

    #[test]
    fn names_are_unique() {
        let mut keys: Vec<_> = PROPS.iter().map(|p| p.key).collect();
        keys.extend(GROUPS.iter().map(|g| g.key));
        let total = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), total);
    }
}
