# 083 — OpenAI-kompatible Endpunkte

**Status:** in Umsetzung (Taiga 200, Version 0.81.0; Lanes `endpunkte` (Task 202), `anbieter` (203), `grenzen` (204), `ep-stationen` (205)) · **Datum:** 2026-11-30 · Migrationen: 43 (`endpunkte`), 45 (`anbieter`), 47 (`ep-stationen`; vorläufige Nummern, verbindlich ist die nächste freie bei der Station „PR“)

Entwurf: [`docs/design/2026-11-30_openai-endpunkte/`](../design/2026-11-30_openai-endpunkte/README.md).

## Kontext

Der eigene Agent (Betriebsart Autark) und Claude Code gegen LM Studio sprechen heute nur mit LM Studio (`lmstudio::find`). vLLM und Ollama scheitern daran. Die Story verlangt Endpunkte als eigene Einstellung: Server, die `/v1/chat/completions` sprechen, mit ihren Modellen, auf denen Sessions und einzelne Stationen laufen können.

## Entscheidungen der Story (Nutzer, 2026-11-21)

1. **Server:** vor allem vLLM und Ollama. `/v1/chat/completions` genügt, die Responses API ist nicht nötig.
2. **Schlüssel:** kommt aus einer Umgebungsvariable. Braucht der Server keinen, darf die Variable leer oder nicht gesetzt sein.
3. **Betriebsarten:** Autark und Claude Code + LM Studio dürfen in den Endpunkten aufgehen.
4. **Kein Zwang:** „Claude plant, Endpunkte setzen um“ ist nur ein möglicher Ablauf; womit eine Station läuft, stellt man in der Umsetzungsansicht ein.
5. **Mehrere Stationen auf einmal:** Der Anbieter lässt sich für mehrere wartende Stationen zugleich umstellen.
6. **Mit Claude wiederholen:** Eine gescheiterte Endpunkt-Station lässt sich mit Claude wiederholen.
7. **Session-Werkzeuge:** Endpunkt-Sessions bekommen sie, sofern ihr Modell Werkzeuge aufrufen kann.
8. **Grenze je Anbieter:** Jeder Endpunkt und auch Claude hat eine eigene Grenze für gleichzeitige Agenten (Arbeitsspeicher und Kontingent).
9. **Kein Probelauf gegen echte Server:** Tests laufen gegen einen Ersatz-Server; der Nutzer testet nach dem Merge.

## Entscheidungen des Plans

- **A1** Endpunkt als Zusatz je Session: Die Betriebsart bleibt app-weit, aber nur noch Claude oder Codex. Eine Session mit Endpunkt läuft auf dem eigenen Agenten.
- **A2** Umzug: Steht die Betriebsart auf Autark oder Claude + LM Studio, legt der Start den Endpunkt „LM Studio“ an und setzt ihn als Standard.
- **A3** Hilfsaufrufe (TL;DR, Retro, Einordnung, Commit-Text) und Kontingent folgen der Betriebsart.
- **A4** Nebenfragen bleiben für Endpunkt-Sessions abgelehnt.
- **A5** Löschen eines Endpunkts ist erlaubt; wer ihn nennt, scheitert beim nächsten Start mit einem Satz, ohne stillen Rückfall auf Claude. In dieser Lane gibt es noch keine Verwender, das Löschen prüft nichts.
- **A6** Modellname in Werkzeugen: `"<Endpunktname>/<Modell>"`, getrennt am ersten `/`; Endpunktnamen enthalten kein `/` und gelten ohne Beachtung der Schreibweise als gleich.
- **A7** „Anbieter umstellen …“ im Kopf der Umsetzung, Dialog mit Umfang (ganze Umsetzung oder eine Lane).
- **A8** Werkzeug-Fähigkeit: Ollama meldet sie in `capabilities`; bei vLLM, LM Studio und anderen setzt der Nutzer sie, Standard „ja“. Ein Modell ohne Werkzeuge bleibt sichtbar, wird später nicht angeboten.
- **A9** Kontextfenster: Pflicht je gewähltem Modell (ganzzahlig, > 0), Quelle je Art siehe unten; Warnschwelle 32 768 Tokens.
- **A10** Sobald der Client offene Aufrufe hält, fällt `requires_claude` auch für die Werkzeuge der Agententypen und Prompt-Vorlagen.
- **A11** Ist das Kontingent eines Anbieters knapp, hält der Verwalter nur dessen Stationen an.
- **A13** Die Anbieter-Marke erscheint nur, wenn mindestens ein Endpunkt angelegt ist.
- **A14** Zeichen und Farben: ✳ Claude Akzent, ◯ Endpunkt Türkis, ◎ Codex Violett.

## Vertrag V-E

Wörtlich aus dem Brief; diese Lane liefert den Teil „Endpunkte“.

```
// src-tauri/src/endpoints/model.rs (ts-rs, camelCase)
enum EndpointKind { Vllm, Ollama, LmStudio, Other }        // "vllm" | "ollama" | "lmStudio" | "other"
struct EndpointModel { id: String, contextWindow: u32, hasVision: bool, hasTools: bool }
struct Endpoint {
  id: String,                    // UUID
  name: String,                  // getrimmt, 1–40, ohne "/", eindeutig ohne Beachtung der Schreibweise
  kind: EndpointKind,
  baseUrl: String,               // http(s)://…, ohne "/v1", ohne "/" am Ende
  keyVariable: Option<String>,   // Name einer Umgebungsvariable, [A-Za-z_][A-Za-z0-9_]*, nie der Wert
  maxAgents: Option<u32>,        // None = unbegrenzt, sonst >= 1
  models: Vec<EndpointModel>,    // die ausgewählten, 0–50
}
struct EndpointInput = Endpoint ohne id
struct QueriedModel { id: String, contextWindow: Option<u32>, hasVision: Option<bool>, hasTools: Option<bool>, warning: Option<String> }
struct ModelQuery { models: Vec<QueriedModel>, error: Option<String> }   // error: Satz mit Adresse und Statuscode
struct EndpointChoice { endpointId: String, model: String }

Befehle: endpoint_list() -> Vec<Endpoint>
         endpoint_create(input: EndpointInput) -> Endpoint
         endpoint_update(id, input: EndpointInput) -> Endpoint
         endpoint_delete(id)
         endpoint_query_models(kind, baseUrl, keyVariable) -> ModelQuery   // ohne zu speichern, Zeitlimit 5 s
         (alle Klasse LocalOnly in remote/access.rs, wie agent_types)
Ereignis: endpoints://changed (ganze Liste)
Einstellungen: Settings.defaultEndpoint: Option<EndpointChoice>; OperatingMode nur noch Claude | Codex
               Settings.maxAgents (alle, Arbeitsspeicher, wie bisher), maxAgentsClaude, maxAgentsCodex: Option<u32>
               (None = unbegrenzt; Umzug: maxAgentsClaude = bisheriger maxAgents)
Session: Session.endpoint / SessionSummary.endpoint: Option<EndpointChoice>  (Spalten endpoint_id, endpoint_model; beide oder keine)
Station: StationSettings.endpoint / StationView.endpoint: Option<EndpointChoice>; model und endpoint schließen sich aus
Agententyp: AgentType.endpoint: Option<EndpointChoice>; model und endpoint schließen sich aus, effort nur mit model
Werkzeuge: "model" in implementation_create, implementation_set_phases, implementation_edit (lanes und change.model)
           nimmt ModelId oder "<Endpunktname>/<Modell>"; unbekannt → Fehler mit Feld und bekannten Werten
           implementation_agent_types liefert zusätzlich endpointModels: ["<Endpunktname>/<Modell>", …]
Eigener Agent: Umgebung VERWALTER_AGENT_API_KEY (nur gesetzt, wenn die Variable des Endpunkts nicht leer ist);
               llm.rs sendet dann "Authorization: Bearer <Wert>", sonst keinen Kopf
Anbieter einer Session (eine Abfrage im Kern): Registry::provider_of(session) -> Provider { Claude, Codex, Endpoint(EndpointChoice) }
               Claude nur ohne endpoint und bei Betriebsart Claude. Alle Zweige, die heute nach operating_mode für eine
               bestimmte Session entscheiden, fragen provider_of.
Fernsteuerung: HostProfile.endpointModels: ["<Endpunktname>/<Modell>", …] statt localModels; keine Adressen, keine Schlüsselnamen
```

## Endpunkte und Modellabfrage

*Lane `endpunkte`, Task 202.*

- **Speicher:** Tabelle `endpoints` (Migration 43), eine Zeile je Endpunkt, `position` für die Reihenfolge der Anlage, die Modelle als JSON-Text, `key_variable` als Name. Anlegen und Ändern prüfen in derselben Transaktion, in der sie schreiben (`db/endpoints.rs`), wie bei den Agententypen. Anders als dort gibt der Vertrag `Endpoint` zurück, nicht ein `…Saved` mit Meldungen: Eine verletzte Regel ist `CommandError::Endpoint(<Satz>)`, gespeichert ist dann nichts. Die Oberfläche zeigt den Satz im Fuß des Dialogs.
- **Regeln (`endpoints/validate.rs`):** Name getrimmt, 1 bis 40 Zeichen, ohne „/“, ohne Beachtung der Schreibweise eindeutig (nicht gegen sich selbst). Adresse beginnt mit `http://` oder `https://` und nennt einen Rechner; der Core entfernt „/“ am Ende und ein angehängtes „/v1“ (der Verwalter hängt seine Pfade selbst an), statt abzulehnen. Schlüsselvariable: ein Name (`[A-Za-z_][A-Za-z0-9_]*`), leer oder nur Leerraum heißt keine; etwas anderes (etwa ein eingefügter Schlüssel) wird mit einem Satz abgelehnt, ohne ihn zu wiederholen. `maxAgents` leer oder ≥ 1; 0 bis 50 Modelle, je mit Kennung, Fenster > 0, ohne doppelte Kennung. Der Vertrag erlaubt 0 Modelle; der Entwurf nennt „mindestens ein Modell“. Der Vertrag gilt: Ein Endpunkt ohne Modelle ist speicherbar, bietet aber nichts an.
- **Löschen (A5):** ohne Prüfung auf Verwender; es gibt in dieser Lane keine. `anbieter` ergänzt, was mit Verwendern geschieht (Start scheitert mit einem Satz).
- **Abfrage (`endpoints/query.rs`, `endpoint_query_models`):** ein blockierender Aufruf im Hintergrund-Thread, Zeitlimit 5 s für die ganze Abfrage (nicht je Anfrage; jede Anfrage bekommt den Rest). HTTP-Client wie `standalone/llm.rs` (`ureq`), keine neue Abhängigkeit. Ein Fehler ist keine Ausnahme, sondern `ModelQuery.error` mit leerer Liste.
  - **vLLM:** `GET /v1/models`; Fenster aus `max_model_len`. Bilder und Werkzeuge meldet vLLM nicht (`null`: der Nutzer setzt sie, Standard Werkzeuge „ja“, Bilder „nein“; sie hängen am Serverstart, etwa `--enable-auto-tool-choice`).
  - **Ollama:** Kennungen aus `GET /v1/models`; Fenster `context_length` aus `GET /api/ps`, wenn das Modell geladen ist, sonst `num_ctx` aus `parameters` von `POST /api/show`, sonst leer mit der Warnung „Kontextfenster unbekannt, Ollama nutzt dann seinen Standard (4k unter 24 GiB).“. Bilder und Werkzeuge aus `capabilities` (`vision`, `tools`) von `/api/show`; die Häkchen sind dann gesperrt. Ein Modell, dessen `capabilities` kein `completion` enthält (Einbettungsmodell), fällt weg. Antwortet `/api/ps` oder `/api/show` nicht (ältere Version), gilt das Modell als nicht geladen oder ohne Angabe, die Abfrage scheitert deshalb nicht. Ist aber die Frist von 5 s während der Fragen an `/api/show` um, endet die Abfrage wie jede Zeitüberschreitung mit „<Adresse>/api/show nicht erreichbar: Zeitlimit von 5 s überschritten“, statt die übrigen Modelle ohne Angaben zu listen.
  - **LM Studio:** `GET /api/v0/models` (wie `lmstudio::list`, die in dieser Lane unverändert in Gebrauch bleibt; `anbieter` löst sie ab); Fenster `loaded_context_length`, sonst `max_context_length`; Art `vlm` heißt Bilder; Art `embeddings` fällt weg; geladene Modelle zuerst. Werkzeuge meldet LM Studio nicht (der Nutzer setzt sie).
  - **Anderer Server:** nur die Kennungen aus `/v1/models`; Fenster trägt der Nutzer ein.
- **Warnungen (`QueriedModel.warning`):** Fenster unbekannt (je Art ein Satz); Fenster unter 32 768 Tokens; ein Modell, das keine Werkzeuge meldet (Hinweis „wird für Sessions nicht angeboten“). Mehrere Sätze stehen hintereinander in einem Feld; Zahlen stehen mit Tausendertrenner („8 192 unter 32 768“). Die Spalte „Hinweis“ im Dialog baut dieselben Sätze aus der Zeile, wie sie gerade steht, nicht aus `warning` (`modelRows.ts`, `hintOf`): Ein eingetragenes Fenster ersetzt „Kontextfenster unbekannt …“, ein Fenster unter 32 768 nennt seinen Satz auch nach dem Wiederöffnen eines gespeicherten Endpunkts, und der Hinweis zu A8 steht einmal an jeder Zeile ohne Werkzeuge, ob gespeichert, abgefragt oder von Hand abgewählt. Eine neue Abfrage wählt nichts ab (`mergeQuery`): Ein gewähltes Modell bleibt gewählt, auch wenn der Server keine Werkzeuge meldet; neu gemeldete Modelle sind nicht vorgewählt.
- **Schwelle 32 768 (A9, gemessen):** Der eigene Agent braucht allein für Systemprompt und Werkzeugdefinitionen rund 2 100 Tokens: `standalone::prompt::system_prompt` ohne Anweisungsdateien und Skills (457 Tokens, `base_tokens()`) plus die JSON-Definitionen von `standalone::tools::definitions()` (1 626 Tokens), beide mit der Schätzung des Projekts (Zeichen / 4, `estimated_tokens`); Summe 2 083. Der Test `the_overhead_of_the_own_agent_stays_within_the_stated_value` misst das bei jedem Lauf und wird rot, wenn die Messung `AGENT_OVERHEAD_TOKENS` (2 500) übersteigt; die Warnung nennt diesen Wert. Anweisungsdateien (`AGENTS.md` u. a.), die Liste der Skills, MCP-Werkzeuge des Verwalters und der Verlauf kommen dazu und sind je Projekt verschieden; bei einem Fenster von 8 192 bleibt nach dem Gerüst und einer üblichen `AGENTS.md` kaum Platz für Arbeit, deshalb die Schwelle bei 32 768 und nicht nahe am Gerüst. Die Schwelle ist eine Warnung, kein Verbot.
- **Schlüssel (V9):** Gespeichert wird nur der Name. `endpoint_query_models` liest den Wert im Prozess (`std::env::var`); nicht gesetzt, leer oder nur Leerraum heißt kein Kopf, sonst `Authorization: Bearer <Wert>`. Der Wert steht nie in Datenbank, Oberfläche, Protokoll, Fehlersatz oder Ereignis (Test: Ein Kindprozess des Testprogramms bekommt die Variable gesetzt, fragt über `query_models` wie der Befehl und speichert die abgefragten Modelle über `create`; danach sind Datei und WAL der Datenbank nach dem Wert durchsucht. Kein Test ruft `set_var`; Fehlersatz bei falschem Schlüssel nennt weder den gesendeten noch den erwarteten Wert). Ein Satz zu 401/403 sagt, ob ein Schlüssel gesendet wurde („lehnt den Schlüssel ab (401)“) oder fehlt („verlangt einen Schlüssel (401)“). Eine neu gesetzte Variable gilt erst nach einem Neustart der App, weil der Prozess seine Umgebung beim Start erbt; der Infotext sagt es. Ob die Variable gesetzt ist, zeigt die Oberfläche nicht (ein eigener Befehl gehört nicht zum Vertrag).
- **Fehlersätze:** nennen die Adresse der Anfrage und, wo es einen gibt, den Statuscode: „<Adresse> nicht erreichbar: …“, „<Adresse> lehnt den Schlüssel ab (401)“, „<Adresse> verlangt einen Schlüssel (401)“, „<Adresse> antwortet mit Status 404“, „<Adresse> Antwort unlesbar“.
- **Ereignis:** `endpoints://changed` mit der ganzen Liste nach jedem Anlegen, Ändern und Löschen. Klasse der fünf Befehle: `LocalOnly` (`remote/access.rs`).
- **Ersatz-Server (Entscheidung 9):** `endpoints/fake_server.rs` (nur Tests, `pub(crate)`, damit Tests anderer Module ihn als `crate::endpoints::fake_server` nutzen): `std::net::TcpListener`, keine Abhängigkeit. Antwortet in der Form, die die Dokumentation von vLLM (`/v1/models` mit `max_model_len`), Ollama (`/v1/models`, `/api/ps`, `/api/show`) und LM Studio (`/api/v0/models`) beschreibt, zeichnet Methode, Pfad und Köpfe jeder Anfrage auf (`FakeServer::requests`) und verlangt auf Wunsch einen Schlüssel (`start_with_key`). Die Lanes `anbieter`, `grenzen` und `ep-stationen` erweitern ihn um `/v1/chat/completions`, indem sie `FakeServer::start` einen Handler geben, der diesen Pfad zusätzlich beantwortet.
- **Oberfläche:** Abschnitt „Endpunkte“ in der Kategorie Agent (Katalog-Id `endpoints`): Liste mit Name, Art, Adresse, Schlüsselvariable, Grenze und Zahl der Modelle; Dialog mit Feldern, „Modelle abfragen“, Tabelle der Modelle (Auswahl, Kontextfenster als Feld, Bilder, Werkzeuge, Hinweis). Abweichungen vom Entwurf: keine Anzeige „gesetzt“ am Schlüssel (siehe oben), kein „● erreichbar“ in der Liste (keine Abfrage im Hintergrund), Speichern auch ohne gewähltes Modell (Vertrag), keine Anzeige des Alters der Abfrage. Liste, Dialog und Löschdialog leihen die Klassen der Agententypen und machen sie mit eigenen Zusatzklassen flach (Liste als Zeilen mit Haarlinien, Felder eckig, Knöpfe `--radius-flat`, Häkchen im Akzent); das CSS der Agententypen bleibt unverändert.

## Anbieter je Session

*Lane `anbieter`, Task 203. Migration 45.*

- **Anbieter (A1):** Eine Session trägt `endpoint: Option<EndpointChoice>` (Spalten `sessions.endpoint_id`, `sessions.endpoint_model`, beide oder keine, als `CHECK` in Migration 45; kein Fremdschlüssel, siehe A5). Die eine Abfrage im Kern ist `SessionRegistry::provider_of(session)` mit der Regel `Provider::of(Betriebsart, endpoint)` (`endpoints/mod.rs`): mit Endpunkt `Provider::Endpoint`, gleich welche Betriebsart gilt; ohne Endpunkt `Claude` oder `Codex` nach der Betriebsart. `OperatingMode` kennt nur noch `Claude` und `Codex`. Eine neue Session übernimmt `Settings.defaultEndpoint` (`create_fresh_in`, auch für Stationen); „Neues Vorhaben“ schickt die Wahl als `endpoint` an `project_create`. Der Sprint-Master bleibt Claude (`sprint_create` verlangt die Betriebsart Claude, ADR 084).
- **Umgestellte Zweige:** Wo der Kern für eine bestimmte Session nach der Betriebsart entschied, fragt er den Anbieter: Prozessstart (`start_process` startet bei einem Endpunkt den eigenen Agenten mit `--model <Modell>`, Adresse, Fenster und Bildern in der Umgebung), Neustart, `set_model` (nur Claude), `set_codex_model` und `set_effort` (nur Codex), `is_claude_process`, Nachrichten als Referenz (`readable`, `station_agent_text`: nur Claude, sonst der volle Text), „Plane Vorhaben“ (Claude und Endpunkt, nicht Codex), Nebenfragen (nur Claude, A4), Compact (`compact::Facts.endpoint`, `may_apply`: nur Claude ohne Endpunkt), Warmhalten (`warm::Facts.endpoint`: nur Claude ohne Endpunkt), mitgelieferte Befehle im `/`-Menü (nur Claude) und der Start einer Station (`start_plan` mit dem Anbieter der neuen Session: Werte des Typs nur auf Claude, V12). App-weit nach der Betriebsart bleiben Hilfsaufrufe (`print.rs`: TL;DR, Retro, Commit-Text), Kontingent, Konto und Aktualisierung der Kommandozeile (A3). `print.rs` kennt deshalb keinen eigenen Agenten mehr.
- **Wechsel (V4):** `session_set_endpoint(sessionId, endpoint)` (Klasse wie `session_set_model`). Vor dem ersten Start ist jeder Wechsel erlaubt, danach nur zwischen Modellen desselben Endpunkts (`endpoint_change_allowed`); der laufende Agent startet beim nächsten Zug mit dem neuen Modell neu, wie bei einem neuen Repository. Ein Wechsel zwischen Claude, Codex und Endpunkt mitten in einer Session ist ein Satz, kein stiller Wechsel.
- **Start (V8, A5):** Vor jedem Prozessstart prüft `local::resolve` den Endpunkt: gelöscht, Modell nicht mehr ausgewählt, Modell ohne Werkzeuge (A8), nicht erreichbar, Schlüssel abgelehnt oder Modell nicht mehr unter `/v1/models` → `CommandError::Endpoint` mit einem Satz, der Endpunkt, Adresse und Statuscode nennt; kein Rückfall auf Claude. „Neues Vorhaben“ prüft vor Workspace und Datenbankzeilen, es bleibt nichts zurück. Eine Session im Status „Neu“ bleibt, wie sie war, und das Senden scheitert mit dem Satz. Löscht `endpoint_delete` den Standard-Endpunkt, leert dieselbe Transaktion `default_endpoint` (neue Sessions folgen dann der Betriebsart, ein anderer Standard bleibt); es gibt kein Ereignis der Einstellungen, die Oberfläche lädt sie nach `endpoints://changed` neu, sobald ihr Standard-Endpunkt in der Liste fehlt.
- **Schlüssel (V9):** Gespeichert ist nur der Name der Variable. Beim Start liest der Verwalter ihren Wert aus seiner Umgebung und gibt ihn dem eigenen Agenten als `VERWALTER_AGENT_API_KEY`, nur wenn er nicht leer ist; sonst entfernt er die Variable, damit kein geerbter Wert hinausgeht. `standalone/llm.rs` sendet dann `Authorization: Bearer <Wert>`, sonst keinen Kopf. Der Wert steht nie auf der Kommandozeile, in Datenbank, Protokoll, Transkript, Fehlersatz oder Host-Profil.
- **Umzug (A2):** `endpoints::migrate::run` beim Start vor dem Laden der Sessions, einmal (Schlüssel `endpoint_migration` in `settings`). Stand die Betriebsart auf `standalone` oder `claudeCodeLocal`, entsteht der Endpunkt „LM Studio“ (Art `lmStudio`, Adresse aus `VERWALTER_LMSTUDIO_URL` oder `http://localhost:1234`, ohne Schlüssel) mit dem bisherigen `local_model`, Fenster und Bildern aus `/api/v0/models` von LM Studio; antwortet LM Studio nicht oder kennt das Modell nicht, gilt 32 768 Tokens und beim Start steht eine Warnung im Protokoll. Einen eigenen Hinweis in der Oberfläche gibt es dafür nicht: Das Ersatzfenster steht sichtbar unter Einstellungen → Endpunkte, „Modelle abfragen“ korrigiert es. Er wird Standard-Endpunkt und bei allen vorhandenen Sessions eingetragen; die Betriebsart wird `claude`. Ohne gewähltes lokales Modell entsteht der Endpunkt ohne Modell, und nichts wird eingetragen. Solche Sessions laufen danach nach der Betriebsart Claude (in 0.80.0 war Autark ohne lokales Modell ohnehin nicht lauffähig). Ein schon vorhandener Endpunkt „LM Studio“ (abgebrochener Umzug) wird weiterverwendet. Das Modul `lmstudio`, der Befehl `settings_local_models` und `Settings.localModel` entfallen.
- **Hinweis zur Version:** Eine Installation mit Claude Code + LM Studio läuft nach dem Update auf dem eigenen Agenten des Verwalters statt auf der Claude-Kommandozeile, gegen denselben LM-Studio-Server und dasselbe Modell. Autark läuft weiter wie bisher, jetzt als Endpunkt „LM Studio“.
- **Einstiegszeilen (A6):** `handoff.rs` liest neben `Modell <Claude-Modell>` auch `Modell <Endpunktname>/<Modell>` und gibt es als `HandoffLine.endpointModel` weiter, wie geschrieben. Die Oberfläche löst es gegen die angebotenen Modelle auf (Name ohne Beachtung der Schreibweise, getrennt am ersten „/“).
- **Fernsteuerung:** `HostProfile.endpointModels` (die angebotenen Modelle als `<Endpunktname>/<Modell>`) ersetzt `localModels`; keine Adressen, keine Namen von Schlüsselvariablen. `PROTOCOL` steht schon auf 6 ([ADR 059](059-remote-sessions.md), Nachtrag).
- **Oberfläche (A13, A14):** Die Anbieter-Marke (✳ Claude im Akzent, ◯ Endpunkt in Türkis, ◎ Codex in Violett) erscheint nur, wenn mindestens ein Endpunkt angelegt ist; ohne Endpunkt sieht alles aus wie vorher. Die Modellmenüs von „Neues Vorhaben“, der Eingabeleiste und der Einstellungen („Standard-Endpunkt“) bieten die ausgewählten Modelle mit Werkzeugen an (A8); die Eingabeleiste einer gestarteten Session nur die Modelle ihres Endpunkts. Stationskarte, Neue Lane, Plan-Änderung und Agententyp folgen mit `ep-stationen`.
- **Ersatz-Server:** `fake_server::chat_completions` beantwortet `POST /v1/chat/completions` mit Streaming nach der OpenAI-Dokumentation (`chat.completion.chunk`, `delta.tool_calls` in Teilen, `finish_reason`, `usage` mit leerer `choices`, `[DONE]`); `FakeServer::chat_models` nennt das Feld `model` jeder Anfrage. Der Test `an_endpoint_session_sends_its_model_to_the_server_while_a_claude_session_beside_it_stays_on_claude` baut die Kommandozeilen beider Sessions desselben Vorhabens und fragt mit den Werten des eigenen Agenten den Ersatz-Server.
- **Grenzen der Lane:** Endpunkt-Sessions bekommen den MCP-Zugang wie bisher Autark (Schlüssel in der Konfigurationsdatei, ohne Session-Werkzeuge); V7b, A10, A11 und die Grenze je Anbieter folgen mit `grenzen`.

## Grenzen und Session-Werkzeuge

*Lane `grenzen` (Taiga 200, V7b, V7c, A10, A11).*

- **Frist des Clients (V7b):** Ein offener `tools/call` des eigenen Agenten (`standalone/mcp/client.rs`) läuft so lange, wie Fortschritt kommt: Die Frist von 300 s (`CALL_TIMEOUT`) gilt ab der letzten Zeile des Servers, jede SSE-Zeile (auch `notifications/progress` und Kommentare) und jede Zeile eines stdio-Servers setzt sie neu. Bei Streamable HTTP gibt es für einen Aufruf keine Frist für das Ganze mehr (`ureq` ohne `timeout_global`), nur die der Stille; eine andere Anfrage (`initialize`, `tools/list`) behält ihre. Bricht der Benutzer ab, schickt der Client `notifications/cancelled` mit der `requestId` des Aufrufs (HTTP in eigenem Thread, damit Esc nicht wartet). Der Aufruf ohne Fortschritt endet nach der Frist mit „Keine Antwort auf tools/call nach 300 s“; sein Lese-Thread endet mit dem Strom.
- **Session-Werkzeuge auf Endpunkten:** `session_tools` am `Caller` gilt für jeden Anbieter mit MCP-Zugang, also Claude und Endpunkte, nicht Codex (ADR 046). Der Schlüssel liegt wie bei Claude nur in der Umgebung (`VERWALTER_MCP_TOKEN`, die Konfigurationsdatei verweist mit `${…}` darauf, der eigene Agent löst es auf), der Systemprompt nennt die Werkzeuge (`session_tools_prompt`). Kasten, Selbstfreigabe und Kettenbremse gelten damit auch für Endpunkt-Sessions. Nachrichten als Referenz (`readable`, ADR 072) gelten für Claude und Endpunkte, Codex bekommt weiter den ganzen Text.
- **A10:** `requires_claude` heißt weiter so, bedeutet aber „Session-Werkzeuge vorhanden“: Die Werkzeuge der Agententypen und der Prompt-Vorlagen sehen Claude- und Endpunkt-Sessions, Codex nicht.
- **Grenzen (V7c):** `Settings.maxAgents` gilt für alle zusammen (Arbeitsspeicher), daneben `maxAgentsClaude` und `maxAgentsCodex` (leer = unbegrenzt, mindestens 1; Schlüssel `max_agents_claude`, `max_agents_codex`) und `Endpoint.maxAgents` je Endpunkt (die Grenze gilt je Endpunkt, nicht je Modell). Die Warteschlange (ADR 068, Nachtrag 2026-11-30) startet einen Wartenden erst, wenn die allgemeine Grenze und die seines Anbieters (`Provider::key`: `claude`, `codex` oder die Id des Endpunkts) einen Platz frei haben. Umzug: `settings::migrate_provider_limits` setzt beim ersten Start `max_agents_claude` auf den bisherigen `max_agents`, einmal, gemerkt am Schlüssel; ein Endpunkt hat die Grenze schon (`endpunkte`). Keine Migration der Datenbank, kein neues `PROTOCOL`: Die Belegung je Anbieter geht nicht an den Gast, `PROTOCOL` steht auf 6.
- **A11:** Der Halt bei knappem Kontingent hält nur Stationen des Anbieters, dessen Kontingent knapp ist (`ProviderGate::scarce`, heute `claude`). Eine Endpunkt-Station läuft weiter, auch in der Betriebsart Claude; welcher Anbieter eine wartende Station bekommt, sagt `new_session_provider` (Standard-Endpunkt, sonst die Betriebsart), bei einem Neustart die Session der Station.
- **Leiste (A13):** Der Befehl `agent_provider_slots` (LocalOnly) liefert je Anbieter Name, Art, Grenze und belegte Plätze; er liefert nichts, solange es keinen Endpunkt gibt, dann sieht die Leiste aus wie vorher (bis auf die zwei Felder der Grenzen in den Einstellungen). Claude und Codex stehen nur in der Zeile, wenn ihre Betriebsart gilt oder bei ihnen etwas läuft. Die Zeile „Plätze n von m (App)“ bleibt, die Belegung je Anbieter steht daneben („✳ Claude 2/4 · ◯ vLLM 1/1“, ein voller Anbieter in der Farbe „wartet“). Eine geänderte Grenze am Endpunkt löst einen Durchgang und `agent_queue://changed` aus.
- **Prüfung:** `cargo test --manifest-path src-tauri/Cargo.toml --lib -- implementation::tests::providers standalone::mcp::client mcp_access::tests settings::tests sessions::registry::tests::the_provider` und `pnpm selftest` (`queueTexts.selftest.ts`).

## Stationen

*Lane `ep-stationen`.*
