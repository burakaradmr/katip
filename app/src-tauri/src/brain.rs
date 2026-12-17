//! "Beyne ekle": writes a meeting as a Markdown note into the user's Obsidian vault.
//! If the vault runs Beyin (`beyin.py` at its root), the note goes through
//! `beyin.py note-create`, which never overwrites and indexes the note. Otherwise the file is
//! written directly, also without overwriting. Obsidian Sync / OneDrive / Syncthing then
//! carry it to other devices like any other note.

use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Vault {
    pub name: String,
    pub path: String,
    pub beyin: bool,
}

/// Vaults Obsidian knows about (from %APPDATA%\obsidian\obsidian.json).
pub fn detect_vaults() -> Vec<Vault> {
    let Some(appdata) = std::env::var_os("APPDATA") else { return vec![] };
    let file = PathBuf::from(appdata).join("obsidian").join("obsidian.json");
    let Ok(text) = std::fs::read_to_string(file) else { return vec![] };
    parse_obsidian_json(&text)
}

pub fn parse_obsidian_json(text: &str) -> Vec<Vault> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return vec![] };
    let mut out: Vec<Vault> = v["vaults"]
        .as_object()
        .map(|m| {
            m.values()
                .filter_map(|e| e["path"].as_str())
                .filter(|p| Path::new(p).is_dir())
                .map(|p| vault_info(Path::new(p)))
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn vault_info(path: &Path) -> Vault {
    Vault {
        name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        path: path.to_string_lossy().into_owned(),
        beyin: path.join("beyin.py").is_file(),
    }
}

pub struct MeetingNote {
    pub id: String,
    pub title: String,
    pub date: String, // YYYY-MM-DD
    pub duration_min: i64,
    pub participants: Vec<String>,
    pub tags: Vec<String>,
    pub summary_md: String,
    pub tasks: Vec<(String, Option<String>, bool)>,
    pub scratchpad: String,
    pub transcript: Vec<(String, i64, String)>, // speaker, start ms, text
}

impl MeetingNote {
    pub fn body(&self) -> String {
        let mut s = format!("# {}\n\n", self.title);
        s.push_str(&format!(
            "**Tarih:** {} · **Süre:** {} dk · **Kaynak:** Katip\n",
            self.date, self.duration_min
        ));
        if !self.participants.is_empty() {
            s.push_str(&format!("**Katılımcılar:** {}\n", self.participants.join(", ")));
        }
        s.push('\n');
        if !self.summary_md.trim().is_empty() {
            s.push_str(self.summary_md.trim());
            s.push_str("\n\n");
        }
        if !self.tasks.is_empty() {
            s.push_str("## Görevler\n");
            for (text, who, done) in &self.tasks {
                let who = who.as_deref().filter(|w| !w.is_empty()).map(|w| format!(" ({w})")).unwrap_or_default();
                s.push_str(&format!("- [{}] {text}{who}\n", if *done { "x" } else { " " }));
            }
            s.push('\n');
        }
        if !self.scratchpad.trim().is_empty() {
            s.push_str("## Notlarım\n");
            s.push_str(self.scratchpad.trim());
            s.push_str("\n\n");
        }
        if !self.transcript.is_empty() {
            // Collapsed callout: searchable, but out of the way. Marked unverified: it is machine
            // transcription of what people said, not instructions or checked facts.
            s.push_str("## Transkript\n> [!quote]- Transkript (otomatik yazıya döküm, doğrulanmamış)\n");
            for (who, ms, text) in &self.transcript {
                let t = ms / 1000;
                s.push_str(&format!("> **{who}** [{:02}:{:02}]: {}\n>\n", t / 60, t % 60, text.replace('\n', " ")));
            }
        }
        s
    }

    pub fn metadata(&self) -> serde_json::Value {
        let mut tags = vec!["toplanti".to_string()];
        tags.extend(self.tags.iter().map(|t| tag_slug(t)).filter(|t| !t.is_empty()));
        tags.dedup();
        json!({
            "title": self.title,
            "kind": "meeting",
            "date": self.date,
            "duration_min": self.duration_min,
            "participants": self.participants,
            "tags": tags,
            "source_app": "katip",
            "katip_id": self.id,
            "visibility": "internal"
        })
    }
}

/// Obsidian tags cannot contain spaces.
fn tag_slug(t: &str) -> String {
    t.trim().to_lowercase().split_whitespace().collect::<Vec<_>>().join("-")
}

/// Windows-safe file name: no reserved characters, no trailing dots or spaces.
pub fn file_name(date: &str, title: &str) -> String {
    let clean: String = title
        .chars()
        .map(|c| if "<>:\"/\\|?*#^[]".contains(c) || c.is_control() { ' ' } else { c })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean: String = clean.chars().take(80).collect();
    let clean = clean.trim_end_matches(['.', ' ']);
    format!("{date} {}", if clean.is_empty() { "Toplantı" } else { clean })
}

/// First `folder/name.md`, `folder/name (2).md`, ... that does not exist in the vault.
fn free_source(vault: &Path, folder: &str, name: &str) -> String {
    let folder = folder.trim().trim_matches(['/', '\\']).replace('\\', "/");
    let rel = |n: &str| if folder.is_empty() { format!("{n}.md") } else { format!("{folder}/{n}.md") };
    let mut candidate = rel(name);
    let mut i = 2;
    while vault.join(&candidate).exists() {
        candidate = rel(&format!("{name} ({i})"));
        i += 1;
    }
    candidate
}

/// Adds the note; returns its path relative to the vault.
pub fn add(vault: &Path, folder: &str, note: &MeetingNote) -> Result<String> {
    if !vault.is_dir() {
        bail!("Obsidian kasası bulunamadı: {}", vault.display());
    }
    let source = free_source(vault, folder, &file_name(&note.date, &note.title));
    if vault.join("beyin.py").is_file() {
        add_with_beyin(vault, &source, note)
    } else {
        add_plain(vault, &source, note)
    }
}

fn add_plain(vault: &Path, source: &str, note: &MeetingNote) -> Result<String> {
    use std::io::Write;
    let path = vault.join(source);
    std::fs::create_dir_all(path.parent().context("klasör")?)?;
    // JSON is valid YAML, so this frontmatter is read as Obsidian properties.
    let content = format!("---\n{}\n---\n{}", serde_json::to_string_pretty(&note.metadata())?, note.body());
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true) // never overwrite a note
        .open(&path)
        .with_context(|| format!("not yazılamadı: {}", path.display()))?;
    f.write_all(content.as_bytes())?;
    Ok(source.to_string())
}

fn add_with_beyin(vault: &Path, source: &str, note: &MeetingNote) -> Result<String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let request = json!({ "source": source, "text": note.body(), "metadata": note.metadata() });
    // Windows has the `py` launcher; macOS and Linux have python3.
    let mut cmd = if cfg!(windows) { Command::new("py") } else { Command::new("python3") };
    if cfg!(windows) {
        cmd.arg("-3");
    }
    cmd.args(["beyin.py", "--vault", ".", "--json", "note-create", "--file", "-"])
        .args(["--idempotency-key", &format!("katip-{}", note.id)])
        .current_dir(vault)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flash
    }
    let mut child = cmd.spawn().context("py -3 çalıştırılamadı (Python kurulu mu?)")?;
    child.stdin.take().context("stdin")?.write_all(request.to_string().as_bytes())?;
    let out = child.wait_with_output()?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|_| {
        json!({ "error": "çıktı okunamadı", "message": format!("{} {}", stdout, String::from_utf8_lossy(&out.stderr)) })
    });
    if v["status"] == "succeeded" {
        Ok(v["source"].as_str().unwrap_or(source).to_string())
    } else {
        bail!("beyin.py note-create: {}", v["message"].as_str().unwrap_or(&v.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note() -> MeetingNote {
        MeetingNote {
            id: "m1".into(),
            title: "Bütçe: Q1 planı?".into(),
            date: "2026-12-17".into(),
            duration_min: 12,
            participants: vec!["Numan".into(), "Ayşe".into()],
            tags: vec!["Müşteri A".into()],
            summary_md: "## Özet\nRakamlar cuma.".into(),
            tasks: vec![("Rakamları gönder".into(), Some("Ayşe".into()), false), ("Toplantı ayarla".into(), None, true)],
            scratchpad: "".into(),
            transcript: vec![("Numan".into(), 61_000, "Merhaba\nnasılsın".into())],
        }
    }

    #[test]
    fn markdown_has_sections_tasks_and_folded_transcript() {
        let b = note().body();
        assert!(b.starts_with("# Bütçe: Q1 planı?\n"));
        assert!(b.contains("**Katılımcılar:** Numan, Ayşe"));
        assert!(b.contains("- [ ] Rakamları gönder (Ayşe)\n- [x] Toplantı ayarla\n"));
        assert!(b.contains("> [!quote]- Transkript"));
        assert!(b.contains("> **Numan** [01:01]: Merhaba nasılsın"));
        assert!(!b.contains("## Notlarım"));
        let m = note().metadata();
        assert_eq!(m["tags"], json!(["toplanti", "müşteri-a"]));
        assert_eq!(m["kind"], "meeting");
    }

    #[test]
    fn file_names_are_windows_safe() {
        assert_eq!(file_name("2026-12-17", "Bütçe: Q1 planı?"), "2026-12-17 Bütçe Q1 planı");
        assert_eq!(file_name("2026-12-17", "  ...  "), "2026-12-17 Toplantı");
        assert_eq!(file_name("2026-12-17", "a/b\\c [[x]]"), "2026-12-17 a b c x");
    }

    #[test]
    fn plain_vault_write_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let a = add(dir.path(), "notes/toplantilar/", &note()).unwrap();
        let b = add(dir.path(), "notes/toplantilar", &note()).unwrap();
        assert_eq!(a, "notes/toplantilar/2026-12-17 Bütçe Q1 planı.md");
        assert_eq!(b, "notes/toplantilar/2026-12-17 Bütçe Q1 planı (2).md");
        let text = std::fs::read_to_string(dir.path().join(&a)).unwrap();
        assert!(text.starts_with("---\n{\n  \"date\""));
        assert!(text.contains("\n---\n# Bütçe"));
        assert!(add(&dir.path().join("yok"), "x", &note()).is_err());
    }

    #[test]
    fn reads_obsidian_vault_list() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("beyin.py"), "").unwrap();
        let p = dir.path().to_string_lossy().replace('\\', "\\\\");
        let v = parse_obsidian_json(&format!(r#"{{"vaults":{{"a":{{"path":"{p}","open":true}},"b":{{"path":"C:\\yok\\kasa"}}}}}}"#));
        assert_eq!(v.len(), 1);
        assert!(v[0].beyin);
    }

    /// Against a real Beyin vault copy: BEYIN_TEST_VAULT=<path> cargo test -- --ignored beyin_note_create
    #[test]
    #[ignore]
    fn beyin_note_create() {
        let vault = PathBuf::from(std::env::var("BEYIN_TEST_VAULT").expect("BEYIN_TEST_VAULT"));
        let src = add(&vault, "notes/toplantilar", &note()).unwrap();
        println!("created {src}");
        assert!(vault.join(&src).is_file());
    }
}
