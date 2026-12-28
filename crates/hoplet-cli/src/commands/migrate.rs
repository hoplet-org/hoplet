use super::migrate_journal::JournalAction;
use crate::{error::CliResult, output::OutputOpts};
use anyhow::{Context, ensure};
use hoplet_migrate::plan::{Inputs, Plan};
use serde::Serialize;
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};
#[derive(clap::Subcommand, Debug)]
pub enum Action {
    #[command(flatten)]
    Journal(JournalAction),
    /// List containers requiring review on the selected engine.
    Scan {
        #[arg(long,default_value="docker",value_parser=["docker","podman"])]
        engine: String,
        /// Query the platform API instead of the runtime.
        #[arg(long,value_parser=["coolify","dokploy"],requires="url",conflicts_with="engine")]
        source: Option<String>,
        #[arg(long, requires = "source")]
        url: Option<String>,
        /// Read one API token from standard input instead of prompting.
        #[arg(long, requires = "source")]
        token_stdin: bool,
    },
    /// Plan a move from the platform API. Changes nothing.
    Plan(PlanArgs),
    /// Write the redacted plan, hoplet.toml files and variable key template.
    Export {
        #[command(flatten)]
        plan: PlanArgs,
        /// New or empty directory.
        #[arg(long = "dir", value_name = "DIR")]
        dir: PathBuf,
    },
}
#[derive(clap::Args, Debug)]
pub struct PlanArgs {
    #[arg(long,value_parser=["coolify","dokploy"])]
    source: String,
    #[arg(long)]
    url: String,
    /// Read one API token from standard input instead of prompting.
    #[arg(long)]
    token_stdin: bool,
    /// Workload, project or environment ID to move. Repeat to add more.
    #[arg(long)]
    select: Vec<String>,
    /// JSON file of decisions: ports, names, dependencies, sizes and target.
    #[arg(long)]
    inputs: Option<PathBuf>,
}
#[derive(Serialize)]
struct Report {
    version: u8,
    engine: String,
    resources: Vec<hoplet_migrate::Resource>,
    uninspected: Vec<String>,
}
fn read(engine: &str, args: &[&str]) -> anyhow::Result<Vec<u8>> {
    let result = Command::new(engine)
        .args(args)
        .output()
        .context("cannot start container engine")?;
    ensure!(
        result.status.success(),
        "engine request failed, check engine access and context"
    );
    Ok(result.stdout)
}
fn token(stdin: bool) -> anyhow::Result<String> {
    if !stdin {
        return Ok(cliclack::password("Source API token").interact()?);
    }
    use std::io::{BufRead, Read};
    let mut line = String::new();
    std::io::stdin().lock().take(16385).read_line(&mut line)?;
    ensure!(line.len() <= 16384, "token input too long");
    Ok(line)
}

/// Scan and plan. The second value says whether the source answered fully.
async fn planned(args: PlanArgs) -> anyhow::Result<(Plan, bool)> {
    let mut inputs: Inputs = match &args.inputs {
        // serde errors can quote file content, so only the position is shown.
        Some(path) => serde_json::from_slice(&std::fs::read(path).context("cannot read inputs")?)
            .map_err(|e| anyhow::anyhow!("invalid inputs file at line {}", e.line()))?,
        None => Inputs::default(),
    };
    inputs.select.extend(args.select);
    let token = token(args.token_stdin)?;
    let inventory = hoplet_migrate::source::scan(&args.source, &args.url, &token).await?;
    Ok((
        hoplet_migrate::plan::plan(&inventory, &inputs)?,
        inventory.coverage.api_complete,
    ))
}

/// Files are private to the owner and never replace anything.
fn write_export(dir: &Path, files: &[(String, String)]) -> anyhow::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        builder.mode(0o700);
        options.mode(0o600);
    }
    match builder.create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => ensure!(
            std::fs::read_dir(dir)
                .context("the output path is not a directory")?
                .next()
                .is_none(),
            "the output directory is not empty"
        ),
        Err(e) => return Err(e).context("cannot create the output directory"),
    }
    for (name, content) in files {
        options
            .open(dir.join(name))
            .and_then(|mut file| file.write_all(content.as_bytes()))
            .with_context(|| format!("cannot write {name}"))?;
    }
    Ok(())
}

fn print_plan(plan: &Plan, out: OutputOpts) -> CliResult<()> {
    if out.is_structured() {
        return out.print_value(plan);
    }
    for r in &plan.resources {
        if out.is_name() {
            println!("{}", r.name.escape_default());
            continue;
        }
        let state = serde_json::to_value(r.disposition).unwrap_or_default();
        println!(
            "{:15} {}  {}  {}",
            state.as_str().unwrap_or_default(),
            r.id.escape_default(),
            r.name.escape_default(),
            r.target.as_deref().unwrap_or("")
        );
    }
    if !out.is_name() {
        for f in &plan.findings {
            println!("{}  {}  {}", f.code, f.affected.escape_default(), f.remedy);
        }
        for limitation in plan.limitations {
            println!("limit: {limitation}");
        }
        println!("Plan {} is {}.", plan.digest, plan.status);
    }
    Ok(())
}

fn source_complete(complete: bool) -> CliResult<()> {
    if complete {
        Ok(())
    } else {
        Err(anyhow::anyhow!("incomplete platform scan, review coverage gaps").into())
    }
}

pub async fn run(action: Action, out: OutputOpts) -> CliResult<()> {
    let (engine, source, url, token_stdin) = match action {
        Action::Plan(args) => {
            let (plan, complete) = planned(args).await?;
            print_plan(&plan, out)?;
            return source_complete(complete);
        }
        Action::Export { plan, dir } => {
            let (plan, complete) = planned(plan).await?;
            write_export(&dir, &hoplet_migrate::plan::export(&plan)?)?;
            eprintln!(
                "Wrote an INCOMPLETE export to {}. Read README.md and report.json.",
                dir.display()
            );
            return source_complete(complete);
        }
        Action::Scan {
            engine,
            source,
            url,
            token_stdin,
        } => (engine, source, url, token_stdin),
        Action::Journal(_) => unreachable!("needs a server, run by `lib::run`"),
    };
    if let (Some(platform), Some(url)) = (source, url) {
        let token = token(token_stdin)?;
        let inventory = hoplet_migrate::source::scan(&platform, &url, &token).await?;
        if out.is_structured() {
            out.print_value(&inventory)?
        } else {
            for r in &inventory.resources {
                let name = r.name.escape_default();
                if out.is_name() {
                    println!("{name}")
                } else {
                    println!(
                        "{:15} {} ({} variables, {} mounts)",
                        r.kind.escape_default(),
                        name,
                        r.variables.len(),
                        r.mounts.len()
                    )
                }
            }
            if !out.is_name() {
                for gap in &inventory.coverage.gaps {
                    println!(
                        "{}  {}  {}",
                        gap.code,
                        gap.affected.escape_default(),
                        gap.remedy
                    )
                }
                println!(
                    "{} resources. API inventory only. Check runtime dependencies separately.",
                    inventory.resources.len()
                );
            }
        }
        if !inventory.coverage.api_complete {
            return Err(anyhow::anyhow!("incomplete platform scan, review coverage gaps").into());
        }
        return Ok(());
    }

    let ids = String::from_utf8(read(&engine, &["ps", "-aq", "--no-trunc"])?)
        .context("invalid engine response")?;
    let mut report = Report {
        version: 1,
        engine,
        resources: vec![],
        uninspected: vec![],
    };
    for id in ids.lines().collect::<std::collections::BTreeSet<_>>() {
        if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(anyhow::anyhow!("unexpected container ID").into());
        }
        let item = read(&report.engine, &["container", "inspect", id])
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Vec<serde_json::Value>>(&bytes).ok())
            .and_then(|items| hoplet_migrate::inspect(items.first()?))
            .filter(|item| item.id == id);
        match item {
            Some(r) => report.resources.push(r),
            None => report.uninspected.push(id.into()),
        }
    }
    if out.is_structured() {
        out.print_value(&report)?
    } else {
        for r in &report.resources {
            if out.is_name() {
                println!("{}", r.name)
            } else {
                println!(
                    "{:10} {:10} {:12} {} ({} writable mounts)",
                    r.status, r.source, r.state, r.name, r.writable_mounts
                )
            }
        }
        if !out.is_name() {
            println!(
                "{} inspected, {} unavailable. Runtime inventory only. Review automation and external dependencies before adoption.",
                report.resources.len(),
                report.uninspected.len()
            )
        }
    }
    if !report.uninspected.is_empty() {
        return Err(
            anyhow::anyhow!("incomplete scan, some containers could not be inspected").into(),
        );
    }
    Ok(())
}
