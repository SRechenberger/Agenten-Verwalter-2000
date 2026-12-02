# Nachweis Tonsignal (Taiga 367, ADR 088)

Ziel: Eine neue Karte im Dashboard ist hörbar, ohne dass du vorher in die App klickst; unter Linux auch bei
minimiertem Fenster. Die App läuft aus diesem Branch mit Wegwerf-Daten, deine echten Vorhaben und Einstellungen
bleiben unberührt. Erwartet wird die Glocke (Standard der Art „Rückfrage“) bei 70 % Gesamtlautstärke.

Hilfsdateien in `nachweis/` (ohne Endung, damit ESLint sie nicht prüft; ES-Module, Node 22.13 oder neuer):

- `seed <ordner> [claude]` legt in einem leeren Wegwerf-Ordner die Datenbank des Verwalters an, mit dem Vorhaben
  „Nachweis Ton“, der Session „Fragt gleich“ und einer wartenden Nachricht. Die Nachricht startet beim App-Start den
  Agenten; du musst dafür nichts anklicken.
- `attrappe` steht für die Claude-Kommandozeile (über `VERWALTER_CLAUDE_PATH`): Sie spricht kein Modell an und
  verbraucht kein Kontingent, wartet 30 Sekunden (`NACHWEIS_SEKUNDEN`) und stellt dann eine Rückfrage.

## Linux (bash)

Vom Probelauf selbst durchlaufen (bis auf das Hören: Aufnahme aus einer eigenen Null-Senke, Glocke −6,2 dBFS).

```bash
W=/pfad/zum/worktree                  # Ordner dieses Branches
D=$(mktemp -d)                         # Wegwerf-Daten
pnpm -C "$W" install --frozen-lockfile
node "$W/docs/design/2026-12-02_tonsignal/nachweis/seed" "$D"
CARGO_HOME="$HOME/.cargo" RUSTUP_HOME="$HOME/.rustup" HOME="$D" \
  VERWALTER_CLAUDE_PATH="$W/docs/design/2026-12-02_tonsignal/nachweis/attrappe" \
  pnpm -C "$W" tauri dev
```

1. Warten, bis das Fenster erscheint. Nicht hineinklicken.
2. Das Fenster sofort über die Fensterleiste oder den Titel deines Fenstermanagers minimieren (nicht über die App).
3. Etwa 30 Sekunden nach dem Start der Session kommt die Rückfrage „Hörst du das Tonsignal?“: Die Glocke klingt,
   während das Fenster minimiert ist.
4. Fenster hervorholen: Im Dashboard steht die Karte „Rückfrage“. Beantworten oder die App schließen.
5. Aufräumen: App beenden (Strg+C im Terminal), `rm -rf "$D"`.

Hinweise: `pnpm` legt unter dem Wegwerf-HOME seinen Store an und holt dort einmal seine eigene Version. Die App
öffnet unter Linux die Standard-Ausgabe über das ALSA-Plugin von PipeWire; wer den Ton auf ein anderes Gerät lenken
will, setzt `PIPEWIRE_NODE=<senke>` (nicht `PULSE_SINK`).

## Windows (PowerShell)

Nicht im Probelauf geprüft (kein Windows-Rechner). Die Attrappe ist ein Node-Skript und lässt sich unter Windows
nicht direkt als Programm starten; darum nimmt dieser Weg die echte Claude-Kommandozeile mit deinem Konto: eine
einzige kurze Antwort mit Haiku, und ihr Verlauf landet in deinem echten Claude-Ordner. Der Kern liest den
Datenordner der App über `USERPROFILE` (`standalone::home_dir`).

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

1. Warten, bis das Fenster erscheint. Nicht hineinklicken und keine Taste im Fenster drücken.
2. Nach wenigen Sekunden stellt Claude die Rückfrage „Hörst du das Tonsignal?“: Die Glocke klingt, ohne dass du
   vorher in die App geklickt hast.
3. Wer zusätzlich minimiert prüfen will: Fenster direkt nach dem Erscheinen über die Taskleiste minimieren.
4. Aufräumen: App schließen, PowerShell-Fenster schließen (die Variablen gelten nur dort),
   `Remove-Item -Recurse -Force $D`.

Zeigt `Get-Command claude` eine `.cmd`-Datei statt `claude.exe`, nimm den Pfad der `claude.exe` (Installation unter
`%USERPROFILE%\.local\bin`). Erscheint statt der Rückfrage die Karte „Fehler“ (Claude startet nicht), ist der Weg
gescheitert; das ist kein Befund am Tonsignal.

## Ergebnis eintragen

Linux: Glocke bei minimiertem Fenster gehört (ja/nein). Windows: Glocke ohne vorherigen Klick gehört (ja/nein).
Der Master trägt beides im Brief unter „Nachweis (Nutzer)“ ein.
