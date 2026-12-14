-- Handstationen im Sprint (ADR 084, Nachtrag 2026-12-09, Taiga 436): was mit einer vom Master
-- freigegebenen Station „durch dich“ oder Befehls-Station im Sprint geschieht. „forward“ gibt sie an den
-- Nutzer weiter (wie bisher), „confirm“ lässt den Sprint-Master bestätigen. Bestehende Sprints bleiben bei „forward“.
ALTER TABLE sprints ADD COLUMN hand_stations TEXT NOT NULL DEFAULT 'forward';
