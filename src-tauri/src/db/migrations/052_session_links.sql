-- Session-Dateien, Stufe 2 (ADR 091, Nachtrag): Pfade, die der Agent in seinen Antworten nennt
-- (`session_links`), das Scratchpad der Kommandozeile je Session und die Marke, dass die alten
-- Antworten einer Session nachgelesen sind (`links_scanned`).
CREATE TABLE session_links (
  session_id    TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  path          TEXT NOT NULL,
  first_seen_at REAL NOT NULL,
  last_seen_at  REAL NOT NULL,
  PRIMARY KEY (session_id, path)
) WITHOUT ROWID;

ALTER TABLE sessions ADD COLUMN cli_scratchpad_dir TEXT;
ALTER TABLE sessions ADD COLUMN links_scanned INTEGER NOT NULL DEFAULT 0;
