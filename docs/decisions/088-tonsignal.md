# 088 — Tonsignal bei neuer Dashboard-Karte

**Status:** umgesetzt (Taiga 367, Task 373, Version 0.82.0, Lane `ton`) · **Datum:** 2026-12-02 · keine Migration, `PROTOCOL` unverändert

Entwurf: [`docs/design/2026-12-02_tonsignal/`](../design/2026-12-02_tonsignal/README.md).

## Kontext

Wer an etwas anderem arbeitet oder das Fenster minimiert hat, merkt nicht, dass im Dashboard eine neue Karte wartet
(Rückfrage, Rechte-Abfrage, Fehler …). Taiga 367 verlangt ein Tonsignal: Eine neue Karte spielt auf diesem Gerät
einen Ton ihrer Art, auch bei minimiertem Fenster; je Art an oder aus, mit eigenem Ton und eigener Lautstärke relativ zur
Gesamtlautstärke, eingestellt im neuen Abschnitt „Töne“ unter „Allgemein“. Taiga 368 (Klangthemen) baut darauf auf.

## Entscheidungen der Planung 0.82.0 (2026-12-02)

- **D1 „Message“** ist eine neue Karte im Dashboard (`DashboardTaskKind`). Session-Nachrichten klingen nicht.
- **D2 Vordergrund:** kein Stummschalten; jede Art lässt sich einzeln ausschalten.
- **D3 Standard je Art:** Stufe „Hält einen Agenten an“ (`question`, `permission`, `sessionTool`) Glocke, an. Stufe
  „Wartet auf dich“ (`blocked`, `asks`, `requests`, `review`, `answer`, `planChange`, `cancelRequest`, `byYou`,
  `returnsExhausted`, `masterMissing`) Tropfen, an. Stufe „Fehler und Pausen“ (`error`, `paused`) Klopfen, an. `ready`
  Zirpen, aus. `done` Gong, aus. Lautstärke der Art 100 %, Gesamtlautstärke 70 %, Schalter „Töne“ an. Zuordnung Art →
  Stufe wie `tierOf` in `src/features/dashboard/postfach.ts`, ohne `blocking` (`tierOfKind`).
- **D4 Speicher:** eine Einstellung `sounds` in der Tabelle `settings` (Schlüssel-Wert, JSON) über `settings_update` mit der
  Variante `SettingsChange::Sounds`. Kein neuer Befehl für die Einstellungen, keine Klasse in `remote/access.rs`, keine
  Migration. `settings_load` und `settings_update` sind `LocalOnly`: ein Gast hat seine eigenen Töne.
- **D5 Erkennen** in `useDashboard` (Oberfläche) über die reine Funktion `pickSignal`. Der erste Stand nach dem Start und
  jeder Stand nach `remote://changed` (Verbinden, Neuverbinden, Übernahme, Ende einer Freigabe) setzen nur die Basis, ohne
  Ton. Kein Eingriff in `App.tsx`.
- **D6 Mehrere neue Karten:** ein Ton, der der ersten neuen Karte in der Reihenfolge des Kerns (`sort_tasks`: dringendste
  zuerst), deren Art klingt. Eine ausgeschaltete Art schluckt den Ton einer anderen nicht. Sperre 3 s: Ein Ton in der
  Sperre fällt weg und wird nicht nachgeholt.
- **D7 Töne:** fünf eingebaute, selbst erzeugt von `scripts/sounds.ts` (CC0, Herkunft in `src-tauri/sounds/README.md`):
  `bell` Glocke, `drop` Tropfen, `knock` Klopfen, `chirp` Zirpen, `gong` Gong. WAV, 16 bit, mono, unter 1 s.
- **D8 Probehören:** ▶ spielt den Ton der Zeile in Gesamtlautstärke × Lautstärke der Art, auch wenn die Art oder „Töne“
  aus ist.
- **D9 Technik** nach der Probe, siehe unten.
- **D10 Windows (nur V-W)** entfällt mit V-K; `tauri.conf.json` bleibt unverändert.
- **D11 Schnittstelle für die Klangthemen (Taiga 368):** Vertrag V-T. „Leer“ beim Ton einer Art fällt an genau einer Stelle
  (`resolveSound`, dort `soundOf`) durch; Taiga 368 schiebt dort das Klangthema ein und ergänzt `SoundSource` um eine Datei.
- **D12 Dokumentation:** diese ADR. Keine Migration, `PROTOCOL` unverändert.

## Technik: Ergebnis der Probe und Wahl V-K

Die Probe prüfte die Wiedergabe in der WebView (V-W: `HTMLAudioElement`, Dateien im Bündel) gegen den Kern (V-K: `cpal`).
P1 und P2 spielten im Dev-Build (ohne Geste, minimiert, Kern-Ereignis → Ton etwa 600 ms). P3 spielte nicht: Das AppImage
bringt die GStreamer-Bibliotheken, aber keine einzige Erweiterung mit, und sein AppRun setzt `GST_PLUGIN_SYSTEM_PATH_1_0`
auf das Bündel; `autoaudiosink` fehlt, `play()` hängt ohne Fehler, auch nach einem Klick. P4 (`cpal`) spielte hörbar.

**Gewählt: V-K, Wiedergabe im Kern mit `cpal`** (schon Abhängigkeit seit ADR 009). Der Befehl `sound_play` (`commands/sounds.rs`, wie die übrigen Befehle in `lib.rs` unter `commands::`; er ruft `sounds::play` aus einem Blockier-Thread) ist `LocalOnly`:
Ein Gast spielt auf seinem eigenen Rechner. Die WAV-Dateien liegen unter `src-tauri/sounds/` und sind mit `include_bytes!`
eingebettet; `hound` (schon im Lockfile) liest sie und steht nun unter `[dependencies]`. Je Aufruf ein Thread (`cpal::Stream`
ist nicht `Send`, Muster `voice/recorder.rs`): Er öffnet das Standard-Ausgabegerät, meldet über einen `sync_channel(1)`,
ob das gelang, rechnet mono auf alle Kanäle und linear auf die Rate des Geräts um, multipliziert mit der Lautstärke, spielt
und lässt den Strom nach etwa 200 ms Nachlauf fallen. Mehrere Aufrufe dürfen sich überlappen; die Sperre von 3 s liegt in
der Oberfläche. Ein Fehler beim automatischen Ton geht nur in die Konsole, beim ▶ zeigt ihn die Zeile.

Offen bis zum Release: Ob das AppImage hörbar spielt, zeigt erst das Artefakt des Release-PR. `libasound` liegt nicht im
AppImage, `cpal` nimmt das ALSA des Systems wie im Dev-Build; das Risiko ist klein. Unter Linux läuft `cpal` über das
ALSA-Plugin von PipeWire; für einen Probelauf auf einer eigenen Senke startet die App mit `PIPEWIRE_NODE=<senke>`
(`PULSE_SINK` greift dort nicht).

## Vertrag V-T (wörtlich)

Einhängepunkt für Taiga 368: `resolveSound`, `SoundSource`, `sound: None`.

```
V-T Tonsignal (Taiga 367), Grundlage der Klangthemen (Taiga 368)

Kern, src-tauri/src/settings/model.rs (Bindings mit `pnpm bindings` erzeugt):
  enum BuiltinSound { Bell, Drop, Knock, Chirp, Gong }   // JSON "bell" | "drop" | "knock" | "chirp" | "gong"
  struct SoundKindOverride { enabled: Option<bool>, sound: Option<BuiltinSound>, volume: Option<u8> }
      // je Feld None = Standard der Art; `sound: None` heißt ab Taiga 368 „wie Klangthema“
  struct SoundSettings { enabled: bool, volume: u8, kinds: BTreeMap<DashboardTaskKind, SoundKindOverride> }
      // Standard: enabled true, volume 70, kinds leer; volume 0..=100; kinds hält nur Arten mit Abweichung
  Settings.sounds: SoundSettings              // Schlüssel "sounds", JSON; fehlt oder unlesbar → Standard
  SettingsChange::Sounds { value: SoundSettings }   // ersetzt den ganzen Wert; der Kern klemmt jede Lautstärke auf 0..=100
                                                    // und lässt Einträge ohne gesetztes Feld weg

Kern, src-tauri/src/sounds/mod.rs (Bindings mit `pnpm bindings` erzeugt):
  enum SoundSource { Builtin { id: BuiltinSound } }   // serde tag "kind", camelCase: { "kind": "builtin", "id": "bell" }
                                                       // Taiga 368 ergänzt eine Variante für Dateien
  #[tauri::command] sound_play(source: SoundSource, volume: f32) -> Result<(), CommandError>   // Klasse LocalOnly
      // volume auf 0..=1 geklemmt (NaN → 0); spielt die eingebettete WAV src-tauri/sounds/<id>.wav mit cpal
      // auf dem Standard-Ausgabegerät; kehrt zurück, sobald der Strom läuft (Öffnen scheitert → Err), nicht erst nach dem Ton

Oberfläche, src/features/sounds/soundChoice.ts (reine Funktionen, Selbsttest soundChoice.selftest.ts):
  SOUND_LOCK_MS = 3000
  SoundSource                                                        // aus den Bindings, siehe Kern src-tauri/src/sounds/
  defaultSound(kind: DashboardTaskKind): { enabled: boolean; sound: BuiltinSound }   // D3
  resolveSound(kind: DashboardTaskKind, settings: SoundSettings): { source: SoundSource; volume: number } | null
      // null = stumm: Töne aus, Art aus oder wirksame Lautstärke 0
      // Ton: feste Wahl der Art, sonst [Taiga 368: Klangthema], sonst Standard der Art; der Durchfall an genau dieser Stelle
      // volume = settings.volume/100 × (Lautstärke der Art, sonst 100)/100, 0..1   [Taiga 368: × Pegel des Tons]
  type CardStamp = ReadonlyMap<string, number>                       // Kennung der Karte → since
  stampOf(tasks: readonly DashboardTask[]): CardStamp
  pickSignal(previous: CardStamp | null, tasks: readonly DashboardTask[], settings: SoundSettings,
             now: number, lastPlayedAt: number | null): { kind: DashboardTaskKind; source: SoundSource; volume: number } | null
      // previous null (erster Stand, Basis nach remote://changed) → null
      // neu: Kennung fehlt in previous oder since größer als dort
      // unter den neuen Karten die erste in der Reihenfolge von tasks, deren resolveSound nicht null ist
      // lastPlayedAt gesetzt und now − lastPlayedAt < SOUND_LOCK_MS → null

Abspielen, genau eine Funktion:
  playSound(source: SoundSource, volume: number): Promise<void>
      // src/lib/sounds.ts, Wrapper auf den Befehl sound_play (Technik V-K, Plan D9)
```

Umsetzung: `soundOf` (Ton und Lautstärke einer Art ohne Prüfung, ob sie klingen soll) ist der Durchfall, den `resolveSound` und
das Probehören gemeinsam nutzen; `useDashboard` hält den Stempel, die Sperre und einen Zähler der `remote://changed`
(ein Stand, dessen Abfrage vor einem `remote://changed` begann, ist nur Basis).

## Folgen

- Neue Einstellung `sounds` (Schlüssel-Wert, JSON), neuer Befehl `sound_play` (`LocalOnly`), Modul `src-tauri/src/sounds/`,
  Ordner `src-tauri/sounds/` und `src/features/sounds/`, Abschnitt „Töne“ in den Einstellungen.
- `DashboardTaskKind` ist jetzt `Ord` (Schlüssel einer `BTreeMap`); `tierOfKind` in `postfach.ts` trägt die Zuordnung Art → Stufe.
- Taiga 368 ergänzt `SoundSource` und schiebt in `soundOf` (hinter `resolveSound`) das Klangthema ein; `sound: None` meint dann „wie Klangthema“.

## Nachtrag (Taiga 368, ADR 089)

`SoundSource` hat jetzt die Variante `Pack { pack_id, file, fallback }` (eine Datei im Ordner eines Klangthemas), verliert damit `Copy`,
und `sound_play` liefert `Result<Option<String>, CommandError>`: `Some(Satz)`, wenn die Datei nicht spielte und der Rückfall klang. Der
Kern liest die Datei, dekodiert mit `symphonia` (höchstens 5 s, mono) und spielt sie wie die eingebauten Töne; `soundOf` schiebt das
Klangthema dort ein, wo [D11](#entscheidungen-der-planung-0820-2026-12-02) es vorsah. Siehe [ADR 089](089-klangthemen.md).
