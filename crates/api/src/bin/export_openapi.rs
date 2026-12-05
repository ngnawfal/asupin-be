//! Prints the OpenAPI document (no database needed): `cargo run -p api --bin export_openapi`.
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

fn main() {
    let (_, openapi) = OpenApiRouter::with_openapi(api::app::ApiDoc::openapi())
        .nest("/api/v1", api::routes::v1())
        .split_for_parts();
    println!("{}", openapi.to_pretty_json().expect("serialize openapi"));
}
