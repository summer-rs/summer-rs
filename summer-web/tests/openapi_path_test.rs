#![cfg(feature = "openapi")]

use summer_web::handler::{TypeRouter, TypedHandlerRegistrar};
use summer_web::{extractor::Path, get_api, OpenApi, Router};

#[get_api("/division/{division_id}/users")]
async fn scalar_path(Path(id): Path<i64>) -> String {
    id.to_string()
}

#[get_api("/{{raw}}/{org}/files/{*file}")]
async fn tuple_path(Path((org, file)): Path<(i64, String)>) -> String {
    format!("{org}{file}")
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct UserPath {
    id: i64,
}

#[get_api("/users/{id}")]
async fn struct_path(Path(user): Path<UserPath>) -> String {
    user.id.to_string()
}

/// `name: type` of each required path parameter in the generated document
fn path_parameters(route: impl TypedHandlerRegistrar) -> Vec<String> {
    let mut api = OpenApi::default();
    let _ = Router::new().typed_route(route).finish_api(&mut api);
    let api = serde_json::to_value(api).unwrap();
    let path_item = api["paths"].as_object().unwrap().values().next().unwrap();
    let parameters = path_item["get"]["parameters"].as_array();
    parameters
        .into_iter()
        .flatten()
        .filter(|p| p["in"] == "path" && p["required"] == true)
        .map(|p| format!("{}: {}", p["name"], p["schema"]["type"]).replace('"', ""))
        .collect()
}

#[test]
fn scalar_path_is_named_after_the_route() {
    assert_eq!(path_parameters(scalar_path), ["division_id: integer"]);
}

#[test]
fn tuple_path_is_named_in_route_order() {
    assert_eq!(
        path_parameters(tuple_path),
        ["org: integer", "file: string"]
    );
}

#[test]
fn struct_path_is_not_duplicated() {
    assert_eq!(path_parameters(struct_path), ["id: integer"]);
}
