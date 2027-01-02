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

/// Permit parent steps only before descent, so a chained link cannot
/// redirect a later parent step outside the checkout.
pub fn safe_source_link(path: &std::path::Path, target: &std::path::Path) -> bool {
    use std::path::Component;
    let mut depth = path
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count()
        .saturating_sub(1);
    let mut descending = false;
    !target.as_os_str().is_empty()
        && target.as_os_str().len() < 4096
        && target.components().all(|part| match part {
            Component::CurDir => true,
            Component::ParentDir if !descending && depth > 0 => {
                depth -= 1;
                true
            }
            Component::Normal(name) if name != ".git" => {
                descending = true;
                true
            }
            _ => false,
        })
}

#[test]
fn source_links_stay_in_checkout() {
    use std::path::Path;
    let valid = |s: &str| safe_source_link(Path::new("pkg/config"), Path::new(s));
    assert!(valid("../shared/config"));
    for bad in [
        "/etc/passwd",
        "../../outside",
        "link/../outside",
        "../.git/config",
        "",
    ] {
        assert!(!valid(bad));
    }
}
