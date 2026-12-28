//! Schnittstelle der Oberfläche: Posteingang, Verlauf, Bilder, Antworten, Push, Streams und Absender verwalten.
use crate::{ApiError, St, auth, db, images, inbound, push, webhook};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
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
    let (res, expired) = {
        let c = st.db.lock().unwrap();
        let expired = db::expire_due(&c)?;
        let v = json!({
            "now": db::now(),
            "streams": db::streams(&c)?,
            "messages": db::open_messages(&c)?,
            "vapid_key": st.vapid.public_b64,
            "devices": db::subs(&c, true)?,
            "senders": db::list_senders_full(&c)?,
        });
        (v, expired)
    };
    for em in expired {
        webhook::deliver(st.clone(), em);
    }
    Ok(Json(res))
}

#[derive(Deserialize)]
pub struct HistoryQuery {
    stream: Option<String>,
    status: Option<String>,
    before: Option<i64>,
    limit: Option<usize>,
}

pub async fn history(State(st): State<St>, Query(q): Query<HistoryQuery>, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    guard(&st, &headers, false)?;
    let stream = q.stream.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let status = q.status.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(st_val) = status {
        if !["answered", "expired", "resolved", "withdrawn"].contains(&st_val) {
            return Err(ApiError::bad("status ist answered, expired, resolved oder withdrawn"));
        }
    }
    let ((items, has_more), expired) = {
        let c = st.db.lock().unwrap();
        let expired = db::expire_due(&c)?;
        let res = db::history_messages(&c, stream, status, q.before, q.limit.unwrap_or(50))?;
        (res, expired)
    };
    for em in expired {
        webhook::deliver(st.clone(), em);
    }
    Ok(Json(json!({ "messages": items, "has_more": has_more })))
}

pub async fn message(State(st): State<St>, Path(id): Path<String>, headers: HeaderMap) -> Result<Json<db::Msg>, ApiError> {
    guard(&st, &headers, false)?;
    let (m, expired) = {
        let c = st.db.lock().unwrap();
        let expired = db::expire_due(&c)?;
        (db::get(&c, &id)?, expired)
    };
    for em in expired {
        webhook::deliver(st.clone(), em);
    }
    m.map(Json).ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Meldung nicht gefunden"))
}

pub async fn image(State(st): State<St>, Path(id): Path<String>, headers: HeaderMap) -> Result<Response, ApiError> {
    guard(&st, &headers, false)?;
    let mime = {
        let c = st.db.lock().unwrap();
        db::get(&c, &id)?.and_then(|m| m.image_mime)
    }
    .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Kein Bild vorhanden"))?;
    let bytes = images::read(&st.cfg.data_dir, &id).map_err(|_| ApiError::new(StatusCode::NOT_FOUND, "Bilddatei nicht gefunden"))?;
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "private, max-age=86400".into()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
        ],
        bytes,
    )
        .into_response())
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
    let (r, fresh) = {
        let c = st.db.lock().unwrap();
        let Some(m) = db::get(&c, &id)? else { return Err(ApiError::new(StatusCode::NOT_FOUND, "Meldung nicht gefunden")) };
        let a = check(&m.actions, &b)?;
        db::answer(&c, &id, &b.answer_id, &a)?
    };
    st.changed.notify_waiters();
    if fresh {
        if let db::Answered::Ok(ref m) = r {
            webhook::deliver(st.clone(), m.clone());
        }
    }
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

#[derive(Deserialize)]
pub struct RenameDeviceBody {
    endpoint: String,
    label: String,
}

pub async fn rename_device(State(st): State<St>, headers: HeaderMap, Json(b): Json<RenameDeviceBody>) -> Result<Json<Value>, ApiError> {
    guard(&st, &headers, true)?;
    let label: String = b.label.trim().chars().take(60).collect();
    if label.is_empty() {
        return Err(ApiError::bad("Gerätename darf nicht leer sein"));
    }
    let c = st.db.lock().unwrap();
    if db::rename_sub(&c, &b.endpoint, &label)? == 0 {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Gerät nicht gefunden"));
    }
    Ok(Json(json!({ "devices": db::subs(&c, true)? })))
}

#[derive(Deserialize)]
pub struct DeleteDeviceBody {
    endpoint: String,
}

pub async fn delete_device(State(st): State<St>, headers: HeaderMap, Json(b): Json<DeleteDeviceBody>) -> Result<Json<Value>, ApiError> {
    guard(&st, &headers, true)?;
    let c = st.db.lock().unwrap();
    if db::delete_sub(&c, &b.endpoint)? == 0 {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Gerät nicht gefunden"));
    }
    Ok(Json(json!({ "devices": db::subs(&c, true)? })))
}

// ---------- Streams verwalten ----------
fn valid_stream_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}
fn valid_push(p: &str) -> bool {
    matches!(p, "laut" | "leise" | "aus")
}
fn valid_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

#[derive(Deserialize)]
pub struct CreateStreamBody {
    id: String,
    name: Option<String>,
    #[serde(default = "default_push")]
    push: String,
    #[serde(default = "default_color")]
    color: String,
}
fn default_push() -> String {
    "laut".into()
}
fn default_color() -> String {
    "#9d8cff".into()
}

pub async fn create_stream(State(st): State<St>, headers: HeaderMap, Json(b): Json<CreateStreamBody>) -> Result<(StatusCode, Json<db::Stream>), ApiError> {
    guard(&st, &headers, true)?;
    let id = b.id.trim().to_ascii_lowercase();
    if !valid_stream_id(&id) {
        return Err(ApiError::bad("Stream-ID: Kleinbuchstaben, Ziffern, - und _ (max. 32 Zeichen)"));
    }
    let name = b.name.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&id).to_string();
    if name.chars().count() > 40 {
        return Err(ApiError::bad("Stream-Name ist länger als 40 Zeichen"));
    }
    if !valid_push(&b.push) {
        return Err(ApiError::bad("push ist laut, leise oder aus"));
    }
    if !valid_color(&b.color) {
        return Err(ApiError::bad("Farbe als Hex-Wert angeben, z. B. #9d8cff"));
    }
    let c = st.db.lock().unwrap();
    let s = db::create_stream(&c, &id, &name, &b.push, &b.color).map_err(ApiError::bad)?;
    Ok((StatusCode::CREATED, Json(s)))
}

#[derive(Deserialize)]
pub struct UpdateStreamBody {
    name: Option<String>,
    push: Option<String>,
    color: Option<String>,
}

pub async fn update_stream(State(st): State<St>, Path(id): Path<String>, headers: HeaderMap, Json(b): Json<UpdateStreamBody>) -> Result<Json<db::Stream>, ApiError> {
    guard(&st, &headers, true)?;
    let c = st.db.lock().unwrap();
    let Some(cur) = db::stream(&c, &id)? else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Stream nicht gefunden"));
    };
    let name = match b.name.as_deref().map(str::trim) {
        Some(n) if !n.is_empty() && n.chars().count() <= 40 => n.to_string(),
        Some(_) => return Err(ApiError::bad("Stream-Name ungültig (1–40 Zeichen)")),
        None => cur.name,
    };
    let push = match b.push.as_deref() {
        Some(p) if valid_push(p) => p.to_string(),
        Some(_) => return Err(ApiError::bad("push ist laut, leise oder aus")),
        None => cur.push,
    };
    let color = match b.color.as_deref() {
        Some(col) if valid_color(col) => col.to_string(),
        Some(_) => return Err(ApiError::bad("Farbe als Hex-Wert angeben, z. B. #9d8cff")),
        None => cur.color,
    };
    let s = db::update_stream(&c, &id, &name, &push, &color)?.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Stream nicht gefunden"))?;
    Ok(Json(s))
}

pub async fn delete_stream(State(st): State<St>, Path(id): Path<String>, headers: HeaderMap) -> Result<StatusCode, ApiError> {
    guard(&st, &headers, true)?;
    let c = st.db.lock().unwrap();
    let ok = db::delete_stream(&c, &id).map_err(|e| ApiError::new(StatusCode::CONFLICT, e))?;
    if !ok {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Stream nicht gefunden"));
    }
    Ok(StatusCode::NO_CONTENT)
}

// ---------- Absender verwalten ----------
pub async fn presets(State(st): State<St>, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    guard(&st, &headers, false)?;
    Ok(Json(inbound::PRESETS.iter().map(|(name, mapping)| json!({ "name": name, "mapping": mapping.trim() })).collect()))
}

#[derive(Deserialize)]
pub struct CreateSenderBody {
    name: String,
    streams: Vec<String>,
    #[serde(default)]
    hooks: Vec<String>,
    /// Zuordnung für den Webhook-Eingang. Fehlt sie, bleibt sie unverändert; leer schaltet den Eingang ab.
    inbound: Option<String>,
}

pub async fn create_sender(State(st): State<St>, headers: HeaderMap, Json(b): Json<CreateSenderBody>) -> Result<(StatusCode, Json<Value>), ApiError> {
    guard(&st, &headers, true)?;
    let name = b.name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(ApiError::bad("Absender-Name (1–60 Zeichen) fehlt"));
    }
    let hooks: Vec<String> = b.hooks.into_iter().map(|h| h.trim().to_string()).filter(|h| !h.is_empty()).collect();
    let c = st.db.lock().unwrap();
    let mapping = b.inbound.as_deref().map(str::trim).filter(|m| !m.is_empty());
    if let Some(m) = mapping {
        inbound::Mapping::parse(m, &b.streams).map_err(ApiError::bad)?;
    }
    let (id, token) = db::create_sender(&c, name, &b.streams, &hooks).map_err(ApiError::bad)?;
    if mapping.is_some() {
        db::set_inbound(&c, id, mapping)?;
    }
    let sender = db::list_senders_full(&c)?.into_iter().find(|s| s.id == id);
    Ok((StatusCode::CREATED, Json(json!({ "sender": sender, "token": token }))))
}

#[derive(Deserialize)]
pub struct UpdateSenderBody {
    streams: Vec<String>,
    #[serde(default)]
    hooks: Vec<String>,
    /// Zuordnung für den Webhook-Eingang. Fehlt sie, bleibt sie unverändert; leer schaltet den Eingang ab.
    inbound: Option<String>,
}

pub async fn update_sender(State(st): State<St>, Path(id): Path<i64>, headers: HeaderMap, Json(b): Json<UpdateSenderBody>) -> Result<Json<db::SenderInfo>, ApiError> {
    guard(&st, &headers, true)?;
    let hooks: Vec<String> = b.hooks.into_iter().map(|h| h.trim().to_string()).filter(|h| !h.is_empty()).collect();
    let c = st.db.lock().unwrap();
    // Auch eine unveränderte Zuordnung muss zu den neuen Streams passen.
    let mapping = match &b.inbound {
        Some(m) => Some(m.trim().to_string()).filter(|m| !m.is_empty()),
        None => db::list_senders_full(&c)?.into_iter().find(|s| s.id == id).and_then(|s| s.inbound),
    };
    if let Some(m) = &mapping {
        inbound::Mapping::parse(m, &b.streams).map_err(ApiError::bad)?;
    }
    let mut s = db::update_sender(&c, id, &b.streams, &hooks)
        .map_err(ApiError::bad)?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Absender nicht gefunden"))?;
    if b.inbound.is_some() {
        db::set_inbound(&c, id, mapping.as_deref())?;
        s.inbound = mapping;
    }
    Ok(Json(s))
}

pub async fn revoke_sender(State(st): State<St>, Path(id): Path<i64>, headers: HeaderMap) -> Result<StatusCode, ApiError> {
    guard(&st, &headers, true)?;
    let n = db::revoke_sender_by_id(&st.db.lock().unwrap(), id)?;
    if n == 0 {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Absender nicht gefunden oder bereits widerrufen"));
    }
    Ok(StatusCode::NO_CONTENT)
}
