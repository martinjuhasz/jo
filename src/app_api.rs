//! Schnittstelle der Oberfläche: Posteingang lesen, antworten, Push anmelden.
use crate::{ApiError, St, auth, db, push};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};

/// Schreibende Aufrufe brauchen zusätzlich diesen Kopf, den fremde Seiten nicht setzen können.
fn guard(st: &St, headers: &HeaderMap, write: bool) -> Result<(), ApiError> {
    auth::require(st, headers)?;
    if write && headers.get("x-jo").is_none() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Kopf X-Jo fehlt"));
    }
    Ok(())
}

pub async fn state(State(st): State<St>, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    guard(&st, &headers, false)?;
    let c = st.db.lock().unwrap();
    db::expire_due(&c)?;
    Ok(Json(json!({
        "now": db::now(),
        "streams": db::streams(&c)?,
        "messages": db::open_messages(&c)?,
        "vapid_key": st.vapid.public_b64,
        "devices": db::subs(&c, true)?,
    })))
}

pub async fn message(State(st): State<St>, Path(id): Path<String>, headers: HeaderMap) -> Result<Json<db::Msg>, ApiError> {
    guard(&st, &headers, false)?;
    let c = st.db.lock().unwrap();
    db::expire_due(&c)?;
    db::get(&c, &id)?.map(Json).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Meldung nicht gefunden"))
}

#[derive(Deserialize)]
pub struct AnswerBody {
    /// Vom Gerät erzeugt: derselbe Wert bei einem zweiten Versuch zählt als dieselbe Antwort.
    answer_id: String,
    action: Option<String>,
    #[serde(default)]
    selected: Vec<String>,
    text: Option<String>,
}

/// Prüft die Antwort gegen das, was der Absender angeboten hat.
fn check(actions: &Value, b: &AnswerBody) -> Result<Value, ApiError> {
    let text = b.text.as_deref().map(str::trim).filter(|t| !t.is_empty());
    if text.is_some_and(|t| t.len() > 4000) {
        return Err(ApiError::bad("Text ist länger als 4000 Bytes"));
    }
    if let Some(buttons) = actions["buttons"].as_array() {
        let label = b.action.as_deref().unwrap_or_default();
        if !buttons.iter().any(|x| x["label"] == label) {
            return Err(ApiError::bad("diesen Knopf gibt es nicht"));
        }
        return Ok(json!({ "action": label, "selected": [], "text": null }));
    }
    let select = &actions["select"];
    let wants_text = actions["text"] == true;
    if select.is_null() && !wants_text {
        return Ok(json!({ "action": "Gelesen", "selected": [], "text": null }));
    }
    let options = select["options"].as_array().cloned().unwrap_or_default();
    if b.selected.iter().any(|s| !options.iter().any(|o| o == s)) {
        return Err(ApiError::bad("diese Option gibt es nicht"));
    }
    if select["multiple"] != true && b.selected.len() > 1 {
        return Err(ApiError::bad("nur eine Option erlaubt"));
    }
    if text.is_some() && !wants_text {
        return Err(ApiError::bad("Freitext ist hier nicht vorgesehen"));
    }
    if b.selected.is_empty() && text.is_none() {
        return Err(ApiError::bad("leere Antwort"));
    }
    Ok(json!({ "action": null, "selected": b.selected, "text": text }))
}

pub async fn answer(State(st): State<St>, Path(id): Path<String>, headers: HeaderMap, Json(b): Json<AnswerBody>) -> Result<Response, ApiError> {
    guard(&st, &headers, true)?;
    if b.answer_id.is_empty() || b.answer_id.len() > 80 {
        return Err(ApiError::bad("answer_id fehlt"));
    }
    let r = {
        let c = st.db.lock().unwrap();
        let Some(m) = db::get(&c, &id)? else { return Err(ApiError::new(StatusCode::NOT_FOUND, "Meldung nicht gefunden")) };
        let a = check(&m.actions, &b)?;
        db::answer(&c, &id, &b.answer_id, &a)?
    };
    st.changed.notify_waiters();
    Ok(match r {
        db::Answered::Ok(m) => Json(m).into_response(),
        db::Answered::Conflict(m) => (StatusCode::CONFLICT, Json(json!({ "error": "schon beantwortet oder erledigt", "message": m }))).into_response(),
        db::Answered::Expired(m) => (StatusCode::GONE, Json(json!({ "error": "abgelaufen", "message": m }))).into_response(),
        db::Answered::NotFound => ApiError::new(StatusCode::NOT_FOUND, "Meldung nicht gefunden").into_response(),
    })
}

#[derive(Deserialize)]
pub struct Keys {
    p256dh: String,
    auth: String,
}
#[derive(Deserialize)]
pub struct Subscription {
    endpoint: String,
    keys: Keys,
    #[serde(default)]
    label: String,
}

pub async fn subscribe(State(st): State<St>, headers: HeaderMap, Json(s): Json<Subscription>) -> Result<StatusCode, ApiError> {
    guard(&st, &headers, true)?;
    if !s.endpoint.starts_with("https://") || s.endpoint.len() > 2000 {
        return Err(ApiError::bad("Adresse des Push-Dienstes muss https sein"));
    }
    let label: String = s.label.chars().take(60).collect();
    db::upsert_sub(&st.db.lock().unwrap(), &s.endpoint, &s.keys.p256dh, &s.keys.auth, &label)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn push_test(State(st): State<St>, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    guard(&st, &headers, true)?;
    let p = push::payload(&st, "Test-Push von Jo", "Wenn du das liest, funktioniert Push auf diesem Gerät.", "/", "jo-test", false);
    let ok = push::send_all(&st, p, "normal").await;
    let devices = db::subs(&st.db.lock().unwrap(), true)?;
    Ok(Json(json!({ "delivered": ok, "devices": devices })))
}
