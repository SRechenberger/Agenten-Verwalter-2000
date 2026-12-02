# 085 — Aktivität: Befehle verstehen, Zwischentexte, Denken und Zählung

**Status:** Abschnitt „Befehle verstehen“ umgesetzt (Taiga 290, 295, Task 376; Migration 048 als Platzhalter, die Nummer setzt der Abgleich) · weitere Abschnitte folgen · **Datum:** 2026-12-02

## Kontext

Taiga 290 und 295 bauen den Bereich „Aktivität“: eine Laufanzeige für Befehle, Skripte, Agenten und das Denken. Die Herkunft ist Upstream (Aalphones), dort ADR 065 (Skins) und ADR 066 („Befehle verstehen“). Übernommen wird ohne Skins und Figuren.

## Befehle verstehen

Herkunft: Upstream-ADR 066, die Commits 530f2980, 2e548245, 5a261a2c und 52e2262e.

- **Ein Eintrag je Vordergrund-Befehl.** Die Kommandozeile legt nach rund 2 s einen Vorgang (`task_id`) an. Er wird kein eigener Hintergrund-Eintrag, sondern hängt als `task_id` am Eintrag des Befehls (`CommandTask`). Überschreitet der Befehl sein Zeitlimit, wird derselbe Eintrag zum Process (`CommandBackgrounded`), in beiden Reihenfolgen von `task_updated` und Werkzeug-Ergebnis. Die laufende Ausgabe liegt unter `tasks/<task_id>.output` neben dem Scratchpad der Kommandozeile.
- **Nicht übernommen:** alles aus `skins/`, Figuren, die Proben `translate-probe` und `runs-probe` und die Planungsordner. Die Tests stehen als Rust-Tests mit den Aufzeichnungen unter `src-tauri/src/agents/claude/testdata/`.
- **Beschreibung.** Die `description` des Aufrufs von Bash und PowerShell läuft als `description: Option<String>` bis `ToolStarted`, `CommandStarted`, `TaskStarted`, `ChatEntry::Tool`, `BackgroundItem` und `AwaitedScript`; leer heißt `None`, der Befehl bleibt `title`. Bei einem Prozess mit bekanntem Aufruf ist der Befehl der Titel und die Beschreibung steht daneben.
- **Systemprompt.** `commands_prompt` in `common_args` (`agents/claude/process.rs`) bittet um die Beschreibung und um Fortschrittszeilen `[n/m] …`. Betriebsarten: Claude und Claude gegen LM Studio über den Übersetzer; der eigene Agent der Endpunkte bekommt den Absatz über dasselbe `--append-system-prompt`; Codex bekommt ihn nicht (`codex_exe`), seine Elemente tragen `description: ""`, das als `None` gilt.
- **Laufzeit-Gedächtnis.** `runs/` merkt die Dauer erfolgreicher Läufe (mindestens 3 s, Tabelle `command_runs`, Migration 048 als Platzhalter, höchstens zehn je Vorhaben und Befehlsschlüssel). Der Schlüssel ist der SHA-256 des vereinheitlichten Befehls (ohne `2>&1` und Ausgabe-Filter; ein führendes `cd <Ordner> &&` bleibt). Die Schätzung beim Start ist der Median der letzten fünf Läufe im Vorhaben, ohne eigene Läufe der über alle Vorhaben. Eine Session ohne Vorhaben (`project_id` `None`) schätzt und merkt nichts. Das Nachfüllen aus den alten Hintergrund-Einträgen läuft einmalig beim Start der App (Schlüssel `runs_backfilled`), weil `skins::purge_on_start` hier fehlt. `SessionSummary.running_command` trägt den ältesten laufenden Vordergrund-Befehl, nur im Speicher; `AwaitedScript` trägt Beschreibung, Schätzung, Fortschritt und letzte Zeile.
