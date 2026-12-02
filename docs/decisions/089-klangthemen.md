# 089 — Klangthemen

**Status:** Kern und Oberfläche umgesetzt (Taiga 368, Tasks 379 und 380, Version 0.82.0, Lanes `kern` und `ui`) · **Datum:** 2026-12-02 · keine Migration, `PROTOCOL` und CSP unverändert

## Kontext

Taiga 368 verlangt, dass der Benutzer je Art der Dashboard-Karte einen eigenen Ton wählt (eine Datei oder einen der fünf
eingebauten Töne) samt Pegel, dass er solche Töne als Paket anlegt, bearbeitet, aktiviert, löscht, als ZIP weitergibt und
streng geprüft importiert. Das Paket heißt **Klangthema**. Es ist die zweite Art des Paket-Kerns aus
[ADR 086](086-themes-und-paket-kern.md) (Themes sind die erste) und baut auf dem Tonsignal aus
[ADR 088](088-tonsignal.md) auf: Eine neue Karte spielt den Ton des aktiven Klangthemas, wenn die Art keine feste Wahl hat.

## Entscheidungen der Planung 0.82.0 (2026-12-02)

- **E1 Name:** „Klangthema“ und „Klangthemen“ in der Oberfläche; im Code `skins` mit der Art `sound`.
- **E2 Getrennt aktivierbar:** Theme und Klangthema haben je eine Einstellung (`skin_style`, `skin_sound`); es gibt kein
  gemeinsames Paket.
- **E3 Wiedergabe im Kern:** Der Kern liest die Datei aus dem Paketordner und spielt sie mit `cpal` (wie V-K in ADR 088). Die
  WebView lädt keinen Ton, darum bleibt die CSP in `tauri.conf.json` **unverändert** (kein `media-src`); Schritt 5 der
  Anleitung in ADR 086 entfällt. Grund: Die WebView spielt im AppImage nichts (Probe zu ADR 088), und ein `media-src` wäre
  Angriffsfläche ohne Nutzen.
- **E4 Pegel:** je Ton 0 bis 100 (Standard 100); wirksam gilt Gesamtlautstärke × Lautstärke der Art × Pegel. Eine feste Wahl
  je Art spielt mit Pegel 100: Der Pegel gehört zum Ton des Klangthemas, der dann nicht klingt.
- **E5 Keine Agenten-Werkzeuge:** Agenten legen keine Klangthemen an.
- **E6 Kein neuer Befehl:** Pakete laufen über die vorhandenen `skins_*`, die Wiedergabe über `sound_play` mit einer neuen
  Quelle. Darum keine neue Klasse in `remote/access.rs`; `skins_*`, `settings_*` und `sound_play` sind `LocalOnly`, ein Gast
  spielt sein eigenes Klangthema und ändert keines am Host. Keine Migration (`kind` ohne `CHECK`, Einstellung als
  Schlüssel-Wert), `PROTOCOL` unverändert.
- **E7 Formate:** WAV, OGG (Vorbis), MP3. Geprüft wird beim Ablegen und beim Import nach dem Dateikopf; dekodiert wird erst beim
  Abspielen. Eine fehlende oder nicht dekodierbare Datei spielt den Standardton der Art (Rückfall im Kern), und `sound_play`
  liefert dann einen Satz, den der Editor an der Zeile zeigt.
- **E8 Höchstens 5 s:** Der Kern dekodiert höchstens 5 s und schneidet dort ab.
- **E9 „wie Klangthema“** ist `sound: None` je Art. Eine feste Wahl bleibt fest, auch wenn sie dem Standard der Art gleicht.
- **E10 Ort:** Zeile „Klangthemen“ im Abschnitt „Töne“, zwischen „Gesamtlautstärke“ und „Töne je Art“; der Editor ersetzt die
  Liste wie bei den Themes (Lane `ui`).
- **E11 Dokumentation:** diese ADR und je ein Nachtrag in 086 und 088.

## Aufbau des Kerns

Wie in ADR 086 vorgesehen ändern sich nur `skins/kinds.rs`, `skins/model.rs`, `skins/validate.rs` und die Einstellung;
`skins/mod.rs`, `archive.rs`, `icon.rs`, `db/skins.rs`, die `skins_*`-Befehle und die Tabelle bleiben unverändert.

- `kinds.rs`: `SkinKind::Sound` (Text `sound`), `SkinData::Sound(SoundData)`, `PackFile::Sound { card_kind }` (Datei
  `<Name der Art>.<Endung>`, etwa `question.ogg`, `planChange.mp3`), `FileFormat::Wav`, `Ogg`, `Mp3`, die `KindSpec` (Manifest
  `klang.json`, Ordner `toene`, 1 MiB je Datei) und der Zweig je Funktion.
- `model.rs`: `SoundTone { file, builtin, level }` und `SoundData { tones }`. `validate.rs`: `validate_sound`.
- `dashboard/model.rs`: `DashboardTaskKind::ALL` (alle 17 Arten, für die Rollen eines Klangpakets).
- Einstellung `skin_sound` (`Settings.skinSound`, `SettingsChange::SkinSound`) wie `skin_style`: eine ID, die fehlt oder zu
  einer anderen Art gehört, gilt beim Laden als `None`; Schreiben einer unbekannten ID oder falschen Art scheitert mit einem
  Satz, `None` schreibt den Standard.
- `sounds/mod.rs`: `SoundSource::Pack { pack_id, file, fallback }`. `samples(source, skins_root)` löst eine Quelle ohne Gerät zu
  mono Abtastwerten, Rate und, wenn die Datei nicht spielt, einem Satz auf (dann sind es die Werte des Rückfalls); `play`
  bekommt den Wurzelordner `skins` und liefert diesen Satz. `commands/sounds.rs` holt den Ordner wie `commands/skins.rs`.

### Wiedergabe einer Datei

`pack_id` und `file` müssen einfache Namen sein (`is_plain_file_name`: kein `/`, `\`, `:`, nicht `.` oder `..`), sonst wird nichts
gelesen. Die Datei liegt in `<Datenordner>/skins/<pack_id>/<file>`; gelesen werden höchstens 1 MiB plus ein Byte (auch ein
MP3 mit großem ID3-Block bleibt in der Grenze). Das Format gilt nach dem Dateikopf (`sniff`) und muss in `formats(Sound)` stehen.
`symphonia` dekodiert; die Kanäle werden gemittelt, bei 5 s endet das Dekodieren und der Rest fällt weg. Die Abtastrate
steht im Dateikopf und ist bei OGG nicht durch die Dateigröße begrenzt: eine Rate von 4 GHz mit vielen winzigen Paketen ließe
`Rate × 5` Abtastwerte (Hunderte MB) anwachsen. Darum gilt höchstens 192 kHz (`MAX_RATE`); eine höhere Rate ist ein Fehler
„ihre Abtastrate ist höher als 192 kHz“, und es klingt der Rückfall. Damit hält `Rate × 5` den Speicher bei höchstens 960 000
Werten. Scheitert ein Schritt, spielt der Kern `fallback` und `sound_play` liefert einen Satz mit Dateiname und Grund; nur ein Gerät, das sich nicht öffnen
lässt, ist ein Fehler.

## ZIP-Format der Art `sound`

Format 1 wie in ADR 086, mit dem Manifest `klang.json` und dem Ordner `toene/`:

```json
{ "format": 1, "kind": "sound", "name": "Mein Klangthema",
  "data": { "tones": { "question": { "file": "question.ogg", "level": 100 },
                       "error": { "builtin": "gong", "level": 50 } } } }
```

Der Import legt jede Datei als `<Art>.<Endung>` ab (Endung aus dem Dateikopf, Name im Archiv ist gleichgültig) und trägt den
neuen Namen in `data` ein. Abgelehnt, ohne Rest auf der Platte, werden unter anderem: mehr als 64 Einträge, entpackt über
20 MiB, ein Ton über 1 MiB, ein Name mit `..`, `:` oder führendem `/` oder `\`, jede andere Datei als `klang.json` und
`toene/<einfacher Name>`, eine Datei, die weder WAV noch OGG noch MP3 ist, ein Klang in einem Theme (und ein Bild in einem
Klangpaket), ein Pegel über 100, `format` ungleich 1 und ein Verweis auf eine Datei, die im Archiv fehlt. Einträge ohne Datei,
ohne eingebauten Ton und mit Pegel 100 entfallen beim Prüfen.

## Vertrag V-S (wörtlich)

```
V-S Klangthemen (Taiga 368), auf dem Paket-Kern (ADR 086) und V-T (ADR 088)

Kern, src-tauri/src/skins/model.rs (Bindings mit `pnpm bindings`):
  struct SoundTone { file: Option<String>, builtin: Option<BuiltinSound>, level: u8 }
      // JSON camelCase; file und builtin optional (fehlen im JSON, wenn None; TS `file?: string`, `builtin?: BuiltinSound`);
      // file vor builtin; beide fehlen = Standardton der Art; level 0..=100, fehlt im JSON → 100
  struct SoundData { tones: BTreeMap<DashboardTaskKind, SoundTone> }
      // eine Art ohne Eintrag: Standardton der Art, Pegel 100

Kern, src-tauri/src/skins/kinds.rs:
  SkinKind::Sound                                    // Text "sound"; SkinKind::ALL = [Style, Sound]
  SkinData::Sound(SoundData)                         // JSON { "kind": "sound", "data": { "tones": { … } } }
  PackFile::Sound { card_kind: DashboardTaskKind }   // JSON { "kind": "sound", "cardKind": "question" }; stem() = DashboardTaskKind::name()
  FileFormat::Wav | Ogg | Mp3                        // ext "wav" | "ogg" | "mp3"
      // sniff: "RIFF" + Bytes 8..12 "WAVE" → Wav; "OggS" → Ogg; "ID3" oder Bytes 0xFF, (b1 & 0xE0) == 0xE0 → Mp3
  KindSpec Sound: manifest "klang.json", files_dir "toene", max_file_bytes 1 MiB
  formats(Sound) = allowed(PackFile::Sound { .. }) = [Wav, Ogg, Mp3]
  pack_files(Sound) = je DashboardTaskKind eine Rolle PackFile::Sound (alle Arten, unabhängig von data)
  file_ref(Sound, PackFile::Sound { card_kind }) = &mut tones[card_kind].file (Eintrag mit level 100 anlegen, wenn er fehlt)
  file_ref(Sound, Bildrolle) und file_ref(Style, PackFile::Sound) = Err(Satz)
  referenced_files(Sound) = alle tones[*].file
  validate_data(Sound) = level ≤ 100, jede Datei per validate_file_name; Einträge ohne file, ohne builtin und mit level 100 entfallen
  standard_data(Sound) = SoundData { tones: leer }

Kern, Einstellung (settings/model.rs, settings/mod.rs):
  Settings.skin_sound: Option<String>                 // Schlüssel "skin_sound"; Laden mit active_skin(…, SkinKind::Sound); TS `skinSound?: string`
  SettingsChange::SkinSound { value: Option<String> }  // Schreiben mit write_skin_choice(…, SkinKind::Sound, …); None = „Standard“

Kern, src-tauri/src/sounds/mod.rs, Befehl in commands/sounds.rs (Klasse LocalOnly, unverändert):
  enum SoundSource {
      Builtin { id: BuiltinSound },                                    // { "kind": "builtin", "id": "bell" } (unverändert)
      Pack { pack_id: String, file: String, fallback: BuiltinSound },  // { "kind": "pack", "packId": "…", "file": "question.ogg", "fallback": "bell" }
  }
  #[tauri::command] sound_play(source: SoundSource, volume: f32) -> Result<Option<String>, CommandError>
      // Pack: liest <Datenordner>/skins/<pack_id>/<file>; pack_id und file nur einfache Namen (is_plain_file_name),
      //   höchstens 1 MiB, Format per sniff ∈ formats(Sound), dekodiert mit symphonia, Abtastrate höchstens 192 kHz,
      //   Kanäle zu mono gemittelt, höchstens 5 s. Scheitert einer dieser Schritte: spielt `fallback` und liefert Some(Satz mit Dateiname und Grund).
      // Sonst Ok(None). Gerät lässt sich nicht öffnen → Err (wie bisher). volume wie bisher auf 0..=1 geklemmt.

Oberfläche, src/features/sounds/soundChoice.ts (reine Funktionen, Selbsttest soundChoice.selftest.ts):
  interface SoundTheme { packId: string; data: SoundData }
  soundOf(kind, settings, theme: SoundTheme | null = null): SoundChoice
      // Ton: feste Wahl (settings.kinds[kind].sound) → builtin, Pegel 100;
      //   sonst Ton des Klangthemas: file → { kind: 'pack', packId, file, fallback: defaultSound(kind).sound },
      //   sonst builtin → { kind: 'builtin', id }, sonst Standard der Art; Pegel = level des Eintrags (fehlt er: 100);
      //   sonst (kein Klangthema) Standard der Art, Pegel 100.
      // volume = settings.volume/100 × (Lautstärke der Art ?? 100)/100 × Pegel/100, auf 0..1 geklemmt
  resolveSound(kind, settings, theme: SoundTheme | null = null): SoundChoice | null     // null wie bisher
  pickSignal(previous, tasks, settings, now, lastPlayedAt, theme: SoundTheme | null = null)   // sonst unverändert
  playSound(source: SoundSource, volume: number): Promise<string | null>
      // src/lib/sounds.ts; string = Satz des Rückfalls aus sound_play
  useSkinsStore: activeSound: SoundTheme | null, setActiveSound(theme: SoundTheme | null)
```

## Neue Abhängigkeit: `symphonia`

`symphonia` 0.6.1 (MPL-2.0, rust-version 1.85), `default-features = false`, Features `wav`, `pcm`, `ogg`, `vorbis`, `mp3`: reiner
Rust-Decoder, kein C, kein CMake. Die ID3v2-Köpfe, die ffmpeg einer MP3 voranstellt, überspringt der Leser auch ohne das Feature
`id3v2`; der Test mit dem ID3-Kopf belegt es, darum fehlt es. MPL-2.0 ist eine Datei-Lizenz: Wir ändern keine Datei von
`symphonia`, es entsteht keine Pflicht für den Rest des Quelltexts. `hound` bleibt für die eingebauten WAV-Dateien und die Tests.

## Folgen

- Neue Art `sound` im Paket-Kern, ohne Migration; eine App-Version, die sie nicht kennt, überspringt ihre Zeilen (ADR 086).
- Neue Einstellung `skin_sound`, neue Abhängigkeit `symphonia`, `SoundSource::Pack`, Rückgabe `Option<String>` von `sound_play`.
- Der Test `an_import_of_the_kind_sound_leaves_nothing_on_disk` aus ADR 086 hielt fest, dass 0.82.0 ein Klangpaket ablehnt;
  mit dieser Art ist er überholt und durch `an_import_of_the_kind_sound_with_ogg_mp3_and_wav_stores_each_file_under_its_card_kind` ersetzt (siehe Nachtrag in ADR 086); die Ablehnungen decken neue Tests ab.
- Test-Töne liegen unter `src-tauri/sounds/testdata/` (selbst erzeugt, CC0; Befehle in `src-tauri/sounds/README.md`).

## Oberfläche

Entwurf: [`docs/design/2026-12-02_klangthemen/entwurf.html`](../design/2026-12-02_klangthemen/entwurf.html), Empfehlung A.

- **Ort (E10):** Zeile „Klangthemen“ (`soundThemes`) im Abschnitt „Töne“ zwischen „Gesamtlautstärke“ und „Töne je Art“. Die Liste ist
  `SkinPackList`, verallgemeinert um die Prop `kind`: Texte je Art, Farbstreifen nur bei `style`, bei `sound` der Zusatz „n eigene Töne“
  und „eingebaute Töne“ an „Standard“. „Bearbeiten“ ersetzt die Liste durch den Editor („← Klangthemen“); `useSkinsStore` merkt dazu mit
  `editingKind`, welche der beiden Zeilen den Editor zeigt.
- **Aktives Klangthema:** `useActiveSkins` lädt das Paket der Einstellung `skinSound` in `useSkinsStore.activeSound` (eigene Sperre gegen
  veraltete Antworten, nur Art `sound`, sonst `null`); `useDashboard` reicht es an `pickSignal`.
- **Auflösung genau einmal:** `soundOf(kind, settings, theme)` in `soundChoice.ts`: feste Wahl (Pegel 100), sonst Ton des Klangthemas
  (Datei → Quelle `pack` mit dem Standard der Art als Rückfall, sonst eingebauter Ton, sonst Standard), sonst Standard.
  Lautstärke = Gesamtlautstärke × Lautstärke der Art × Pegel. Der Editor und „Töne je Art“ rufen dieselbe Funktion.
- **Editor je Art (`SoundThemeEditor`):** Auswahl „Standard (<Ton>)“, fünf eingebaute Töne, „Eigene Datei“ (nur wählbar, wenn eine Datei
  gesetzt ist; sonst „Datei …“ mit Dateidialog WAV, OGG, MP3); ✕ entfernt die Datei; wählt man einen eingebauten Ton, während eine Datei
  gesetzt ist, entfernt die Oberfläche erst die Datei und speichert dann. Pegel mit `SoundRange`, gespeichert beim Loslassen. ▶ spielt den Ton
  dieser Zeile des bearbeiteten Pakets (die feste Wahl der Art aus „Töne je Art“ bleibt dabei draußen; Gesamtlautstärke und Lautstärke
  der Art gelten, die Schalter nicht: wie ▶ in „Töne je Art“ spielt es auch bei ausgeschaltetem Ton); liefert `sound_play` einen Satz
  (Rückfall), steht er als Hinweis unter der Zeile, bis die Zeile wieder gespielt oder geändert wird. Sätze des Kerns stehen unter der Zeile.
- **„Töne je Art“ (E9):** erste Auswahl „wie Klangthema“ (`null`) mit grauem Zusatz, was gerade klingt (Name des Tons oder „eigene
  Datei“), dann die fünf Töne als feste Wahl; eine feste Wahl wird nicht mehr gestrichen, weil sie dem Standard gleicht. Alle Auswahlfelder
  sind gleich breit (160 px). ▶ nimmt das aktive Klangthema.
- **Löschen:** `SkinDeleteDialog` mit Prop `noun`; war das Klangthema aktiv, wird zuerst „Standard“ gespeichert.
