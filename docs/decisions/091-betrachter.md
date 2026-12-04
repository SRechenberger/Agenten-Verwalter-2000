# 091 — Betrachter: Adresse für einzelne Dateien, Range, Sperre fürs Standardprogramm

**Status:** angenommen · **Datum:** 2026-12-04 · Herkunft: Upstream-ADR 071 (Commits 0197ce88 und d58b04ac), Stufe 1 von Taiga 292 (Task 389, Version 0.83.0, Lane `betrachter`) · keine Migration, `PROTOCOL` unverändert

## Kontext

Der Artefakt-Server (ADR 026) liefert nur Dateien aus `.artefakte`. Eine Datei aus dem Scratchpad einer Session oder dem Vorhaben zeigte die Oberfläche bisher nur als Textvorschau oder, bei Bildern, über das Asset-Protokoll von Tauri. Video, Ton und PDF ließen sich dort gar nicht ansehen, obwohl der abgeschottete Betrachter (ADR 047) sie kann. Zwei Dinge fehlten: eine Adresse für eine einzelne, geprüfte Datei und `Range`, denn ein `<video>` spult in WebKit und WebView2 nur, wenn der Server Spannen beantwortet. Dazu kommt die Frage, wann „Mit Standardprogramm öffnen“ gesperrt sein muss, weil das Standardprogramm eines Typs ein Programm starten könnte.

Upstream hat das in 0197ce88 (Route, Handle, `Range`) und d58b04ac (Sperre, Rahmen) gelöst. Der Fork weicht ab: Der Server kennt seit 0.80 mehrere Quellen (`Source::Local`, `Source::Extern` aus Taiga 139, `Source::Remote` für den Gast) und beantwortet über die Funktion `respond`; `file_links` und die Ansicht „Dateien“ baut Taiga 291 parallel um. Dieses ADR übernimmt den Gedanken, nicht den Diff.

## Optionen

1. **Eigenes Protokoll oder Asset-Protokoll** für die einzelne Datei: scheidet aus, weil Tauri Seiten eines selbst registrierten Protokolls als lokal einstuft (ADR 026).
2. **Die Datei in `.artefakte` verknüpfen oder kopieren:** verändert den Ordner des Agenten und führt zu Kopien großer Medien.
3. **Eine Route für eine geprüfte Datei hinter einem zufälligen Handle (gewählt).**
4. **Sperre wie upstream** (Liste ausführbarer Endungen und Ausführungsbit): ein Typ, der in keiner Liste steht, wäre frei. Gewählt ist die vorhandene Positivliste, die strenger ist.

## Entscheidung

### Handle

`ViewHandles` (`src-tauri/src/viewer/handles.rs`, als Tauri-State) hält höchstens 512 Paare aus Handle und kanonischem Pfad, der älteste fällt zuerst weg. Der Handle ist eine `uuid` ohne Bindestriche. Derselbe Pfad behält seinen Handle; ein vergifteter Mutex lässt die Liste brauchbar. Wer den Pfad kennt, aber keinen Handle, erreicht die Datei nicht. Der Server liefert nur, solange `is_file` gilt und `canonicalize(pfad) == pfad`; ein Symlink, der später an die Stelle der Datei gelegt wird, führt also zu 404. Auch der Name in der Adresse muss der Name der Datei sein.

### Adresse

`http://127.0.0.1:<port>/<token>/~datei/<handle>/<name>`. Mit `?view=1` liefert sie die Betrachter-Seite (`viewers::render(kind_of(pfad), name)` samt Brücke), ohne den Parameter die Datei selbst, relativ zur Seite also unter `encodeURIComponent(name)`. `~datei` prüft der Server vor der Session-ID; eine UUID heißt nie so. Die CSP hat den Bereich `<origin>/<token>/~datei/<handle>/` (`artifact_csp`). Eine Umleitung prüft die CSP nicht auf den Pfad; dort schützt allein der zufällige Handle. Antworten hinter dem richtigen Token tragen auch bei 404, 403 und 416 `Access-Control-Allow-Origin: *`: Die Betrachter laufen mit leerer Herkunft und sähen sonst statt des Status nur einen Netzfehler. `common.js` bekommt `fetchFile` und `showLoadError` (Bild, Ton, PDF und die Textbetrachter nennen den Status).

### Grenze

`file_view_url` und `file_open_default` (`src-tauri/src/commands/viewer.rs`) prüfen mit `viewer::resolve`: Der Pfad ist absolut, enthält außer an Index 1 kein `:` (Datenstrom unter Windows, wie in `file_links::resolve`), ist eine Datei (sonst `FileNotFound`) und liegt nach `fs::canonicalize` unter einer kanonischen Wurzel aus `file_links::roots(&registry.changes_input(id, ChangesReach::Project)?).allowed` oder unter dem kanonischen `registry.scratchpad_dir(id)?` (sonst `FileNotAllowed`: „Liegt außerhalb des Vorhabens und des Scratchpads der Session“). Zum Ansehen gibt es keine Endungsprüfung: Der Betrachter läuft abgeschottet. Die Grenze prüft `file_view_url` beim Ausgeben der Adresse; der Server prüft sie bei einer Anfrage nicht noch einmal, nur dass der Handle gilt und die Datei unverändert dort liegt.

### Sperrliste

Es gilt die Positivliste `OPENABLE_EXTENSIONS` in `artifacts/mod.rs` (html, htm, md, markdown, json, jsonl, ndjson, yaml, yml, toml, ini, env, xml, csv, tsv, txt, log, diff, patch, mmd, mermaid, png, jpg, jpeg, gif, webp, avif, svg, ico, mp4, webm, mp3, wav, ogg, m4a, pdf, docx, xlsx, pptx, odt, ods, odp), geprüft am kanonischen Ziel: `is_program_locked(target)`. Ein Ordner ist nur als `.app` gesperrt, eine Datei, wenn ihre Endung fehlt oder nicht auf der Liste steht; ein Symlink `x.pdf` auf `y.sh` ist also gesperrt. Upstreams Sperrliste und das Ausführungsbit werden nicht übernommen, weil die Positivliste strenger ist und das Standardprogramm nach dem Typ wählt, nicht nach dem Ausführungsbit. `open_target`, die Artefakt-Liste (`Artifact.executable`), die Scratchpad-Liste (`ScratchpadEntry.executable`) und `file_open_default` nutzen dieselbe Funktion. Der Sperrsatz steht als Konstante in `src/components/ExecutableLockHint.tsx`: „Standardprogramm gesperrt: Dieser Dateityp könnte ein Programm starten.“ Der gesperrte Knopf ist `disabled` und nennt die Zeile per `aria-describedby`. `file_open_default` öffnet den übergebenen, nicht den kanonischen Pfad (`\\?\` versteht nicht jedes Programm).

### Range

Es gilt für Rohdateien aus `Source::Local`, `Source::Extern` und Handles, nicht für HTML (dort hängt die Brücke an, Spannen passten nicht mehr) und nicht für `Source::Remote` (der Host liefert ganz, wie bisher). Erlaubt ist genau eine Spanne `bytes=a-b`, `bytes=a-` oder `bytes=-n`; ein Ende hinter der Datei wird gekappt. Mehrere Spannen, eine andere Einheit oder kein Kopf: die ganze Datei mit 200. Eine unlesbare Spanne (auch `+5` oder ein Leerzeichen), `-0`, `a > b`, ein Start hinter dem Ende und jede Spanne einer leeren Datei: 416 mit `Content-Range: bytes */<größe>`. Sonst 206 mit `Content-Range: bytes a-e/<größe>`; ein offenes Ende `bytes=a-` läuft ungekappt bis zum letzten Byte, den Rest bestimmt der Client, indem er die Verbindung schließt. **Gestreamt, nie gepuffert:** `Reply.file` hält Datei, erstes Byte und Länge, `write_reply` setzt `Content-Length` auf die Länge und kopiert mit `seek`, `take(len)`, `io::copy` (`range::copy_span`, generisch über `Read + Seek` und `Write`), auch bei 200 ohne Kopf; upstream liest die ganze Datei und schneidet ab. Grund: WebKitGTK fragt ein `<video>` zuerst ohne `Range` an, und ein gekapptes offenes Ende bricht Sprünge in großen Dateien ab (`MediaError` 3). Neben `READ_TIMEOUT` gilt `WRITE_TIMEOUT` (60 s), gesetzt in `Connection::serve`. Wird die Datei beim Streamen kürzer, endet die Verbindung vor `Content-Length`. Jede Rohdatei-Antwort trägt `Accept-Ranges: bytes`.

### Fernsteuerung

`file_view_url` und `file_open_default` sind Klasse E (`NeverGuestOpen`, `IdKind::Session`) in `remote/access.rs`: Ein Gast ruft sie nie, auch nicht als Halter (ADR 059). Am Gast bleibt der Reiter „Scratchpad“ wie bisher: Bild über `useAssetUrl`, sonst „Keine Textvorschau“, kein Knopf fürs Standardprogramm. Es gibt kein neues MCP-Werkzeug.

### Einstieg in Stufe 1

Der Einstieg ist nur der Reiter „Scratchpad“ einer lokalen Session: Bild, Video, Ton und PDF zeigt der Betrachter (`src/features/viewer/`: `ViewerFrame`, `useViewerUrl`; die Adresse wird bei jedem Öffnen neu geholt und nie gespeichert), Text bleibt wie bisher. Unter „Im Explorer zeigen“ steht „Mit Standardprogramm öffnen“, gesperrt mit der Zeile `ExecutableLockHint`. Im Reiter „Artefakte“ sind der Kopf-Knopf „Öffnen…“ und der Knopf der Rest-Karte bei `executable` gesperrt, mit derselben Zeile. Dateilinks im Chat und die Ansicht „Dateien“ bleiben unberührt; Stufe 2 setzt die Bausteine in „Session-Dateien“ ein.

## Konsequenzen

- Der Handle ist die einzige Berechtigung der Route `~datei`: 32 Zufallszeichen hinter einem Zufalls-Token auf `127.0.0.1`. Die Grenze gilt beim Ausgeben; ein Handle zu einer Datei, die danach aus dem Vorhaben herausgenommen wird (Symlink, Umbenennen), liefert, solange der kanonische Pfad dieselbe Datei ist. Das nimmt die Stufe 1 hin.
- HTML hinter einem Handle liefe mit der Brücke im Rahmen; Stufe 1 gibt aus dem Reiter „Scratchpad“ nur Bild, Video, Ton und PDF heraus.
- Ein Handle verfällt nach 512 anderen Dateien; die Oberfläche fragt bei jedem Öffnen neu.
- Eine Rohdatei-Antwort hält keine Datei mehr im Speicher, auch ohne `Range`; ein Client, der nicht mehr liest, wird nach 60 s getrennt.
- `Artifact.executable` und `ScratchpadEntry.executable` kosten je Eintrag ein `canonicalize`.

## Offen für Stufe 2

- Betrachter am Gast: der Host liefert ganze Dateien ohne `Range` (`Source::Remote`), ein Video am Gast spult also nicht.
- Grenze für verlinkte Dateien (Entscheidung 1 der Story): Stufe 1 gilt für das Vorhaben und das Scratchpad der Session.
- Ob der Reiter „Scratchpad“ neben „Session-Dateien“ bleibt.
- Die Knöpfe „Im Editor öffnen“ und „Pfad kopieren“.
