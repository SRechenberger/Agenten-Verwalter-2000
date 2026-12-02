# 085 — Aktivität: Befehle verstehen, Zwischentexte, Denken und Zählung

**Status:** Abschnitte „Befehle verstehen“, „Zwischentexte“, „Denken“, „Zählung“ und „Einstellungen“ umgesetzt (Taiga 290, 295, Task 376; Migration 048 als Platzhalter, die Nummer setzt der Abgleich) · **Datum:** 2026-12-02

## Kontext

Taiga 290 und 295 bauen den Bereich „Aktivität“: eine Laufanzeige für Befehle, Skripte, Agenten und das Denken. Die Herkunft ist Upstream (Aalphones), dort ADR 065 (Skins) und ADR 066 („Befehle verstehen“). Übernommen wird ohne Skins und Figuren.

## Befehle verstehen

Herkunft: Upstream-ADR 066, die Commits 530f2980, 2e548245, 5a261a2c und 52e2262e.

- **Ein Eintrag je Vordergrund-Befehl.** Die Kommandozeile legt nach rund 2 s einen Vorgang (`task_id`) an. Er wird kein eigener Hintergrund-Eintrag, sondern hängt als `task_id` am Eintrag des Befehls (`CommandTask`). Überschreitet der Befehl sein Zeitlimit, wird derselbe Eintrag zum Process (`CommandBackgrounded`), in beiden Reihenfolgen von `task_updated` und Werkzeug-Ergebnis. Die laufende Ausgabe liegt unter `tasks/<task_id>.output` neben dem Scratchpad der Kommandozeile.
- **Nicht übernommen:** alles aus `skins/`, Figuren, die Proben `translate-probe` und `runs-probe` und die Planungsordner. Die Tests stehen als Rust-Tests mit den Aufzeichnungen unter `src-tauri/src/agents/claude/testdata/`.
- **Beschreibung.** Die `description` des Aufrufs von Bash und PowerShell läuft als `description: Option<String>` bis `ToolStarted`, `CommandStarted`, `TaskStarted`, `ChatEntry::Tool`, `BackgroundItem` und `AwaitedScript`; leer heißt `None`, der Befehl bleibt `title`. Bei einem Prozess mit bekanntem Aufruf ist der Befehl der Titel und die Beschreibung steht daneben.
- **Systemprompt.** `commands_prompt` in `common_args` (`agents/claude/process.rs`) bittet um die Beschreibung und um Fortschrittszeilen `[n/m] …`. Betriebsarten: Claude und Claude gegen LM Studio über den Übersetzer; der eigene Agent der Endpunkte bekommt den Absatz über dasselbe `--append-system-prompt`; Codex bekommt ihn nicht (`codex_exe`), seine Elemente tragen `description: ""`, das als `None` gilt.
- **Laufzeit-Gedächtnis.** `runs/` merkt die Dauer erfolgreicher Läufe (mindestens 3 s, Tabelle `command_runs`, Migration 048 als Platzhalter, höchstens zehn je Vorhaben und Befehlsschlüssel). Der Schlüssel ist der SHA-256 des vereinheitlichten Befehls (ohne `2>&1` und Ausgabe-Filter; ein führendes `cd <Ordner> &&` bleibt). Die Schätzung beim Start ist der Median der letzten fünf Läufe im Vorhaben, ohne eigene Läufe der über alle Vorhaben. Eine Session ohne Vorhaben (`project_id` `None`) schätzt und merkt nichts. Das Nachfüllen aus den alten Hintergrund-Einträgen läuft einmalig beim Start der App (Schlüssel `runs_backfilled`), weil `skins::purge_on_start` hier fehlt. `SessionSummary.running_command` trägt den ältesten laufenden Vordergrund-Befehl, nur im Speicher; `AwaitedScript` trägt Beschreibung, Schätzung, Fortschritt und letzte Zeile.
- **Live-Fortschritt.** Solange ein Befehl oder Prozess mit bekannter Ausgabedatei läuft, liest ein Wächter (`sessions/registry/run_watch.rs`) einmal je Sekunde deren Ende (4096 Bytes). `runs/progress.rs` erkennt die jüngste Zeile mit `n/m` (Zählung, `m` mindestens 2, nicht in Pfaden) oder `n %` und die letzte nicht leere Zeile ohne ANSI, höchstens 160 Zeichen. Nur geänderte Stände gehen als `session://changed` hinaus (`live_changed` in `changed_summary`); gespeichert wird nichts, der letzte Stand landet mit dem Ende des Eintrags in der Datenbank. Der Wächter trägt sich selbst aus (`watched_runs`), sobald der Eintrag nicht mehr läuft; ein Wechsel in den Hintergrund startet keinen zweiten. Eine fehlende Datei lässt den Stand stehen, weil die Kommandozeile sie vor dem Ergebnis löscht.

## Zwischentexte

Taiga 290, Entscheidung E6. Ein Zwischentext eines Subagenten (`AgentEvent::SubagentText`) bleibt wie bisher sein `result` und wird zusätzlich ein Schritt: `SubagentStep { tool: "", target: "", text: Some(…) }`. Der Text ist an einer Zeichengrenze auf 2000 Zeichen gekürzt und trägt dann „…“; `result` bleibt ungekürzt. Text- und Werkzeugschritte teilen sich die Grenze von 200 Schritten (`MAX_SUBAGENT_STEPS`), die ältesten fallen weg. `text` ist `#[serde(default)]` und in TypeScript optional; ältere gespeicherte Schritte laden ohne.

## Denken

Taiga 295, nach Upstream 036b5741 ohne Skins. Das erste `thinking_tokens` einer Denkphase meldet der Übersetzer als `AgentEvent::ThinkingStarted`. Die Session setzt `thinking_since` (ms seit 1970), nur bei Status `Running` und nur, wenn es noch leer ist. `Text`, `Thinking`, `ToolStarted`, `TurnEnded` und jeder Status außer `Running` löschen es (`stop_thinking`, `set_status`). Das Feld steht nur im Speicher und in `SessionSummary.thinking_since`; die Anzeige zählt daraus die Sekunden.

## Zählung

Taiga 290, Entscheidung E5. `SessionSummary.activity` (`ActivityCount { agents, scripts, since }`) zählt laufende Einträge der Art Subagent (`agents`) und laufende Befehle und Prozesse ohne Adresse (`scripts`); ein Server mit `url` zählt nicht (P4). `since` ist der Start des ältesten gezählten Eintrags. Ohne beides ist das Feld `None`. Es ändert sich mit Start und Ende eines Eintrags; beide melden die Zusammenfassung schon (`touch_background` für Subagent und Process, `run_starts` und `finish_command` für Befehle), ein eigenes `summary_dirty` ist nicht nötig.

## Einstellungen

`Settings.activity_placement` (`ReaderPlacement`, Standard `Right`) und `Settings.activity_open` (Standard `false`) werden wie `dashboard_reader_placement` in der Tabelle `settings` gespeichert (`SettingsChange::ActivityPlacement`, `ActivityOpen`; die Befehle `settings_load` und `settings_update` bleiben `LocalOnly`). `PanelId::ActivityHeight` und `PanelWidths.activity_height` tragen die gezogene Höhe unter dem Chat (Schlüssel `panel_width.activity_height`, `panel_collapsed.activity_height`); die Grenzen stehen in `src/lib/panelWidths.ts` (Standard 260 px, mindestens 140 px). Der Bereich öffnet sich nie von selbst: `activity_open` ändert nur der Nutzer.

## Laufanzeige

Taiga 290. `src/features/runs/` trägt, was `zeile` und `bereich` gemeinsam brauchen; Quelle ist Upstream f165b68f ohne Skins, ohne Figur (`rider`) und ohne `AwaitedScriptLine`. `runTexts.ts` ist rein (nur Typ-Importe): `runView(run: RunInput, now)` liefert `RunView { elapsedSeconds, fraction, kind, progressLabel, valueLabel, restLabel, expectedLabel, lastLine }` in der Form von V-L, `kind` ist `measured` (gemeldeter Fortschritt, Rest aus dem bisherigen Tempo), `estimated` (Schätzung des Laufzeit-Gedächtnisses, Balken höchstens 95 %), `overdue` (über der Schätzung, Balken voll, keine Restdauer) oder `none` (weder Schätzung noch Fortschritt: kein Balken, keine Prozentangabe, nur die laufende Uhr). `runClockLabel` ist leer vor 5 s (`LONGRUN_AFTER_MS`), danach `noch <Rest>`, der Fortschritt oder `m:ss`; `formatMinutes` ist jetzt exportiert und ersetzt das Upstream-`skins/formatElapsed`. `useRunView` zeigt einen Lauf erst ab 2 s (`RUN_VISIBLE_AFTER_MS`) und tickt über `features/background/useNow`. `RunMeter` zeichnet gemessen voll, geschätzt schraffiert, überzogen schraffiert in `--color-status-waiting`. Die Form von `RunView` weicht nicht von V-L ab.
