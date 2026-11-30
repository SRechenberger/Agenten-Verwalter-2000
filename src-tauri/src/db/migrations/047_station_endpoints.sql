-- Endpunkt-Modell einer Station und eines Agententyps (ADR 083, Abschnitt „Stationen“): Endpunkt und
-- Modell, beide oder keine; `model` und `endpoint` schließen sich aus (Prüfung im Kern). Kein
-- Fremdschlüssel: Ein gelöschter Endpunkt lässt den Start mit einem Satz scheitern (V8), die Zeile
-- bleibt. `planned_provider`: der geplante Wert (JSON), den „Anbieter umstellen“ vor der ersten
-- Umstellung merkt, damit „wie geplant“ ihn zurückgibt (ADR 048, Nachtrag).
ALTER TABLE implementation_stations ADD COLUMN endpoint_id TEXT;
ALTER TABLE implementation_stations ADD COLUMN endpoint_model TEXT
  CHECK ((endpoint_id IS NULL) = (endpoint_model IS NULL));
ALTER TABLE implementation_stations ADD COLUMN planned_provider TEXT;
ALTER TABLE agent_types ADD COLUMN endpoint_id TEXT;
ALTER TABLE agent_types ADD COLUMN endpoint_model TEXT
  CHECK ((endpoint_id IS NULL) = (endpoint_model IS NULL));
