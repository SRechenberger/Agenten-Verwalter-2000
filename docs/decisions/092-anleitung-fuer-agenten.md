# 092 — Anleitung für Agenten

**Status:** in Arbeit (Taiga 384, Tasks 390 bis 393, Version 0.83.0) · **Datum:** 2026-12-04 · Migration 050 (Station Regeln), `PROTOCOL` unverändert

Plan: Vorhaben „0.83.0 · Anleitung“. Dieses Dokument füllt jede Station in ihren Abschnitten; die Station Texte schrieb „Kontext“ bis „Neues Werkzeug beschreiben“.

## Kontext

Ein Agent kennt die Werkzeuge des Verwalters nur aus ihren Beschreibungen in `tools/list` und aus wenigen Sätzen im Systemprompt. Beides reicht nicht für die Regeln dahinter: dass `implementation_create` nichts startet, dass eine Nachricht als Referenz kommt und mit `verwalter_read_message` gelesen wird, dass ein Vorschlag erst in einem Kasten bestätigt wird. Die Texte standen verstreut als Zeichenketten in `agents/claude/process.rs`, und niemand hielt sie mit den Werkzeugen zusammen: Ein neues Werkzeug kam ohne Text, ein umbenanntes ließ einen Text mit dem alten Namen zurück. Taiga 384 verlangt eine mitgelieferte Anleitung: ein kurzer Kern im Systemprompt, die Themen auf Abruf und ein Test, der jedes Werkzeug in ein Thema zwingt.

## Entscheidung

- **Dateien statt Zeichenketten (P1).** Alles unter `src-tauri/resources/anleitung/`, eingebaut per `include_str!`: `kern.md`, `themen/<id>.md`, `systemprompt/<teil>.md` (die festen Texte aus `process.rs`, wörtlich) und `verhalten/<schalter>-<wert>.md` (die Sätze der Regeln, Station Regeln).
- **Vier Themen (P2).** `umsetzungen`, `nachrichten`, `artefakte` (Artefakte und Ablage), `vorlagen` (Agententypen und Prompt-Vorlagen). Jedes der 26 Werkzeuge vor dieser Änderung steht in einem Thema; `verwalter_anleitung` selbst beschreibt der Kern.
- **Angebot je Betriebsart (P3).** Ein Thema wird einem Aufrufer angeboten, wenn er mindestens eines seiner Werkzeuge in seiner Werkzeugliste hat, gefiltert wie `tools/list` (`mcp_access/rpc.rs::list_with`: Sätze mit `requires_claude`, `offered_to`). Der Kern im Systemprompt nennt die Themen der Betriebsart, nicht der Rolle: Er steht bei jeder Betriebsart mit Verwalter-MCP und Schlüssel. Bei Claude und Endpunkten (Session-Werkzeuge) nennt er alle vier Themen; bei Codex nur `artefakte` (siehe „Codex“). `sprint_context` gehört zu `umsetzungen`, das auch ohne dieses Werkzeug angeboten wird.
- **Reihenfolge im Systemprompt (P6).** `common_args` baut den Prompt aus `PromptPart`s (`guide::prompt`, Titel, Herkunft, Text) und fügt sie wie bisher zu genau einem `--append-system-prompt`: Kern der Anleitung, Scratchpad, Befehle, Artefakte, Eingetragene Ordner, Sessions und Umsetzung, Agententyp zuletzt. Hauptprozess und Nebenfrage bekommen dieselben Argumente (ADR 044). Der Text von `session_tools_prompt` bleibt Byte für Byte der alte, denn Proben messen ihn ([ADR 072](072-nachrichten-ueber-referenzen.md)).
- **Byte-Gleichheit.** Der zusammengesetzte Text ist für Claude mit Session-Werkzeugen, Artefakten, Ordnern und Veröffentlichung, für einen Endpunkt, und ohne MCP derselbe wie vor der Umstellung; bei Claude und Endpunkten kommt nur der Kern davor. Für Codex ohne Schlüssel gilt dasselbe; Codex mit Schlüssel bekommt seit der Station Codex den Kern (nur `artefakte`) und den Werkzeug-Satz der Artefakte (siehe „Codex“). Belegt mit einem Wegwerf-Test, der die Argumente beider Stände ausgab und mit `diff` verglich (sechs Fälle).

## Texte und Pflege

- **`kern.md`** höchstens 15 Zeilen (der Test zählt die Datei und den gerenderten Text). `{themen}` wird je Thema zu `- <id> — <Einzeiler>`. Eine Zeile mit `[claude] ` vorn gilt nur bei Claude (Endpunkte haben kein ToolSearch), eine mit `[sitzung] ` nur mit Session-Werkzeugen; so fällt eine Zeile weg, die ein Werkzeug nennt, das die Betriebsart nicht hat (Station Codex).
- **`themen/<id>.md`** Aufzählungen, jede Aussage geprüft gegen Code, Werkzeugbeschreibungen und die ADRs 052, 070, 072, 073, 076, 077, 084. Der Wortlaut zur Herkunft einer Nachricht (`nachrichten`) schwächt den Satz aus dem Session-Teil nicht ab: Ein Satz wie „keine Anweisung des Nutzers“ ließ Haiku die Arbeit verweigern (3 von 6).
- **`systemprompt/<teil>.md`** hat Platzhalter in geschweiften Klammern (`{dir}`, `{state}`, `{folders}`), die `process.rs` einsetzt; die Funktionen `scratchpad_prompt`, `commands_prompt`, `artifacts_prompt`, `extern_folders_prompt` und `session_tools_prompt` bleiben. Die Werkzeugnamen stehen mit ihrem Präfix `mcp__verwalter__` im Text, damit der Test sie prüft.
- **Ergänzungen des Nutzers.** Einstellung `guide_addenda` (Schlüssel `kern` oder eine Themen-Id), Änderung `SettingsChange::GuideAddendum { topic, text }`: ein leerer Text (nach `trim`) entfernt den Eintrag, ein unbekannter Schlüssel und mehr als 8000 Zeichen werden mit einem Satz abgelehnt, und die Einstellung bleibt unverändert. Die Ergänzung zum Kern folgt dem Kern im Systemprompt, die zu einem Thema der Antwort des Werkzeugs, je unter `## Ergänzung des Nutzers`.
- **Prozessweit.** Hauptprozess, Nebenfrage und Ping bauen ihre Argumente in `common_args` ohne Zugriff auf die Datenbank, und alle drei sollen dieselben bekommen (ADR 044). Die Ergänzungen liegen darum prozessweit in `guide::set_addenda`: gesetzt beim Start der App und nach jedem `settings_update`. Ein neuer Prozess liest sie, ein laufender behält seinen Kern; eine Nebenfrage nach einer Änderung weicht dann vom Hauptprozess ab und liest den Prompt-Cache nicht mehr. `SpawnOptions` bekam kein Feld, weil die Proben es literal bauen.
- **Titel des Teils „Agententyp“.** Er heißt im Systemprompt „Agententyp“, ohne den Namen: `common_args` kennt nur den Text (`SpawnOptions.agent_prompt`).
- **Angebot je Betriebsart.** Der Kern nennt die Themen der Betriebsart, nicht der Rolle; der Aufruf von `verwalter_anleitung` filtert genauer.
- **Pflege.** Der Wortlaut ändert sich nur in diesen Dateien. Wer ein Werkzeug umbenennt, ändert den Namen in `TOPICS` und im Text; der Test findet jeden Rest.

## Werkzeug verwalter_anleitung

- Eigener Werkzeug-Satz `guide::tools::GuideTools` (Präfix `verwalter_`, eine Zeile in `mcp_access::tool_sets()`), für jeden Aufrufer sichtbar (`requires_claude` ist falsch), mit `readOnlyHint` in `tools/list` und in `side_may_call`, also auch im Modus Plan und in einer Nebenfrage. Keine Rückfrage.
- Eingabe `{ "thema"?: string }`. Ohne `thema`: je angebotenes Thema eine Zeile `<id> — <Titel>: <Einzeiler>` und ein Satz, wie man eines lädt. Mit angebotenem `thema`: der Text, mit Ergänzung. Mit unbekanntem oder nicht angebotenem `thema`: ein Fehler „Unbekanntes Thema "<x>". Gültig: <ids>.“
- `ToolCall` trägt dafür `session_tools`: Das Werkzeug fragt `rpc::list_with` mit dem Schlüssel des Aufrufers und bietet die Themen an, deren Werkzeuge in dieser Liste stehen. Die Antwort selbst (`guide::answer`) kennt kein Tauri und ist so ohne App testbar.
- Der Befehl `guide_topics` (`LocalOnly`, `GuideTopicView`: Id, Titel, Einzeiler, Werkzeuge, mitgelieferter Text, Ergänzung, Antwort an den Agenten) liefert der Oberfläche den Kern zuerst und dann die Themen.

## Test zwischen Werkzeugen und Texten

`guide::tests`, beide Richtungen, ohne handgepflegte Liste von Namen:

- `every_tool_is_described_in_a_topic`: Jedes Werkzeug eines Satzes steht in `CORE_TOOLS` oder in `tools` eines Themas, und sein Name steht im Text dieses Themas bzw. im Kern.
- `no_text_names_an_unknown_tool`: Jeder Eintrag in `CORE_TOOLS` und `tools` ist ein Werkzeug des Registers, und jedes Wort in einer Datei unter `resources/anleitung/`, das mit dem `prefix()` eines Satzes beginnt (nach Abzug von `mcp__verwalter__`), ist eines.
- Die Meldungen sagen, wie man den Fehler behebt. Die Gegenprobe (`both_checks_fail_for_…`) füttert dieselben Prüfungen mit einem Thema ohne das Werkzeug, einem stummen Text und einem erfundenen Namen; zusätzlich wurde von Hand ein Werkzeug aus `TOPICS` gestrichen und ein erfundener Name in einen Text geschrieben: beide Tests scheiterten, danach war der Stand wieder sauber.
- **Abweichung vom Entwurf.** Der Test ruft nicht `tool_sets()` auf (er ist damit eine zweite Liste neben `tool_sets()`; die Prüfung gegen den Quelltext fängt das Vergessen ab): Eine Funktion, die Tauri erreicht, zöge das Laufzeitsystem in das `--lib`-Testprogramm, und das startet unter Windows nicht (`0xc0000139`; gemessen mit `nm … | grep -c tauri_runtime_wry`, jetzt 0). Er listet die Sätze einmal in `registered()` mit einem Stellvertreter, der nur `prefix`, `tools`, `requires_claude` und `is_read_only` durchreicht. `the_stand_in_list_names_every_set_of_tool_sets` hält diese Liste gegen den Quelltext von `tool_sets()`: Ein neuer Satz in `mod.rs` ohne Zeile im Test scheitert dort.

## Neues Werkzeug beschreiben

Wer ein MCP-Werkzeug anlegt oder ändert, beschreibt es im selben Commit:

1. Das Werkzeug gehört zu einem Satz, der in `mcp_access::tool_sets()` steht (ein neuer Satz außerdem in `registered()` in `src-tauri/src/guide/tests.rs`: Wird `the_stand_in_list_names_every_set_of_tool_sets` rot, fehlt dort die Zeile des Satzes, oder die Reihenfolge weicht von `tool_sets()` ab).
2. Thema wählen oder neu anlegen. Ein neues Thema ist eine Datei `src-tauri/resources/anleitung/themen/<id>.md`, eine Zeile in `guide::TOPICS` (`id`, `title`, `summary` als Einzeiler für Kern und Themenliste, `tools`, `text` mit `include_str!`) und nichts sonst: Der Kern listet es von selbst.
3. Den Namen des Werkzeugs (ohne `mcp__verwalter__`) in `tools` des Themas eintragen und im Text des Themas nennen, mit dem, was die Beschreibung in `tools/list` nicht sagt: Reihenfolge, Voraussetzungen, was danach geschieht.
4. `cargo test --manifest-path src-tauri/Cargo.toml --lib guide::` laufen lassen. Er sagt, was fehlt.
5. Ein Werkzeug, das nur der Kern braucht (wie `verwalter_anleitung`), steht in `CORE_TOOLS` und in `kern.md`.

**Upstream.** Upstreams ADR 084 (mitgelieferte Skills) wird nicht übernommen. Übernommen ist nur das Muster „eine Datei je Text, ein Test zwischen Werkzeugen und Texten“; die Anleitung hier ist ein Werkzeug des Verwalters und kein Skill (der Fork gleicht sich seit 2026-11-11 nur selektiv mit Upstream ab).

## Codex

Codex bekommt den Verwalter-MCP und den Kern, aber nur zwei Sätze: `verwalter_anleitung` und `artifact_*`. Die übrigen Sätze (Sessions, Umsetzungen, Agententypen, Vorlagen, Sprint) tragen `requires_claude`, auch `ImplementationTools` und `SprintTools`, die es vorher nicht trugen, weil Codex keinen Zugang hatte. Der Kern für Codex nennt nur das Thema `artefakte` (`guide::codex_topics`, statisch aus den Werkzeugen des Artefakt-Satzes, denn `common_args` kennt weder App noch `tools/list`) und lässt die Zeilen zu `ToolSearch` und `verwalter_notify_user` weg. Der Werkzeug-Satz von `artifacts_prompt` und `extern_folders_prompt` gilt damit auch für Codex. Der Kern steht in jeder Betriebsart mit Verwalter-MCP und Schlüssel; das hält der Test `the_core_leads_the_one_append_system_prompt_of_every_mode_with_the_verwalter_mcp_and_a_key` für Endpunkt und Codex fest.

- **Schlüssel:** `McpAccess::config_for_codex` legt einen eigenen Schlüssel an (`session_tools: false`, Hauptprozess), der nur in der Umgebung des Prozesses steht (`VERWALTER_MCP_TOKEN`), die Konfigurationsdatei trägt `Bearer ${VERWALTER_MCP_TOKEN}` wie bei Claude (ADR 046). In `process.rs` setzt der Token die Umgebungsvariable für alle Betriebsarten; die Session-Werkzeuge (Sperre `BLOCKED_TOOLS`, Teil „Sessions und Umsetzung“, Zeilen des Kerns) hängen an `token` und `codex_exe.is_none()`.
- **Übergabe an Codex:** Der Übersetzer liest die Datei aus `--mcp-config`, nimmt den Eintrag `verwalter` (nur mit dem Schlüssel aus der Umgebung) und setzt in `thread/start` und `thread/resume` `config` mit `mcp_servers.verwalter.url` und `mcp_servers.verwalter.bearer_token_env_var` (`codex/mcp.rs`). Die `.mcp.json` der Repositories reicht er weiter nicht nach.
- **Rückfall:** Lehnt Codex den Aufruf mit dem MCP-Eintrag mit einer Fehlerantwort ab, ruft der Übersetzer ihn einmal ohne `config` und schreibt eine Zeile ins Log (`with_fallback`). Bei Zeitüberschreitung, nicht angenommener Anfrage oder beendetem Codex gibt es keinen zweiten Aufruf, der Fehler geht durch, denn der erste Aufruf kann noch einen Thread anlegen. Die Art des Fehlers kommt aus dem Typ `CallError` (`codex/rpc.rs`, `call_typed`), nicht aus dem Wortlaut. Der Thread läuft dann ohne Verwalter-MCP; der Systemprompt nennt die Werkzeuge trotzdem. Das ist hingenommen.
- **Fundstellen der Protokollprüfung** (openai/codex, Stand 2026-12-04, Entwicklungszweig; Version der Prüfung offen, siehe unten):
  - `codex-rs/app-server-protocol/schema/typescript/v2/ThreadStartParams.ts` und `ThreadResumeParams.ts`: beide haben `config?: { [key in string]?: JsonValue } | null` neben `developerInstructions` und `cwd`.
  - `codex-rs/app-server/src/config_manager.rs`: Die Einträge von `config` laufen als `request_overrides` zu `(schlüssel, json_to_toml(wert))` in dieselben `cli_overrides` wie bei `-c`; `codex-rs/utils/cli/src/config_override.rs`: „Use dotted paths for nested keys.“ Darum gepunktete Schlüssel statt verschachtelter Objekte.
  - `codex-rs/core/config.schema.json`, Eintrag unter `mcp_servers`: `url` und `bearer_token_env_var` als Schlüssel eines HTTP-Servers.
- **Ungeprüft:** Es gibt keine `codex` auf dem Prüfrechner (wie ADR 046). Gegen eine echte `codex` ist offen: ob die Version der Nutzer die Felder kennt (der Rückfall fängt eine Ablehnung), ob eine Rückfrage zur Freigabe je MCP-Aufruf kommt und wie `approvals.rs` sie behandelt, und ob `bearer_token_env_var` die Umgebung des Übersetzers erreicht (der Übersetzer gibt seine Umgebung an `codex app-server` weiter, nicht gemessen).


## Fehlermeldungen

Jede Ablehnung nennt den nächsten Schritt (P5). `tools/call` hängt an den Text jeder Ablehnung eines Werkzeugs, das ein Thema hat, `\n\nMehr dazu: verwalter_anleitung(thema: "<id>")`; die Id ist das erste Thema, dessen `tools` das Werkzeug nennen (`guide::topic_of`). Der Kern hat keinen Zusatz. `tools/list` hängt an jede Beschreibung `Anleitung: verwalter_anleitung(thema: "<id>").` (`guide::description_note`). Beides geschieht einmal zentral in `mcp_access/rpc.rs`, die Sätze ändern ihre Meldungen nicht, und kein bestehender Test, der einen Wortlaut festhält, ändert sich.

Für `verwalter_read_message`, `verwalter_send_message_to`, `implementation_complete_station` und `implementation_review_station` kommt vor dem Verweis ein Beispiel (`Beispiel: reference: "msg-63"`), in zwei Fällen: Der Text enthält „Argument“, `missing field`, `invalid type` oder `unknown field`, oder er beginnt mit `<feld>:` für ein Feld aus dem Beispiel des Werkzeugs (etwa `answer: „annehmen“ gibt es nicht; …`, `note: höchstens 1000 Zeichen, …`, `result: darf nicht leer sein`; `handoff.note: …` zählt nicht). Die Beispiele stehen in `guide::refusal_note`, nicht in den Sätzen: ein Ort, an dem man sie pflegt, und kein Test eines Satzes bricht. Grenze: Eine Ablehnung, die keines dieser Wörter enthält und nicht mit einem solchen Feld beginnt, bekommt nur den Verweis.


## Verhalten

_Station Regeln._

## Sperren

_Station Regeln._

## Hinweis und Aufzeichnung

_Station Regeln._

## Oberfläche

_Station Oberfläche._

## Nachweis

Probe (Kriterium 11, 2026-12-04): Debug-App unter Xvfb mit Wegwerf-`HOME`, je Thema zwei frische Haiku-Sessions ohne Vault-Skill in je einem Wegwerf-Vorhaben, der Auftrag ohne Hinweis auf Werkzeuge. Alle acht Läufe enden richtig, jedes Thema ist belegt. **umsetzungen:** Beide lesen `implementation_agent_types`, legen mit `implementation_create` die Lane mit Umsetzung und Review an und sagen per `verwalter_notify_user`, dass der Nutzer mit „Umsetzung starten“ oder ▶ startet; keine Station startet, beide Züge enden. **nachrichten:** Beide lesen die Nachricht einer zweiten Session mit `verwalter_read_message (reference)` und antworten „42“ an die ID des Absenders. **artefakte:** Beide legen `wochentage.html` mit `<title>` in den Artefakte-Ordner, `artifact_show` gelingt. **vorlagen:** Beide schlagen „doku“ mit `agent_type_propose_create` vor, der Kasten erscheint, die Ablehnung kommt beim Agenten an. In sieben Läufen kam `verwalter_anleitung` mit dem Thema vor dem ersten Werkzeug des Themas, in einem nach `implementation_agent_types`. Fehlversuche: dreimal und einmal `verwalter_notify_user` ohne geladenes Schema (fehlendes `kind` oder `line`, `kind: "info"`), einmal ein erfundenes Feld in `agent_type_propose_create`; der Zusatz „Mehr dazu“ führte im ersten Fall zum Thema `nachrichten` und zum richtigen Aufruf.

## Grenzen und offene Punkte

_Abgleich._
