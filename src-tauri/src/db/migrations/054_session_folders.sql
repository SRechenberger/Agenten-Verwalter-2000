-- Zugewiesene Ordner je Session (ADR 094): die Ordner, deren Änderungen eine Session zusätzlich zu ihren eigenen
-- zeigt. `path` ist der geprüfte Pfad in der Form von `filesystem::display_path`. `origin`: user, tool, plan.
-- `added_at` in ms seit 1970. Die Worktrees einer Session (E10) liest der Kern ab, sie stehen nicht hier.
CREATE TABLE session_folders (
    session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    origin TEXT NOT NULL,
    added_at REAL NOT NULL,
    PRIMARY KEY (session_id, path)
) WITHOUT ROWID;
-- Das Feld `folders` einer Station im Plan: JSON-Liste, NULL ohne das Feld (Lane agenten).
ALTER TABLE implementation_stations ADD COLUMN folders TEXT;
