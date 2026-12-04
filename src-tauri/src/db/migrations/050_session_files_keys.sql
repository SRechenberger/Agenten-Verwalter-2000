-- Keine Schemaänderung. Unter Linux und macOS schreibt die App die Vergleichsschlüssel in
-- `session_files.path` jetzt mit `/` und der echten Schreibung (ADR 090); Zeilen aus früheren Versionen
-- tragen `\` und Kleinbuchstaben. Den Umbau der Zeilen macht Rust nach dieser Datei
-- (`session_files::rekey_to_file_system`, nur nicht unter Windows); sie hält den Platz in der Liste.
SELECT 1;
