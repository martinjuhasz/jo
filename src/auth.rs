//! Sign-in for the single user: OIDC (code flow with PKCE, public client) and a session cookie.
use crate::{ApiError, St, db};
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{AppendHeaders, IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde::Deserialize;
use sha2::{Digest, Sha256};

const SESSION: &str = "jo_session";
const FLOW: &str = "jo_oidc";

#[derive(Deserialize, Clone)]
pub struct Discovery {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
}

pub fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).find_map(|p| {
        let (k, v) = p.trim().split_once('=')?;
        (k == name).then(|| v.to_string())
    })
}

pub fn require(st: &St, headers: &HeaderMap) -> Result<(), ApiError> {
    let ok = match cookie(headers, SESSION) {
        Some(id) => db::session_valid(&st.db.lock().unwrap(), &id)?,
        None => false,
    };
    if ok { Ok(()) } else { Err(ApiError::new(StatusCode::UNAUTHORIZED, "not signed in")) }
}

fn set_cookie(st: &St, name: &str, value: &str, path: &str, max_age: i64) -> String {
    let secure = if st.cfg.base_url.starts_with("https://") { "; Secure" } else { "" };
    format!("{name}={value}; Path={path}; Max-Age={max_age}; HttpOnly; SameSite=Lax{secure}")
}

fn fail(code: StatusCode, msg: &str) -> Response {
    (code, format!("Sign-in failed: {msg}")).into_response()
}

fn start_session(st: &St) -> Response {
    let id = match db::create_session(&st.db.lock().unwrap()) {
        Ok(id) => id,
        Err(_) => return fail(StatusCode::INTERNAL_SERVER_ERROR, "could not create the session"),
    };
    (
        StatusCode::SEE_OTHER,
        AppendHeaders([
            (header::LOCATION, "/".to_string()),
            (header::SET_COOKIE, set_cookie(st, SESSION, &id, "/", 90 * 86400)),
            (header::SET_COOKIE, set_cookie(st, FLOW, "", "/auth", 0)),
        ]),
    )
        .into_response()
}

async fn discovery(st: &St) -> Result<(&Discovery, &str), String> {
    let (Some(issuer), Some(client)) = (&st.cfg.oidc_issuer, &st.cfg.oidc_client_id) else {
        return Err("JO_OIDC_ISSUER and JO_OIDC_CLIENT_ID are not set".into());
    };
    let d = st
        .oidc
        .get_or_try_init(|| async {
            let d: Discovery = st.http.get(format!("{issuer}/.well-known/openid-configuration")).send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
            if d.issuer.trim_end_matches('/') != issuer { Err("provider reports a different issuer".to_string()) } else { Ok(d) }
        })
        .await?;
    Ok((d, client))
}

pub async fn login(State(st): State<St>) -> Response {
    if st.cfg.dev_login {
        return start_session(&st);
    }
    let (d, client) = match discovery(&st).await {
        Ok(x) => x,
        Err(e) => return fail(StatusCode::BAD_GATEWAY, &e),
    };
    let (state, verifier) = (db::random_id(16), db::random_id(32));
    let query = serde_urlencoded::to_string([
        ("response_type", "code"),
        ("client_id", client),
        ("redirect_uri", &format!("{}/auth/callback", st.cfg.base_url)),
        ("scope", "openid"),
        ("state", &state),
        ("code_challenge", &B64.encode(Sha256::digest(verifier.as_bytes()))),
        ("code_challenge_method", "S256"),
    ])
    .unwrap();
    let sep = if d.authorization_endpoint.contains('?') { '&' } else { '?' };
    (
        StatusCode::SEE_OTHER,
        AppendHeaders([
            (header::LOCATION, format!("{}{sep}{query}", d.authorization_endpoint)),
            (header::SET_COOKIE, set_cookie(&st, FLOW, &format!("{state}.{verifier}"), "/auth", 600)),
        ]),
    )
        .into_response()
}

#[derive(Deserialize)]
pub struct Callback {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct Tokens {
    id_token: String,
}

pub async fn callback(State(st): State<St>, Query(q): Query<Callback>, headers: HeaderMap) -> Response {
    if let Some(e) = q.error {
        return fail(StatusCode::FORBIDDEN, &e.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(60).collect::<String>());
    }
    let flow = cookie(&headers, FLOW).unwrap_or_default();
    let (Some((state, verifier)), Some(code)) = (flow.split_once('.'), q.code) else {
        return fail(StatusCode::BAD_REQUEST, "please start the sign-in again");
    };
    if q.state.as_deref() != Some(state) {
        return fail(StatusCode::BAD_REQUEST, "state does not match");
    }
    let (d, client) = match discovery(&st).await {
        Ok(x) => x,
        Err(e) => return fail(StatusCode::BAD_GATEWAY, &e),
    };
    let redirect = format!("{}/auth/callback", st.cfg.base_url);
    let res = st
        .http
        .post(&d.token_endpoint)
        .form(&[("grant_type", "authorization_code"), ("code", code.as_str()), ("redirect_uri", redirect.as_str()), ("client_id", client), ("code_verifier", verifier)])
        .send()
        .await;
    let tokens: Tokens = match res {
        Ok(r) if r.status().is_success() => match r.json().await {
            Ok(t) => t,
            Err(_) => return fail(StatusCode::BAD_GATEWAY, "unreadable response from the provider"),
        },
        Ok(r) => return fail(StatusCode::BAD_GATEWAY, &format!("provider responded with {}", r.status().as_u16())),
        Err(_) => return fail(StatusCode::BAD_GATEWAY, "provider unreachable"),
    };
    // The token comes straight from the provider over TLS; issuer, audience and expiry are checked.
    let claims: serde_json::Value = match tokens.id_token.split('.').nth(1).and_then(|p| B64.decode(p.trim_end_matches('=')).ok()).and_then(|b| serde_json::from_slice(&b).ok()) {
        Some(c) => c,
        None => return fail(StatusCode::BAD_GATEWAY, "unreadable id_token"),
    };
    let aud_ok = match &claims["aud"] {
        serde_json::Value::String(a) => a == client,
        serde_json::Value::Array(a) => a.iter().any(|x| x.as_str() == Some(client)),
        _ => false,
    };
    let sub = claims["sub"].as_str().unwrap_or_default();
    if claims["iss"].as_str().map(|i| i.trim_end_matches('/')) != Some(d.issuer.trim_end_matches('/')) || !aud_ok || claims["exp"].as_i64().unwrap_or(0) <= db::now() || sub.is_empty() {
        return fail(StatusCode::FORBIDDEN, "invalid id_token");
    }
    // Jo has exactly one user: whoever signs in first. Everyone else is rejected.
    {
        let c = st.db.lock().unwrap();
        match db::get_setting(&c, "owner_sub") {
            Ok(Some(owner)) if owner == sub => {}
            Ok(Some(_)) => return fail(StatusCode::FORBIDDEN, "this account is not the owner"),
            Ok(None) => {
                if db::set_setting(&c, "owner_sub", sub).is_err() {
                    return fail(StatusCode::INTERNAL_SERVER_ERROR, "could not store the owner");
                }
            }
            Err(_) => return fail(StatusCode::INTERNAL_SERVER_ERROR, "database error"),
        }
    }
    start_session(&st)
}

pub async fn logout(State(st): State<St>, headers: HeaderMap) -> Response {
    if let Some(id) = cookie(&headers, SESSION) {
        let _ = db::delete_session(&st.db.lock().unwrap(), &id);
    }
    (StatusCode::NO_CONTENT, [(header::SET_COOKIE, set_cookie(&st, SESSION, "", "/", 0))]).into_response()
}
