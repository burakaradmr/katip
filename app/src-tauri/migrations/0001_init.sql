-- Katip local SQLite schema (migration 0001).
-- Single user, single machine: no owner columns, no row-level security.
-- Run with: PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;
-- ids: UUID v7 text, generated in Rust. Times: INTEGER unix milliseconds, UTC.

CREATE TABLE people (                      -- someone you have named (Speaker Memory target)
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL,
  email       TEXT,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);
CREATE UNIQUE INDEX people_name ON people (name COLLATE NOCASE);

CREATE TABLE templates (
  id          TEXT PRIMARY KEY,
  title       TEXT NOT NULL,
  context     TEXT NOT NULL DEFAULT '',    -- "when to use this template"
  sections    TEXT NOT NULL CHECK (json_valid(sections)),  -- [{title, instructions}]
  auto_apply  INTEGER NOT NULL DEFAULT 0 CHECK (auto_apply IN (0,1)),
  built_in    INTEGER NOT NULL DEFAULT 0 CHECK (built_in IN (0,1)),
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);

CREATE TABLE meetings (
  id                 TEXT PRIMARY KEY,
  title              TEXT NOT NULL DEFAULT 'Untitled meeting',
  started_at         INTEGER NOT NULL,
  ended_at           INTEGER,
  source             TEXT NOT NULL DEFAULT 'online' CHECK (source IN ('online','in_person')),
  audio_path         TEXT,                 -- stereo WAV: ch0 = mic (you), ch1 = system audio (others)
  language           TEXT,                 -- detected or chosen, BCP-47 ("tr", "en")
  template_id        TEXT REFERENCES templates(id) ON DELETE SET NULL,
  summary_md         TEXT,
  short_summary      TEXT,
  scratchpad_md      TEXT NOT NULL DEFAULT '',
  -- pipeline, one status per stage
  status             TEXT NOT NULL DEFAULT 'recording'
                     CHECK (status IN ('recording','queued','processing','ready','failed')),
  transcript_status  TEXT NOT NULL DEFAULT 'pending' CHECK (transcript_status IN ('pending','running','done','failed','skipped')),
  speakers_status    TEXT NOT NULL DEFAULT 'pending' CHECK (speakers_status   IN ('pending','running','done','failed','skipped')),
  summary_status     TEXT NOT NULL DEFAULT 'pending' CHECK (summary_status    IN ('pending','running','done','failed','skipped')),
  tasks_status       TEXT NOT NULL DEFAULT 'pending' CHECK (tasks_status      IN ('pending','running','done','failed','skipped')),
  error              TEXT,
  stt_provider       TEXT,                 -- which transcription API produced the transcript
  stt_request_id     TEXT,                 -- provider request id, for support and re-fetch
  created_at         INTEGER NOT NULL,
  updated_at         INTEGER NOT NULL,
  CHECK (ended_at IS NULL OR ended_at >= started_at)
);
CREATE INDEX meetings_started ON meetings (started_at DESC);
CREATE INDEX meetings_status  ON meetings (status) WHERE status <> 'ready';

CREATE TABLE speakers (                    -- one per diarized voice in one meeting
  id          TEXT PRIMARY KEY,
  meeting_id  TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
  channel     INTEGER NOT NULL CHECK (channel IN (0,1)),  -- 0 mic, 1 system audio
  label       INTEGER NOT NULL,            -- diarization number within that channel
  person_id   TEXT REFERENCES people(id) ON DELETE SET NULL,
  match       TEXT NOT NULL DEFAULT 'none' CHECK (match IN ('none','auto','manual')),
  clip_start_ms INTEGER,                   -- best sample to play when naming
  clip_end_ms   INTEGER,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL,
  UNIQUE (meeting_id, channel, label)
);
CREATE INDEX speakers_person ON speakers (person_id);

CREATE TABLE segments (                    -- transcript lines
  id          INTEGER PRIMARY KEY,         -- rowid, used by the FTS index
  meeting_id  TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
  speaker_id  TEXT REFERENCES speakers(id) ON DELETE SET NULL,
  start_ms    INTEGER NOT NULL,
  end_ms      INTEGER NOT NULL,
  text        TEXT NOT NULL,
  CHECK (end_ms >= start_ms)
);
CREATE INDEX segments_meeting ON segments (meeting_id, start_ms);
CREATE INDEX segments_speaker ON segments (speaker_id);

-- Keyword search across all transcripts (S01 search, F03, and retrieval for Ask AI).
CREATE VIRTUAL TABLE segments_fts USING fts5 (
  text, content='segments', content_rowid='id', tokenize='unicode61 remove_diacritics 2'
);
CREATE TRIGGER segments_ai AFTER INSERT ON segments BEGIN
  INSERT INTO segments_fts (rowid, text) VALUES (new.id, new.text);
END;
CREATE TRIGGER segments_ad AFTER DELETE ON segments BEGIN
  INSERT INTO segments_fts (segments_fts, rowid, text) VALUES ('delete', old.id, old.text);
END;
CREATE TRIGGER segments_au AFTER UPDATE OF text ON segments BEGIN
  INSERT INTO segments_fts (segments_fts, rowid, text) VALUES ('delete', old.id, old.text);
  INSERT INTO segments_fts (rowid, text) VALUES (new.id, new.text);
END;

CREATE TABLE tasks (
  id          TEXT PRIMARY KEY,
  meeting_id  TEXT REFERENCES meetings(id) ON DELETE CASCADE,  -- null = created in chat
  text        TEXT NOT NULL,
  assignee_id TEXT REFERENCES people(id) ON DELETE SET NULL,
  due_at      INTEGER,
  done        INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0,1)),
  position    INTEGER NOT NULL DEFAULT 0,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);
CREATE INDEX tasks_meeting ON tasks (meeting_id, position);
CREATE INDEX tasks_open    ON tasks (done, due_at);

CREATE TABLE tags (
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL,
  color       TEXT NOT NULL DEFAULT 'gray',
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);
CREATE UNIQUE INDEX tags_name ON tags (name COLLATE NOCASE);

CREATE TABLE meeting_tags (
  meeting_id  TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
  tag_id      TEXT NOT NULL REFERENCES tags(id)     ON DELETE CASCADE,
  PRIMARY KEY (meeting_id, tag_id)
);
CREATE INDEX meeting_tags_tag ON meeting_tags (tag_id);

CREATE TABLE chats (
  id          TEXT PRIMARY KEY,
  meeting_id  TEXT REFERENCES meetings(id) ON DELETE CASCADE,  -- null = across all meetings
  title       TEXT NOT NULL DEFAULT 'New chat',
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);
CREATE INDEX chats_updated ON chats (updated_at DESC);

CREATE TABLE chat_messages (
  id          TEXT PRIMARY KEY,
  chat_id     TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
  role        TEXT NOT NULL CHECK (role IN ('user','assistant')),
  content     TEXT NOT NULL CHECK (json_valid(content)),  -- API content blocks, stored as sent
  created_at  INTEGER NOT NULL
);
CREATE INDEX chat_messages_chat ON chat_messages (chat_id, created_at);

CREATE TABLE vocabulary (                  -- custom words sent to the transcription API
  id          TEXT PRIMARY KEY,
  term        TEXT NOT NULL CHECK (length(term) BETWEEN 1 AND 100),
  created_at  INTEGER NOT NULL
);
CREATE UNIQUE INDEX vocabulary_term ON vocabulary (term COLLATE NOCASE);
