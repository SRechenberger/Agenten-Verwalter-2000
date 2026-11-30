-- Anbieter je Session (ADR 083, Abschnitt „Anbieter je Session“): Endpunkt und Modell, auf denen eine
-- Session läuft; beide oder keine. Kein Fremdschlüssel: Ein gelöschter Endpunkt lässt den nächsten
-- Start mit einem Satz scheitern (A5), die Zeile bleibt.
ALTER TABLE sessions ADD COLUMN endpoint_id TEXT;
ALTER TABLE sessions ADD COLUMN endpoint_model TEXT
  CHECK ((endpoint_id IS NULL) = (endpoint_model IS NULL));
