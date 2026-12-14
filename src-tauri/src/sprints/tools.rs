//! Werkzeug des Sprint-Masters im MCP-Zugang (ADR 084, Abschnitt „Sprint-Stationen“): `sprint_context`
//! liest, was eine Sprint-Station braucht (bekannte Repositories, Gruppen, Prompt-Vorlagen). Agententypen
//! liest weiter `implementation_agent_types`. Nur der Sprint-Master darf es aufrufen.
use serde::Deserialize;
use serde_json::json;
use tauri::{AppHandle, Manager};

use super::freedoms::{CONFIRM_STATION, MAX_RELAY_NOTE_CHARS};
use crate::mcp_access::tools::{ToolCall, ToolResult, ToolSet, ToolSpec};
use crate::sessions::registry::{SessionRegistry, SprintContext};

/// Liest den Kontext für Sprint-Stationen; der Planungsauftrag eines Sprints nennt es beim Namen.
pub const CONTEXT: &str = "sprint_context";
const NO_REGISTRY: &str = "Der Verwalter startet noch";
pub const ONLY_SPRINT_MASTER: &str =
    "sprint_context ruft nur der Master eines Sprints auf; du bist es nicht.";
pub const ONLY_SPRINT_MASTER_CONFIRMS: &str =
    "sprint_confirm_station ruft nur der Master eines Sprints auf; du bist es nicht.";

pub struct SprintTools;

impl ToolSet for SprintTools {
    fn prefix(&self) -> &'static str {
        "sprint_"
    }

    fn tools(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec {
                name: CONTEXT,
                description: "Liest für den Plan eines Sprints, was eine Sprint-Station (kind: \
                          \"project\") braucht: die bekannten Repositories (Pfad und Name), die \
                          Gruppen von Vorhaben und die Prompt-Vorlagen (ID und Name). Eine \
                          Sprint-Station nennt in `project.repositories` Pfade oder Namen von hier \
                          und in `project.group` den Namen einer Gruppe. Nur für den Sprint-Master.",
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false,
                }),
            },
            ToolSpec {
                name: CONFIRM_STATION,
                description: "Bestätigt oder reicht weiter, was ein Master einer Umsetzung in \
                              deinem Sprint freigegeben hat (eine Station „durch dich“ oder eine \
                              Befehls-Station; die Nachricht des Verwalters nennt die Freigabe-ID). \
                              `confirm`: Die Station ist erledigt wie mit „Erledigt“ des Nutzers, \
                              eine Befehls-Station startet wie mit ▶; nur bei der Einstellung \
                              „automatisch bestätigen“ und nur, was du selbst prüfen oder ausführen \
                              kannst, auch Push und Merge. `forward`: Die Station liegt beim Nutzer; \
                              `note` sagt ihm, was er tun muss. Nur für den Sprint-Master und nur für \
                              eine Freigabe, die bei ihm liegt.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "releaseId": { "type": "string", "minLength": 1, "description": "Freigabe-ID aus der Nachricht des Verwalters" },
                        "answer": { "type": "string", "enum": ["confirm", "forward"] },
                        "note": { "type": "string", "maxLength": MAX_RELAY_NOTE_CHARS, "description": "Nur bei `forward`: was der Nutzer tun muss" },
                    },
                    "required": ["releaseId", "answer"],
                    "additionalProperties": false,
                }),
            },
        ]
    }

    fn is_read_only(&self, name: &str) -> bool {
        name == CONTEXT
    }

    /// Der Sprint-Master ist eine Claude-Session (ADR 092: Codex sieht nur Anleitung und Artefakte).
    fn requires_claude(&self) -> bool {
        true
    }

    fn offered_to(&self, app: Option<&AppHandle>, session_id: &str) -> bool {
        app.and_then(|app: &AppHandle| app.try_state::<SessionRegistry>())
            .is_some_and(|registry| registry.is_sprint_master(session_id))
    }

    fn call(&self, call: &ToolCall) -> ToolResult {
        let Some(registry) = call.app.try_state::<SessionRegistry>() else {
            return ToolResult::Err(NO_REGISTRY.to_owned());
        };
        if call.name == CONFIRM_STATION {
            return confirm_station(call, &registry);
        }
        if !registry.is_sprint_master(call.session_id) {
            return ToolResult::Err(ONLY_SPRINT_MASTER.to_owned());
        }
        match registry.sprint_context() {
            Ok(context) => context_answer(&context),
            Err(error) => ToolResult::Err(error.to_string()),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfirmArguments {
    #[serde(default)]
    release_id: String,
    #[serde(default)]
    answer: String,
    #[serde(default)]
    note: Option<String>,
}

/// `sprint_confirm_station` (Taiga 436): Der Aufruf prüft erneut, dass der Aufrufer der Sprint-Master ist.
fn confirm_station(call: &ToolCall, registry: &SessionRegistry) -> ToolResult {
    if !registry.is_sprint_master(call.session_id) {
        return ToolResult::Err(ONLY_SPRINT_MASTER_CONFIRMS.to_owned());
    }
    let arguments: ConfirmArguments = match serde_json::from_value(call.arguments.clone()) {
        Ok(arguments) => arguments,
        Err(error) => return ToolResult::Err(format!("Eingabe nicht lesbar: {error}")),
    };
    match registry.tool_confirm_station(
        call.app,
        call.session_id,
        arguments.release_id.trim(),
        &arguments.answer,
        arguments.note,
    ) {
        Ok(text) => ToolResult::Ok {
            text: text.as_str().unwrap_or_default().to_owned(),
            structured: None,
        },
        Err(sentence) => ToolResult::Err(sentence),
    }
}

/// Die Antwort als `structuredContent` und gleich als Text.
pub fn context_answer(context: &SprintContext) -> ToolResult {
    let structured = serde_json::to_value(context).unwrap_or_default();
    ToolResult::Ok {
        text: structured.to_string(),
        structured: Some(structured),
    }
}
