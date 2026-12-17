-- Voice fingerprints (server): one embedding per meeting speaker, a running mean per person.
ALTER TABLE speakers ADD COLUMN embedding BLOB;
CREATE TABLE voiceprints (
  person_id TEXT PRIMARY KEY REFERENCES people(id) ON DELETE CASCADE,
  embedding BLOB NOT NULL,
  samples INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
