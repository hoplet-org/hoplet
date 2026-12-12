//! Curated one-click app catalog served by `GET /api/v1/catalog`.

use axum::Json;
use rig_api::CatalogTemplate;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    auth::{Auth, Viewer},
    state::AppState,
};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(list_catalog))
}

/// List curated one-click app templates with pinned images, ports, health paths, volumes, and variables.
#[utoipa::path(
    get,
    path = "/api/v1/catalog",
    tag = "catalog",
    responses((status = 200, body = Vec<CatalogTemplate>))
)]
async fn list_catalog(_auth: Auth<Viewer>) -> Json<Vec<CatalogTemplate>> {
    Json(catalog_templates())
}

pub fn catalog_templates() -> Vec<CatalogTemplate> {
    serde_json::from_str(include_str!("../../../../packages/ui/src/lib/catalog.json"))
        .expect("embedded catalog must match CatalogTemplate")
}

#[test]
fn embedded_catalog_has_unique_ids_and_valid_defaults() {
    let templates = catalog_templates();
    assert!(!templates.is_empty());
    let mut ids = std::collections::HashSet::new();
    for template in templates {
        assert!(!template.id.is_empty() && ids.insert(template.id));
        assert!(template.port > 0 && template.memory_mb > 0);
        assert!(!template.image.is_empty());
    }
}
