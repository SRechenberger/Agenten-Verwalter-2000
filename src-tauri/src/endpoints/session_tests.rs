//! Anbieter je Session (ADR 083): Endpunkt-Sessions gegen den Ersatz-Server, Schlüssel, Startfehler
//! (V8), Modellnamen (A6, A8) und der Umzug der alten Betriebsarten (A2).
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};

use super::fake_server::{self, FakeServer, Recorded};
use super::migrate::{self, FALLBACK_WINDOW, Migrated, URL_VARIABLE};
use super::model::{Endpoint, EndpointChoice, EndpointKind, EndpointModel};
use super::{Provider, check_choice, offered_labels, parse_label};
use crate::agents::claude::local::{self, LocalBackend};
use crate::agents::claude::process::{SpawnOptions, common_args};
use crate::agents::event::{Effort, Mode, ModelId};
use crate::db::{Database, settings as setting_rows};
use crate::error::CommandError;
use crate::processes;
use crate::sessions::handoff;
use crate::settings::model::OperatingMode;
use crate::standalone::llm::{self, ChatRequest};
use crate::standalone::{API_KEY_VARIABLE, BASE_URL_VARIABLE};

const MODEL: &str = "Qwen/Qwen3-32B";

/// vLLM mit `/v1/models` und `/v1/chat/completions`.
fn vllm_with_chat() -> FakeServer {
    FakeServer::start(|request: &Recorded| {
        fake_server::chat_completions(request).unwrap_or_else(|| fake_server::vllm(request))
    })
}

fn endpoint(base_url: &str, models: Vec<EndpointModel>) -> Endpoint {
    Endpoint {
        id: "e1".to_owned(),
        name: "GPU".to_owned(),
        kind: EndpointKind::Vllm,
        base_url: base_url.to_owned(),
        key_variable: Some("GPU_SCHLUESSEL".to_owned()),
        max_agents: None,
        models,
    }
}

fn model(id: &str, has_tools: bool) -> EndpointModel {
    EndpointModel {
        id: id.to_owned(),
        context_window: 40_960,
        has_vision: false,
        has_tools,
    }
}

fn no_env(_: &str) -> Option<String> {
    None
}

fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect();
    move |name: &str| map.get(name).cloned()
}

/// Wie in `agent_types::tests`: die Argumente einer Session, hier ohne Station.
fn spawn_options(local: Option<LocalBackend>) -> SpawnOptions {
    SpawnOptions {
        exe: PathBuf::from("agent"),
        leading_args: Vec::new(),
        cwd: PathBuf::from("workspace"),
        session_id: "session".to_owned(),
        resume: false,
        model: ModelId::Sonnet,
        codex_model: None,
        effort: Effort::High,
        mode: Mode::Auto,
        add_dirs: Vec::new(),
        allowed_rules: Vec::new(),
        local,
        rules_file: crate::agents::claude::process::test_rules_file(),
        scratchpad: None,
        artifacts: None,
        artifact_folders: Vec::new(),
        chrome: false,
        codex_exe: None,
        verwalter_mcp: None,
        agent_prompt: None,
    }
}

fn args_of(command: &Command) -> Vec<String> {
    command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

fn model_arg(command: &Command) -> String {
    let args = args_of(command);
    let at = args
        .iter()
        .position(|arg| arg == "--model")
        .expect("--model");
    args[at + 1].clone()
}

/// `Some(Some(v))` gesetzt, `Some(None)` entfernt, `None` nicht angefasst.
fn env_value(command: &Command, name: &str) -> Option<Option<String>> {
    command
        .get_envs()
        .find(|(key, _)| *key == OsStr::new(name))
        .map(|(_, value)| value.map(|value| value.to_string_lossy().into_owned()))
}

fn chat(base_url: &str, model: &str, tools: &[Value], api_key: Option<&str>) -> llm::Completion {
    let messages = [json!({ "role": "user", "content": "Lies die README." })];
    let request = ChatRequest {
        base_url,
        model,
        messages: &messages,
        tools,
        response_format: None,
    };
    llm::complete_with_key(&request, api_key, &AtomicBool::new(false))
        .unwrap_or_else(|_| panic!("Antwort von {base_url}"))
}

fn sentence(result: Result<LocalBackend, CommandError>) -> String {
    match result {
        Err(CommandError::Endpoint(sentence)) => sentence,
        other => panic!("Satz erwartet, da: {other:?}"),
    }
}

#[test]
fn an_endpoint_session_sends_its_model_to_the_server_while_a_claude_session_beside_it_stays_on_claude()
 {
    let server = vllm_with_chat();
    let backend = local::resolve_in(
        &endpoint(&server.url, vec![model(MODEL, true)]),
        MODEL,
        no_env,
    )
    .expect("Endpunkt bereit");
    // Zwei Sessions desselben Vorhabens, derselbe Arbeitsordner.
    let mut claude = processes::command(Path::new("claude"));
    common_args(&mut claude, &spawn_options(None), "auto").expect("passt ins Budget");
    let mut own_agent = processes::command(Path::new("verwalter"));
    let endpoint_options = spawn_options(Some(backend));
    common_args(&mut own_agent, &endpoint_options, "auto").expect("passt ins Budget");
    local::apply_with(
        &mut own_agent,
        endpoint_options.local.as_ref().expect("Backend"),
        no_env,
    );
    assert_eq!(model_arg(&claude), ModelId::Sonnet.cli_id());
    assert_eq!(env_value(&claude, BASE_URL_VARIABLE), None);
    assert_eq!(model_arg(&own_agent), MODEL);
    let base_url = env_value(&own_agent, BASE_URL_VARIABLE)
        .flatten()
        .expect("Adresse in der Umgebung");
    assert_eq!(base_url, server.url);
    // Der eigene Agent fragt mit genau diesen Werten, wie `standalone::turn`.
    let tools = [json!({ "type": "function", "function": {
        "name": "Read", "description": "Liest", "parameters": { "type": "object" }
    } })];
    let answer = chat(&base_url, &model_arg(&own_agent), &tools, None);
    assert_eq!(answer.tool_calls.len(), 1);
    assert_eq!(answer.tool_calls[0].name, "Read");
    assert_eq!(
        answer.tool_calls[0].arguments,
        r#"{"file_path":"README.md"}"#
    );
    assert_eq!(chat(&base_url, MODEL, &[], None).text, "Hallo");
    assert_eq!(server.chat_models(), [MODEL, MODEL]);
}

/// Backend, Umgebung, erwarteter Wert von `VERWALTER_AGENT_API_KEY`.
type KeyCase<'a> = (&'a LocalBackend, Vec<(&'a str, &'a str)>, Option<&'a str>);

#[test]
fn the_key_reaches_the_own_agent_only_through_its_environment_and_only_when_set() {
    let backend = LocalBackend {
        base_url: "http://gpu:8000".to_owned(),
        model: MODEL.to_owned(),
        context_window: 40_960,
        has_vision: false,
        key_variable: Some("GPU_SCHLUESSEL".to_owned()),
    };
    let without_name = LocalBackend {
        key_variable: None,
        ..backend.clone()
    };
    let cases: [KeyCase<'_>; 4] = [
        (&without_name, vec![("GPU_SCHLUESSEL", "geheim-1")], None),
        (&backend, vec![("GPU_SCHLUESSEL", "  ")], None),
        (&backend, Vec::new(), None),
        (
            &backend,
            vec![("GPU_SCHLUESSEL", "geheim-1")],
            Some("geheim-1"),
        ),
    ];
    for (backend, env, expected) in cases {
        let mut command = processes::command(Path::new("verwalter"));
        common_args(&mut command, &spawn_options(Some(backend.clone())), "auto")
            .expect("passt ins Budget");
        local::apply_with(&mut command, backend, env_of(&env));
        let key = env_value(&command, API_KEY_VARIABLE);
        match expected {
            Some(value) => assert_eq!(key, Some(Some(value.to_owned()))),
            // Entfernt: Ein geerbter Wert gehört zu keinem Endpunkt.
            None => assert_eq!(key, Some(None), "{env:?}"),
        }
        assert!(
            args_of(&command).iter().all(|arg| !arg.contains("geheim")),
            "nie auf der Kommandozeile"
        );
    }
}

#[test]
fn the_own_agent_sends_a_bearer_only_with_a_key() {
    let server = vllm_with_chat();
    chat(&server.url, MODEL, &[], Some("geheim-2"));
    chat(&server.url, MODEL, &[], None);
    chat(&server.url, MODEL, &[], Some("  "));
    let headers: Vec<Option<String>> = server
        .requests()
        .iter()
        .map(|request: &Recorded| request.header("authorization").map(str::to_owned))
        .collect();
    assert_eq!(headers, [Some("Bearer geheim-2".to_owned()), None, None]);
}

#[test]
fn an_unreachable_endpoint_stops_the_start_with_a_sentence() {
    let url = {
        let server = vllm_with_chat();
        server.url.clone()
    };
    let refused = sentence(local::resolve_in(
        &endpoint(&url, vec![model(MODEL, true)]),
        MODEL,
        no_env,
    ));
    assert!(refused.starts_with("Endpunkt „GPU“: "), "{refused}");
    assert!(
        refused.contains(&url) && refused.contains("nicht erreichbar"),
        "{refused}"
    );
}

#[test]
fn a_model_the_server_no_longer_offers_stops_the_start_with_a_sentence() {
    let server = vllm_with_chat();
    let refused = sentence(local::resolve_in(
        &endpoint(&server.url, vec![model("alt/Modell", true)]),
        "alt/Modell",
        no_env,
    ));
    assert_eq!(
        refused,
        format!(
            "Endpunkt „GPU“ bietet das Modell „alt/Modell“ nicht mehr an ({}/v1/models).",
            server.url
        )
    );
    let unselected = sentence(local::resolve_in(
        &endpoint(&server.url, vec![model(MODEL, true)]),
        "small/Model-1B",
        no_env,
    ));
    assert_eq!(
        unselected,
        "Das Modell „small/Model-1B“ ist am Endpunkt „GPU“ nicht mehr ausgewählt."
    );
}

#[test]
fn a_rejected_key_stops_the_start_with_a_sentence_without_the_key() {
    let server = FakeServer::start_with_key("richtig", fake_server::vllm);
    let refused = sentence(local::resolve_in(
        &endpoint(&server.url, vec![model(MODEL, true)]),
        MODEL,
        env_of(&[("GPU_SCHLUESSEL", "falsch")]),
    ));
    assert!(
        refused.contains("lehnt den Schlüssel ab (401)"),
        "{refused}"
    );
    assert!(!refused.contains("falsch") && !refused.contains("richtig"));
}

#[test]
fn a_deleted_endpoint_stops_the_start_with_a_sentence_and_no_fallback_to_claude() {
    let database = Database::open(Path::new(":memory:")).expect("Datenbank");
    let choice = EndpointChoice {
        endpoint_id: "geloescht".to_owned(),
        model: MODEL.to_owned(),
    };
    let refused = sentence(local::resolve(&database, &choice));
    assert!(refused.contains("ist gelöscht"), "{refused}");
}

#[test]
fn a_model_without_tools_is_neither_offered_nor_chosen_nor_started() {
    let server = vllm_with_chat();
    let gpu = endpoint(
        &server.url,
        vec![model(MODEL, true), model("small/Model-1B", false)],
    );
    let endpoints = [gpu.clone()];
    assert_eq!(offered_labels(&endpoints), [format!("GPU/{MODEL}")]);
    assert_eq!(parse_label(&endpoints, "GPU/small/Model-1B"), None);
    let without_tools = EndpointChoice {
        endpoint_id: "e1".to_owned(),
        model: "small/Model-1B".to_owned(),
    };
    assert!(matches!(
        check_choice(&endpoints, &without_tools),
        Err(CommandError::Endpoint(_))
    ));
    let refused = sentence(local::resolve_in(&gpu, "small/Model-1B", no_env));
    assert!(refused.contains("ruft keine Werkzeuge auf"), "{refused}");
}

#[test]
fn a_label_splits_at_the_first_slash_and_ignores_the_case_of_the_endpoint_name() {
    let endpoints = [endpoint("http://gpu:8000", vec![model(MODEL, true)])];
    assert_eq!(
        parse_label(&endpoints, &format!("gpu/{MODEL}")),
        Some(EndpointChoice {
            endpoint_id: "e1".to_owned(),
            model: MODEL.to_owned(),
        })
    );
    assert_eq!(parse_label(&endpoints, "Andere/Qwen/Qwen3-32B"), None);
    assert_eq!(
        parse_label(&endpoints, "GPU/qwen/qwen3-32b"),
        None,
        "das Modell wie geschrieben"
    );
}

#[test]
fn the_provider_is_claude_only_without_an_endpoint_and_in_the_claude_mode() {
    let choice = EndpointChoice {
        endpoint_id: "e1".to_owned(),
        model: MODEL.to_owned(),
    };
    assert_eq!(Provider::of(OperatingMode::Claude, None), Provider::Claude);
    assert_eq!(Provider::of(OperatingMode::Codex, None), Provider::Codex);
    for mode in [OperatingMode::Claude, OperatingMode::Codex] {
        assert_eq!(
            Provider::of(mode, Some(&choice)),
            Provider::Endpoint(choice.clone()),
            "{mode:?}"
        );
    }
}

#[test]
fn a_handoff_line_names_an_endpoint_model_as_written() {
    let lines = handoff::handoff_lines(
        "Fertig.\n\nNeues Vorhaben Doku: Schreibe die Anleitung, Modell LM Studio/qwen3:8b.",
    );
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0].endpoint_model.as_deref(),
        Some("LM Studio/qwen3:8b")
    );
    assert_eq!(lines[0].model, None);
    let claude = handoff::handoff_lines("Neues Vorhaben Doku: Schreibe sie, Modell Sonnet");
    assert_eq!(claude[0].endpoint_model, None);
}

#[test]
fn an_endpoint_model_name_ends_at_a_comma() {
    let sonnet = handoff::handoff_lines(
        "Neues Vorhaben Doku: Schreibe die Anleitung, Modell Sonnet, Repo agenten/verwalter",
    );
    assert_eq!(sonnet[0].endpoint_model, None);
    let endpoint =
        handoff::handoff_lines("Neues Vorhaben Doku: Schreibe sie, Modell LM Studio/qwen3, Repo x");
    assert_eq!(
        endpoint[0].endpoint_model.as_deref(),
        Some("LM Studio/qwen3")
    );
}

// ----- Umzug der alten Betriebsarten (A2) -----

/// Eine Datenbank im Stand nach dem Update: Betriebsart und lokales Modell wie in 0.80.0, ein Vorhaben
/// mit zwei Sessions.
fn old_installation(mode: &str, local_model: Option<&str>) -> Database {
    let database = Database::open(Path::new(":memory:")).expect("Datenbank");
    database
        .with(|connection| {
            setting_rows::write(connection, "operating_mode", mode)?;
            if let Some(model) = local_model {
                setting_rows::write(connection, "local_model", model)?;
            }
            connection.execute(
                "INSERT INTO projects (id, name, created_at) VALUES ('p', 'V', 1.0)",
                [],
            )?;
            for session in ["s1", "s2"] {
                connection.execute(
                    "INSERT INTO sessions (id, project_id, name, status, model, effort, mode, \
                         created_at, running_ms, context_used, context_window, has_agent_history) \
                     VALUES (?1, 'p', 'S', 'completed', 'opus', 'high', 'auto', 1.0, 0, 0, 0, 0)",
                    [session],
                )?;
            }
            Ok(())
        })
        .expect("schreibbar");
    database
}

fn session_endpoints(database: &Database) -> Vec<(Option<String>, Option<String>)> {
    database
        .with(|connection| {
            let mut statement = connection
                .prepare("SELECT endpoint_id, endpoint_model FROM sessions ORDER BY id")?;
            let rows = statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .expect("lesbar")
}

/// Die Endpunkte, der Standard und die Betriebsart nach dem Umzug.
fn after_move(database: &Database) -> (Vec<Endpoint>, crate::settings::model::Settings) {
    (
        super::list(database).expect("Endpunkte"),
        crate::settings::load(database).expect("Einstellungen"),
    )
}

#[test]
fn standalone_moves_to_the_lm_studio_endpoint_at_the_configured_address_with_its_window() {
    let server = FakeServer::start(fake_server::lm_studio);
    let database = old_installation("standalone", Some("meta-llama-3.1-8b-instruct"));
    let moved = migrate::run(
        &database,
        env_of(&[(URL_VARIABLE, &format!("{}/", server.url))]),
    )
    .expect("Umzug");
    let (endpoints, settings) = after_move(&database);
    let [lm_studio] = &endpoints[..] else {
        panic!("genau ein Endpunkt: {endpoints:?}");
    };
    assert_eq!(lm_studio.name, "LM Studio");
    assert_eq!(lm_studio.kind, EndpointKind::LmStudio);
    assert_eq!(lm_studio.base_url, server.url);
    assert_eq!(
        lm_studio.models,
        [EndpointModel {
            id: "meta-llama-3.1-8b-instruct".to_owned(),
            context_window: 4_096,
            has_vision: false,
            has_tools: true,
        }]
    );
    let choice = EndpointChoice {
        endpoint_id: lm_studio.id.clone(),
        model: "meta-llama-3.1-8b-instruct".to_owned(),
    };
    assert_eq!(
        moved,
        Some(Migrated {
            choice: Some(choice.clone()),
            warning: None,
        })
    );
    assert_eq!(settings.default_endpoint, Some(choice.clone()));
    assert_eq!(settings.operating_mode, OperatingMode::Claude);
    let expected = (Some(choice.endpoint_id), Some(choice.model));
    assert_eq!(session_endpoints(&database), [expected.clone(), expected]);
}

#[test]
fn claude_code_with_lm_studio_moves_to_the_default_address_without_the_variable() {
    let database = old_installation("claudeCodeLocal", Some("google/gemma-4-12b-qat"));
    let moved = migrate::run(&database, no_env)
        .expect("Umzug")
        .expect("umgezogen");
    let (endpoints, settings) = after_move(&database);
    assert_eq!(endpoints.len(), 1);
    assert_eq!(endpoints[0].base_url, "http://localhost:1234");
    assert_eq!(endpoints[0].models[0].id, "google/gemma-4-12b-qat");
    // Antwortet dort kein LM Studio mit dem Modell, gilt der Ersatzwert mit Warnung.
    if moved.warning.is_some() {
        assert_eq!(endpoints[0].models[0].context_window, FALLBACK_WINDOW);
    }
    assert_eq!(settings.operating_mode, OperatingMode::Claude);
    assert_eq!(settings.default_endpoint, moved.choice);
    assert!(
        session_endpoints(&database)
            .iter()
            .all(|row| row.0.is_some())
    );
}

#[test]
fn the_move_runs_only_once() {
    let server = FakeServer::start(fake_server::lm_studio);
    let database = old_installation("standalone", Some("meta-llama-3.1-8b-instruct"));
    let env = env_of(&[(URL_VARIABLE, &server.url)]);
    assert!(
        migrate::run(&database, &env)
            .expect("erster Start")
            .is_some()
    );
    // Wer die alte Betriebsart von Hand zurückschreibt, bekommt keinen zweiten Endpunkt.
    database
        .with(|connection| setting_rows::write(connection, "operating_mode", "standalone"))
        .expect("schreibbar");
    assert_eq!(migrate::run(&database, &env).expect("zweiter Start"), None);
    assert_eq!(after_move(&database).0.len(), 1);
}

#[test]
fn a_claude_installation_moves_nothing() {
    for mode in ["claude", "codex"] {
        let database = old_installation(mode, Some("google/gemma-4-12b-qat"));
        assert_eq!(migrate::run(&database, no_env).expect("Start"), None);
        let (endpoints, settings) = after_move(&database);
        assert!(endpoints.is_empty(), "{mode}");
        assert_eq!(settings.default_endpoint, None);
        assert_eq!(session_endpoints(&database), [(None, None), (None, None)]);
    }
}

#[test]
fn an_unknown_window_falls_back_with_a_warning() {
    let server = FakeServer::start(fake_server::lm_studio);
    let database = old_installation("standalone", Some("nicht-geladen"));
    let moved = migrate::run(&database, env_of(&[(URL_VARIABLE, &server.url)]))
        .expect("Umzug")
        .expect("umgezogen");
    assert!(
        moved
            .warning
            .as_deref()
            .is_some_and(|text| text.contains("Ersatzwert 32768")),
        "{moved:?}"
    );
    assert_eq!(
        after_move(&database).0[0].models[0].context_window,
        FALLBACK_WINDOW
    );
}

#[test]
fn deleting_the_default_endpoint_clears_the_default_and_another_one_stays() {
    use crate::settings::model::SettingsChange;
    let database = Database::open(Path::new(":memory:")).expect("Datenbank");
    let create = |name: &str| {
        super::create(
            &database,
            &super::model::EndpointInput {
                name: name.to_owned(),
                kind: EndpointKind::Vllm,
                base_url: "http://gpu:8000".to_owned(),
                key_variable: None,
                max_agents: None,
                models: vec![model(MODEL, true)],
            },
        )
        .expect("angelegt")
    };
    let (first, second) = (create("Erster"), create("Zweiter"));
    let default_of = |endpoint: &Endpoint| EndpointChoice {
        endpoint_id: endpoint.id.clone(),
        model: MODEL.to_owned(),
    };
    let set_default = |endpoint: &Endpoint| {
        crate::settings::update(
            &database,
            SettingsChange::DefaultEndpoint {
                value: Some(default_of(endpoint)),
            },
        )
        .expect("Standard gesetzt")
    };
    // Ein anderer Endpunkt verschwindet: Der Standard bleibt.
    set_default(&second);
    super::delete(&database, &first.id).expect("gelöscht");
    let loaded = crate::settings::load(&database).expect("Einstellungen");
    assert_eq!(loaded.default_endpoint, Some(default_of(&second)));
    // Der Standard verschwindet: Neue Sessions folgen wieder der Betriebsart.
    super::delete(&database, &second.id).expect("gelöscht");
    let loaded = crate::settings::load(&database).expect("Einstellungen");
    assert_eq!(loaded.default_endpoint, None);
}

#[test]
fn standalone_without_a_local_model_moves_to_an_empty_lm_studio_and_the_sessions_follow_claude() {
    let database = old_installation("standalone", None);
    let moved = migrate::run(&database, no_env)
        .expect("Umzug")
        .expect("umgezogen");
    assert_eq!(moved.choice, None);
    let (endpoints, settings) = after_move(&database);
    let [lm_studio] = &endpoints[..] else {
        panic!("genau ein Endpunkt: {endpoints:?}");
    };
    assert_eq!(lm_studio.name, "LM Studio");
    assert!(lm_studio.models.is_empty());
    assert_eq!(settings.default_endpoint, None);
    assert_eq!(settings.operating_mode, OperatingMode::Claude);
    assert_eq!(session_endpoints(&database), [(None, None), (None, None)]);
}

/// Alle Zellen einer Tabelle als Text.
fn table_text(database: &Database, table: &str) -> String {
    database
        .with(|connection| {
            let mut statement = connection.prepare(&format!("SELECT * FROM {table}"))?;
            let columns = statement.column_count();
            let rows = statement
                .query_map([], |row| {
                    (0..columns)
                        .map(|at| {
                            row.get::<_, rusqlite::types::Value>(at)
                                .map(|v| format!("{v:?}"))
                        })
                        .collect::<rusqlite::Result<Vec<_>>>()
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(format!("{rows:?}"))
        })
        .expect("lesbar")
}

#[test]
fn the_key_value_is_stored_nowhere_and_leaves_the_host_profile_out() {
    use crate::codex::models::CodexModels;
    use crate::remote::model::HostProfile;
    use crate::settings::model::SettingsChange;
    const SECRET: &str = "geheim-gespeichert";
    let server = vllm_with_chat();
    let database = Database::open(Path::new(":memory:")).expect("Datenbank");
    let created = super::create(
        &database,
        &super::model::EndpointInput {
            name: "GPU".to_owned(),
            kind: EndpointKind::Vllm,
            base_url: server.url.clone(),
            key_variable: Some("GPU_SCHLUESSEL".to_owned()),
            max_agents: None,
            models: vec![model(MODEL, true)],
        },
    )
    .expect("angelegt");
    let choice = EndpointChoice {
        endpoint_id: created.id.clone(),
        model: MODEL.to_owned(),
    };
    crate::settings::update(
        &database,
        SettingsChange::DefaultEndpoint {
            value: Some(choice.clone()),
        },
    )
    .expect("Standard gesetzt");
    database
        .with(|connection| {
            connection.execute(
                "INSERT INTO projects (id, name, created_at) VALUES ('p', 'V', 1.0)",
                [],
            )?;
            connection.execute(
                "INSERT INTO sessions (id, project_id, name, status, model, effort, mode, \
                     created_at, running_ms, context_used, context_window, has_agent_history, \
                     endpoint_id, endpoint_model) \
                 VALUES ('s', 'p', 'S', 'idle', 'opus', 'high', 'auto', 1.0, 0, 0, 0, 0, ?1, ?2)",
                [&choice.endpoint_id, &choice.model],
            )?;
            Ok(())
        })
        .expect("Session angelegt");
    let env = env_of(&[("GPU_SCHLUESSEL", SECRET)]);
    let backend = local::resolve_in(&created, MODEL, &env).expect("startbar");
    let mut command = processes::command(Path::new("verwalter"));
    common_args(&mut command, &spawn_options(Some(backend.clone())), "auto")
        .expect("passt ins Budget");
    local::apply_with(&mut command, &backend, &env);
    // Der Wert erreicht den Agenten, sonst wäre der Test leer.
    assert_eq!(
        env_value(&command, API_KEY_VARIABLE),
        Some(Some(SECRET.to_owned()))
    );
    assert!(args_of(&command).iter().all(|arg| !arg.contains(SECRET)));
    for table in ["endpoints", "sessions", "settings"] {
        assert!(!table_text(&database, table).contains(SECRET), "{table}");
    }
    let endpoints = super::list(&database).expect("Endpunkte");
    let profile = HostProfile {
        operating_mode: OperatingMode::Claude,
        endpoint_models: offered_labels(&endpoints),
        codex_models: CodexModels {
            models: Vec::new(),
            error: None,
        },
        skill_uses: Vec::new(),
        can_create: false,
    };
    let profile = serde_json::to_string(&profile).expect("serialisierbar");
    assert!(profile.contains("GPU/"), "{profile}");
    assert!(!profile.contains(SECRET));
    assert!(!profile.contains("GPU_SCHLUESSEL"));
}
