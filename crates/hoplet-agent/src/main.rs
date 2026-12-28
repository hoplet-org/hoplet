use std::{io::IsTerminal, path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use hoplet_agent::{
    builder::DockerBuilder,
    config::Config,
    identity,
    runner::Agent,
    runtime::{DockerEngine, Runtime, gateway, stream},
    source::HttpSource,
    transport,
};
use hoplet_agent_protocol::GatewayAdvert;
use tokio::net::TcpListener;

#[derive(Parser)]
#[command(name = "hoplet-agent", version, about = "Hoplet machine agent")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Enroll this machine. Reads the invitation from the terminal or stdin,
    /// never from the command line.
    Join {
        /// The controller's agent listener, https://host:port.
        #[arg(long)]
        controller: String,
        #[arg(
            long,
            env = "HOPLET_AGENT_CONFIG",
            default_value = "/etc/hoplet-agent/agent.json"
        )]
        config: PathBuf,
        /// Used when the configuration does not name one yet.
        #[arg(long, default_value = "/var/lib/hoplet-agent")]
        state_dir: PathBuf,
    },
    /// Connect to the controller and run its jobs.
    Run {
        #[arg(
            long,
            env = "HOPLET_AGENT_CONFIG",
            default_value = "/etc/hoplet-agent/agent.json"
        )]
        config: PathBuf,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let config = match Cli::parse().command {
        Command::Run { config } => config,
        Command::Join {
            controller,
            config,
            state_dir,
        } => {
            let joined =
                identity::join(&controller, &read_invitation()?, &config, &state_dir).await?;
            println!(
                "Joined as machine {}. Start it with: hoplet-agent run --config {}",
                joined.machine_id,
                config.display()
            );
            return Ok(());
        }
    };
    let config = Config::load(&config)?;
    let tls = transport::tls_config(&config)?;
    let source = Arc::new(HttpSource::new(&config.controller_url, tls.clone())?);
    let executor = Arc::new(DockerBuilder::new(&config, source));
    let agent = Agent::open(config, executor)
        .await
        .context("opening the job journal")?;
    let config = agent.config.clone();
    let remote_services = serve_runtime(&config, tls.clone()).await?;
    tokio::select! {
        result = remote_services => result,
        result = transport::run(agent, tls.clone()) => result,
        _ = identity::keep_renewed(config, tls) => Ok(()),
        _ = shutdown() => Ok(()),
    }
}

/// Start the gateway and the runtime stream. Never resolves on a build-only
/// machine.
async fn serve_runtime(
    config: &Config,
    tls: Arc<rustls::ClientConfig>,
) -> Result<impl Future<Output = Result<()>> + use<>> {
    let started = match &config.runtime {
        Some(settings) => {
            let engine = Arc::new(DockerEngine::connect(settings.socket.as_deref())?);
            let runtime = Runtime::open(
                &config.machine_id,
                settings.clone(),
                &config.state_dir,
                engine,
            )?;
            let identity = gateway::Identity::load_or_create(&config.state_dir)?;
            let listener = TcpListener::bind(settings.gateway.listen)
                .await
                .context("listening on the gateway address")?;
            let advert = GatewayAdvert {
                address: listener.local_addr()?.to_string(),
                certificate_pem: identity.certificate_pem.clone(),
            };
            let peers = settings.gateway.allowed_peers.iter().copied().collect();
            let served = tokio::spawn(gateway::serve(listener, identity, runtime.clone(), peers));
            Some((runtime, served, advert))
        }
        None => None,
    };
    let url = config.controller_url.clone();
    Ok(async move {
        match started {
            Some((runtime, served, advert)) => tokio::select! {
                result = served => result?,
                result = stream::run(runtime, url, tls, advert) => result,
            },
            None => std::future::pending().await,
        }
    })
}

fn read_invitation() -> Result<String> {
    if std::io::stdin().is_terminal() {
        return Ok(rpassword::prompt_password("Invitation: ")?);
    }
    let mut text = String::new();
    std::io::stdin().read_line(&mut text)?;
    Ok(text)
}

/// Running jobs are dropped with the runtime and reported as interrupted on the
/// next start.
async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = term.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
