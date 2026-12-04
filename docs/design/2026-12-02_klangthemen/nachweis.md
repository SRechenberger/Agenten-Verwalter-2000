# Nachweis Klangthemen (Taiga 368, ADR 089)

Ziel: Ein importiertes Klangthema spielt seine eigenen Töne, beim ▶ im Editor und bei einer neuen Karte im Dashboard. Die
App läuft aus diesem Branch mit Wegwerf-Daten; deine echten Vorhaben und Einstellungen bleiben unberührt.

`beispiel-klangthema.zip` (neben dieser Datei) setzt drei Arten auf eigene Dateien, je ein ruhiger Sinus von 1,5 s, gut
von den kurzen eingebauten Tönen (Glocke, Tropfen, Klopfen) zu unterscheiden:

| Art | Datei | Ton | Pegel |
|---|---|---|---|
| Rückfrage | `question.ogg` | 440 Hz | 100 % |
| Blockiert | `blocked.mp3` | 660 Hz | 100 % |
| Fehler | `error.wav` | 330 Hz | 50 % (etwa 6 dB leiser) |

Für die Karte nimmt der Nachweis die Hilfsdateien des Tonsignal-Nachweises, `../2026-12-02_tonsignal/nachweis/seed` und
`../2026-12-02_tonsignal/nachweis/attrappe` (siehe [dort](../2026-12-02_tonsignal/nachweis.md)): Sie legen das Vorhaben
„Nachweis Ton“ mit der Session „Fragt gleich“ an, die eine Rückfrage stellt.

## Linux (bash)

Vom Probelauf selbst durchlaufen, bis auf das Hören (Aufnahme aus einer eigenen Null-Senke).

```bash
W=/pfad/zum/worktree                  # Ordner dieses Branches
D=$(mktemp -d)                         # Wegwerf-Daten
pnpm -C "$W" install --frozen-lockfile
node "$W/docs/design/2026-12-02_tonsignal/nachweis/seed" "$D"
CARGO_HOME="$HOME/.cargo" RUSTUP_HOME="$HOME/.rustup" HOME="$D" NACHWEIS_SEKUNDEN=180 \
  VERWALTER_CLAUDE_PATH="$W/docs/design/2026-12-02_tonsignal/nachweis/attrappe" \
  pnpm -C "$W" tauri dev
```

Die Attrappe stellt ihre Rückfrage 180 Sekunden nach dem Start (`NACHWEIS_SEKUNDEN`); bis dahin ist Zeit für Schritt 1 bis 3.

1. Einstellungen → Allgemein → Abschnitt „Töne“ → Zeile „Klangthemen“ → „Importieren …“, die Datei
   `$W/docs/design/2026-12-02_klangthemen/beispiel-klangthema.zip` wählen. In der Liste steht „Beispiel-Klangthema · 3 eigene Töne“.
2. Auf die Zeile „Beispiel-Klangthema“ klicken: Sie ist jetzt „aktiv“. In „Töne je Art“ steht bei Rückfrage und Blockiert
   „wie Klangthema · eigene Datei“.
3. „Bearbeiten“, dann ▶ in den Zeilen Rückfrage, Blockiert und Fehler: drei ruhige Sinustöne von 1,5 s (Fehler leiser), keine
   Glocke. „← Klangthemen“ führt zurück.
4. Warten (gern das Fenster minimieren): Die Rückfrage „Hörst du das Tonsignal?“ kommt, und es klingt der Sinus von 440 Hz aus
   `question.ogg`, nicht die Glocke. Im Dashboard steht die Karte „Rückfrage“.
5. Aufräumen: App beenden (Strg+C im Terminal), `rm -rf "$D"`.

## Windows (PowerShell)

Nicht im Probelauf geprüft (kein Windows-Rechner). Wie beim Tonsignal nimmt dieser Weg die echte Claude-Kommandozeile mit
deinem Konto (die Attrappe ist ein Node-Skript und startet unter Windows nicht als Programm): zwei kurze Antworten mit Haiku,
ihr Verlauf landet in deinem echten Claude-Ordner. Der Kern liest den Datenordner der App über `USERPROFILE`.

```powershell
$W = "C:\pfad\zum\worktree"                                    # Ordner dieses Branches
$D = Join-Path $env:TEMP ("verwalter-nachweis-" + [guid]::NewGuid())
New-Item -ItemType Directory $D | Out-Null
pnpm -C $W install --frozen-lockfile
node "$W\docs\design\2026-12-02_tonsignal\nachweis\seed" $D claude
$env:VERWALTER_CLAUDE_PATH = (Get-Command claude).Source       # vor dem Umstellen von USERPROFILE ermitteln
$env:CLAUDE_CONFIG_DIR = Join-Path $env:USERPROFILE ".claude"  # Anmeldung der Claude-Kommandozeile bleibt deine
$env:CARGO_HOME = Join-Path $env:USERPROFILE ".cargo"
$env:RUSTUP_HOME = Join-Path $env:USERPROFILE ".rustup"
$env:USERPROFILE = $D
pnpm -C $W tauri dev
```

1. Kurz nach dem Start fragt Claude „Hörst du das Tonsignal?“; es klingt noch die eingebaute Glocke (kein Klangthema aktiv).
   Die Karte „Rückfrage“ im Dashboard mit „Ja“ beantworten.
2. Einstellungen → Allgemein → Abschnitt „Töne“ → Zeile „Klangthemen“ → „Importieren …“, die Datei
   `$W\docs\design\2026-12-02_klangthemen\beispiel-klangthema.zip` wählen.
3. Auf die Zeile „Beispiel-Klangthema“ klicken (danach „aktiv“), dann „Bearbeiten“ und ▶ in den Zeilen Rückfrage, Blockiert
   und Fehler: drei ruhige Sinustöne von 1,5 s (Fehler leiser), keine Glocke.
4. Im Vorhaben „Nachweis Ton“ die Session „Fragt gleich“ öffnen und schreiben: „Stelle mir mit dem Werkzeug AskUserQuestion
   genau eine Frage: „Hörst du das Klangthema?“ mit den Optionen „Ja“ und „Nein“. Tu sonst nichts.“ Wenn die Frage kommt,
   klingt der Sinus von 440 Hz aus `question.ogg`, nicht die Glocke. Wer will, minimiert das Fenster vorher über die Taskleiste.
5. Aufräumen: App schließen, PowerShell-Fenster schließen (die Variablen gelten nur dort),
   `Remove-Item -Recurse -Force $D`.

Zeigt `Get-Command claude` eine `.cmd`-Datei statt `claude.exe`, nimm den Pfad der `claude.exe` (Installation unter
`%USERPROFILE%\.local\bin`). Erscheint statt der Rückfrage die Karte „Fehler“ (Claude startet nicht), ist nur Schritt 4
gescheitert; ▶ im Editor (Schritt 3) bleibt ein gültiger Nachweis der Wiedergabe.

## Ergebnis eintragen

Linux und Windows je: ▶ im Editor spielt die drei Sinustöne (ja/nein); die neue Rückfrage spielt den Sinus statt der Glocke
(ja/nein). Der Master trägt beides im Brief unter „Nachweis (Nutzer)“ ein.
