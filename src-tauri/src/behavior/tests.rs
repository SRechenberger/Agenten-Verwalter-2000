use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::store;
use super::*;
use crate::agent_types::model::AgentTypeInput;
use crate::agents::claude::process::{SpawnOptions, common_args};
use crate::agents::event::{Effort, Mode, ModelId};
use crate::db::Database;
use crate::db::agent_types as agent_type_rows;
use crate::db::behavior as behavior_rows;
use crate::db::migrations;
use crate::db::projects::{self as project_rows, ProjectRow};
use crate::db::sessions::{self as session_rows, SessionRow};
use crate::projects::model::ProjectPriority;
use crate::session_tools::model::SelfRelease;
use crate::settings::{self, model::SettingsChange};
use crate::worktrees::SPRINT_DENIED_TOOLS;

const DEFAULTS: Behavior = Behavior::DEFAULT;

fn overrides(
    style: Option<Style>,
    commit: Option<bool>,
    push: Option<bool>,
    language: Option<Language>,
) -> BehaviorOverrides {
    BehaviorOverrides {
        style,
        commit,
        push,
        language,
        ..BehaviorOverrides::default()
    }
}

// ---- resolve ----

#[test]
fn the_global_level_alone_gives_the_defaults_and_every_source_is_global() {
    let effective = resolve(&DEFAULTS, None, None, None);
    assert_eq!(effective.value, DEFAULTS);
    assert_eq!(
        effective.value,
        Behavior {
            style: Style::Normal,
            vault: true,
            ticket: true,
            commit: true,
            push: true,
            language: Language::De,
        },
        "Vorgaben P11"
    );
    let all_global = BehaviorSources {
        style: Level::Global,
        vault: Level::Global,
        ticket: Level::Global,
        commit: Level::Global,
        push: Level::Global,
        language: Level::Global,
    };
    assert_eq!(effective.sources, all_global);
}

#[test]
fn each_level_alone_sets_exactly_its_fields_and_names_itself_as_source() {
    let set = BehaviorOverrides {
        style: Some(Style::Compact),
        vault: Some(false),
        ticket: Some(false),
        commit: Some(false),
        push: Some(false),
        language: Some(Language::En),
    };
    let expected = Behavior {
        style: Style::Compact,
        vault: false,
        ticket: false,
        commit: false,
        push: false,
        language: Language::En,
    };
    for (level, found) in [
        (Level::Project, resolve(&DEFAULTS, Some(&set), None, None)),
        (Level::AgentType, resolve(&DEFAULTS, None, Some(&set), None)),
        (Level::Session, resolve(&DEFAULTS, None, None, Some(&set))),
    ] {
        assert_eq!(found.value, expected, "{level:?}");
        assert_eq!(
            found.sources,
            BehaviorSources {
                style: level,
                vault: level,
                ticket: level,
                commit: level,
                push: level,
                language: level,
            },
            "{level:?}"
        );
    }
}

#[test]
fn the_narrower_level_wins_per_field() {
    let project = overrides(Some(Style::Compact), Some(false), Some(false), None);
    let agent_type = overrides(Some(Style::Detailed), None, Some(true), None);
    let session = overrides(None, None, Some(false), Some(Language::User));
    let found = resolve(&DEFAULTS, Some(&project), Some(&agent_type), Some(&session));
    assert_eq!(found.value.style, Style::Detailed, "Typ vor Vorhaben");
    assert_eq!(found.sources.style, Level::AgentType);
    assert!(!found.value.commit, "nur das Vorhaben setzt es");
    assert_eq!(found.sources.commit, Level::Project);
    assert!(!found.value.push, "Session vor Typ vor Vorhaben");
    assert_eq!(found.sources.push, Level::Session);
    assert_eq!(found.value.language, Language::User);
    assert_eq!(found.sources.language, Level::Session);
    assert!(found.value.vault, "von keiner Ebene gesetzt: global");
    assert_eq!(found.sources.vault, Level::Global);
}

#[test]
fn a_station_without_type_and_a_sprint_session_without_project_skip_their_level() {
    let project = overrides(Some(Style::Compact), None, None, None);
    let session = overrides(None, Some(false), None, None);
    // Station ohne Typ: Vorhaben und Session wirken, der Typ fehlt.
    let station = resolve(&DEFAULTS, Some(&project), None, Some(&session));
    assert_eq!(station.sources.style, Level::Project);
    assert_eq!(station.sources.commit, Level::Session);
    // Sprint-Session ohne Vorhaben: nur global und Session.
    let sprint = resolve(&DEFAULTS, None, None, Some(&session));
    assert_eq!(sprint.sources.style, Level::Global);
    assert_eq!(sprint.sources.commit, Level::Session);
}

#[test]
fn the_origin_of_the_part_names_the_levels_that_set_a_field() {
    let project = overrides(Some(Style::Compact), None, None, None);
    let agent_type = overrides(None, None, Some(false), None);
    let found = resolve(&DEFAULTS, Some(&project), Some(&agent_type), None);
    assert_eq!(
        origin(&found.sources, Some("developer")),
        "global, Vorhaben, Typ developer"
    );
    let none = resolve(&DEFAULTS, None, None, None);
    assert_eq!(origin(&none.sources, None), "global");
    let own = resolve(&DEFAULTS, None, None, Some(&project));
    assert_eq!(origin(&own.sources, None), "global, Session");
}

// ---- Sätze ----

#[test]
fn every_style_and_every_value_gives_exactly_its_sentence_in_the_fixed_order() {
    let all_on = sentences(&DEFAULTS);
    assert_eq!(
        all_on,
        [
            "Antworte klar und vollständig, ohne Füllsätze.",
            "Schreib am Ende eine Session-Notiz in den Vault; als Master die Retro des Vorhabens.",
            "Halte Story und Tasks im Tracker aktuell.",
            "Committe, wenn alle Prüfungen grün sind.",
            "Pushe nur, wenn dein Auftrag es verlangt.",
            "Antworte auf Deutsch.",
        ]
    );
    let compact = Behavior {
        style: Style::Compact,
        ..DEFAULTS
    };
    assert_eq!(
        sentences(&compact)[0],
        "Antworte knapp: das Ergebnis zuerst, keine Einleitung, keine Wiederholung der Frage. \
         Höchstens drei kurze Absätze, außer der Nutzer bittet um mehr."
    );
    let detailed = Behavior {
        style: Style::Detailed,
        ..DEFAULTS
    };
    assert_eq!(
        sentences(&detailed)[0],
        "Erkläre deine Schritte und Gründe ausführlich und nenne Wege, die du verworfen hast."
    );
    let all_off = Behavior {
        style: Style::Normal,
        vault: false,
        ticket: false,
        commit: false,
        push: false,
        language: Language::En,
    };
    assert_eq!(
        sentences(&all_off)[1..],
        [
            "Schreib keine Notizen in den Vault.",
            "Ändere keine Tickets im Tracker.",
            "Committe nicht; git commit ist gesperrt.",
            "Pushe nicht; git push ist gesperrt.",
            "Answer in English.",
        ]
    );
    let user = Behavior {
        language: Language::User,
        ..DEFAULTS
    };
    assert_eq!(
        sentences(&user)[5],
        "Antworte in der Sprache, in der der Nutzer schreibt."
    );
}

#[test]
fn the_part_text_is_one_sentence_per_line() {
    let text = text(&DEFAULTS);
    assert_eq!(text.lines().count(), 6);
    assert_eq!(text.lines().next(), Some(sentences(&DEFAULTS)[0]));
    assert!(!text.ends_with('\n'));
}

// ---- Sperren ----

#[test]
fn commit_off_and_push_off_deny_the_rules_of_p9_and_on_denies_nothing() {
    assert!(denied_tools(&DEFAULTS).is_empty(), "an: keine Sperre");
    let commit_off = Behavior {
        commit: false,
        ..DEFAULTS
    };
    assert_eq!(
        denied_tools(&commit_off),
        [
            "Bash(git commit:*)",
            "Bash(git -C * commit)",
            "Bash(git -C * commit *)"
        ]
    );
    let push_off = Behavior {
        push: false,
        ..DEFAULTS
    };
    assert_eq!(
        denied_tools(&push_off),
        [
            "Bash(git push:*)",
            "Bash(git -C * push)",
            "Bash(git -C * push *)"
        ]
    );
    let both = Behavior {
        commit: false,
        push: false,
        ..DEFAULTS
    };
    assert_eq!(denied_tools(&both).len(), 6);
}

fn spawn_options(allowed_rules: Vec<String>) -> SpawnOptions {
    SpawnOptions {
        exe: PathBuf::from("claude"),
        leading_args: Vec::new(),
        cwd: PathBuf::from("."),
        session_id: "sperren".to_owned(),
        resume: false,
        model: ModelId::Sonnet,
        codex_model: None,
        effort: Effort::High,
        mode: Mode::Auto,
        add_dirs: Vec::new(),
        allowed_rules,
        local: None,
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

fn disallowed_of(rules: Vec<String>) -> Vec<String> {
    let options = spawn_options(rules);
    let mut command = crate::processes::command("claude");
    common_args(&mut command, &options, "default").expect("passt ins Budget");
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let mut deny = crate::agents::claude::process::rules_in_settings(&args, "deny");
    // Das Selbstverbot der Regeldatei steht am Ende und gehört nicht zu den Sperren der Regeln.
    let folder = options.rules_file.parent().expect("Ordner der Regeldatei");
    let own = format!("Edit({}/**)", crate::worktrees::rule_path(folder));
    assert_eq!(deny.pop(), Some(own));
    deny
}

// Hauptprozess und Nebenfrage setzen ihre Argumente beide mit `common_args` (ADR 044): Eine Sperre,
// die dort in `deny` der Regeldatei steht, gilt für beide.
#[test]
fn commit_off_and_push_off_reach_disallowed_tools_of_the_shared_arguments_and_on_adds_none() {
    let off = Behavior {
        commit: false,
        push: false,
        ..DEFAULTS
    };
    let disallowed = disallowed_of(with_denials(Vec::new(), &off));
    for rule in COMMIT_DENIED_TOOLS.iter().chain(&PUSH_DENIED_TOOLS) {
        assert!(disallowed.iter().any(|found| found == rule), "{rule}");
    }
    assert!(
        disallowed_of(with_denials(Vec::new(), &DEFAULTS)).is_empty(),
        "an: keine Sperre"
    );
}

#[test]
fn in_a_sprint_the_push_denial_is_listed_once_next_to_the_sprint_denials() {
    let sprint: Vec<String> = crate::worktrees::deny_rules(&SPRINT_DENIED_TOOLS);
    let push_off = Behavior {
        push: false,
        ..DEFAULTS
    };
    let rules = with_denials(sprint.clone(), &push_off);
    assert_eq!(
        rules.len(),
        sprint.len(),
        "Push steht schon in den Sprint-Sperren: kein Doppel"
    );
    let both = with_denials(
        sprint.clone(),
        &Behavior {
            commit: false,
            push: false,
            ..DEFAULTS
        },
    );
    assert_eq!(both.len(), sprint.len() + COMMIT_DENIED_TOOLS.len());
    let mut unique = both.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), both.len(), "keine Regel doppelt");
    assert!(
        disallowed_of(both)
            .iter()
            .any(|rule| rule == "Bash(gh pr merge:*)"),
        "die Sprint-Sperre bleibt neben der des Verhaltens"
    );
}

// ---- Hinweis ----

#[test]
fn no_difference_gives_no_hint() {
    assert_eq!(hint_text(&DEFAULTS, &DEFAULTS), None);
}

#[test]
fn a_changed_rule_gives_the_header_and_only_its_sentence_each_on_its_own_line() {
    let now = Behavior {
        style: Style::Compact,
        ticket: false,
        ..DEFAULTS
    };
    assert_eq!(
        hint_text(&DEFAULTS, &now).as_deref(),
        Some(
            "⚙ Hinweis des Verwalters: Ab jetzt gilt für diese Session:\n\
             Antworte knapp: das Ergebnis zuerst, keine Einleitung, keine Wiederholung der Frage. \
             Höchstens drei kurze Absätze, außer der Nutzer bittet um mehr.\n\
             Ändere keine Tickets im Tracker."
        )
    );
}

#[test]
fn the_hint_goes_before_the_message_but_after_a_skill_call_or_a_session_header() {
    assert_eq!(
        with_hint("Mach weiter.".to_owned(), Some("H")),
        "H\n\nMach weiter."
    );
    assert_eq!(with_hint("Mach weiter.".to_owned(), None), "Mach weiter.");
    assert_eq!(
        with_hint("/skill msg-1".to_owned(), Some("H")),
        "/skill msg-1\n\nH"
    );
    assert_eq!(
        with_hint(
            "[Nachricht von Session 2 „x“, ID y]\nText".to_owned(),
            Some("H")
        ),
        "[Nachricht von Session 2 „x“, ID y]\nText\n\nH"
    );
}

#[test]
fn a_changed_lock_asks_for_a_restart_and_a_changed_style_does_not() {
    let commit_off = Behavior {
        commit: false,
        ..DEFAULTS
    };
    let push_off = Behavior {
        push: false,
        ..DEFAULTS
    };
    let style = Behavior {
        style: Style::Compact,
        vault: false,
        ..DEFAULTS
    };
    assert!(locks_differ(&DEFAULTS, &commit_off));
    assert!(locks_differ(&DEFAULTS, &push_off));
    assert!(!locks_differ(&DEFAULTS, &style));
    assert!(!locks_differ(&commit_off, &commit_off));
}

// ---- Datenbank ----

fn memory_database() -> Database {
    Database::open(Path::new(":memory:")).expect("Datenbank im Speicher")
}

fn project_row(id: &str) -> ProjectRow {
    ProjectRow {
        id: id.to_owned(),
        name: "Vorhaben".to_owned(),
        created_at: 1.0,
        tldr: None,
        tldr_at: None,
        tldr_sources: None,
        name_auto: false,
        self_release: SelfRelease::OFF,
        group_id: None,
        priority: ProjectPriority::Normal,
        position: 0,
    }
}

fn session_row(id: &str, project_id: &str) -> SessionRow {
    use crate::sessions::model::SessionStatus;
    SessionRow {
        id: id.to_owned(),
        name: "Session".to_owned(),
        status: SessionStatus::Paused,
        model: ModelId::Sonnet,
        effort: Effort::High,
        mode: Mode::Auto,
        created_at: 1.0,
        running_ms: 0.0,
        context_used: 0,
        context_window: 0,
        has_agent_history: false,
        workspace_dir: Some("w".to_owned()),
        scratchpad_dir: None,
        project_id: Some(project_id.to_owned()),
        sprint_id: None,
        number: 1,
        tldr: None,
        tldr_at: None,
        tldr_seq: None,
        last_activity_at: 1.0,
        seen_at: 1.0,
        handoff_line: None,
        chrome: false,
        codex_model: None,
        prompt_cache: None,
        name_auto: true,
        inquiry_of: None,
        agent_prompt: None,
        answer_at: None,
        answer_excerpt: None,
        answer_kind: None,
        answer_line: None,
        card_dismissed_at: None,
        endpoint: None,
    }
}

// Ein Vorhaben `p` mit der Session `s`.
fn world() -> Database {
    let database = memory_database();
    database
        .with(|connection| {
            project_rows::insert(connection, &project_row("p"))?;
            session_rows::upsert(connection, &session_row("s", "p"))
        })
        .expect("Vorhaben und Session");
    database
}

fn rules(database: &Database) -> Behavior {
    database
        .with(|connection| store::rules(connection, "s", Some("p")))
        .expect("Regeln")
        .effective
        .value
}

fn pending(database: &Database) -> Option<String> {
    let now = rules(database);
    database
        .with(|connection| store::pending_hint(connection, "s", &now))
        .expect("Hinweis")
}

fn start(database: &Database) {
    let now = rules(database);
    database
        .with(|connection| store::record_start(connection, "s", Vec::new(), &now))
        .expect("Start aufgezeichnet");
}

#[test]
fn a_changed_session_rule_and_a_changed_project_rule_each_give_a_hint_with_their_sentence() {
    let database = world();
    start(&database);
    assert_eq!(pending(&database), None, "kein Unterschied: kein Hinweis");
    database
        .with(|connection| {
            behavior_rows::set_session(
                connection,
                "s",
                &overrides(Some(Style::Compact), None, None, None),
            )
        })
        .expect("Session");
    let hint = pending(&database).expect("Hinweis der Session");
    assert!(hint.starts_with("⚙ Hinweis des Verwalters: Ab jetzt gilt für diese Session:\n"));
    assert!(hint.contains("Antworte knapp"));
    database
        .with(|connection| {
            behavior_rows::set_session(connection, "s", &BehaviorOverrides::default())?;
            behavior_rows::set_project(
                connection,
                "p",
                &overrides(None, None, None, Some(Language::En)),
            )
        })
        .expect("Vorhaben");
    let hint = pending(&database).expect("Hinweis des Vorhabens");
    assert!(hint.ends_with("\nAnswer in English."), "{hint}");
}

#[test]
fn after_a_hint_the_recorded_rules_are_current_and_the_hints_grow_by_one() {
    let database = world();
    start(&database);
    database
        .with(|connection| {
            behavior_rows::set_session(
                connection,
                "s",
                &overrides(None, None, None, Some(Language::En)),
            )
        })
        .expect("Session");
    let now = rules(&database);
    let hint = pending(&database).expect("Hinweis");
    database
        .with(|connection| store::record_hint(connection, "s", &hint, &now))
        .expect("aufgezeichnet");
    let record = database
        .with(|connection| behavior_rows::record(connection, "s"))
        .expect("lesbar")
        .expect("Aufzeichnung");
    assert_eq!(record.rules, now, "rules ist aktuell");
    assert_eq!(record.hints.len(), 1, "hints um einen länger");
    assert_eq!(record.hints[0].text, hint);
    assert_eq!(
        pending(&database),
        None,
        "der Hinweis kommt nicht noch einmal"
    );
}

#[test]
fn a_new_start_resets_the_hints_and_records_the_parts_and_the_rules() {
    let database = world();
    start(&database);
    let now = rules(&database);
    database
        .with(|connection| store::record_hint(connection, "s", "H", &now))
        .expect("Hinweis");
    let part = PromptPart::new("Verhalten", "global", text(&now));
    let commit_off = Behavior {
        commit: false,
        ..now
    };
    database
        .with(|connection| store::record_start(connection, "s", vec![part.clone()], &commit_off))
        .expect("neuer Start");
    let record = database
        .with(|connection| behavior_rows::record(connection, "s"))
        .expect("lesbar")
        .expect("Aufzeichnung");
    assert!(record.hints.is_empty());
    assert_eq!(record.parts, [part]);
    assert_eq!(
        record.rules, commit_off,
        "der neue Prozess kennt die neuen Regeln: kein Hinweis"
    );
    assert_eq!(hint_text(&record.rules, &commit_off), None);
}

#[test]
fn the_type_of_a_station_gives_its_level_and_a_session_without_station_skips_it() {
    let database = world();
    let input = AgentTypeInput {
        name: "developer".to_owned(),
        description: "Setzt den Brief um.".to_owned(),
        stages: Vec::new(),
        model: None,
        effort: None,
        endpoint: None,
        prompt: String::new(),
        files: Vec::new(),
        skills: Vec::new(),
        behavior: Some(overrides(None, Some(false), None, None)),
    };
    database
        .with(|connection| agent_type_rows::insert(connection, "t", &input).map(|_| ()))
        .expect("Typ");
    let without_station = database
        .with(|connection| store::rules(connection, "s", Some("p")))
        .expect("Regeln");
    assert!(
        without_station.effective.value.commit,
        "keine Station: keine Ebene Typ"
    );
    assert_eq!(without_station.agent_type, None);
    database
        .with(|connection| {
            connection.execute_batch(
                "INSERT INTO implementations (id, project_id, name, created_at) VALUES ('i', 'p', 'U', 1.0); \
                 INSERT INTO implementation_phases (id, implementation_id, position, key, title) \
                 VALUES ('ph', 'i', 0, 'k', 'P'); \
                 INSERT INTO implementation_stations (id, phase_id, position, stage, session_id, agent_used) \
                 VALUES ('st', 'ph', 0, 'Umsetzung', 's', 'Developer');",
            )?;
            Ok(())
        })
        .unwrap_or_else(|error| panic!("Station: {error}"));
    let station = database
        .with(|connection| store::rules(connection, "s", Some("p")))
        .expect("Regeln");
    assert!(!station.effective.value.commit, "der Typ sperrt Committen");
    assert_eq!(station.effective.sources.commit, Level::AgentType);
    assert_eq!(station.agent_type.as_deref(), Some("developer"));
    assert_eq!(station.origin(), "global, Typ developer");
}

// ---- Ablage ----

#[test]
fn migration_51_adds_the_four_columns_to_a_database_of_version_50() {
    let mut connection = Connection::open_in_memory().expect("Datenbank");
    connection
        .execute_batch("PRAGMA foreign_keys = ON")
        .expect("Fremdschlüssel");
    for script in migrations::first(50) {
        connection.execute_batch(script).expect("alte Migration");
    }
    connection
        .execute_batch("PRAGMA user_version = 50")
        .expect("Version 50");
    project_rows::insert(&connection, &project_row("p")).expect("Vorhaben vor der Migration");
    session_rows::upsert(&connection, &session_row("s", "p")).expect("Session vor der Migration");
    assert!(
        connection.prepare("SELECT behavior FROM projects").is_err(),
        "vor der Migration gibt es die Spalte nicht"
    );
    migrations::run(&mut connection).expect("Migration 51");
    for (table, column) in [
        ("projects", "behavior"),
        ("agent_types", "behavior"),
        ("sessions", "behavior"),
        ("sessions", "system_prompt"),
    ] {
        let found: i64 = connection
            .query_row(
                &format!(
                    "SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name = '{column}'"
                ),
                [],
                |row| row.get(0),
            )
            .expect("Spalten");
        assert_eq!(found, 1, "{table}.{column}");
    }
    assert_eq!(
        behavior_rows::project(&connection, "p").expect("lesbar"),
        None,
        "Bestand erbt alles (NULL)"
    );
    assert_eq!(
        behavior_rows::record(&connection, "s").expect("lesbar"),
        None
    );
}

#[test]
fn behavior_survives_saving_and_loading_on_every_level() {
    let database = world();
    let global = Behavior {
        style: Style::Detailed,
        push: false,
        language: Language::User,
        ..DEFAULTS
    };
    let saved = settings::update(&database, SettingsChange::Behavior { value: global })
        .expect("global gespeichert");
    assert_eq!(saved.behavior, global);
    assert_eq!(settings::load(&database).expect("laden").behavior, global);
    let project = overrides(Some(Style::Compact), None, Some(true), None);
    let session = overrides(None, Some(false), None, Some(Language::De));
    let agent_type = overrides(None, None, Some(false), None);
    let input = AgentTypeInput {
        name: "tester".to_owned(),
        description: "Prüft.".to_owned(),
        stages: Vec::new(),
        model: None,
        effort: None,
        endpoint: None,
        prompt: String::new(),
        files: Vec::new(),
        skills: Vec::new(),
        behavior: Some(agent_type),
    };
    let saved_type = database
        .with(|connection| agent_type_rows::insert(connection, "t", &input))
        .expect("Typ gespeichert");
    assert_eq!(
        saved_type.agent_type.expect("angelegt").behavior,
        Some(agent_type)
    );
    database
        .with(|connection| {
            behavior_rows::set_project(connection, "p", &project)?;
            behavior_rows::set_session(connection, "s", &session)
        })
        .expect("gespeichert");
    database
        .with(|connection| {
            assert_eq!(behavior_rows::project(connection, "p")?, Some(project));
            assert_eq!(behavior_rows::session(connection, "s")?, Some(session));
            assert_eq!(
                agent_type_rows::list(connection)?[0].behavior,
                Some(agent_type)
            );
            Ok(())
        })
        .expect("geladen");
}

#[test]
fn empty_overrides_store_null_on_every_level() {
    let database = world();
    let input = AgentTypeInput {
        name: "leer".to_owned(),
        description: "Leer.".to_owned(),
        stages: Vec::new(),
        model: None,
        effort: None,
        endpoint: None,
        prompt: String::new(),
        files: Vec::new(),
        skills: Vec::new(),
        behavior: Some(BehaviorOverrides::default()),
    };
    database
        .with(|connection| {
            agent_type_rows::insert(connection, "t", &input)?;
            behavior_rows::set_project(
                connection,
                "p",
                &overrides(Some(Style::Compact), None, None, None),
            )?;
            behavior_rows::set_session(
                connection,
                "s",
                &overrides(Some(Style::Compact), None, None, None),
            )?;
            // Wieder leer: NULL, nicht `{}`.
            behavior_rows::set_project(connection, "p", &BehaviorOverrides::default())?;
            behavior_rows::set_session(connection, "s", &BehaviorOverrides::default())?;
            for (table, id) in [("projects", "p"), ("sessions", "s"), ("agent_types", "t")] {
                let stored: Option<String> = connection.query_row(
                    &format!("SELECT behavior FROM {table} WHERE id = '{id}'"),
                    [],
                    |row| row.get(0),
                )?;
                assert_eq!(stored, None, "{table}");
            }
            assert_eq!(agent_type_rows::list(connection)?[0].behavior, None);
            Ok(())
        })
        .expect("NULL");
}

#[test]
fn an_old_json_without_fields_reads_as_inherit_all() {
    assert_eq!(
        behavior_rows::overrides_from_column(Some("{}".to_owned())),
        None
    );
    assert_eq!(behavior_rows::overrides_from_column(None), None);
    assert_eq!(
        behavior_rows::overrides_from_column(Some("kaputt".to_owned())),
        None,
        "ein unlesbarer Text erbt alles"
    );
    assert_eq!(
        behavior_rows::overrides_from_column(Some(r#"{"push":false}"#.to_owned())),
        Some(overrides(None, None, Some(false), None))
    );
    let parsed: BehaviorOverrides = serde_json::from_str("{}").expect("leer");
    assert!(parsed.is_empty());
    assert_eq!(
        serde_json::to_string(&parsed).expect("JSON"),
        "{}",
        "ohne null-Felder (ts optional)"
    );
}

#[test]
fn a_missing_behavior_setting_loads_the_defaults() {
    let database = memory_database();
    assert_eq!(settings::load(&database).expect("laden").behavior, DEFAULTS);
}

// ---- Systemprompt ----

#[test]
fn the_behavior_part_follows_the_core_and_precedes_the_scratchpad_in_every_mode() {
    let mut options = spawn_options(Vec::new());
    options.session_id = "teil".to_owned();
    options.scratchpad = Some(PathBuf::from("pad"));
    options.verwalter_mcp = Some(crate::mcp_access::VerwalterMcp {
        config: PathBuf::new(),
        token: Some(String::new()),
    });
    set_prompt_part("teil", &DEFAULTS, "global");
    let titles = |options: &SpawnOptions| -> Vec<String> {
        crate::agents::claude::process::prompt_parts(options)
            .into_iter()
            .map(|part| part.title)
            .collect()
    };
    let with_core = titles(&options);
    assert_eq!(
        with_core[..3],
        ["Kern der Anleitung", "Verhalten", "Scratchpad"]
    );
    // Ohne Verwalter-MCP (kein Kern) steht Verhalten vorn.
    options.verwalter_mcp = None;
    assert_eq!(titles(&options)[..2], ["Verhalten", "Scratchpad"]);
    let part = prompt_part("teil").expect("gemerkt");
    assert_eq!(part.origin, "global");
    assert_eq!(part.text, text(&DEFAULTS));
}

#[test]
fn the_preview_of_a_new_session_carries_the_global_rules() {
    let global = Behavior {
        style: Style::Compact,
        ..DEFAULTS
    };
    let parts = crate::agents::claude::process::preview_parts(&global);
    let part = parts
        .iter()
        .find(|part| part.title == "Verhalten")
        .expect("Teil");
    assert_eq!(part.text, text(&global));
    assert_eq!(part.origin, "global");
    assert_eq!(parts[0].title, "Kern der Anleitung");
}

#[test]
fn known_rules_are_the_recorded_rules_and_missing_without_a_record() {
    let database = world();
    let known = |database: &Database| {
        database
            .with(|connection| store::known_rules(connection, "s"))
            .expect("Regeln des Agenten")
    };
    assert_eq!(known(&database), None, "ohne Aufzeichnung fehlt das Feld");
    start(&database);
    assert_eq!(known(&database), Some(rules(&database)));
}
