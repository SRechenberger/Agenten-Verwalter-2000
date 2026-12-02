# 085 — Aktivität: Befehle verstehen, Zwischentexte, Denken und Zählung

**Status:** Abschnitt „Befehle verstehen“ umgesetzt (Taiga 290, 295, Task 376; Migration 048 als Platzhalter, die Nummer setzt der Abgleich) · weitere Abschnitte folgen · **Datum:** 2026-12-02

## Kontext

Taiga 290 und 295 bauen den Bereich „Aktivität“: eine Laufanzeige für Befehle, Skripte, Agenten und das Denken. Die Herkunft ist Upstream (Aalphones), dort ADR 065 (Skins) und ADR 066 („Befehle verstehen“). Übernommen wird ohne Skins und Figuren.

## Befehle verstehen

Herkunft: Upstream-ADR 066, die Commits 530f2980, 2e548245, 5a261a2c und 52e2262e.

- **Ein Eintrag je Vordergrund-Befehl.** Die Kommandozeile legt nach rund 2 s einen Vorgang (`task_id`) an. Er wird kein eigener Hintergrund-Eintrag, sondern hängt als `task_id` am Eintrag des Befehls (`CommandTask`). Überschreitet der Befehl sein Zeitlimit, wird derselbe Eintrag zum Process (`CommandBackgrounded`), in beiden Reihenfolgen von `task_updated` und Werkzeug-Ergebnis. Die laufende Ausgabe liegt unter `tasks/<task_id>.output` neben dem Scratchpad der Kommandozeile.
- **Nicht übernommen:** alles aus `skins/`, Figuren, die Proben `translate-probe` und `runs-probe` und die Planungsordner. Die Tests stehen als Rust-Tests mit den Aufzeichnungen unter `src-tauri/src/agents/claude/testdata/`.
