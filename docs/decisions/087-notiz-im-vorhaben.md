# 087 — Notiz im Vorhaben

**Status:** Kern und Oberfläche umgesetzt (Taiga 296, Tasks 369 und 370; keine Migration) · Übernahme von Upstream-ADR 074 (Commits 236aa9e8, 82c4f93b, af5c3932)

## Kontext

Der Agent liefert Befehle, in die Token oder Passwörter von Hand gehören. Dafür braucht jedes Vorhaben eine Notiz, die kein Agent mitliest.

## Optionen

- **(a) Scratchpad im Workspace plus Sperren** — verworfen: jede Suche und jede Liste im Arbeitsordner träfe die Datei, die Sperren müssten überall nachgezogen werden.
- **(b) Datei im Datenordner des Verwalters** — gewählt: `<Datenordner>/notizen/<Vorhaben-ID>.txt`, außerhalb jedes freigegebenen Ordners; der Pfad steht in keinem Text, den die App einem Agenten gibt.

## Entscheidung

- Eine Notiz je Vorhaben, UTF-8, höchstens 1 MiB (UTF-8-Bytes), geschrieben über `<ID>.txt.tmp` und Umbenennen. Fehlt die Datei, liest `note_read` einen leeren Text (`modified_ms` 0) und legt nichts an.
- Die Vorhaben-ID ist nicht leer und enthält nur `A–Z a–z 0–9 -`; der Pfad entsteht nur aus dem Datenordner und der ID, nie aus einer Einstellung. Beide Befehle prüfen zuerst, ob es das Vorhaben gibt.
- Eine Sperre (`static Mutex<()>`) umschließt den ganzen Ablauf von `write`; zwei gleichzeitige `note_write` teilen sich so nie die Zwischendatei. Ein vergifteter Mutex wird übernommen.
- Archivieren lässt die Notiz liegen.

## Fernsteuerung

`note_read` und `note_write` sind `LocalOnly` (ADR 059): Ein Gast wird abgelehnt, nichts geht an einen Host. Die Notiz eines Vorhabens bleibt auf dem Rechner, auf dem sie geschrieben wurde.

## Einstellung

`note_placement` (`dock` oder `tab`, Standard `dock`), geändert mit `SettingsChange::NotePlacement`; gespeichert wie `terminal_placement`.

## Oberfläche

Mockup und Entwurf: `docs/design/2026-12-02_notiz-im-vorhaben/`. Gewählt: Anzeigeort wie Upstream, Ablage fest im Datenordner.

- **Dock.** Ganz links steht der Reiter „Notiz“ mit Stift (`NOTE_TAB_ID = 'note'` in `selected[projectId]` des Terminal-Stores); die Terminal-Reiter bleiben, wie sie sind. × blendet den Reiter nur im Speicher aus (`noteHidden`), die Datei bleibt; der Stift-Knopf neben + holt ihn zurück und wählt ihn. Das automatische Öffnen eines Terminals bei leerem Vorhaben bleibt. `NOTE_TAB_ID` ist kein Terminal: Kein Befehl an ein Terminal bekommt es; `useSendTarget` und das Dock lesen `selected` nur, um ein Terminal zu finden.
- **Reiter oben.** Mit `note_placement = tab` steht „Notiz“ als letzter Reiter in den Kopfzeilen von Session, Vorhaben-Übersicht und Umsetzung (`'note'` als letzter Eintrag von `SESSION_VIEWS`, `PROJECT_VIEWS` und `IMPLEMENTATION_VIEWS`), zeigt `NoteView` als Hauptfläche desselben Vorhabens, und das Dock zeigt weder Notiz-Reiter noch Stift; ein Dock, das zuletzt die Notiz zeigte, zeigt das zuletzt erstellte Terminal. Zurück auf „Im Terminal-Dock“ fällt ein gemerkter Reiter „Notiz“ ohne Klick auf Chat, Übersicht bzw. Ablauf zurück.
- **Sprint.** Die Sprint-Ansicht hat kein Vorhaben und damit keinen Reiter „Notiz“.
- **Gast.** Für ein Vorhaben eines anderen Rechners (`useNotePlacement` liefert `null`, am Dock `hostName !== null`) gibt es weder Notiz-Reiter noch Stift noch Reiter oben, und die Oberfläche ruft `note_read` und `note_write` nicht auf. Am Host bleibt die eigene Notiz sichtbar, auch wenn ein Gast mitliest; „Ins Terminal“ ist dann gesperrt, weil der Gast das Terminal steuert.
- **Speichern nacheinander.** 500 ms nach dem letzten Tastendruck, sofort beim Wechsel auf ein Terminal, beim Ausblenden, beim Vorhabenwechsel und beim Unmount. `noteSaves.ts` hält je Vorhaben höchstens ein `note_write` zur Zeit über alle Ansichten hinweg: Ändert sich der Text währenddessen, geht danach nur der neueste hinterher, und ein Fehler zählt nur, wenn das letzte Schreiben scheitert. Ein frisch eingehängtes Feld (Wechsel zwischen Session und Umsetzung desselben Vorhabens) liest erst, wenn die Schreibvorgänge des Vorhabens durch sind. Scheitert das Lesen, bleibt das Feld gesperrt, damit ein Tippen die Datei nicht ersetzt. Rechts in der Leiste steht „Speichert …“ oder „Gespeichert“, ein Fehler in der Fehlerzeile des Docks bzw. der Ansicht.
- **Ins Terminal.** `lineToSend(text, selectionStart, selectionEnd)` (rein, `src/features/notes/lineToSend.ts`) wählt die Auswahl, sonst die Zeile unter dem Cursor, Zeilenenden am Rand entfallen; mehrere Zeilen sperren („Nur eine Zeile — …“), ebenso eine leere Zeile und ein fehlendes laufendes Terminal. Ziel ist das gewählte Terminal des Vorhabens, wenn es läuft, sonst das zuletzt erstellte laufende; der Titel nennt es. Gesendet wird ohne Eingabetaste. Strg+Enter wirkt wie der Knopf, fügt keinen Umbruch ein und wird nicht weitergereicht. Danach ist das Ziel gewählt, das Dock offen und das Terminal fokussiert.
- **Kein Agent sieht sie.** Die Datei liegt nie unter dem Workspace, ihr Pfad steht in keiner Ansicht, keinem Tooltip und keinem Text an einen Agenten.

## Abweichungen von Upstream

- Die Sperre um `write` fehlt dort.
- Der Pfad kommt nur aus `data_dir` und der ID; ein Windows-Pfad steht nirgends.
- Der Gast wird abgelehnt (`LocalOnly`); Upstream kannte die Fernsteuerung noch nicht.
- Je Vorhaben läuft höchstens ein `note_write` zur Zeit, und ein neu eingehängtes Feld liest erst nach den Schreibvorgängen; Upstream schrieb je Feld und las sofort.
- Ein nicht lesbares Feld bleibt gesperrt (Upstream ließ es beschreibbar).
- Strg+Enter liest die Auswahl vom Feld selbst, nicht aus dem zuletzt gemerkten Stand.
- „Ins Terminal“ ist gesperrt, solange ein Gast das Terminal des Vorhabens steuert.

## Konsequenzen

Die Notiz liegt im Klartext auf der Platte: wer den Datenordner liest, sieht die Token. Keine Erkennung fremder Änderungen, der letzte Stand gewinnt. Keine Migration.

## Prüfung

`node src/features/notes/lineToSend.selftest.ts` (`pnpm selftest`), `cargo test --manifest-path src-tauri/Cargo.toml --lib notes::`, `… --lib remote::` (`a_guest_may_neither_read_nor_write_a_note`), `… --lib settings::`.

## Nachtrag 2026-12-04: Nacharbeiten 0.83.0 (Taiga 383)

Die Notiz wird beim Schließen des Fensters gespeichert. `noteSaves.ts` führt eine Karte der ausstehenden Texte (`markPending`, geleert durch das Speichern); `flushAllNotes` schreibt jeden, wartet mit `Promise.allSettled` auf laufende Schreibvorgänge und gibt nach höchstens 2 s auf. Scheitert `note_write`, schließt das Fenster trotzdem; der Kern schreibt den Fehler ins Log der App (`commands/notes.rs`), weil die Oberfläche dann nichts mehr anzeigt. Vorher ging ein Text verloren, der in den letzten 500 ms vor dem Schließen getippt war.
