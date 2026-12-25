use jo::{AppState, Config, db};
use std::path::PathBuf;

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn config() -> Config {
    Config {
        data_dir: PathBuf::from(env("JO_DATA_DIR").unwrap_or_else(|| "data".into())),
        base_url: env("JO_BASE_URL").unwrap_or_else(|| "http://localhost:8080".into()).trim_end_matches('/').to_string(),
        oidc_issuer: env("JO_OIDC_ISSUER").map(|s| s.trim_end_matches('/').to_string()),
        oidc_client_id: env("JO_OIDC_CLIENT_ID"),
        dev_login: env("JO_DEV_LOGIN").as_deref() == Some("1"),
    }
}

fn usage() -> ! {
    eprintln!("jo [serve]\njo sender add <name> <stream[,stream]> [--hook <prefix>...]\njo sender list\njo sender revoke <name>");
    std::process::exit(2)
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    if a.as_slice() == ["healthcheck"] {
        // Für den HEALTHCHECK des Containers, der weder curl noch wget enthält.
        use std::io::{Read, Write};
        let port = env("JO_LISTEN").and_then(|l| l.rsplit(':').next().map(str::to_string)).unwrap_or_else(|| "8080".into());
        let ok = std::net::TcpStream::connect(format!("127.0.0.1:{port}"))
            .and_then(|mut s| {
                s.set_read_timeout(Some(std::time::Duration::from_secs(3)))?;
                s.write_all(b"GET /healthz HTTP/1.0\r\n\r\n")?;
                let mut buf = String::new();
                s.read_to_string(&mut buf)?;
                Ok(buf.starts_with("HTTP/1.0 200") || buf.starts_with("HTTP/1.1 200"))
            })
            .unwrap_or(false);
        std::process::exit(if ok { 0 } else { 1 });
    }
    let st = AppState::new(config()).unwrap_or_else(|e| {
        eprintln!("Start fehlgeschlagen: {e}");
        std::process::exit(1)
    });
    match a.as_slice() {
        [] | ["serve"] => serve(st).await,
        ["sender", "add", name, streams, rest @ ..] => {
            let streams: Vec<String> = streams.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            let mut hooks = vec![];
            let mut i = 0;
            while i < rest.len() {
                if rest[i] == "--hook" && i + 1 < rest.len() {
                    hooks.push(rest[i + 1].to_string());
                    i += 2;
                } else {
                    usage();
                }
            }
            let c = st.db.lock().unwrap();
            match db::create_sender(&c, name, &streams, &hooks) {
                Ok((_, token)) => println!("Absender {name} angelegt. Der Token wird nur jetzt angezeigt:\n{token}"),
                Err(e) => {
                    eprintln!("Fehler: {e}");
                    std::process::exit(1)
                }
            }
        }
        ["sender", "list"] => {
            let c = st.db.lock().unwrap();
            for (name, streams, revoked) in db::list_senders(&c).unwrap() {
                println!("{name}\t{streams}\t{}", if revoked { "widerrufen" } else { "aktiv" });
            }
        }
        ["sender", "revoke", name] => {
            let c = st.db.lock().unwrap();
            let n = db::revoke_sender(&c, name).unwrap();
            println!("{}", if n > 0 { "widerrufen" } else { "kein aktiver Absender mit diesem Namen" });
        }
        _ => usage(),
    }
}

async fn serve(st: jo::St) {
    let addr = env("JO_LISTEN").unwrap_or_else(|| "0.0.0.0:8080".into());
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap_or_else(|e| {
        eprintln!("Kann {addr} nicht öffnen: {e}");
        std::process::exit(1)
    });
    println!("Jo läuft auf {addr}, öffentlich {}", st.cfg.base_url);
    jo::spawn_expiry(st.clone());
    axum::serve(listener, jo::router(st))
        .with_graceful_shutdown(async {
            let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
            tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
        })
        .await
        .unwrap();
}
