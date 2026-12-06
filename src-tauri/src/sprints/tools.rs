//! Werkzeug des Sprint-Masters im MCP-Zugang (ADR 084, Abschnitt „Sprint-Stationen“): `sprint_context`
//! liest, was eine Sprint-Station braucht (bekannte Repositories, Gruppen, Prompt-Vorlagen). Agententypen
//! liest weiter `implementation_agent_types`. Nur der Sprint-Master darf es aufrufen.
use serde_json::json;
use tauri::{AppHandle, Manager};

use crate::mcp_access::tools::{ToolCall, ToolResult, ToolSet, ToolSpec};
use crate::sessions::registry::{SessionRegistry, SprintContext};

/// Liest den Kontext für Sprint-Stationen; der Planungsauftrag eines Sprints nennt es beim Namen.
pub const CONTEXT: &str = "sprint_context";
const NO_REGISTRY: &str = "Der Verwalter startet noch";
pub const ONLY_SPRINT_MASTER: &str =
    "sprint_context ruft nur der Master eines Sprints auf; du bist es nicht.";

pub struct SprintTools;

impl ToolSet for SprintTools {
    fn prefix(&self) -> &'static str {
        "sprint_"
    }

    fn tools(&self) -> Vec<ToolSpec> {
        vec![ToolSpec {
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
        }]
    }

    fn is_read_only(&self, _name: &str) -> bool {
        true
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
        if !registry.is_sprint_master(call.session_id) {
            return ToolResult::Err(ONLY_SPRINT_MASTER.to_owned());
        }
        match registry.sprint_context() {
            Ok(context) => context_answer(&context),
            Err(error) => ToolResult::Err(error.to_string()),
        }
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
