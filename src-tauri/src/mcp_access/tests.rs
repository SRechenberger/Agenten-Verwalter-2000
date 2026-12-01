//! Rechte der Konfigurationsdateien und Art der Schlüssel (Taiga 33 und 28).
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use super::tools::{ToolCall, ToolResult, ToolSet, ToolSpec};
use super::{Caller, McpAccess, ProcessKind, TOKEN_VARIABLE};

const SESSION: &str = "session-1";

/// Ein Zugang ohne Werkzeug-Sätze (`tool_sets()` zöge Tauri in das Testprogramm) und ohne Server.
fn access(name: &str) -> (McpAccess, PathBuf) {
    let dir = env::temp_dir().join(format!("verwalter-mcp-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let access = McpAccess {
        origin: "http://127.0.0.1:1".to_owned(),
        keys: Mutex::new(HashMap::new()),
        config_dir: dir.join("mcp"),
        tool_sets: Vec::new(),
    };
    (access, dir)
}

fn key_in(file: &PathBuf) -> String {
    let text = fs::read_to_string(file).expect("Datei gelesen");
    let json: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    let header = json["mcpServers"]["verwalter"]["headers"]["Authorization"]
        .as_str()
        .expect("Kopf")
        .to_owned();
    header.trim_start_matches("Bearer ").to_owned()
}

fn caller(access: &McpAccess, key: &str) -> Caller {
    access.caller_of(key).expect("Schlüssel bekannt")
}

#[cfg(unix)]
fn mode(path: &PathBuf) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).expect("Metadaten").permissions().mode() & 0o777
}

#[cfg(unix)]
#[test]
fn the_config_file_is_readable_for_the_owner_only_and_so_is_its_folder() {
    let (access, dir) = access("rights");
    let config = access
        .config_for(SESSION, ProcessKind::Main, false)
        .expect("Zugang")
        .config;
    assert_eq!(mode(&config), 0o600);
    assert_eq!(mode(&dir.join("mcp")), 0o700);
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn rewriting_a_file_with_wrong_rights_sets_them_right_again() {
    use std::os::unix::fs::PermissionsExt;
    let (access, dir) = access("rewrite");
    let config = access
        .config_for(SESSION, ProcessKind::Main, false)
        .expect("Zugang")
        .config;
    fs::set_permissions(&config, fs::Permissions::from_mode(0o644)).expect("Rechte gesetzt");
    fs::set_permissions(dir.join("mcp"), fs::Permissions::from_mode(0o755)).expect("Rechte");
    access.config_for(SESSION, ProcessKind::Main, false);
    assert_eq!(mode(&config), 0o600);
    assert_eq!(mode(&dir.join("mcp")), 0o700);
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn the_side_question_file_is_private_too() {
    let (access, dir) = access("side-rights");
    let side = access
        .config_for(SESSION, ProcessKind::Side, false)
        .expect("Zugang")
        .config;
    assert_eq!(mode(&side), 0o600);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn without_session_tools_a_side_question_gets_its_own_file_and_a_side_key() {
    let (access, dir) = access("side-key");
    let main = access
        .config_for(SESSION, ProcessKind::Main, false)
        .expect("Hauptprozess");
    let side = access
        .config_for(SESSION, ProcessKind::Side, false)
        .expect("Nebenfrage");
    assert_ne!(main.config, side.config);
    let main_key = key_in(&main.config);
    let side_key = key_in(&side.config);
    assert_ne!(main_key, side_key);
    assert_eq!(caller(&access, &side_key).kind, ProcessKind::Side);
    assert_eq!(caller(&access, &main_key).kind, ProcessKind::Main);
    // Die Datei des Hauptprozesses bleibt, wie sie war: derselbe Schlüssel nach dem zweiten Aufruf.
    access.config_for(SESSION, ProcessKind::Side, false);
    assert_eq!(key_in(&main.config), main_key);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn with_session_tools_both_processes_share_the_file_and_differ_by_the_environment_key() {
    let (access, dir) = access("session-tools");
    let main = access
        .config_for(SESSION, ProcessKind::Main, true)
        .expect("Hauptprozess");
    let side = access
        .config_for(SESSION, ProcessKind::Side, true)
        .expect("Nebenfrage");
    assert_eq!(main.config, side.config);
    assert_eq!(key_in(&main.config), format!("${{{TOKEN_VARIABLE}}}"));
    let (main_token, side_token) = (
        main.token.expect("Schlüssel"),
        side.token.expect("Schlüssel"),
    );
    assert_ne!(main_token, side_token);
    assert_eq!(caller(&access, &side_token).kind, ProcessKind::Side);
    assert_eq!(caller(&access, &main_token).kind, ProcessKind::Main);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn forgetting_a_session_removes_both_files_and_every_key() {
    let (access, dir) = access("forget");
    let main = access
        .config_for(SESSION, ProcessKind::Main, false)
        .expect("Zugang");
    let side = access
        .config_for(SESSION, ProcessKind::Side, false)
        .expect("Zugang");
    let (main_key, side_key) = (key_in(&main.config), key_in(&side.config));
    access.forget(SESSION);
    assert!(!main.config.exists());
    assert!(!side.config.exists());
    assert!(access.caller_of(&main_key).is_none());
    assert!(access.caller_of(&side_key).is_none());
    let _ = fs::remove_dir_all(&dir);
}

/// Reicht von einem Werkzeug-Satz nur weiter, was `tools/list` liest; `call` ruft nichts. Ein `Box<dyn ToolSet>`
/// der echten Sätze nähme über `call` den ganzen Tauri-Code ins Testprogramm, und das startete unter Windows
/// dann nicht mehr (0xc0000139, `STATUS_ENTRYPOINT_NOT_FOUND`).
struct ListOnly<S: ToolSet>(S);

impl<S: ToolSet> ToolSet for ListOnly<S> {
    fn prefix(&self) -> &'static str {
        self.0.prefix()
    }

    fn tools(&self) -> Vec<ToolSpec> {
        self.0.tools()
    }

    fn call(&self, _call: &ToolCall) -> ToolResult {
        ToolResult::Err("Dieser Satz listet nur.".to_owned())
    }

    fn requires_claude(&self) -> bool {
        self.0.requires_claude()
    }

    fn is_read_only(&self, name: &str) -> bool {
        self.0.is_read_only(name)
    }
}

fn listed_names(session_tools: bool) -> Vec<String> {
    use super::rpc;
    let caller = Caller {
        session_id: SESSION.to_owned(),
        kind: ProcessKind::Main,
        session_tools,
    };
    let sets: Vec<Box<dyn ToolSet>> = vec![
        Box::new(ListOnly(crate::artifacts::tools::ArtifactTools)),
        Box::new(ListOnly(crate::session_tools::tools::SessionTools)),
        Box::new(ListOnly(crate::agent_types::tools::AgentTypeTools)),
        Box::new(ListOnly(
            crate::prompt_templates::tools::PromptTemplateTools,
        )),
    ];
    rpc::list(&caller, &sets)["tools"]
        .as_array()
        .expect("tools/list liefert eine Liste")
        .iter()
        .filter_map(|tool: &serde_json::Value| tool["name"].as_str().map(str::to_owned))
        .collect()
}

fn names_of<S: ToolSet>(set: &S) -> Vec<String> {
    set.tools()
        .into_iter()
        .map(|spec: ToolSpec| spec.name.to_owned())
        .collect()
}

#[test]
fn a_session_with_session_tools_sees_the_session_agent_type_and_prompt_template_tools() {
    // Gilt für Claude und für Endpunkt-Sessions (ADR 083, A10): beide bekommen `session_tools`.
    let listed = listed_names(true);
    for name in names_of(&crate::session_tools::tools::SessionTools)
        .into_iter()
        .chain(names_of(&crate::agent_types::tools::AgentTypeTools))
        .chain(names_of(
            &crate::prompt_templates::tools::PromptTemplateTools,
        ))
    {
        assert!(listed.contains(&name), "{name} fehlt in {listed:?}");
    }
}

#[test]
fn a_codex_session_without_session_tools_sees_none_of_them() {
    let listed = listed_names(false);
    for name in names_of(&crate::session_tools::tools::SessionTools)
        .into_iter()
        .chain(names_of(&crate::agent_types::tools::AgentTypeTools))
        .chain(names_of(
            &crate::prompt_templates::tools::PromptTemplateTools,
        ))
    {
        assert!(!listed.contains(&name), "{name} sichtbar in {listed:?}");
    }
    assert!(!listed.is_empty(), "die Werkzeuge der Artefakte bleiben");
}

/// Ein Satz, der nur einer Session angeboten wird (wie `sprint_` dem Sprint-Master).
struct OfferedToOne;

impl ToolSet for OfferedToOne {
    fn prefix(&self) -> &'static str {
        "only_"
    }

    fn tools(&self) -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: "only_one",
            description: "Nur für eine Session.",
            input_schema: serde_json::json!({ "type": "object" }),
        }]
    }

    fn call(&self, _call: &ToolCall) -> ToolResult {
        ToolResult::Err("Dieser Satz listet nur.".to_owned())
    }

    fn offered_to(&self, _app: Option<&tauri::AppHandle>, session_id: &str) -> bool {
        session_id == SESSION
    }
}

#[test]
fn tools_list_shows_a_set_only_to_the_session_it_is_offered_to() {
    use super::rpc;
    let sets: Vec<Box<dyn ToolSet>> = vec![Box::new(OfferedToOne)];
    let listed = |session_id: &str| -> Vec<String> {
        let caller = Caller {
            session_id: session_id.to_owned(),
            kind: ProcessKind::Main,
            session_tools: true,
        };
        rpc::list(&caller, &sets)["tools"]
            .as_array()
            .expect("Liste")
            .iter()
            .filter_map(|tool: &serde_json::Value| tool["name"].as_str().map(str::to_owned))
            .collect()
    };
    assert_eq!(listed(SESSION), vec!["only_one".to_owned()]);
    assert!(listed("session-2").is_empty());
}

#[test]
fn sprint_context_is_not_listed_without_a_running_app_that_knows_the_sprint_master() {
    let set = crate::sprints::tools::SprintTools;
    assert!(!set.offered_to(None, SESSION));
}
