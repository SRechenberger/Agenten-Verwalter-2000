//! Endpunkte (ADR 083): Abfrage gegen den Ersatz-Server, Schlüssel, Namensregeln und Speicher.
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::fake_server::{self, FakeServer};
use super::model::{Endpoint, EndpointInput, EndpointKind, EndpointModel, QueriedModel};
use super::query::{bearer_from, query_with};
use super::{create, delete, list, query_models, update, validate};
use crate::db::Database;
use crate::error::CommandError;

fn model(id: &str, window: u32) -> EndpointModel {
    EndpointModel {
        id: id.to_owned(),
        context_window: window,
        has_vision: false,
        has_tools: true,
    }
}

fn input(name: &str) -> EndpointInput {
    EndpointInput {
        name: name.to_owned(),
        kind: EndpointKind::Vllm,
        base_url: "http://gpu:8000".to_owned(),
        key_variable: None,
        max_agents: None,
        models: vec![model("Qwen/Qwen3-32B", 40_960)],
    }
}

fn stored(id: &str, name: &str) -> Endpoint {
    let input = input(name);
    Endpoint {
        id: id.to_owned(),
        name: input.name,
        kind: input.kind,
        base_url: input.base_url,
        key_variable: None,
        max_agents: None,
        models: input.models,
    }
}

fn refusal(input: &EndpointInput, existing: &[Endpoint]) -> String {
    match validate(input, existing, None) {
        Err(CommandError::Endpoint(sentence)) => sentence,
        other => panic!("abgelehnt erwartet, bekommen: {other:?}"),
    }
}

fn found<'a>(models: &'a [QueriedModel], id: &str) -> &'a QueriedModel {
    models
        .iter()
        .find(|model| model.id == id)
        .unwrap_or_else(|| panic!("Modell {id} fehlt in {models:?}"))
}

/// Ein eigener Ordner unter dem temporären Ordner, der am Ende verschwindet.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Scratch {
        let dir =
            std::env::temp_dir().join(format!("verwalter-endpoints-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("Ordner anlegen");
        Scratch(dir)
    }

    fn database(&self) -> PathBuf {
        self.0.join("verwalter.db")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// --- Abfrage ---

#[test]
fn querying_as_vllm_returns_the_context_window_from_max_model_len() {
    let server = FakeServer::start(fake_server::vllm);
    let query = query_with(EndpointKind::Vllm, &server.url, None);
    assert_eq!(query.error, None);
    let big = found(&query.models, "Qwen/Qwen3-32B");
    assert_eq!(big.context_window, Some(40_960));
    assert_eq!(big.warning, None);
    // vLLM sagt nichts über Bilder und Werkzeuge: der Nutzer setzt sie.
    assert_eq!((big.has_vision, big.has_tools), (None, None));
}

#[test]
fn querying_as_ollama_returns_window_and_capabilities_and_skips_embedding_models() {
    let server = FakeServer::start(fake_server::ollama);
    let query = query_with(EndpointKind::Ollama, &server.url, None);
    assert_eq!(query.error, None);
    assert_eq!(query.models.len(), 2, "{:?}", query.models);
    let chat = found(&query.models, "qwen3:8b");
    assert_eq!(chat.has_tools, Some(true));
    assert_eq!(chat.has_vision, Some(false));
    let vision = found(&query.models, "llava:7b");
    assert_eq!(vision.has_vision, Some(true));
    assert_eq!(vision.has_tools, Some(false));
}

#[test]
fn a_loaded_ollama_model_reports_context_length_from_ps_and_an_unloaded_one_num_ctx_or_a_warning() {
    let server = FakeServer::start(fake_server::ollama);
    let query = query_with(EndpointKind::Ollama, &server.url, None);
    // Geladen: `context_length` aus `/api/ps` (32 768), nicht `num_ctx` (16 384) aus `/api/show`.
    assert_eq!(
        found(&query.models, "qwen3:8b").context_window,
        Some(32_768)
    );
    // Nicht geladen und ohne `num_ctx`: leer, mit der Warnung zum Standard von Ollama.
    let unloaded = found(&query.models, "llava:7b");
    assert_eq!(unloaded.context_window, None);
    let warning = unloaded.warning.as_deref().unwrap_or_default();
    assert!(
        warning.contains(
            "Kontextfenster unbekannt, Ollama nutzt dann seinen Standard (4k unter 24 GiB)"
        ),
        "{warning}"
    );
}

#[test]
fn an_unloaded_ollama_model_with_num_ctx_in_its_parameters_reports_that_window() {
    let server = FakeServer::start(|request| {
        if request.path == "/api/ps" {
            return fake_server::Reply::json(&serde_json::json!({ "models": [] }));
        }
        fake_server::ollama(request)
    });
    let query = query_with(EndpointKind::Ollama, &server.url, None);
    assert_eq!(
        found(&query.models, "qwen3:8b").context_window,
        Some(16_384)
    );
}

#[test]
fn querying_as_lm_studio_uses_the_loaded_window_else_the_maximum_and_skips_embeddings() {
    let server = FakeServer::start(fake_server::lm_studio);
    let query = query_with(EndpointKind::LmStudio, &server.url, None);
    assert_eq!(query.error, None);
    assert_eq!(query.models.len(), 2, "{:?}", query.models);
    // Geladene zuerst.
    assert_eq!(query.models[0].id, "meta-llama-3.1-8b-instruct");
    assert_eq!(query.models[0].context_window, Some(4_096));
    let vision = found(&query.models, "qwen2-vl-7b-instruct");
    assert_eq!(vision.context_window, Some(32_768));
    assert_eq!(vision.has_vision, Some(true));
}

#[test]
fn querying_another_server_lists_only_the_ids() {
    let server = FakeServer::start(fake_server::other);
    let query = query_with(EndpointKind::Other, &server.url, None);
    let listed = found(&query.models, "gpt-local");
    assert_eq!(listed.context_window, None);
    assert!(
        listed.warning.is_some(),
        "ohne Fenster bittet die Zeile um den Eintrag"
    );
}

#[test]
fn a_window_under_32768_tokens_gets_a_warning_and_32768_does_not() {
    let server = FakeServer::start(fake_server::vllm);
    let query = query_with(EndpointKind::Vllm, &server.url, None);
    let small = found(&query.models, "small/Model-1B");
    assert!(
        small
            .warning
            .as_deref()
            .unwrap_or_default()
            .contains("8 192 unter 32 768"),
        "{:?}",
        small.warning
    );
    let exactly = FakeServer::start(|_| {
        fake_server::Reply::json(&serde_json::json!({
            "data": [{ "id": "m", "max_model_len": 32_768 }]
        }))
    });
    assert_eq!(
        query_with(EndpointKind::Vllm, &exactly.url, None).models[0].warning,
        None
    );
}

#[test]
fn a_model_without_tools_carries_a_hint() {
    let server = FakeServer::start(fake_server::ollama);
    let query = query_with(EndpointKind::Ollama, &server.url, None);
    let warning = found(&query.models, "llava:7b")
        .warning
        .clone()
        .unwrap_or_default();
    assert!(warning.contains("Meldet keine Werkzeuge"), "{warning}");
}

#[test]
fn a_wrong_address_gives_a_sentence_with_the_address_and_the_status_code() {
    let server = FakeServer::start(fake_server::lm_studio);
    // Der Server kennt `/v1/models` nicht: 404.
    let query = query_with(EndpointKind::Vllm, &server.url, None);
    let sentence = query.error.unwrap_or_default();
    assert!(
        sentence.contains(&format!("{}/v1/models", server.url)),
        "{sentence}"
    );
    assert!(sentence.contains("404"), "{sentence}");
    assert!(query.models.is_empty());
}

#[test]
fn an_unreachable_address_gives_a_sentence_with_the_address() {
    let address = {
        let server = FakeServer::start(fake_server::vllm);
        server.url.clone()
    };
    let sentence = query_with(EndpointKind::Vllm, &address, None)
        .error
        .unwrap_or_default();
    assert!(
        sentence.contains(&address) && sentence.contains("nicht erreichbar"),
        "{sentence}"
    );
}

#[test]
fn a_timeout_in_api_show_ends_the_query_with_the_time_limit_sentence() {
    let server = FakeServer::start(|request| {
        if request.path == "/api/show" {
            std::thread::sleep(Duration::from_secs(6));
        }
        fake_server::ollama(request)
    });
    let query = query_with(EndpointKind::Ollama, &server.url, None);
    let sentence = query.error.unwrap_or_default();
    assert!(
        sentence.contains(&format!("{}/api/show", server.url))
            && sentence.contains("Zeitlimit von 5 s überschritten"),
        "{sentence}"
    );
    assert!(query.models.is_empty());
}

#[test]
fn a_refused_key_gives_a_sentence_with_the_address_and_401_but_not_the_key() {
    let server = FakeServer::start_with_key("richtig-123", fake_server::vllm);
    let sentence = query_with(EndpointKind::Vllm, &server.url, Some("falsch-456"))
        .error
        .unwrap_or_default();
    assert!(
        sentence.contains(&server.url) && sentence.contains("(401)"),
        "{sentence}"
    );
    assert!(sentence.contains("lehnt den Schlüssel ab"), "{sentence}");
    assert!(
        !sentence.contains("falsch-456") && !sentence.contains("richtig-123"),
        "{sentence}"
    );
    // Ohne Schlüssel verlangt der Server einen.
    let missing = query_with(EndpointKind::Vllm, &server.url, None)
        .error
        .unwrap_or_default();
    assert!(
        missing.contains("verlangt einen Schlüssel (401)"),
        "{missing}"
    );
}

#[test]
fn an_unreadable_answer_gives_a_sentence_with_the_address() {
    let server = FakeServer::start(|_| fake_server::Reply {
        status: 200,
        content_type: "text/html",
        body: "<html>kein JSON</html>".to_owned(),
    });
    let sentence = query_with(EndpointKind::Vllm, &server.url, None)
        .error
        .unwrap_or_default();
    assert!(
        sentence.contains(&server.url) && sentence.contains("Antwort unlesbar"),
        "{sentence}"
    );
}

// --- Schlüssel ---

#[test]
fn without_a_name_with_an_empty_and_with_an_unset_variable_there_is_no_key() {
    let lookup = |name: &str| match name {
        "LEER" => Some("  ".to_owned()),
        "GESETZT" => Some("geheim-789".to_owned()),
        _ => None,
    };
    assert_eq!(bearer_from(None, lookup), None);
    assert_eq!(bearer_from(Some("LEER"), lookup), None);
    assert_eq!(bearer_from(Some("FEHLT"), lookup), None);
    assert_eq!(
        bearer_from(Some("GESETZT"), lookup).as_deref(),
        Some("geheim-789")
    );
}

#[test]
fn the_request_carries_authorization_bearer_only_with_a_key() {
    let server = FakeServer::start(fake_server::vllm);
    query_with(EndpointKind::Vllm, &server.url, None);
    query_with(EndpointKind::Vllm, &server.url, Some("geheim-789"));
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].header("authorization"), None);
    assert_eq!(
        requests[1].header("authorization"),
        Some("Bearer geheim-789")
    );
}

// Kein Test ruft `set_var` (Edition 2024: `unsafe`, andere Tests lesen parallel die Umgebung). Die
// Variable mit dem Schlüssel setzt deshalb der Test in einem Kindprozess, der nur ihn selbst ausführt.
const KEY_VARIABLE: &str = "VERWALTER_TEST_ENDPOINT_KEY";
const CHILD_URL: &str = "VERWALTER_TEST_ENDPOINT_URL";
const CHILD_DATABASE: &str = "VERWALTER_TEST_ENDPOINT_DATABASE";

#[test]
fn the_key_value_is_not_in_the_database() {
    if let (Ok(url), Ok(database)) = (std::env::var(CHILD_URL), std::env::var(CHILD_DATABASE)) {
        // Im Kindprozess: abfragen und speichern über dieselben Funktionen wie die Befehle.
        let query = query_models(EndpointKind::Vllm, &url, Some(KEY_VARIABLE));
        assert_eq!(query.error, None, "der Server verlangt den Schlüssel");
        let mut with_key = input("Zuhause");
        with_key.key_variable = Some(KEY_VARIABLE.to_owned());
        with_key.models = query
            .models
            .iter()
            .map(|queried| model(&queried.id, queried.context_window.unwrap_or(8_192)))
            .collect();
        let database = Database::open(Path::new(&database)).expect("Datenbank");
        create(&database, &with_key).expect("angelegt");
        return;
    }
    let value = format!("geheim-{}", uuid::Uuid::new_v4().simple());
    let server = FakeServer::start_with_key(&value, fake_server::vllm);
    let scratch = Scratch::new();
    let path = scratch.database();
    let child = crate::processes::command(std::env::current_exe().expect("Testprogramm"))
        .args([
            "--exact",
            "endpoints::tests::the_key_value_is_not_in_the_database",
            "--test-threads=1",
        ])
        .env(KEY_VARIABLE, &value)
        .env(CHILD_URL, &server.url)
        .env(CHILD_DATABASE, &path)
        .output()
        .expect("Kindprozess");
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stdout)
    );
    assert_eq!(
        server.requests()[0].header("authorization"),
        Some(format!("Bearer {value}").as_str())
    );
    let database = Database::open(&path).expect("Datenbank");
    let saved = list(&database).expect("Liste");
    assert_eq!(saved.len(), 1, "der Kindprozess hat gespeichert");
    assert_eq!(saved[0].models.len(), 2, "mit den abgefragten Modellen");
    drop(database);
    // Alle Zeilen als Text, auch der freie Teil der Datei (WAL).
    let mut bytes = std::fs::read(&path).expect("Datei");
    if let Ok(wal) = std::fs::read(path.with_extension("db-wal")) {
        bytes.extend(wal);
    }
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains(KEY_VARIABLE),
        "der Name der Variable steht drin"
    );
    assert!(!text.contains(&value), "der Wert steht nicht drin");
}

// --- Regeln ---

#[test]
fn a_name_is_trimmed_1_to_40_chars_without_a_slash() {
    assert_eq!(
        validate(&input("  Zuhause  "), &[], None)
            .expect("gültig")
            .name,
        "Zuhause"
    );
    assert!(refusal(&input("   "), &[]).contains("1 bis 40"));
    assert!(validate(&input(&"n".repeat(40)), &[], None).is_ok());
    assert!(refusal(&input(&"n".repeat(41)), &[]).contains("1 bis 40"));
    assert!(refusal(&input("a/b"), &[]).contains("„/“"));
}

#[test]
fn a_name_is_unique_ignoring_case_but_not_against_itself() {
    let existing = [stored("1", "Zuhause")];
    assert!(refusal(&input("zuhause"), &existing).contains("schon einen Endpunkt"));
    assert!(validate(&input("zuhause"), &existing, Some("1")).is_ok());
}

#[test]
fn the_address_is_http_or_https_without_v1_and_without_a_trailing_slash() {
    let mut candidate = input("A");
    candidate.base_url = " https://gpu:8000/v1/ ".to_owned();
    assert_eq!(
        validate(&candidate, &[], None).expect("gültig").base_url,
        "https://gpu:8000"
    );
    for bad in ["gpu:8000", "ftp://gpu", "http://", ""] {
        candidate.base_url = bad.to_owned();
        assert!(refusal(&candidate, &[]).contains("http://"), "{bad}");
    }
}

#[test]
fn the_key_variable_is_a_name_never_a_value_and_empty_means_none() {
    let mut candidate = input("A");
    candidate.key_variable = Some("  ".to_owned());
    assert_eq!(
        validate(&candidate, &[], None)
            .expect("gültig")
            .key_variable,
        None
    );
    candidate.key_variable = Some("sk-abc123XYZ-secret".to_owned());
    assert!(refusal(&candidate, &[]).contains("kein Name"));
    candidate.key_variable = Some("1ABC".to_owned());
    assert!(refusal(&candidate, &[]).contains("kein Name"));
    candidate.key_variable = Some("_MEIN_Key2".to_owned());
    assert!(validate(&candidate, &[], None).is_ok());
}

#[test]
fn max_agents_is_none_or_at_least_1_and_a_window_is_above_zero() {
    let mut candidate = input("A");
    candidate.max_agents = Some(0);
    assert!(refusal(&candidate, &[]).contains("mindestens 1"));
    candidate.max_agents = Some(1);
    assert!(validate(&candidate, &[], None).is_ok());
    candidate.models = vec![model("m", 0)];
    assert!(refusal(&candidate, &[]).contains("Kontextfenster über 0"));
}

#[test]
fn an_endpoint_holds_up_to_50_models_without_duplicates() {
    let mut candidate = input("A");
    candidate.models = (0..50).map(|n| model(&format!("m{n}"), 8_192)).collect();
    assert!(validate(&candidate, &[], None).is_ok());
    candidate.models.push(model("m50", 8_192));
    assert!(refusal(&candidate, &[]).contains("Höchstens 50"));
    candidate.models = vec![model("m", 1), model("m", 2)];
    assert!(refusal(&candidate, &[]).contains("doppelt"));
}

// --- Speicher ---

#[test]
fn create_update_and_delete_survive_reopening_the_database() {
    let scratch = Scratch::new();
    let path = scratch.database();
    let database = Database::open(&path).expect("Datenbank");
    let first = create(&database, &input("Eins")).expect("angelegt");
    let second = create(&database, &input("Zwei")).expect("angelegt");
    let mut changed = input("Drei");
    changed.kind = EndpointKind::Ollama;
    changed.max_agents = Some(2);
    changed.key_variable = Some("KEY".to_owned());
    changed.models = vec![model("qwen3:8b", 32_768), model("llava:7b", 4_096)];
    let updated = update(&database, &second.id, &changed).expect("geändert");
    delete(&database, &first.id).expect("gelöscht");
    drop(database);

    let reopened = Database::open(&path).expect("Datenbank");
    assert_eq!(list(&reopened).expect("Liste"), vec![updated]);
}

#[test]
fn endpoints_keep_the_order_of_creation_and_unknown_ids_are_errors() {
    let database = Database::open(Path::new(":memory:")).expect("Datenbank");
    for name in ["B", "A", "C"] {
        create(&database, &input(name)).expect("angelegt");
    }
    let names: Vec<String> = list(&database)
        .expect("Liste")
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["B", "A", "C"]);
    assert!(matches!(
        delete(&database, "gibt-es-nicht"),
        Err(CommandError::Internal(_))
    ));
    assert!(matches!(
        update(&database, "gibt-es-nicht", &input("X")),
        Err(CommandError::Internal(_))
    ));
}

#[test]
fn a_refused_input_stores_nothing() {
    let database = Database::open(Path::new(":memory:")).expect("Datenbank");
    assert!(create(&database, &input("a/b")).is_err());
    assert!(list(&database).expect("Liste").is_empty());
}

// --- Messung ---

#[test]
fn the_overhead_of_the_own_agent_stays_within_the_stated_value() {
    use crate::standalone::{prompt, tools};
    let context = prompt::PromptContext {
        cwd: Path::new("."),
        add_dirs: &[],
        home: Path::new("."),
        model: "m",
        skill_roots: &[],
        appendix: None,
    };
    let system = prompt::system_prompt(&context);
    let definitions = serde_json::to_string(&tools::definitions()).expect("Werkzeuge");
    let measured = system.base_tokens() + prompt::estimated_tokens(&definitions);
    println!(
        "Systemprompt {} + Werkzeuge {} = {measured}",
        system.base_tokens(),
        prompt::estimated_tokens(&definitions)
    );
    assert!(
        measured <= super::AGENT_OVERHEAD_TOKENS,
        "gemessen {measured} Tokens, genannt {}",
        super::AGENT_OVERHEAD_TOKENS
    );
}

#[test]
fn the_agent_name_is_claude_codex_or_the_name_of_the_endpoint() {
    use super::{Provider, agent_name};
    use crate::endpoints::model::EndpointChoice;

    let endpoints = [stored("e1", "GPU-Server")];
    let on = |id: &str| {
        Provider::Endpoint(EndpointChoice {
            endpoint_id: id.to_owned(),
            model: "Qwen/Qwen3-32B".to_owned(),
        })
    };
    assert_eq!(agent_name(&Provider::Claude, &endpoints), "Claude");
    assert_eq!(agent_name(&Provider::Codex, &endpoints), "Codex");
    assert_eq!(agent_name(&on("e1"), &endpoints), "GPU-Server");
    assert_eq!(
        agent_name(&on("weg"), &endpoints),
        "Ein lokales Modell",
        "ein gelöschter Endpunkt hat keinen Namen mehr"
    );
}
