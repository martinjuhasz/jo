//! Jo: Posteingang für Meldungen und Rückfragen von Server und Agenten.
pub mod app_api;
pub mod assets;
pub mod auth;
pub mod db;
pub mod push;
pub mod sender_api;

use axum::{
    Json, Router,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

pub struct Config {
    pub data_dir: PathBuf,
    /// Öffentliche Adresse ohne Schrägstrich am Ende, z. B. https://jo.juhasz.io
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
        .route("/api/v1/messages/{id}", get(sender_api::read).delete(sender_api::withdraw))
        .route("/api/v1/messages/{id}/resolve", post(sender_api::resolve))
        .route("/api/app/state", get(app_api::state))
        .route("/api/app/messages/{id}", get(app_api::message))
        .route("/api/app/messages/{id}/answer", post(app_api::answer))
        .route("/api/app/push/subscribe", post(app_api::subscribe))
        .route("/api/app/push/test", post(app_api::push_test))
        .route("/auth/login", get(auth::login))
        .route("/auth/callback", get(auth::callback))
        .route("/auth/logout", post(auth::logout))
        .fallback(assets::serve)
        .with_state(st)
}

/// Setzt abgelaufene Meldungen regelmäßig auf "expired" und weckt Wartende.
pub fn spawn_expiry(st: St) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            let n = {
                let c = st.db.lock().unwrap();
                db::expire_due(&c).unwrap_or(0)
            };
            if n > 0 {
                st.changed.notify_waiters();
            }
        }
    });
}
