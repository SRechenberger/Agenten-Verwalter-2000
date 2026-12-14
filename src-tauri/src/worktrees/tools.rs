//! Werkzeuge für Worktrees im MCP-Zugang (ADR 093): `worktree_request` legt einen Worktree des Vorhabens an,
//! `worktree_release` gibt ihn frei, `worktree_list` liest. Nur Sessions eines Vorhabens, die dort keine Station
//! sind (E4); eine Station bekommt ihren Worktree aus dem Feld `worktree` im Plan.
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use super::space;
use crate::mcp_access::ProcessKind;
use crate::mcp_access::tools::{ToolCall, ToolResult, ToolSet, ToolSpec};
use crate::sessions::registry::{ONLY_NON_STATIONS, SessionRegistry, emit_worktrees_changed};

pub const REQUEST: &str = "worktree_request";
pub const RELEASE: &str = "worktree_release";
pub const LIST: &str = "worktree_list";
const NO_REGISTRY: &str = "Der Verwalter startet noch";
const SIDE_FORBIDDEN: &str = "Eine Nebenfrage darf Worktrees nur lesen (worktree_list).";

pub struct WorktreeTools;

impl ToolSet for WorktreeTools {
    fn prefix(&self) -> &'static str {
        "worktree_"
    }

    fn tools(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec {
                name: REQUEST,
                description: "Legt einen Worktree des Vorhabens an: Ordner \
                              <Repository>/.worktrees/<Branch> im Repository (Standard) oder \
                              <Repository>-wt-<Branch> neben ihm (Einstellung „Ablage der Worktrees“). Ein neuer Branch geht ohne Upstream von origin/<base> aus (ohne \
                              base vom Branch des Haupt-Checkouts), ein vorhandener wird ausgecheckt, ein \
                              schon angelegter Worktree kommt unverändert zurück. Der Haupt-Checkout ist nur \
                              lesbar, und `git worktree add` ist gesperrt. Reicht der Platz nicht, lehnt der \
                              Verwalter ab und nennt Bedarf und freien Platz. Nächster Schritt: Du \
                              schreibst im genannten Pfad ab deinem nächsten Zug, neben dem Repository wie \
                              unter .worktrees/ und mit jedem Agenten; bis dahin ist er gesperrt (sensible \
                              Pfade wie .git, .envrc oder .cargo fragen weiter); arbeite dort, committe, pushe nur, \
                              wenn du pushen darfst, und gib ihn dann mit worktree_release frei; ohne Push \
                              entscheidet der Nutzer im Postfach (Behalten oder Löschen). Soll eine Station \
                              darin arbeiten, nenne ihn im Plan im Feld worktree.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "repository": {
                            "type": "string",
                            "minLength": 1,
                            "description": "Name des Repositorys wie in worktree_list (inneres Repository: <Ordner>/<Name>) oder sein Ordner",
                        },
                        "branch": {
                            "type": "string",
                            "minLength": 1,
                            "description": "Branch, z. B. feat/x; erlaubt sind Buchstaben, Ziffern, -, _, . und /",
                        },
                        "base": {
                            "type": "string",
                            "description": "Basis eines neuen Branches ohne origin/, z. B. dev",
                        },
                    },
                    "required": ["repository", "branch"],
                    "additionalProperties": false,
                }),
            },
            ToolSpec {
                name: RELEASE,
                description: "Gibt einen Worktree des Vorhabens frei. Ist er sicher (sauber, alles gepusht \
                              oder gemergt), löscht der Verwalter ihn, den Branch nur, wenn er gemergt ist. \
                              Sonst löscht er nichts und fragt den Nutzer im Postfach; du bekommst seine \
                              Antwort als Nachricht. Nächster Schritt: Committe vorher und pushe nur, wenn du \
                              pushen darfst; ein gepushter oder gemergter Worktree geht ohne Rückfrage, ohne \
                              Push entscheidet der Nutzer im Postfach (Behalten oder Löschen); danach \
                              worktree_list, um zu sehen, was bleibt.",
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": {
                            "type": "string",
                            "minLength": 1,
                            "description": "Ordner des Worktrees, wie worktree_list und worktree_request ihn nennen",
                        },
                    },
                    "required": ["path"],
                    "additionalProperties": false,
                }),
            },
            ToolSpec {
                name: LIST,
                description: "Liest die Worktrees des Vorhabens: Ordner, Repository, Branch, Basis, \
                              Zustand (geänderte Dateien, nicht gepushte Commits, gepusht, gemergt), die \
                              Station darin und ob eine Freigabe beim Nutzer liegt; dazu Bestand (nur lesbar) \
                              und freien Platz je Repository. Nächster Schritt: worktree_request für einen \
                              neuen, worktree_release für einen fertigen.",
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false,
                }),
            },
        ]
    }

    fn is_read_only(&self, name: &str) -> bool {
        name == LIST
    }

    /// Wie die übrigen Sätze (ADR 092): Codex sieht nur Anleitung und Artefakte.
    fn requires_claude(&self) -> bool {
        true
    }

    fn offered_to(&self, app: Option<&AppHandle>, session_id: &str) -> bool {
        app.and_then(|app: &AppHandle| app.try_state::<SessionRegistry>())
            .is_some_and(|registry| registry.worktree_tool_project(session_id).is_some())
    }

    fn call(&self, call: &ToolCall) -> ToolResult {
        if call.kind == ProcessKind::Side && call.name != LIST {
            return ToolResult::Err(SIDE_FORBIDDEN.to_owned());
        }
        let Some(registry) = call.app.try_state::<SessionRegistry>() else {
            return ToolResult::Err(NO_REGISTRY.to_owned());
        };
        let Some(project_id) = registry.worktree_tool_project(call.session_id) else {
            return ToolResult::Err(ONLY_NON_STATIONS.to_owned());
        };
        let text = |name: &str| -> Option<&str> {
            call.arguments
                .get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value: &&str| !value.is_empty())
        };
        let (answer, changed) = match call.name {
            REQUEST => {
                let (Some(repository), Some(branch)) = (text("repository"), text("branch")) else {
                    return ToolResult::Err("repository und branch sind Pflicht.".to_owned());
                };
                registry.request_worktree_by_tool(
                    &project_id,
                    call.session_id,
                    repository,
                    branch,
                    text("base"),
                    &space::free_space,
                )
            }
            RELEASE => {
                let Some(path) = text("path") else {
                    return ToolResult::Err("path ist Pflicht.".to_owned());
                };
                registry.release_worktree_by_tool(&project_id, call.session_id, path)
            }
            LIST => {
                return match registry.list_worktrees_by_tool(&project_id) {
                    Ok((text, structured)) => ToolResult::Ok {
                        text,
                        structured: Some(structured),
                    },
                    Err(error) => ToolResult::Err(error),
                };
            }
            other => return ToolResult::Err(format!("Unbekanntes Werkzeug: {other}")),
        };
        if changed {
            emit_worktrees_changed(call.app, &project_id);
            if call.name == REQUEST {
                registry.refresh_worktree_rules(call.app, &project_id);
            }
        }
        match answer {
            Ok(text) => ToolResult::Ok {
                text,
                structured: None,
            },
            Err(error) => ToolResult::Err(error),
        }
    }
}
