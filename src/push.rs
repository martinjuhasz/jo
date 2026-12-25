//! Web Push direkt an den Push-Dienst des Browsers: VAPID (RFC 8292) und Verschlüsselung aes128gcm (RFC 8291).
use crate::{St, db};
use aes_gcm::{Aes128Gcm, KeyInit, aead::Aead};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use hkdf::Hkdf;
use p256::{ecdsa::{Signature, SigningKey, signature::Signer}, elliptic_curve::Generate};
use serde_json::{Value, json};
use sha2::Sha256;

pub struct Vapid {
    key: SigningKey,
    /// Öffentlicher Schlüssel, unkomprimiert, base64url: das ist der applicationServerKey im Browser.
    pub public_b64: String,
}

impl Vapid {
    pub fn load_or_create(c: &rusqlite::Connection) -> Result<Self, String> {
        let key = match db::get_setting(c, "vapid_private").map_err(|e| e.to_string())? {
            Some(h) => SigningKey::from_slice(&hex::decode(h).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?,
            None => {
                let k = SigningKey::generate_from_rng(&mut rand::rng());
                db::set_setting(c, "vapid_private", &hex::encode(k.to_bytes())).map_err(|e| e.to_string())?;
                k
            }
        };
        let public = p256::PublicKey::from(key.verifying_key()).to_sec1_bytes();
        if public.len() != 65 {
            return Err("VAPID-Schlüssel hat nicht das erwartete Format".into());
        }
        Ok(Vapid { key, public_b64: B64.encode(public) })
    }

    fn authorization(&self, audience: &str, subject: &str) -> String {
        let head = B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = B64.encode(json!({ "aud": audience, "exp": db::now() + 12 * 3600, "sub": subject }).to_string());
        let unsigned = format!("{head}.{claims}");
        let sig: Signature = self.key.sign(unsigned.as_bytes());
        format!("vapid t={unsigned}.{}, k={}", B64.encode(sig.to_bytes()), self.public_b64)
    }
}

/// Verschlüsselt eine Nachricht für genau ein Gerät. `ua_public` und `auth` stammen aus dessen Push-Anmeldung.
pub fn encrypt(ua_public: &[u8], auth: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let ua = p256::PublicKey::from_sec1_bytes(ua_public).map_err(|_| "Geräteschlüssel ungültig")?;
    let secret = p256::ecdh::EphemeralSecret::generate_from_rng(&mut rand::rng());
    let as_public = secret.public_key().to_sec1_bytes();
    let shared = secret.diffie_hellman(&ua);

    let mut info = b"WebPush: info\0".to_vec();
    info.extend_from_slice(ua_public);
    info.extend_from_slice(&as_public);
    let mut ikm = [0u8; 32];
    Hkdf::<Sha256>::new(Some(auth), shared.raw_secret_bytes().as_slice()).expand(&info, &mut ikm).map_err(|e| e.to_string())?;

    let mut salt = [0u8; 16];
    rand::fill(&mut salt[..]);
    let prk = Hkdf::<Sha256>::new(Some(&salt), &ikm);
    let (mut cek, mut nonce) = ([0u8; 16], [0u8; 12]);
    prk.expand(b"Content-Encoding: aes128gcm\0", &mut cek).map_err(|e| e.to_string())?;
    prk.expand(b"Content-Encoding: nonce\0", &mut nonce).map_err(|e| e.to_string())?;

    let mut padded = plaintext.to_vec();
    padded.push(2); // Trennzeichen: letzter und einziger Record
    let cipher = Aes128Gcm::new_from_slice(&cek).map_err(|e| e.to_string())?;
    let sealed = cipher.encrypt(&nonce.into(), padded.as_slice()).map_err(|_| "Verschlüsselung fehlgeschlagen")?;

    let mut out = Vec::with_capacity(86 + sealed.len());
    out.extend_from_slice(&salt);
    out.extend_from_slice(&4096u32.to_be_bytes());
    out.push(as_public.len() as u8);
    out.extend_from_slice(&as_public);
    out.extend_from_slice(&sealed);
    Ok(out)
}

fn origin(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    Some(&url[..8 + rest.find('/').unwrap_or(rest.len())])
}

async fn send_one(st: &St, sub: &db::Sub, payload: &[u8], urgency: &str) -> Result<(), (bool, String)> {
    let aud = origin(&sub.endpoint).ok_or((true, "Adresse des Push-Dienstes ist kein https".to_string()))?;
    let (p256dh, auth) = (B64.decode(sub.p256dh.trim_end_matches('=')), B64.decode(sub.auth.trim_end_matches('=')));
    let (Ok(p256dh), Ok(auth)) = (p256dh, auth) else { return Err((true, "Schlüssel der Anmeldung nicht lesbar".into())) };
    let body = encrypt(&p256dh, &auth, payload).map_err(|e| (true, e))?;
    let res = st
        .http
        .post(&sub.endpoint)
        .header("TTL", "86400")
        .header("Urgency", urgency)
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .header("Authorization", st.vapid.authorization(aud, &st.cfg.base_url))
        .body(body)
        .send()
        .await
        .map_err(|e| (false, format!("Push-Dienst nicht erreichbar: {e}")))?;
    let code = res.status().as_u16();
    if (200..300).contains(&code) {
        return Ok(());
    }
    let detail: String = res.text().await.unwrap_or_default().chars().take(200).collect();
    // 404 und 410 heißen: diese Anmeldung gibt es nicht mehr.
    Err((code == 404 || code == 410, format!("Push-Dienst antwortet {code} {detail}").trim().to_string()))
}

/// Schickt an alle angemeldeten Geräte und hält je Gerät fest, ob der Push-Dienst angenommen hat.
pub async fn send_all(st: &St, payload: Value, urgency: &str) -> usize {
    let subs = db::subs(&st.db.lock().unwrap(), false).unwrap_or_default();
    let bytes = payload.to_string().into_bytes();
    let mut ok = 0;
    for sub in subs {
        let r = send_one(st, &sub, &bytes, urgency).await;
        let c = st.db.lock().unwrap();
        let _ = match &r {
            Ok(()) => {
                ok += 1;
                db::sub_result(&c, &sub.endpoint, true, false, None)
            }
            Err((gone, e)) => {
                eprintln!("Push an {} fehlgeschlagen: {e}", sub.label);
                db::sub_result(&c, &sub.endpoint, false, *gone, Some(e))
            }
        };
    }
    ok
}

/// Deklarativer Web Push: Safari zeigt ihn ohne Service Worker, andere Browser über den Service Worker.
pub fn payload(st: &St, title: &str, body: &str, path: &str, tag: &str, silent: bool) -> Value {
    let badge = db::badge(&st.db.lock().unwrap()).unwrap_or(0);
    let mut n = json!({
        "title": title,
        "navigate": format!("{}{}", st.cfg.base_url, path),
        "tag": tag,
        "silent": silent,
        "app_badge": badge.to_string(),
    });
    if !body.is_empty() {
        n["body"] = json!(body);
    }
    json!({ "web_push": 8030, "notification": n })
}

pub fn notify(st: St, id: String, title: String, body: String, silent: bool, priority: String) {
    tokio::spawn(async move {
        let p = payload(&st, &title, &body, &format!("/m/{id}"), &id, silent);
        send_all(&st, p, if priority == "low" { "low" } else if priority == "high" { "high" } else { "normal" }).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Entschlüsselt so, wie es der Browser nach RFC 8291 tut, und vergleicht mit dem Klartext.
    #[test]
    fn encrypt_roundtrip() {
        let ua = p256::SecretKey::generate_from_rng(&mut rand::rng());
        let ua_public = ua.public_key().to_sec1_bytes();
        let auth = [7u8; 16];
        let msg = br#"{"web_push":8030,"notification":{"title":"Hallo"}}"#;
        let out = encrypt(&ua_public, &auth, msg).unwrap();

        let (salt, rest) = out.split_at(16);
        assert_eq!(&rest[..4], &4096u32.to_be_bytes());
        assert_eq!(rest[4], 65);
        let (as_public, sealed) = rest[5..].split_at(65);
        let shared = p256::ecdh::diffie_hellman(ua.to_nonzero_scalar(), p256::PublicKey::from_sec1_bytes(as_public).unwrap().as_affine());
        let mut info = b"WebPush: info\0".to_vec();
        info.extend_from_slice(&ua_public);
        info.extend_from_slice(as_public);
        let mut ikm = [0u8; 32];
        Hkdf::<Sha256>::new(Some(&auth), shared.raw_secret_bytes().as_slice()).expand(&info, &mut ikm).unwrap();
        let prk = Hkdf::<Sha256>::new(Some(salt), &ikm);
        let (mut cek, mut nonce) = ([0u8; 16], [0u8; 12]);
        prk.expand(b"Content-Encoding: aes128gcm\0", &mut cek).unwrap();
        prk.expand(b"Content-Encoding: nonce\0", &mut nonce).unwrap();
        let plain = Aes128Gcm::new_from_slice(&cek).unwrap().decrypt(&nonce.into(), sealed).unwrap();
        assert_eq!(&plain[..plain.len() - 1], msg);
        assert_eq!(plain[plain.len() - 1], 2);
    }

    /// Für die Gegenprobe mit einer fremden Implementierung: liest Geräteschlüssel aus der Umgebung, schreibt das Chiffrat.
    #[test]
    #[ignore]
    fn encrypt_for_external_check() {
        let ua = B64.decode(std::env::var("JO_CHECK_UA").unwrap()).unwrap();
        let auth = B64.decode(std::env::var("JO_CHECK_AUTH").unwrap()).unwrap();
        let out = encrypt(&ua, &auth, std::env::var("JO_CHECK_TEXT").unwrap().as_bytes()).unwrap();
        std::fs::write(std::env::var("JO_CHECK_OUT").unwrap(), out).unwrap();
    }

    #[test]
    fn origin_of_endpoint() {
        assert_eq!(origin("https://web.push.apple.com/abc/def"), Some("https://web.push.apple.com"));
        assert_eq!(origin("http://example.test/x"), None);
    }
}
