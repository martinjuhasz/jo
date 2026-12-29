use base64::Engine;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

pub fn random_id(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    rand::fill(&mut b[..]);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

pub fn hash(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS streams(
  id TEXT PRIMARY KEY, name TEXT NOT NULL, push TEXT NOT NULL DEFAULT 'loud',
  color TEXT NOT NULL, pos INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS senders(
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, token_hash TEXT NOT NULL UNIQUE,
  streams TEXT NOT NULL, hooks TEXT NOT NULL DEFAULT '[]', inbound TEXT,
  created_at INTEGER NOT NULL, revoked_at INTEGER, last_used_at INTEGER);
CREATE TABLE IF NOT EXISTS messages(
  id TEXT PRIMARY KEY, stream TEXT NOT NULL, sender_id INTEGER NOT NULL, key TEXT,
  title TEXT NOT NULL, body TEXT NOT NULL DEFAULT '', body_html TEXT NOT NULL DEFAULT '',
  link TEXT, value TEXT, priority TEXT NOT NULL DEFAULT 'normal',
  actions TEXT NOT NULL DEFAULT '{}', status TEXT NOT NULL DEFAULT 'open',
  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, expires_at INTEGER,
  answered_at INTEGER, answer TEXT, answer_id TEXT,
  webhook TEXT, webhook_secret TEXT, image_mime TEXT);
CREATE UNIQUE INDEX IF NOT EXISTS messages_open_key ON messages(sender_id, key)
  WHERE key IS NOT NULL AND status = 'open';
CREATE INDEX IF NOT EXISTS messages_status ON messages(status, created_at);
CREATE INDEX IF NOT EXISTS messages_history ON messages(status, updated_at);
CREATE TABLE IF NOT EXISTS push_subscriptions(
  endpoint TEXT PRIMARY KEY, p256dh TEXT NOT NULL, auth TEXT NOT NULL, label TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL, seen_at INTEGER NOT NULL, last_ok_at INTEGER, last_error TEXT, gone_at INTEGER);
CREATE TABLE IF NOT EXISTS sessions(id_hash TEXT PRIMARY KEY, created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
";

fn ensure_column(c: &Connection, table: &str, col: &str, ty: &str) -> rusqlite::Result<()> {
    let mut q = c.prepare(&format!("PRAGMA table_info({table})"))?;
    let exists = q.query_map([], |r| r.get::<_, String>(1))?.filter_map(Result::ok).any(|name| name == col);
    if !exists {
        c.execute(&format!("ALTER TABLE {table} ADD COLUMN {col} {ty}"), [])?;
    }
    Ok(())
}

pub fn open(path: &std::path::Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    c.pragma_update(None, "journal_mode", "WAL")?;
    c.pragma_update(None, "synchronous", "NORMAL")?;
    c.busy_timeout(std::time::Duration::from_secs(5))?;
    c.execute_batch(SCHEMA)?;
    // Extend existing databases from v0.1.0 gently.
    ensure_column(&c, "messages", "webhook", "TEXT")?;
    ensure_column(&c, "messages", "webhook_secret", "TEXT")?;
    ensure_column(&c, "messages", "image_mime", "TEXT")?;
    ensure_column(&c, "senders", "inbound", "TEXT")?;
    migrate(&c)?;
    let n: i64 = c.query_row("SELECT count(*) FROM streams", [], |r| r.get(0))?;
    if n == 0 {
        for (i, (id, push, color)) in [
            ("server", "loud", "#ff8577"),
            ("agents", "loud", "#9d8cff"),
            ("cameras", "silent", "#ffc857"),
            ("backups", "silent", "#6ee7b7"),
            ("updates", "off", "#5cc8ff"),
        ]
        .iter()
        .enumerate()
        {
            c.execute("INSERT INTO streams(id,name,push,color,pos) VALUES(?1,?1,?2,?3,?4)", params![id, push, color, i as i64])?;
        }
    }
    Ok(c)
}

/// Brings an older database up to date. `user_version` counts the steps already applied.
fn migrate(c: &Connection) -> rusqlite::Result<()> {
    let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 1 {
        // Stored values used to be German. A database created back then keeps 'laut' as the column
        // default, which does not matter because every insert names the push mode.
        c.execute_batch(
            "UPDATE streams SET push = CASE push WHEN 'laut' THEN 'loud' WHEN 'leise' THEN 'silent' WHEN 'aus' THEN 'off' ELSE push END;
             UPDATE messages SET answer = json_set(answer, '$.action', 'read')
               WHERE actions = '{}' AND json_extract(answer, '$.action') = 'Gelesen';
             PRAGMA user_version = 1;",
        )?;
    }
    Ok(())
}

pub fn get_setting(c: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    c.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0)).optional()
}
pub fn set_setting(c: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    c.execute("INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2", params![key, value])?;
    Ok(())
}

// ---------- Streams ----------
#[derive(Serialize, Clone)]
pub struct Stream {
    pub id: String,
    pub name: String,
    pub push: String,
    pub color: String,
}
pub fn streams(c: &Connection) -> rusqlite::Result<Vec<Stream>> {
    let mut q = c.prepare("SELECT id,name,push,color FROM streams ORDER BY pos, id")?;
    q.query_map([], |r| Ok(Stream { id: r.get(0)?, name: r.get(1)?, push: r.get(2)?, color: r.get(3)? }))?.collect()
}
pub fn stream(c: &Connection, id: &str) -> rusqlite::Result<Option<Stream>> {
    Ok(streams(c)?.into_iter().find(|s| s.id == id))
}
pub fn create_stream(c: &Connection, id: &str, name: &str, push: &str, color: &str) -> Result<Stream, String> {
    if stream(c, id).map_err(|e| e.to_string())?.is_some() {
        return Err(format!("stream {id} already exists"));
    }
    let pos: i64 = c.query_row("SELECT COALESCE(MAX(pos), -1) + 1 FROM streams", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    c.execute("INSERT INTO streams(id,name,push,color,pos) VALUES(?1,?2,?3,?4,?5)", params![id, name, push, color, pos]).map_err(|e| e.to_string())?;
    Ok(Stream { id: id.into(), name: name.into(), push: push.into(), color: color.into() })
}
pub fn update_stream(c: &Connection, id: &str, name: &str, push: &str, color: &str) -> rusqlite::Result<Option<Stream>> {
    let n = c.execute("UPDATE streams SET name=?2, push=?3, color=?4 WHERE id=?1", params![id, name, push, color])?;
    if n == 0 {
        return Ok(None);
    }
    stream(c, id)
}
pub fn delete_stream(c: &Connection, id: &str) -> Result<bool, String> {
    let used: i64 = c.query_row("SELECT count(*) FROM messages WHERE stream=?1", [id], |r| r.get(0)).map_err(|e| e.to_string())?;
    if used > 0 {
        return Err("stream still has messages in the inbox or history".into());
    }
    let n = c.execute("DELETE FROM streams WHERE id=?1", [id]).map_err(|e| e.to_string())?;
    Ok(n > 0)
}

// ---------- Senders ----------
pub struct Sender {
    pub id: i64,
    pub name: String,
    pub streams: Vec<String>,
    pub hooks: Vec<String>,
}

#[derive(Serialize, Clone)]
pub struct SenderInfo {
    pub id: i64,
    pub name: String,
    pub streams: Vec<String>,
    pub hooks: Vec<String>,
    /// Mapping for incoming webhooks, exactly as entered (JSON).
    pub inbound: Option<String>,
    pub created_at: i64,
    pub revoked_at: Option<i64>,
    pub last_used_at: Option<i64>,
}

pub fn create_sender(c: &Connection, name: &str, streams: &[String], hooks: &[String]) -> Result<(i64, String), String> {
    if name.is_empty() || streams.is_empty() {
        return Err("a name and at least one stream are required".into());
    }
    for s in streams {
        if stream(c, s).map_err(|e| e.to_string())?.is_none() {
            return Err(format!("stream {s} does not exist"));
        }
    }
    for h in hooks {
        if !(h.starts_with("https://") || h.starts_with("http://")) {
            return Err(format!("webhook prefix must start with http:// or https://: {h}"));
        }
    }
    let token = format!("jo_{}", random_id(32));
    c.execute(
        "INSERT INTO senders(name,token_hash,streams,hooks,created_at) VALUES(?1,?2,?3,?4,?5)",
        params![name, hash(&token), serde_json::to_string(streams).unwrap(), serde_json::to_string(hooks).unwrap(), now()],
    )
    .map_err(|e| e.to_string())?;
    Ok((c.last_insert_rowid(), token))
}

pub fn update_sender(c: &Connection, id: i64, streams: &[String], hooks: &[String]) -> Result<Option<SenderInfo>, String> {
    if streams.is_empty() {
        return Err("at least one stream is required".into());
    }
    for s in streams {
        if stream(c, s).map_err(|e| e.to_string())?.is_none() {
            return Err(format!("stream {s} does not exist"));
        }
    }
    for h in hooks {
        if !(h.starts_with("https://") || h.starts_with("http://")) {
            return Err(format!("webhook prefix must start with http:// or https://: {h}"));
        }
    }
    let n = c
        .execute("UPDATE senders SET streams=?2, hooks=?3 WHERE id=?1", params![id, serde_json::to_string(streams).unwrap(), serde_json::to_string(hooks).unwrap()])
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Ok(None);
    }
    Ok(list_senders_full(c).map_err(|e| e.to_string())?.into_iter().find(|s| s.id == id))
}

pub fn sender_by_token(c: &Connection, token: &str) -> rusqlite::Result<Option<Sender>> {
    let s = c
        .query_row("SELECT id,name,streams,hooks FROM senders WHERE token_hash=?1 AND revoked_at IS NULL", [hash(token)], |r| {
            let streams: String = r.get(2)?;
            let hooks: String = r.get(3)?;
            Ok(Sender {
                id: r.get(0)?,
                name: r.get(1)?,
                streams: serde_json::from_str(&streams).unwrap_or_default(),
                hooks: serde_json::from_str(&hooks).unwrap_or_default(),
            })
        })
        .optional()?;
    if let Some(s) = &s {
        c.execute("UPDATE senders SET last_used_at=?1 WHERE id=?2", params![now(), s.id])?;
    }
    Ok(s)
}

pub fn inbound(c: &Connection, sender_id: i64) -> rusqlite::Result<Option<String>> {
    c.query_row("SELECT inbound FROM senders WHERE id=?1", [sender_id], |r| r.get(0))
}

pub fn set_inbound(c: &Connection, sender_id: i64, mapping: Option<&str>) -> rusqlite::Result<usize> {
    c.execute("UPDATE senders SET inbound=?2 WHERE id=?1", params![sender_id, mapping])
}

pub fn list_senders(c: &Connection) -> rusqlite::Result<Vec<(String, String, bool)>> {
    let mut q = c.prepare("SELECT name,streams,revoked_at IS NOT NULL FROM senders ORDER BY id")?;
    q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()
}

pub fn list_senders_full(c: &Connection) -> rusqlite::Result<Vec<SenderInfo>> {
    let mut q = c.prepare("SELECT id,name,streams,hooks,created_at,revoked_at,last_used_at,inbound FROM senders ORDER BY id DESC")?;
    q.query_map([], |r| {
        let streams: String = r.get(2)?;
        let hooks: String = r.get(3)?;
        Ok(SenderInfo {
            id: r.get(0)?,
            name: r.get(1)?,
            streams: serde_json::from_str(&streams).unwrap_or_default(),
            hooks: serde_json::from_str(&hooks).unwrap_or_default(),
            created_at: r.get(4)?,
            revoked_at: r.get(5)?,
            last_used_at: r.get(6)?,
            inbound: r.get(7)?,
        })
    })?
    .collect()
}

pub fn revoke_sender(c: &Connection, name: &str) -> rusqlite::Result<usize> {
    c.execute("UPDATE senders SET revoked_at=?1 WHERE name=?2 AND revoked_at IS NULL", params![now(), name])
}

pub fn revoke_sender_by_id(c: &Connection, id: i64) -> rusqlite::Result<usize> {
    c.execute("UPDATE senders SET revoked_at=?1 WHERE id=?2 AND revoked_at IS NULL", params![now(), id])
}

// ---------- Messages ----------
#[derive(Serialize, Clone)]
pub struct Msg {
    pub id: String,
    pub stream: String,
    pub sender: String,
    #[serde(skip)]
    pub sender_id: i64,
    pub key: Option<String>,
    pub title: String,
    pub body: String,
    pub body_html: String,
    pub link: Option<String>,
    pub value: Option<String>,
    pub priority: String,
    pub actions: Value,
    pub status: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub expires_at: Option<i64>,
    pub answered_at: Option<i64>,
    pub answer: Option<Value>,
    pub has_image: bool,
    #[serde(skip)]
    pub answer_id: Option<String>,
    #[serde(skip)]
    pub webhook: Option<String>,
    #[serde(skip)]
    pub webhook_secret: Option<String>,
    #[serde(skip)]
    pub image_mime: Option<String>,
}

const COLS: &str = "m.id,m.stream,s.name,m.sender_id,m.key,m.title,m.body,m.body_html,m.link,m.value,m.priority,m.actions,m.status,m.created_at,m.updated_at,m.expires_at,m.answered_at,m.answer,m.answer_id,m.webhook,m.webhook_secret,m.image_mime";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Msg> {
    let actions: String = r.get(11)?;
    let answer: Option<String> = r.get(17)?;
    let image_mime: Option<String> = r.get(21)?;
    Ok(Msg {
        id: r.get(0)?,
        stream: r.get(1)?,
        sender: r.get(2)?,
        sender_id: r.get(3)?,
        key: r.get(4)?,
        title: r.get(5)?,
        body: r.get(6)?,
        body_html: r.get(7)?,
        link: r.get(8)?,
        value: r.get(9)?,
        priority: r.get(10)?,
        actions: serde_json::from_str(&actions).unwrap_or(Value::Null),
        status: r.get(12)?,
        created_at: r.get(13)?,
        updated_at: r.get(14)?,
        expires_at: r.get(15)?,
        answered_at: r.get(16)?,
        answer: answer.and_then(|a| serde_json::from_str(&a).ok()),
        has_image: image_mime.is_some(),
        answer_id: r.get(18)?,
        webhook: r.get(19)?,
        webhook_secret: r.get(20)?,
        image_mime,
    })
}

pub fn get(c: &Connection, id: &str) -> rusqlite::Result<Option<Msg>> {
    c.query_row(&format!("SELECT {COLS} FROM messages m JOIN senders s ON s.id=m.sender_id WHERE m.id=?1"), [id], row).optional()
}

pub fn open_messages(c: &Connection) -> rusqlite::Result<Vec<Msg>> {
    let mut q = c.prepare(&format!("SELECT {COLS} FROM messages m JOIN senders s ON s.id=m.sender_id WHERE m.status='open' ORDER BY m.created_at DESC, m.rowid DESC"))?;
    q.query_map([], row)?.collect()
}

pub fn history_messages(c: &Connection, stream_filter: Option<&str>, status_filter: Option<&str>, before: Option<i64>, limit: usize) -> rusqlite::Result<(Vec<Msg>, bool)> {
    let cap = limit.clamp(1, 100) as i64;
    let mut q = c.prepare(&format!(
        "SELECT {COLS} FROM messages m JOIN senders s ON s.id=m.sender_id
         WHERE m.status<>'open'
           AND (?1 IS NULL OR m.stream=?1)
           AND (?2 IS NULL OR m.status=?2)
           AND (?3 IS NULL OR m.updated_at<?3)
         ORDER BY m.updated_at DESC, m.rowid DESC
         LIMIT ?4"
    ))?;
    let mut items: Vec<Msg> = q.query_map(params![stream_filter, status_filter, before, cap + 1], row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = items.len() as i64 > cap;
    if has_more {
        items.pop();
    }
    Ok((items, has_more))
}

pub fn open_by_key(c: &Connection, sender_id: i64, key: &str) -> rusqlite::Result<Option<String>> {
    c.query_row("SELECT id FROM messages WHERE sender_id=?1 AND key=?2 AND status='open'", params![sender_id, key], |r| r.get(0)).optional()
}

pub struct NewMsg {
    pub stream: String,
    pub key: Option<String>,
    pub title: String,
    pub body: String,
    pub body_html: String,
    pub link: Option<String>,
    pub value: Option<String>,
    pub priority: String,
    pub actions: Value,
    pub expires_at: Option<i64>,
    pub webhook: Option<String>,
    pub webhook_secret: Option<String>,
    pub image_mime: Option<String>,
}

pub fn insert(c: &Connection, sender_id: i64, m: &NewMsg) -> rusqlite::Result<String> {
    let id = random_id(9);
    let t = now();
    c.execute(
        "INSERT INTO messages(id,stream,sender_id,key,title,body,body_html,link,value,priority,actions,created_at,updated_at,expires_at,webhook,webhook_secret,image_mime)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?12,?13,?14,?15,?16)",
        params![
            id,
            m.stream,
            sender_id,
            m.key,
            m.title,
            m.body,
            m.body_html,
            m.link,
            m.value,
            m.priority,
            m.actions.to_string(),
            t,
            m.expires_at,
            m.webhook,
            m.webhook_secret,
            m.image_mime,
        ],
    )?;
    Ok(id)
}

/// Same key or PATCH, message still open: replace the content instead of creating a new one.
pub fn update_open(c: &Connection, id: &str, m: &NewMsg) -> rusqlite::Result<usize> {
    c.execute(
        "UPDATE messages SET stream=?2,title=?3,body=?4,body_html=?5,link=?6,value=?7,priority=?8,actions=?9,expires_at=?10,webhook=?11,webhook_secret=?12,image_mime=COALESCE(?13, image_mime),updated_at=?14
         WHERE id=?1 AND status='open'",
        params![
            id,
            m.stream,
            m.title,
            m.body,
            m.body_html,
            m.link,
            m.value,
            m.priority,
            m.actions.to_string(),
            m.expires_at,
            m.webhook,
            m.webhook_secret,
            m.image_mime,
            now(),
        ],
    )
}

pub fn set_image_mime(c: &Connection, id: &str, sender_id: i64, mime: Option<&str>) -> rusqlite::Result<usize> {
    c.execute("UPDATE messages SET image_mime=?3, updated_at=?4 WHERE id=?1 AND sender_id=?2 AND status='open'", params![id, sender_id, mime, now()])
}

/// Marks overdue messages as "expired" and returns the newly expired ones (e.g. for webhooks).
pub fn expire_due(c: &Connection) -> rusqlite::Result<Vec<Msg>> {
    let t = now();
    let mut q = c.prepare("SELECT id FROM messages WHERE status='open' AND expires_at IS NOT NULL AND expires_at<=?1")?;
    let ids: Vec<String> = q.query_map([t], |r| r.get(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let mut expired = Vec::with_capacity(ids.len());
    for id in ids {
        let n = c.execute("UPDATE messages SET status='expired', updated_at=?2 WHERE id=?1 AND status='open'", params![id, t])?;
        if n == 1 {
            if let Some(m) = get(c, &id)? {
                expired.push(m);
            }
        }
    }
    Ok(expired)
}

/// The sender withdraws ("withdrawn") or reports done ("resolved"). Open messages only.
pub fn close(c: &Connection, id: &str, sender_id: i64, status: &str) -> rusqlite::Result<usize> {
    c.execute("UPDATE messages SET status=?3, updated_at=?4 WHERE id=?1 AND sender_id=?2 AND status='open'", params![id, sender_id, status, now()])
}

pub enum Answered {
    Ok(Msg),
    /// Another answer was faster; the valid one is in the message.
    Conflict(Msg),
    Expired(Msg),
    NotFound,
}

/// Exactly one answer counts: a single UPDATE that only matches an open, unexpired message.
pub fn answer(c: &Connection, id: &str, answer_id: &str, answer: &Value) -> rusqlite::Result<(Answered, bool)> {
    let t = now();
    let n = c.execute(
        "UPDATE messages SET status='answered', answer=?2, answer_id=?3, answered_at=?4, updated_at=?4
         WHERE id=?1 AND status='open' AND (expires_at IS NULL OR expires_at>?4)",
        params![id, answer.to_string(), answer_id, t],
    )?;
    let _ = expire_due(c)?;
    let Some(m) = get(c, id)? else { return Ok((Answered::NotFound, false)) };
    let res = if n == 1 || (m.status == "answered" && m.answer_id.as_deref() == Some(answer_id)) {
        Answered::Ok(m)
    } else if m.status == "expired" {
        Answered::Expired(m)
    } else {
        Answered::Conflict(m)
    };
    Ok((res, n == 1))
}

pub fn badge(c: &Connection) -> rusqlite::Result<i64> {
    c.query_row("SELECT count(*) FROM messages m JOIN streams s ON s.id=m.stream WHERE m.status='open' AND s.push<>'off'", [], |r| r.get(0))
}

// ---------- Push subscriptions ----------
#[derive(Serialize, Clone)]
pub struct Sub {
    pub endpoint: String,
    #[serde(skip)]
    pub p256dh: String,
    #[serde(skip)]
    pub auth: String,
    pub label: String,
    pub seen_at: i64,
    pub last_ok_at: Option<i64>,
    pub last_error: Option<String>,
    pub gone_at: Option<i64>,
}

pub fn upsert_sub(c: &Connection, endpoint: &str, p256dh: &str, auth: &str, label: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO push_subscriptions(endpoint,p256dh,auth,label,created_at,seen_at) VALUES(?1,?2,?3,?4,?5,?5)
         ON CONFLICT(endpoint) DO UPDATE SET p256dh=?2, auth=?3, label=CASE WHEN push_subscriptions.label='' THEN ?4 ELSE push_subscriptions.label END, seen_at=?5, gone_at=NULL",
        params![endpoint, p256dh, auth, label, now()],
    )?;
    Ok(())
}

pub fn rename_sub(c: &Connection, endpoint: &str, label: &str) -> rusqlite::Result<usize> {
    c.execute("UPDATE push_subscriptions SET label=?2 WHERE endpoint=?1", params![endpoint, label])
}

pub fn delete_sub(c: &Connection, endpoint: &str) -> rusqlite::Result<usize> {
    c.execute("DELETE FROM push_subscriptions WHERE endpoint=?1", [endpoint])
}

pub fn subs(c: &Connection, include_gone: bool) -> rusqlite::Result<Vec<Sub>> {
    let mut q = c.prepare("SELECT endpoint,p256dh,auth,label,seen_at,last_ok_at,last_error,gone_at FROM push_subscriptions WHERE ?1 OR gone_at IS NULL ORDER BY created_at")?;
    q.query_map([include_gone], |r| {
        Ok(Sub { endpoint: r.get(0)?, p256dh: r.get(1)?, auth: r.get(2)?, label: r.get(3)?, seen_at: r.get(4)?, last_ok_at: r.get(5)?, last_error: r.get(6)?, gone_at: r.get(7)? })
    })?
    .collect()
}

pub fn sub_result(c: &Connection, endpoint: &str, ok: bool, gone: bool, error: Option<&str>) -> rusqlite::Result<()> {
    let t = now();
    if ok {
        c.execute("UPDATE push_subscriptions SET last_ok_at=?2, last_error=NULL WHERE endpoint=?1", params![endpoint, t])?;
    } else {
        c.execute(
            "UPDATE push_subscriptions SET last_error=?2, gone_at=CASE WHEN ?3 THEN ?4 ELSE gone_at END WHERE endpoint=?1",
            params![endpoint, error, gone, t],
        )?;
    }
    Ok(())
}

// ---------- Sessions ----------
pub fn create_session(c: &Connection) -> rusqlite::Result<String> {
    let id = random_id(32);
    let t = now();
    c.execute("INSERT INTO sessions(id_hash,created_at,expires_at) VALUES(?1,?2,?3)", params![hash(&id), t, t + 90 * 86400])?;
    c.execute("DELETE FROM sessions WHERE expires_at<?1", [t])?;
    Ok(id)
}
pub fn session_valid(c: &Connection, id: &str) -> rusqlite::Result<bool> {
    Ok(c.query_row("SELECT 1 FROM sessions WHERE id_hash=?1 AND expires_at>?2", params![hash(id), now()], |_| Ok(())).optional()?.is_some())
}
pub fn delete_session(c: &Connection, id: &str) -> rusqlite::Result<usize> {
    c.execute("DELETE FROM sessions WHERE id_hash=?1", [hash(id)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn german_values_are_migrated() {
        let dir = std::env::temp_dir().join(format!("jo-test-migrate-{}", random_id(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("jo.db");
        {
            let c = open(&path).unwrap();
            c.execute_batch(
                "UPDATE streams SET push = CASE id WHEN 'server' THEN 'laut' WHEN 'backups' THEN 'leise' ELSE 'aus' END;
                 INSERT INTO senders(id,name,token_hash,streams,created_at) VALUES(1,'s','h','[]',0);
                 INSERT INTO messages(id,stream,sender_id,title,status,created_at,updated_at,answer)
                   VALUES('info','server',1,'t','answered',0,0,'{\"action\":\"Gelesen\",\"selected\":[],\"text\":null}');
                 INSERT INTO messages(id,stream,sender_id,title,actions,status,created_at,updated_at,answer)
                   VALUES('button','server',1,'t','{\"buttons\":[{\"label\":\"Gelesen\",\"danger\":false}]}','answered',0,0,'{\"action\":\"Gelesen\",\"selected\":[],\"text\":null}');
                 PRAGMA user_version = 0;",
            )
            .unwrap();
        }
        let c = open(&path).unwrap();
        let push = |id: &str| stream(&c, id).unwrap().unwrap().push;
        assert_eq!((push("server"), push("backups"), push("updates")), ("loud".into(), "silent".into(), "off".into()));
        assert_eq!(get(&c, "info").unwrap().unwrap().answer.unwrap()["action"], "read");
        assert_eq!(get(&c, "button").unwrap().unwrap().answer.unwrap()["action"], "Gelesen", "a sender's own button label stays as it is");
    }
}
