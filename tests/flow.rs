//! Durchgehende Tests gegen einen echten Server auf einem freien Port.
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

async fn start(dir: &PathBuf) -> Srv {
    let st = AppState::new(Config { data_dir: dir.clone(), base_url: "http://jo.test".into(), oidc_issuer: None, oidc_client_id: None, dev_login: false }).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    jo::spawn_expiry(st.clone());
    let app = jo::router(st.clone());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let cookie = format!("jo_session={}", db::create_session(&st.db.lock().unwrap()).unwrap());
    Srv { base, st, task, cookie }
}

fn sender(s: &Srv, name: &str, streams: &[&str]) -> String {
    let streams: Vec<String> = streams.iter().map(|s| s.to_string()).collect();
    db::create_sender(&s.st.db.lock().unwrap(), name, &streams).unwrap()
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
    let token = sender(&s, "t3-agent", &["agents"]);
    let (base, t) = (s.base.clone(), token.clone());
    let waiting = tokio::spawn(async move {
        let r = http().post(format!("{base}/api/v1/messages?wait=10")).bearer_auth(t).form(&[("stream", "agents"), ("title", "Neu starten?"), ("buttons", "Ja!,Nein")]).send().await.unwrap();
        (r.status().as_u16(), r.json::<Value>().await.unwrap())
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let inbox: Value = http().get(format!("{}/api/app/state", s.base)).header("cookie", &s.cookie).send().await.unwrap().json().await.unwrap();
    let m = &inbox["messages"][0];
    assert_eq!(m["title"], "Neu starten?");
    assert_eq!(m["actions"]["buttons"], json!([{ "label": "Ja", "danger": true }, { "label": "Nein", "danger": false }]));
    let id = m["id"].as_str().unwrap();

    let started = std::time::Instant::now();
    let (code, _) = answer(&s, id, json!({ "answer_id": "a1", "action": "Ja" })).await;
    assert_eq!(code, 200);
    let (code, body) = waiting.await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(2), "der wartende Aufruf soll sofort zurückkommen");
    assert_eq!(code, 201);
    assert_eq!(body["status"], "answered");
    assert_eq!(body["answer"], json!({ "action": "Ja", "selected": [], "text": null }));
    assert_eq!(body["url"], format!("http://jo.test/m/{id}"));
}

#[tokio::test]
async fn exactly_one_answer_counts() {
    let s = start(&temp_dir("double")).await;
    let token = sender(&s, "t3-agent", &["agents"]);
    for round in 0..20 {
        let (_, m) = post(&s, &token, &[("stream", "agents"), ("title", "Frage"), ("buttons", "Ja,Nein")], "").await;
        let id = m["id"].as_str().unwrap();
        // Zwei Geräte antworten gleichzeitig und verschieden.
        let (a, b) = tokio::join!(answer(&s, id, json!({ "answer_id": "geraet-a", "action": "Ja" })), answer(&s, id, json!({ "answer_id": "geraet-b", "action": "Nein" })));
        let mut codes = [a.0, b.0];
        codes.sort();
        assert_eq!(codes, [200, 409], "Runde {round}");
        let winner = if a.0 == 200 { "Ja" } else { "Nein" };
        let loser = if a.0 == 200 { &b.1 } else { &a.1 };
        assert_eq!(loser["message"]["answer"]["action"], winner, "der Verlierer erfährt die gültige Antwort");
        let (_, state) = read(&s, &token, id, "").await;
        assert_eq!(state["answer"]["action"], winner);
        // Doppeltipp: dieselbe answer_id noch einmal ist dieselbe Antwort, kein Fehler.
        let winner_id = if a.0 == 200 { "geraet-a" } else { "geraet-b" };
        let (code, again) = answer(&s, id, json!({ "answer_id": winner_id, "action": winner })).await;
        assert_eq!(code, 200);
        assert_eq!(again["answer"]["action"], winner);
    }
}

#[tokio::test]
async fn expired_is_never_consent() {
    let s = start(&temp_dir("expiry")).await;
    let token = sender(&s, "t3-agent", &["agents"]);
    let (_, m) = post(&s, &token, &[("stream", "agents"), ("title", "Löschen?"), ("buttons", "Ja!,Nein"), ("expires_in", "1s")], "").await;
    let id = m["id"].as_str().unwrap();
    let started = std::time::Instant::now();
    let (_, state) = read(&s, &token, id, "?wait=20").await;
    assert_eq!(state["status"], "expired");
    assert!(state["answer"].is_null());
    assert!(started.elapsed() < Duration::from_secs(5), "das Warten endet mit der Frist, nicht erst nach 20 s");
    let (code, body) = answer(&s, id, json!({ "answer_id": "zu-spaet", "action": "Ja" })).await;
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
    let token = sender(&a, "t3-agent", &["agents"]);
    let (_, m) = post(&a, &token, &[("stream", "agents"), ("title", "Weiter?"), ("buttons", "Ja,Nein")], "").await;
    let id = m["id"].as_str().unwrap().to_string();
    // Der Absender wartet, dann fällt der Server weg.
    let waiting = http().get(format!("{}/api/v1/messages/{id}?wait=60", a.base)).bearer_auth(&token).timeout(Duration::from_millis(600)).send().await;
    assert!(waiting.is_err(), "der Aufruf wartet noch, als der Server stoppt");
    a.task.abort();
    drop(a);

    let b = start(&dir).await;
    let (code, state) = read(&b, &token, &id, "").await;
    assert_eq!((code, state["status"].as_str()), (200, Some("open")), "Meldung und Token überleben den Neustart");
    let (base, t, i) = (b.base.clone(), token.clone(), id.clone());
    let again = tokio::spawn(async move { http().get(format!("{base}/api/v1/messages/{i}?wait=20")).bearer_auth(t).send().await.unwrap().json::<Value>().await.unwrap() });
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(answer(&b, &id, json!({ "answer_id": "x", "action": "Nein" })).await.0, 200);
    let state = tokio::time::timeout(Duration::from_secs(3), again).await.unwrap().unwrap();
    assert_eq!(state["answer"]["action"], "Nein");
}

#[tokio::test]
async fn tokens_are_limited() {
    let s = start(&temp_dir("tokens")).await;
    let agent = sender(&s, "t3-agent", &["agents"]);
    let grafana = sender(&s, "grafana", &["server"]);

    assert_eq!(post(&s, "jo_gibtsnicht", &[("stream", "agents"), ("title", "x")], "").await.0, 401);
    assert_eq!(post(&s, &agent, &[("stream", "server"), ("title", "x")], "").await.0, 403, "nur in erlaubte Streams schreiben");
    let (code, mine) = post(&s, &agent, &[("stream", "agents"), ("title", "meins")], "").await;
    assert_eq!(code, 201);
    let id = mine["id"].as_str().unwrap();

    assert_eq!(read(&s, &grafana, id, "").await.0, 404, "fremde Meldungen sind unsichtbar");
    let del = http().delete(format!("{}/api/v1/messages/{id}", s.base)).bearer_auth(&grafana).send().await.unwrap();
    assert_eq!(del.status().as_u16(), 404);
    let res = http().post(format!("{}/api/v1/messages/{id}/resolve", s.base)).bearer_auth(&grafana).send().await.unwrap();
    assert_eq!(res.status().as_u16(), 404);
    assert_eq!(read(&s, &agent, id, "").await.1["status"], "open", "fremde Token ändern nichts");

    // Ein Absender-Token öffnet die Oberfläche nicht, und ohne Sitzung geht dort nichts.
    let app = http().get(format!("{}/api/app/state", s.base)).bearer_auth(&agent).send().await.unwrap();
    assert_eq!(app.status().as_u16(), 401);
    let no_header = http().post(format!("{}/api/app/messages/{id}/answer", s.base)).header("cookie", &s.cookie).json(&json!({ "answer_id": "a" })).send().await.unwrap();
    assert_eq!(no_header.status().as_u16(), 403);

    db::revoke_sender(&s.st.db.lock().unwrap(), "t3-agent").unwrap();
    assert_eq!(read(&s, &agent, id, "").await.0, 401, "widerrufen gilt sofort");
    assert_eq!(post(&s, &agent, &[("stream", "agents"), ("title", "x")], "").await.0, 401);
}

#[tokio::test]
async fn answers_must_match_the_offer() {
    let s = start(&temp_dir("offer")).await;
    let token = sender(&s, "node-red", &["katzen"]);
    let (_, m) = post(&s, &token, &[("stream", "katzen"), ("title", "Wer war am Futter?"), ("select", "Mia,Ole,Fremde Katze"), ("multiple", "1"), ("input", "1")], "").await;
    let id = m["id"].as_str().unwrap();
    assert_eq!(answer(&s, id, json!({ "answer_id": "1", "selected": ["Hund"] })).await.0, 400);
    assert_eq!(answer(&s, id, json!({ "answer_id": "2" })).await.0, 400, "leere Antwort");
    let (code, _) = answer(&s, id, json!({ "answer_id": "3", "selected": ["Mia", "Ole"], "text": " Napf war leer " })).await;
    assert_eq!(code, 200);
    assert_eq!(read(&s, &token, id, "").await.1["answer"], json!({ "action": null, "selected": ["Mia", "Ole"], "text": "Napf war leer" }));

    let (_, single) = post(&s, &token, &[("stream", "katzen"), ("title", "Wann?"), ("select", "Heute,Morgen")], "").await;
    let sid = single["id"].as_str().unwrap();
    assert_eq!(answer(&s, sid, json!({ "answer_id": "4", "selected": ["Heute", "Morgen"] })).await.0, 400);
    assert_eq!(answer(&s, sid, json!({ "answer_id": "5", "selected": ["Heute"], "text": "x" })).await.0, 400);

    let (_, b) = post(&s, &token, &[("stream", "katzen"), ("title", "Ok?"), ("buttons", "Ja,Nein")], "").await;
    assert_eq!(answer(&s, b["id"].as_str().unwrap(), json!({ "answer_id": "6", "action": "Vielleicht" })).await.0, 400);

    let (_, info) = post(&s, &token, &[("stream", "katzen"), ("title", "Nur zur Kenntnis")], "").await;
    let (code, read_it) = answer(&s, info["id"].as_str().unwrap(), json!({ "answer_id": "7" })).await;
    assert_eq!((code, read_it["answer"]["action"].as_str()), (200, Some("Gelesen")));
}

#[tokio::test]
async fn same_key_updates_instead_of_duplicating() {
    let s = start(&temp_dir("key")).await;
    let token = sender(&s, "grafana", &["server"]);
    let (c1, first) = post(&s, &token, &[("stream", "server"), ("title", "Plex antwortet nicht"), ("key", "plex-down")], "").await;
    let (c2, second) = post(&s, &token, &[("stream", "server"), ("title", "Plex antwortet nicht (seit 5 min)"), ("key", "plex-down")], "").await;
    assert_eq!((c1, c2), (201, 200));
    assert_eq!(first["id"], second["id"]);
    let id = first["id"].as_str().unwrap();
    let res: Value = http().post(format!("{}/api/v1/messages/{id}/resolve", s.base)).bearer_auth(&token).send().await.unwrap().json().await.unwrap();
    assert_eq!(res["status"], "resolved");
    let (c3, third) = post(&s, &token, &[("stream", "server"), ("title", "Plex antwortet nicht"), ("key", "plex-down")], "").await;
    assert_eq!(c3, 201);
    assert_ne!(third["id"], first["id"]);
    let (code, _) = answer(&s, id, json!({ "answer_id": "spaet" })).await;
    assert_eq!(code, 409, "eine erledigte Meldung lässt sich nicht mehr beantworten");
}
