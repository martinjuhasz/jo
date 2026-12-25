//! Schnittstelle für Absender: Meldung senden, auf Antwort warten, zurückziehen, erledigt melden.
use crate::{ApiError, St, db, push};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::time::{Duration, Instant};

const MAX_WAIT: u64 = 300;

fn sender(st: &St, headers: &HeaderMap) -> Result<db::Sender, ApiError> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "Token fehlt (Authorization: Bearer …)"))?;
    let c = st.db.lock().unwrap();
    db::sender_by_token(&c, token.trim())?.ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "Token unbekannt oder widerrufen"))
}

fn text(v: &Value, k: &str) -> Option<String> {
    match v.get(k) {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}
fn flag(v: &Value, k: &str) -> bool {
    match v.get(k) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => matches!(s.as_str(), "1" | "true" | "yes" | "on" | "ja"),
        _ => false,
    }
}
fn list(v: &Value, k: &str) -> Vec<Value> {
    match v.get(k) {
        Some(Value::Array(a)) => a.clone(),
        Some(Value::String(s)) => s.split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| json!(s)).collect(),
        _ => vec![],
    }
}

fn duration(s: &str) -> Option<i64> {
    let s = s.trim();
    let (num, unit) = match s.chars().last()? {
        's' => (&s[..s.len() - 1], 1),
        'm' => (&s[..s.len() - 1], 60),
        'h' => (&s[..s.len() - 1], 3600),
        'd' => (&s[..s.len() - 1], 86400),
        _ => (s, 1),
    };
    num.trim().parse::<i64>().ok().filter(|n| *n > 0).map(|n| n * unit)
}

/// Markdown des Absenders gilt als nicht vertrauenswürdig: rendern, dann alles Gefährliche entfernen.
pub fn render_markdown(src: &str) -> String {
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, pulldown_cmark::Parser::new_ext(src, pulldown_cmark::Options::ENABLE_STRIKETHROUGH | pulldown_cmark::Options::ENABLE_TABLES));
    ammonia::Builder::default().rm_tags(["img"]).link_rel(Some("noopener noreferrer")).clean(&html).to_string()
}

fn parse(body: &Value, s: &db::Sender, st: &St) -> Result<db::NewMsg, ApiError> {
    let stream = text(body, "stream").ok_or_else(|| ApiError::bad("stream fehlt"))?;
    if !s.streams.contains(&stream) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, format!("Dieser Token darf nicht in den Stream {stream} schreiben")));
    }
    if db::stream(&st.db.lock().unwrap(), &stream)?.is_none() {
        return Err(ApiError::new(StatusCode::NOT_FOUND, format!("Stream {stream} gibt es nicht")));
    }
    let title = text(body, "title").ok_or_else(|| ApiError::bad("title fehlt"))?;
    if title.chars().count() > 200 {
        return Err(ApiError::bad("title ist länger als 200 Zeichen"));
    }
    let raw = text(body, "text").unwrap_or_default();
    if raw.len() > 20_000 {
        return Err(ApiError::bad("text ist länger als 20000 Bytes"));
    }
    let link = text(body, "link");
    if let Some(l) = &link {
        if !(l.starts_with("https://") || l.starts_with("http://")) {
            return Err(ApiError::bad("link muss mit http:// oder https:// beginnen"));
        }
    }
    let priority = text(body, "priority").unwrap_or_else(|| "normal".into());
    if !["low", "normal", "high"].contains(&priority.as_str()) {
        return Err(ApiError::bad("priority ist low, normal oder high"));
    }

    let mut actions = Map::new();
    let mut buttons = vec![];
    for b in list(body, "buttons") {
        let (label, danger) = match &b {
            Value::String(l) => match l.strip_suffix('!') {
                Some(l) => (l.trim().to_string(), true),
                None => (l.clone(), false),
            },
            Value::Object(_) => (text(&b, "label").unwrap_or_default(), flag(&b, "danger")),
            _ => (String::new(), false),
        };
        if label.is_empty() || label.chars().count() > 40 {
            return Err(ApiError::bad("Knöpfe brauchen einen Namen mit höchstens 40 Zeichen"));
        }
        buttons.push(json!({ "label": label, "danger": danger }));
    }
    if buttons.len() > 4 {
        return Err(ApiError::bad("höchstens 4 Knöpfe"));
    }
    if !buttons.is_empty() {
        actions.insert("buttons".into(), json!(buttons));
    }
    let options: Vec<String> = list(body, "select").iter().filter_map(|o| o.as_str().map(str::to_string)).collect();
    if options.len() > 50 {
        return Err(ApiError::bad("höchstens 50 Optionen"));
    }
    if !options.is_empty() {
        actions.insert("select".into(), json!({ "options": options, "multiple": flag(body, "multiple") }));
    }
    if flag(body, "input") {
        actions.insert("text".into(), json!(true));
    }
    if actions.contains_key("buttons") && actions.len() > 1 {
        return Err(ApiError::bad("Knöpfe lassen sich nicht mit Auswahl oder Freitext kombinieren"));
    }

    let expires_at = match text(body, "expires_in") {
        Some(e) => Some(db::now() + duration(&e).ok_or_else(|| ApiError::bad("expires_in: z. B. 30s, 15m, 2h, 1d"))?),
        None => None,
    };
    Ok(db::NewMsg { stream, key: text(body, "key"), title, body_html: render_markdown(&raw), body: raw, link, value: text(body, "value"), priority, actions: Value::Object(actions), expires_at })
}

/// Was der Absender von seiner Meldung sieht.
fn view(m: &db::Msg) -> Value {
    json!({ "id": m.id, "status": m.status, "answer": m.answer, "answered_at": m.answered_at, "expires_at": m.expires_at })
}

#[derive(Deserialize)]
pub struct WaitQuery {
    wait: Option<u64>,
}

/// Wartet, bis die Meldung nicht mehr offen ist oder die Wartezeit endet. Der Zustand liegt nur in der
/// Datenbank, ein Neustart des Servers verliert deshalb nichts: der Absender fragt einfach erneut.
async fn wait_for(st: &St, id: &str, sender_id: i64, wait: u64) -> Result<Option<db::Msg>, ApiError> {
    let end = Instant::now() + Duration::from_secs(wait.min(MAX_WAIT));
    loop {
        let notified = st.changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let m = {
            let c = st.db.lock().unwrap();
            db::expire_due(&c)?;
            db::get(&c, id)?
        };
        let Some(m) = m.filter(|m| m.sender_id == sender_id) else { return Ok(None) };
        let now = Instant::now();
        if m.status != "open" || now >= end {
            return Ok(Some(m));
        }
        let mut dur = end - now;
        if let Some(e) = m.expires_at {
            dur = dur.min(Duration::from_secs((e - db::now()).max(0) as u64) + Duration::from_millis(100));
        }
        let _ = tokio::time::timeout(dur, notified).await;
    }
}

pub async fn create(State(st): State<St>, Query(q): Query<WaitQuery>, headers: HeaderMap, raw: Bytes) -> Result<(StatusCode, Json<Value>), ApiError> {
    let s = sender(&st, &headers)?;
    let is_json = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("application/json"));
    let body: Value = if is_json {
        serde_json::from_slice(&raw).map_err(|e| ApiError::bad(format!("JSON nicht lesbar: {e}")))?
    } else {
        let pairs: Vec<(String, String)> = serde_urlencoded::from_bytes(&raw).map_err(|e| ApiError::bad(format!("Formular nicht lesbar: {e}")))?;
        Value::Object(pairs.into_iter().map(|(k, v)| (k, Value::String(v))).collect())
    };
    if !body.is_object() {
        return Err(ApiError::bad("erwartet werden Felder wie stream und title"));
    }
    let new = parse(&body, &s, &st)?;
    let (id, created, stream) = {
        let c = st.db.lock().unwrap();
        let existing = match &new.key {
            Some(k) => db::open_by_key(&c, s.id, k)?,
            None => None,
        };
        match existing {
            Some(id) => {
                db::update_open(&c, &id, &new)?;
                (id, false, None)
            }
            None => (db::insert(&c, s.id, &new)?, true, db::stream(&c, &new.stream)?),
        }
    };
    st.changed.notify_waiters();
    if let Some(stream) = stream.filter(|s| s.push != "aus") {
        let preview: String = new.body.chars().take(160).collect();
        push::notify(st.clone(), id.clone(), new.title.clone(), preview, stream.push == "leise", new.priority.clone());
    }
    let m = if let Some(w) = q.wait.filter(|w| *w > 0) {
        wait_for(&st, &id, s.id, w).await?
    } else {
        let c = st.db.lock().unwrap();
        db::get(&c, &id)?
    }
    .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Meldung nicht gefunden"))?;
    let mut v = view(&m);
    v["url"] = json!(format!("{}/m/{}", st.cfg.base_url, m.id));
    Ok((if created { StatusCode::CREATED } else { StatusCode::OK }, Json(v)))
}

pub async fn read(State(st): State<St>, Path(id): Path<String>, Query(q): Query<WaitQuery>, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    let s = sender(&st, &headers)?;
    // Fremde Meldungen sehen aus wie nicht vorhandene.
    let m = wait_for(&st, &id, s.id, q.wait.unwrap_or(0)).await?.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Meldung nicht gefunden"))?;
    Ok(Json(view(&m)))
}

async fn close(st: St, id: String, headers: HeaderMap, status: &str) -> Result<Json<Value>, ApiError> {
    let s = sender(&st, &headers)?;
    let m = {
        let c = st.db.lock().unwrap();
        db::expire_due(&c)?;
        db::close(&c, &id, s.id, status)?;
        db::get(&c, &id)?.filter(|m| m.sender_id == s.id)
    }
    .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Meldung nicht gefunden"))?;
    st.changed.notify_waiters();
    Ok(Json(view(&m)))
}

pub async fn withdraw(State(st): State<St>, Path(id): Path<String>, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    close(st, id, headers, "withdrawn").await
}
pub async fn resolve(State(st): State<St>, Path(id): Path<String>, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    close(st, id, headers, "resolved").await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_is_sanitized() {
        let html = render_markdown("**fett** <script>alert(1)</script> [x](javascript:alert(1)) <img src=x onerror=alert(1)> [ok](https://example.test)");
        assert!(html.contains("<strong>fett</strong>"));
        assert!(!html.contains("<script") && !html.contains("javascript:") && !html.contains("<img") && !html.contains("onerror"));
        assert!(html.contains("https://example.test"));
    }

    #[test]
    fn durations() {
        assert_eq!(duration("30s"), Some(30));
        assert_eq!(duration("15m"), Some(900));
        assert_eq!(duration("2h"), Some(7200));
        assert_eq!(duration("90"), Some(90));
        assert_eq!(duration("-5m"), None);
        assert_eq!(duration("bald"), None);
    }
}
