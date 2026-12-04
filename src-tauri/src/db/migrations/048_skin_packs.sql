-- Themes und Paket-Kern (ADR 086): ein Paket je Zeile, `data` ist sein Inhalt als JSON. Kein CHECK auf
-- `kind`: welche Arten gelten, prüft der Kern. `changed_by` und `deleted_at` bleiben NULL.
CREATE TABLE skin_packs (
  id         TEXT PRIMARY KEY,
  kind       TEXT NOT NULL,
  name       TEXT NOT NULL,
  data       TEXT NOT NULL,
  changed_at TEXT NOT NULL,
  changed_by TEXT,
  deleted_at TEXT
);
