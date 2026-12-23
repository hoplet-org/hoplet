//! Reserved local Compose filenames resolve exclusively to bundled recipes.
//! They survive spec round trips without a Git checkout or workstation upload.
pub fn recipe(path: &str) -> Option<&'static str> {
    match path {
        "hoplet-catalog-filebrowser-quantum.yml" => {
            Some(include_str!("catalog_stacks/filebrowser-quantum.yml"))
        }
        "hoplet-catalog-immich.yml" => Some(include_str!("catalog_stacks/immich.yml")),
        "hoplet-catalog-paperless-ngx.yml" => {
            Some(include_str!("catalog_stacks/paperless-ngx.yml"))
        }
        "hoplet-catalog-nextcloud.yml" => Some(include_str!("catalog_stacks/nextcloud.yml")),
        "hoplet-catalog-umami.yml" => Some(include_str!("catalog_stacks/umami.yml")),
        "hoplet-catalog-karakeep.yml" => Some(include_str!("catalog_stacks/karakeep.yml")),
        "hoplet-catalog-wordpress.yml" => Some(include_str!("catalog_stacks/wordpress.yml")),
        _ => None,
    }
}

#[test]
fn only_exact_catalog_paths_resolve() {
    assert!(recipe("docker-compose.yml").is_none());
    assert!(recipe("../hoplet-catalog-immich.yml").is_none());
    assert!(recipe("hoplet-catalog-other.yml").is_none());
}
