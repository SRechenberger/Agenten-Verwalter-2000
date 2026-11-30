-- OpenAI-kompatible Endpunkte aus den Einstellungen (ADR 083). Die ausgewählten Modelle liegen als
-- JSON-Text in der Zeile, die Art als serde-Text. `key_variable` ist der Name einer
-- Umgebungsvariable, nie ihr Wert. `position` ist die Reihenfolge der Anlage.
CREATE TABLE endpoints (
  id           TEXT PRIMARY KEY,
  name         TEXT NOT NULL,
  kind         TEXT NOT NULL,
  base_url     TEXT NOT NULL,
  key_variable TEXT,
  max_agents   INTEGER,
  models       TEXT NOT NULL,
  position     INTEGER NOT NULL
);
