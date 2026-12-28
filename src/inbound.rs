//! Konfigurierbarer Webhook-Eingang: übersetzt das feste JSON fremder Dienste in Meldungen.
//! Die Zuordnung liegt als JSON am Absender. Bewusst nur Platzhalter und Regeln, keine Ausdrücke.
use crate::{ApiError, St, db, push, sender_api};
use axum::{
    Json,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const PRESETS: [(&str, &str); 2] = [("iosbackup", include_str!("presets/iosbackup.json")), ("grafana", GRAFANA)];
const GRAFANA: &str = include_str!("presets/grafana.json");
const MAX_CONFIG: usize = 20_000;

// ---------- Vorlagen ----------
/// Text mit Platzhaltern wie `{a.b}`, Ausweichwerten `{a|b|'fest'}` und `{a.*}` für den ersten einfachen Wert.
#[derive(Deserialize, Clone)]
#[serde(try_from = "String")]
struct Template(Vec<Part>);

#[derive(Clone)]
enum Part {
    Text(String),
    Field(Vec<Source>),
}

#[derive(Clone)]
enum Source {
    Fixed(String),
    Path(Vec<String>),
}

fn parse_path(s: &str) -> Result<Vec<String>, String> {
    let path: Vec<String> = s.trim().split('.').map(str::to_string).collect();
    if path.iter().any(|p| p.is_empty() || p.contains(char::is_whitespace)) {
        return Err(format!("Ungültiger Feldpfad: „{s}“"));
    }
    Ok(path)
}

impl TryFrom<String> for Template {
    type Error = String;
    fn try_from(src: String) -> Result<Self, String> {
        let mut parts = vec![];
        let mut rest = src.as_str();
        while let Some(start) = rest.find('{') {
            if start > 0 {
                parts.push(Part::Text(rest[..start].into()));
            }
            let end = rest[start..].find('}').ok_or_else(|| format!("Geschweifte Klammer nicht geschlossen: „{src}“"))? + start;
            let sources = rest[start + 1..end]
                .split('|')
                .map(|s| match s.trim().strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
                    Some(fixed) => Ok(Source::Fixed(fixed.into())),
                    None => parse_path(s).map(Source::Path),
                })
                .collect::<Result<_, _>>()?;
            parts.push(Part::Field(sources));
            rest = &rest[end + 1..];
        }
        if !rest.is_empty() {
            parts.push(Part::Text(rest.into()));
        }
        Ok(Template(parts))
    }
}

fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().into()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn lookup<'a>(v: &'a Value, path: &[String]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, p| match v {
        Value::Object(o) if p == "*" => o.values().find(|v| scalar(v).is_some()),
        Value::Array(a) if p == "*" => a.iter().find(|v| scalar(v).is_some()),
        Value::Object(o) => o.get(p),
        Value::Array(a) => a.get(p.parse::<usize>().ok()?),
        _ => None,
    })
}

/// Objekte werden zu „**name:** `wert` · …“, Listen zu „a, b“.
fn show(v: &Value) -> Option<String> {
    let joined = match v {
        Value::Object(o) => o.iter().filter_map(|(k, v)| Some(format!("**{k}:** `{}`", scalar(v)?))).collect::<Vec<_>>().join(" · "),
        Value::Array(a) => a.iter().filter_map(scalar).collect::<Vec<_>>().join(", "),
        _ => return scalar(v),
    };
    Some(joined).filter(|s| !s.is_empty())
}

impl Template {
    fn render_with(&self, data: &Value, show: impl Fn(&Value) -> Option<String>) -> String {
        let mut out = String::new();
        for part in &self.0 {
            match part {
                Part::Text(t) => out.push_str(t),
                Part::Field(sources) => out.push_str(
                    &sources
                        .iter()
                        .find_map(|s| match s {
                            Source::Fixed(t) => Some(t.clone()),
                            Source::Path(p) => lookup(data, p).and_then(&show),
                        })
                        .unwrap_or_default(),
                ),
            }
        }
        out.trim().to_string()
    }
    fn render(&self, data: &Value) -> String {
        self.render_with(data, show)
    }
    /// Kennwert für die Liste: Kommazahlen auf eine Stelle, höchstens 12 Zeichen.
    fn render_value(&self, data: &Value) -> String {
        let short = |v: &Value| match v.as_f64() {
            Some(f) if (f - f.round()).abs() < 1e-6 => Some(format!("{f:.0}")),
            Some(f) => Some(format!("{f:.1}")),
            None => show(v),
        };
        self.render_with(data, short).chars().take(12).collect()
    }
}

// ---------- Konfiguration ----------
#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Action {
    Send,
    Resolve,
    Ignore,
}

#[derive(Deserialize, Clone, Copy, PartialEq, PartialOrd)]
#[serde(rename_all = "lowercase")]
enum Level {
    Low,
    Normal,
    High,
}
impl Level {
    fn name(self) -> &'static str {
        match self {
            Level::Low => "low",
            Level::Normal => "normal",
            Level::High => "high",
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged, expecting = "priority ist low, normal, high oder {\"from\": …, \"map\": {…}}")]
enum Priority {
    Fixed(Level),
    Mapped(PriorityMap),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PriorityMap {
    from: Template,
    map: BTreeMap<String, Level>,
}
impl Priority {
    fn level(&self, data: &Value) -> Level {
        match self {
            Priority::Fixed(l) => *l,
            Priority::Mapped(m) => pick(&m.map, &m.from.render(data)).copied().unwrap_or(Level::Normal),
        }
    }
}

/// Eintrag ohne Rücksicht auf Groß- und Kleinschreibung, sonst der für `*`.
fn pick<'a, T>(map: &'a BTreeMap<String, T>, name: &str) -> Option<&'a T> {
    map.iter().find(|(k, _)| k.to_lowercase() == name.to_lowercase()).map(|(_, v)| v).or_else(|| map.get("*"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    #[serde(rename = "do")]
    action: Action,
    key: Option<Template>,
    title: Option<Template>,
    text: Option<Template>,
    link: Option<Template>,
    value: Option<Template>,
    priority: Option<Priority>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    items: Option<String>,
    stream: Option<String>,
    key: Option<Template>,
    title: Template,
    text: Option<Template>,
    link: Option<Template>,
    value: Option<Template>,
    priority: Option<Priority>,
    event: Option<Template>,
    #[serde(default)]
    rules: BTreeMap<String, Rule>,
}

impl Mapping {
    /// Liest und prüft die Zuordnung. `streams` sind die erlaubten Streams des Absenders.
    pub fn parse(src: &str, streams: &[String]) -> Result<Self, String> {
        if src.len() > MAX_CONFIG {
            return Err("Webhook-Eingang: Zuordnung ist zu lang".into());
        }
        let m: Mapping = serde_json::from_str(src).map_err(|e| format!("Webhook-Eingang: {e}"))?;
        if let Some(i) = &m.items {
            parse_path(i)?;
        }
        if let Some(s) = m.stream.as_ref().filter(|s| !streams.contains(s)) {
            return Err(format!("Webhook-Eingang: Stream {s} ist für diesen Absender nicht erlaubt"));
        }
        if m.event.is_some() == m.rules.is_empty() {
            return Err("Webhook-Eingang: event und rules gehören zusammen".into());
        }
        if let Some((name, _)) = m.rules.iter().find(|(_, r)| r.action == Action::Resolve && r.key.is_none() && m.key.is_none()) {
            return Err(format!("Webhook-Eingang: Regel {name} braucht einen key, um eine Meldung zu erledigen"));
        }
        Ok(m)
    }
}

// ---------- Annahme ----------
#[derive(Default)]
struct Counts {
    created: usize,
    updated: usize,
    resolved: usize,
    ignored: usize,
}

fn apply(st: &St, s: &db::Sender, m: &Mapping, stream: Option<&str>, data: &Value) -> Result<Counts, ApiError> {
    let stream_name = stream.or(m.stream.as_deref()).or(s.streams.first().map(String::as_str)).ok_or_else(|| ApiError::bad("stream fehlt"))?;
    if !s.streams.iter().any(|x| x == stream_name) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, format!("Dieser Token darf nicht in den Stream {stream_name} schreiben")));
    }
    let items = match &m.items {
        None => std::slice::from_ref(data),
        Some(p) => lookup(data, &parse_path(p).map_err(ApiError::bad)?).and_then(Value::as_array).ok_or_else(|| ApiError::bad(format!("Liste {p} fehlt")))?,
    };

    let mut n = Counts::default();
    let mut to_push = vec![];
    let stream = {
        let c = st.db.lock().unwrap();
        let stream = db::stream(&c, stream_name)?.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, format!("Stream {stream_name} gibt es nicht")))?;
        for item in items {
            let rule = m.event.as_ref().and_then(|e| pick(&m.rules, &e.render(item)));
            // Ohne Regeln wird alles gesendet, mit Regeln nur, was eine Regel trifft.
            let action = match rule {
                Some(r) => r.action,
                None if m.event.is_none() => Action::Send,
                None => Action::Ignore,
            };
            let field = |own: fn(&Rule) -> &Option<Template>, base: &Option<Template>| {
                rule.and_then(|r| own(r).as_ref()).or(base.as_ref()).map(|t| t.render(item)).filter(|v| !v.is_empty())
            };
            if action == Action::Ignore {
                n.ignored += 1;
                continue;
            }
            let key = field(|r| &r.key, &m.key);
            let open = match &key {
                Some(k) => db::open_by_key(&c, s.id, k)?,
                None => None,
            };
            if action == Action::Resolve {
                match open {
                    Some(id) => n.resolved += db::close(&c, &id, s.id, "resolved")?,
                    None => n.ignored += 1,
                }
                continue;
            }

            // Lieber eine Meldung mit Ersatztitel als ein verlorener Alarm.
            let title = rule.and_then(|r| r.title.as_ref()).unwrap_or(&m.title).render(item);
            let title: String = if title.is_empty() { s.name.clone() } else { title.chars().take(200).collect() };
            let mut body = field(|r| &r.text, &m.text).unwrap_or_default();
            while body.len() > 20_000 {
                body.pop();
            }
            let level = rule.and_then(|r| r.priority.as_ref()).or(m.priority.as_ref()).map_or(Level::Normal, |p| p.level(item));
            let msg = db::NewMsg {
                stream: stream_name.into(),
                key,
                title: title.clone(),
                body_html: sender_api::render_markdown(&body),
                body: body.clone(),
                link: field(|r| &r.link, &m.link).filter(|l| l.starts_with("https://") || l.starts_with("http://")),
                value: rule.and_then(|r| r.value.as_ref()).or(m.value.as_ref()).map(|t| t.render_value(item)).filter(|v| !v.is_empty()),
                priority: level.name().into(),
                actions: json!({}),
                expires_at: None,
                webhook: None,
                webhook_secret: None,
                image_mime: None,
            };
            let (id, notify) = match open {
                Some(id) => {
                    // Wird eine offene Meldung dringend, darf das nicht lautlos passieren.
                    let worse = level == Level::High && db::get(&c, &id)?.is_some_and(|o| o.priority != "high");
                    db::update_open(&c, &id, &msg)?;
                    n.updated += 1;
                    (id, worse)
                }
                None => {
                    n.created += 1;
                    (db::insert(&c, s.id, &msg)?, true)
                }
            };
            if notify && stream.push != "aus" {
                to_push.push((id, title, body.chars().take(160).collect::<String>(), msg.priority));
            }
        }
        stream
    };

    if n.created + n.updated + n.resolved > 0 {
        st.changed.notify_waiters();
    }
    for (id, title, preview, priority) in to_push {
        push::notify(st.clone(), id, title, preview, stream.push == "leise", priority);
    }
    Ok(n)
}

fn body_json(raw: &[u8]) -> Result<Value, ApiError> {
    serde_json::from_slice(raw).map_err(|e| ApiError::bad(format!("JSON nicht lesbar: {e}")))
}

fn receive(st: &St, s: &db::Sender, raw: &[u8]) -> Result<Json<Value>, ApiError> {
    let src = db::inbound(&st.db.lock().unwrap(), s.id)?.ok_or_else(|| ApiError::new(StatusCode::CONFLICT, "Für diesen Absender ist kein Webhook-Eingang eingerichtet"))?;
    let m = Mapping::parse(&src, &s.streams).map_err(|e| ApiError::new(StatusCode::CONFLICT, e))?;
    let n = apply(st, s, &m, None, &body_json(raw)?)?;
    Ok(Json(json!({ "created": n.created, "updated": n.updated, "resolved": n.resolved, "ignored": n.ignored })))
}

pub async fn ingest(State(st): State<St>, headers: HeaderMap, raw: Bytes) -> Result<Json<Value>, ApiError> {
    let s = sender_api::authenticate(&st, &headers)?;
    receive(&st, &s, &raw)
}

/// Für Dienste, die keine eigenen Header senden können: Token in der Adresse.
pub async fn ingest_with_token(State(st): State<St>, Path(token): Path<String>, raw: Bytes) -> Result<Json<Value>, ApiError> {
    let s = sender_api::sender_for(&st, &token)?;
    receive(&st, &s, &raw)
}

#[derive(Deserialize)]
pub struct GrafanaQuery {
    stream: Option<String>,
}

/// Bisherige Adresse für Grafana: nutzt immer die mitgelieferte Vorlage, ohne Einrichtung am Absender.
pub async fn grafana(State(st): State<St>, Query(q): Query<GrafanaQuery>, headers: HeaderMap, raw: Bytes) -> Result<Json<Value>, ApiError> {
    let s = sender_api::authenticate(&st, &headers)?;
    let m = Mapping::parse(GRAFANA, &s.streams).map_err(ApiError::bad)?;
    let n = apply(&st, &s, &m, q.stream.as_deref().map(str::trim).filter(|x| !x.is_empty()), &body_json(&raw)?)?;
    Ok(Json(json!({ "created": n.created, "updated": n.updated, "resolved": n.resolved })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(t: &str, data: Value) -> String {
        Template::try_from(t.to_string()).ok().unwrap().render(&data)
    }

    #[test]
    fn templates() {
        let d = json!({ "a": { "b": "x", "leer": " " }, "n": 95.25, "l": ["p", "q"], "böse": "{a.b}" });
        assert_eq!(render("<{a.b}> {n} {l.1}", d.clone()), "<x> 95.25 q");
        assert_eq!(render("{a.leer|fehlt|'Ersatz'}", d.clone()), "Ersatz");
        assert_eq!(render("{fehlt}", d.clone()), "");
        assert_eq!(render("{a}", d.clone()), "**b:** `x`");
        assert_eq!(render("{l}", d.clone()), "p, q");
        assert_eq!(render("{böse}", d.clone()), "{a.b}", "eingesetzte Werte werden nicht erneut ausgewertet");
        let short = Template::try_from("{n}".to_string()).ok().unwrap().render_value(&json!({ "n": 95.27 }));
        assert_eq!(short, "95.3");
    }

    #[test]
    fn mapping_is_checked() {
        let streams = ["server".to_string()];
        let err = |src: &str| Mapping::parse(src, &streams).err().unwrap_or_default();
        for (name, src) in PRESETS {
            assert_eq!(err(src), "", "{name}");
        }
        assert_eq!(err(r#"{"title":"{t}"}"#), "");
        assert!(err("{").contains("Webhook-Eingang"));
        assert!(err(r#"{"title":"{t"}"#).contains("nicht geschlossen"));
        assert!(err(r#"{"title":"t","titel":"x"}"#).contains("titel"));
        assert!(err(r#"{"title":"t","priority":"hoch"}"#).contains("priority ist"));
        assert!(err(r#"{"title":"t","stream":"agents"}"#).contains("nicht erlaubt"));
        assert!(err(r#"{"title":"t","event":"{e}"}"#).contains("gehören zusammen"));
        assert!(err(r#"{"title":"t","event":"{e}","rules":{"ok":{"do":"resolve"}}}"#).contains("braucht einen key"));
    }
}
