//! Curated one-click app catalog served by `GET /api/v1/catalog`.

use axum::Json;
use hoplet_api::CatalogTemplate;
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
    let icons = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/ui/src/assets/catalog");
    for template in templates {
        assert!(
            icons.join(format!("{}.svg", template.id)).is_file(),
            "{} has no icon",
            template.id
        );
        let path = format!("hoplet-catalog-{}.yml", template.id);
        let recipe = crate::catalog_stacks::recipe(&path);
        assert_eq!(
            recipe.is_some(),
            !template.services.is_empty(),
            "{}",
            template.id
        );
        if let Some(yaml) = recipe {
            assert!(template.services.iter().any(|s| s == "web"));
            assert!(yaml.contains(&template.image), "{}", template.id);
            for service in &template.services {
                assert!(yaml.contains(&format!("  {service}:")), "{service}");
            }
        }
        assert!(template.website.starts_with("https://"));
        assert!(template.repository.starts_with("https://"));
        assert!(
            template
                .docs
                .as_deref()
                .is_none_or(|d| d.starts_with("https://"))
        );
        assert!(!template.license.is_empty());
        assert!(!template.id.is_empty() && ids.insert(template.id));
        assert!(template.port > 0 && template.memory_mb > 0);
        assert!(!template.image.is_empty());
    }
}
