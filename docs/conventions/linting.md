# Linting Conventions — verwalter

> **Stack** (für dieses Projekt festgelegt):
> | Layer | Choice |
> |---|---|
> | TS/React | ESLint (Flat Config) + `typescript-eslint` (strict, type-checked) + `eslint-plugin-react-hooks` |
> | Formatierung TS | Prettier |
> | Rust | `cargo clippy -- -D warnings`, `rustfmt` |
> | Typecheck | `tsc --noEmit` |
>
> Projektentscheidungen in dieser Datei haben Vorrang.

## Prüfkette

Lint, Typecheck und Build sind die Qualitätsschranke dieses Projekts — Tests gehören nicht dazu. Die einzigen sind die Unit-Tests der Fix-Runden-Auswahl in `src-tauri/src/implementation/tests.rs` und der Agententypen in `src-tauri/src/agent_types/tests.rs`, die des Steuerrechts unter `src-tauri/src/remote/`, die der Umgebung der Kindprozesse unter `src-tauri/src/processes/` und die des Zeitpunkts der Chat-Einträge in `src-tauri/src/agents/event.rs` und `src-tauri/src/sessions/registry.rs`; der Job `check` fährt alle in einem Schritt, mit `cargo test --manifest-path src-tauri/Cargo.toml --lib` ohne Filter, und lokal gilt derselbe Aufruf; `pnpm check` fährt keine davon, und ein Test, der nur in der CI scheitert, wird gemeldet, nie übersprungen oder mit `#[ignore]` ausgenommen; ob die Beispiele kompilieren, prüft `cargo check --manifest-path src-tauri/Cargo.toml --all-targets`. `pnpm check` fährt die Kette lokal, [.github/workflows/check.yml](../../.github/workflows/check.yml) identisch in GitHub Actions (plus die Bindings-Prüfung, siehe unten); der Job `check` fährt zusätzlich den Schritt „Selbsttests der Proben“ (die elf Proben mit `--selftest`), den `pnpm check` nicht fährt:

```text
pnpm version:check Abgleich der vier Versionsstellen, dazu der Selbsttest der Versionsregel (`selftest`)
pnpm selftest      Selbsttests der Oberfläche (Fenster der Zeile „Kontingent“: usageWindows.selftest.ts; Kanten-Regeln und Warnleiste: Stufe, Weg, Zyklus, Kontingent, implementationGraph.selftest.ts; Zeitpunkt im Chat: entryTimeText.selftest.ts; Ziele aus der Ausgabe der Session-Werkzeuge und Name des Agenten: sessionJump.selftest.ts; Beschriftungen der Warteschlange: queueTexts.selftest.ts; Warteschlangen der Hosts: Sichtbarkeit, Reihenfolge, „n warten“, Kopfzeile, „Platz n“, queueSections.selftest.ts; Platzierung der Umsetzungen unter ihrem Master, Beschriftungen des Masters und Zustand der Session an der Station: sidebarPlacement.selftest.ts; Texte des Dashboards: dashboardTexts.selftest.ts; Liste des Postfachs (Ordner und ihre Zahlen, Gruppen im Rand, Stufen, „Wichtigste zuerst“ und „Neueste zuerst“, Gleiche zusammenfassen, Auswahl rückt nach einer Aktion weiter, Tastatur, Aufklappen setzt „angesehen“, Marke „entfernt“): postfach.selftest.ts; Karten des Chats: Auswahl, Knöpfe und Rahmen, chatTasks.selftest.ts; Eingabe von „Master zusammenfassen ab“: masterCompactText.selftest.ts; Befehls-Stationen: Beschriftung, Kürzen, Freigabeliste, Zeile der Werte, Hinweis bei „unterbrochen“, commandStation.selftest.ts; Auswahl und Metazeile der Leiste: projectStatus.selftest.ts; Bedienung der Stationen: „Umsetzung starten“ und Rückfrage vor „Erledigt“, stationControls.selftest.ts; Prompt-Vorlagen: Felder, Füllen und die gemeinsame Fallliste mit dem Core, mustache.selftest.ts; Zeilen-Diff im Kasten eines Vorschlags: lineDiff.selftest.ts; Tonsignal: Auswahl, Erkennen neuer Karten und Sperre, soundChoice.selftest.ts)
pnpm lint          ESLint
pnpm typecheck     tsc für App und Vite-Konfiguration
pnpm format:check  Prettier
pnpm build         tsc + Vite-Build
pnpm rust:fmt      cargo fmt --check
pnpm rust:clippy   cargo clippy --all-targets -- -D warnings
```

`pnpm build` steht vor Clippy, weil ein Release-Build des Tauri-Kerns `dist/` erwartet; im Debug-Profil (Clippy, `pnpm bindings`) ist das nicht nötig — die Reihenfolge ist Vorsicht, keine Pflicht.

**Render-Tests.** `pnpm selftest` endet mit einem Render-Test der Karte einer Sprint-Station (`src/features/sprints/projectStationCard.render.ts`, Taiga 403): Er rendert `CardStack` mit festen Props zu Markup und prüft je Fall, was die Karte sagt (läuft, Master ruht, kein Master, Master fragt dich). Er braucht kein neues Paket: Der Lader `src/test/render/renderServer.ts` startet Vite im Middleware-Modus (`createServer`, `configFile: false`, Alias `@` wie in `vite.config.ts`), `ssrLoadModule` lädt die Komponente, `renderToStaticMarkup` aus `react-dom/server` macht Markup daraus, und `@tauri-apps/api/*` und `@tauri-apps/plugin-*` zeigen auf den Ersatz `src/test/render/tauriStub.ts`, der nichts aufruft. Ausgabe und Exit-Status wie bei den Selbsttests: je Fall `PASS <Name>` oder `FAIL <Name>: <erwartet> / <tatsächlich>`, Exit 1 bei einem Fehlschlag, danach `finish(server)`, damit der Prozess endet.

Einen weiteren Render-Test schreibst du als `<Gegenstand>.render.ts` neben die Komponente: `startRenderServer()`, Komponente per `ssrLoadModule('/src/…')` laden, Props fest bauen (typisiert mit `ComponentProps<typeof Komponente>`, die Typen nur als `import type`), `check(name, ok, erwartet, tatsächlich)` je Fall, am Ende `finish(server)` im `finally`; dann `&& node <Datei>` ans Ende von `selftest` in `package.json`. Der Name sagt die Regel, die der Fall prüft. Prüfe nach dem Schreiben jeden Fall einmal gegen: Kehre die Bedingung im Quelltext probeweise um, der Fall muss scheitern, danach rückgängig machen. Zwei Grenzen: `react-dom/server` führt keine Effekte aus, und `zustand` liest im Server `getInitialState()`; ein Zustand per `setState` erreicht die Karte also nicht, Daten gehen als Props hinein. Pfade bauen die Dateien mit `node:path` und `node:url`, weil die CI `check` auf `windows-latest` läuft.

In CI folgt als letzter Schritt `pnpm bindings` und die Prüfung, dass `src/lib/bindings/` dadurch unverändert bleibt — ein Typ im Core ohne nachgezogene Bindings lässt den Lauf rot werden. Auf PRs nach `dev` und `release/**` prüft zusätzlich der Check `annotation` (eigene Datei [annotation.yml](../../.github/workflows/annotation.yml)), dass der Titel `[MAJOR]`, `[MINOR]` oder `[PATCH]` trägt ([releases.md](releases.md)).

## Voraussetzungen

Kein CMake, kein LLVM. Zusätzlich zu Rust braucht der Bau unter Windows:

- **Ein aktuelles v143-Werkzeugset** (VS 2022 Build Tools mit MSVC ab 14.4x, gebaut mit `VsDevCmd.bat -arch=amd64`). Das Diktieren ([ADR 049](../decisions/049-sprachdiktat-parakeet.md)) linkt eine fertige ONNX-Runtime-Bibliothek, die neuere STL-Funktionen verlangt; mit VS 2019 und mit Toolset 14.38 scheitert der Link mit LNK2019.
- **Netz zu `cdn.pyke.io`** beim ersten Bau: `ort-sys` lädt die Bibliothek dort herunter (Ausweg: `ORT_LIB_PATH`).
- **Visual Studio Build Tools mit dem Workload „Desktopentwicklung mit C++“** (MSVC x64, Windows SDK). Eine Visual-Studio-Installation ohne den Workload lässt schon die Build-Skripte am Linker scheitern (`linking with link.exe failed`; aus Git Bash heraus greift dann sogar das GNU-`link` von Git).
- **CMake** im PATH. Fehlt es: aus den Build Tools (`<Build Tools>\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin`, z. B. unter `C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools`) oder `winget install Kitware.CMake`.
- **LLVM (libclang)**, weil `whisper-rs-sys` seine Bindings per bindgen erzeugt: `winget install LLVM.LLVM`, dazu `C:\Program Files\LLVM\bin` in den PATH (winget trägt es nicht ein). Ohne den Befehl `clang` im PATH findet bindgen die eingebauten Header nicht (`fatal error: 'stdbool.h' file not found`) und fällt stumm auf die mitgelieferten Bindings der Crate zurück; die sind unter Linux erzeugt und scheitern unter Windows an den Größenprüfungen (`attempt to compute 12_usize - 16_usize`). Wechselt man von einem Stand ohne LLVM, einmal `cargo clean -p whisper-rs-sys`, sonst bleiben die alten Bindings im Zwischenspeicher.
- **Genau eine Visual-Studio-Instanz mit C++-Workload**, sonst `VCToolsInstallDir`. Bei mehreren Instanzen gleicher Versionsnummer (z. B. Community ohne C++ neben den Build Tools) wählt clang die Instanz ohne C++-Werkzeuge und findet weder MSVC-Header noch Windows SDK (`fatal error: 'stdio.h' file not found`). Abhilfe: `VCToolsInstallDir=<Instanz>\VC\Tools\MSVC\<Version>\` setzen oder den Workload in jeder Instanz installieren.

`.cargo/config.toml` im Projektordner setzt die Compiler-Flags für whisper.cpp (`/O2`, `NDEBUG`); ohne sie wird whisper.cpp unoptimiert übersetzt und die Erkennung ist rund zehnmal langsamer. Nach einer Änderung dort `cargo clean -p whisper-rs-sys` (Cargo erkennt die Änderung am Zwischenspeicher nicht zuverlässig).

## Regeln

- Warnungen sind Fehler — in ESLint (`--max-warnings 0`) wie in Clippy (`-D warnings`)
- Regel-Ausnahmen nur zeilengenau (`// eslint-disable-next-line <regel> -- <grund>`, `#[allow(clippy::…)]` mit Kommentar), nie datei- oder projektweit ohne ADR
- Sperre gegen vergessene Startpunkte: `src-tauri/clippy.toml` verbietet mit `disallowed-methods` `std::process::Command::new` und `portable_pty::CommandBuilder::new`. Kindprozesse starten über `processes::command` bzw. `processes::pty_command` ([rust.md](rust.md)); Ausnahmen nur zeilengenau mit `#[allow(clippy::disallowed_methods, reason = "…")]` und Grund, heute die beiden Aufrufe im Helfer selbst und der in `examples/app-update-probe.rs`. Eine neue Regel greift erst nach `touch src-tauri/src/lib.rs`, sonst kann Clippy aus dem Zwischenspeicher grün sein.

## Critical Rules

1. **Die Prüfkette muss vor jedem Commit grün sein** — sie ist das einzige automatische Sicherheitsnetz.
2. **Keine pauschalen Ausnahmen** — jede abgeschaltete Regel braucht einen Grund an der Stelle.
