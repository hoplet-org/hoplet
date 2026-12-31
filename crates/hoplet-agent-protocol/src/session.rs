//! Controller-side session fencing and liveness, driven by a caller's clock.
//!
//! All times are milliseconds on the controller's monotonic clock; agent clocks
//! are never consulted. Holds one bounded record per machine and queues nothing.

use std::collections::{BTreeSet, HashMap};

use crate::frame::{Capability, ErrorCode, Heartbeat, Hello, Inventory, ProtocolRange};

pub const HEARTBEAT_INTERVAL_MS: u64 = 10_000;
pub const STALE_AFTER_MS: u64 = 30_000;
pub const OFFLINE_AFTER_MS: u64 = 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Liveness {
    /// Connected, but this session has not sent an inventory yet.
    Connecting,
    Ready,
    /// No scheduling.
    Stale,
    Offline,
}

#[derive(Debug)]
struct Machine {
    epoch: u64,
    last_seen_ms: u64,
    grants: BTreeSet<Capability>,
    inventory: Option<Inventory>,
    draining: bool,
    closed: bool,
}

#[derive(Debug, Default)]
pub struct Sessions {
    machines: HashMap<String, Machine>,
}

impl Sessions {
    /// Start a session, superseding any earlier one for the machine. The caller
    /// persists `epoch` and passes one larger than every earlier value.
    /// `machine_id` is the identity from the client certificate.
    pub fn open(
        &mut self,
        machine_id: &str,
        hello: &Hello,
        epoch: u64,
        grants: impl IntoIterator<Item = Capability>,
        now_ms: u64,
    ) -> Result<u16, ErrorCode> {
        if hello.machine_id != machine_id {
            return Err(ErrorCode::IdentityMismatch);
        }
        let protocol = ProtocolRange::CURRENT
            .negotiate(hello.protocol)
            .ok_or(ErrorCode::UnsupportedVersion)?;
        let previous = self.machines.get(machine_id);
        if previous.is_some_and(|m| epoch <= m.epoch) {
            return Err(ErrorCode::StaleSession);
        }
        let draining = previous.is_some_and(|m| m.draining);
        self.machines.insert(
            machine_id.to_string(),
            Machine {
                epoch,
                last_seen_ms: now_ms,
                grants: grants.into_iter().collect(),
                inventory: None,
                draining,
                closed: false,
            },
        );
        Ok(protocol)
    }

    fn current(&mut self, machine_id: &str, epoch: u64) -> Result<&mut Machine, ErrorCode> {
        self.machines
            .get_mut(machine_id)
            .filter(|m| m.epoch == epoch && !m.closed)
            .ok_or(ErrorCode::StaleSession)
    }

    /// Check a frame's epoch and count it as contact.
    pub fn touch(&mut self, machine_id: &str, epoch: u64, now_ms: u64) -> Result<(), ErrorCode> {
        let machine = self.current(machine_id, epoch)?;
        machine.last_seen_ms = machine.last_seen_ms.max(now_ms);
        Ok(())
    }

    pub fn inventory(
        &mut self,
        machine_id: &str,
        epoch: u64,
        mut inventory: Inventory,
        now_ms: u64,
    ) -> Result<(), ErrorCode> {
        self.touch(machine_id, epoch, now_ms)?;
        let machine = self.current(machine_id, epoch)?;
        let grants = &machine.grants;
        inventory.capabilities.retain(|c| grants.contains(c));
        inventory.capabilities.sort();
        inventory.capabilities.dedup();
        inventory.available_slots = inventory.available_slots.min(inventory.slots);
        machine.inventory = Some(inventory);
        Ok(())
    }

    pub fn heartbeat(
        &mut self,
        machine_id: &str,
        epoch: u64,
        beat: &Heartbeat,
        now_ms: u64,
    ) -> Result<(), ErrorCode> {
        self.touch(machine_id, epoch, now_ms)?;
        if let Some(inventory) = &mut self.current(machine_id, epoch)?.inventory {
            inventory.free_disk_bytes = beat.free_disk_bytes;
            inventory.available_slots = beat.available_slots.min(inventory.slots);
        }
        Ok(())
    }

    /// The connection for `epoch` ended. Ignored if a newer session replaced it.
    pub fn close(&mut self, machine_id: &str, epoch: u64) {
        if let Ok(machine) = self.current(machine_id, epoch) {
            machine.closed = true;
            machine.inventory = None;
        }
    }

    /// Revocation: forget the machine so every later frame is stale.
    pub fn revoke(&mut self, machine_id: &str) {
        self.machines.remove(machine_id);
    }

    /// Tracked separately from connectivity; survives reconnects.
    pub fn set_draining(&mut self, machine_id: &str, draining: bool) {
        if let Some(machine) = self.machines.get_mut(machine_id) {
            machine.draining = draining;
        }
    }

    pub fn liveness(&self, machine_id: &str, now_ms: u64) -> Liveness {
        let Some(m) = self.machines.get(machine_id) else {
            return Liveness::Offline;
        };
        let silent = now_ms.saturating_sub(m.last_seen_ms);
        if silent >= OFFLINE_AFTER_MS {
            Liveness::Offline
        } else if m.closed || silent >= STALE_AFTER_MS {
            Liveness::Stale
        } else if m.inventory.is_none() {
            Liveness::Connecting
        } else {
            Liveness::Ready
        }
    }

    /// Capabilities already intersected with grants.
    pub fn inventory_of(&self, machine_id: &str) -> Option<&Inventory> {
        self.machines.get(machine_id)?.inventory.as_ref()
    }

    pub fn schedulable(&self, machine_id: &str, needs: Capability, now_ms: u64) -> bool {
        self.liveness(machine_id, now_ms) == Liveness::Ready
            && !self.machines[machine_id].draining
            && self
                .inventory_of(machine_id)
                .is_some_and(|i| i.available_slots > 0 && i.capabilities.contains(&needs))
    }
}
