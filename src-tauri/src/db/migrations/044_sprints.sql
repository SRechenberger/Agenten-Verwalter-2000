-- foreign_keys: off
-- Sprint (ADR 084, Taiga 353): eine eigene Zeile über allen Vorhaben mit eigenem Workspace. Sessions und
-- Umsetzungen bekommen ein optionales Vorhaben; genau eines von `project_id` und `sprint_id` ist gesetzt.
-- `implementations` wird neu aufgebaut, weil SQLite NOT NULL nicht entfernen kann. Die erste Zeile lässt
-- `db::migrations::run` die Fremdschlüssel für diese Migration ausschalten: Sonst löschte `DROP TABLE` die
-- Phasen und Änderungen über `ON DELETE CASCADE`. Vor dem Commit prüft `run` `PRAGMA foreign_key_check`.
CREATE TABLE sprints (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  goal TEXT NOT NULL DEFAULT '',
  starts_on TEXT,
  ends_on TEXT,
  parallel_max INTEGER,
  paused INTEGER NOT NULL DEFAULT 0,
  started INTEGER NOT NULL DEFAULT 0,
  workspace TEXT NOT NULL,
  master_session_id TEXT,
  implementation_id TEXT,
  created_at TEXT NOT NULL,
  finished_at TEXT,
  cancelled_at TEXT
);
ALTER TABLE sessions ADD COLUMN sprint_id TEXT REFERENCES sprints(id);
ALTER TABLE projects ADD COLUMN sprint_id TEXT REFERENCES sprints(id);
CREATE TABLE implementations_new (
  id TEXT PRIMARY KEY,
  project_id TEXT REFERENCES projects(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  source TEXT NOT NULL DEFAULT '',
  created_by_session_id TEXT,
  created_at REAL NOT NULL,
  finished_at REAL,
  auto_start INTEGER NOT NULL DEFAULT 1,
  stop_after_current INTEGER NOT NULL DEFAULT 0,
  pending_change TEXT,
  auto_resume INTEGER NOT NULL DEFAULT 0,
  cancelled_at REAL,
  pending_cancel TEXT,
  master_session_id TEXT,
  sprint_id TEXT REFERENCES sprints(id) ON DELETE CASCADE
);
INSERT INTO implementations_new (id, project_id, name, source, created_by_session_id, created_at,
    finished_at, auto_start, stop_after_current, pending_change, auto_resume, cancelled_at,
    pending_cancel, master_session_id)
  SELECT id, project_id, name, source, created_by_session_id, created_at, finished_at, auto_start,
    stop_after_current, pending_change, auto_resume, cancelled_at, pending_cancel, master_session_id
  FROM implementations;
DROP TABLE implementations;
ALTER TABLE implementations_new RENAME TO implementations;
CREATE UNIQUE INDEX implementations_one_unfinished_per_master
    ON implementations(master_session_id) WHERE finished_at IS NULL;
