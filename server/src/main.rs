//! Katip server: accounts, one SQLite library per user, uploads processed by the same
//! stages as the desktop app, and the web/iPhone (PWA) build of the same UI.
//!
//! The library code is the desktop app's own modules, compiled in by path, so both sides
//! share one schema and one pipeline.
#![allow(dead_code)] // the shared modules carry desktop-only helpers

#[path = "../../app/src-tauri/src/brain.rs"]
mod brain;
#[path = "../../app/src-tauri/src/db.rs"]
mod db;
#[path = "../../app/src-tauri/src/llm.rs"]
mod llm;
#[path = "../../app/src-tauri/src/mcp.rs"]
mod mcp;
#[path = "../../app/src-tauri/src/settings.rs"]
mod settings;
#[path = "../../app/src-tauri/src/stages.rs"]
mod stages;
#[path = "../../app/src-tauri/src/stt.rs"]
mod stt;
#[path = "../../app/src-tauri/src/wav.rs"]
mod wav;

mod accounts;
mod rpc;
mod voice;

use anyhow::Context;
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{sse, IntoResponse, Response, Sse},
    routing::{get, post},
    Json, Router,
};
use futures_util::{Stream, StreamExt};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use settings::Settings;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, mpsc};
use tower_http::services::{ServeDir, ServeFile};

pub struct User {
    pub id: String,
    pub dir: PathBuf,
    pub db: Mutex<Connection>,
    pub settings: Mutex<Settings>,
}

impl User {
    /// The user's own key, else the server's (env).
    pub fn key(&self, provider: &str) -> Option<String> {
        self.own_key(provider).or_else(|| server_key(provider))
    }

    fn own_key(&self, provider: &str) -> Option<String> {
        let keys: Value = std::fs::read_to_string(self.dir.join("keys.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        keys[provider].as_str().filter(|k| !k.is_empty()).map(String::from)
    }

    /// Whether this account spends the server's own key for the provider, and so has a monthly
    /// allowance for it (accounts::usage).
    pub fn on_server_key(&self, provider: &str) -> bool {
        self.own_key(provider).is_none() && server_key(provider).is_some()
    }

    pub fn llm_mode(&self) -> llm::Mode {
        // No Claude CLI on the server: API key, or demo notes.
        match self.key("anthropic") {
            Some(k) => llm::Mode::Api(k),
            None => llm::Mode::Demo,
        }
    }
}

fn server_key(provider: &str) -> Option<String> {
    std::env::var(format!("{}_API_KEY", provider.to_uppercase())).ok().filter(|k| !k.is_empty())
}

#[derive(Clone, Serialize)]
pub struct Event {
    #[serde(skip)]
    pub user: String,
    pub name: &'static str,
    pub payload: Value,
}

pub struct Server {
    pub data: PathBuf,
    pub accounts: Mutex<Connection>,
    pub users: Mutex<HashMap<String, Arc<User>>>,
    pub events: broadcast::Sender<Event>,
    pub queue: mpsc::UnboundedSender<(Arc<User>, String)>,
    pub invite: Option<String>,
    /// Failed sign-ins per email: (count, first failure). In memory; a restart forgets them.
    pub login_fails: Mutex<HashMap<String, (u32, std::time::Instant)>>,
    #[cfg(feature = "voice")]
    pub voice: Option<voice::Extractor>,
}

type Srv = Arc<Server>;

impl Server {
    pub fn user(&self, id: &str) -> anyhow::Result<Arc<User>> {
        // Held while opening: parallel first requests of a new user would each run the
        // migrations on the same file, and all but one fail ("table already exists").
        let mut users = self.users.lock().unwrap();
        if let Some(u) = users.get(id) {
            return Ok(u.clone());
        }
        let dir = self.data.join("users").join(id);
        std::fs::create_dir_all(dir.join("audio"))?;
        let u = Arc::new(User {
            id: id.to_string(),
            db: Mutex::new(db::open(&dir.join("katip.db"))?),
            settings: Mutex::new(Settings::load(&dir.join("settings.json"))),
            dir,
        });
        users.insert(id.to_string(), u.clone());
        Ok(u)
    }

    pub fn emit(&self, user: &User, name: &'static str, payload: Value) {
        let _ = self.events.send(Event { user: user.id.clone(), name, payload });
    }

    pub fn enqueue(&self, user: &Arc<User>, meeting: &str) {
        let _ = self.queue.send((user.clone(), meeting.to_string()));
        self.emit(user, "meeting:status", json!(meeting));
    }
}

/// An error the UI shows as text (Tauri commands reject with a string too).
pub struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        ApiError(StatusCode::BAD_REQUEST, format!("{e:#}"))
    }
}

fn unauthorized() -> ApiError {
    ApiError(StatusCode::UNAUTHORIZED, "oturum geçersiz, yeniden giriş yap".into())
}

/// Bearer token from the header. Only /api/events takes the app token as `?token=`
/// (EventSource cannot set headers), and /api/audio a short-lived media key: elsewhere a
/// token in the URL would end up in proxy logs.
fn token(headers: &HeaderMap) -> Option<&str> {
    headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "))
}

fn auth(srv: &Server, headers: &HeaderMap) -> Result<Arc<User>, ApiError> {
    session(srv, token(headers), "app")
}

fn session(srv: &Server, token: Option<&str>, kind: &str) -> Result<Arc<User>, ApiError> {
    let t = token.ok_or_else(unauthorized)?;
    let (id, _) = accounts::session_user(&srv.accounts.lock().unwrap(), t, kind)?.ok_or_else(unauthorized)?;
    Ok(srv.user(&id)?)
}

#[derive(Deserialize)]
struct Credentials {
    email: String,
    password: String,
    invite: Option<String>,
}

async fn register(State(srv): State<Srv>, Json(c): Json<Credentials>) -> Result<Json<Value>, ApiError> {
    let conn = srv.accounts.lock().unwrap();
    // With KATIP_INVITE set, every sign-up needs it; without, only the first account is open.
    let ok = match srv.invite.as_deref() {
        Some(i) => Some(i) == c.invite.as_deref().map(str::trim),
        None => accounts::user_count(&conn)? == 0,
    };
    if !ok {
        return Err(ApiError(StatusCode::FORBIDDEN, "kayıt için davet kodu gerekli".into()));
    }
    let id = accounts::register(&conn, &c.email, &c.password)?;
    let token = accounts::new_session(&conn, &id, "app")?;
    Ok(Json(json!({ "token": token, "email": c.email.trim() })))
}

/// After this many wrong passwords for one email, sign-in waits LOCKOUT. Per email, not per
/// IP: behind the proxy every request comes from the same address.
const MAX_FAILS: u32 = 5;
const LOCKOUT: std::time::Duration = std::time::Duration::from_secs(15 * 60);

async fn login(State(srv): State<Srv>, Json(c): Json<Credentials>) -> Result<Json<Value>, ApiError> {
    let key = c.email.trim().to_lowercase();
    {
        // Counted before the check, so parallel guesses cannot all slip in under the limit.
        let mut fails = srv.login_fails.lock().unwrap();
        fails.retain(|_, (_, at)| at.elapsed() < LOCKOUT);
        let f = fails.entry(key.clone()).or_insert((0, std::time::Instant::now()));
        if f.0 >= MAX_FAILS {
            return Err(ApiError(StatusCode::TOO_MANY_REQUESTS, "çok fazla hatalı deneme; 15 dakika sonra yeniden dene".into()));
        }
        f.0 += 1;
    }
    // Argon2 runs off the async threads and without the accounts lock every request needs.
    let cred = accounts::credentials(&srv.accounts.lock().unwrap(), &c.email)?;
    let pw = c.password.clone();
    let id = tokio::task::spawn_blocking(move || accounts::verify(cred, &pw))
        .await
        .map_err(anyhow::Error::from)?
        .map_err(|e| ApiError(StatusCode::UNAUTHORIZED, format!("{e:#}")))?;
    srv.login_fails.lock().unwrap().remove(&key);
    let token = accounts::new_session(&srv.accounts.lock().unwrap(), &id, "app")?;
    Ok(Json(json!({ "token": token, "email": c.email.trim() })))
}

async fn me(State(srv): State<Srv>, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    let t = token(&headers).ok_or_else(unauthorized)?;
    let (_, email) = accounts::session_user(&srv.accounts.lock().unwrap(), t, "app")?.ok_or_else(unauthorized)?;
    Ok(Json(json!({ "email": email })))
}

async fn logout(State(srv): State<Srv>, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    if let Some(t) = token(&headers) {
        accounts::logout(&srv.accounts.lock().unwrap(), t)?;
    }
    Ok(Json(json!(null)))
}

/// A shared meeting for anyone with the link: title, date, notes, tasks and who took part.
async fn share(State(srv): State<Srv>, Path(token): Path<String>) -> Result<Json<Value>, ApiError> {
    let not_found = || ApiError(StatusCode::NOT_FOUND, "bu bağlantı artık geçerli değil".into());
    let (uid, mid) = accounts::shared(&srv.accounts.lock().unwrap(), &token)?.ok_or_else(not_found)?;
    let user = srv.user(&uid)?;
    let m = db::get_meeting(&user.db.lock().unwrap(), &mid)?.ok_or_else(not_found)?;
    Ok(Json(json!({
        "title": m.row.title,
        "started_at": m.row.started_at,
        "ended_at": m.row.ended_at,
        "summary_md": m.summary_md,
        "speakers": m.speakers.iter().map(|s| &s.name).collect::<Vec<_>>(),
        "tasks": m.tasks.iter().map(|t| json!({ "text": t.text, "done": t.done, "assignee": t.assignee, "due": t.due })).collect::<Vec<_>>(),
    })))
}

/// A key for Claude's MCP connection: its own session, so signing out of the app does not cut
/// it, and good only at /api/mcp. Ended with the revoke_mcp command.
async fn mcp_token(State(srv): State<Srv>, headers: HeaderMap) -> Result<Json<Value>, ApiError> {
    let user = auth(&srv, &headers)?;
    Ok(Json(json!(accounts::new_session(&srv.accounts.lock().unwrap(), &user.id, "mcp")?)))
}

/// MCP over Streamable HTTP: one JSON-RPC message per POST, answered with plain JSON.
async fn mcp_http(State(srv): State<Srv>, headers: HeaderMap, Json(msg): Json<Value>) -> Result<Response, ApiError> {
    let user = session(&srv, token(&headers), "mcp")?;
    user.db.clear_poison();
    let reply = mcp::handle(&user.db.lock().unwrap(), &msg);
    if matches!(msg["params"]["name"].as_str(), Some("add_task" | "set_task_done" | "set_task_due")) {
        srv.emit(&user, "meeting:status", Value::Null);
    }
    Ok(match reply {
        Some(r) => Json(r).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    })
}

async fn rpc_handler(
    State(srv): State<Srv>,
    Path(cmd): Path<String>,
    headers: HeaderMap,
    args: Option<Json<Value>>,
) -> Result<Response, ApiError> {
    let user = auth(&srv, &headers)?;
    let args = args.map(|Json(v)| v).unwrap_or(Value::Null);
    rpc::call(&srv, &user, &cmd, &args).await
}

/// Raw audio from the phone (webm/mp4) or the desktop (16 kHz WAV). Converted to WAV,
/// stored, and queued like a finished desktop recording. Returns the meeting id.
async fn upload(
    State(srv): State<Srv>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    body: Body,
) -> Result<Json<Value>, ApiError> {
    let user = auth(&srv, &headers)?;
    let source = match q.get("source").map(String::as_str) {
        Some("online") => "online",
        _ => "in_person",
    };
    let ext = q.get("ext").map(String::as_str).unwrap_or("webm");
    // The demuxer is fixed per extension: left to probe, ffmpeg would also follow a playlist
    // (HLS, concat) to local files or URLs.
    let demuxer = match ext {
        "wav" => "wav",
        "webm" => "matroska",
        "mp4" | "m4a" | "mov" => "mov",
        "ogg" | "opus" => "ogg",
        "mp3" => "mp3",
        "aac" => "aac",
        "flac" => "flac",
        _ => return Err(anyhow::anyhow!("desteklenmeyen ses biçimi").into()),
    };
    // `id`: a meeting started with start_recording, or the desktop's own id for its recording
    // (so a retried upload finds it instead of making a second meeting); otherwise a new one.
    let existing = q.get("id").cloned();
    let mut known = false;
    if let Some(id) = &existing {
        let (status, audio) = {
            let conn = user.db.lock().unwrap();
            (db::get_meeting(&conn, id)?.map(|m| m.row.status), db::audio_path(&conn, id).ok().flatten().filter(|p| !p.is_empty()))
        };
        match (status.as_deref(), audio) {
            // Waiting for its audio; 'failed' too, as an abandoned recording is marked after a day.
            (Some("recording" | "failed"), None) => known = true,
            // Already here: a retry after the reply was lost.
            (Some(_), Some(_)) => return Ok(Json(json!(id))),
            (None, _) if !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => {}
            _ => return Err(anyhow::anyhow!("bu toplantıya ses yüklenemez").into()),
        }
    }
    let id = existing.clone().unwrap_or_else(db::new_id);
    let audio = user.dir.join("audio");
    // Per-request temp names: a retry sent while the first upload still streams must not
    // write into the same file.
    let nonce = db::new_id();
    let raw = audio.join(format!("{id}.{nonce}.upload.{ext}"));
    let tmp = audio.join(format!("{id}.{nonce}.wav"));
    let wav = audio.join(format!("{id}.wav"));

    save_body(body, &raw).await?;

    // The desktop's own recording (sent with its id) passes as it is: two channels, you and
    // the others. Anything else is rewritten: another WAV's odd header would break its length
    // and speaker clips, and a stereo file's two channels would each be transcribed, twice over.
    if ext == "wav" && existing.is_some() && plain_wav(&raw) {
        tokio::fs::rename(&raw, &tmp).await.map_err(anyhow::Error::from)?;
    } else {
        // 16 kHz PCM with a plain 44-byte header, which wav::extract_clip expects.
        let out = tokio::process::Command::new("ffmpeg")
            .args(["-nostdin", "-y", "-protocol_whitelist", "file", "-f", demuxer, "-i"])
            .arg(&raw)
            .args(["-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le", "-map_metadata", "-1", "-fflags", "+bitexact", "-flags:a", "+bitexact"])
            .arg(&tmp)
            .output()
            .await;
        let _ = tokio::fs::remove_file(&raw).await;
        let out = out.context("ffmpeg çalıştırılamadı")?;
        if !out.status.success() {
            let _ = tokio::fs::remove_file(&tmp).await;
            let msg = String::from_utf8_lossy(&out.stderr);
            return Err(anyhow::anyhow!("ses dönüştürülemedi: {}", msg.lines().last().unwrap_or("")).into());
        }
    }

    let duration_ms = wav_duration_ms(&tmp).unwrap_or(0);
    {
        let conn = user.db.lock().unwrap();
        // The other of two parallel uploads got here first: keep its meeting.
        if !known && db::get_meeting(&conn, &id)?.is_some() {
            drop(conn);
            let _ = std::fs::remove_file(&tmp);
            return Ok(Json(json!(id)));
        }
        std::fs::rename(&tmp, &wav).map_err(anyhow::Error::from)?;
        if known {
            conn.execute("UPDATE meetings SET audio_path = ?2 WHERE id = ?1", rusqlite::params![id, wav.to_string_lossy()])
                .map_err(anyhow::Error::from)?;
        } else {
            db::create_meeting(&conn, &id, source, &wav.to_string_lossy())?;
        }
        let param = |k: &str| q.get(k).and_then(|s| s.parse::<i64>().ok());
        // An uploaded file knows when it was saved (`ended_at`), roughly when its recording ended.
        // A client clock a little ahead would put it in the future: capped at now.
        let ended_at = param("ended_at").map(|t| t.min(db::now_ms())).filter(|&t| t > duration_ms);
        let started_at: i64 = match (param("started_at"), ended_at) {
            (Some(t), _) => t,
            (None, Some(end)) => end - duration_ms,
            _ => conn.query_row("SELECT started_at FROM meetings WHERE id = ?1", [&id], |r| r.get(0)).map_err(anyhow::Error::from)?,
        };
        db::finish_recording(&conn, &id)?;
        conn.execute(
            "UPDATE meetings SET started_at = ?2, ended_at = ?3 WHERE id = ?1",
            rusqlite::params![id, started_at, started_at + duration_ms],
        )
        .map_err(anyhow::Error::from)?;
    }
    srv.enqueue(&user, &id);
    Ok(Json(json!(id)))
}

/// The audio of a meeting moved in with the import_meeting command. Written once: a retry
/// after a cut-off upload starts over, a finished file is never replaced.
async fn import_audio(
    State(srv): State<Srv>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    body: Body,
) -> Result<Json<Value>, ApiError> {
    let user = auth(&srv, &headers)?;
    let id = q.get("id").cloned().unwrap_or_default();
    let path: String = user
        .db
        .lock()
        .unwrap()
        .query_row("SELECT audio_path FROM meetings WHERE id = ?1", [&id], |r| r.get(0))
        .map_err(|_| anyhow::anyhow!("toplantı yok"))?;
    let path = std::path::PathBuf::from(path);
    if path.exists() {
        return Ok(Json(json!(false)));
    }
    let part = path.with_extension("part");
    save_body(body, &part).await?;
    tokio::fs::rename(&part, &path).await.map_err(anyhow::Error::from)?;
    srv.emit(&user, "meeting:status", json!(id));
    Ok(Json(json!(true)))
}

/// Uploads are capped so that one account cannot fill the disk; about 9 hours of the
/// desktop's two-channel 16 kHz WAV. A cut-off or oversized upload leaves no file.
const MAX_UPLOAD: u64 = 2 << 30;

async fn save_body(body: Body, path: &std::path::Path) -> Result<(), ApiError> {
    let res: anyhow::Result<()> = async {
        let mut file = tokio::fs::File::create(path).await?;
        let mut stream = body.into_data_stream();
        let mut n = 0u64;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| anyhow::anyhow!("yükleme kesildi: {e}"))?;
            n += chunk.len() as u64;
            anyhow::ensure!(n <= MAX_UPLOAD, "kayıt çok büyük (en fazla 2 GB)");
            tokio::io::AsyncWriteExt::write_all(&mut file, &chunk).await?;
        }
        // tokio finishes a write in the background: without this the last chunk may still be
        // on its way when ffmpeg, the header check or the length check reads the file.
        tokio::io::AsyncWriteExt::flush(&mut file).await?;
        Ok(())
    }
    .await;
    if res.is_err() {
        let _ = tokio::fs::remove_file(path).await;
    }
    Ok(res?)
}

/// A meeting's recording for the player, with Range requests for seeking.
async fn audio(
    State(srv): State<Srv>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    req: axum::extract::Request,
) -> Result<Response, ApiError> {
    let user = match q.get("token") {
        Some(t) => session(&srv, Some(t), "media")?,
        None => auth(&srv, &headers)?,
    };
    let path = db::audio_path(&user.db.lock().unwrap(), &id).ok().flatten().map(PathBuf::from);
    // Only files in the user's own folder (paths are written by this server, but still).
    let path = path.filter(|p| p.starts_with(&user.dir) && p.is_file()).ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "kayıt yok".into()))?;
    let res = ServeFile::new(path).try_call(req).await.map_err(anyhow::Error::from)?;
    Ok(res.map(Body::new).into_response())
}

/// A WAV as this app writes it: 16-bit PCM right after a 44-byte header.
fn plain_wav(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut h = [0u8; 44];
    let read = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut h));
    read.is_ok()
        && &h[0..4] == b"RIFF"
        && &h[8..16] == b"WAVEfmt "
        && h[16..20] == 16u32.to_le_bytes()
        && h[20..22] == 1u16.to_le_bytes()
        && h[34..36] == 16u16.to_le_bytes()
        && &h[36..40] == b"data"
}

fn wav_duration_ms(path: &std::path::Path) -> Option<i64> {
    use std::io::Read;
    let mut h = [0u8; 44];
    std::fs::File::open(path).ok()?.read_exact(&mut h).ok()?;
    let byte_rate = u32::from_le_bytes(h[28..32].try_into().ok()?) as i64;
    let len = std::fs::metadata(path).ok()?.len() as i64 - 44;
    (byte_rate > 0).then(|| len * 1000 / byte_rate)
}

/// Server-sent events for one user: the same names the desktop app emits.
async fn events(
    State(srv): State<Srv>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Result<Sse<impl Stream<Item = Result<sse::Event, std::convert::Infallible>>>, ApiError> {
    let user = session(&srv, token(&headers).or(q.get("token").map(String::as_str)), "app")?;
    let rx = tokio_stream::wrappers::BroadcastStream::new(srv.events.subscribe());
    let stream = rx.filter_map(move |e| {
        let uid = user.id.clone();
        async move {
            let e = e.ok().filter(|e| e.user == uid)?;
            Some(Ok(sse::Event::default().event(e.name).data(e.payload.to_string())))
        }
    });
    Ok(Sse::new(stream).keep_alive(sse::KeepAlive::default()))
}

fn spawn_worker(srv: Srv, mut rx: mpsc::UnboundedReceiver<(Arc<User>, String)>) {
    tokio::spawn(async move {
        // One lane per user: their meetings run in order, while one user's long recording
        // does not hold up everyone else's.
        // shortcut: lanes live as long as the server; fine for a few accounts, reap idle ones if there are many.
        let mut lanes: HashMap<String, mpsc::UnboundedSender<String>> = HashMap::new();
        while let Some((user, id)) = rx.recv().await {
            let lane = lanes.entry(user.id.clone()).or_insert_with(|| {
                let (tx, mut jobs) = mpsc::unbounded_channel::<String>();
                let (srv, user) = (srv.clone(), user.clone());
                tokio::spawn(async move {
                    while let Some(id) = jobs.recv().await {
                        run_job(&srv, &user, id).await;
                    }
                });
                tx
            });
            let _ = lane.send(id);
        }
    });
}

async fn run_job(srv: &Srv, user: &Arc<User>, id: String) {
    // Each meeting in its own task: a panic in one must not stop the queue.
    if let Err(e) = tokio::spawn(process(srv.clone(), user.clone(), id.clone())).await {
        eprintln!("[{}] {id}: iş çöktü: {e}", user.id);
        let conn = user.db.lock().unwrap_or_else(|p| p.into_inner());
        let _ = db::set_status(&conn, &id, "failed", Some("beklenmeyen bir hata oluştu"));
        drop(conn);
        user.db.clear_poison();
        srv.emit(user, "meeting:status", json!(id));
    }
}

async fn process(srv: Srv, user: Arc<User>, id: String) {
    let notify = || srv.emit(&user, "meeting:status", json!(id));
    #[cfg(feature = "voice")]
    let voices = |m: &str| -> anyhow::Result<()> {
        let Some(ex) = &srv.voice else { return Ok(()) };
        // Seconds of CPU per meeting: let the runtime move other users' requests off this thread.
        tokio::task::block_in_place(|| -> anyhow::Result<()> {
            voice::embed_meeting(ex, &user.db, m)?;
            voice::match_meeting(&user.db.lock().unwrap(), m)?;
            Ok(())
        })
    };
    #[cfg(feature = "voice")]
    let match_voices: Option<&(dyn Fn(&str) -> anyhow::Result<()> + Sync)> = Some(&voices);
    #[cfg(not(feature = "voice"))]
    let match_voices = None;
    let cx = stages::Ctx {
        db: &user.db,
        settings: user.settings.lock().unwrap().clone(),
        deepgram_key: user.key("deepgram"),
        llm: user.llm_mode(),
        notify: &notify,
        match_voices,
    };
    let charged = match charge_transcript(&srv, &user, &id) {
        Ok(ms) => ms,
        Err(e) => {
            let _ = db::set_status(&user.db.lock().unwrap(), &id, "failed", Some(&format!("{e:#}")));
            notify();
            return;
        }
    };
    if let Err(e) = stages::run(&cx, &id).await {
        eprintln!("[{}] {id}: {e:#}", user.id);
    }
    let transcribed = db::stage_status(&user.db.lock().unwrap(), &id, "transcript").is_ok_and(|s| s == "done");
    if charged > 0 && !transcribed {
        let _ = accounts::refund_audio(&srv.accounts.lock().unwrap(), &user.id, charged);
    }
}

/// A transcript on the server's Deepgram key counts against the month's minutes; one that does
/// not fit is refused before any audio is sent. Returns the milliseconds charged.
fn charge_transcript(srv: &Server, user: &User, id: &str) -> anyhow::Result<i64> {
    if !user.on_server_key("deepgram") {
        return Ok(0);
    }
    let path = {
        let conn = user.db.lock().unwrap();
        if matches!(db::stage_status(&conn, id, "transcript")?.as_str(), "done" | "skipped") {
            return Ok(0);
        }
        db::audio_path(&conn, id)?.filter(|p| !p.is_empty())
    };
    // No audio: the transcript stage itself says so.
    let Some(ms) = path.and_then(|p| wav_duration_ms(std::path::Path::new(&p))) else { return Ok(0) };
    accounts::charge_audio(&srv.accounts.lock().unwrap(), &user.id, ms)?;
    Ok(ms)
}

/// After a restart: queue every meeting that did not finish.
fn resume(srv: &Server) -> anyhow::Result<()> {
    let Ok(dirs) = std::fs::read_dir(srv.data.join("users")) else { return Ok(()) };
    for d in dirs.flatten() {
        let user = srv.user(&d.file_name().to_string_lossy())?;
        // A browser recording whose audio never came within a day: failed, not "recording" forever.
        user.db.lock().unwrap().execute(
            "UPDATE meetings SET status = 'failed', error = 'Ses yüklenmedi' WHERE status = 'recording' AND coalesce(audio_path, '') = '' AND started_at < ?1",
            [db::now_ms() - 24 * 3600 * 1000],
        ).map_err(anyhow::Error::from)?;
        let list = db::unfinished(&user.db.lock().unwrap())?;
        // 'recording' here is a browser recording still waiting for its upload, which
        // queues it itself; queued now it would fail for want of audio and refuse the upload.
        for (id, _) in list.into_iter().filter(|(_, status)| status != "recording") {
            srv.enqueue(&user, &id);
        }
    }
    Ok(())
}

fn new_server(data: PathBuf, invite: Option<String>) -> anyhow::Result<(Srv, mpsc::UnboundedReceiver<(Arc<User>, String)>)> {
    std::fs::create_dir_all(&data)?;
    let (queue, rx) = mpsc::unbounded_channel();
    let srv = Arc::new(Server {
        accounts: Mutex::new(accounts::open(&data.join("accounts.db"))?),
        data,
        users: Mutex::new(HashMap::new()),
        events: broadcast::channel(256).0,
        queue,
        invite,
        login_fails: Mutex::new(HashMap::new()),
        #[cfg(feature = "voice")]
        voice: match std::env::var("KATIP_VOICE_MODEL") {
            Ok(m) => Some(voice::Extractor::load(&m)?),
            Err(_) => None,
        },
    });
    Ok((srv, rx))
}

fn router(srv: Srv, web: &std::path::Path) -> Router {
    let cors = tower_http::cors::CorsLayer::new()
        .allow_origin(tower_http::cors::Any)
        .allow_methods(tower_http::cors::Any)
        .allow_headers(tower_http::cors::Any);
    Router::new()
        .route("/api/auth/register", post(register))
        .route("/api/auth/login", post(login))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/me", get(me))
        .route("/api/auth/mcp_token", post(mcp_token))
        .route("/api/mcp", post(mcp_http))
        .route("/api/share/{token}", get(share))
        .route("/api/rpc/{cmd}", post(rpc_handler))
        .route("/api/upload", post(upload).layer(DefaultBodyLimit::disable()))
        .route("/api/import_audio", post(import_audio).layer(DefaultBodyLimit::disable()))
        .route("/api/events", get(events))
        .route("/api/audio/{id}", get(audio))
        .layer(cors)
        .fallback_service(ServeDir::new(web).fallback(ServeFile::new(web.join("index.html"))))
        .with_state(srv)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let data = PathBuf::from(std::env::var("KATIP_DATA").unwrap_or_else(|_| "data".into()));
    // `katip-server limits <email> <minutes> <questions>`: an account's own monthly allowance.
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("limits") {
        let [_, _, email, minutes, chats] = args.as_slice() else {
            anyhow::bail!("kullanım: katip-server limits <e-posta> <dakika> <soru>");
        };
        let conn = accounts::open(&data.join("accounts.db"))?;
        accounts::set_limits(&conn, email, minutes.parse()?, chats.parse()?)?;
        println!("{email}: ayda {minutes} dk, {chats} soru");
        return Ok(());
    }
    let web = PathBuf::from(std::env::var("KATIP_WEB").unwrap_or_else(|_| "web".into()));
    let addr = std::env::var("KATIP_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let (srv, rx) = new_server(data, std::env::var("KATIP_INVITE").ok().filter(|s| !s.trim().is_empty()))?;
    spawn_worker(srv.clone(), rx);
    resume(&srv)?;
    let app = router(srv, &web);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    println!("katip-server listening on {addr}");
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;

    async fn call(app: &Router, method: &str, uri: &str, bearer: Option<&str>, body: Value) -> (StatusCode, Value) {
        let mut req = axum::http::Request::builder().method(method).uri(uri).header("content-type", "application/json");
        if let Some(t) = bearer {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let res = app.clone().oneshot(req.body(Body::from(body.to_string())).unwrap()).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    #[tokio::test]
    async fn tokens_scopes_and_isolation() {
        let dir = tempfile::tempdir().unwrap();
        let (srv, _rx) = new_server(dir.path().to_path_buf(), Some("davet".into())).unwrap();
        let app = router(srv, dir.path());
        let reg = |email: &str| json!({ "email": email, "password": "testtest123", "invite": "davet" });
        let (st, a) = call(&app, "POST", "/api/auth/register", None, reg("a@x.local")).await;
        assert_eq!(st, StatusCode::OK);
        let a = a["token"].as_str().unwrap().to_string();
        let b = call(&app, "POST", "/api/auth/register", None, reg("b@x.local")).await.1["token"].as_str().unwrap().to_string();

        // Wrong passwords: after five, even the right one waits (per email).
        let bad = json!({ "email": "B@x.local", "password": "yanlis-sifre" });
        for _ in 0..5 {
            assert_eq!(call(&app, "POST", "/api/auth/login", None, bad.clone()).await.0, StatusCode::UNAUTHORIZED);
        }
        let good = json!({ "email": "b@x.local", "password": "testtest123" });
        assert_eq!(call(&app, "POST", "/api/auth/login", None, good).await.0, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(call(&app, "POST", "/api/auth/login", None, json!({ "email": "a@x.local", "password": "testtest123" })).await.0, StatusCode::OK);

        // An MCP key works only at /api/mcp; an app session not there.
        let key = call(&app, "POST", "/api/auth/mcp_token", Some(&a), Value::Null).await.1.as_str().unwrap().to_string();
        let tools = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
        assert_eq!(call(&app, "POST", "/api/mcp", Some(&key), tools.clone()).await.0, StatusCode::OK);
        assert_eq!(call(&app, "POST", "/api/mcp", Some(&a), tools.clone()).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&app, "POST", "/api/rpc/list_meetings", Some(&key), json!({})).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&app, "POST", "/api/auth/mcp_token", Some(&key), Value::Null).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&app, "POST", "/api/rpc/list_meetings", Some(&a), json!({})).await.0, StatusCode::OK);
        // A token in the URL is not accepted outside events and audio.
        assert_eq!(call(&app, "POST", &format!("/api/rpc/list_meetings?token={a}"), None, json!({})).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&app, "POST", "/api/rpc/revoke_mcp", Some(&a), json!({})).await.1, json!(1));
        assert_eq!(call(&app, "POST", "/api/mcp", Some(&key), tools).await.0, StatusCode::UNAUTHORIZED);

        // Uploads take only audio formats.
        assert_eq!(call(&app, "POST", "/api/upload?ext=m3u8", Some(&a), Value::Null).await.0, StatusCode::BAD_REQUEST);

        // A browser recording uploads its WAV; a retry after a lost reply succeeds too; the
        // audio then streams with Range requests.
        let rec = call(&app, "POST", "/api/rpc/start_recording", Some(&a), json!({})).await.1.as_str().unwrap().to_string();
        // One second of silence: 16 kHz mono 16-bit PCM with the plain 44-byte header.
        let mut wav = Vec::new();
        wav.extend(b"RIFF");
        wav.extend((36 + 32000u32).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1u16, 1].iter().flat_map(|v| v.to_le_bytes()));
        wav.extend([16000u32, 32000].iter().flat_map(|v| v.to_le_bytes()));
        wav.extend([2u16, 16].iter().flat_map(|v| v.to_le_bytes()));
        wav.extend(b"data");
        wav.extend(32000u32.to_le_bytes());
        wav.resize(44 + 32000, 0);
        let up = |wav: Vec<u8>| {
            let req = axum::http::Request::post(format!("/api/upload?id={rec}&ext=wav")).header("authorization", format!("Bearer {a}")).body(Body::from(wav)).unwrap();
            app.clone().oneshot(req)
        };
        assert_eq!(up(wav.clone()).await.unwrap().status(), StatusCode::OK);
        assert_eq!(up(wav.clone()).await.unwrap().status(), StatusCode::OK, "a retried upload is not an error");
        // The desktop's own id: a retry returns the same meeting, not a second one; odd ids are refused.
        let desk = |id: &str, wav: Vec<u8>| {
            let req = axum::http::Request::post(format!("/api/upload?id={id}&ext=wav")).header("authorization", format!("Bearer {a}")).body(Body::from(wav)).unwrap();
            app.clone().oneshot(req)
        };
        let n = call(&app, "POST", "/api/rpc/list_meetings", Some(&a), json!({})).await.1.as_array().unwrap().len();
        assert_eq!(desk("01a2-desk", wav.clone()).await.unwrap().status(), StatusCode::OK);
        assert_eq!(desk("01a2-desk", wav.clone()).await.unwrap().status(), StatusCode::OK);
        assert_eq!(call(&app, "POST", "/api/rpc/list_meetings", Some(&a), json!({})).await.1.as_array().unwrap().len(), n + 1);
        // The library export: every meeting, without server file paths; B's export has none of A's.
        let ex = call(&app, "POST", "/api/rpc/export_library", Some(&a), json!({})).await.1;
        assert_eq!(ex["meetings"].as_array().unwrap().len(), n + 1);
        assert!(ex["meetings"][0]["meeting"].get("audio_path").is_none());
        assert_eq!(call(&app, "POST", "/api/rpc/export_library", Some(&b), json!({})).await.1["meetings"], json!([]));
        // A new meeting dated back from when its file was saved. (With an id, so the plain WAV
        // skips ffmpeg, which the test machine may not have; without one it is always converted.)
        let req = axum::http::Request::post("/api/upload?id=01a2-file&ext=wav&ended_at=1797600000000").header("authorization", format!("Bearer {a}")).body(Body::from(wav.clone())).unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        let file_id: String = serde_json::from_slice(&body).unwrap();
        let m = call(&app, "POST", "/api/rpc/get_meeting", Some(&a), json!({ "id": file_id })).await.1;
        assert_eq!((m["started_at"].as_i64(), m["ended_at"].as_i64()), (Some(1797600000000 - 1000), Some(1797600000000)));
        // Only the app's own plain WAV skips ffmpeg; one with a longer format chunk does not.
        let dir = tempfile::tempdir().unwrap();
        let (plain, odd) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
        std::fs::write(&plain, &wav).unwrap();
        let mut w18 = wav.clone();
        w18[16..20].copy_from_slice(&18u32.to_le_bytes());
        std::fs::write(&odd, &w18).unwrap();
        assert!(plain_wav(&plain) && !plain_wav(&odd));
        assert_eq!(desk("..%2Fx", wav).await.unwrap().status(), StatusCode::BAD_REQUEST);
        // "Sil" on the phone's copy keeps a meeting whose audio did arrive, and drops an empty one.
        assert_eq!(call(&app, "POST", "/api/rpc/discard_recording", Some(&a), json!({ "id": rec })).await.1, json!(false));
        let empty = call(&app, "POST", "/api/rpc/start_recording", Some(&a), json!({})).await.1.as_str().unwrap().to_string();
        assert_eq!(call(&app, "POST", "/api/rpc/discard_recording", Some(&a), json!({ "id": empty })).await.1, json!(true));
        assert_eq!(call(&app, "POST", "/api/rpc/get_meeting", Some(&a), json!({ "id": empty })).await.1, Value::Null);
        let ma = call(&app, "POST", "/api/rpc/media_key", Some(&a), json!({})).await.1.as_str().unwrap().to_string();
        let req = axum::http::Request::get(format!("/api/audio/{rec}?token={ma}")).header("range", "bytes=0-43").body(Body::empty()).unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(&axum::body::to_bytes(res.into_body(), 100).await.unwrap()[..4], b"RIFF");

        // A meeting of A: B cannot reach its audio; a deleted meeting's share link is gone.
        let id = call(&app, "POST", "/api/rpc/start_recording", Some(&a), json!({})).await.1.as_str().unwrap().to_string();
        let (mb, ma) = (
            call(&app, "POST", "/api/rpc/media_key", Some(&b), json!({})).await.1.as_str().unwrap().to_string(),
            call(&app, "POST", "/api/rpc/media_key", Some(&a), json!({})).await.1.as_str().unwrap().to_string(),
        );
        assert_eq!(call(&app, "GET", &format!("/api/audio/{id}?token={mb}"), None, Value::Null).await.0, StatusCode::NOT_FOUND);
        assert_eq!(call(&app, "GET", &format!("/api/audio/{id}?token={b}"), None, Value::Null).await.0, StatusCode::UNAUTHORIZED, "no app token in URLs");
        assert_eq!(call(&app, "POST", "/api/rpc/list_meetings", Some(&ma), json!({})).await.0, StatusCode::UNAUTHORIZED);
        assert_eq!(call(&app, "GET", &format!("/api/audio/{id}"), None, Value::Null).await.0, StatusCode::UNAUTHORIZED);
        let share = call(&app, "POST", "/api/rpc/share_meeting", Some(&a), json!({ "id": id, "on": true })).await.1.as_str().unwrap().to_string();
        assert_eq!(call(&app, "GET", &format!("/api/share/{share}"), None, Value::Null).await.0, StatusCode::OK);
        call(&app, "POST", "/api/rpc/delete_meeting", Some(&a), json!({ "id": id })).await;
        assert_eq!(call(&app, "GET", &format!("/api/share/{share}"), None, Value::Null).await.0, StatusCode::NOT_FOUND);
    }
}
