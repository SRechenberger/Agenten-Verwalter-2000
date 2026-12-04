//! Das MCP-Werkzeug `verwalter_anleitung` (ADR 092): liefert die Themen der Anleitung. Es liest nur,
//! darum auch im Modus Plan und in einer Nebenfrage.
use serde_json::{Value, json};

use super::{TOOL, addenda, answer, offered};
use crate::mcp_access::tools::{ToolCall, ToolResult, ToolSet, ToolSpec};
use crate::mcp_access::{Caller, rpc, tool_sets};

pub struct GuideTools;

impl ToolSet for GuideTools {
    fn prefix(&self) -> &'static str {
        "verwalter_"
    }

    fn tools(&self) -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: TOOL,
            description: "Liefert die Anleitung des Verwalters für Agenten. Ohne `thema` nennt es die \
                          Themen, die dir angeboten werden; mit `thema` liefert es den Text dieses \
                          Themas, mit der Ergänzung des Nutzers, falls es eine gibt. Lade ein Thema, \
                          bevor du seine Werkzeuge zum ersten Mal benutzt.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "thema": {
                        "type": "string",
                        "description": "Id eines Themas aus der Liste, z. B. \"umsetzungen\".",
                    },
                },
                "additionalProperties": false,
            }),
        }]
    }

    fn is_read_only(&self, name: &str) -> bool {
        side_may_call(name)
    }

    fn call(&self, call: &ToolCall) -> ToolResult {
        let topic = match call.arguments.get("thema") {
            None | Some(Value::Null) => None,
            Some(Value::String(id)) => Some(id.as_str()),
            Some(_) => {
                return ToolResult::Err("Das Argument thema muss ein Text sein.".to_owned());
            }
        };
        // Dieselbe Filterung wie `tools/list`: angeboten wird, wozu der Aufrufer ein Werkzeug hat.
        let caller = Caller {
            session_id: call.session_id.to_owned(),
            kind: call.kind,
            session_tools: call.session_tools,
        };
        let listed = rpc::list_with(Some(call.app), &caller, &tool_sets());
        let names: Vec<&str> = listed["tools"]
            .as_array()
            .map(|tools: &Vec<Value>| {
                tools
                    .iter()
                    .filter_map(|tool: &Value| tool["name"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        match answer(&offered(&names), topic, &addenda()) {
            Ok(text) => ToolResult::Ok {
                text,
                structured: None,
            },
            Err(sentence) => ToolResult::Err(sentence),
        }
    }
}

/// Was eine Nebenfrage benutzen darf: das Werkzeug liest nur.
pub(crate) fn side_may_call(name: &str) -> bool {
    name == TOOL
}
