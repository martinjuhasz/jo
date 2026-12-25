//! Asynchroner Webhook-Rückkanal für beantwortete oder abgelaufene Meldungen.
use crate::{St, db};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::time::Duration;

/// Prüft, ob die Ziel-URL für diesen Absender freigegeben ist.
pub fn allowed(url: &str, hooks: &[String]) -> bool {
    (url.starts_with("https://") || url.starts_with("http://")) && hooks.iter().any(|p| url.starts_with(p.as_str()))
}

/// Standard-HMAC-SHA256 (RFC 2104) ohne zusätzliche Crate-Abhängigkeit.
pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        let h = Sha256::digest(key);
        k[..32].copy_from_slice(&h);
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

/// Liefert das Ergebnis einer Meldung im Hintergrund an den konfigurierten Webhook aus.
pub fn deliver(st: St, m: db::Msg) {
    let Some(url) = m.webhook.clone() else { return };
    tokio::spawn(async move {
        let payload = json!({
            "event": m.status,
            "id": m.id,
            "stream": m.stream,
            "key": m.key,
            "status": m.status,
            "answer": m.answer,
            "answered_at": m.answered_at,
            "expires_at": m.expires_at,
            "url": format!("{}/m/{}", st.cfg.base_url, m.id),
        });
        let body = serde_json::to_vec(&payload).unwrap();
        let sig = m.webhook_secret.as_deref().map(|s| format!("sha256={}", hex::encode(hmac_sha256(s.as_bytes(), &body))));

        for delay in [0u64, 3, 15] {
            if delay > 0 {
                tokio::time::sleep(Duration::from_secs(delay)).await;
            }
            let mut req = st.http.post(&url).header("content-type", "application/json").header("x-jo-event", &m.status);
            if let Some(s) = &sig {
                req = req.header("x-jo-signature", s);
            }
            match req.body(body.clone()).send().await {
                Ok(r) if r.status().is_success() => return,
                Ok(r) => eprintln!("Webhook {} fehlgeschlagen: HTTP {}", m.id, r.status()),
                Err(e) => eprintln!("Webhook {} fehlgeschlagen: {e}", m.id),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_vector() {
        // RFC 4231 Test Case 2: key = "Jefe", data = "what do ya want for nothing?"
        let mac = hex::encode(hmac_sha256(b"Jefe", b"what do ya want for nothing?"));
        assert_eq!(mac, "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
    }

    #[test]
    fn prefix_check() {
        let hooks = vec!["http://nodered:1880/hooks/".to_string()];
        assert!(allowed("http://nodered:1880/hooks/jo", &hooks));
        assert!(!allowed("http://nodered:1880/other", &hooks));
        assert!(!allowed("ftp://nodered:1880/hooks/jo", &hooks));
        assert!(!allowed("http://nodered:1880/hooks/jo", &[]));
    }
}
