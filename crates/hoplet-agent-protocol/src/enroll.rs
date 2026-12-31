//! Enrollment and certificate renewal on the agent listener.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Redeem an invitation. The only endpoint that needs no client certificate.
pub const JOIN_PATH: &str = "/agent/v1/join";
/// Renew the certificate, authenticated by the current one.
pub const RENEW_PATH: &str = "/agent/v1/renew";

const PREFIX: &str = "hopm1";

/// What the operator hands to `hoplet-agent join`: the machine CA to trust and
/// a single-use secret. Written `hopm1.<ca sha256>.<secret>`.
#[derive(Clone, PartialEq, Eq)]
pub struct Invitation {
    /// SHA-256 of the CA certificate's DER, lowercase hex.
    pub ca_sha256: String,
    pub secret: String,
}

impl Invitation {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim().split('.');
        let (prefix, ca, secret) = (parts.next()?, parts.next()?, parts.next()?);
        let hex = ca.len() == 64 && ca.bytes().all(|b| b.is_ascii_hexdigit());
        (prefix == PREFIX && hex && !secret.is_empty() && parts.next().is_none()).then(|| Self {
            ca_sha256: ca.to_ascii_lowercase(),
            secret: secret.into(),
        })
    }

    pub fn encode(&self) -> String {
        format!("{PREFIX}.{}.{}", self.ca_sha256, self.secret)
    }
}

impl fmt::Debug for Invitation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Invitation(..)")
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct JoinRequest {
    pub secret: String,
    /// The key is generated on the machine and never sent.
    pub csr_pem: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenewRequest {
    pub csr_pem: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IssuedIdentity {
    pub machine_id: String,
    pub certificate_pem: String,
    pub ca_pem: String,
    /// Unix seconds.
    pub expires_at: i64,
}
