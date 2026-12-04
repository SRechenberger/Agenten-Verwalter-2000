# 086 — Themes und Paket-Kern

**Status:** Kern und Oberfläche umgesetzt (Taiga 316, Tasks 374 und 375, Lanes `kern` und `ui`; Migration 048) · **Datum:** 2026-12-02

## Kontext

Taiga 316 verlangt, dass der Benutzer die Farben der App und zwei Hintergrundbilder selbst wählt und als Paket weitergibt. Upstream hat das als „Skins“ gebaut (dort ADR 065: Figurenpakete und Stilpakete, Agenten-Werkzeuge, Löschen mit Rückgängig, Bilder per Adresse). Der Fork übernimmt nur die **Stilpakete**; in der Oberfläche heißen sie **Themes**, im Code, in der Tabelle und in den Befehlen weiter `skins`. Taiga 368 (Klangthemen) braucht dieselbe Ablage, denselben ZIP-Weg und dieselbe Einstellung für eine zweite Art. Deshalb ist der Kern so gebaut, dass #368 eine Art ergänzt, ohne zu migrieren und ohne die gemeinsamen Teile zu ändern.

## Entscheidungen

- **E1 Name:** „Theme“ in der Oberfläche, `skins` im Code; ein Theme ist ein Paket der Art `style`.
- **E2 Keine Agenten-Werkzeuge:** Agenten legen keine Themes an; es gibt keine `skin_*`-Werkzeuge.
- **E3 Schema ohne `CHECK`:** `skin_packs (id, kind, name, data, changed_at, changed_by, deleted_at)`. SQLite ändert einen `CHECK` nur durch Neubau der Tabelle; #368 und eine spätere Übernahme der Figuren sollen nicht migrieren. Welche Arten gelten, prüft `SkinKind`. `changed_by` und `deleted_at` bleiben `NULL`. Eine Zeile mit unbekannter Art überspringt `skins_list`; `skins_get` und `skins_import` lehnen sie mit einem Satz ab, und das Aufräumen beim Start rührt ihre Dateien nicht an.
- **E4 Paket-Kern als Schnittstelle:** Alles, was je Art verschieden ist, steht in `src-tauri/src/skins/kinds.rs`. Kein Trait, keine Registry: ein `match` je Art.
- **E8 Dateien nur über einen Pfad:** `skins_set_file` nimmt einen Pfad und liest höchstens `max_file_bytes + 1` Bytes. Upstreams Download per Adresse und Bytes als Base64 entfallen.
- **E9 Löschen endgültig:** `skins_delete` entfernt Zeile und Ordner. War das Paket aktiv, bleibt die Einstellung stehen und gilt beim Laden als `None`; das Fenster-Symbol fällt auf das der App zurück.
- **E15 Fernsteuerung:** Alle `skins_*` gehören zur Klasse `LocalOnly`; ein Gast wendet sein eigenes Theme an. `PROTOCOL` bleibt.
- **E16 Symbol unter Linux:** Unter Wayland setzt kein Fenster ein Symbol, die Taskleiste nimmt das der `.desktop`-Datei (siehe Konsequenzen).
- **E17 Neues Theme:** startet mit den eingebauten Werten aus `src/styles/theme.css` (`StyleData::standard()`), Bilder und Symbol keine, Deckkraft 20 (Seitenleiste) und 10 (Inhalt).

## Aufbau des Kerns

- `skins/mod.rs`: die Fachlogik (`list`, `get`, `create`, `rename`, `save`, `set_file`, `remove_file`, `delete`, `export`, `import`, `cleanup_on_start`). Sie kennt kein Tauri: Datenbank und Wurzelordner `<Datenordner>/skins` kommen als Argumente, damit die Tests ohne Laufzeit laufen. Das Ereignis `skins://changed` (ohne Nutzlast, nach jeder Änderung) und das Fenster-Symbol setzen die Befehle in `commands/skins.rs`.
- `skins/kinds.rs`: `SkinKind`, `SkinData`, `PackFile`, `FileFormat`, `KindSpec`, `spec`, `allowed` und die Zweige je Art.
- `skins/model.rs`: `StyleData`, `StyleColors`, `SkinPack`. `skins/validate.rs`: Namen, Farben, Deckkraft, Dateinamen.
- `skins/archive.rs`: ZIP-Export und geprüfter Import. `skins/icon.rs`: Entscheidung (rein) und Setzen (Tauri) des Fenster-Symbols.
- `db/skins.rs`: die Tabelle. Dateien eines Pakets: `<Datenordner>/skins/<id>/<Stamm>.<Endung>`, Stamm `sidebar`, `content` oder `icon`, Endung aus dem Dateikopf, nie aus dem Namen. Eine neue Datei derselben Rolle mit anderer Endung ersetzt die alte.
- Einstellung `skin_style` (`Settings.skinStyle`, `SettingsChange::SkinStyle`): eine ID, die fehlt oder zu einer anderen Art gehört, gilt beim Laden als `None`, der gespeicherte Text bleibt; Schreiben einer unbekannten ID oder einer falschen Art scheitert mit einem Satz, `None` schreibt den Standard. `active_skin` und `write_skin_choice` in `settings/mod.rs` sind artneutral.
- Fenster-Symbol: `skins::icon::active_icon_bytes` entscheidet als reine Funktion, welche Bytes gelten (`None` ohne Theme, ohne Symbol, bei fehlender oder unlesbarer Datei); `apply_with` setzt sie oder `default_window_icon()`. Aufrufe: Start, `settings_update` mit `SkinStyle`, `skins_save`, `skins_set_file`, `skins_remove_file` des aktiven Pakets und `skins_delete`. Fehler werden nur protokolliert.
- Beim Start (`cleanup_on_start`): liegengebliebene `.import-*`-Ordner löschen und in jedem Paketordner die Dateien, die `referenced_files` nicht nennt. Ein Fehler wird protokolliert und hält den Start nicht auf; ein Paket, dessen Daten niemand lesen kann, behält alle Dateien.

## Paket-Kern für weitere Arten

So ergänzt #368 die Art `sound`, ohne Migration und ohne Änderung an `mod.rs`, `archive.rs`, `icon.rs`, `db/skins.rs`, den Befehlen oder der Tabelle:

1. In `kinds.rs`: Variante `SkinKind::Sound` (serde-Name `sound`; `ALL` und `text` ergänzen), `SkinData::Sound(…)` und die Daten-Struktur dazu, `PackFile::Sound { … }` (mit `stem`), `FileFormat::Wav`, `Ogg`, `Mp3` (in `ALL`, `sniff`, `ext`).
2. Eine `KindSpec` für die Art, etwa Manifest `klang.json`, Ordner `toene`, 1 MiB je Datei, und ihr Zweig in `spec`.
3. Die Zweige je Art in `kinds.rs`: `formats` (die Formate, die ein Archiv der Art überhaupt enthalten darf, die Vereinigung von `allowed` über die Rollen; ein Test hält das fest), `allowed` (welche Formate je Rolle), `validate_data`, `referenced_files` (die Dateien, auf die `data` verweist; nur sie behält das Aufräumen beim Start und nimmt der Export mit), `file_ref` (Rolle → Feld in `data`), dazu `pack_files` (alle Rollen der Art; der Import legt jede unter ihrem Schema ab), `standard_data` und `SkinData::kind`. `pack_files` nennt alle Rollen der Art, unabhängig davon, welche davon `data` belegt; der Test zu `formats` geht über `pack_files(&standard_data(kind))`.
4. Einstellung: ein Schlüssel `skin_sound` in `settings/mod.rs`, geladen mit `active_skin(…, SkinKind::Sound)`, geschrieben mit `write_skin_choice(…, SkinKind::Sound, …)`; dazu Feld und Variante in `Settings` und `SettingsChange`.
5. Content-Security-Policy: `media-src` in `tauri.conf.json` für die Töne aus dem Asset-Bereich (`$HOME/.verwalter/**` deckt `skins/` ab).
6. Bindings neu erzeugen (`pnpm bindings`) und die Oberfläche der Art bauen; die Befehle `skins_*` tragen die neue Art ohne Änderung.

`icon.rs` fragt die Rolle `PackFile::Icon` über `file_ref`, nicht die Art: ein Paket ohne diese Rolle hat kein Symbol, auch ohne Änderung dort. Das Manifest einer Art nennt `spec(kind).manifest`; der Import sucht das Manifest, das im Archiv liegt, und nimmt die Regeln dieser Art.

Bestehende Tests bleiben, bis auf einen: `an_import_of_the_kind_sound_leaves_nothing_on_disk` hält fest, dass 0.82.0 ein Klangpaket ablehnt; #368 ersetzt ihn durch einen Test, der ein Klangpaket annimmt, und ergänzt einen Import-Test, der zeigt, dass `formats` wirkt (ein Klang in einem Theme und ein Bild in einem Klangpaket werden abgelehnt). Tests, die eine unlesbare Art brauchen, nehmen `unbekannt`.

## ZIP-Format 1

`skin.json` (der Name kommt aus `spec(kind).manifest`) = `{ "format": 1, "kind": "style", "name": "…", "data": <StyleData> }`, eingerückt, UTF-8 (BOM erlaubt), dazu `bilder/<Datei>` (`spec(kind).files_dir`) nur für Dateien, auf die `data` verweist. Beim Import heißen die Dateien nach dem Schema des Kerns (`sidebar.<Endung>` …); die Namen im Archiv zählen nur als Verweis. Der Name des neuen Pakets ist über alle Arten eindeutig (Groß-/Kleinschreibung zählt nicht), sonst „ (2)“, „ (3)“ …

Ein Archiv ist Angriffsfläche. Der Import liest zuerst alles in den Speicher, prüft es, legt es in einem Zwischenordner `<Datenordner>/skins/.import-<uuid>/` ab und bringt es erst nach bestandener Prüfung mit `rename` an seinen Platz; bei jedem Fehler verschwindet der Zwischenordner. Kein Eintrag wird unter seinem Namen ausgepackt. Abgelehnt wird mit einem Satz und ohne Rest auf der Platte:

- mehr als 64 Einträge (`MAX_ENTRIES`), auch bei einem Namen, der doppelt vorkommt (die `zip`-Bibliothek legt Einträge nach Namen ab und verdeckte sonst den ersten still; `has_duplicate_names` fängt das);
- entpackt mehr als 20 MiB (`MAX_TOTAL_BYTES`) oder eine Datei über `max_file_bytes`; beides wird beim Lesen gezählt (`take(max + 1)`), nie nach der Angabe im Archiv;
- ein Name mit `..` oder `:` oder mit führendem `/` oder `\`;
- ein anderer Eintrag als das Manifest, ein leeres `files_dir/` oder `files_dir/<einfacher Name>` (auch `files_dir/unter/ordner`);
- eine Datei, deren Kopf kein Format ist, das die Art erlaubt (`formats`; ein Klang in einem Theme und ein Bild in einem Klangpaket scheitern hier), und eine, deren Format `allowed` für ihre Rolle nicht nennt (ein Symbol, das nicht PNG oder ICO ist);
- ein Manifest, das fehlt, kein JSON ist, `format` ungleich 1, eine nicht angenommene Art (heute alles außer `style`), ungültige Daten (Farbe nicht `#rrggbb`, Deckkraft über 60, Name leer oder über 40 Zeichen);
- ein Verweis auf eine Datei, die im Archiv fehlt.

Ein `.import-*`-Ordner, den ein Absturz liegen ließ, verschwindet beim nächsten Start.

## Oberfläche

Entwurf: `docs/design/2026-12-02_themes/entwurf.html`. Die Oberfläche steht in `src/features/skins/`, der Wrapper in `src/lib/skins.ts`.

- **E5 Abbildung:** `buildSkinCss(style)` (`skinCss.ts`) setzt aus den sieben Farben eines Satzes genau 19 Tokens: `--color-bg-base`, `-bg-sidebar`, `-bg-surface`, `-bg-popover` (= Fläche), `-bg-hover` und `-bg-selected` (Fläche mit 12 beziehungsweise 20 % Schrift), `-border`, `-border-subtle` (Rand 55 % auf Grund), `-fg-primary`, `-fg-secondary` (Schrift 70 % auf gedämpft), `-fg-muted`, `-accent`, `-accent-text` (Akzent 75 % auf Schrift), `-accent-subtle` (Akzent 10 % hell, 16 % dunkel auf transparent), `-fg-on-accent` und `-fg-on-toggle` (`#ffffff` oder `#111111`, je nach WCAG-Kontrast zum Akzent), `-toggle-on`, `-status-handoff`, `-provider-claude` (= Akzent). Kein anderes Token: Zustandsfarben wie `--color-status-error` bleiben, wie sie sind. Eine Farbe, die nicht `#rrggbb` (klein) ist, ergibt kein CSS, und das Theme gilt dann als nicht gesetzt.
- **E6 Vorrang:** Drei Regeln im `<style id="skin-style">` am Ende des Kopfs, Klasse `skin-style` am Wurzelelement: `:root.skin-style` (hell), `@media (prefers-color-scheme: dark) { :root.skin-style:not(.light) }` und `:root.skin-style.dark` (dunkel). Die Selektoren sind spezifischer als die von `theme.css` und gewinnen, wo beide passen; die Wahl zwischen hell und dunkel bleibt beim Farbschema (ADR 012). Ohne Theme gibt es weder das `<style>` noch die Klasse.
- **E7 Spiegel:** `localStorage` `verwalter.skinStyleCss` hält den Text des `<style>`. `main.tsx` setzt ihn nach dem Farbschema vor dem ersten Rendern (`applyRememberedSkinStyle`), damit der Start nicht mit den Standardfarben aufblitzt. Ein Text, der nicht die Form von `buildSkinCss` hat oder ein anderes Token trägt, wird verworfen. Die Datenbank gewinnt: Sobald die Einstellungen geladen sind, lädt `useActiveSkins` das Paket zur ID aus `skin_style`; „Standard“, eine fehlende ID und ein gelöschtes Paket entfernen `<style>`, Klasse und Spiegel. Bis die Einstellungen da sind, bleibt der Spiegel stehen.
- **E10 Deckkraft:** `<input type="range" min="0" max="60">`, Speichern 300 ms nach der letzten Bewegung.
- **E11 Editor als Unteransicht:** In Einstellungen › Allgemein › Darstellung zeigt die Zeile „Themes“ (volle Breite wie „Endpunkte“) die Liste: „Standard“ immer oben, darunter die Themes nach Name, ein Klick auf eine Zeile aktiviert. „＋ Theme“ legt eines an und öffnet den Editor, „Importieren …“ und „Exportieren …“ gehen über den Dateidialog, „Löschen“ fragt in einem Dialog nach (wie bei Endpunkten); war das Theme aktiv, wird zuerst „Standard“ gewählt. Der Editor ersetzt die Liste („← Themes“), Änderungen speichern sofort (Farben entprellt); ist das Theme aktiv, färbt sich die App beim Bearbeiten mit. Ein Fehler des Kerns steht als ein Satz unter der Liste oder dem Feld. Der Hinweis auf zu wenig Kontrast (Schrift, gedämpfte Schrift, Akzent unter 3 : 1 zum Grund) hindert das Speichern nicht.
- **E12 Bild auch unter der Seitenleiste:** `<SkinBackdrop area="sidebar" | "content">` ist das erste Kind von `.sidebar` (auch der minimierten) und `.app__main`: `position: absolute; inset: 0; z-index: -1`, `background-size: cover`, `pointer-events: none`, Deckkraft = Wert / 100. Dafür tragen `.sidebar` und `.app__main` `position: relative` und `isolation: isolate`. Die URL ist `convertFileSrc(joinPath(dir, datei))` mit `?v=<changedAt>`.
- **E13 Ebenen:** `.sidebar` bekommt zusätzlich `z-index: 1`. Beide Flächen sind Stapelkontexte, `.app__main` steht im DOM später; ohne `z-index` verdeckte dessen Inhalt jedes Popover, das aus der Seitenleiste in den Chat ragt. Geprüft am Code, jede Verwendung von `Popover` und jedes Menü: *aus der Seitenleiste* ragt nichts hinter eine Fläche, weil sie über dem Hauptbereich liegt: Kontingent (`UsagePopover`, 380 px, nicht `detached`), Tempo (`TempoRow`), Warteschlange (`QueueFooter`, `detached`), die Zeilenmenüs `SidebarItem`, `SidebarProject`, `SidebarGroup`, `SidebarImplementation` (alle `detached`) und `MasterPicker` (`detached`). *Im Kopf und im Inhalt* liegen `SessionHeader`, `SessionGauge`, `CommandMenu`, `AttachMenu`, `TemplateMenu`, `VoiceSetup`, `GroupMenu`, `AddRepositoryMenu`, `ModeMenu`, `ModelMenu`, `TempoPopover` im Kopf (nur die Variante `station` ist `detached`) und die Git-Menüs; sie öffnen im Hauptbereich und überlappen die Seitenleiste nicht. Dialoge, `ArtifactFullscreen`, `SelectionMenu` und `GitMenuHost` hängen über ein Portal am `body`, `detached` Popover ebenso. Deshalb wurde kein Popover zusätzlich `detached`.
- **E14 Terminal:** xterm.js kennt keine CSS-Variablen; `terminalTheme()` löst sie auf. `terminalInstances` ruft `applyThemeToAll` auch auf, sobald sich das aktive Theme im Store ändert (Wechsel, Bearbeiten), nicht nur beim Farbschema.
- **Grenzen:** Der Betrachter von Artefakten behält seine eigene Palette (der Inhalt ist fremdes HTML). Flächen, die ihren Grund selbst aus `--color-bg-base` malen (die Verläufe unter der TL;DR-Karte und der angepinnten Nachricht im Chat), decken das Inhaltsbild an dieser Stelle ab. Wayland hat keinen Compositor in der Probe und ist dort nicht geprüft (siehe Konsequenzen).

## Konsequenzen

- Das Symbol gilt nur für das Fenster und die Taskleiste, nicht für die exe oder Verknüpfungen. Es nimmt PNG oder ICO.
- Unter Wayland setzt `set_icon` kein Symbol je Fenster; die Taskleiste nimmt das der `.desktop`-Datei. Unter X11 greift es. Das Fenster-Symbol ist deshalb nur dort prüfbar, wo der Benutzer es sieht.
- Kein `CHECK` auf `kind`: eine Zeile mit falscher Art fängt nur der Kern ab. Eine App-Version, die eine Art nicht kennt, überspringt ihre Zeilen und lässt ihre Dateien liegen.
- Gelöscht wird endgültig; es gibt kein Rückgängig und keinen Papierkorb.
- Die Dateien eines Pakets liegen im Asset-Bereich (`$HOME/.verwalter/**`); die Oberfläche lädt sie über `convertFileSrc`.
- Weicht die App-Version von der des Pakets ab, entscheidet allein `format` im Manifest; eine höhere Zahl wird abgelehnt statt geraten.

## Nachtrag (Taiga 368, ADR 089)

Die Art `sound` ist umgesetzt, genau nach „Paket-Kern für weitere Arten“, mit einer Ausnahme: **Schritt 5 (CSP `media-src`) entfällt**,
weil der Kern die Töne selbst spielt und die WebView keinen lädt. `mod.rs`, `archive.rs`, `icon.rs`, `db/skins.rs`, die Befehle und die
Tabelle blieben unverändert; dazu kam `DashboardTaskKind::ALL` für die Rollen eines Klangpakets. Siehe [ADR 089](089-klangthemen.md).

## Nachtrag 2026-12-04: Nacharbeiten 0.83.0 (Taiga 388, 386)

Kontrast im hellen Schema (Upstream-Commit 0c5bcda, angepasst): `--color-amber-700` wird `#8a5700`, die helle Akzentfarbe `--color-orange-700` (`#a8461f`); Weiß auf Akzent und Bernstein auf Weiß erreichen damit mindestens 4,5 : 1. Die Standardfarben spiegeln `theme.css`: Die helle Standard-Akzentfarbe neuer Themes ist `#a8461f`, gespeicherte Themes behalten ihre Farben (keine Migration). Die Betrachter der Artefakte (`bridge.js`, `shell.html`) ziehen mit, die dunklen Werte bleiben. Die Themes-Liste (auch die der Klangthemen) hat ein eigenes Optionsfeld nach dem Entwurf, weil das native im Dunkelmodus weiß bleibt, und flache Knöpfe (Taiga 386, Befund 14).
