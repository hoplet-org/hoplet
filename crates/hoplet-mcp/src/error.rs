//! Typed CLI errors mapped to stable process exit codes.
//!
//! Exit codes:
//! - `0`   success
//! - `1`   generic / server error
//! - `2`   invalid CLI usage (clap)
//! - `3`   authentication / not signed in / forbidden
//! - `4`   resource not found
//! - `5`   network / server unreachable / interrupted stream
//! - `10`  deployment failed or cancelled
//! - `11`  plan has pending changes (`--detailed-exitcode`)
//! - `12`  three-way spec merge conflict
//! - `13`  RAM budget limit exceeded
//! - `130` detached via Ctrl-C while a deployment continues on the server

use thiserror::Error;

pub type CliResult<T> = std::result::Result<T, CliError>;

#[derive(Debug, Error)]
pub enum CliError {
    #[error("{0}")]
    Auth(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Network(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    PlanHasChanges(String),
    #[error("{0}")]
    SpecConflict(String),
    #[error("{0}")]
    BudgetError(String),
    #[error("{0}")]
    DeployFailed(String),
    #[error("{0}")]
    Detached(String),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

impl CliError {
    pub fn auth(msg: impl Into<String>) -> Self {
        Self::Auth(msg.into())
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::NotFound(msg.into())
    }

    pub fn network(msg: impl Into<String>) -> Self {
        Self::Network(msg.into())
    }

    pub fn conflict(msg: impl Into<String>) -> Self {
        Self::Conflict(msg.into())
    }

    pub fn deploy_failed(msg: impl Into<String>) -> Self {
        Self::DeployFailed(msg.into())
    }

    pub fn detached(msg: impl Into<String>) -> Self {
        Self::Detached(msg.into())
    }

    pub fn message(msg: impl Into<String>) -> Self {
        Self::Other(anyhow::anyhow!(msg.into()))
    }

    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Auth(_) => 3,
            Self::NotFound(_) => 4,
            Self::Network(_) => 5,
            Self::DeployFailed(_) => 10,
            Self::PlanHasChanges(_) => 11,
            Self::SpecConflict(_) => 12,
            Self::BudgetError(_) => 13,
            Self::Detached(_) => 130,
            Self::Conflict(_) | Self::Other(_) => 1,
        }
    }

    /// True when the error message is already formatted for the user without a `hoplet: ` prefix.
    pub fn is_detached(&self) -> bool {
        matches!(
            self,
            Self::Detached(_) | Self::PlanHasChanges(_) | Self::SpecConflict(_)
        )
    }
}

impl From<std::io::Error> for CliError {
    fn from(e: std::io::Error) -> Self {
        Self::Other(e.into())
    }
}

impl From<serde_json::Error> for CliError {
    fn from(e: serde_json::Error) -> Self {
        Self::Other(e.into())
    }
}

impl From<toml::de::Error> for CliError {
    fn from(e: toml::de::Error) -> Self {
        Self::Other(e.into())
    }
}

impl From<toml::ser::Error> for CliError {
    fn from(e: toml::ser::Error) -> Self {
        Self::Other(e.into())
    }
}

impl From<reqwest::Error> for CliError {
    fn from(e: reqwest::Error) -> Self {
        if e.is_connect() || e.is_timeout() {
            Self::Network(e.without_url().to_string())
        } else {
            Self::Other(anyhow::anyhow!(e.without_url()))
        }
    }
}

impl From<hoplet_client::ClientError> for CliError {
    fn from(e: hoplet_client::ClientError) -> Self {
        match e {
            hoplet_client::ClientError::Auth(m) => Self::Auth(m),
            hoplet_client::ClientError::SecondFactorRequired { message, .. } => Self::Auth(message),
            hoplet_client::ClientError::ChallengeExpired(m) => Self::Auth(m),
            hoplet_client::ClientError::PasswordChangeRequired(m) => Self::Auth(m),
            hoplet_client::ClientError::NotFound(m) => Self::NotFound(m),
            hoplet_client::ClientError::Conflict(m) => Self::Conflict(m),
            hoplet_client::ClientError::SpecConflict(c) => {
                let json = serde_json::to_string_pretty(&c).unwrap_or_else(|_| c.project.clone());
                Self::SpecConflict(json)
            }
            hoplet_client::ClientError::Network(m) => Self::Network(m),
            hoplet_client::ClientError::TlsPinMismatch { expected, actual } => {
                Self::Network(format!(
                    "TLS certificate fingerprint mismatch (pinned {expected}, server presented {actual}). Verify the server certificate before re-pinning with `hoplet login --tls-pin {actual}`"
                ))
            }
            hoplet_client::ClientError::Api {
                status: 403,
                code,
                message,
            } if code == "insufficient_scope" => Self::Auth(format!("{message} [{code}]")),
            other => Self::Other(anyhow::anyhow!(other.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_are_distinct() {
        assert_eq!(CliError::message("boom").exit_code(), 1);
        assert_eq!(CliError::auth("no token").exit_code(), 3);
        assert_eq!(CliError::not_found("no app").exit_code(), 4);
        assert_eq!(CliError::network("unreachable").exit_code(), 5);
        assert_eq!(CliError::deploy_failed("failed").exit_code(), 10);
        assert_eq!(CliError::PlanHasChanges(String::new()).exit_code(), 11);
        assert_eq!(CliError::SpecConflict(String::new()).exit_code(), 12);
        assert_eq!(CliError::BudgetError(String::new()).exit_code(), 13);
        assert_eq!(CliError::detached("detached").exit_code(), 130);
    }

    #[test]
    fn api_insufficient_scope_keeps_code_and_message() {
        let err = CliError::from(hoplet_client::ClientError::Api {
            status: 403,
            code: "insufficient_scope".into(),
            message: "Raise this connection's access in Settings → Connections".into(),
        });
        assert_eq!(err.exit_code(), 3);
        assert_eq!(
            err.to_string(),
            "Raise this connection's access in Settings → Connections [insufficient_scope]"
        );
    }

    #[test]
    fn unrelated_api_errors_keep_the_original_message() {
        let err = CliError::from(hoplet_client::ClientError::Api {
            status: 500,
            code: "internal".into(),
            message: "the server answered 500".into(),
        });
        assert_eq!(err.exit_code(), 1);
        assert_eq!(err.to_string(), "the server answered 500");
    }
}
