//! System, project, and database operations shared between CLI and MCP.

use hoplet_api::{Me, NetworkInfo, ServerMeta, SystemInfo};

use crate::api::Client;
use crate::error::CliResult;

pub struct StatusSnapshot {
    pub me: Me,
    pub system: SystemInfo,
    pub meta: Option<ServerMeta>,
    pub network: Option<NetworkInfo>,
}

/// Fetches current identity, server health, meta, and network info concurrently.
pub async fn status(api: &Client) -> CliResult<StatusSnapshot> {
    let (me, system, meta, network) =
        tokio::join!(api.me(), api.system(), api.meta(), api.network());
    Ok(StatusSnapshot {
        me: me?,
        system: system?,
        meta: meta.ok(),
        network: network.ok(),
    })
}
