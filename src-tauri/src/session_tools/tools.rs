//! Die Session-Werkzeuge als Werkzeug-Satz im MCP-Zugang (ADR 046): liest die Argumente eines Aufrufs
//! und führt ihn in der Registry aus. Allein der Schlüssel bestimmt Session und Prozessart.
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use crate::mcp_access::ProcessKind;
use crate::mcp_access::tools::{ToolCall, ToolResult, ToolSet, ToolSpec};
use crate::sessions::registry::SessionRegistry;
use crate::sprints::freedoms;

pub const SEND_MESSAGE: &str = "verwalter_send_message_to";
pub const GET_SESSIONS: &str = "verwalter_get_sessions";
pub const GET_TLDR: &str = "verwalter_get_session_tldr";
pub const READ_MESSAGE: &str = "verwalter_read_message";
pub const NOTIFY_USER: &str = "verwalter_notify_user";
pub const COMPACT_READY: &str = "verwalter_compact_ready";
pub const SESSION_FOLDERS: &str = "verwalter_session_folders";
pub const ANSWER_QUESTION: &str = freedoms::ANSWER_QUESTION;
pub const FORWARD_QUESTION: &str = freedoms::FORWARD_QUESTION;
/// Längster Betreff einer Nachricht (ADR 072).
pub const MAX_SUBJECT_CHARS: usize = 120;

const NO_REGISTRY: &str = "Der Verwalter startet noch.";
const SIDE_FORBIDDEN: &str = "Eine Nebenfrage darf dieses Werkzeug nicht benutzen.";

/// `Ok`: das JSON des Ergebnisses. `Err`: ein deutscher Satz, kommt als `isError: true` an.
pub type ToolReply = Result<Value, String>;

pub struct SessionTools;

impl ToolSet for SessionTools {
    fn prefix(&self) -> &'static str {
        "verwalter_"
    }

    fn tools(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec {
                name: SEND_MESSAGE,
                description: "Sendet eine Nachricht an eine oder mehrere Sessions desselben Vorhabens; \
                    ein Master einer laufenden Umsetzung erreicht so auch die Master anderer Vorhaben, \
                    dann immer mit Freigabe des Nutzers. Der Nutzer kann sie erlauben, ablehnen oder ändern; das Ergebnis sagt, was passiert ist \
                    und ob jeder Empfänger sie bekommen hat (delivered), sie wartet (queued) oder sie nicht \
                    zustellbar ist (undeliverable).",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "session_ids": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "IDs der Empfänger, nicht leer.",
                        },
                        "subject": {
                            "type": "string",
                            "minLength": 1,
                            "maxLength": MAX_SUBJECT_CHARS,
                            "description": "Betreff in einer Zeile: Worum es geht. Der Empfänger sieht ihn vor dem Inhalt.",
                        },
                        "message": { "type": "string", "description": "Die Nachricht, nicht leer." },
                    },
                    "required": ["session_ids", "subject", "message"],
                }),
            },
            ToolSpec {
                name: GET_SESSIONS,
                description: "Nennt ID und Titel der laufenden Sessions im selben Vorhaben, ohne die eigene; \
                    einem Master zusätzlich im Feld otherProjectMasters die Master der anderen Vorhaben \
                    (id, title, project, implementation). \
                    Eine geöffnete Session, die noch auf einen freien Platz wartet, trägt waitsForSlot: true; \
                    Nachrichten an sie warten (queued).",
                input_schema: json!({ "type": "object", "properties": {} }),
            },
            ToolSpec {
                name: GET_TLDR,
                description: "Liefert die Kurzfassung (TL;DR) einer anderen Session desselben Vorhabens \
                    oder, für einen Master, die eines Masters eines anderen Vorhabens (ohne Bestätigung). \
                    Im eigenen Vorhaben muss der Nutzer das bestätigen.",
                input_schema: json!({
                    "type": "object",
                    "properties": { "session_id": { "type": "string" } },
                    "required": ["session_id"],
                }),
            },
            ToolSpec {
                name: READ_MESSAGE,
                description: "Liest den Inhalt einer Nachricht, die als Betreff mit Referenz msg-<id> bei dir \
                    ankam. Liefert reference, from (id, number, title), subject, text und sentAt. Nur der \
                    Empfänger kann sie lesen.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "reference": { "type": "string", "description": "Die Referenz, z. B. msg-12." },
                    },
                    "required": ["reference"],
                }),
            },
            ToolSpec {
                name: NOTIFY_USER,
                description: "Sagt dem Nutzer, was er nach deinem Zug tun kann oder muss; daraus entsteht seine \
                    Karte im Dashboard. kind: asks, wenn du eine Frage stellst oder eine Entscheidung \
                    verlangst; requests, wenn du ihn bittest, selbst etwas außerhalb der Session zu tun; \
                    done, wenn du ein Ergebnis berichtest und nichts von ihm erwartest (optional offer: \
                    was du ihm als Nächstes anbietest); review, wenn er etwas ansehen soll (Pflicht: link); \
                    blocked, wenn du ohne ihn nicht weiterkommst. Mit asks und questions (1 bis 4 Fragen \
                    wie bei AskUserQuestion) wartet der Aufruf auf die Antworten des Nutzers und gibt sie \
                    zurück. Jeder andere Aufruf antwortet sofort; die Karte erscheint, wenn dein Zug \
                    endet, und der letzte Aufruf des Zugs gilt. Eine Station meldet nur Rückfragen mit \
                    questions; ihr Ergebnis meldet sie mit implementation_complete_station.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "kind": {
                            "type": "string",
                            "enum": ["asks", "requests", "done", "review", "blocked"],
                        },
                        "line": {
                            "type": "string",
                            "description": "Ein Satz für die Karte, höchstens 120 Zeichen: bei asks die Frage, bei requests die Bitte, bei done das Ergebnis, bei review was zu sehen ist, bei blocked das Hindernis.",
                        },
                        "questions": {
                            "type": "array",
                            "minItems": 1,
                            "maxItems": 4,
                            "description": "Nur bei asks: Rückfragen mit Auswahl, der Aufruf wartet auf die Antworten.",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "question": { "type": "string" },
                                    "header": { "type": "string", "description": "Kurzname der Frage." },
                                    "multiSelect": { "type": "boolean" },
                                    "options": {
                                        "type": "array",
                                        "minItems": 2,
                                        "maxItems": 4,
                                        "items": {
                                            "type": "object",
                                            "properties": {
                                                "label": { "type": "string" },
                                                "description": { "type": "string" },
                                            },
                                            "required": ["label"],
                                        },
                                    },
                                },
                                "required": ["question", "options"],
                            },
                        },
                        "offer": {
                            "type": "string",
                            "description": "Nur bei done: was du anbietest, höchstens 120 Zeichen. „Ja, mach das“ sendet „Ja, bitte: <offer>“ an dich.",
                        },
                        "link": {
                            "type": "string",
                            "description": "Nur bei review: der Pfad eines Artefakts oder eine https-Adresse.",
                        },
                    },
                    "required": ["kind", "line"],
                }),
            },
            ToolSpec {
                name: COMPACT_READY,
                description: "Meldet dem Verwalter, dass du dich auf /compact vorbereitet hast, nachdem er \
                    dich darum gebeten hat. Sichere vorher, was du nach dem Compact brauchst. Der Compact \
                    folgt, wenn dein Zug endet. Ohne Bitte des Verwalters antwortet das Werkzeug, dass gerade \
                    kein Compact ansteht.",
                input_schema: json!({ "type": "object", "properties": {} }),
            },
            ToolSpec {
                name: SESSION_FOLDERS,
                description: "Liest und ändert die zugewiesenen Ordner deiner eigenen Session: Ordner, \
                    deren Änderungen die Ansicht „Dateien“ zusätzlich zu dem zeigt, was die Session selbst \
                    geändert hat. Ohne Argumente liest es nur. Zulässig sind vorhandene Ordner in den \
                    Repositories des Vorhabens, ihren Unterordnern und ihren Worktrees; eine Änderung gilt \
                    ganz oder gar nicht. Der Worktree der Station gehört automatisch dazu.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "add": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Absolute Pfade der Ordner, die hinzukommen.",
                        },
                        "remove": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Absolute Pfade gespeicherter Ordner, die wegfallen.",
                        },
                    },
                }),
            },
            ToolSpec {
                name: ANSWER_QUESTION,
                description: "Nur im laufenden Sprint: Beantwortet eine Rückfrage, die der Verwalter dir \
                    als Master mit ihrer Frage-ID gebracht hat. Die Antwort geht an die fragende Session, \
                    als hätte der Nutzer geantwortet. Nur der Master, bei dem die Frage gerade liegt.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "questionId": { "type": "string", "description": "Die Frage-ID aus der Nachricht." },
                        "answers": {
                            "type": "array",
                            "items": { "type": "string" },
                            "minItems": 1,
                            "description": "Je Frage genau eine Antwort, in ihrer Reihenfolge: eine der Optionen oder eigener Text.",
                        },
                    },
                    "required": ["questionId", "answers"],
                }),
            },
            ToolSpec {
                name: FORWARD_QUESTION,
                description: "Nur im laufenden Sprint: Reicht eine Rückfrage, die bei dir liegt, weiter, \
                    wenn du sie nicht entscheiden kannst: als Master eines Vorhabens an den Sprint-Master, \
                    als Sprint-Master an den Nutzer. Die fragende Session wartet weiter.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "questionId": { "type": "string", "description": "Die Frage-ID aus der Nachricht." },
                        "note": {
                            "type": "string",
                            "maxLength": freedoms::MAX_RELAY_NOTE_CHARS,
                            "description": "Warum du weiterreichst oder was du empfiehlst; der Nächste sieht es.",
                        },
                    },
                    "required": ["questionId"],
                }),
            },
        ]
    }

    fn call(&self, call: &ToolCall) -> ToolResult {
        match handle(call) {
            Ok(value) => ToolResult::Ok {
                // Ein Satz geht ohne Anführungszeichen hinaus.
                text: match value {
                    Value::String(sentence) => sentence,
                    other => other.to_string(),
                },
                structured: None,
            },
            Err(sentence) => ToolResult::Err(sentence),
        }
    }

    fn requires_claude(&self) -> bool {
        true
    }

    fn blocks(&self) -> bool {
        true
    }

    fn cancel(&self, app: &AppHandle, session_id: &str, call_id: &str) {
        if let Some(registry) = app.try_state::<SessionRegistry>() {
            registry.cancel_tool_call(app, session_id, call_id);
        }
    }
}

/// Was eine Nebenfrage benutzen darf: nur lesen.
pub(crate) fn is_read_only(name: &str) -> bool {
    matches!(name, GET_SESSIONS | READ_MESSAGE)
}

fn handle(call: &ToolCall) -> ToolReply {
    // Vor der Registry: eine Nebenfrage darf nur lesen. Ihr Prozess hat dieselben Argumente wie der
    // Hauptprozess (ADR 044) und damit auch die Freigabe, nur der Schlüssel unterscheidet sie.
    if call.kind == ProcessKind::Side && !is_read_only(call.name) {
        return Err(SIDE_FORBIDDEN.to_owned());
    }
    // `try_state`: ein Aufruf vor dem Ende von `setup` fände die Registry noch nicht vor.
    let Some(registry) = call.app.try_state::<SessionRegistry>() else {
        return Err(NO_REGISTRY.to_owned());
    };
    let app = call.app;
    let arguments = call.arguments;
    match call.name {
        GET_SESSIONS => registry.tool_get_sessions(call.session_id),
        SEND_MESSAGE => registry.tool_send_message(
            app,
            call,
            &text_list(arguments, "session_ids")?,
            &subject(arguments)?,
            &text(arguments, "message")?,
        ),
        READ_MESSAGE => registry.tool_read_message(call.session_id, &text(arguments, "reference")?),
        GET_TLDR => registry.tool_get_tldr(app, call, &text(arguments, "session_id")?),
        NOTIFY_USER => registry.tool_notify_user(app, call),
        SESSION_FOLDERS => registry.tool_session_folders(
            app,
            call.session_id,
            &optional_text_list(arguments, "add")?,
            &optional_text_list(arguments, "remove")?,
        ),
        COMPACT_READY => registry
            .tool_compact_ready(app, call.session_id)
            .map(Value::String),
        ANSWER_QUESTION => registry.tool_answer_question(
            app,
            call.session_id,
            &text(arguments, "questionId")?,
            text_list(arguments, "answers")?,
        ),
        FORWARD_QUESTION => registry.tool_forward_question(
            app,
            call.session_id,
            &text(arguments, "questionId")?,
            arguments
                .get("note")
                .and_then(Value::as_str)
                .map(str::to_owned),
        ),
        other => Err(format!("Unbekanntes Werkzeug: {other}")),
    }
}

fn text(arguments: &Value, field: &str) -> Result<String, String> {
    arguments
        .get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("Das Argument {field} fehlt oder ist kein Text."))
}

/// Der Betreff eines Aufrufs, geprüft und getrimmt.
fn subject(arguments: &Value) -> Result<String, String> {
    check_subject(&text(arguments, "subject")?)
}

/// Pflicht, eine Zeile, 1 bis `MAX_SUBJECT_CHARS` Zeichen; jede Regel hat ihren eigenen Satz.
pub fn check_subject(subject: &str) -> Result<String, String> {
    let subject = subject.trim();
    if subject.is_empty() {
        return Err("Der Betreff ist leer.".to_owned());
    }
    if subject.contains(['\n', '\r']) {
        return Err("Der Betreff darf nur eine Zeile haben.".to_owned());
    }
    if subject.chars().count() > MAX_SUBJECT_CHARS {
        return Err(format!(
            "Der Betreff ist zu lang: höchstens {MAX_SUBJECT_CHARS} Zeichen."
        ));
    }
    Ok(subject.to_owned())
}

fn text_list(arguments: &Value, field: &str) -> Result<Vec<String>, String> {
    let missing = || format!("Das Argument {field} fehlt oder ist keine Liste von Texten.");
    arguments
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(missing)?
        .iter()
        .map(|item: &Value| item.as_str().map(str::to_owned).ok_or_else(missing))
        .collect()
}

/// Wie `text_list`, aber ein fehlendes Feld ist eine leere Liste.
fn optional_text_list(arguments: &Value, field: &str) -> Result<Vec<String>, String> {
    match arguments.get(field) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(_) => text_list(arguments, field),
    }
}
