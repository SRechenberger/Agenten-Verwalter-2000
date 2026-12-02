# 087 — Notiz im Vorhaben

**Status:** Kern umgesetzt (Taiga 296, Task 369; keine Migration) · Oberfläche folgt · Übernahme von Upstream-ADR 074 (Commits 236aa9e8, 82c4f93b, af5c3932)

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

Folgt mit der Lane `ui`.

## Abweichungen von Upstream

- Die Sperre um `write` fehlt dort.
- Der Pfad kommt nur aus `data_dir` und der ID; ein Windows-Pfad steht nirgends.
- Der Gast wird abgelehnt (`LocalOnly`); Upstream kannte die Fernsteuerung noch nicht.

## Konsequenzen

Die Notiz liegt im Klartext auf der Platte: wer den Datenordner liest, sieht die Token. Keine Erkennung fremder Änderungen, der letzte Stand gewinnt. Keine Migration.

## Prüfung

`cargo test --manifest-path src-tauri/Cargo.toml --lib notes::`, `… --lib remote::` (`a_guest_may_neither_read_nor_write_a_note`), `… --lib settings::`.
