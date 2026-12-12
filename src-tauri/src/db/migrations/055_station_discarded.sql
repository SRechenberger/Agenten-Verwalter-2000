-- Verworfene Station (Taiga 426): Der Master hat eine gescheiterte Station mit `remove` aus dem Ablauf genommen.
-- `discarded_at` in ms seit 1970, NULL = nicht verworfen. Die Zeile bleibt mit Fehler, Ausgabe und Session.
ALTER TABLE implementation_stations ADD COLUMN discarded_at REAL;
