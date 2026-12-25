use axum::{
    http::{StatusCode, Uri, header},
    response::{IntoResponse, Response},
};

#[derive(rust_embed::RustEmbed)]
#[folder = "web/dist"]
struct Assets;

pub async fn serve(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") || path.starts_with("auth/") {
        return (StatusCode::NOT_FOUND, "nicht gefunden").into_response();
    }
    let (name, file) = match Assets::get(path) {
        Some(f) if !path.is_empty() => (path, Some(f)),
        _ => ("index.html", Assets::get("index.html")),
    };
    let Some(file) = file else {
        return (StatusCode::NOT_FOUND, "Oberfläche nicht gebaut (web/dist fehlt)").into_response();
    };
    let mime = mime_guess::from_path(name).first_or_octet_stream();
    let cache = if name.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    (
        [(header::CONTENT_TYPE, mime.as_ref().to_string()), (header::CACHE_CONTROL, cache.to_string())],
        file.data.into_owned(),
    )
        .into_response()
}
