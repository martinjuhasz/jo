//! Grafana-Alerting-Adapter: nimmt Grafana-Webhooks an und legt Meldungen an oder löst sie auf.
use crate::{ApiError, St, db, push, sender_api};
use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub struct GrafanaQuery {
    stream: Option<String>,
}

#[derive(Deserialize)]
pub struct GrafanaWebhook {
    #[serde(default)]
    alerts: Vec<GrafanaAlert>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrafanaAlert {
    #[serde(default)]
    status: String,
    #[serde(default)]
    labels: BTreeMap<String, String>,
    #[serde(default)]
    annotations: BTreeMap<String, String>,
    #[serde(default)]
    fingerprint: String,
    #[serde(default)]
    generator_url: String,
    #[serde(default)]
    values: BTreeMap<String, Value>,
}

fn format_value(v: &Value) -> Option<String> {
    match v {
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                if (f - f.round()).abs() < 1e-6 {
                    Some(format!("{}", f.round() as i64))
                } else {
                    Some(format!("{f:.1}"))
                }
            } else {
                Some(n.to_string())
            }
        }
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().chars().take(12).collect()),
        _ => None,
    }
}

pub async fn ingest(State(st): State<St>, Query(q): Query<GrafanaQuery>, headers: HeaderMap, Json(hook): Json<GrafanaWebhook>) -> Result<Json<Value>, ApiError> {
    let s = sender_api::authenticate(&st, &headers)?;
    let stream_name = match q.stream.filter(|x| !x.trim().is_empty()) {
        Some(name) => name.trim().to_string(),
        None => s.streams.first().cloned().ok_or_else(|| ApiError::bad("stream fehlt"))?,
    };
    if !s.streams.contains(&stream_name) {
        return Err(ApiError::new(StatusCode::FORBIDDEN, format!("Dieser Token darf nicht in den Stream {stream_name} schreiben")));
    }
    let stream = db::stream(&st.db.lock().unwrap(), &stream_name)?.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, format!("Stream {stream_name} gibt es nicht")))?;

    let mut created = 0usize;
    let mut updated = 0usize;
    let mut resolved = 0usize;
    let mut to_push: Vec<(String, String, String, String)> = vec![];

    {
        let c = st.db.lock().unwrap();
        for alert in hook.alerts {
            let alertname = alert.labels.get("alertname").cloned().unwrap_or_else(|| "Grafana-Alarm".into());
            let key = if !alert.fingerprint.is_empty() {
                format!("grafana:{}", alert.fingerprint)
            } else {
                format!("grafana:{alertname}")
            };

            if alert.status.eq_ignore_ascii_case("resolved") {
                if let Some(id) = db::open_by_key(&c, s.id, &key)? {
                    if db::close(&c, &id, s.id, "resolved")? > 0 {
                        resolved += 1;
                    }
                }
                continue;
            }

            let title: String = alert
                .annotations
                .get("summary")
                .filter(|x| !x.trim().is_empty())
                .cloned()
                .unwrap_or(alertname)
                .chars()
                .take(200)
                .collect();

            let mut parts = vec![];
            if let Some(desc) = alert.annotations.get("description").filter(|x| !x.trim().is_empty()) {
                parts.push(desc.trim().to_string());
            }
            let extra_labels: Vec<String> = alert
                .labels
                .iter()
                .filter(|(k, _)| !matches!(k.as_str(), "alertname" | "grafana_folder"))
                .map(|(k, v)| format!("**{k}:** `{v}`"))
                .collect();
            if !extra_labels.is_empty() {
                parts.push(extra_labels.join(" · "));
            }
            let body = parts.join("\n\n");
            let body_html = sender_api::render_markdown(&body);

            let link = if alert.generator_url.starts_with("https://") || alert.generator_url.starts_with("http://") {
                Some(alert.generator_url)
            } else {
                None
            };

            let severity = alert.labels.get("severity").map(|s| s.to_ascii_lowercase());
            let priority = match severity.as_deref() {
                Some("critical" | "error" | "page") => "high",
                Some("info" | "low") => "low",
                _ => "normal",
            }
            .to_string();

            let value = alert.values.values().find_map(format_value).or_else(|| severity.map(|s| s.chars().take(12).collect()));

            let msg = db::NewMsg {
                stream: stream_name.clone(),
                key: Some(key.clone()),
                title: title.clone(),
                body: body.clone(),
                body_html,
                link,
                value,
                priority: priority.clone(),
                actions: json!({}),
                expires_at: None,
                webhook: None,
                webhook_secret: None,
                image_mime: None,
            };

            match db::open_by_key(&c, s.id, &key)? {
                Some(id) => {
                    db::update_open(&c, &id, &msg)?;
                    updated += 1;
                }
                None => {
                    let id = db::insert(&c, s.id, &msg)?;
                    created += 1;
                    if stream.push != "aus" {
                        let preview: String = body.chars().take(160).collect();
                        to_push.push((id, title, preview, priority));
                    }
                }
            }
        }
    }

    if created + updated + resolved > 0 {
        st.changed.notify_waiters();
    }
    for (id, title, preview, priority) in to_push {
        push::notify(st.clone(), id, title, preview, stream.push == "leise", priority);
    }

    Ok(Json(json!({ "created": created, "updated": updated, "resolved": resolved })))
}
