//! Domain operations used by the CLI commands and `hoplet mcp`.

pub mod apps;
pub use hoplet_mcp::ops::{databases, deployments, projects, system};
pub mod env;
pub mod up;
