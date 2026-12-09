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
- ~~Grenze für verlinkte Dateien (Entscheidung 1 der Story): Stufe 1 gilt für das Vorhaben und das Scratchpad der Session.~~ Erledigt, siehe „Nachtrag: Stufe 2, Session-Dateien“.
- Ob der Reiter „Scratchpad“ neben „Session-Dateien“ bleibt.
- Die Knöpfe „Im Editor öffnen“ und „Pfad kopieren“.

## Nachtrag: Stufe 2, Session-Dateien (Taiga 292, 387)

Stufe 2 erfasst die Dateien, die der Agent in seinen Antworten nennt, und das Scratchpad der Kommandozeile, listet sie je Session des Vorhabens und lässt Dateilinks im Chat darauf und auf Artefakte führen. Die Herkunft des Gedankens sind die Upstream-Stände 10a353fa (Erfassen), 35ab05f5 (Liste) und 27297d52 (Link-Ziel); übernommen ist die Idee, nicht der Diff: Upstreams namensbasierte Grenze, `record_linked_file`, die Sperrliste mit Ausführungsbit, `FileRef`, `file_reveal` und eine zweite Registrierung von `file_open_default` gibt es hier nicht.

### Erfassen

- **Tabelle** `session_links(session_id, path, first_seen_at, last_seen_at)`, Schlüssel `(session_id, path)`; die Zeilen verschwinden mit der Session (`ON DELETE CASCADE`). Ein Pfad, der noch einmal vorkommt, hebt nur `last_seen_at`.
- **Spalten** `sessions.cli_scratchpad_dir` (das Scratchpad der Kommandozeile) und `sessions.links_scanned`. Beide schreiben eigene Funktionen (`set_cli_scratchpad`, `load_cli_scratchpad`, `mark_links_scanned`), nicht `SessionRow`.
- **Parser** (`session_listing::links::link_candidates`): Er liest nur den Antworttext des Agenten (`AgentEvent::Text`), keine Werkzeugausgabe, kein Denken und keine Nutzernachricht. Treffer sind Inline-Code, dessen ganzer Inhalt ein Pfad ist, und Ziele von Markdown-Links (mit `<…>`, mit Titel, Prozent-Kodierung wird aufgelöst). Codeblöcke (` ``` ` und `~~~`) überspringt er. Es zählen nur absolute Pfade, keine UNC-Pfade (`\\…`, `//…`), und nur die Endungen von `filePathOf` in `src/lib/fileLinks.ts` (`OPENABLE_EXTENSIONS`, `VIEWABLE_EXTENSIONS`) samt `mp4`, `webm`, `mp3`, `wav`, `ogg`, `m4a`; ein angehängtes `:12` oder `:12:3` entfällt.
- **Scratchpad der Kommandozeile:** `AgentEvent::ScratchpadDir` (`system/init`) speichert den Ordner, sobald er sich ändert. Er ist Teil der Grenze (siehe unten).
- **Nachlesen:** `session_files_list` liest die alten Antworten einer Session einmal nach Pfaden durch und setzt dann `links_scanned`; die Erfassung im Betrieb schreibt bei jeder neuen Antwort mit.

### Grenze

`viewer::allowed_roots(registry, session_id)` liefert die Wurzeln aus ADR 023 (`file_links::roots(…).allowed`), das Scratchpad des Verwalters dieser Session und das Scratchpad der Kommandozeile dieser Session. Das Scratchpad einer anderen Session gehört nicht dazu. Ein Scratchpad-Ordner, der selbst ein symbolischer Link ist, fällt weg (`viewer::real_scratchpad`), weil er jeden Ordner, auf den er zeigt, zur Wurzel machte. `resolve_for_session` und alle Befehle unten prüfen nur über diese Funktion und `viewer::resolve`; `resolve` lehnt zusätzlich Netzwerkpfade (`\\…`, auch `\\?\UNC\…`) ab, bevor es auf das Dateisystem zugreift. Lesen und Öffnen prüfen mit den Wurzeln der **Besitzer-Session** (die Session der Gruppe bzw. des Links), nicht der anfragenden. Für Gäste gilt dieselbe Grenze, weil Liste und Lesen auf dem Host laufen. Dadurch gilt die Grenze für `file_view_url` und `file_open_default` jetzt mit dem Scratchpad der Kommandozeile.

### Liste

`session_files_list(sessionId)` liefert `SessionFilesListing`: je Session des Zuhauses der anfragenden Session (`home_members`, wie `files_history(Project)`) eine Gruppe, die anfragende zuerst, danach die übrigen nach Nummer absteigend; eine Gruppe ohne Dateien und ohne Fehler fehlt. Je Session gehören dazu die Dateien ihres Scratchpads (`SessionFileOrigin::Scratchpad`), ihres Scratchpads der Kommandozeile (`CliScratchpad`) und unter `Elsewhere` ihre geschriebenen (`session_files`) und genannten (`session_links`) Pfade, sofern sie in keinem Repository-Eintrag (`sources::sources`), nicht in `.artefakte` und in keinem Scratchpad liegen. Jede Datei muss `viewer::resolve` mit den Wurzeln aus ADR 023 und den beiden Scratchpads *dieser* Session bestehen, sonst fehlt sie ohne Fehler; es gibt kein `exists`, die Liste enthält nur vorhandene Dateien. Die Dateien einer Gruppe sind nach Ort, Ordner und Name sortiert. Ein Scratchpad, das sich nicht lesen lässt (nicht: das fehlt), steht als Satz in `errors`; `truncated` kommt von `scratchpad::list` (2000 Einträge je Ordner).

### Dateilinks

`file_link_resolve` sucht in den Wurzeln aus ADR 023 und den beiden Scratchpads der Session des Links, prüft in dieser Reihenfolge und schreibt nichts:

1. ohne Ordner und nicht gefunden → `name`;
2. `html`/`htm` → `external`;
3. im Repository-Eintrag → `pdf` ist `external`, sonst `view`;
4. in `.artefakte` → `artifact { file }` (so, wie `artifacts::artifact_file_of` die Datei nennt);
5. sonst in der Grenze → `sessionFile { path, line? }` mit dem kanonischen Pfad wie in `SessionFile.path`;
6. außerhalb → `FileNotAllowed`.

Eine PDF im Repository öffnet also weiter im Standardprogramm, eine PDF im Scratchpad zeigt der Betrachter. Eine HTML-Seite im Scratchpad ergibt `external` und öffnet sich: `file_link_open` prüft mit denselben Wurzeln wie `file_link_resolve` (ADR 023 und die beiden Scratchpads der Session, auch als Basen für relative Pfade; gemeinsame Hilfsfunktion `link_roots` in `commands/file_links.rs`), die Endungsprüfung von `file_links::resolve` bleibt.

### Befehle und Fernsteuerung

| Befehl | Argumente | Ergebnis | Klasse |
|---|---|---|---|
| `session_files_list` | `sessionId` (anfragende Session) | `SessionFilesListing` | `HostRead`, `IdKind::Session` |
| `session_file_read` | `sessionId` (Besitzer), `path` (absolut) | `FileContent` (wie `files_read`) | `HostRead`, `IdKind::Session` |
| `file_open_in_editor` | `sessionId` (Besitzer), `path`, `line?` | `()` (VS Code über `git::actions::open_file_in_vs_code`) | `NeverGuestOpen`, `IdKind::Session` |
| `file_link_resolve` | unverändert, zwei neue Varianten im Ergebnis | `FileLinkTarget` | unverändert `HostRead` |
| `file_view_url`, `file_open_default` | unverändert | unverändert | unverändert Klasse E, Grenze jetzt aus `allowed_roots` |

`file_open_in_editor` sperrt keine Programme: VS Code zeigt die Datei nur an und führt sie nicht aus; die Sperre aus „Sperrliste“ gilt fürs Standardprogramm. `scratchpad_list` und `scratchpad_read` bleiben, weil der Reiter „Scratchpad“ bleibt. Es gibt kein neues MCP-Werkzeug. Die Typen (`SessionFile`, `SessionFileGroup`, `SessionFileOrigin`, `SessionFilesListing`) stehen in `src-tauri/src/session_listing/model.rs`, die Feldnamen wie im Upstream-Typ.

### Migration

Die Nummer ist 053 (`053_session_links.sql`, am Ende der Liste; 051 gehört der Anleitung, ADR 092, 052 den Worktrees, ADR 093). Sie legt `session_links` an und ergänzt `sessions` um `cli_scratchpad_dir` und `links_scanned` (Standard 0, die alten Antworten jeder Bestands-Session werden also einmal nachgelesen).

### Oberfläche

Entwurf: `docs/design/2026-12-04_session-dateien/`. Aufruf der Befehle in `src/lib/sessionFiles.ts` (`listSessionFiles`, `readSessionFile`, `openFileInEditor`) neben `file_view_url` und `file_open_default` in `src/lib/viewer.ts`. Übernommen sind Upstreams 27297d52 (Knoten, `TreeToggle`, `FolderIcon`, `treeIndent`) und d58b04ac (vier Knöpfe), mit diesen Abweichungen:

- **Der Knoten** (`SessionFilesNode`, Zeilen aus `buildSessionRows`, Selbsttest `buildSessionRows.selftest.ts`) hängt in `FilesView` an keiner Reichweite und hat keinen Session-Filter: Er zeigt immer alle Gruppen der Liste, gelesen über die Session der Ansicht (`useSessionFiles`). Im Ort Session ist die eigene Gruppe mit ihren Orten offen und trägt „diese Session“, im Ort Übersicht sind alle Gruppen zu; im Ort Umsetzung gibt es keinen Knoten und keine Abfrage. Es gibt kein `exists`: Eine verschwundene Datei fehlt in der Liste, und eine offene zeigt den Zustand „gelöscht“ wie in „Dateien“; eine Datei, die es nicht mehr gibt, liest `session_file_read` als `missing`.
- **Besitzer:** Eine offene Datei trägt in `OpenTarget.ownerId` die Session der Gruppe. Lesen (`session_file_read`), Betrachter (`file_view_url`), VS Code und Standardprogramm laufen immer über sie, nicht über die Session der Ansicht, weil die Grenze für den Besitzer geprüft ist. Auch „Weitere Orte“ ist deshalb nur über den absoluten Pfad erreichbar und nicht über `entry_dir` (ADR 090).
- **Datei-Ansicht** (`SessionFileViewer`): Pfadkette „Session-Dateien / #n / Ort / Name“, Größe und Zeit aus der Liste und die Knöpfe „In VS Code öffnen“ (mit der obersten sichtbaren Zeile), „Im Ordner zeigen“ (`revealItemInDir` wie im Reiter „Scratchpad“), „Mit Standardprogramm öffnen“ und „Pfad kopieren“. „Mit Standardprogramm öffnen“ ist bei `SessionFile.executable` gesperrt, `ExecutableLockHint` steht darunter und der Knopf nennt ihn per `aria-describedby`. Bei `SessionFile.viewer` zeigt ein lokaler Nutzer den Betrachter (`ViewerFrame`, Adresse über den Besitzer), sonst und beim Gast zeigt `FileContentView` den Inhalt aus dem Core (Text, Bild, „Keine Vorschau“).
- **Gast:** Er liest und sieht den Knoten, hat aber nur „Pfad kopieren“ (`useSessionIsRemote`) und keinen Betrachter; die Befehle sind ohnehin `NeverGuestOpen` (siehe „Befehle und Fernsteuerung“).
- **Sprung aus dem Chat** (`FileLink`, `openFromLink`): `FileLinkSessionContext` trägt eine `LinkSession` (`sessionId` des Chats, `projectId` = `homeIdOf`); der Chat, das Popup im Dashboard und `Markdown` liefern und lesen sie, am Gast bleibt der Wert `null` und der Pfad Text. Die Beschriftung bei `sessionFile` ist „In Dateien öffnen“ (mit Zeile: „… · Zeile n“), bei `artifact` „In Artefakte öffnen“; `artifact` wählt die Datei in „Artefakte“ (`useArtifactsStore.select`) und wechselt dorthin. Ein `sessionFile` merkt `FilesView` als `PendingLink` (`path` absolut, `line`) und sucht ihn mit `findSessionFile` in der Liste (erst den genauen Pfad, dann ohne Groß-/Kleinschreibung und Trennzeichen unter Windows; `resolveLink.ts`, Selbsttest in `buildSessionRows.selftest.ts`). Ein Treffer klappt den Knoten bis zur Datei auf und zeigt sie. Fehlt sie, liest `FilesView` die Liste einmal neu und öffnet die Datei sonst trotzdem mit der Session des Links als Besitzer; die Grenze prüft der Core beim Lesen. Upstreams Meldung „Datei nicht gefunden“ entfällt, und Upstreams Feld `real` gibt es nicht, weil `SessionFile.path` schon der kanonische Pfad ist. Die Endungen `mp4`, `webm`, `mp3`, `wav`, `ogg`, `m4a` sind Links im Chat (`fileLinks.ts`).
- **Ohne Repository (#387, Upstream 379604c):** Der Reiter „Dateien“ erscheint in der Session bei `repositoryCount > 0` oder wenn das Vorhaben eine Session-Datei hat, in der Übersicht bei einem Repository im Vorhaben oder einer Session-Datei; die Umsetzung bleibt bei den Repositories. `useSessionFileCount` zählt nur ohne Repository und lädt beim Statuswechsel der Session und für einen wartenden Dateilink nach. `FilesView` zeigt dann die schlanke Form: keine Leiste, keine Übersicht, kein Verlauf, keine Git-Seite, keinen Zähler am Reiter; ohne geöffnete Datei steht „Keine Datei geöffnet“, und der Knopf in der Datei-Ansicht heißt „← Schließen“ statt „← Übersicht“. Die Liste lädt dort mit dem Status der Session nach, weil der Stempel der Changes nie wechselt. Strg P und `/files` bleiben an Repositories gebunden.
- **Unverändert** bleiben der Reiter „Scratchpad“ im Bereich „Aktivität“, die Ansicht einer Umsetzung und `ImplementationHeader`.

## Nachtrag: Video im AppImage (0.83.1, Taiga 433)

Das AppImage bündelte die Bibliotheken von GStreamer, aber keine Plugins, und sein `AppRun` zeigte `GST_PLUGIN_SYSTEM_PATH_1_0` in das Bündel. WebKit fand `appsink` und `autoaudiosink` nicht, der `WebKitWebProcess` brach beim ersten Video mit SIGABRT ab, und die Oberfläche stand bis zum Neustart. Das galt schon vor Stufe 1 für ein Video-Artefakt; seit Stufe 2 öffnet auch „Session-Dateien“ den Betrachter.

- **Konfiguration:** `bundle.linux.appimage.bundleMediaFramework` ist `true` (`src-tauri/tauri.conf.json`). Tauri lässt dann `linuxdeploy-plugin-gstreamer` laufen: Es kopiert jedes Plugin und die Helfer (`gst-plugin-scanner`, `gst-ptp-helper`) des Bauraums in `usr/lib/gstreamer-1.0/` und legt einen Hook an, der `GST_PLUGIN_SYSTEM_PATH_1_0`, `GST_PLUGIN_PATH_1_0`, `GST_PLUGIN_SCANNER_1_0` und `GST_PTP_HELPER_1_0` ins Bündel zeigen lässt und `GST_REGISTRY_REUSE_PLUGIN_SCANNER` auf `no` setzt. Was im AppImage steckt, bestimmen also die Pakete des Runners.
- **Pakete:** `release.yml` installiert zusätzlich `gstreamer1.0-libav` (H.264 und AAC), `gstreamer1.0-pulseaudio` (Ausgabe über Pulse und PipeWire) und `gstreamer1.0-gl`. `gstreamer1.0-plugins-base` (Opus, `appsink`) und `-good` (MP4, WebM, VP8/VP9, `autoaudiosink`) bringt `libwebkit2gtk-4.1-0` als Abhängigkeit mit. `-bad` fehlt: WebKit meldet nur, dass die WebVTT-Untertitel eingeschränkt sind.
- **Größe:** Das AppImage wächst von etwa 93 MiB (v0.83.0) auf etwa 160 MiB, weil das Skript alle Plugins der Pakete kopiert und nicht auswählt. Ein eigener Plugin-Ordner mit einer Auswahl (`GSTREAMER_PLUGINS_DIR`) machte es kleiner; er bleibt aus, weil eine Auswahl von Hand bei jeder neuen Version von WebKit ein fehlendes Element wie `appsink` übersehen kann, und dann stürzt der WebProcess wieder ab wie vor 0.83.1. Ein fehlender Decoder dagegen zeigt nur die Notiz (siehe „Fehlender Codec“).
- **Kindprozesse:** Alle neuen Variablen mit Pfad zeigen unter `$APPDIR`; `processes::command` nimmt sie heraus wie die anderen Einträge des Bündels (Test in `processes/tests.rs`). `GST_REGISTRY_REUSE_PLUGIN_SCANNER=no` hat keinen Pfad und bleibt; es betrifft nur Programme, die selbst GStreamer laden.
- **Fehlender Codec:** Fehlt dem AppImage ein Decoder (Probe: `libgstlibav.so` aus `usr/lib/gstreamer-1.0/` entfernt), meldet das `<video>` `error`, und der Betrachter zeigt „Das Video lässt sich hier nicht abspielen.“ Der WebProcess bleibt am Leben, die Oberfläche bedienbar. Der Betrachter ändert sich nicht.
- **Ton im Kern** bleibt wie in ADR 088 (`cpal`); die Plugins dienen nur Medien, die der Betrachter zeigt.
