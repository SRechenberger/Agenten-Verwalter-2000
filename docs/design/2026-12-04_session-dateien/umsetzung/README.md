# Bilder der Umsetzung „Session-Dateien“

`u1-*.png` und `u2-*.png` stammen aus den Lanes der Oberfläche (siehe `../README.md`). `p-*.png` sind der Probelauf der
Abschluss-Station auf dem zusammengeführten und mit dem Zielstand abgeglichenen Stand, verglichen mit
`../entwurf-session-dateien.html`.

## Probelauf

Die echte App (`pnpm tauri dev`) unter Linux, isoliert: Vite-Port 1511 mit `--strictPort`, eigenes `Xvfb :111`,
Wegwerf-`HOME`, Daten per SQLite. Die Datenbank entstand aus den Migrationen des Zielstands (Version 51), die App migrierte
sie beim ersten Start. Statt der Kommandozeile lief eine Attrappe (`VERWALTER_CLAUDE_PATH`), die nur Stream-Zeilen
antwortet, damit eine Nachricht den Status einer Session wechselt, ohne Kontingent. Klicks per XTEST auf `:111`,
Befehle und DOM-Proben über einen Treiber, den eine eigene Vite-Konfiguration in die Seite lädt. Dunkel: Neustart mit
`color_scheme = dark` im Seed, geprüft an der Klasse `dark` am `<html>`.

Daten: Vorhaben „Alpha“ mit Wegwerf-Repository und den Sessions #1 „Kern bauen“ und #2 „Review“ (je PNG, PDF,
`probe.sh`, Unterordner `logs`) und einer Umsetzung mit Station #3; #1 hat ein Scratchpad der Kommandozeile mit
`ausgabe.txt`, eine geschriebene Datei (`notizen/stand.md`) und eine alte Agenten-Antwort mit sechs Pfaden
(`notizen/plan.md`, `bild.png:3`, ein Artefakt, eine Datei im Repository, eine Datei außerhalb des Vorhabens,
`notizen/neu.md`, die erst im Lauf entsteht). Vorhaben „Beta“ ohne Repository, Session #1 zuerst ohne Dateien.

| Kriterium | Bild | Ergebnis |
| --- | --- | --- |
| K1 Knoten, Ort Session | `p-k1-knoten-hell`, `p-k1-knoten-dunkel` | Knoten unter dem Repository, #1 oben, offen, „diese Session“; „Scratchpad“, „Scratchpad Kommandozeile“, „Weitere Orte“ mit `plan.md` („verlinkt“) und `stand.md`; die Datei außerhalb fehlt (auch in `session_files_list`). |
| K2 Übersicht | `p-k2-uebersicht-hell` | Beide Sessions, zugeklappt. |
| K3 Datei-Ansicht | `p-k3-bild-hell`, `p-k3-pdf-hell`, `p-k3-text-cli-hell`, `p-k3-gesperrt-hell` | Bild und PDF im Betrachter, `ausgabe.txt` als Text; Pfadkette, Größe (33807 B = 33,0 KB, 556 B, 26 B, 21 B) und Zeit wie `stat`; vier Knöpfe; bei `probe.sh` „Mit Standardprogramm öffnen“ gesperrt, Satz per `aria-describedby`. „Pfad kopieren“ legte den Pfad in die Zwischenablage von `:111` (gelesen mit Tk, `xclip` fehlt). |
| K4 Dateilinks im Chat | `p-k4-chat-links-hell`, `p-k4-klick-md-hell`, `p-k4-artefakt-hell`, `p-k4-aussen-fehler-hell` | Beim Zeigen: „In Dateien öffnen“, „In Dateien öffnen · Zeile 3“, „In Artefakte öffnen“, Repository-Link „In Dateien öffnen“ (Ziel `view` wie bisher). Klick auf `plan.md` öffnet „Dateien“ mit der Datei im Knoten, der Artefakt-Link „Artefakte“ mit der Datei, der Link außerhalb zeigt „Datei nicht geöffnet: Liegt außerhalb des Vorhabens“ in der Fehlerleiste. |
| K5 Grenze am Kern | – | `session_file_read` mit #2 als Besitzer auf `ausgabe.txt` im Scratchpad der Kommandozeile von #1 → `fileNotAllowed`; mit #1 als Besitzer → Text. |
| K6 Ohne Repository | `p-k6-ohne-datei-session-hell`, `p-k6-reiter-erscheint-hell`, `p-k6-schlank-session-hell`/`-dunkel`, `p-k6-schlank-uebersicht-hell`/`-dunkel`, `p-k6-link-schliessen-hell` | Ohne Datei nur „Chat“; nach Dateien im Scratchpad und einem Statuswechsel erscheint „Dateien“ in schlanker Form (keine Leiste, keine Übersicht, „Keine Datei geöffnet“); der Dateilink im Chat öffnet `idee.md`. |
| K7 Umsetzung | `p-k7-umsetzung-hell` | Reiter „Dateien“ der Umsetzung ohne Knoten; `ImplementationHeader.tsx` ist gleich dem Zielstand. |
| K8 Reiter „Scratchpad“ | `p-k8-scratchpad-reiter-hell` | Unverändert da, zeigt die Dateien; `src/features/background/` ist gleich dem Zielstand. |
| K9 Migration | `p-k9-migration-weitere-orte` | Datenbank des Zielstands (Version 51) ohne Fehler auf 52 migriert; das Nachlesen füllte `session_links` (sechs Pfade) und „Weitere Orte“. |
| K10 Nachträge | `p-k10a-geloescht-hell`, `p-k10-link-neue-datei-hell`, `p-k6-link-schliessen-hell`, `p-k3-*` | Gelöschte offene Datei nach Statuswechsel: „Datei gibt es nicht mehr / Sie wurde gelöscht.“ (Fix-Runde 1, siehe unten), keine leere Fläche, kein Fehler in der Konsole. Link auf die neu angelegte `neu.md` öffnet sie. Knopf ohne Repository „← Schließen“, mit Repository „← Übersicht“. |

Nicht geklickt, weil sie fremde Programme starten: „In VS Code öffnen“, „Im Ordner zeigen“
(`revealItemInDir` in `src/features/files/SessionFileViewer.tsx`) und „Mit Standardprogramm öffnen“. Den Gast gibt es
ohne zweites Gerät nicht; ihn regeln `useSessionIsRemote` in `SessionFileViewer.tsx` (nur „Pfad kopieren“, kein
Betrachter) und `FileLinkSessionContext` in `src/features/chat/ChatTimeline.tsx` (keine Dateilinks).

## Fix-Runde 1 (K10a)

Im Probelauf zeigte die gelöschte, offene `bericht.pdf` rot „Datei nicht gefunden: …“, weil `session_file_read` den
Fehler `FileNotFound` aus der Grenze weitergab. Jetzt liest `session_listing::read` eine Datei, die es nicht mehr gibt,
als `missing`. Nachweis in der echten App wie oben, aber auf Vite-Port 1515 mit `--strictPort`, eigenem `Xvfb :115`,
neuem Wegwerf-`HOME` und neu angelegter Datenbank: `bericht.pdf` von #1 öffnen, im Dateisystem löschen, eine Nachricht
an die Attrappe (Statuswechsel). Die Ansicht zeigt „Datei gibt es nicht mehr / Sie wurde gelöscht.“, ohne Fehler in
der Konsole (`p-k10a-geloescht-hell`). `session_file_read` auf den Pfad gibt `{"kind":"missing"}`, auf `bericht.pdf`
ohne Ordner weiter `fileNotAllowed` („Kein absoluter Pfad“). In der Pfadkette fehlt dabei der Ort, weil die Liste nur
vorhandene Dateien führt.
