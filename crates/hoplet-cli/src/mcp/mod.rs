//! `hoplet mcp`: a Model Context Protocol server on stdio.
//!
//! Speaks line-delimited JSON-RPC 2.0. Stdout carries protocol messages and
//! nothing else, so every diagnostic goes to stderr. Tools call the same HTTP
//! API and shared `hoplet_mcp` logic as the remote HTTP `/mcp` endpoint, with
//! the context's API token, so an agent can never do more than that token's
//! role allows. Local-only tools (local deploys and snapshot file handling)
//! live in [`local`]. There is deliberately no tool that reveals secret values.

pub mod local;
pub mod server;
pub use hoplet_mcp::{protocol, tools};

pub use server::{ClientSource, serve};
