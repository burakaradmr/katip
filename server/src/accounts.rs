//! Accounts: email + password (Argon2id), and opaque session tokens (stored as SHA-256).

use anyhow::{bail, ensure, Context, Result};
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
           created_at INTEGER NOT NULL);",
    )?;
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

/// Returns the user id when the password matches.
pub fn login(conn: &Connection, email: &str, pw: &str) -> Result<String> {
    let row: Option<(String, Vec<u8>, Vec<u8>)> = conn
        .query_row("SELECT id, pw_salt, pw_hash FROM users WHERE email = ?1", [email.trim()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let (id, salt, hash) = row.context("e-posta veya şifre yanlış")?;
    ensure!(hash_pw(pw, &salt)? == hash, "e-posta veya şifre yanlış");
    Ok(id)
}

pub fn new_session(conn: &Connection, user_id: &str) -> Result<String> {
    let token = hex::encode(rand::random::<[u8; 32]>());
    conn.execute(
        "INSERT INTO sessions (token_hash, user_id, created_at) VALUES (?1, ?2, ?3)",
        params![token_hash(&token), user_id, now_ms()],
    )?;
    Ok(token)
}

/// (user id, email) for a live session token.
pub fn session_user(conn: &Connection, token: &str) -> Result<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT u.id, u.email FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?1",
            [token_hash(token)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

pub fn logout(conn: &Connection, token: &str) -> Result<()> {
    conn.execute("DELETE FROM sessions WHERE token_hash = ?1", [token_hash(token)])?;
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
        let t = new_session(&conn, &id).unwrap();
        assert_eq!(session_user(&conn, &t).unwrap().unwrap().0, id);
        assert!(session_user(&conn, "baska").unwrap().is_none());
        logout(&conn, &t).unwrap();
        assert!(session_user(&conn, &t).unwrap().is_none());
    }
}
