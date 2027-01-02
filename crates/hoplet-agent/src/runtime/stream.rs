//! The runtime stream: the same machine certificate and reconnect rules as the
//! build stream, with its own session and epoch.

use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use hoplet_agent_protocol::*;
use tokio::{
    sync::{Semaphore, mpsc},
    time::{Instant, MissedTickBehavior},
};
use tokio_tungstenite::{
    Connector, connect_async_tls_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

use super::Runtime;
use crate::transport::{HANDSHAKE_TIMEOUT, SEND_TIMEOUT, backoff};

/// Commands running at once. More are answered `busy`.
const MAX_IN_FLIGHT: usize = 16;

/// Stay connected forever. Releases and the gateway keep serving without it.
pub async fn run(
    runtime: Arc<Runtime>,
    controller_url: String,
    tls: Arc<rustls::ClientConfig>,
    gateway: GatewayAdvert,
) -> Result<()> {
    // Outlives sessions: a command started before a reconnect still counts.
    let slots = Arc::new(Semaphore::new(MAX_IN_FLIGHT));
    let mut failures = 0;
    loop {
        let mut welcomed = false;
        if let Err(e) = session(
            &runtime,
            &controller_url,
            tls.clone(),
            gateway.clone(),
            &slots,
            &mut welcomed,
        )
        .await
        {
            tracing::warn!("runtime connection: {e:#}");
        }
        failures = if welcomed { 0 } else { failures + 1 };
        tokio::time::sleep(backoff(failures)).await;
    }
}

fn done(request_id: String, result: Result<RuntimeReply, RuntimeError>) -> RuntimeAgentFrame {
    RuntimeAgentFrame::Done {
        request_id,
        outcome: match result {
            Ok(reply) => RuntimeOutcome::Ok { reply },
            Err(error) => RuntimeOutcome::Error { error },
        },
    }
}

async fn session(
    runtime: &Arc<Runtime>,
    controller_url: &str,
    tls: Arc<rustls::ClientConfig>,
    gateway: GatewayAdvert,
    slots: &Arc<Semaphore>,
    welcomed: &mut bool,
) -> Result<()> {
    let base = controller_url.trim_end_matches('/');
    let host = base.strip_prefix("https://").context("controller_url")?;
    let limits = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME_BYTES))
        .max_frame_size(Some(MAX_FRAME_BYTES));
    let (mut ws, _) = tokio::time::timeout(
        HANDSHAKE_TIMEOUT,
        connect_async_tls_with_config(
            format!("wss://{host}{RUNTIME_STREAM_PATH}"),
            Some(limits),
            true,
            Some(Connector::Rustls(tls)),
        ),
    )
    .await
    .context("connect timed out")??;

    macro_rules! send {
        ($message:expr) => {
            tokio::time::timeout(SEND_TIMEOUT, ws.send($message))
                .await
                .context("the controller is not reading")??
        };
    }
    macro_rules! send_frame {
        ($epoch:expr, $frame:expr) => {{
            let text = encode($epoch, $frame)?;
            send!(Message::text(text))
        }};
    }

    send_frame!(
        0,
        &RuntimeAgentFrame::Hello(RuntimeHello {
            machine_id: runtime.machine_id.clone(),
            agent_version: env!("CARGO_PKG_VERSION").into(),
            protocol: ProtocolRange::CURRENT,
            platform: crate::runner::Agent::platform(),
            gateway,
            capabilities: vec![
                "release_command_v1".into(),
                "terminal_v1".into(),
                "volumes_v1".into()
            ],
        })
    );
    let (epoch, welcome) = tokio::time::timeout(HANDSHAKE_TIMEOUT, async {
        while let Some(message) = ws.next().await {
            if let Message::Text(text) = message? {
                let envelope = decode::<RuntimeControllerFrame>(&text)?;
                return match envelope.frame {
                    RuntimeControllerFrame::Welcome(welcome) => Ok((envelope.epoch, welcome)),
                    RuntimeControllerFrame::Error(e) => Err(anyhow!("refused: {}", e.message)),
                    _ => Err(anyhow!("expected a welcome")),
                };
            }
        }
        Err(anyhow!("closed before welcome"))
    })
    .await
    .context("no welcome")??;
    if ProtocolRange::CURRENT.min > welcome.protocol
        || welcome.protocol > ProtocolRange::CURRENT.max
    {
        bail!("unsupported protocol {}", welcome.protocol);
    }
    runtime.set_edge(welcome.edge_certificate_sha256)?;
    *welcomed = true;

    let period = Duration::from_millis(welcome.heartbeat_interval_ms.clamp(100, 60_000));
    let mut heartbeat = tokio::time::interval_at(Instant::now() + period, period);
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut heard = Instant::now();
    // Dropped with the session; the controller asks again for lost replies.
    let (replies, mut finished) = mpsc::channel::<RuntimeAgentFrame>(MAX_IN_FLIGHT);

    loop {
        tokio::select! {
            message = ws.next() => {
                let Some(message) = message else { bail!("closed by the controller") };
                heard = Instant::now();
                let Message::Text(text) = message? else { continue };
                let envelope = match decode::<RuntimeControllerFrame>(&text) {
                    Ok(envelope) => envelope,
                    Err(_) => {
                        // Not the error: it can quote the frame, secrets included.
                        tracing::warn!("ignoring an invalid frame of {} bytes", text.len());
                        continue;
                    }
                };
                if envelope.epoch != epoch {
                    continue;
                }
                match envelope.frame {
                    RuntimeControllerFrame::Command(command) => {
                        let request_id = command.request_id.clone();
                        let Ok(slot) = slots.clone().try_acquire_owned() else {
                            let error = super::refuse(RuntimeErrorCode::Busy, "too many commands at once");
                            send_frame!(epoch, &done(request_id, Err(error)));
                            continue;
                        };
                        let (runtime, replies) = (runtime.clone(), replies.clone());
                        // Detached: losing the connection must not stop a
                        // half-done engine operation.
                        tokio::spawn(async move {
                            let result = runtime.handle(*command).await;
                            drop(slot);
                            let _ = replies.send(done(request_id, result)).await;
                        });
                    }
                    RuntimeControllerFrame::Error(e) => bail!("{}", e.message),
                    RuntimeControllerFrame::Welcome(_) => bail!("unexpected second welcome"),
                }
            }
            Some(reply) = finished.recv() => send_frame!(epoch, &reply),
            _ = heartbeat.tick() => {
                if heard.elapsed() > period * 3 {
                    bail!("the controller went silent");
                }
                send_frame!(epoch, &RuntimeAgentFrame::Heartbeat);
                send!(Message::Ping(Default::default()));
            }
        }
    }
}
