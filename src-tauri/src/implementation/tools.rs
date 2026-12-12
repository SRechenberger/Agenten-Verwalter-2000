//! Werkzeuge der Umsetzung im MCP-Zugang (ADR 048): der Agent legt eine Umsetzung an, liest ihren
//! Lagebericht, beschreibt Lanes und schlägt Plan-Änderungen vor; der Planer liest die Agententypen
//! (ADR 060). Jeder Aufruf wirkt im Vorhaben der aufrufenden Session. Die Beschreibung von
//! `implementation_create` ist die einzige Quelle der Feldnamen (ADR 061, Werkzeuge); im Code heißen
//! Lanes weiter Phasen.
use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{Emitter, Manager};

use super::command;
use super::master::{self, Decider};
use super::model::{
    Handoff, ImplementationChangedEvent, ImplementationView, MAX_BRIEF_CHARS,
    MAX_CANCEL_REASON_CHARS, MAX_DESCRIPTION_CHARS, MAX_NAME_CHARS, MAX_NOTE_CHARS,
    MAX_PLAN_ID_CHARS, MAX_PROJECT_REPOSITORIES, MAX_PROMPT_CHARS, MAX_RETURN_CHARS, MAX_RETURNS,
    MAX_SOURCE_CHARS, MAX_TITLE_CHARS, PhaseInput, PhaseView, PlanEdit, StationAddition,
    StationPatch, StationView, StoredReport, check_length, refuse_max_parallel,
    refuse_user_options, station_label, stations_in, validate,
};
use super::{
    IMPLEMENTATION_CHANGED_EVENT, REPORTED_ANSWER, accept_station, changes, edit, release_station,
    return_station, start,
};
use crate::agent_types::model::AgentType;
use crate::endpoints::model::{Endpoint, EndpointChoice};
use crate::error::CommandError;
use crate::mcp_access::ProcessKind;
use crate::mcp_access::tools::{ToolCall, ToolResult, ToolSet, ToolSpec};
use crate::session_tools::tools::{MAX_SUBJECT_CHARS, check_subject};
use crate::sessions::registry::{RELEASE_STAYS_WITH_USER, SessionRegistry};

/// Legt die Umsetzung an; `plan::plan_prompt` nennt es beim Namen.
pub const CREATE: &str = "implementation_create";
const GET: &str = "implementation_get";
pub const SET_PHASES: &str = "implementation_set_phases";
/// Schlägt eine Plan-Änderung als Delta vor (ADR 061, Werkzeuge).
pub const EDIT: &str = "implementation_edit";
const DESCRIBE_PHASE: &str = "implementation_describe_phase";
const COMPLETE_STATION: &str = "implementation_complete_station";
/// Das einzige Werkzeug des Masters (ADR 070): annehmen, zurückgeben oder freigeben.
pub const REVIEW_STATION: &str = "implementation_review_station";
/// Fragt an, die Umsetzung abzubrechen (ADR 066); wirkt erst nach Bestätigen auf der Karte.
pub const CANCEL: &str = "implementation_cancel";
/// Liest die Agententypen für den Planer (ADR 060); `session_tools_prompt` nennt es beim Namen.
pub const AGENT_TYPES: &str = "implementation_agent_types";
/// Was eine Nebenfrage aufrufen darf: nur Lesendes.
const SIDE_READABLE: [&str; 2] = [GET, AGENT_TYPES];
const NO_REGISTRY: &str = "Der Verwalter startet noch";
const NOT_A_STATION: &str = "Diese Session ist keine Station.";
const SIDE_FORBIDDEN: &str = "Eine Nebenfrage darf die Umsetzung nur lesen.";
const MAX_RESULT_CHARS: usize = super::model::MAX_STATION_RESULT_CHARS;
/// Im laufenden Sprint startet die Umsetzung eines Kind-Masters ohne ▶ (ADR 084, F1).
const STARTED_IN_SPRINT: &str = " Im laufenden Sprint startet deine Umsetzung sofort, ohne ▶ des \
     Nutzers; ihre Stationen laufen an, sobald ein Platz frei ist.";

/// Die Antwort an den Sprint-Master: sein Plan wartet auf „▶ Sprint starten“ (B3).
const SPRINT_PLAN_WAITS: &str = " Der Plan des Sprints startet erst, wenn der Nutzer „▶ Sprint \
     starten“ drückt. autoStart und startsAutomatically gelten danach für die Folgestationen.";

pub struct ImplementationTools;

impl ToolSet for ImplementationTools {
    fn prefix(&self) -> &'static str {
        "implementation_"
    }

    /// Umsetzungen gibt es bei Claude und auf Endpunkten, nicht in Codex (ADR 092).
    fn requires_claude(&self) -> bool {
        true
    }

    fn tools(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec {
                name: CREATE,
                description: CREATE_DESCRIPTION,
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "minLength": 1, "maxLength": MAX_NAME_CHARS },
                        "source": {
                            "type": "string",
                            "maxLength": MAX_SOURCE_CHARS,
                            "description": "Woher der Plan stammt, z. B. Pfad des Plan-Ordners",
                        },
                        "phases": phases_schema(false),
                        "lanes": { "description": "Gleichwertiger Name für phases; nenne nur eines von beiden" },
                    },
                    "required": ["name"],
                    "additionalProperties": false,
                }),
            },
            ToolSpec {
                name: GET,
                description: "Liefert den Lagebericht der Umsetzung, die diese Session führt \
                              (sonst der ihrer Station oder Rückfrage, sonst der zuletzt geführten): Stand, Warteschlange (app-weit), \
                              Startstationen, was läuft, was fertig ist, was offen ist, und je \
                              Station ihre Lane, Stufe, Vorgänger und Nachfolger.",
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false,
                }),
            },
            ToolSpec {
                name: AGENT_TYPES,
                description: "Liest die Agententypen aus den Einstellungen: Name, Beschreibung, \
                              Stationsnamen, Modell, Denkaufwand und Skills, nie den Prompt-Text. \
                              Lies sie, bevor du einen Plan mit Stationen vorlegst, und empfiehl je \
                              Phase Stationen, Reihenfolge und Typ mit kurzer Begründung. Eine \
                              Station nennt ihren Typ im Feld `agent`; ohne das Feld gilt der Typ, \
                              der ihren Namen führt. Für eine einzelne Station weichen `model`, \
                              `effort`, `prompt` (Zusatztext zum Systemprompt) und `skill` vom Typ \
                              ab, etwa `effort: max` bei einem besonders kritischen Review; nutze \
                              das sparsam und begründe es im Plan. Ohne Typen ist die Liste leer.",
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false,
                }),
            },
            ToolSpec {
                name: SET_PHASES,
                description: "Schlägt die vollständige Liste der kommenden Phasen vor (alle \
                              Phasen ohne gestartete Station); der Benutzer übernimmt oder \
                              verwirft sie. Eine `id` an einer Station ist ein \
                              Alias nur für diesen Aufruf; die Kennung `<Lane>-<n>` vergibt der Verwalter. Eine Station einer kommenden Lane, die du mit ihrer Kennung nennst, behält sie. Eine Agenten-Station kann `folders` nennen (Ordner, die ihre Session beim Start zugewiesen bekommt, wie bei implementation_create). Die Antwort nennt je neue Station Alias und Kennung. Eine Station `by: \"message\"` mit `to` (`\"master\"` oder Kennung einer Station) und `text` (Mustache-Vorlage mit den Platzhaltern station, umsetzung, master, vorgaenger, ergebnis, notiz) stellt der Verwalter sofort zu, ohne Agent und ohne Platz.",
                input_schema: json!({
                    "type": "object",
                    "properties": { "phases": set_phases_schema() },
                    "required": ["phases"],
                    "additionalProperties": false,
                }),
            },
            ToolSpec {
                name: EDIT,
                description: "Schlägt eine Änderung am Plan dieser Umsetzung vor, als Delta statt \
                              der vollen Liste; sie wirkt erst, wenn der Benutzer sie auf der Karte \
                              „Plan ändern?“ übernimmt, und ersetzt einen offenen Vorschlag. \
                              `remove` entfernt nicht gestartete Stationen (ihre Nachfolger warten \
                              danach auf deren Vorgänger) und verwirft gescheiterte (Zustand Fehler \
                              ohne anstehenden Neustart): Sie bleiben mit Fehler und Ausgabe sichtbar, \
                              zählen nicht mehr, und keine Station darf danach auf sie warten. Ersetzt \
                              du eine gescheiterte Station, verwirf sie im selben Aufruf mit `remove`. \
                              `change` ändert nicht gestartete Stationen \
                              (nur die genannten Felder; ein neuer `brief` verwirft Ergänzungen der \
                              Vorgänger), `add` hängt Stationen an eine bestehende Lane, `lanes` \
                              legt neue Lanes an. \
                              Die Felder einer Station sind die von implementation_create, aber ohne \
                              `wave`; eine Station ohne `after` ist eine Startstation und startet \
                              sofort, auch neben der Station davor in ihrer Lane. Typ, Modell, Denkaufwand \
                              und Zusatztext änderst du nur, wenn der Benutzer es will. Gestartete \
                              und fertige Stationen bleiben, wie sie sind. Eine `id` an einer neuen \
                              Station ist ein Alias nur für diesen Aufruf; die Kennung `<Lane>-<n>` vergibt der Verwalter. Bestehende Stationen nennst du mit \
                              ihrer Kennung, etwa „C-5“. Eine Station `by: \"message\"` mit `to` (`\"master\"` oder Kennung einer Station) und `text` (Mustache-Vorlage mit den Platzhaltern station, umsetzung, master, vorgaenger, ergebnis, notiz) stellt der Verwalter sofort zu, ohne Agent und ohne Platz. \
                              `worktree` einer Agenten-Station (wie bei implementation_create) setzt \
                              auch `change`, und zwar ganz; ebenso `folders`: die Liste ersetzt die \
                              alte, eine leere Liste entfernt sie. Ein Worktree hat zu jeder Zeit höchstens \
                              einen Schreiber: Bringt die Änderung zwei Stationen mit `write` auf \
                              denselben Ordner ohne Ordnung über `after` zusammen, auch neben einer \
                              gestarteten, lehnt der Verwalter ab.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "lanes": phases_schema(true),
                        "add": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "lane": { "type": "string", "minLength": 1, "description": "Schlüssel der Lane, an deren Ende die Station kommt" },
                                },
                                "required": ["lane", "stage"],
                                "description": "Eine Station wie in implementation_create, dazu `lane`",
                            },
                        },
                        "change": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "id": { "type": "string", "minLength": 1, "description": "Kennung der Station, etwa „C-5“" },
                                    "stage": { "type": "string" },
                                    "brief": { "type": "string" },
                                    "after": { "type": "array", "items": { "type": "string" } },
                                    "priority": { "type": "integer" },
                                    "agent": { "type": "string" },
                                    "model": { "type": "string" },
                                    "effort": { "type": "string" },
                                    "prompt": { "type": "string", "maxLength": MAX_PROMPT_CHARS, "description": "Leer: kein Zusatztext" },
                                    "skill": { "type": "string" },
                                    "command": { "type": "array", "items": { "type": "string" }, "description": "Nur einer nicht gestarteten Befehls-Station: neue Schritte" },
                                    "cwd": { "type": "string", "description": "Nur einer nicht gestarteten Befehls-Station: neuer Ordner; leer: Ordner des Vorhabens" },
                                    "to": { "type": "string", "description": "Nur einer nicht gestarteten Station „Nachricht“: neuer Empfänger, \"master\" oder Kennung einer Station" },
                                    "text": { "type": "string", "maxLength": MAX_PROMPT_CHARS, "description": "Nur einer nicht gestarteten Station „Nachricht“: neue Vorlage (Platzhalter wie bei implementation_create)" },
                                    "worktree": worktree_schema(),
                                    "folders": folders_schema(),
                                },
                                "required": ["id"],
                                "additionalProperties": false,
                            },
                        },
                        "remove": { "type": "array", "items": { "type": "string" }, "description": "Kennungen der Stationen, etwa „C-5“: nicht gestartete entfernt der Verwalter, gescheiterte verwirft er" },
                    },
                    "additionalProperties": false,
                }),
            },
            ToolSpec {
                name: DESCRIBE_PHASE,
                description: "Ändert Titel und/oder Beschreibung einer Lane der Umsetzung, auch \
                              einer fertigen; `key` ist ihr Schlüssel.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "key": { "type": "string", "minLength": 1 },
                        "title": { "type": "string", "minLength": 1, "maxLength": MAX_TITLE_CHARS },
                        "description": { "type": "string", "maxLength": MAX_DESCRIPTION_CHARS },
                    },
                    "required": ["key"],
                    "additionalProperties": false,
                }),
            },
            ToolSpec {
                name: COMPLETE_STATION,
                description: "Meldet die Station dieser Session an ihren Master (als Master eines \
                              Vorhabens, das eine Sprint-Station angelegt hat: die Sprint-Station an \
                              den Sprint-Master): `result` ist der \
                              Betreff in einer Zeile, `note` der Bericht an den Master; `fix_needed` \
                              bei einem Review, das eine Fix-Runde braucht. Die Meldung ist keine \
                              Fertigmeldung: Der Master nimmt sie an oder gibt sie zurück, sobald \
                              dein Zug beendet ist; eine zweite Meldung vor seiner Entscheidung \
                              ersetzt die erste. Was ein wartender Nachfolger zusätzlich wissen muss, \
                              gibst du als `handoff` mit: `note` ergänzt den Auftrag jedes wartenden \
                              Nachfolgers (mit `fix_needed` den der Fix-Runde); `replace` ändert den \
                              Auftrag eines Nachfolgers statt ihn zu ergänzen, nur wo die Station es \
                              erlaubt; beides wirkt mit der Annahme. Lehnt ein Nachfolger ab, ist nichts \
                              gemeldet und der Fehler nennt das Feld; melde dann ohne `handoff`. Dem \
                              Nachfolger selbst schreibst du nicht.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "result": { "type": "string", "minLength": 1, "maxLength": MAX_RESULT_CHARS },
                        "note": { "type": "string", "minLength": 1, "maxLength": MAX_NOTE_CHARS, "description": "Bericht an den Master: was getan ist, was offen ist, worauf er achten soll" },
                        "fix_needed": { "type": "boolean" },
                        "vars": { "type": "object", "maxProperties": 20, "additionalProperties": { "type": "string", "minLength": 1, "maxLength": 500 }, "description": "Werte für die Befehls-Stationen unter deinen direkten Nachfolgern, z. B. {\"pr\": \"88\"}: Name a bis z, 0 bis 9, _ (höchstens 32 Zeichen), Wert eine Zeile; eine neue Meldung ersetzt sie" },
                        "handoff": {
                            "type": "object",
                            "properties": {
                                "note": { "type": "string", "minLength": 1, "maxLength": MAX_BRIEF_CHARS, "description": "Übergabenotiz; ergänzt den Auftrag jedes wartenden Nachfolgers" },
                                "replace": {
                                    "type": "array",
                                    "items": {
                                        "type": "object",
                                        "properties": {
                                            "id": { "type": "string", "minLength": 1, "description": "Kennung eines wartenden Nachfolgers" },
                                            "text": { "type": "string", "minLength": 1, "maxLength": MAX_BRIEF_CHARS, "description": "Neuer Auftrag dieses Nachfolgers" },
                                        },
                                        "required": ["id", "text"],
                                        "additionalProperties": false,
                                    },
                                },
                            },
                            "additionalProperties": false,
                        },
                    },
                    "required": ["result", "note"],
                    "additionalProperties": false,
                }),
            },
            ToolSpec {
                name: REVIEW_STATION,
                description: "Entscheidet als Master dieser Umsetzung über die Meldung einer \
                              Station, wenn der Verwalter dich weckt; nur der Master ruft es auf. \
                              `accept`: Die Station ist fertig; Fix-Runde, Übergabenotiz und die \
                              Nachfolger laufen wie bei der früheren Fertigmeldung, die Antwort nennt \
                              die gestarteten Nachfolger. Möglich erst, wenn der Zug der Station \
                              beendet ist; sonst weckt der Verwalter dich erneut. `return`: Die \
                              Meldung geht mit deiner `message` an die Station zurück, sie arbeitet \
                              weiter und meldet erneut; höchstens dreimal, danach entscheidet der \
                              Benutzer. `release`: Gibt eine Station „durch dich“ frei, die an der \
                              Reihe ist; sie bleibt beim Benutzer und trägt die Marke „vom Master \
                              freigegeben“.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "station_id": { "type": "string", "minLength": 1, "description": "Kennung der Station, etwa „C-5“, oder ihre `id`" },
                        "answer": { "type": "string", "enum": ["accept", "return", "release"] },
                        "subject": { "type": "string", "minLength": 1, "maxLength": MAX_SUBJECT_CHARS, "description": "Nur bei `return`, Pflicht: Betreff in einer Zeile, worum es geht" },
                        "message": { "type": "string", "minLength": 1, "maxLength": MAX_RETURN_CHARS, "description": "Nur bei `return`, Pflicht: was die Station ändern oder nachholen soll" },
                    },
                    "required": ["station_id", "answer"],
                    "additionalProperties": false,
                }),
            },
            ToolSpec {
                name: CANCEL,
                description: "Fragt beim Benutzer an, die Umsetzung dieser Session (die sie führt, \
                              sonst die ihrer Station oder Rückfrage, zuletzt die zuletzt \
                              geführte, auch eine fertige) abzubrechen und mit `delete` danach zu \
                              löschen. Wirkt nicht sofort: Der Benutzer bestätigt oder verwirft \
                              auf der Karte „Umsetzung abbrechen?“; bis dahin startet keine \
                              Station. Bestätigt er, stoppen die arbeitenden Stationen, auch diese \
                              Session, wenn sie eine ist. Sessions und Worktrees bleiben erhalten.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "reason": {
                            "type": "string",
                            "minLength": 1,
                            "maxLength": MAX_CANCEL_REASON_CHARS,
                            "description": "Warum abbrechen; der Benutzer liest es auf der Karte",
                        },
                        "delete": {
                            "type": "boolean",
                            "description": "true: nach dem Abbrechen löschen (Lanes, Stationen, Verlauf)",
                        },
                    },
                    "required": ["reason"],
                    "additionalProperties": false,
                }),
            },
        ]
    }

    /// Der Planer liest die Typen im Modus Plan, bevor er den Plan vorlegt (ADR 060).
    fn is_read_only(&self, name: &str) -> bool {
        name == AGENT_TYPES
    }

    fn call(&self, call: &ToolCall) -> ToolResult {
        // Vor der Registry: eine Nebenfrage darf nur lesen. Ihr Prozess hat dieselben Argumente wie der
        // Hauptprozess (ADR 044) und damit auch die Freigabe, nur der Schlüssel unterscheidet sie.
        if call.kind == ProcessKind::Side && !side_may_call(call.name) {
            return ToolResult::Err(SIDE_FORBIDDEN.to_owned());
        }
        let Some(registry) = call.app.try_state::<SessionRegistry>() else {
            return ToolResult::Err(NO_REGISTRY.to_owned());
        };
        let outcome = match call.name {
            CREATE => create(call, &registry),
            GET => get(call, &registry),
            AGENT_TYPES => registry
                .agent_types()
                .and_then(|types: Vec<AgentType>| {
                    registry.endpoint_list().map(|endpoints: Vec<Endpoint>| {
                        agent_types_answer_with(&types, Some(&endpoints))
                    })
                })
                .map_err(|error: CommandError| error.to_string()),
            DESCRIBE_PHASE => describe_phase(call, &registry),
            COMPLETE_STATION => complete_station(call, &registry),
            REVIEW_STATION => review_station(call, &registry),
            SET_PHASES => set_phases(call),
            EDIT => edit_plan(call),
            CANCEL => cancel(call, &registry),
            other => Err(format!("Unbekanntes Werkzeug: {other}")),
        };
        if matches!(call.name, CREATE | SET_PHASES | EDIT) && outcome.is_ok() {
            registry.note_plan_tool_succeeded(call.app, call.session_id);
        }
        outcome.unwrap_or_else(ToolResult::Err)
    }
}

pub(super) fn side_may_call(name: &str) -> bool {
    SIDE_READABLE.contains(&name)
}

/// Was der Planer von den Typen liest, als `structuredContent` und gleich als Text; nie den
/// Prompt-Text und nie die Dateien (V13). `model` und `effort` sind `null` bei „Standard“.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn agent_types_answer(types: &[AgentType]) -> ToolResult {
    agent_types_answer_with(types, None)
}

/// Wie `agent_types_answer`; mit `endpoints` nennt sie zusätzlich `endpointModels`
/// (`<Endpunktname>/<Modell>`, ADR 083, V6) und bei einem Typ mit Endpunkt-Modell dessen `endpoint`.
pub(super) fn agent_types_answer_with(
    types: &[AgentType],
    endpoints: Option<&[Endpoint]>,
) -> ToolResult {
    let listed: Vec<Value> = types
        .iter()
        .map(|agent_type: &AgentType| {
            let mut listed = json!({
                "name": agent_type.name,
                "description": agent_type.description,
                "stages": agent_type.stages,
                "model": agent_type.model,
                "effort": agent_type.effort,
                "skills": agent_type.skills,
            });
            let label = endpoints.zip(agent_type.endpoint.as_ref()).and_then(
                |(endpoints, choice): (&[Endpoint], &EndpointChoice)| {
                    crate::endpoints::label_of(endpoints, choice)
                },
            );
            if let (Some(label), Some(object)) = (label, listed.as_object_mut()) {
                object.insert("endpoint".to_owned(), json!(label));
            }
            listed
        })
        .collect();
    let mut structured = json!({ "agentTypes": listed });
    if let (Some(endpoints), Some(object)) = (endpoints, structured.as_object_mut()) {
        object.insert(
            "endpointModels".to_owned(),
            json!(super::provider::endpoint_models(endpoints)),
        );
    }
    ToolResult::Ok {
        text: structured.to_string(),
        structured: Some(structured),
    }
}

/// Was `implementation_create` tut und wie ein Plan aussieht; die Feldnamen stehen nur hier und im Schema.
const CREATE_DESCRIPTION: &str = "Legt nach der Freigabe eines Plans die Umsetzung in diesem \
     Vorhaben an: Lanes (`phases`, gleichwertig `lanes`) in Plan-Reihenfolge, je Lane Stationen (z. B. \
     Test, Umsetzung, Review), die der Verwalter als frische Sessions startet, sobald der Benutzer die \
     Umsetzung gestartet hat (mit „Umsetzung starten“ oder ▶ an einer Station). Die Reihenfolge kommt aus \
     Kanten: Eine Station kann einen Alias `id` tragen (ohne Angabe gilt im Aufruf \
     `<Lane-Schlüssel>-<Nummer>`, die Nummer 1-basiert in der Lane) und nennt in `after` die Aliasse der \
     Stationen, auf die sie wartet. Alias nur für diesen Aufruf; die Kennung `<Lane>-<n>` vergibt der Verwalter. Ohne \
     `after` ist sie eine Startstation und darf sofort und parallel zu anderen starten. Unter bereiten \
     Stationen startet höhere `priority` zuerst; wie viele Agenten gleichzeitig laufen, begrenzt der \
     Benutzer app-weit. Nennt keine Station `after`, gilt das alte Schema: Stationen einer Lane nacheinander, \
     aufeinanderfolgende Lanes mit derselben `wave` gleichzeitig, sonst eine nach der anderen. Zyklen, \
     unbekannte Kennungen und Selbstverweise lehnt der Verwalter mit einem Satz ab, der die Stationen \
     nennt. Eine Station `by: \"message\"` mit `to` (`\"master\"` oder Kennung einer Station) und `text` (Mustache-Vorlage mit den Platzhaltern station, umsetzung, master, vorgaenger, ergebnis, notiz) stellt der Verwalter sofort zu, ohne Agent und ohne Platz. Im Plan eines Sprints gibt es nur Sprint-Stationen (`kind: \"project\"` mit `project`; Repositories und Gruppen liest sprint_context) und Stationen `by: \"you\"`; eine Sprint-Station legt ein Vorhaben an und startet darin einen Master, der es plant und an dich meldet. Der Plan des Sprints startet erst, wenn der Nutzer „▶ Sprint starten“ drückt; autoStart und startsAutomatically gelten danach für die Folgestationen. Eine Agenten-Station nennt in `worktree` den Worktree, in dem sie arbeitet: `{ \"path\": \"<Ordner eines aktiven Worktrees des Vorhabens>\" }` (Ordner aus worktree_list) oder `{ \"repository\": \"<Name>\", \"branch\": \"feat/x\", \"base\": \"dev\" }`, dann legt der Verwalter ihn beim Start an; `access` ist `write` (Standard) oder `read`. Ohne `worktree` schreibt eine Station in kein Repository, nur in Ordner ohne Git. Ein Worktree hat zu jeder Zeit höchstens einen Schreiber: Zwei Stationen mit `write` auf denselben Ordner müssen über `after` geordnet sein (auch über Zwischenstationen), sonst lehnt der Verwalter ab; ein Leser daneben ist erlaubt. Die Fix-Runde übernimmt den Worktree der Station, von der sie Modell und Skill übernimmt. Eine Agenten-Station nennt in `folders` (Liste absoluter Pfade) Ordner, deren Änderungen ihre Session zusätzlich zu ihren eigenen zeigt: ein Ordner in einem Repository des Vorhabens, in einem Unterordner oder in einem Worktree (<Repository>/.worktrees/<Name> im Repository oder <Repository>-wt-<Name> daneben). Der Verwalter weist sie beim Start zu; ein ungültiger Eintrag steht im Log der Session und hält den Start nicht auf. Die Fix-Runde übernimmt `folders` der Station, von der sie Modell und Skill übernimmt. Reicht der Platz nicht oder schreibt eine andere Station gerade im selben Ordner, wartet die Station ohne Fehler. Liefert die vergebenen Kennungen und den Lagebericht samt Startstationen.";

/// `is_delta`: die neuen Lanes von `implementation_edit`. Dort gilt nur das Kanten-Schema (ADR 061): Es gibt
/// keine `wave`, und eine Station ohne `after` startet sofort, auch neben der Station davor.
fn phases_schema(is_delta: bool) -> Value {
    let mut schema = phases_schema_with_wave();
    let lane = &mut schema["items"]["properties"];
    if is_delta {
        lane.as_object_mut().expect("Objekt").remove("wave");
        lane["stations"]["items"]["properties"]["after"]["description"] = json!(
            "Kennungen bestehender Stationen oder Aliasse aus diesem Aufruf, auf die diese wartet; ohne das Feld ist sie eine Startstation und startet sofort, auch neben der Station davor in ihrer Lane: nenne die davor, wenn sie warten soll. Alias nur für diesen Aufruf; die Kennung `<Lane>-<n>` vergibt der Verwalter."
        );
    }
    schema
}

/// Die Lanes von `implementation_set_phases`: Dort nennt eine `id` gleich der Kennung einer Station einer
/// kommenden Lane mit demselben Schlüssel diese Station (ADR 061, Nachtrag 2026-11-23).
fn set_phases_schema() -> Value {
    let mut schema = phases_schema(false);
    schema["items"]["properties"]["stations"]["items"]["properties"]["id"]["description"] = json!(
        "Alias nur für diesen Aufruf; die Kennung `<Lane>-<n>` vergibt der Verwalter. Ausnahme: Nennst du eine Station einer kommenden Lane mit ihrer Kennung (etwa „C-5“ in Lane C), bleibt es diese Station mit dieser Kennung, und Kanten auf sie bleiben gültig. Sonst im Aufruf eindeutig und keiner Kennung im Plan gleich; ohne Angabe gilt im Aufruf <Lane-Schlüssel>-<Nummer>"
    );
    schema
}

/// Das Vorhaben einer Sprint-Station (ADR 084); eigene Funktion, sonst reicht die Rekursion von `json!`
/// nicht.
fn project_schema() -> Value {
    json!({
        "type": "object",
        "description": "Nur bei kind \"project\" und dort Pflicht: das Vorhaben, das die Sprint-Station anlegt (Werte aus sprint_context)",
        "properties": {
            "name": { "type": "string", "minLength": 1, "maxLength": MAX_NAME_CHARS },
            "repositories": { "type": "array", "maxItems": MAX_PROJECT_REPOSITORIES, "items": { "type": "string", "minLength": 1 }, "description": "Pfade oder Namen bekannter Repositories" },
            "group": { "type": "string", "minLength": 1, "description": "Name einer Gruppe von Vorhaben" },
            "priority": { "type": "string", "enum": ["high", "normal", "low", "paused"], "description": "Priorität des Vorhabens in der Warteschlange; Standard normal" },
        },
        "required": ["name", "repositories"],
        "additionalProperties": false,
    })
}

/// Die Ordner einer Agenten-Station (ADR 094).
fn folders_schema() -> Value {
    json!({
        "type": "array",
        "items": { "type": "string", "minLength": 1 },
        "description": "Nur an Agenten-Stationen: absolute Ordner im Vorhaben (Repository, Unterordner, Worktree <Repository>/.worktrees/<Name> oder <Repository>-wt-<Name> daneben), deren Änderungen die Session der Station zusätzlich zeigt; sie bekommt sie beim Start zugewiesen. Bei implementation_edit ersetzt die Liste die alte, eine leere entfernt sie",
    })
}

/// Der Worktree einer Agenten-Station (ADR 093); eigene Funktion wie `project_schema`.
fn worktree_schema() -> Value {
    json!({
        "type": "object",
        "description": "Nur an Agenten-Stationen: der Worktree, in dem die Station arbeitet. Genau eines von path oder repository mit branch. Ohne worktree schreibt die Station in kein Repository",
        "properties": {
            "path": { "type": "string", "minLength": 1, "description": "Absoluter Ordner eines aktiven Worktrees des Vorhabens (worktree_list)" },
            "repository": { "type": "string", "minLength": 1, "description": "Repository des Vorhabens mit Git (Name wie in worktree_list); der Verwalter legt den Worktree beim Start an: <Repository>/.worktrees/<branch> (Standard) oder <Repository>-wt-<branch> daneben, je nach Einstellung „Ablage der Worktrees“" },
            "branch": { "type": "string", "minLength": 1, "description": "Branch, z. B. feat/x; nur mit repository" },
            "base": { "type": "string", "minLength": 1, "description": "Basis eines neuen Branches ohne origin/, z. B. dev; nur mit repository" },
            "access": { "type": "string", "enum": ["write", "read"], "description": "write (Standard): höchstens ein Schreiber zu jeder Zeit, sonst über after ordnen; read: nur lesen" },
        },
        "additionalProperties": false,
    })
}

fn phases_schema_with_wave() -> Value {
    json!({
        "type": "array",
        "minItems": 1,
        "items": {
            "type": "object",
            "properties": {
                "key": { "type": "string", "minLength": 1, "maxLength": 12, "description": "Schlüssel der Lane, eindeutig, z. B. \"3\" oder \"3a\"" },
                "title": { "type": "string", "minLength": 1, "maxLength": 80 },
                "description": { "type": "string", "maxLength": 500 },
                "wave": { "type": "integer", "minimum": 1, "description": "Nur ohne after: Aufeinanderfolgende Lanes derselben Welle laufen parallel" },
                "stations": {
                    "type": "array",
                    "minItems": 1,
                    "items": {
                        "type": "object",
                        "properties": {
                            "stage": { "type": "string", "minLength": 1, "maxLength": 40, "description": "z. B. Test, Umsetzung, Review" },
                            "agent": { "type": "string", "minLength": 1, "maxLength": 40, "description": "Agententyp der Station (implementation_agent_types); ohne das Feld der Typ, der den Stationsnamen führt" },
                            "model": { "type": "string", "description": "Modell dieser Station, abweichend vom Typ: fable, opusplan, opus, sonnet, haiku oder ein Endpunkt-Modell \"<Endpunktname>/<Modell>\" aus `endpointModels` von implementation_agent_types; bei einem Endpunkt-Modell entfällt `effort`" },
                            "effort": { "type": "string", "enum": ["low", "medium", "high", "xhigh", "max"], "description": "Denkaufwand dieser Station, abweichend vom Typ" },
                            "prompt": { "type": "string", "maxLength": MAX_PROMPT_CHARS, "description": "Zusatztext zum Systemprompt dieser Station; steht hinter dem Text des Typs" },
                            "by": { "type": "string", "enum": ["agent", "you", "command", "message"], "description": "\"you\": der Benutzer erledigt die Station selbst; \"command\": der Verwalter führt `command` aus, ohne Modell und ohne Shell; \"message\": der Verwalter stellt `text` (mit `to`) zu und meldet die Station sofort fertig, ohne Agent und ohne Platz" },
                            "to": { "type": "string", "minLength": 1, "maxLength": MAX_PLAN_ID_CHARS, "description": "Nur bei by \"message\" und dort Pflicht: Empfänger, \"master\" oder die Kennung (oder der Alias) einer Station dieses Plans; deren Session bekommt die Nachricht, sie muss dann eine haben" },
                            "text": { "type": "string", "minLength": 1, "maxLength": MAX_PROMPT_CHARS, "description": "Nur bei by \"message\" und dort Pflicht: die Nachricht als Mustache-Vorlage ({{name}}, {{#name}}…{{/name}}, {{^name}}…{{/name}}, {{! Kommentar}}). Platzhalter: station (Kennung · Name dieser Station), umsetzung (Name der Umsetzung), master (Session N „Titel“), vorgaenger (Bezeichnungen der direkten Vorgänger, mit Komma), ergebnis und notiz (`result` und Übergabenotiz der direkten Vorgänger; mehrere je ein Absatz mit Bezeichnung davor); als Abschnitt gilt ein Wert, der nicht leer ist. Ein leerer Wert bleibt als {{name}} stehen; für Werte, die leer sein können, dient {{#notiz}}Notiz: {{notiz}}{{/notiz}} (ein Name darf Abschnitt und Variable zugleich sein). Jeder andere Name wird abgelehnt" },
                            "command": { "type": "array", "minItems": 1, "maxItems": 5, "items": { "type": "string", "minLength": 1, "maxLength": 1000 }, "description": "Nur bei by \"command\" und dort Pflicht: 1 bis 5 Schritte, je Wörter getrennt durch Leerraum, \"…\" hält Leerraum zusammen. Das erste Wort ist das Programm (ein Name aus der Freigabeliste, z. B. gh oder glab); keine Shell: | > && $ * sind gewöhnliche Zeichen. {{name}} setzt den Wert ein, den ein direkter Vorgänger mit `vars` seiner Meldung hinterlassen hat; {{env:NAME}} eine Variable der Umgebung des Verwalters" },
                            "cwd": { "type": "string", "description": "Nur bei by \"command\": absoluter Ordner (Ordner des Vorhabens, ein Repository samt .worktrees/<Name> oder <repo>-wt-* daneben); ohne Angabe der Ordner des Vorhabens" },
                            "skill": { "type": "string", "minLength": 1, "maxLength": 40, "description": "Skill ohne \"/\", mit dem die Session beginnt; abweichend vom ersten Skill des Typs" },
                            "brief": { "type": "string", "maxLength": 1000, "description": "Auftrag an die Session" },
                            "id": { "type": "string", "minLength": 1, "maxLength": MAX_PLAN_ID_CHARS, "description": "Alias nur für diesen Aufruf; die Kennung `<Lane>-<n>` vergibt der Verwalter. Im Aufruf eindeutig und keiner Kennung im Plan gleich; ohne Angabe gilt im Aufruf <Lane-Schlüssel>-<Nummer>" },
                            "after": { "type": "array", "items": { "type": "string" }, "description": "Kennungen bestehender Stationen oder Aliasse aus diesem Aufruf, auf die diese wartet; leer oder ohne das Feld: Startstation. Alias nur für diesen Aufruf; die Kennung `<Lane>-<n>` vergibt der Verwalter." },
                            "priority": { "type": "integer", "description": "Vorrang unter bereiten Stationen, höher zuerst; Standard 0" },
                            "kind": { "type": "string", "enum": ["project"], "description": "Nur in der Umsetzung eines Sprints und dort Pflicht (außer bei by \"you\"): Sprint-Station. Der Verwalter legt das Vorhaben `project` an und startet darin eine Master-Session mit `brief` als Auftrag; `agent`, `model`, `effort` und `prompt` gelten für diese Session. Sie plant das Vorhaben und meldet es mit implementation_complete_station an dich. Ohne `by`" },
                            "project": project_schema(),
                            "worktree": worktree_schema(),
                            "folders": folders_schema(),
                        },
                        "required": ["stage"],
                        "additionalProperties": false,
                    },
                },
            },
            "required": ["key", "title", "stations"],
            "additionalProperties": false,
        },
    })
}

// `lanes` ist ein gleichwertiger Name für `phases` (ADR 061, Werkzeuge); beide zugleich scheitern.
#[derive(Deserialize)]
struct CreateArguments {
    #[serde(default)]
    name: String,
    #[serde(default)]
    source: Option<String>,
    #[serde(default, alias = "lanes")]
    phases: Vec<PhaseInput>,
    // Gibt es nicht mehr (ADR 068); nur gelesen, um es mit einem Satz abzulehnen.
    #[serde(default)]
    max_parallel: Option<Value>,
}

#[derive(Deserialize)]
struct SetPhasesArguments {
    #[serde(default, alias = "lanes")]
    phases: Vec<PhaseInput>,
    // Wie bei `CreateArguments`.
    #[serde(default)]
    max_parallel: Option<Value>,
}

// Die Eingabe von `implementation_edit` mit den Feldnamen der Werkzeuge; `PlanEdit` ist dieselbe
// Änderung über die Tauri-Grenze.
#[derive(Deserialize)]
struct EditArguments {
    #[serde(default)]
    lanes: Vec<PhaseInput>,
    #[serde(default)]
    add: Vec<StationAddition>,
    #[serde(default)]
    change: Vec<StationPatch>,
    #[serde(default)]
    remove: Vec<String>,
    // Wie bei `CreateArguments`.
    #[serde(default)]
    max_parallel: Option<Value>,
}

/// Liest die Eingabe von `implementation_set_phases` und lehnt `max_parallel` ab (ADR 068).
pub(super) fn set_phases_input(arguments: &Value) -> Result<Vec<PhaseInput>, String> {
    let arguments: SetPhasesArguments = parse(arguments)?;
    refuse_max_parallel(arguments.max_parallel.as_ref())?;
    Ok(arguments.phases)
}

fn set_phases(call: &ToolCall) -> Result<ToolResult, String> {
    let mut phases = set_phases_input(call.arguments)?;
    super::provider::resolve_phases("phases", &mut phases, &endpoints_of(call)?)?;
    refuse_user_options(&stations_in("phases", &phases))?;
    let text = changes::propose(call.app, call.session_id, &phases)?;
    let structured = call
        .app
        .try_state::<SessionRegistry>()
        .and_then(|registry: tauri::State<'_, SessionRegistry>| {
            registry
                .require_implementation_of_session(call.session_id)
                .ok()
        })
        .and_then(|view: ImplementationView| serde_json::to_value(view).ok());
    Ok(ToolResult::Ok { text, structured })
}

#[derive(Deserialize)]
struct DescribeArguments {
    #[serde(default)]
    key: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

/// `implementation_edit`: Typ, Modell, Denkaufwand und Zusatztext ändert ein Agent nur so, als
/// Vorschlag, den der Benutzer übernimmt; die drei Einstellungen nur des Benutzers gar nicht.
fn edit_plan(call: &ToolCall) -> Result<ToolResult, String> {
    let arguments: EditArguments = parse(call.arguments)?;
    refuse_max_parallel(arguments.max_parallel.as_ref())?;
    let mut edit = PlanEdit {
        lanes: arguments.lanes,
        add: arguments.add,
        change: arguments.change,
        remove: arguments.remove,
    };
    super::provider::resolve_edit(&mut edit, &endpoints_of(call)?)?;
    refuse_user_options(&edit.new_stations())?;
    // Im laufenden Sprint wirkt die Änderung des Kind-Masters an seiner Umsetzung sofort (ADR 084, F2); am
    // Plan des Sprints bleibt sie Vorschlag (E6).
    let registry = call.app.state::<SessionRegistry>();
    let own = registry
        .require_implementation_of_session(call.session_id)
        .ok()
        .filter(|view: &ImplementationView| registry.applies_edit_at_once(call.session_id, view));
    let text = match own {
        Some(view) => edit::apply_at_once(call.app, &view.id, call.session_id, &edit)?,
        None => edit::propose(call.app, call.session_id, &edit)?,
    };
    Ok(ToolResult::Ok {
        text,
        structured: None,
    })
}

/// Die Endpunkte, gegen die `model: "<Endpunktname>/<Modell>"` aufgelöst wird (V6).
fn endpoints_of(call: &ToolCall) -> Result<Vec<Endpoint>, String> {
    call.app
        .try_state::<SessionRegistry>()
        .ok_or_else(|| NO_REGISTRY.to_owned())?
        .endpoint_list()
        .map_err(|error: CommandError| error.to_string())
}

fn create(call: &ToolCall, registry: &SessionRegistry) -> Result<ToolResult, String> {
    let mut arguments: CreateArguments = parse(call.arguments)?;
    refuse_max_parallel(arguments.max_parallel.as_ref())?;
    super::provider::resolve_phases(
        "phases",
        &mut arguments.phases,
        &registry
            .endpoint_list()
            .map_err(|error: CommandError| error.to_string())?,
    )?;
    check_length("name", arguments.name.trim(), 1, MAX_NAME_CHARS)?;
    let source = arguments.source.unwrap_or_default();
    check_length("source", source.trim(), 0, MAX_SOURCE_CHARS)?;
    validate(&arguments.phases)?;
    refuse_user_options(&stations_in("phases", &arguments.phases))?;
    let view = registry
        .create_implementation(call.session_id, &arguments.name, &source, &arguments.phases)
        .map_err(|error| error.to_string())?;
    announce(call, &view);
    // Der Sprint zeigt die neue Umsetzung erst, wenn die Liste neu gemeldet ist (B1).
    if view.sprint_id.is_some() {
        registry.emit_sprints_changed(call.app);
    }
    // Die Startstationen stehen bereit: wann die Umsetzung beginnt, entscheidet der Benutzer
    // („Umsetzung starten“ oder ▶). Die Automatik, die danach die Folgestationen startet, ist an. Im
    // laufenden Sprint startet die Umsetzung eines Kind-Masters gleich (ADR 084, F1).
    let started = registry.frees_own_plan(call.session_id);
    if started {
        start::start_implementation(call.app, &view.id).map_err(|error| error.to_string())?;
    }
    let view = if started {
        registry
            .implementation_view(&view.id)
            .map_err(|error| error.to_string())?
    } else {
        view
    };
    let started_text = if started {
        STARTED_IN_SPRINT
    } else if view.sprint_id.is_some() {
        SPRINT_PLAN_WAITS
    } else {
        ""
    };
    Ok(ToolResult::Ok {
        text: format!(
            "Kennungen: {}.{started_text}\n{}",
            created_names(&arguments.phases, &view),
            registry.report_text(&view, false, super::now_ms())
        ),
        structured: serde_json::to_value(&view).ok(),
    })
}

/// Je neue Station Alias und Kennung (ADR 061, Nachtrag 2026-11-22): `create` speichert Lanes und
/// Stationen in der Reihenfolge der Eingabe.
fn created_names(inputs: &[PhaseInput], view: &ImplementationView) -> String {
    let aliases: Vec<String> = inputs
        .iter()
        .flat_map(|input: &PhaseInput| {
            input
                .stations
                .iter()
                .enumerate()
                .map(|(index, station)| station.plan_id(&input.key, index + 1))
        })
        .collect();
    super::assigned_text(
        aliases
            .iter()
            .zip(
                view.phases
                    .iter()
                    .flat_map(|phase: &PhaseView| phase.stations.iter()),
            )
            .map(|(alias, station): (&String, &StationView)| {
                (
                    alias.as_str(),
                    station.plan_id.as_str(),
                    station.stage.as_str(),
                )
            }),
    )
}

fn get(call: &ToolCall, registry: &SessionRegistry) -> Result<ToolResult, String> {
    let view = registry
        .require_implementation_of_session(call.session_id)
        .map_err(|error| error.to_string())?;
    Ok(answer(registry, &view))
}

fn describe_phase(call: &ToolCall, registry: &SessionRegistry) -> Result<ToolResult, String> {
    let arguments: DescribeArguments = parse(call.arguments)?;
    let key = arguments.key.trim();
    check_length("key", key, 1, super::model::MAX_KEY_CHARS)?;
    if let Some(title) = &arguments.title {
        check_length("title", title.trim(), 1, MAX_TITLE_CHARS)?;
    }
    if let Some(description) = &arguments.description {
        check_length("description", description, 0, MAX_DESCRIPTION_CHARS)?;
    }
    let view = registry
        .describe_implementation_phase(
            call.session_id,
            key,
            arguments.title.as_deref(),
            arguments.description.as_deref(),
        )
        .map_err(|error| error.to_string())?;
    announce(call, &view);
    Ok(ToolResult::Ok {
        text: format!("Lane {key} beschrieben."),
        structured: None,
    })
}

#[derive(Deserialize)]
struct CompleteArguments {
    #[serde(default)]
    result: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    fix_needed: bool,
    #[serde(default)]
    handoff: Option<HandoffArguments>,
    // ADR 073: Werte für die Befehls-Stationen der Nachfolger.
    #[serde(default)]
    vars: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct HandoffArguments {
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    replace: Vec<ReplaceArguments>,
}

#[derive(Deserialize)]
struct ReplaceArguments {
    #[serde(default)]
    id: String,
    #[serde(default)]
    text: String,
}

/// Die Übergabenotiz, Längen geprüft mit dem Feld im Satz.
fn checked_handoff(arguments: Option<HandoffArguments>) -> Result<Handoff, String> {
    let Some(arguments) = arguments else {
        return Ok(Handoff::default());
    };
    if let Some(note) = &arguments.note {
        check_length("handoff.note", note.trim(), 1, MAX_BRIEF_CHARS)?;
    }
    for (index, replacement) in arguments.replace.iter().enumerate() {
        let field = format!("handoff.replace[{index}]");
        check_length(
            &format!("{field}.id"),
            replacement.id.trim(),
            1,
            MAX_PLAN_ID_CHARS,
        )?;
        check_length(
            &format!("{field}.text"),
            replacement.text.trim(),
            1,
            MAX_BRIEF_CHARS,
        )?;
    }
    Ok(Handoff {
        note: arguments.note,
        replace: arguments
            .replace
            .into_iter()
            .map(|replacement: ReplaceArguments| (replacement.id, replacement.text))
            .collect(),
    })
}

/// Die Station wird über die aufrufende Session gefunden, nie über eine Angabe des Agenten. Sie meldet
/// an ihren Master (ADR 070); angenommen ist sie erst, wenn der Master es tut.
fn complete_station(call: &ToolCall, registry: &SessionRegistry) -> Result<ToolResult, String> {
    let arguments: CompleteArguments = parse(call.arguments)?;
    check_length("result", arguments.result.trim(), 1, MAX_RESULT_CHARS)?;
    check_length("note", arguments.note.trim(), 1, MAX_NOTE_CHARS)?;
    let handoff = checked_handoff(arguments.handoff)?;
    let vars: BTreeMap<String, String> = arguments
        .vars
        .into_iter()
        .map(|(name, value): (String, String)| (name, value.trim().to_owned()))
        .collect();
    command::check_vars(&vars)?;
    // Eine Station meldet über ihre Session, der Master eines Kind-Vorhabens seine Sprint-Station (ADR 084).
    let found = match registry
        .station_of_session(call.session_id)
        .map_err(|error| error.to_string())?
    {
        Some(found) => Some(found),
        None => registry
            .project_station_of_master(call.session_id)
            .map_err(|error| error.to_string())?,
    };
    let Some((implementation_id, station_id)) = found else {
        return Err(NOT_A_STATION.to_owned());
    };
    let report = StoredReport {
        result: arguments.result.trim().to_owned(),
        note: arguments.note.trim().to_owned(),
        fix_needed: arguments.fix_needed,
        handoff_note: handoff.note,
        handoff_replace: handoff.replace,
    };
    super::report_station(call.app, &implementation_id, &station_id, &report, &vars)
        .map_err(|error| error.to_string())?;
    Ok(ToolResult::Ok {
        text: REPORTED_ANSWER.to_owned(),
        structured: None,
    })
}

#[derive(Deserialize)]
struct ReviewArguments {
    #[serde(default)]
    station_id: String,
    #[serde(default)]
    answer: String,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    subject: Option<String>,
}

/// Das Werkzeug des Masters (ADR 070, D6): Der Aufrufer muss der Master der Umsetzung sein, in der die
/// Station liegt.
fn review_station(call: &ToolCall, registry: &SessionRegistry) -> Result<ToolResult, String> {
    let arguments: ReviewArguments = parse(call.arguments)?;
    check_length(
        "station_id",
        arguments.station_id.trim(),
        1,
        MAX_PLAN_ID_CHARS * 4,
    )?;
    let view = registry
        .require_implementation_of_session(call.session_id)
        .map_err(|error| error.to_string())?;
    if !master::is_master(view.master_session_id.as_deref(), call.session_id) {
        return Err(master::ONLY_THE_MASTER.to_owned());
    }
    let (_, station) = super::station_by_reference(&view, &arguments.station_id)?;
    let station_id = station.id.as_str();
    let label = station_label(&station.plan_id, &station.stage);
    let text = match arguments.answer.as_str() {
        "accept" => accept_station(call.app, &view.id, station_id, Decider::Master)
            .map_err(|error| error.to_string())?
            .text(),
        "return" => {
            let subject = check_subject(arguments.subject.as_deref().unwrap_or_default())?;
            let returns = return_station(
                call.app,
                &view.id,
                station_id,
                Some(&subject),
                arguments.message.as_deref().unwrap_or_default(),
                Decider::Master,
            )
            .map_err(|error| error.to_string())?;
            format!(
                "Zurückgegeben ({returns} von {MAX_RETURNS}): {label} arbeitet weiter und meldet \
                 erneut; der Verwalter weckt dich nach ihrem Zug."
            )
        }
        "release" => {
            // „Durch dich“ bleibt im laufenden Sprint beim Nutzer (ADR 084, F5).
            if registry.refuses_release_in_sprint(call.session_id) {
                return Err(RELEASE_STAYS_WITH_USER.to_owned());
            }
            release_station(call.app, &view.id, station_id).map_err(|error| error.to_string())?;
            format!(
                "Freigegeben: {label} erledigt der Benutzer; die Freigabe steht an der Station."
            )
        }
        other => {
            return Err(format!(
                "answer: „{other}“ gibt es nicht; erlaubt sind accept, return und release."
            ));
        }
    };
    Ok(ToolResult::Ok {
        text,
        structured: None,
    })
}

#[derive(Deserialize)]
struct CancelArguments {
    #[serde(default)]
    reason: String,
    #[serde(default)]
    delete: bool,
}

/// Nur eine Anfrage: Abbrechen und Löschen bestätigt allein der Benutzer (ADR 066).
fn cancel(call: &ToolCall, registry: &SessionRegistry) -> Result<ToolResult, String> {
    let arguments: CancelArguments = parse(call.arguments)?;
    check_length(
        "reason",
        arguments.reason.trim(),
        1,
        MAX_CANCEL_REASON_CHARS,
    )?;
    let view = registry.request_cancel(call.session_id, &arguments.reason, arguments.delete)?;
    // Die beendeten Countdowns geben ihre Plätze frei (ADR 068); die Anfrage hält die Umsetzung an.
    start::refill(call.app);
    announce(call, &view);
    Ok(ToolResult::Ok {
        text: "Anfrage liegt beim Benutzer.".to_owned(),
        structured: None,
    })
}

fn parse<T: for<'de> Deserialize<'de>>(arguments: &Value) -> Result<T, String> {
    serde_json::from_value(arguments.clone())
        .map_err(|error| format!("Eingabe nicht lesbar: {error}"))
}

fn answer(registry: &SessionRegistry, view: &ImplementationView) -> ToolResult {
    ToolResult::Ok {
        text: registry.report_text(view, false, super::now_ms()),
        structured: serde_json::to_value(view).ok(),
    }
}

/// Die Oberfläche lädt die Umsetzung neu; ohne Fenster geht nichts verloren.
fn announce(call: &ToolCall, view: &ImplementationView) {
    let _ = call.app.emit(
        IMPLEMENTATION_CHANGED_EVENT,
        ImplementationChangedEvent {
            implementation: view.clone(),
        },
    );
}
