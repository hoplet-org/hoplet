//! Production or staging classification of an app.

use serde::{Deserialize, Serialize};

/// How agent policies and webhook filters treat an app. Previews are not set
/// here: an app is a preview when it has a `parent_app_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum AppEnvironment {
    Production,
    Staging,
}

impl AppEnvironment {
    /// The value stored in `apps.environment`.
    pub fn as_str(self) -> &'static str {
        match self {
            AppEnvironment::Production => "production",
            AppEnvironment::Staging => "staging",
        }
    }
}

/// Body of `GET` and `PUT /api/v1/apps/{id}/environment`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct AppEnvironmentSetting {
    pub environment: AppEnvironment,
}
