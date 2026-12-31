//! Result of importing an external PostgreSQL dump into a new database.

use serde::{Deserialize, Serialize};

use crate::Database;

/// What the restored database holds, read through the app's own login.
/// Compare these with the source; Hoplet cannot see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct DatabaseImportValidation {
    pub tables: u64,
    pub indexes: u64,
    pub sequences: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(utoipa::ToSchema))]
pub struct DatabaseImport {
    pub database: Database,
    pub validation: DatabaseImportValidation,
}
