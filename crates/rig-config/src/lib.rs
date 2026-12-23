//! Shared `hoplet.toml` v2 configuration engine for Hoplet CLI, Server, Desktop, and MCP.
//!
//! Responsibilities:
//! - Pure-Rust framework/runtime detection ([`detect`]) from project manifests.
//! - Parsing v2 and legacy v1 `hoplet.toml` files via `toml_edit` ([`parse`]).
//! - Normalization, canonical JSON hashing, per-service hashes, and validation ([`canonical`]).
//! - Field-path diffing and patch application ([`diff`]).
//! - Three-way merge with element-wise set merging and structured conflicts ([`merge`]).
//! - Comment- and format-preserving TOML patching ([`patch`]).
//! - Plaintext secret detection & build-env public-prefix guard ([`secrets`]).
//! - JSON Schema generation ([`schema`]) and Podman Quadlet unit export ([`quadlet`]).

pub mod canonical;
pub mod detect;
pub mod diff;
pub mod dotenv;
pub mod files;
pub mod merge;
pub mod parse;
pub mod patch;
pub mod quadlet;
pub mod schema;
pub mod secrets;
pub mod units;

pub use canonical::{
    canonical_json, normalize, service_hashes, spec_hash, validate,
};
pub use detect::{detect_dir, detect_from_map, report_to_service_spec};
pub use diff::{apply_patch_ops, diff, render_diff};
pub use dotenv::{
    DotenvError, is_valid_env_key, parse_dotenv_lenient, parse_dotenv_strict, quote_dotenv_value,
};
pub use files::{
    IGNORE_FILE, LEGACY_IGNORE_FILE, LEGACY_SPEC_FILE, SPEC_FILE, ignore_file_in, spec_file_in,
};
pub use merge::{Merge3Result, merge3, resolve_conflicts};
pub use parse::{ParsedConfig, migrate_v1_to_v2, parse_toml, render_v2};
pub use patch::patch_toml;
pub use quadlet::{QuadletFile, export_quadlet, shell_quote_args};
pub use schema::json_schema_v2;
pub use secrets::{
    PUBLIC_BUILD_ENV_PREFIXES, classify_secret_env, is_public_build_env_key,
    is_pure_reference_value, is_reference_value,
};
pub use units::{format_bytes, format_bytes_matching_style, format_duration, parse_backup_schedule, parse_bytes, parse_duration};
