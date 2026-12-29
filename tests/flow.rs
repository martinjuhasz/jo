//! End-to-end tests against a real server on a free port.
use jo::{AppState, Config, St, db};
use serde_json::{Value, json};
use std::{path::PathBuf, time::Duration};

struct Srv {
    base: String,
    st: St,
    task: tokio::task::JoinHandle<()>,
    cookie: String,
}

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("jo-test-{name}-{}", db::random_id(6)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

async fn start(dir: &std::path::Path) -> Srv {
    let st = AppState::new(Config { data_dir: dir.to_path_buf(), base_url: "http://jo.test".into(), oidc_issuer: None, oidc_client_id: None, dev_login: false }).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    jo::spawn_expiry(st.clone());
    let app = jo::router(st.clone());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let cookie = format!("jo_session={}", db::create_session(&st.db.lock().unwrap()).unwrap());
    Srv { base, st, task, cookie }
}

fn sender(s: &Srv, name: &str, streams: &[&str]) -> String {
    sender_with_hooks(s, name, streams, &[])
}

fn sender_with_hooks(s: &Srv, name: &str, streams: &[&str], hooks: &[&str]) -> String {
    let streams: Vec<String> = streams.iter().map(|s| s.to_string()).collect();
    let hooks: Vec<String> = hooks.iter().map(|h| h.to_string()).collect();
    db::create_sender(&s.st.db.lock().unwrap(), name, &streams, &hooks).unwrap().1
}

fn http() -> reqwest::Client {
    reqwest::Client::new()
}

async fn post(s: &Srv, token: &str, form: &[(&str, &str)], query: &str) -> (u16, Value) {
    let r = http().post(format!("{}/api/v1/messages{query}", s.base)).bearer_auth(token).form(form).send().await.unwrap();
    (r.status().as_u16(), r.json().await.unwrap())
}

async fn read(s: &Srv, token: &str, id: &str, query: &str) -> (u16, Value) {
    let r = http().get(format!("{}/api/v1/messages/{id}{query}", s.base)).bearer_auth(token).send().await.unwrap();
    (r.status().as_u16(), r.json().await.unwrap())
}

async fn answer(s: &Srv, id: &str, body: Value) -> (u16, Value) {
    let r = http().post(format!("{}/api/app/messages/{id}/answer", s.base)).header("cookie", &s.cookie).header("x-jo", "1").json(&body).send().await.unwrap();
    (r.status().as_u16(), r.json().await.unwrap())
}

#[tokio::test]
async fn waiting_call_gets_the_answer() {
    let s = start(&temp_dir("wait")).await;
    let token = sender(&s, "agent", &["agents"]);
    let (base, t) = (s.base.clone(), token.clone());
    let waiting = tokio::spawn(async move {
        let r = http().post(format!("{base}/api/v1/messages?wait=10")).bearer_auth(t).form(&[("stream", "agents"), ("title", "Restart?"), ("buttons", "Yes!,No")]).send().await.unwrap();
        (r.status().as_u16(), r.json::<Value>().await.unwrap())
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let inbox: Value = http().get(format!("{}/api/app/state", s.base)).header("cookie", &s.cookie).send().await.unwrap().json().await.unwrap();
    let m = &inbox["messages"][0];
    assert_eq!(m["title"], "Restart?");
    assert_eq!(m["actions"]["buttons"], json!([{ "label": "Yes", "danger": true }, { "label": "No", "danger": false }]));
    let id = m["id"].as_str().unwrap();

    let started = std::time::Instant::now();
    let (code, _) = answer(&s, id, json!({ "answer_id": "a1", "action": "Yes" })).await;
    assert_eq!(code, 200);
    let (code, body) = waiting.await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(2), "the waiting request should return immediately");
    assert_eq!(code, 201);
    assert_eq!(body["status"], "answered");
    assert_eq!(body["answer"], json!({ "action": "Yes", "selected": [], "text": null }));
    assert_eq!(body["url"], format!("http://jo.test/m/{id}"));
}

#[tokio::test]
async fn exactly_one_answer_counts() {
    let s = start(&temp_dir("double")).await;
    let token = sender(&s, "agent", &["agents"]);
    for round in 0..20 {
        let (_, m) = post(&s, &token, &[("stream", "agents"), ("title", "Question"), ("buttons", "Yes,No")], "").await;
        let id = m["id"].as_str().unwrap();
        // Two devices answer at the same time, differently.
        let (a, b) = tokio::join!(answer(&s, id, json!({ "answer_id": "device-a", "action": "Yes" })), answer(&s, id, json!({ "answer_id": "device-b", "action": "No" })));
        let mut codes = [a.0, b.0];
        codes.sort();
        assert_eq!(codes, [200, 409], "round {round}");
        let winner = if a.0 == 200 { "Yes" } else { "No" };
        let loser = if a.0 == 200 { &b.1 } else { &a.1 };
        assert_eq!(loser["message"]["answer"]["action"], winner, "the loser learns the valid answer");
        let (_, state) = read(&s, &token, id, "").await;
        assert_eq!(state["answer"]["action"], winner);
        // Double tap: the same answer_id again is the same answer, not an error.
        let winner_id = if a.0 == 200 { "device-a" } else { "device-b" };
        let (code, again) = answer(&s, id, json!({ "answer_id": winner_id, "action": winner })).await;
        assert_eq!(code, 200);
        assert_eq!(again["answer"]["action"], winner);
    }
}

#[tokio::test]
async fn expired_is_never_consent() {
    let s = start(&temp_dir("expiry")).await;
    let token = sender(&s, "agent", &["agents"]);
    let (_, m) = post(&s, &token, &[("stream", "agents"), ("title", "Delete?"), ("buttons", "Yes!,No"), ("expires_in", "1s")], "").await;
    let id = m["id"].as_str().unwrap();
    let started = std::time::Instant::now();
    let (_, state) = read(&s, &token, id, "?wait=20").await;
    assert_eq!(state["status"], "expired");
    assert!(state["answer"].is_null());
    assert!(started.elapsed() < Duration::from_secs(5), "waiting ends at the deadline, not after 20 s");
    let (code, body) = answer(&s, id, json!({ "answer_id": "too-late", "action": "Yes" })).await;
    assert_eq!(code, 410);
    assert_eq!(body["message"]["status"], "expired");
    let (_, state) = read(&s, &token, id, "").await;
    assert_eq!(state["status"], "expired");
    assert!(state["answer"].is_null());
    let inbox: Value = http().get(format!("{}/api/app/state", s.base)).header("cookie", &s.cookie).send().await.unwrap().json().await.unwrap();
    assert_eq!(inbox["messages"], json!([]));
}

#[tokio::test]
async fn restart_while_waiting_loses_nothing() {
    let dir = temp_dir("restart");
    let a = start(&dir).await;
    let token = sender(&a, "agent", &["agents"]);
    let (_, m) = post(&a, &token, &[("stream", "agents"), ("title", "Continue?"), ("buttons", "Yes,No")], "").await;
    let id = m["id"].as_str().unwrap().to_string();
    // The sender waits, then the server goes away.
    let waiting = http().get(format!("{}/api/v1/messages/{id}?wait=60", a.base)).bearer_auth(&token).timeout(Duration::from_millis(600)).send().await;
    assert!(waiting.is_err(), "the request is still waiting when the server stops");
    a.task.abort();
    drop(a);

    let b = start(&dir).await;
    let (code, state) = read(&b, &token, &id, "").await;
    assert_eq!((code, state["status"].as_str()), (200, Some("open")), "message and token survive the restart");
    let (base, t, i) = (b.base.clone(), token.clone(), id.clone());
    let again = tokio::spawn(async move { http().get(format!("{base}/api/v1/messages/{i}?wait=20")).bearer_auth(t).send().await.unwrap().json::<Value>().await.unwrap() });
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(answer(&b, &id, json!({ "answer_id": "x", "action": "No" })).await.0, 200);
    let state = tokio::time::timeout(Duration::from_secs(3), again).await.unwrap().unwrap();
    assert_eq!(state["answer"]["action"], "No");
}

#[tokio::test]
async fn tokens_are_limited() {
    let s = start(&temp_dir("tokens")).await;
    let agent = sender(&s, "agent", &["agents"]);
    let grafana = sender(&s, "grafana", &["server"]);

    assert_eq!(post(&s, "jo_doesnotexist", &[("stream", "agents"), ("title", "x")], "").await.0, 401);
    assert_eq!(post(&s, &agent, &[("stream", "server"), ("title", "x")], "").await.0, 403, "write only to allowed streams");
    let (code, mine) = post(&s, &agent, &[("stream", "agents"), ("title", "mine")], "").await;
    assert_eq!(code, 201);
    let id = mine["id"].as_str().unwrap();

    assert_eq!(read(&s, &grafana, id, "").await.0, 404, "other senders' messages are invisible");
    let del = http().delete(format!("{}/api/v1/messages/{id}", s.base)).bearer_auth(&grafana).send().await.unwrap();
    assert_eq!(del.status().as_u16(), 404);
    let res = http().post(format!("{}/api/v1/messages/{id}/resolve", s.base)).bearer_auth(&grafana).send().await.unwrap();
    assert_eq!(res.status().as_u16(), 404);
    assert_eq!(read(&s, &agent, id, "").await.1["status"], "open", "other tokens change nothing");

    // A sender token does not open the web app, and nothing works there without a session.
    let app = http().get(format!("{}/api/app/state", s.base)).bearer_auth(&agent).send().await.unwrap();
    assert_eq!(app.status().as_u16(), 401);
    let no_header = http().post(format!("{}/api/app/messages/{id}/answer", s.base)).header("cookie", &s.cookie).json(&json!({ "answer_id": "a" })).send().await.unwrap();
    assert_eq!(no_header.status().as_u16(), 403);

    db::revoke_sender(&s.st.db.lock().unwrap(), "agent").unwrap();
    assert_eq!(read(&s, &agent, id, "").await.0, 401, "revocation takes effect immediately");
    assert_eq!(post(&s, &agent, &[("stream", "agents"), ("title", "x")], "").await.0, 401);
}

#[tokio::test]
async fn answers_must_match_the_offer() {
    let s = start(&temp_dir("offer")).await;
    let token = sender(&s, "node-red", &["cameras"]);
    let (_, m) = post(&s, &token, &[("stream", "cameras"), ("title", "Who was at the door?"), ("select", "Mia,Ole,A stranger"), ("multiple", "1"), ("input", "1")], "").await;
    let id = m["id"].as_str().unwrap();
    assert_eq!(answer(&s, id, json!({ "answer_id": "1", "selected": ["Nobody"] })).await.0, 400);
    assert_eq!(answer(&s, id, json!({ "answer_id": "2" })).await.0, 400, "empty answer");
    let (code, _) = answer(&s, id, json!({ "answer_id": "3", "selected": ["Mia", "Ole"], "text": " Left a parcel " })).await;
    assert_eq!(code, 200);
    assert_eq!(read(&s, &token, id, "").await.1["answer"], json!({ "action": null, "selected": ["Mia", "Ole"], "text": "Left a parcel" }));

    let (_, single) = post(&s, &token, &[("stream", "cameras"), ("title", "When?"), ("select", "Today,Tomorrow")], "").await;
    let sid = single["id"].as_str().unwrap();
    assert_eq!(answer(&s, sid, json!({ "answer_id": "4", "selected": ["Today", "Tomorrow"] })).await.0, 400);
    assert_eq!(answer(&s, sid, json!({ "answer_id": "5", "selected": ["Today"], "text": "x" })).await.0, 400);

    let (_, b) = post(&s, &token, &[("stream", "cameras"), ("title", "Ok?"), ("buttons", "Yes,No")], "").await;
    assert_eq!(answer(&s, b["id"].as_str().unwrap(), json!({ "answer_id": "6", "action": "Maybe" })).await.0, 400);

    let (_, info) = post(&s, &token, &[("stream", "cameras"), ("title", "Just FYI")], "").await;
    let (code, read_it) = answer(&s, info["id"].as_str().unwrap(), json!({ "answer_id": "7" })).await;
    assert_eq!((code, read_it["answer"]["action"].as_str()), (200, Some("read")));
}

#[tokio::test]
async fn same_key_updates_instead_of_duplicating() {
    let s = start(&temp_dir("key")).await;
    let token = sender(&s, "grafana", &["server"]);
    let (c1, first) = post(&s, &token, &[("stream", "server"), ("title", "Plex is not responding"), ("key", "plex-down")], "").await;
    let (c2, second) = post(&s, &token, &[("stream", "server"), ("title", "Plex is not responding (for 5 min)"), ("key", "plex-down")], "").await;
    assert_eq!((c1, c2), (201, 200));
    assert_eq!(first["id"], second["id"]);
    let id = first["id"].as_str().unwrap();
    let res: Value = http().post(format!("{}/api/v1/messages/{id}/resolve", s.base)).bearer_auth(&token).send().await.unwrap().json().await.unwrap();
    assert_eq!(res["status"], "resolved");
    let (c3, third) = post(&s, &token, &[("stream", "server"), ("title", "Plex is not responding"), ("key", "plex-down")], "").await;
    assert_eq!(c3, 201);
    assert_ne!(third["id"], first["id"]);
    let (code, _) = answer(&s, id, json!({ "answer_id": "late" })).await;
    assert_eq!(code, 409, "a resolved message can no longer be answered");
}

#[tokio::test]
async fn patch_updates_open_message_only() {
    let s = start(&temp_dir("patch")).await;
    let agent = sender(&s, "agent", &["agents"]);
    let other = sender(&s, "grafana", &["server"]);

    let (c, m) = post(&s, &agent, &[("stream", "agents"), ("title", "Build running"), ("value", "10 %")], "").await;
    assert_eq!(c, 201);
    let id = m["id"].as_str().unwrap();

    // Another sender gets 404.
    let foreign = http().patch(format!("{}/api/v1/messages/{id}", s.base)).bearer_auth(&other).json(&json!({ "title": "Hack" })).send().await.unwrap();
    assert_eq!(foreign.status().as_u16(), 404);

    // The owning sender changes title and value.
    let patched = http()
        .patch(format!("{}/api/v1/messages/{id}", s.base))
        .bearer_auth(&agent)
        .json(&json!({ "title": "Build running (step 2)", "value": "60 %", "text": "**Almost done**" }))
        .send()
        .await
        .unwrap();
    assert_eq!(patched.status().as_u16(), 200);

    let msg: Value = http().get(format!("{}/api/app/messages/{id}", s.base)).header("cookie", &s.cookie).send().await.unwrap().json().await.unwrap();
    assert_eq!(msg["title"], "Build running (step 2)");
    assert_eq!(msg["value"], "60 %");
    assert!(msg["body_html"].as_str().unwrap().contains("<strong>Almost done</strong>"));

    // After the answer, PATCH returns 409.
    assert_eq!(answer(&s, id, json!({ "answer_id": "done1" })).await.0, 200);
    let closed = http().patch(format!("{}/api/v1/messages/{id}", s.base)).bearer_auth(&agent).json(&json!({ "title": "Too late" })).send().await.unwrap();
    assert_eq!(closed.status().as_u16(), 409);
}

#[tokio::test]
async fn history_lists_closed_messages_with_filters() {
    let s = start(&temp_dir("history")).await;
    let agent = sender(&s, "agent", &["agents", "server"]);

    let (_, m1) = post(&s, &agent, &[("stream", "agents"), ("title", "Open")], "").await;
    let (_, m2) = post(&s, &agent, &[("stream", "agents"), ("title", "Answered"), ("buttons", "Yes,No")], "").await;
    let (_, m3) = post(&s, &agent, &[("stream", "server"), ("title", "Resolved")], "").await;

    assert_eq!(answer(&s, m2["id"].as_str().unwrap(), json!({ "answer_id": "h1", "action": "Yes" })).await.0, 200);
    http().post(format!("{}/api/v1/messages/{}/resolve", s.base, m3["id"].as_str().unwrap())).bearer_auth(&agent).send().await.unwrap();

    let all: Value = http().get(format!("{}/api/app/history", s.base)).header("cookie", &s.cookie).send().await.unwrap().json().await.unwrap();
    let ids: Vec<&str> = all["messages"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap()).collect();
    assert!(!ids.contains(&m1["id"].as_str().unwrap()), "open messages do not belong in the history");
    assert!(ids.contains(&m2["id"].as_str().unwrap()));
    assert!(ids.contains(&m3["id"].as_str().unwrap()));

    let only_server: Value = http().get(format!("{}/api/app/history?stream=server&status=resolved", s.base)).header("cookie", &s.cookie).send().await.unwrap().json().await.unwrap();
    assert_eq!(only_server["messages"].as_array().unwrap().len(), 1);
    assert_eq!(only_server["messages"][0]["id"], m3["id"]);
}

#[tokio::test]
async fn webhook_delivers_signed_answer_and_rejects_unapproved_url() {
    let s = start(&temp_dir("webhook")).await;

    // Local receiver for the webhook callback.
    let (tx, mut rx) = tokio::sync::mpsc::channel::<(String, String, Vec<u8>)>(4);
    let hook_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hook_base = format!("http://{}", hook_listener.local_addr().unwrap());
    let hook_app = axum::Router::new().route(
        "/cb",
        axum::routing::post(move |headers: axum::http::HeaderMap, body: axum::body::Bytes| {
            let tx = tx.clone();
            async move {
                let ev = headers.get("x-jo-event").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                let sig = headers.get("x-jo-signature").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                let _ = tx.send((ev, sig, body.to_vec())).await;
                axum::http::StatusCode::OK
            }
        }),
    );
    let _hook_task = tokio::spawn(async move { axum::serve(hook_listener, hook_app).await.unwrap() });

    let prefix = format!("{hook_base}/");
    let token = sender_with_hooks(&s, "nodered", &["agents"], &[&prefix]);

    // A URL that is not allowed is rejected.
    let (bad, _) = post(&s, &token, &[("stream", "agents"), ("title", "No"), ("webhook", "https://evil.example/cb")], "").await;
    assert_eq!(bad, 403);

    // Allowed URL + secret.
    let cb_url = format!("{hook_base}/cb");
    let (code, m) = post(
        &s,
        &token,
        &[("stream", "agents"), ("title", "Start?"), ("buttons", "Yes,No"), ("webhook", &cb_url), ("webhook_secret", "secret")],
        "",
    )
    .await;
    assert_eq!(code, 201);
    let id = m["id"].as_str().unwrap();

    assert_eq!(answer(&s, id, json!({ "answer_id": "wh1", "action": "Yes" })).await.0, 200);
    let (ev, sig, body) = tokio::time::timeout(Duration::from_secs(3), rx.recv()).await.unwrap().unwrap();
    assert_eq!(ev, "answered");
    let expected_sig = format!("sha256={}", hex::encode(jo::webhook::hmac_sha256(b"secret", &body)));
    assert_eq!(sig, expected_sig);
    let parsed: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(parsed["id"], id);
    assert_eq!(parsed["answer"]["action"], "Yes");

    // A repeated tap with the same answer_id fires no second webhook.
    assert_eq!(answer(&s, id, json!({ "answer_id": "wh1", "action": "Yes" })).await.0, 200);
    assert!(tokio::time::timeout(Duration::from_millis(300), rx.recv()).await.is_err());
}

#[tokio::test]
async fn image_upload_and_authenticated_serving() {
    let s = start(&temp_dir("image")).await;
    let token = sender(&s, "cam", &["cameras"]);
    let (_, m) = post(&s, &token, &[("stream", "cameras"), ("title", "At the door")], "").await;
    let id = m["id"].as_str().unwrap();
    assert_eq!(m["has_image"], false);

    // Invalid bytes are rejected.
    let bad = http().put(format!("{}/api/v1/messages/{id}/image", s.base)).bearer_auth(&token).body(b"not an image".to_vec()).send().await.unwrap();
    assert_eq!(bad.status().as_u16(), 400);

    // Minimal PNG magic bytes.
    let png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];
    let ok = http().put(format!("{}/api/v1/messages/{id}/image", s.base)).bearer_auth(&token).body(png.clone()).send().await.unwrap();
    assert_eq!(ok.status().as_u16(), 204);

    // No access to the image without a session.
    let unauth = http().get(format!("{}/api/app/messages/{id}/image", s.base)).send().await.unwrap();
    assert_eq!(unauth.status().as_u16(), 401);

    // With a session the image is served with the matching Content-Type.
    let img = http().get(format!("{}/api/app/messages/{id}/image", s.base)).header("cookie", &s.cookie).send().await.unwrap();
    assert_eq!(img.status().as_u16(), 200);
    assert_eq!(img.headers().get("content-type").unwrap(), "image/png");
    assert_eq!(img.bytes().await.unwrap().as_ref(), png.as_slice());
}

#[tokio::test]
async fn grafana_adapter_creates_updates_and_resolves() {
    let s = start(&temp_dir("grafana")).await;
    let token = sender(&s, "grafana", &["server"]);

    let firing = json!({
        "alerts": [{
            "status": "firing",
            "fingerprint": "abc123",
            "labels": { "alertname": "DiskFull", "severity": "critical", "instance": "winston" },
            "annotations": { "summary": "Cache almost full", "description": "Only 5 % left." },
            "generatorURL": "https://grafana.example.com/alerting/list",
            "values": { "A": 95.2 }
        }]
    });
    let r1: Value = http().post(format!("{}/api/v1/grafana?stream=server", s.base)).bearer_auth(&token).json(&firing).send().await.unwrap().json().await.unwrap();
    assert_eq!(r1, json!({ "created": 1, "updated": 0, "resolved": 0 }));

    // The same fingerprint updates instead of duplicating.
    let r2: Value = http().post(format!("{}/api/v1/grafana?stream=server", s.base)).bearer_auth(&token).json(&firing).send().await.unwrap().json().await.unwrap();
    assert_eq!(r2, json!({ "created": 0, "updated": 1, "resolved": 0 }));

    let inbox: Value = http().get(format!("{}/api/app/state", s.base)).header("cookie", &s.cookie).send().await.unwrap().json().await.unwrap();
    assert_eq!(inbox["messages"].as_array().unwrap().len(), 1);
    assert_eq!(inbox["messages"][0]["title"], "Cache almost full");
    assert_eq!(inbox["messages"][0]["priority"], "high");
    assert_eq!(inbox["messages"][0]["value"], "95.2");

    // Resolved closes the open message automatically.
    let resolved = json!({
        "alerts": [{ "status": "resolved", "fingerprint": "abc123", "labels": { "alertname": "DiskFull" } }]
    });
    let r3: Value = http().post(format!("{}/api/v1/grafana?stream=server", s.base)).bearer_auth(&token).json(&resolved).send().await.unwrap().json().await.unwrap();
    assert_eq!(r3, json!({ "created": 0, "updated": 0, "resolved": 1 }));

    let inbox2: Value = http().get(format!("{}/api/app/state", s.base)).header("cookie", &s.cookie).send().await.unwrap().json().await.unwrap();
    assert_eq!(inbox2["messages"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn manage_streams_and_senders_via_app_api() {
    let s = start(&temp_dir("manage")).await;

    // Create and change a stream.
    let st_res = http()
        .post(format!("{}/api/app/streams", s.base))
        .header("cookie", &s.cookie)
        .header("x-jo", "1")
        .json(&json!({ "id": "smarthome", "name": "Smart Home", "push": "silent", "color": "#a3e635" }))
        .send()
        .await
        .unwrap();
    assert_eq!(st_res.status().as_u16(), 201);

    let upd = http()
        .patch(format!("{}/api/app/streams/smarthome", s.base))
        .header("cookie", &s.cookie)
        .header("x-jo", "1")
        .json(&json!({ "push": "loud" }))
        .send()
        .await
        .unwrap();
    assert_eq!(upd.status().as_u16(), 200);
    assert_eq!(upd.json::<Value>().await.unwrap()["push"], "loud");

    // Create a sender through the app API and send with its token.
    let snd = http()
        .post(format!("{}/api/app/senders", s.base))
        .header("cookie", &s.cookie)
        .header("x-jo", "1")
        .json(&json!({ "name": "ha", "streams": ["smarthome"], "hooks": ["http://home-assistant:8123/"] }))
        .send()
        .await
        .unwrap();
    assert_eq!(snd.status().as_u16(), 201);
    let snd_body: Value = snd.json().await.unwrap();
    let tok = snd_body["token"].as_str().unwrap().to_string();
    let sid = snd_body["sender"]["id"].as_i64().unwrap();

    let (code, _) = post(&s, &tok, &[("stream", "smarthome"), ("title", "Window open")], "").await;
    assert_eq!(code, 201);

    // A stream that still has messages must not be deleted.
    let del_busy = http().delete(format!("{}/api/app/streams/smarthome", s.base)).header("cookie", &s.cookie).header("x-jo", "1").send().await.unwrap();
    assert_eq!(del_busy.status().as_u16(), 409);

    // Revoke the sender -> the token stops working immediately.
    let rev = http().post(format!("{}/api/app/senders/{sid}/revoke", s.base)).header("cookie", &s.cookie).header("x-jo", "1").send().await.unwrap();
    assert_eq!(rev.status().as_u16(), 204);
    assert_eq!(post(&s, &tok, &[("stream", "smarthome"), ("title", "One more")], "").await.0, 401);
}

#[tokio::test]
async fn manage_push_devices_rename_and_delete() {
    let s = start(&temp_dir("devices")).await;
    let ep = "https://web.push.apple.com/test-endpoint-1";

    // Subscribe with the default label.
    let sub = http()
        .post(format!("{}/api/app/push/subscribe", s.base))
        .header("cookie", &s.cookie)
        .header("x-jo", "1")
        .json(&json!({ "endpoint": ep, "keys": { "p256dh": "k1", "auth": "a1" }, "label": "iPhone" }))
        .send()
        .await
        .unwrap();
    assert_eq!(sub.status().as_u16(), 204);

    // Rename.
    let ren = http()
        .patch(format!("{}/api/app/push/devices", s.base))
        .header("cookie", &s.cookie)
        .header("x-jo", "1")
        .json(&json!({ "endpoint": ep, "label": "My iPhone" }))
        .send()
        .await
        .unwrap();
    assert_eq!(ren.status().as_u16(), 200);
    let body: Value = ren.json().await.unwrap();
    assert_eq!(body["devices"][0]["label"], "My iPhone");

    // Another syncPush must not overwrite the user's own name.
    let resub = http()
        .post(format!("{}/api/app/push/subscribe", s.base))
        .header("cookie", &s.cookie)
        .header("x-jo", "1")
        .json(&json!({ "endpoint": ep, "keys": { "p256dh": "k2", "auth": "a2" }, "label": "iPhone" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resub.status().as_u16(), 204);
    let state: Value = http().get(format!("{}/api/app/state", s.base)).header("cookie", &s.cookie).send().await.unwrap().json().await.unwrap();
    assert_eq!(state["devices"][0]["label"], "My iPhone");

    // Deleting removes the device.
    let del = http()
        .delete(format!("{}/api/app/push/devices", s.base))
        .header("cookie", &s.cookie)
        .header("x-jo", "1")
        .json(&json!({ "endpoint": ep }))
        .send()
        .await
        .unwrap();
    assert_eq!(del.status().as_u16(), 200);
    assert_eq!(del.json::<Value>().await.unwrap()["devices"], json!([]));

    // Unknown device -> 404.
    let miss = http()
        .delete(format!("{}/api/app/push/devices", s.base))
        .header("cookie", &s.cookie)
        .header("x-jo", "1")
        .json(&json!({ "endpoint": ep }))
        .send()
        .await
        .unwrap();
    assert_eq!(miss.status().as_u16(), 404);
}

async fn hook(s: &Srv, token: &str, body: &Value) -> (u16, Value) {
    let r = http().post(format!("{}/api/v1/hooks/{token}", s.base)).json(body).send().await.unwrap();
    (r.status().as_u16(), r.json().await.unwrap())
}

async fn app(s: &Srv, method: reqwest::Method, path: &str, body: Value) -> (u16, Value) {
    let r = http().request(method, format!("{}/api/app/{path}", s.base)).header("cookie", &s.cookie).header("x-jo", "1").json(&body).send().await.unwrap();
    (r.status().as_u16(), r.json().await.unwrap())
}

async fn preset(s: &Srv, name: &str) -> String {
    let (_, list) = app(s, reqwest::Method::GET, "presets", json!({})).await;
    list.as_array().unwrap().iter().find(|p| p["name"] == name).unwrap()["mapping"].as_str().unwrap().to_string()
}

async fn inbox(s: &Srv) -> Vec<Value> {
    app(s, reqwest::Method::GET, "state", json!({})).await.1["messages"].as_array().unwrap().clone()
}

#[tokio::test]
async fn inbound_iosbackup_reports_failure_and_resolves_on_success() {
    use reqwest::Method;
    let s = start(&temp_dir("iosbackup")).await;
    let mapping = preset(&s, "iosbackup").await;
    let (code, made) = app(&s, Method::POST, "senders", json!({ "name": "iosbackup", "streams": ["backups"], "inbound": mapping })).await;
    assert_eq!(code, 201);
    let token = made["token"].as_str().unwrap();
    let event = |kind: &str, device: &str| json!({ "type": kind, "level": "error", "title": format!("Event {kind}"), "content": "no space", "device_name": "Test", "device_udid": device, "timestamp": "2026-10-06T12:34:56+08:00" });

    assert_eq!(hook(&s, token, &event("backup_start", "A")).await, (200, json!({ "created": 0, "updated": 0, "resolved": 0, "ignored": 1 })));
    assert_eq!(hook(&s, token, &event("backup_failed", "A")).await.1["created"], 1);
    assert_eq!(hook(&s, token, &event("backup_failed", "A")).await.1["updated"], 1);
    assert_eq!(hook(&s, token, &event("backup_failed", "B")).await.1["created"], 1);
    assert_eq!(hook(&s, token, &event("backup_success", "A")).await.1["resolved"], 1);
    let open = inbox(&s).await;
    assert_eq!(open.len(), 1, "only device B is still open");
    assert_eq!((&open[0]["title"], &open[0]["body"], &open[0]["priority"], &open[0]["stream"]), (&json!("Event backup_failed"), &json!("no space"), &json!("high"), &json!("backups")));

    // A token in the header works too; wrong or revoked tokens do not.
    let r = http().post(format!("{}/api/v1/hooks", s.base)).bearer_auth(token).json(&event("backup_success", "B")).send().await.unwrap();
    assert_eq!(r.json::<Value>().await.unwrap()["resolved"], 1);
    assert_eq!(hook(&s, "jo_doesnotexist", &event("backup_failed", "A")).await.0, 401);
    db::revoke_sender(&s.st.db.lock().unwrap(), "iosbackup").unwrap();
    assert_eq!(hook(&s, token, &event("backup_failed", "A")).await.0, 401);
}

#[tokio::test]
async fn inbound_grafana_mapping_handles_several_alerts() {
    use reqwest::Method;
    let s = start(&temp_dir("inbound-grafana")).await;
    let mapping = preset(&s, "grafana").await;
    let (_, made) = app(&s, Method::POST, "senders", json!({ "name": "grafana", "streams": ["server"], "inbound": mapping })).await;
    let token = made["token"].as_str().unwrap();
    let alert = |fp: &str, status: &str, severity: &str| json!({ "status": status, "fingerprint": fp, "labels": { "alertname": "DiskFull", "severity": severity }, "annotations": { "description": "Almost full" }, "generatorURL": "javascript:alert(1)", "values": null });

    let (_, r) = hook(&s, token, &json!({ "alerts": [alert("a", "firing", "warning"), alert("b", "firing", "CRITICAL")] })).await;
    assert_eq!(r["created"], 2);
    let open = inbox(&s).await;
    let a = open.iter().find(|m| m["key"] == "grafana:a").unwrap();
    assert_eq!((&a["title"], &a["priority"], &a["value"], &a["link"]), (&json!("DiskFull"), &json!("normal"), &json!("warning"), &Value::Null));
    assert_eq!(a["body"], "Almost full\n\n**alertname:** `DiskFull` · **severity:** `warning`");
    assert_eq!(open.iter().find(|m| m["key"] == "grafana:b").unwrap()["priority"], "high");

    let (_, r) = hook(&s, token, &json!({ "alerts": [alert("a", "resolved", "warning"), alert("b", "firing", "critical")] })).await;
    assert_eq!((&r["resolved"], &r["updated"]), (&json!(1), &json!(1)));
    assert_eq!(hook(&s, token, &json!({ "wrong": 1 })).await.0, 400, "list is missing");
}

#[tokio::test]
async fn inbound_mapping_is_managed_per_sender() {
    use reqwest::Method;
    let s = start(&temp_dir("inbound-manage")).await;
    assert_eq!(http().get(format!("{}/api/app/presets", s.base)).send().await.unwrap().status().as_u16(), 401);
    let bad = json!({ "name": "x", "streams": ["server"], "inbound": "{\"title\":\"{t\"}" });
    assert_eq!(app(&s, Method::POST, "senders", bad).await.0, 400);
    assert!(db::list_senders(&s.st.db.lock().unwrap()).unwrap().is_empty(), "an invalid mapping creates no sender");

    let (_, made) = app(&s, Method::POST, "senders", json!({ "name": "x", "streams": ["server"] })).await;
    let (token, path) = (made["token"].as_str().unwrap(), format!("senders/{}", made["sender"]["id"]));
    assert_eq!(hook(&s, token, &json!({ "t": "Hello" })).await.0, 409, "no incoming webhook set up");

    let mapping = r#"{ "title": "{t}", "stream": "server" }"#;
    assert_eq!(app(&s, Method::PATCH, &path, json!({ "streams": ["server"], "inbound": mapping })).await.1["inbound"], mapping);
    assert_eq!(hook(&s, token, &json!({ "t": "Hello" })).await.1["created"], 1);
    assert_eq!(hook(&s, token, &json!({})).await.1["created"], 1);
    assert_eq!(inbox(&s).await[0]["title"], "x", "without a title the sender's name is shown");

    // Left out, the mapping stays, but it must fit the streams; empty switches it off.
    assert_eq!(app(&s, Method::PATCH, &path, json!({ "streams": ["server", "agents"] })).await.1["inbound"], mapping);
    assert_eq!(app(&s, Method::PATCH, &path, json!({ "streams": ["agents"] })).await.0, 400);
    assert_eq!(app(&s, Method::PATCH, &path, json!({ "streams": ["server"], "inbound": "" })).await.1["inbound"], Value::Null);
    assert_eq!(hook(&s, token, &json!({ "t": "Hello" })).await.0, 409);
}
