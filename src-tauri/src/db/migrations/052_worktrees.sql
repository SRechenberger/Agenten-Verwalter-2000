-- Worktrees je Vorhaben (ADR 093): eine Zeile je Worktree, die auch nach dem Löschen bleibt
-- (`released_at`); die Größen freigegebener Worktrees gehen in den Bedarf des nächsten ein.
-- `base` ohne `origin/`, NULL bei einem vorhandenen Branch und bei Bestand. `origin`: tool, plan, user,
-- adopted. Zeitstempel in ms seit 1970.
CREATE TABLE worktrees (
    id INTEGER PRIMARY KEY,
    project_id TEXT NOT NULL,
    repository_path TEXT NOT NULL,
    path TEXT NOT NULL,
    branch TEXT NOT NULL,
    base TEXT,
    origin TEXT NOT NULL,
    created_by TEXT,
    created_at REAL NOT NULL,
    released_at REAL,
    release_requested_at REAL,
    release_requested_by TEXT,
    release_reason TEXT,
    size_bytes INTEGER,
    measured_at REAL
);
CREATE UNIQUE INDEX worktrees_active_path ON worktrees (path) WHERE released_at IS NULL;
CREATE INDEX worktrees_project ON worktrees (project_id, released_at);
-- Der Worktree einer Station: die Angabe aus dem Plan (JSON) und die aufgelöste Zeile (Lane agenten).
ALTER TABLE implementation_stations ADD COLUMN worktree TEXT;
ALTER TABLE implementation_stations ADD COLUMN worktree_id INTEGER;
