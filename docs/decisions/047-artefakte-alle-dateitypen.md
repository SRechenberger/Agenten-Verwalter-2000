# 047 — Artefakte aller Dateitypen: Typ-Erkennung, Betrachter, Gruppierung nach Session

**Status:** angenommen · **Datum:** 2026-10-30 · ergänzt [ADR 026](026-artefakte.md)

## Kontext

Der Reiter „Artefakte“ zeigte nur HTML-Seiten direkt im Ordner `.artefakte`; Unterordner galten stillschweigend als Zubehör, die Session je Datei war die zuletzt schreibende. Agenten legen aber auch Bilder, Markdown, Daten, PDFs, Videos und Ton zum Ansehen ab, und mehrere Sessions eines Vorhabens bearbeiten dieselben Dateien.

**Artefakt (Definition):** eine Datei oder ein Ordner, den ein Agent für den Menschen im Vorhaben ablegt, um einen Sachverhalt zu veranschaulichen oder zum Ausprobieren anzubieten — Bericht, Dokument, Grafik, Diagramm, Bild, Video, Ton, strukturierte Daten. Ein Artefakt ist Anschauungsmaterial, kein Arbeitsergebnis im Repository. Prüfstein: Ist die Datei zum Anschauen gemacht oder für das Programm?

## Optionen

- Darstellung: (a) Inhalt in der App rendern (React) — verworfen: Dateiinhalt des Agenten liefe im Fenster der App mit deren Rechten; (b) Betrachter-Seite im selben abgeschotteten Rahmen wie HTML, ausgeliefert vom Artefakt-Server — gewählt.
- Bibliotheken der Betrachter (Markdown, Mermaid, pdf.js): (a) in die exe einbauen — bläht jede Version um mehrere MB auf; (b) neben die exe legen — das App-Update tauscht nur die exe ([ADR 041](041-app-update.md)); (c) über https von `cdn.jsdelivr.net` mit fester Version und `integrity`-Prüfsumme — gewählt; ohne Internet zeigt der Betrachter den Rohtext.
- Session je Artefakt: (a) zuletzt schreibende (bisher); (b) anlegende — gewählt, die zuletzt schreibende steht zusätzlich in der Meta-Zeile, wenn sie eine andere ist.

## Entscheidung

- **Typ:** `ArtifactKind` (Core, an die Oberfläche als kebab-case). Die einzige Zuordnungstabelle Endung → Typ ist `artifacts::kind_of`; ein Ordner mit `index.html` ist `Site`, sonst `Folder`. Die Oberfläche hält keine eigene Liste: `Artifact.viewable` sagt, ob ein Betrachter existiert.
- **Was ist ein Artefakt:** jede Datei direkt in `.artefakte` außer versteckten (Name mit `.` vorn; `.env*` zählt als Konfiguration und bleibt sichtbar), und jeder Unterordner, der kein Zubehör ist. **Zubehör** ist ein Unterordner, dessen Name mit `_` beginnt, der so heißt wie eine HTML-Datei daneben ohne Endung, oder auf den eine HTML-Datei direkt im Ordner mit `"<name>/`, `'<name>/` oder `"./<name>/` verweist. Die `_`-Regel steht in der Anweisung an den Agenten; die beiden anderen fangen Altbestand.
- **Anlegende Session:** `session_files.first_touched_at` (Migration 17) setzt nur der erste Eintrag einer Session für einen Pfad. Einträge von davor tragen dort ihre damals letzte Uhrzeit, die wahre erste kennt niemand mehr. Anlegend ist die Session mit der kleinsten ersten Uhrzeit. Bei Ordnern zählt jede Datei darin.
- **Betrachter:** `<baseUrl><datei>?view=1` liefert eine Betrachter-Seite (`artifacts/viewers/shell.html` + `<typ>.js`, per `include_str!`) mit Kommentar-Brücke und derselben CSP wie jede Artefakt-Seite; die Seite holt die Rohdatei per `fetch` aus demselben Ordner. Der Dateiname geht als JSON-String (`</` maskiert) und nur aus dem geprüften Ziel in die Seite. Die Weiche ist `viewers::page(kind)`; ein neuer Betrachter ist eine `.js` und eine Zeile. Ohne `?view=1` liefert der Server die Datei selbst, ein Ordner-Ziel `<ordner>/` dessen `index.html`. Ein Ordner ohne `index.html` zeigt `<ordner>/?view=1` als Ordner-Betrachter; seine Dateiliste kommt von `<ordner>/?list=1` (JSON, höchstens 3 Ebenen und 2000 Einträge).
- **Rest-Karte:** Typen ohne Betrachter zeigt die App als Karte mit Typ, Name, Größe, Änderung und den Knöpfen „Mit Standardprogramm öffnen“ und „Im Explorer zeigen“. Sie zeigt nur Angaben des Core, nie Dateiinhalt — keine Agenten-Datei wird im Fenster der App gerendert.
- **Liste:** gruppiert nach anlegender Session (`groupArtifacts`), eigene Session zuerst, dann nach neuestem Artefakt, „Ohne Zuordnung“ zuletzt; Gruppen aufklappbar, Klappzustand flüchtig je Vorhaben.
- **Karte im Chat:** jede Schreibaktion in `.artefakte` oder in einen Nicht-Zubehör-Ordner darin ergibt eine Karte (bei Ordnern für den Ordner) mit Typ-Abzeichen; ältere Karten ohne Typ gelten als HTML.

## Konsequenzen

- Ordnergröße und Dateizahl werden bis zwei Ebenen tief und höchstens 1000 Einträge weit gezählt; ein riesiger Ordner zeigt dann zu kleine Zahlen statt die Liste aufzuhalten.
- Betrachter mit Bibliothek brauchen Internet; ohne zeigen sie Rohtext. Bild, Video und Ton laufen ohne Bibliothek.
- `Artifact.session_*` bedeutet jetzt **anlegende** Session; Leser, die „zuletzt bearbeitet“ meinten, nehmen `last_session_*`.
- Kommentare auf einer Betrachter-Seite tragen Selektoren der Betrachter-Seite (z. B. `img`), nicht des Dateiinhalts.
- PDF rechnet im Hauptthread: ein Worker von fremder Herkunft startet unter der CSP nicht und meldet keinen Fehler. Der Betrachter lädt `pdf.worker.min.mjs` als Modul mit Prüfsumme; sehr große PDFs können die Seite kurz anhalten.
- Kommentare auf Inhalte in der Vorschau des Ordner-Betrachters (zweiter Rahmen) erreichen die App nicht; Ordner-Kommentare gehen nur auf Baumzeilen und Raster-Kacheln.
- „Mit Standardprogramm öffnen“ öffnet bei einer Website `index.html`, bei einem Ordner ohne `index.html` den Ordner im Explorer. Das gilt nur für Dokumente und Medien (Liste in `artifacts/mod.rs`); Programme, Skripte und unbekannte Typen öffnet der Knopf nicht und nennt stattdessen „Im Explorer zeigen“, denn ein Agent darf nichts ablegen, das ein Klick des Benutzers ausführt.

## Nachtrag 2026-11-23: Zubehör ohne Seitentext (Taiga #29, #34)

Zubehör sind nur noch Unterordner, deren Name mit `_` beginnt, und Unterordner, die so heißen wie eine HTML-Datei direkt daneben ohne Endung (Vergleich klein geschrieben). Die Regel „eine HTML-Seite verweist mit `"<name>/`, `'<name>/` oder `"./<name>/` hinein“ in der Entscheidung oben gilt nicht mehr; sie bleibt dort als Geschichte stehen.

Warum: Der Text löste Fehlalarm aus. Ein Ordner wie `daten/` verschwand aus der Liste, sobald irgendeine Seite einen Link dorthin oder ein JSON-Beispiel mit `"daten/…"` enthielt, und der Benutzer sah ihn nirgends mehr. Dazu las die Liste bei jedem Abruf bis zu 1 MiB je HTML-Seite, und `artifact_file_of` tat es unter der Session-Sperre. Die Namen der HTML-Dateien kommen jetzt aus den Verzeichniseinträgen, ohne dass eine Datei geöffnet wird; gelesen werden nur noch die Anfänge für die Titel (bis 64 KiB).

## Nachtrag 2026-11-24: Betrachter folgen dem Schema der App (Taiga #225)

Der abgeschottete Rahmen sieht nur das Schema des Systems (`prefers-color-scheme`), nicht die Einstellung „Farbschema“ der App: Bei „Hell“ und dunklem System blieben Text, Markdown und Mermaid dunkel.

- **Parameter:** `artifactUrl` hängt `scheme=light` oder `scheme=dark` an die Adresse des Rahmens, wenn die Einstellung `light` oder `dark` ist; bei `system` fehlt er. `ArtifactFrame` liest die Einstellung; ein Wechsel ändert die Adresse und lädt den Rahmen neu. Der Server reicht den Parameter durch und wertet ihn nicht aus; jede Seite ignoriert andere Werte.
- **Betrachter:** `common.js` setzt `data-theme` an `<html>` aus dem Parameter, bevor das Skript des Betrachters läuft. `shell.html` gilt dunkel unter `:root[data-theme='dark']` und unter `@media (prefers-color-scheme: dark)` mit `:root:not([data-theme='light'])`. Markdown (Codeblöcke) und Mermaid fragen dieselbe Hilfe `isDarkScheme` in `common.js`: dunkel ist `data-theme="dark"`, oder das Attribut fehlt und das System meldet dunkel. Der Ordner-Betrachter gibt den Parameter an die Vorschau in seinem zweiten Rahmen weiter. Bild (Hintergrund hell oder dunkel per Knopf), Video (schwarz), PDF (weiße Seiten) und Ton (Farben aus der Shell) haben keine eigene Abhängigkeit vom System.
- **HTML-Artefakte:** Die Brücke setzt dasselbe Attribut aus dem Parameter und lässt ein vorhandenes `data-theme` der Seite stehen, wenn der Parameter fehlt. Eine Seite folgt der App, wenn sie dunkle Farben unter `:root[data-theme="dark"]` und unter `@media (prefers-color-scheme: dark)` mit `:root:not([data-theme="light"])` schreibt; eine Seite, die nur auf `prefers-color-scheme` hört, bleibt beim System. Die Anweisung an die Agenten (`artifacts_prompt`) nennt das in einem Satz.
- **Bekannte Grenze:** Ein Link auf eine andere Seite innerhalb eines Artefakts trägt den Parameter nicht; die Folgeseite folgt dann dem System. Die Brücke hängt am Ende von `body`, das Attribut steht also erst nach dem Aufbau der Seite; ein Skript der Seite, das beim Laden `data-theme` liest, sieht es nicht.

## Nachtrag: Sperre in der Rest-Karte (ADR 091, Taiga 292)

„Mit Standardprogramm öffnen“ ist bei `Artifact.executable` gesperrt, in der Rest-Karte wie im Kopf, mit einem Satz als Grund; Grundlage ist die Positivliste `OPENABLE_EXTENSIONS` am kanonischen Ziel (`is_program_locked`): [ADR 091](091-betrachter.md).
