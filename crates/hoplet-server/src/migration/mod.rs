//! Durable migration runs: the journal in SQLite, the executor that walks it,
//! and crash reconciliation.
//!
//! App effects prepare private drafts, deploy, verify and switch a dedicated
//! ingress. Unrecognised actions are refused before a phase starts.

pub mod apps;
pub mod executor;
pub mod journal;
#[cfg(test)]
mod tests;

use std::{collections::HashMap, sync::Arc};

use async_trait::async_trait;
use hoplet_api::MigrationCheckpoint;

use crate::{
    auth::Auth,
    state::{AppState, new_id},
};

/// What an executor is asked to do or look for. `run_id` and `step_key` stay
/// the same across retries, so an effect can recognise its own earlier work.
pub struct StepContext {
    pub state: AppState,
    /// Who approved the phase. `None` while only observing.
    pub actor: Option<Arc<Auth>>,
    pub org_id: String,
    pub run_id: String,
    pub step_key: String,
    pub action: String,
}

/// An effect that is known to have happened.
#[derive(Debug, Default)]
pub struct Applied {
    pub checkpoint: MigrationCheckpoint,
    /// Project revisions this step produced, so it does not read as drift.
    pub revisions: Vec<(String, i64)>,
}

pub enum Outcome {
    Applied(Applied),
    /// Nothing changed. The code is a fixed reason, never source output.
    Failed(&'static str),
    Unknown,
}

pub enum Observation {
    Applied(Applied),
    NotApplied,
    Unknown,
}

#[async_trait]
pub trait Effect: Send + Sync {
    async fn apply(&self, step: &StepContext) -> Outcome;
    /// Read only: did an earlier `apply` take effect?
    async fn observe(&self, step: &StepContext) -> Observation;
}

pub struct Coordinator {
    effects: HashMap<String, Arc<dyn Effect>>,
    /// Owner name for leases taken by this process.
    instance: String,
}

impl Default for Coordinator {
    fn default() -> Self {
        Self {
            effects: apps::effects(),
            instance: new_id(),
        }
    }
}

impl Coordinator {
    #[cfg(test)]
    pub fn with_effects(effects: impl IntoIterator<Item = (String, Arc<dyn Effect>)>) -> Self {
        Self {
            effects: effects.into_iter().collect(),
            ..Self::default()
        }
    }
}
