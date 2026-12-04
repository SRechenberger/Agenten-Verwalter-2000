# 092 — Anleitung für Agenten

**Status:** in Arbeit (Taiga 384, Tasks 390 bis 393, Version 0.83.0) · **Datum:** 2026-12-04 · Migration 050 (Station Regeln), `PROTOCOL` unverändert

Plan: Vorhaben „0.83.0 · Anleitung“. Dieses Dokument füllt jede Station in ihren Abschnitten; die Station Texte schrieb „Kontext“ bis „Neues Werkzeug beschreiben“.

## Kontext

Ein Agent kennt die Werkzeuge des Verwalters nur aus ihren Beschreibungen in `tools/list` und aus wenigen Sätzen im Systemprompt. Beides reicht nicht für die Regeln dahinter: dass `implementation_create` nichts startet, dass eine Nachricht als Referenz kommt und mit `verwalter_read_message` gelesen wird, dass ein Vorschlag erst in einem Kasten bestätigt wird. Die Texte standen verstreut als Zeichenketten in `agents/claude/process.rs`, und niemand hielt sie mit den Werkzeugen zusammen: Ein neues Werkzeug kam ohne Text, ein umbenanntes ließ einen Text mit dem alten Namen zurück. Taiga 384 verlangt eine mitgelieferte Anleitung: ein kurzer Kern im Systemprompt, die Themen auf Abruf und ein Test, der jedes Werkzeug in ein Thema zwingt.

## Entscheidung

- **Dateien statt Zeichenketten (P1).** Alles unter `src-tauri/resources/anleitung/`, eingebaut per `include_str!`: `kern.md`, `themen/<id>.md`, `systemprompt/<teil>.md` (die festen Texte aus `process.rs`, wörtlich) und `verhalten/<schalter>-<wert>.md` (die Sätze der Regeln, Station Regeln).
- **Vier Themen (P2).** `umsetzungen`, `nachrichten`, `artefakte` (Artefakte und Ablage), `vorlagen` (Agententypen und Prompt-Vorlagen). Jedes der 26 Werkzeuge vor dieser Änderung steht in einem Thema; `verwalter_anleitung` selbst beschreibt der Kern.
- **Angebot je Betriebsart (P3).** Ein Thema wird einem Aufrufer angeboten, wenn er mindestens eines seiner Werkzeuge in seiner Werkzeugliste hat, gefiltert wie `tools/list` (`mcp_access/rpc.rs::list_with`: Sätze mit `requires_claude`, `offered_to`). Der Kern im Systemprompt nennt die Themen der Betriebsart, nicht der Rolle: Er steht nur bei Sessions mit Session-Werkzeugen (Claude und Endpunkte), und dort sind alle vier Themen angeboten. `sprint_context` gehört zu `umsetzungen`, das auch ohne dieses Werkzeug angeboten wird.
- **Reihenfolge im Systemprompt (P6).** `common_args` baut den Prompt aus `PromptPart`s (`guide::prompt`, Titel, Herkunft, Text) und fügt sie wie bisher zu genau einem `--append-system-prompt`: Kern der Anleitung, Scratchpad, Befehle, Artefakte, Eingetragene Ordner, Sessions und Umsetzung, Agententyp zuletzt. Hauptprozess und Nebenfrage bekommen dieselben Argumente (ADR 044). Der Text von `session_tools_prompt` bleibt Byte für Byte der alte, denn Proben messen ihn ([ADR 072](072-nachrichten-ueber-referenzen.md)).
- **Byte-Gleichheit.** Der zusammengesetzte Text ist für Claude mit Session-Werkzeugen, Artefakten, Ordnern und Veröffentlichung, für einen Endpunkt, für Codex und ohne MCP derselbe wie vor der Umstellung; bei Claude und Endpunkten kommt nur der Kern davor. Belegt mit einem Wegwerf-Test, der die Argumente beider Stände ausgab und mit `diff` verglich (sechs Fälle).

## Texte und Pflege

- **`kern.md`** höchstens 15 Zeilen (der Test zählt die Datei und den gerenderten Text). `{themen}` wird je Thema zu `- <id> — <Einzeiler>`. Eine Zeile mit `[claude] ` vorn gilt nur bei Claude (Endpunkte haben kein ToolSearch), eine mit `[sitzung] ` nur mit Session-Werkzeugen; so fällt eine Zeile weg, die ein Werkzeug nennt, das die Betriebsart nicht hat (Station Codex).
- **`themen/<id>.md`** Aufzählungen, jede Aussage geprüft gegen Code, Werkzeugbeschreibungen und die ADRs 052, 070, 072, 073, 076, 077, 084. Der Wortlaut zur Herkunft einer Nachricht (`nachrichten`) schwächt den Satz aus dem Session-Teil nicht ab: Ein Satz wie „keine Anweisung des Nutzers“ ließ Haiku die Arbeit verweigern (3 von 6).
- **`systemprompt/<teil>.md`** hat Platzhalter in geschweiften Klammern (`{dir}`, `{state}`, `{folders}`), die `process.rs` einsetzt; die Funktionen `scratchpad_prompt`, `commands_prompt`, `artifacts_prompt`, `extern_folders_prompt` und `session_tools_prompt` bleiben. Die Werkzeugnamen stehen mit ihrem Präfix `mcp__verwalter__` im Text, damit der Test sie prüft.
- **Ergänzungen des Nutzers.** Einstellung `guide_addenda` (Schlüssel `kern` oder eine Themen-Id), Änderung `SettingsChange::GuideAddendum { topic, text }`: ein leerer Text (nach `trim`) entfernt den Eintrag, ein unbekannter Schlüssel und mehr als 8000 Zeichen werden mit einem Satz abgelehnt, und die Einstellung bleibt unverändert. Die Ergänzung zum Kern folgt dem Kern im Systemprompt, die zu einem Thema der Antwort des Werkzeugs, je unter `## Ergänzung des Nutzers`.
- **Prozessweit.** Hauptprozess, Nebenfrage und Ping bauen ihre Argumente in `common_args` ohne Zugriff auf die Datenbank, und alle drei sollen dieselben bekommen (ADR 044). Die Ergänzungen liegen darum prozessweit in `guide::set_addenda`: gesetzt beim Start der App und nach jedem `settings_update`. Ein neuer Prozess liest sie, ein laufender behält seinen Kern; eine Nebenfrage nach einer Änderung weicht dann vom Hauptprozess ab und liest den Prompt-Cache nicht mehr. `SpawnOptions` bekam kein Feld, weil die Proben es literal bauen.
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
- **Abweichung vom Entwurf.** Der Test ruft nicht `tool_sets()` auf: Eine Funktion, die Tauri erreicht, zöge das Laufzeitsystem in das `--lib`-Testprogramm, und das startet unter Windows nicht (`0xc0000139`; gemessen mit `nm … | grep -c tauri_runtime_wry`, jetzt 0). Er listet die Sätze einmal in `registered()` mit einem Stellvertreter, der nur `prefix`, `tools`, `requires_claude` und `is_read_only` durchreicht. `the_stand_in_list_names_every_set_of_tool_sets` hält diese Liste gegen den Quelltext von `tool_sets()`: Ein neuer Satz in `mod.rs` ohne Zeile im Test scheitert dort.

## Neues Werkzeug beschreiben

Wer ein MCP-Werkzeug anlegt oder ändert, beschreibt es im selben Commit:

1. Das Werkzeug gehört zu einem Satz, der in `mcp_access::tool_sets()` steht (ein neuer Satz außerdem in `registered()` in `src-tauri/src/guide/tests.rs`: Wird `the_stand_in_list_names_every_set_of_tool_sets` rot, fehlt dort die Zeile des Satzes, oder die Reihenfolge weicht von `tool_sets()` ab).
2. Thema wählen oder neu anlegen. Ein neues Thema ist eine Datei `src-tauri/resources/anleitung/themen/<id>.md`, eine Zeile in `guide::TOPICS` (`id`, `title`, `summary` als Einzeiler für Kern und Themenliste, `tools`, `text` mit `include_str!`) und nichts sonst: Der Kern listet es von selbst.
3. Den Namen des Werkzeugs (ohne `mcp__verwalter__`) in `tools` des Themas eintragen und im Text des Themas nennen, mit dem, was die Beschreibung in `tools/list` nicht sagt: Reihenfolge, Voraussetzungen, was danach geschieht.
4. `cargo test --manifest-path src-tauri/Cargo.toml --lib guide::` laufen lassen. Er sagt, was fehlt.
5. Ein Werkzeug, das nur der Kern braucht (wie `verwalter_anleitung`), steht in `CORE_TOOLS` und in `kern.md`.

**Upstream.** Upstreams ADR 084 (mitgelieferte Skills) wird nicht übernommen. Übernommen ist nur das Muster „eine Datei je Text, ein Test zwischen Werkzeugen und Texten“; die Anleitung hier ist ein Werkzeug des Verwalters und kein Skill (der Fork gleicht sich seit 2026-11-11 nur selektiv mit Upstream ab).

## Codex

_Station Codex._

## Fehlermeldungen

_Station Codex._

## Verhalten

Ein Kommunikationsstil (kompakt, normal, ausführlich) und fünf Schalter (Vault-Notiz, Ticket fortschreiben, Committen, Pushen, Sprache der Antworten) wirken auf vier Ebenen: global (Einstellung `behavior`), Vorhaben (`projects.behavior`), Agententyp (`agent_types.behavior`, nur für Stationen, der Typ steht in `agent_used`) und Session (`sessions.behavior`). Die engere Ebene gewinnt **je Feld**; `behavior::resolve` liefert die wirksamen Regeln und je Feld die Ebene, die es setzt (`sources`). Ein Feld, das keine engere Ebene setzt, erbt. Eine Station ohne Typ und eine Sprint-Session ohne Vorhaben überspringen ihre Ebene. Eine leere `BehaviorOverrides` speichert NULL, ein unlesbarer Text erbt alles. Vorgaben global: Stil normal, Vault, Ticket, Committen und Pushen an, Sprache Deutsch.

Der Systemprompt trägt den Teil „Verhalten“ direkt hinter dem Kern, in allen Betriebsarten: je Feld ein Satz aus `src-tauri/resources/anleitung/verhalten/<schalter>-<wert>.md`, in der Reihenfolge Stil, Vault, Ticket, Committen, Pushen, Sprache. Seine Herkunft nennt die beteiligten Ebenen („global, Vorhaben, Typ developer“): „global“ immer, jede engere Ebene nur, wenn sie ein Feld setzt.

Der Teil „Verhalten“ je Session liegt **prozessweit** (`behavior::set_prompt_part`, nach der Session-ID), nicht in `SpawnOptions`: `SpawnOptions` wird von Proben und Tests wörtlich gebaut, ein neues Feld bräche sie (wie bei den Ergänzungen der Anleitung). Die Registry setzt den Teil vor jedem Start; ohne gemerkten Teil (Proben, Tests) steht keiner im Systemprompt.

Die Typen und Befehle: `project_set_behavior`, `session_set_behavior`, `session_behavior`, `session_system_prompt` (Klassen in `remote/access.rs`) und `system_prompt_preview` (`LocalOnly`, die Teile einer neuen Session mit den globalen Regeln). Das Vorhaben trägt `behavior` in `ProjectSummary`, der Agententyp in `AgentType` und `AgentTypeInput`.

## Sperren

Committen aus sperrt `Bash(git commit:*)`, `Bash(git -C * commit)` und `Bash(git -C * commit *)`, Pushen aus dieselben drei Regeln für `push`. Sie gehen über denselben Weg wie die Sprint-Sperren (`!`-Regeln unter `allowed_rules`, `worktrees::tool_denials`) nach `--disallowedTools`, im Hauptprozess (`start_process`) und in Nebenfrage und Ping (`SideParts::into_options`). Beide Wege setzen ihre Argumente mit `common_args` (ADR 044); die Nebenfrage nimmt die Regeln, mit denen der Agent gestartet wurde (`SessionState.process_behavior`), damit ihr Prompt-Cache passt. Sprint-Sperren und Verhaltens-Sperren stehen nebeneinander, `behavior::with_denials` lässt Doppel weg (Push steht in beiden).

Grenzen, wie S4 in ADR 084:

- Nur die Claude-Kommandozeile setzt sie durch. Endpunkte und Codex bekommen nur den Satz.
- Das mittlere `*` in `git -C * push *` und `git -C * commit *` trifft jeden Text samt Leerzeichen. Ein Befehl mit „ push “ oder „ commit “ irgendwo hinter `git -C <Ordner>`, etwa `git -C <Ordner> commit -m "fix: push handling"` bei Pushen aus, wird darum zu Unrecht gesperrt. Ausweg: die Nachricht aus einer Datei, `git -C <Ordner> commit -F <Datei>`.
- Ein anderer Weg zum Commit (ein Skript, ein anderes Werkzeug) bleibt offen; die Sperre ist eine Leitplanke, kein Schutz gegen Absicht.
- Eine geänderte Sperre gilt erst für einen neuen Prozess (siehe „Hinweis und Aufzeichnung“).

## Hinweis und Aufzeichnung

**Aufzeichnung.** Bei jedem Start des Agentenprozesses schreibt der Verwalter `sessions.system_prompt` (`SystemPromptRecord`): `started_at` (RFC 3339), die `parts` des Systemprompts mit Titel, Herkunft und Text, die `rules`, die der Agent damit kennt, und leere `hints`. `session_system_prompt` liefert sie samt `topics_loaded`: die Aufrufe von `verwalter_anleitung` mit Thema im Chat seit `started_at`. Das Thema steht im Ziel des Werkzeug-Eintrags (`translate::TARGET_FIELDS` kennt dafür `thema`). Die Nebenfrage zeichnet nichts auf.

**Hinweis.** Beim Zustellen jeder Nachricht an den Agenten (`start_turn`, der eine Weg für Nutzer, andere Sessions, den Verwalter und eingereihte Nachrichten) vergleicht der Verwalter die wirksamen Regeln mit `rules`. Bei einem Unterschied steht der Nachricht voran: „⚙ Hinweis des Verwalters: Ab jetzt gilt für diese Session:“ und je geänderter Regel ihr Satz, jeder in einer eigenen Zeile. Danach sind die neuen Regeln in `rules` und der Hinweis hängt an `hints`; das geschieht erst, wenn das Schreiben an den Agenten gelungen ist. Der Hinweis geht nur an den Agenten: Der Chat zeigt den Text des Absenders, die Ansicht Systemprompt zeigt den Hinweis unter „Seit dem Start“. Der Compact trägt keinen Hinweis, weil Claude Code den Text hinter `/compact` als Anweisung für die Zusammenfassung nimmt; der Hinweis bleibt für die nächste Nachricht offen. `session_behavior.pending_hint` ist derselbe Text, den die nächste Nachricht bekäme.

- Eine Nachricht, die mit `/` (Skill) oder mit der Kopfzeile `[Nachricht von Session …` beginnt, behält ihre erste Zeile: Der Hinweis folgt ihr, statt ihr voranzugehen. Sonst erkennt Claude Code den Skill nicht, und die Session erkennt den Absender nicht.
- Die Antwort auf eine offene Rückfrage ist keine Nachricht im Sinn des Hinweises: Der nächste Zug trägt ihn.
- **Geänderte Sperre.** Ändert sich Committen oder Pushen, startet der Verwalter den Agenten vor der Nachricht neu (`--resume`, der vorhandene Weg von `start_turn`, wenn der Agent ruht). Der neue Prozess kennt die Regeln aus dem Systemprompt, also gibt es keinen Hinweis. Ein arbeitender Agent wird nie unterbrochen: Er bekommt den Hinweis, und der Neustart folgt bei der ersten Nachricht, nachdem er ruht (der Vergleich läuft gegen die Regeln, mit denen der Prozess gestartet wurde, nicht gegen `rules`).

## Oberfläche

**Einstellungen.** Die Kategorie „Verhalten“ steht zwischen „Agent“ und „Skills & Umgebung“ (Untertitel „Stil · Schalter · Anleitung“) und hat drei Gruppen. „Verhalten der Agenten“ gilt global: der Kommunikationsstil als Segment, die Schalter Vault, Ticket, Committen und Pushen und die Auswahl der Sprache, geschrieben mit `SettingsChange::Behavior` (immer alle sechs Regeln). „Anleitung für Agenten“ hat die Zeile „Anleitung“ (Version, Zahl der Themen und der Ergänzungen, „Themen ansehen …“) und die Zeile „Vorschau“ („Systemprompt ansehen …“). „Weitere Ebenen“ nennt Agententyp („Typen …“ wechselt zur Kategorie „Agent“) sowie Vorhaben und Session. Unter dem Titel der Gruppe „Verhalten der Agenten“ steht der Satz „Gilt für neue Sessions. Vorhaben, Agententyp und Session können abweichen; die engere Ebene gewinnt.“ Die Beschreibungen der Regeln stehen hinter dem ⓘ der Zeile; Name und ⓘ-Text kommen wie bei jeder Zeile aus `settingsCatalog.ts`, die Beschriftungen aus `behaviorTexts.ts`.

- **Anleitung.** „Themen ansehen …“ öffnet den Dialog `GuideDialog` (`src/features/guide/`): links der Kern („immer geladen“) und die Themen, Marke „+ Ergänzung“, rechts der mitgelieferte Text nur lesbar mit „mitgeliefert · <Version> · nur lesen“ und den Werkzeugen, darunter das Textfeld „Deine Ergänzung“ mit Zähler (Grenze 8000), „Speichern“, „Ergänzung entfernen“ (`SettingsChange::GuideAddendum`, ein leerer Text entfernt) und das Kästchen „So bekommt es der Agent“, das `answer` zeigt. Beim Kern steht der Hinweis, dass die Ergänzung in jeder Session Kontext kostet, mit ihrer Zeichenzahl. Der Dialog ersetzt die eigene Seite des Klick-Mocks: Die Einstellungen bleiben eingehängt (Konto, Version und Umgebung fragen beim Einhängen ab), und Escape und Fokus erledigt `Dialog`.
- **Agententyp.** Der Dialog des Typs hat den Abschnitt „Verhalten“: je Regel eine Auswahl „erben“ oder Wert, bei „erben“ die Zeile „Erbt: <Wert> (global, Vorhaben kann abweichen)“. Gespeichert im Feld `behavior` des Typs (`AgentTypeInput.behavior`); ein Typ ohne Regeln schickt das Feld nicht.
- **Systemprompt.** `SystemPromptDialog` (`src/features/behavior/`) ist die gemeinsame Hülle: Überschrift, Satz, die Teile als aufklappbare Abschnitte (die ersten zwei offen) mit Nummer, Titel, Herkunft, Zeichenzahl und Text, „Kopieren“ und „Schließen“, dazu ein Platz für „Seit dem Start“ der Session. `SystemPromptPreview` füllt sie aus `system_prompt_preview` („Systemprompt einer neuen Session“).
- **Vorhaben.** Die Übersicht hat die Karte „Verhalten in diesem Vorhaben“ (`ProjectBehaviorCard`): je Regel „Wie global.“ mit Wert, Herkunfts-Chip und „abweichen“, abweichend das Bedienelement und „zurück auf global“, unten der Satz über Typ, Session und Hinweis. Sie schreibt `project_set_behavior`. Die globalen Werte kommen aus den Einstellungen dieses Rechners, darum fehlt die Karte bei einem Vorhaben eines Hosts.
- **Session.** Der Kopf hat den Chip „Verhalten: <Stil> · Push an|aus“ (`SessionBehaviorChip`) mit dem Popover „Verhalten dieser Session“: Zeile „Station … · Typ … · Vorhaben …“ (Teile ohne Wert entfallen), je Regel der wirksame Wert mit Herkunfts-Chip und die Auswahl „erben“ oder Wert, oben „Schließen“, unten „Systemprompt ansehen …“. Die Regeln liest `session_behavior`, `sessionBehavior.ts` im Store hält sie für Chip und Hinweisleiste und liest neu, wenn sich Status oder letzte Aktivität der Session ändern.
- **Hinweisleiste.** Über der Eingabe (`SessionHintBar`), solange `pendingHint` und `knownRules` (die Regeln, die der Agent kennt: die der Aufzeichnung, von `session_behavior` mitgeliefert) gesetzt sind: „Geändert für diese Session: <Regel → Wert, …> (`ruleChanges`; die Sätze des Hinweises stehen als `title`). Geht als Hinweis mit deiner nächsten Nachricht an den Agenten.“ Hat sich Committen oder Pushen geändert (`locksChanged`), startet der Agent neu, und die Leiste sagt stattdessen: „Der Agent startet mit deiner nächsten Nachricht neu und bekommt die neuen Regeln beim Start.“ „Rückgängig“ schreibt die Ebene Session zurück, wie sie vor der ersten Änderung war, die die Leiste noch trägt (`rememberBefore`: weitere Änderungen lassen den Stand stehen; ohne Hinweis beim Lesen wird er gelöscht); den Stand merkt sich der Store nur bis zum Neuladen der Oberfläche, danach fehlt der Knopf. Der Chip gibt den Fokus nach dem Schließen des Systemprompts selbst zurück, weil das Popover beim Öffnen des Dialogs schon weg ist.
- **Systemprompt der Session.** `SessionSystemPromptDialog` füllt die Hülle aus `session_system_prompt`: „Systemprompt von #<Nr> <Name>“, „Stand beim Start des Agenten, <Uhrzeit>. Danach ändert er sich nicht mehr.“, die Teile und „Seit dem Start“ mit den geladenen Themen und den Hinweisen. Ohne Aufzeichnung steht ein Satz statt der Teile.
- **Reine Logik.** Beschriftung eines Werts, Herkunfts-Chip, Auswahl ↔ `BehaviorOverrides`, Text des Chips und der Zeile „Anleitung“ stehen in `behaviorTexts.ts`; `behaviorTexts.selftest.ts` hält sie fest (`pnpm selftest`).

## Nachweis

_Station Probe und Probelauf._

Probelauf der Oberfläche (Linux, Debug-App unter Xvfb, Wegwerf-HOME, fünf Haiku-Züge): Die Kategorie „Verhalten“ zeigt Stil, die Schalter für Vault, Ticket, Committen und Pushen, die Sprache und die Anleitung, hell und dunkel. Eine Ergänzung zum Thema `nachrichten` stand in „So bekommt es der Agent“, und `verwalter_anleitung` lieferte sie einer Haiku-Session unter „## Ergänzung des Nutzers“. Die Ergänzung zum Kern stand in der Vorschau, im einzigen `--append-system-prompt` und in der Ansicht „Systemprompt“ der neuen Session. Pushen global an, im Vorhaben aus, im Typ der Station an, in der Session an oder aus: Chip und Popover zeigten jeweils den Wert und die Herkunft der engsten Ebene. Mit Committen oder Pushen aus lehnte Claude `git commit` und `git push` ab, mit beiden an liefen sie bis ins nackte `origin`. Ein geänderter Stil erschien als Hinweisleiste, ging der nächsten Nachricht voran (Transkript) und steht unter „Seit dem Start“ neben dem geladenen Thema. Eine geänderte Sperre startete den Agenten vor der nächsten Nachricht mit `--resume` neu, ohne Hinweis, und `git commit` war gesperrt. Zwei Änderungen und „Rückgängig“ stellten den Stand vor der ersten her, die Leiste verschwand. Befund für die Fix-Runde: Die Hinweisleiste endet mit doppeltem Punkt und nennt die ganzen Sätze statt „Regel → Wert“ wie im Mock.

Zweiter Probelauf nach der Fix-Runde (zwei Haiku-Züge): Die Hinweisleiste zeigte „Kommunikationsstil → kompakt. Geht als Hinweis …“ mit einem Punkt, mit der Sprache dazu beide Paare in Regelreihenfolge, auch wenn die Sprache zuerst geändert war, und mit „Committen → aus“ „Der Agent startet mit deiner nächsten Nachricht neu …“; die nächste Nachricht startete ihn mit `--resume` und den neuen Regeln, ohne Hinweis, und die Leiste verschwand.

## Grenzen und offene Punkte

- Der Titel des Teils „Agententyp“ im Systemprompt ist „Agententyp“, ohne den Namen: `common_args` kennt nur den Text (`SpawnOptions.agent_prompt`).
- Das Angebot im Kern gilt je Betriebsart, nicht je Rolle (siehe Entscheidung); der Aufruf von `verwalter_anleitung` filtert genauer.
- Der Test über `registered()` ist eine zweite Liste neben `tool_sets()` (siehe „Test zwischen Werkzeugen und Texten“); eine Prüfung gegen den Quelltext fängt das Vergessen ab.
