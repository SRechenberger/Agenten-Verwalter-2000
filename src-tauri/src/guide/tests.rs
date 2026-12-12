//! Tests der Anleitung (ADR 092). Der Test zwischen Werkzeugen und Texten ist die Pflicht, die ein neues
//! MCP-Werkzeug mitbringt: Es steht in `tool_sets()`, in einem Thema (Datei und `TOPICS`) und im Text.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::tools::GuideTools;
use super::{
    CORE_KEY, CORE_TOOLS, CoreContext, MAX_ADDENDUM_CHARS, TOOL, TOPICS, Topic, all_topics, answer,
    checked_addendum, core_text, file_text, offered, views,
};
use crate::agent_types::tools::AgentTypeTools;
use crate::artifacts::tools::ArtifactTools;
use crate::db::Database;
use crate::implementation::tools::ImplementationTools;
use crate::mcp_access::tools::{ToolCall, ToolResult, ToolSet, ToolSpec};
use crate::mcp_access::{Caller, ProcessKind, rpc};
use crate::prompt_templates::tools::PromptTemplateTools;
use crate::session_tools::tools::SessionTools;
use crate::settings::{self, model::SettingsChange};
use crate::sprints::tools::SprintTools;
use crate::worktrees::tools::WorktreeTools;

// `tool_sets()` zöge Tauri in das Testprogramm (0xc0000139 unter Windows, Learning
// `tauri-in-lib-test-binary-fails-on-windows`). Darum stehen die Sätze hier in einer Liste, die
// `the_stand_in_list_names_every_set_of_tool_sets` gegen den Quelltext von `tool_sets()` hält; die
// Werkzeuge selbst kommen von den Sätzen, es gibt keine Liste von Namen.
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

macro_rules! stand_ins {
    ($($set:ident),+ $(,)?) => {
        (
            vec![$(Box::new(ListOnly($set)) as Box<dyn ToolSet>),+],
            vec![$(stringify!($set)),+],
        )
    };
}

fn registered() -> (Vec<Box<dyn ToolSet>>, Vec<&'static str>) {
    stand_ins!(
        ArtifactTools,
        SessionTools,
        ImplementationTools,
        AgentTypeTools,
        PromptTemplateTools,
        SprintTools,
        GuideTools,
        WorktreeTools,
    )
}

fn registered_tools() -> Vec<String> {
    registered()
        .0
        .iter()
        .map(Box::as_ref)
        .flat_map(|set: &dyn ToolSet| set.tools())
        .map(|spec: ToolSpec| spec.name.to_owned())
        .collect()
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).expect("Ordner lesbar") {
        let path = entry.expect("Eintrag").path();
        if path.is_dir() {
            files.extend(files_under(&path));
        } else {
            files.push(path);
        }
    }
    files
}

fn guide_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("anleitung")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("Datei lesbar")
}

fn no_addenda() -> BTreeMap<String, String> {
    BTreeMap::new()
}

const CLAUDE: CoreContext = CoreContext {
    claude: true,
    session_tools: true,
};

#[test]
fn the_stand_in_list_names_every_set_of_tool_sets() {
    let source = include_str!("../mcp_access/mod.rs");
    let body = source
        .split("pub fn tool_sets()")
        .nth(1)
        .and_then(|rest: &str| rest.split("\n}\n").next())
        .expect("Rumpf von tool_sets");
    let in_source: Vec<&str> = body
        .split("Box::new(")
        .skip(1)
        .filter_map(|rest: &str| rest.split(')').next())
        .collect();
    assert_eq!(
        in_source,
        registered().1,
        "`mcp_access::tool_sets()` und die Liste `registered()` in `guide/tests.rs` weichen ab: trage den neuen Satz in beiden ein"
    );
}

// Die Verstöße gegen „jedes Werkzeug steht in einem Thema und mit Namen in dessen Text“.
fn undescribed(topics: &[Topic], core: &str, tools: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for name in tools {
        let text = if CORE_TOOLS.contains(&name.as_str()) {
            core
        } else {
            let Some(topic) = topics
                .iter()
                .find(|topic: &&Topic| topic.tools.contains(&name.as_str()))
            else {
                problems.push(format!(
                    "Werkzeug `{name}` steht in keinem Thema. Beschreibe es in `src-tauri/resources/anleitung/themen/<thema>.md` und trage es in `guide::TOPICS` unter `tools` ein (ADR 092)."
                ));
                continue;
            };
            file_text(topic.text)
        };
        if !text.contains(name.as_str()) {
            problems.push(format!(
                "Werkzeug `{name}` steht in `guide::TOPICS` oder `CORE_TOOLS`, aber sein Name fehlt im Text. Beschreibe es in `src-tauri/resources/anleitung/` (ADR 092)."
            ));
        }
    }
    problems
}

// Die Verstöße gegen „kein Eintrag und kein Wort in einem Text nennt ein unbekanntes Werkzeug“.
fn unknown_names(topics: &[Topic], files: &[(String, String)], known: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for name in CORE_TOOLS
        .iter()
        .chain(topics.iter().flat_map(|topic: &Topic| topic.tools.iter()))
    {
        if !known.iter().any(|tool: &String| tool == name) {
            problems.push(format!(
                "`{name}` steht in `guide::TOPICS` oder `CORE_TOOLS`, ist aber kein Werkzeug von `mcp_access::tool_sets()`. Streiche den Eintrag oder lege das Werkzeug an (ADR 092)."
            ));
        }
    }
    let prefixes: Vec<&str> = registered()
        .0
        .iter()
        .map(Box::as_ref)
        .map(|set: &dyn ToolSet| set.prefix())
        .collect();
    for (file, text) in files {
        for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            let word = word.strip_prefix("mcp__verwalter__").unwrap_or(word);
            if prefixes
                .iter()
                .any(|prefix: &&str| word.starts_with(prefix))
                && !known.iter().any(|tool: &String| tool == word)
            {
                problems.push(format!(
                    "`{word}` in {file} sieht wie ein Werkzeug des Verwalters aus, ist aber keines von `mcp_access::tool_sets()`. Korrigiere den Namen im Text (ADR 092)."
                ));
            }
        }
    }
    problems
}

fn guide_files() -> Vec<(String, String)> {
    let files = files_under(&guide_dir());
    assert!(
        files.len() >= 20,
        "Texte nicht gefunden unter {:?}",
        guide_dir()
    );
    files
        .iter()
        .map(|file: &PathBuf| (file.display().to_string(), read(file)))
        .collect()
}

#[test]
fn every_tool_is_described_in_a_topic() {
    let core = file_text(include_str!("../../resources/anleitung/kern.md"));
    let problems = undescribed(TOPICS, core, &registered_tools());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn no_text_names_an_unknown_tool() {
    let problems = unknown_names(TOPICS, &guide_files(), &registered_tools());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn both_checks_fail_for_a_tool_in_no_topic_and_for_a_made_up_tool() {
    let core = file_text(include_str!("../../resources/anleitung/kern.md"));
    // Ein Werkzeug aus `TOPICS` entfernt: Die erste Prüfung nennt es.
    let without_create: Vec<Topic> = TOPICS
        .iter()
        .map(|topic: &Topic| Topic {
            tools: if topic.id == "umsetzungen" {
                &["implementation_get"]
            } else {
                topic.tools
            },
            ..*topic
        })
        .collect();
    let problems = undescribed(&without_create, core, &registered_tools());
    assert!(
        problems
            .iter()
            .any(|line: &String| line.contains("`implementation_create` steht in keinem Thema")),
        "{problems:?}"
    );
    // Der Name fehlt im Text des Themas.
    let mute: Vec<Topic> = TOPICS
        .iter()
        .map(|topic: &Topic| Topic {
            text: if topic.id == "artefakte" {
                "Nichts."
            } else {
                topic.text
            },
            ..*topic
        })
        .collect();
    let problems = undescribed(&mute, core, &registered_tools());
    assert!(
        problems
            .iter()
            .any(|line: &String| line.contains("`artifact_show`") && line.contains("Name fehlt")),
        "{problems:?}"
    );
    // Ein erfundenes Werkzeug im Text und als Eintrag: Die zweite Prüfung nennt beides.
    let invented = [Topic {
        tools: &["implementation_erfunden"],
        ..TOPICS[0]
    }];
    let files = [(
        "themen/x.md".to_owned(),
        "Rufe mcp__verwalter__implementation_erfunden auf.".to_owned(),
    )];
    let problems = unknown_names(&invented, &files, &registered_tools());
    assert_eq!(problems.len(), 2, "{problems:?}");
}

#[test]
fn the_guide_tool_reads_only_and_a_side_question_may_call_it() {
    assert!(GuideTools.is_read_only(TOOL));
    assert!(super::tools::side_may_call(TOOL));
    assert!(!super::tools::side_may_call("verwalter_notify_user"));
    let (sets, _) = registered();
    for session_tools in [true, false] {
        let caller = Caller {
            session_id: "s".to_owned(),
            kind: ProcessKind::Main,
            session_tools,
        };
        let listed = rpc::list(&caller, &sets);
        let guide = listed["tools"]
            .as_array()
            .and_then(|tools: &Vec<Value>| tools.iter().find(|tool: &&Value| tool["name"] == TOOL))
            .expect("verwalter_anleitung steht in tools/list");
        assert_eq!(
            guide["annotations"]["readOnlyHint"], true,
            "{session_tools}"
        );
    }
}

#[test]
fn without_a_topic_the_tool_lists_the_offered_topics_and_says_how_to_load_one() {
    let text = answer(&all_topics(), None, &no_addenda()).expect("Liste");
    for topic in TOPICS {
        assert!(
            text.contains(&format!(
                "{} — {}: {}",
                topic.id, topic.title, topic.summary
            )),
            "{text}"
        );
    }
    assert!(
        text.contains("verwalter_anleitung (thema: \"<id>\")"),
        "{text}"
    );
}

#[test]
fn a_topic_text_has_the_addendum_below_its_heading_and_none_without_one() {
    let mut addenda = no_addenda();
    let plain = answer(&all_topics(), Some("umsetzungen"), &addenda).expect("Text");
    assert_eq!(plain, file_text(TOPICS[0].text));
    assert!(!plain.contains("Ergänzung des Nutzers"));
    addenda.insert(
        "umsetzungen".to_owned(),
        "  Plan zuerst im Vault ablegen.  ".to_owned(),
    );
    let with = answer(&all_topics(), Some("umsetzungen"), &addenda).expect("Text");
    assert_eq!(
        with,
        format!(
            "{}\n\n## Ergänzung des Nutzers\n\nPlan zuerst im Vault ablegen.",
            file_text(TOPICS[0].text)
        )
    );
    // Die Ergänzung eines anderen Themas gehört nicht dazu.
    let other = answer(&all_topics(), Some("nachrichten"), &addenda).expect("Text");
    assert!(!other.contains("Plan zuerst"));
}

#[test]
fn an_unknown_or_not_offered_topic_is_an_error_that_names_the_valid_ones() {
    let message = answer(&all_topics(), Some("unbekannt"), &no_addenda()).expect_err("Fehler");
    // Die Liste der Gültigen kommt aus `TOPICS`: Ein neues Thema ändert diesen Test nicht.
    let valid: Vec<&str> = TOPICS.iter().map(|topic: &Topic| topic.id).collect();
    assert_eq!(
        message,
        format!(
            "Unbekanntes Thema \"unbekannt\". Gültig: {}.",
            valid.join(", ")
        )
    );
    // Ein Thema, das dem Aufrufer nicht angeboten wird, gilt als unbekannt.
    let only_artifacts = offered(&["artifact_list"]);
    let message = answer(&only_artifacts, Some("umsetzungen"), &no_addenda()).expect_err("Fehler");
    assert_eq!(
        message,
        "Unbekanntes Thema \"umsetzungen\". Gültig: artefakte."
    );
}

#[test]
fn a_topic_is_offered_when_the_caller_has_at_least_one_of_its_tools() {
    let ids = |tools: &[&str]| -> Vec<&'static str> {
        offered(tools)
            .iter()
            .map(|topic: &&Topic| topic.id)
            .collect()
    };
    assert!(ids(&[]).is_empty());
    assert_eq!(ids(&["artifact_show"]), ["artefakte"]);
    assert_eq!(ids(&["sprint_context"]), ["umsetzungen"]);
    assert_eq!(
        ids(&["verwalter_read_message", "agent_type_get"]),
        ["nachrichten", "vorlagen"]
    );
    assert_eq!(ids(&[TOOL]), Vec::<&str>::new());
    let all = registered_tools();
    assert_eq!(
        ids(&all.iter().map(String::as_str).collect::<Vec<_>>()),
        TOPICS
            .iter()
            .map(|topic: &Topic| topic.id)
            .collect::<Vec<_>>()
    );
}

#[test]
fn the_core_has_at_most_fifteen_lines_as_a_file_and_as_rendered_text() {
    let file = file_text(include_str!("../../resources/anleitung/kern.md"));
    assert!(
        file.lines().count() <= 15,
        "kern.md hat {} Zeilen",
        file.lines().count()
    );
    let rendered = core_text(&all_topics(), CLAUDE, None);
    assert!(
        rendered.lines().count() <= 15,
        "der Kern hat {} Zeilen:\n{rendered}",
        rendered.lines().count()
    );
}

#[test]
fn the_core_lists_the_offered_topics_and_the_lines_the_mode_has() {
    let artifacts_only = offered(&["artifact_list"]);
    let core = core_text(&artifacts_only, CLAUDE, None);
    assert!(core.contains("- artefakte — "), "{core}");
    assert!(!core.contains("- umsetzungen — "), "{core}");
    assert!(
        core.contains("verwalter_anleitung (thema: \"<id>\")"),
        "{core}"
    );
    assert!(
        core.contains("ToolSearch") && core.contains("verwalter_notify_user"),
        "{core}"
    );
    // Ein Endpunkt hat kein ToolSearch, eine Betriebsart ohne Session-Werkzeuge kein `verwalter_notify_user`.
    let endpoint = core_text(
        &all_topics(),
        CoreContext {
            claude: false,
            session_tools: true,
        },
        None,
    );
    assert!(
        !endpoint.contains("ToolSearch") && endpoint.contains("verwalter_notify_user"),
        "{endpoint}"
    );
    let bare = core_text(
        &artifacts_only,
        CoreContext {
            claude: false,
            session_tools: false,
        },
        None,
    );
    assert!(
        !bare.contains("ToolSearch") && !bare.contains("verwalter_notify_user"),
        "{bare}"
    );
    assert!(!bare.ends_with('\n') && !bare.contains('['), "{bare}");
}

#[test]
fn an_addendum_to_the_core_follows_it_below_its_heading() {
    let plain = core_text(&all_topics(), CLAUDE, None);
    let with = core_text(&all_topics(), CLAUDE, Some("\nImmer Deutsch.\n"));
    assert_eq!(
        with,
        format!("{plain}\n\n## Ergänzung des Nutzers\n\nImmer Deutsch.")
    );
    assert_eq!(core_text(&all_topics(), CLAUDE, Some("   ")), plain);
}

#[test]
fn the_views_list_the_core_first_with_the_text_the_agent_gets() {
    let mut addenda = no_addenda();
    addenda.insert(CORE_KEY.to_owned(), "Kurz antworten.".to_owned());
    addenda.insert("artefakte".to_owned(), "   ".to_owned());
    let views = views(&addenda);
    assert_eq!(views.len(), 1 + TOPICS.len());
    assert_eq!(views[0].id, CORE_KEY);
    assert_eq!(views[0].addendum.as_deref(), Some("Kurz antworten."));
    assert_eq!(
        views[0].answer,
        format!(
            "{}\n\n## Ergänzung des Nutzers\n\nKurz antworten.",
            views[0].text
        )
    );
    let artifacts = views
        .iter()
        .find(|view| view.id == "artefakte")
        .expect("artefakte");
    assert_eq!(artifacts.addendum, None);
    assert_eq!(artifacts.answer, artifacts.text);
    assert_eq!(artifacts.tools, ["artifact_list", "artifact_show"]);
}

#[test]
fn an_addendum_for_an_unknown_key_or_over_the_limit_is_refused_with_a_sentence() {
    let message = checked_addendum("unbekannt", "Text").expect_err("unbekannt");
    assert!(
        message.contains("kein Thema der Anleitung") && message.contains("kern, umsetzungen"),
        "{message}"
    );
    let long = "ä".repeat(MAX_ADDENDUM_CHARS + 1);
    let message = checked_addendum("kern", &long).expect_err("zu lang");
    assert!(message.contains("höchstens 8000 Zeichen"), "{message}");
    assert_eq!(
        checked_addendum("kern", &"ä".repeat(MAX_ADDENDUM_CHARS))
            .expect("genau am Limit")
            .map(|text| text.chars().count()),
        Some(MAX_ADDENDUM_CHARS)
    );
}

fn memory_database() -> Database {
    Database::open(Path::new(":memory:")).expect("Datenbank im Speicher")
}

fn set(database: &Database, topic: &str, text: &str) -> Result<BTreeMap<String, String>, String> {
    settings::update(
        database,
        SettingsChange::GuideAddendum {
            topic: topic.to_owned(),
            text: text.to_owned(),
        },
    )
    .map(|saved| saved.guide_addenda)
    .map_err(|error| error.to_string())
}

#[test]
fn an_addendum_survives_a_reload_and_an_empty_text_removes_it() {
    let database = memory_database();
    assert!(
        settings::load(&database)
            .expect("laden")
            .guide_addenda
            .is_empty()
    );
    let saved = set(&database, "kern", "  Antworte kurz.  ").expect("speichern");
    assert_eq!(saved["kern"], "Antworte kurz.");
    set(&database, "umsetzungen", "Plan im Vault.").expect("speichern");
    let loaded = settings::load(&database).expect("laden").guide_addenda;
    assert_eq!(loaded.len(), 2);
    let after = set(&database, "kern", " \n ").expect("entfernen");
    assert!(!after.contains_key("kern") && after.contains_key("umsetzungen"));
    assert!(
        !settings::load(&database)
            .expect("laden")
            .guide_addenda
            .contains_key("kern")
    );
}

#[test]
fn a_refused_addendum_changes_nothing_in_the_stored_settings() {
    let database = memory_database();
    set(&database, "kern", "Bleibt.").expect("speichern");
    assert!(set(&database, "unbekannt", "Text").is_err());
    assert!(set(&database, "kern", &"x".repeat(MAX_ADDENDUM_CHARS + 1)).is_err());
    let loaded = settings::load(&database).expect("laden").guide_addenda;
    assert_eq!(loaded.get("kern").map(String::as_str), Some("Bleibt."));
}

fn codex_caller() -> Caller {
    Caller {
        session_id: "s".to_owned(),
        kind: ProcessKind::Main,
        session_tools: false,
    }
}

#[test]
fn a_codex_caller_sees_only_the_guide_tool_and_the_artifact_tools() {
    let listed = rpc::list(&codex_caller(), &registered().0);
    let mut names: Vec<&str> = listed["tools"]
        .as_array()
        .expect("Liste")
        .iter()
        .filter_map(|tool: &Value| tool["name"].as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        ["artifact_list", "artifact_show", "verwalter_anleitung"]
    );
}

#[test]
fn the_codex_topics_are_the_artifact_topic_only() {
    let ids: Vec<&str> = super::codex_topics()
        .iter()
        .map(|topic: &&Topic| topic.id)
        .collect();
    assert_eq!(ids, ["artefakte"]);
}

#[test]
fn every_description_in_tools_list_ends_with_the_guide_sentence_of_its_topic() {
    let caller = Caller {
        session_id: "s".to_owned(),
        kind: ProcessKind::Main,
        session_tools: true,
    };
    let listed = rpc::list(&caller, &registered().0);
    let tools = listed["tools"].as_array().expect("Liste");
    let mut with_note = 0;
    for tool in tools {
        let name = tool["name"].as_str().expect("Name");
        let description = tool["description"].as_str().expect("Beschreibung");
        match super::topic_of(name) {
            Some(topic) => {
                with_note += 1;
                let note = format!("Anleitung: verwalter_anleitung(thema: \"{}\").", topic.id);
                assert!(description.ends_with(&note), "{name}: {description}");
            }
            None => assert!(!description.contains("Anleitung:"), "{name}"),
        }
    }
    assert!(with_note > 20, "fast jedes Werkzeug hat ein Thema");
}

#[test]
fn a_refusal_names_the_topic_and_a_refused_argument_gets_an_example_for_the_named_tools() {
    let note = super::refusal_note(
        "verwalter_read_message",
        "Das Argument reference fehlt oder ist kein Text.",
    );
    assert!(note.contains("Beispiel: reference: \"msg-63\""), "{note}");
    assert!(
        note.ends_with("Mehr dazu: verwalter_anleitung(thema: \"nachrichten\")"),
        "{note}"
    );
    let other = super::refusal_note(
        "verwalter_read_message",
        "Keine Nachricht mit dieser Referenz.",
    );
    assert!(!other.contains("Beispiel"), "{other}");
    assert!(other.contains("nachrichten"));
    assert_eq!(super::refusal_note(TOOL, "Unbekanntes Thema"), "");
}

#[test]
fn a_refusal_that_starts_with_a_field_of_the_example_gets_the_example_of_its_tool() {
    for (tool, refusal, example) in [
        (
            "implementation_review_station",
            "answer: „annehmen“ gibt es nicht; erlaubt sind accept, return, release",
            "station_id: \"C-5\", answer: \"accept\"",
        ),
        (
            "implementation_complete_station",
            "note: höchstens 1000 Zeichen, nicht 1200",
            "result: \"<eine Zeile>\", note: \"<Bericht an den Master>\"",
        ),
        (
            "implementation_complete_station",
            "result: darf nicht leer sein",
            "result: \"<eine Zeile>\", note: \"<Bericht an den Master>\"",
        ),
    ] {
        let note = super::refusal_note(tool, refusal);
        assert!(note.contains(&format!("Beispiel: {example}")), "{note}");
    }
}
