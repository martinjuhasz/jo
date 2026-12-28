//! Jo: Posteingang für Meldungen und Rückfragen von Server und Agenten.
pub mod app_api;
pub mod assets;
pub mod auth;
pub mod db;
pub mod images;
pub mod inbound;
pub mod push;
pub mod sender_api;
pub mod webhook;

use axum::{
    Json, Router,
    extract::DefaultBodyLimit,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, patch, post, put},
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

pub struct Config {
    pub data_dir: PathBuf,
    /// Öffentliche Adresse ohne Schrägstrich am Ende, z. B. https://jo.example.com
    pub base_url: String,
    pub oidc_issuer: Option<String>,
    pub oidc_client_id: Option<String>,
    /// Nur für die lokale Entwicklung: /auth/login meldet ohne OIDC an.
    pub dev_login: bool,
}

pub struct AppState {
    pub db: Mutex<rusqlite::Connection>,
    pub cfg: Config,
    /// Weckt alle wartenden Aufrufe, sobald sich eine Meldung ändert.
    pub changed: tokio::sync::Notify,
    pub http: reqwest::Client,
    pub vapid: push::Vapid,
    pub oidc: tokio::sync::OnceCell<auth::Discovery>,
}
pub type St = Arc<AppState>;

impl AppState {
    pub fn new(cfg: Config) -> Result<St, String> {
        std::fs::create_dir_all(&cfg.data_dir).map_err(|e| e.to_string())?;
        let conn = db::open(&cfg.data_dir.join("jo.db")).map_err(|e| e.to_string())?;
        let vapid = push::Vapid::load_or_create(&conn)?;
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Arc::new(AppState {
            db: Mutex::new(conn),
            cfg,
            changed: tokio::sync::Notify::new(),
            http,
            vapid,
            oidc: tokio::sync::OnceCell::new(),
        }))
    }
}

pub struct ApiError(pub StatusCode, pub String);
impl ApiError {
    pub fn new(code: StatusCode, msg: impl Into<String>) -> Self {
        ApiError(code, msg.into())
    }
    pub fn bad(msg: impl Into<String>) -> Self {
        ApiError(StatusCode::BAD_REQUEST, msg.into())
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}
impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        eprintln!("Datenbankfehler: {e}");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, "Datenbankfehler".into())
    }
}

pub fn router(st: St) -> Router {
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/api/v1/messages", post(sender_api::create))
        .route("/api/v1/messages/{id}", get(sender_api::read).patch(sender_api::update).delete(sender_api::withdraw))
        .route("/api/v1/messages/{id}/resolve", post(sender_api::resolve))
        .route("/api/v1/messages/{id}/image", put(sender_api::upload_image))
        .route("/api/v1/grafana", post(inbound::grafana))
        .route("/api/v1/hooks", post(inbound::ingest))
        .route("/api/v1/hooks/{token}", post(inbound::ingest_with_token))
        .route("/api/app/state", get(app_api::state))
        .route("/api/app/history", get(app_api::history))
        .route("/api/app/messages/{id}", get(app_api::message))
        .route("/api/app/messages/{id}/image", get(app_api::image))
        .route("/api/app/messages/{id}/answer", post(app_api::answer))
        .route("/api/app/push/subscribe", post(app_api::subscribe))
        .route("/api/app/push/test", post(app_api::push_test))
        .route("/api/app/push/devices", patch(app_api::rename_device).delete(app_api::delete_device))
        .route("/api/app/streams", post(app_api::create_stream))
        .route("/api/app/streams/{id}", patch(app_api::update_stream).delete(app_api::delete_stream))
        .route("/api/app/presets", get(app_api::presets))
        .route("/api/app/senders", post(app_api::create_sender))
        .route("/api/app/senders/{id}", patch(app_api::update_sender))
        .route("/api/app/senders/{id}/revoke", post(app_api::revoke_sender))
        .route("/auth/login", get(auth::login))
        .route("/auth/callback", get(auth::callback))
        .route("/auth/logout", post(auth::logout))
        .fallback(assets::serve)
        .layer(DefaultBodyLimit::max(6 * 1024 * 1024))
        .with_state(st)
}

/// Setzt abgelaufene Meldungen regelmäßig auf "expired", weckt Wartende und feuert Webhooks.
pub fn spawn_expiry(st: St) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let expired = {
                let c = st.db.lock().unwrap();
                db::expire_due(&c).unwrap_or_default()
            };
            if !expired.is_empty() {
                st.changed.notify_waiters();
                for m in expired {
                    webhook::deliver(st.clone(), m);
                }
            }
        }
    });
}
