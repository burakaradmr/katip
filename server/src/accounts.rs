//! Accounts: email + password (Argon2id), and opaque session tokens (stored as SHA-256).

use anyhow::{bail, ensure, Result};
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

pub fn open(path: &std::path::Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS users (
           id TEXT PRIMARY KEY,
           email TEXT NOT NULL UNIQUE COLLATE NOCASE,
           pw_salt BLOB NOT NULL,
           pw_hash BLOB NOT NULL,
           created_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS sessions (
           token_hash TEXT PRIMARY KEY,
           user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
           created_at INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS shares (
           token TEXT PRIMARY KEY,
           user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
           meeting_id TEXT NOT NULL,
           created_at INTEGER NOT NULL,
           UNIQUE (user_id, meeting_id));
         -- Monthly allowance on the server's own API keys (see charge_audio).
         CREATE TABLE IF NOT EXISTS usage (
           user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
           month TEXT NOT NULL,
           audio_ms INTEGER NOT NULL DEFAULT 0,
           chats INTEGER NOT NULL DEFAULT 0,
           PRIMARY KEY (user_id, month));
         CREATE TABLE IF NOT EXISTS limits (
           user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
           minutes INTEGER NOT NULL,
           chats INTEGER NOT NULL);",
    )?;
    // 'app': the app's own sign-in; 'mcp': a key for Claude, good only at /api/mcp;
    // 'media': a key for <audio> URLs, good only at /api/audio and for MEDIA_TTL.
    let has_kind: bool = conn.query_row("SELECT count(*) FROM pragma_table_info('sessions') WHERE name = 'kind'", [], |r| r.get(0))?;
    if !has_kind {
        conn.execute_batch("ALTER TABLE sessions ADD COLUMN kind TEXT NOT NULL DEFAULT 'app'")?;
    }
    Ok(conn)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

fn hash_pw(pw: &str, salt: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![0u8; 32];
    argon2::Argon2::default()
        .hash_password_into(pw.as_bytes(), salt, &mut out)
        .map_err(|e| anyhow::anyhow!("argon2: {e}"))?;
    Ok(out)
}

fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

pub fn user_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?)
}

pub fn register(conn: &Connection, email: &str, pw: &str) -> Result<String> {
    let email = email.trim();
    ensure!(email.contains('@') && email.len() <= 200, "geçerli bir e-posta gir");
    ensure!(pw.chars().count() >= 8, "şifre en az 8 karakter olmalı");
    let exists: Option<String> =
        conn.query_row("SELECT id FROM users WHERE email = ?1", [email], |r| r.get(0)).optional()?;
    if exists.is_some() {
        bail!("bu e-posta zaten kayıtlı");
    }
    let id = uuid::Uuid::now_v7().to_string();
    let salt: [u8; 16] = rand::random();
    conn.execute(
        "INSERT INTO users (id, email, pw_salt, pw_hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, email, salt.to_vec(), hash_pw(pw, &salt)?, now_ms()],
    )?;
    Ok(id)
}

/// (user id, salt, hash) for an email, read under the accounts lock; `verify` runs without it.
pub type Credentials = Option<(String, Vec<u8>, Vec<u8>)>;

pub fn credentials(conn: &Connection, email: &str) -> Result<Credentials> {
    Ok(conn
        .query_row("SELECT id, pw_salt, pw_hash FROM users WHERE email = ?1", [email.trim()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?)
}

/// The user id when the password matches. An unknown email costs the same hashing time, so
/// timing does not tell which emails have accounts.
pub fn verify(cred: Credentials, pw: &str) -> Result<String> {
    let Some((id, salt, hash)) = cred else {
        let _ = hash_pw(pw, &[0u8; 16]);
        bail!("e-posta veya şifre yanlış");
    };
    ensure!(hash_pw(pw, &salt)? == hash, "e-posta veya şifre yanlış");
    Ok(id)
}

/// Returns the user id when the password matches.
pub fn login(conn: &Connection, email: &str, pw: &str) -> Result<String> {
    verify(credentials(conn, email)?, pw)
}

pub fn new_session(conn: &Connection, user_id: &str, kind: &str) -> Result<String> {
    let token = hex::encode(rand::random::<[u8; 32]>());
    conn.execute(
        "INSERT INTO sessions (token_hash, user_id, created_at, kind) VALUES (?1, ?2, ?3, ?4)",
        params![token_hash(&token), user_id, now_ms(), kind],
    )?;
    Ok(token)
}

pub const MEDIA_TTL_MS: i64 = 12 * 3600 * 1000;

/// A key for the user's audio URLs; expired ones are dropped on the way.
pub fn media_key(conn: &Connection, user_id: &str) -> Result<String> {
    conn.execute("DELETE FROM sessions WHERE kind = 'media' AND created_at < ?1", [now_ms() - MEDIA_TTL_MS])?;
    new_session(conn, user_id, "media")
}

/// (user id, email) for a live session token of this kind.
pub fn session_user(conn: &Connection, token: &str, kind: &str) -> Result<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT u.id, u.email FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = ?1 AND s.kind = ?2 AND (s.kind <> 'media' OR s.created_at > ?3)",
            params![token_hash(token), kind, now_ms() - MEDIA_TTL_MS],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// Ends every MCP key of a user; returns how many there were.
pub fn revoke_mcp(conn: &Connection, user_id: &str) -> Result<usize> {
    Ok(conn.execute("DELETE FROM sessions WHERE user_id = ?1 AND kind = 'mcp'", [user_id])?)
}

/// Ends the session and the user's audio keys (an audio URL left in a shared browser's
/// history stops working; other devices fetch a new key on their next 401).
pub fn logout(conn: &Connection, token: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM sessions WHERE kind = 'media' AND user_id = (SELECT user_id FROM sessions WHERE token_hash = ?1)",
        [token_hash(token)],
    )?;
    conn.execute("DELETE FROM sessions WHERE token_hash = ?1", [token_hash(token)])?;
    Ok(())
}

/// The read-only link token of a meeting, if it is shared.
pub fn share_token(conn: &Connection, user_id: &str, meeting_id: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row("SELECT token FROM shares WHERE user_id = ?1 AND meeting_id = ?2", [user_id, meeting_id], |r| r.get(0))
        .optional()?)
}

/// Shares a meeting (keeping an existing link) or stops sharing it. Returns the token when shared.
pub fn set_shared(conn: &Connection, user_id: &str, meeting_id: &str, on: bool) -> Result<Option<String>> {
    if !on {
        conn.execute("DELETE FROM shares WHERE user_id = ?1 AND meeting_id = ?2", [user_id, meeting_id])?;
        return Ok(None);
    }
    if let Some(t) = share_token(conn, user_id, meeting_id)? {
        return Ok(Some(t));
    }
    let token = hex::encode(rand::random::<[u8; 16]>());
    conn.execute(
        "INSERT INTO shares (token, user_id, meeting_id, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![token, user_id, meeting_id, now_ms()],
    )?;
    Ok(Some(token))
}

/// (user id, meeting id) behind a share link.
pub fn shared(conn: &Connection, token: &str) -> Result<Option<(String, String)>> {
    Ok(conn
        .query_row("SELECT user_id, meeting_id FROM shares WHERE token = ?1", [token], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?)
}

// Quota: an account that uses the server's own Deepgram or Claude key (no key of its own) has a
// monthly allowance of transcribed minutes and chat questions. The month is the server's local
// calendar month (TZ in the image).
const MONTH: &str = "strftime('%Y-%m', 'now', 'localtime')";

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct Usage {
    pub audio_ms: i64,
    pub chats: i64,
    pub minutes_limit: i64,
    pub chats_limit: i64,
}

fn env_limit(var: &str, default: i64) -> i64 {
    std::env::var(var).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

/// This month's use and the account's limits: its own (set with `katip-server limits`), else
/// KATIP_FREE_MINUTES / KATIP_FREE_CHATS, else 60 minutes and 100 questions.
pub fn usage(conn: &Connection, user_id: &str) -> Result<Usage> {
    let (audio_ms, chats) = conn
        .query_row(&format!("SELECT audio_ms, chats FROM usage WHERE user_id = ?1 AND month = {MONTH}"), [user_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .unwrap_or((0, 0));
    let own: Option<(i64, i64)> =
        conn.query_row("SELECT minutes, chats FROM limits WHERE user_id = ?1", [user_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let (minutes_limit, chats_limit) = own.unwrap_or_else(|| (env_limit("KATIP_FREE_MINUTES", 60), env_limit("KATIP_FREE_CHATS", 100)));
    Ok(Usage { audio_ms, chats, minutes_limit, chats_limit })
}

fn add_usage(conn: &Connection, user_id: &str, audio_ms: i64, chats: i64) -> Result<()> {
    conn.execute(
        &format!(
            "INSERT INTO usage (user_id, month, audio_ms, chats) VALUES (?1, {MONTH}, max(?2, 0), ?3)
             ON CONFLICT (user_id, month) DO UPDATE SET audio_ms = max(audio_ms + ?2, 0), chats = chats + ?3"
        ),
        params![user_id, audio_ms, chats],
    )?;
    Ok(())
}

fn whole_minutes(ms: i64) -> i64 {
    (ms + 59_999) / 60_000
}

/// Counts a recording against the month's minutes, or refuses it whole when it does not fit
/// (it is then never sent to Deepgram).
pub fn charge_audio(conn: &Connection, user_id: &str, ms: i64) -> Result<()> {
    let u = usage(conn, user_id)?;
    let left = u.minutes_limit * 60_000 - u.audio_ms;
    ensure!(
        ms <= left,
        "Bu ayki kayıt hakkın yetmiyor: bu kayıt {} dk, kalan {} dk (aylık {} dk). Ayarlar'dan kendi Deepgram anahtarını ekleyebilir ya da ay başını bekleyebilirsin.",
        whole_minutes(ms),
        left.max(0) / 60_000,
        u.minutes_limit
    );
    add_usage(conn, user_id, ms, 0)
}

/// Gives back a charge whose transcript did not come (Deepgram failed or was unreachable).
pub fn refund_audio(conn: &Connection, user_id: &str, ms: i64) -> Result<()> {
    add_usage(conn, user_id, -ms, 0)
}

/// Whether any recording time is left this month.
pub fn minutes_left(conn: &Connection, user_id: &str) -> Result<bool> {
    let u = usage(conn, user_id)?;
    Ok(u.audio_ms < u.minutes_limit * 60_000)
}

pub fn charge_chat(conn: &Connection, user_id: &str) -> Result<()> {
    let u = usage(conn, user_id)?;
    ensure!(
        u.chats < u.chats_limit,
        "Bu ayki {} soruluk sohbet hakkın doldu. Ayarlar'dan kendi Claude anahtarını ekleyebilir ya da ay başını bekleyebilirsin.",
        u.chats_limit
    );
    add_usage(conn, user_id, 0, 1)
}

/// Gives back a question Claude did not answer.
pub fn refund_chat(conn: &Connection, user_id: &str) -> Result<()> {
    add_usage(conn, user_id, 0, -1)
}

/// An account's own monthly limits (a paid plan), by email.
pub fn set_limits(conn: &Connection, email: &str, minutes: i64, chats: i64) -> Result<()> {
    ensure!(minutes >= 0 && chats >= 0, "limitler eksi olamaz");
    let n = conn.execute(
        "INSERT INTO limits (user_id, minutes, chats) SELECT id, ?2, ?3 FROM users WHERE email = ?1
         ON CONFLICT (user_id) DO UPDATE SET minutes = excluded.minutes, chats = excluded.chats",
        params![email.trim(), minutes, chats],
    )?;
    ensure!(n == 1, "böyle bir hesap yok: {email}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_login_session() {
        let dir = std::env::temp_dir().join(format!("katip-acc-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = open(&dir.join("a.db")).unwrap();
        assert!(register(&conn, "kisa", "12345678").is_err());
        assert!(register(&conn, "a@b.c", "kisa").is_err());
        let id = register(&conn, "A@b.c", "dogru-sifre").unwrap();
        assert!(register(&conn, "a@B.c", "baska-sifre").is_err(), "email is case-insensitive");
        assert!(login(&conn, "a@b.c", "yanlis-sifre").is_err());
        assert_eq!(login(&conn, " a@b.c ", "dogru-sifre").unwrap(), id);
        let t = new_session(&conn, &id, "app").unwrap();
        assert_eq!(session_user(&conn, &t, "app").unwrap().unwrap().0, id);
        assert!(session_user(&conn, "baska", "app").unwrap().is_none());
        logout(&conn, &t).unwrap();
        assert!(session_user(&conn, &t, "app").unwrap().is_none());

        let k = new_session(&conn, &id, "mcp").unwrap();
        assert!(session_user(&conn, &k, "app").unwrap().is_none(), "an MCP key is not an app session");
        assert_eq!(session_user(&conn, &k, "mcp").unwrap().unwrap().0, id);
        assert_eq!(revoke_mcp(&conn, &id).unwrap(), 1);
        let m = media_key(&conn, &id).unwrap();
        assert!(session_user(&conn, &m, "app").unwrap().is_none());
        assert!(session_user(&conn, &m, "media").unwrap().is_some());
        conn.execute("UPDATE sessions SET created_at = 0 WHERE kind = 'media'", []).unwrap();
        assert!(session_user(&conn, &m, "media").unwrap().is_none(), "media keys expire");
        assert!(session_user(&conn, &k, "mcp").unwrap().is_none());
        open(&dir.join("a.db")).unwrap(); // reopening an existing database migrates nothing twice

        let s = set_shared(&conn, &id, "m1", true).unwrap().unwrap();
        assert_eq!(set_shared(&conn, &id, "m1", true).unwrap().unwrap(), s, "sharing again keeps the link");
        assert_eq!(shared(&conn, &s).unwrap(), Some((id.clone(), "m1".into())));
        assert_eq!(set_shared(&conn, &id, "m1", false).unwrap(), None);
        assert!(shared(&conn, &s).unwrap().is_none());
        assert!(share_token(&conn, &id, "m1").unwrap().is_none());
    }

    #[test]
    fn monthly_allowance() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("a.db")).unwrap();
        let id = register(&conn, "q@x.local", "dogru-sifre").unwrap();
        set_limits(&conn, "Q@x.local", 10, 2).unwrap();
        assert!(set_limits(&conn, "yok@x.local", 1, 1).is_err());

        charge_audio(&conn, &id, 6 * 60_000).unwrap();
        let e = charge_audio(&conn, &id, 5 * 60_000).unwrap_err().to_string();
        assert!(e.contains("bu kayıt 5 dk, kalan 4 dk"), "{e}");
        assert_eq!(usage(&conn, &id).unwrap().audio_ms, 6 * 60_000, "a refused recording costs nothing");
        charge_audio(&conn, &id, 4 * 60_000).unwrap();
        assert!(!minutes_left(&conn, &id).unwrap());
        refund_audio(&conn, &id, 4 * 60_000).unwrap();
        assert!(minutes_left(&conn, &id).unwrap());

        charge_chat(&conn, &id).unwrap();
        refund_chat(&conn, &id).unwrap();
        charge_chat(&conn, &id).unwrap();
        charge_chat(&conn, &id).unwrap();
        assert!(charge_chat(&conn, &id).is_err());
        assert_eq!(usage(&conn, &id).unwrap(), Usage { audio_ms: 6 * 60_000, chats: 2, minutes_limit: 10, chats_limit: 2 });

        // Last month's use does not count.
        conn.execute("UPDATE usage SET month = '2000-01'", []).unwrap();
        assert_eq!(usage(&conn, &id).unwrap().chats, 0);
        open(&dir.path().join("a.db")).unwrap();
    }
}
