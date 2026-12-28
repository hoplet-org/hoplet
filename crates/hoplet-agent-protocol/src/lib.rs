//! Wire contract between the Hoplet controller and `hoplet-agent`.
//!
//! Pure types and rules with no I/O and no clock, so both ends test the same
//! behavior. See the crate `README.md` for the integration contract.

pub mod enroll;
mod frame;
mod job;
mod runtime;
mod session;

pub use enroll::*;
pub use frame::*;
pub use job::*;
pub use runtime::*;
pub use session::*;
