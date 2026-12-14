//! Worktrees für Agenten (ADR 093): wem die Werkzeuge gehören, ihre Antworten, die Regeln einer Session und der
//! Worktree einer Station beim Start, mit Wegwerf-Repository und eigenem Bare-Remote.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::super::{process_rules, rules_of};
use super::*;
use crate::agents::claude::process::{SpawnOptions, common_args};
use crate::agents::event::{Effort, Mode, ModelId};
use crate::db::Database;
use crate::endpoints::model::EndpointChoice;
use crate::implementation::model::{PhaseInput, PlanEdit, StationAddition, StationState};
use crate::implementation::schedule;
use crate::remote::RemoteControl;
use crate::sessions::model::SessionStatus;
use crate::settings::model::WorktreeLocation;
use crate::worktrees::space::GB;
use crate::worktrees::test_support::{Fixture, fixture, git, plenty, set_location};
use crate::worktrees::{WORKTREE_DENIED_TOOLS, tool_denials, write_denials};

fn repository(fixture: &Fixture) -> SessionRepository {
    SessionRepository {
        name: "repo".to_owned(),
        repository_path: fixture.repo.clone(),
        base_ref: "dev".to_owned(),
        base_commit: git(&fixture.repo, &["rev-parse", "HEAD"]),
        checkout: RepositoryCheckout::Main,
    }
}

/// Vorhaben `p` mit dem Master `m` (keine Station) und dem Repository der Wegwerf-Welt.
fn registry_for(fixture: &Fixture) -> SessionRegistry {
    let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
    let registry = SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()));
    registry
        .database
        .with(|connection| {
            connection.execute_batch("PRAGMA foreign_keys = OFF")?;
            Ok(())
        })
        .expect("Schlüssel");
    registry.add_session_for_test("m", "p", SessionStatus::Completed);
    set_repositories(&registry, "m", fixture);
    // Die Erwartungen dieser Tests nennen `<Repository>-wt-<Branch>`; die Ablage im Repository belegen die Tests
    // mit `registry_in_repository`.
    set_location(&registry.database, WorktreeLocation::BesideRepository);
    registry
}

fn registry_in_repository(fixture: &Fixture) -> SessionRegistry {
    let registry = registry_for(fixture);
    set_location(&registry.database, WorktreeLocation::InRepository);
    registry
}

fn set_repositories(registry: &SessionRegistry, session_id: &str, fixture: &Fixture) {
    *registry
        .get(session_id)
        .expect("Session")
        .repositories
        .write()
        .expect("Sperre") = vec![repository(fixture)];
}

fn tiny(_: &Path) -> io::Result<SpaceReading> {
    Ok((GB, 100 * GB, "test".to_owned()))
}

/// Umsetzung `i` im Vorhaben `p` mit Master `m` und der Station `s` („a-1 · Umsetzung“) mit diesem Feld.
fn plan_with(registry: &SessionRegistry, worktree: &str) {
    registry
        .database
        .with(|connection| {
            connection.execute_batch(&format!(
                "INSERT INTO projects (id, name, created_at) VALUES ('p', 'V', 1.0); \
                 INSERT INTO implementations (id, project_id, name, created_at, master_session_id) \
                 VALUES ('i', 'p', 'U', 1.0, 'm'); \
                 INSERT INTO implementation_phases (id, implementation_id, position, key, title) \
                 VALUES ('ph', 'i', 0, 'a', 'A'); \
                 INSERT INTO implementation_stations (id, phase_id, position, stage, plan_id, worktree) \
                 VALUES ('s', 'ph', 0, 'Umsetzung', 'a-1', '{worktree}')"
            ))?;
            Ok(())
        })
        .expect("Plan");
}

fn station_view(registry: &SessionRegistry, station_id: &str) -> (ImplementationView, StationView) {
    let view = registry.implementation_view("i").expect("Umsetzung");
    let station = view
        .phases
        .iter()
        .flat_map(|phase| phase.stations.iter())
        .find(|station| station.id == station_id)
        .expect("Station")
        .clone();
    (view, station)
}

#[test]
fn a_station_is_not_offered_the_worktree_tools() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    registry.add_station_session_for_test("st", "p", "i", SessionStatus::Completed);
    assert_eq!(registry.worktree_tool_project("m").as_deref(), Some("p"));
    assert_eq!(registry.worktree_tool_project("st"), None);
    assert!(ONLY_NON_STATIONS.contains("Feld worktree"));
}

#[test]
fn a_child_master_in_a_sprint_may_request_a_worktree() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    // Der Kind-Master hängt über `child_master_session_id` an der Sprint-Station, nie über `session_id` (D9):
    // In seinem Vorhaben ist er keine Station.
    registry
        .database
        .with(|connection| {
            connection.execute_batch(
                "INSERT INTO sprints (id, title, started, workspace, created_at) \
                 VALUES ('sp', 'Sprint', 1, 'w', '2026-12-04'); \
                 INSERT INTO projects (id, name, created_at, sprint_id) VALUES ('p', 'V', 1.0, 'sp'); \
                 INSERT INTO implementations (id, sprint_id, name, created_at) VALUES ('si', 'sp', 'S', 1.0); \
                 INSERT INTO implementation_phases (id, implementation_id, position, key, title) \
                 VALUES ('sph', 'si', 0, 'v', 'V'); \
                 INSERT INTO implementation_stations (id, phase_id, position, stage, plan_id, kind, \
                     project_name, child_project_id, child_master_session_id) \
                 VALUES ('ss', 'sph', 0, 'Vorhaben', 'v-1', 'project', 'V', 'p', 'm')",
            )?;
            Ok(())
        })
        .expect("Sprint");
    assert_eq!(registry.worktree_tool_project("m").as_deref(), Some("p"));
    let (answer, changed) =
        registry.request_worktree_by_tool("p", "m", "repo", "feat/kind", None, &plenty);
    assert!(changed);
    assert!(answer.expect("angelegt").starts_with("Pfad: "));
}

#[test]
fn a_granted_request_names_path_branch_setup_space_and_write_right() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let (answer, changed) =
        registry.request_worktree_by_tool("p", "m", "repo", "feat/neu", None, &plenty);
    assert!(changed);
    let folder = fixture.repo.with_file_name("repo-wt-feat-neu");
    assert_eq!(
        answer.expect("angelegt"),
        format!(
            "Pfad: {}\nBranch: neu von origin/dev\nEinrichten: kein Befehl eingestellt\n\
             Platz: 1000,0 GB frei, Bedarf ≈ 10,0 GB\n\
             Schreibrecht: ab deinem nächsten Zug, wenn die Regeln neu gebildet sind, auch mit Claude; bis dahin ist der Ordner gesperrt. Eine Station nur, wenn der Plan ihn im Feld worktree nennt.",
            folder.display()
        )
    );
    let (again, changed) =
        registry.request_worktree_by_tool("p", "m", "repo", "feat/neu", None, &plenty);
    assert!(!changed, "schon angelegt ändert nichts");
    assert_eq!(
        again.expect("schon angelegt"),
        format!(
            "Pfad: {}\nBranch: schon angelegt\n\
             Schreibrecht: ab deinem nächsten Zug, wenn die Regeln neu gebildet sind, auch mit Claude; bis dahin ist der Ordner gesperrt. Eine Station nur, wenn der Plan ihn im Feld worktree nennt.",
            folder.display()
        )
    );
}

#[test]
fn a_granted_request_in_the_repository_names_the_write_right_from_the_next_turn() {
    let fixture = fixture();
    let registry = registry_in_repository(&fixture);
    let in_repository = "\nSchreibrecht: unter .worktrees/ ab deinem nächsten Zug, wenn die Regeln neu gebildet \
         sind, auch mit Claude; bis dahin ist der Ordner gesperrt. Eine Station nur, wenn der Plan ihn im Feld \
         worktree nennt.";
    let request = |branch: &str| {
        registry
            .request_worktree_by_tool("p", "m", "repo", branch, None, &plenty)
            .0
            .expect("angelegt")
    };
    let folder = fixture.repo.join(".worktrees").join("feat-neu");
    for branch_line in ["Branch: neu von origin/dev", "Branch: schon angelegt"] {
        let answer = request("feat/neu");
        assert!(
            answer.starts_with(&format!("Pfad: {}\n{branch_line}\n", folder.display())),
            "{answer}"
        );
        assert!(answer.ends_with(in_repository), "{answer}");
    }
    // Die Zeile folgt dem Ort des Worktrees, nicht der Einstellung.
    set_location(&registry.database, WorktreeLocation::BesideRepository);
    assert!(request("feat/neu").ends_with(in_repository));
    let beside = request("feat/daneben");
    assert!(beside.ends_with(&format!("\n{WRITE_RIGHT}")), "{beside}");
    set_location(&registry.database, WorktreeLocation::InRepository);
    assert!(request("feat/daneben").ends_with(&format!("\n{WRITE_RIGHT}")));
}

fn permission_for(tool: &str, path: &Path) -> AgentEvent {
    AgentEvent::QuestionAsked {
        request_id: "r".to_owned(),
        question_kind: QuestionKind::Permission,
        questions: Vec::new(),
        tool: tool.to_owned(),
        reason_type: Some("workingDir".to_owned()),
        input: serde_json::json!({ "file_path": path.to_string_lossy() }),
    }
}

#[test]
fn a_write_in_a_worktree_of_the_project_is_answered_at_once_only_for_a_non_station() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let (answer, _) =
        registry.request_worktree_by_tool("p", "m", "repo", "feat/neu", None, &plenty);
    answer.expect("angelegt");
    let folder = fixture.repo.with_file_name("repo-wt-feat-neu");
    let session = registry.get("m").expect("Session");
    let mut state = session.lock();
    let is_allowed = |state: &SessionState, tool: &str, path: &Path| {
        matches!(
            allow_write_now(&session, state, permission_for(tool, path)),
            AgentEvent::SessionToolPermission { .. }
        )
    };
    assert!(is_allowed(&state, "Edit", &folder.join("a.txt")));
    assert!(is_allowed(
        &state,
        "Write",
        &folder.join("neu").join("b.txt")
    ));
    // Der Haupt-Checkout bleibt nur lesbar, ein anderes Werkzeug fragt weiter.
    assert!(!is_allowed(&state, "Edit", &fixture.repo.join("a.txt")));
    assert!(!is_allowed(&state, "Bash", &folder.join("a.txt")));
    // Eine Frage an den Nutzer („AskUser“) bleibt, was sie ist.
    let mut ask = permission_for("Edit", &folder.join("a.txt"));
    if let AgentEvent::QuestionAsked { question_kind, .. } = &mut ask {
        *question_kind = QuestionKind::AskUser;
    }
    assert!(matches!(
        allow_write_now(&session, &state, ask),
        AgentEvent::QuestionAsked { .. }
    ));
    // Im Modus Plan fragt die Kommandozeile bewusst.
    state.mode = Mode::Plan;
    assert!(!is_allowed(&state, "Edit", &folder.join("a.txt")));
    state.mode = Mode::Auto;
    assert!(is_allowed(&state, "Edit", &folder.join("a.txt")));
    // Eine Station schreibt nur, was ihr Plan nennt: ihre Abfrage geht an den Nutzer.
    state.station_of = Some("i".to_owned());
    assert!(!is_allowed(&state, "Edit", &folder.join("a.txt")));
}

/// Ein Vorhaben mit dem aktiven Worktree `repo-wt-feat-neu` und der Session `m` (Claude, keine Station).
fn answer_of_write_now(
    mutate: impl FnOnce(&mut SessionState),
    event: impl FnOnce(&Path) -> AgentEvent,
) -> bool {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let (answer, _) =
        registry.request_worktree_by_tool("p", "m", "repo", "feat/neu", None, &plenty);
    answer.expect("angelegt");
    let folder = fixture.repo.with_file_name("repo-wt-feat-neu");
    let session = registry.get("m").expect("Session");
    let mut state = session.lock();
    mutate(&mut state);
    matches!(
        allow_write_now(&session, &state, event(&folder.join("a.txt"))),
        AgentEvent::SessionToolPermission { .. }
    )
}

#[test]
fn only_a_claude_session_gets_the_write_answered_at_once() {
    let ask = |path: &Path| permission_for("Edit", path);
    assert!(answer_of_write_now(|_| {}, ask), "Claude antwortet sofort");
    // Codex meldet eine Dateiänderung als „Edit“ mit nur der ersten Datei; Autark und Endpunkt fragen mit
    // eigenen Regeln: bei ihnen entscheidet weiter der Nutzer.
    assert!(!answer_of_write_now(
        |state| state.process_provider = Provider::Codex,
        ask
    ));
    assert!(!answer_of_write_now(
        |state| {
            state.process_provider = Provider::Endpoint(EndpointChoice {
                endpoint_id: "e".to_owned(),
                model: "qwen3".to_owned(),
            });
        },
        ask
    ));
}

#[test]
fn only_the_reason_working_dir_gets_the_write_answered_at_once() {
    let with_reason = |reason: Option<&'static str>| {
        answer_of_write_now(
            |_| {},
            |path: &Path| {
                // `safetyCheck` gilt für sensible Pfade: derselbe Worktree, aber `<wt>/.envrc`.
                let path = if reason == Some("safetyCheck") {
                    path.with_file_name(".envrc")
                } else {
                    path.to_path_buf()
                };
                let mut event = permission_for("Edit", &path);
                if let AgentEvent::QuestionAsked { reason_type, .. } = &mut event {
                    *reason_type = reason.map(str::to_owned);
                }
                event
            },
        )
    };
    assert!(with_reason(Some("workingDir")));
    // Sensible Pfade (`<wt>/.envrc`, `.cargo`, `.git`) fragt die Kommandozeile auch mit der Regel des nächsten
    // Starts; ebenso eine `ask`-Regel des Nutzers.
    assert!(!with_reason(Some("safetyCheck")));
    assert!(!with_reason(Some("rule")));
    assert!(!with_reason(Some("mode")));
    assert!(!with_reason(None), "ohne Grund fragt der Nutzer");
}

#[test]
fn the_active_worktree_of_another_project_is_not_answered_at_once() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    registry.add_session_for_test("n", "q", SessionStatus::Completed);
    set_repositories(&registry, "n", &fixture);
    let (answer, _) =
        registry.request_worktree_by_tool("q", "n", "repo", "feat/fremd", None, &plenty);
    answer.expect("im anderen Vorhaben angelegt");
    let own = fixture.repo.with_file_name("repo-wt-feat-fremd");
    assert!(own.exists());
    // Dieselbe Datenbank: Für `m` (Vorhaben `p`) zählt nur, was `p` gehört.
    let session = registry.get("m").expect("Session");
    let state = session.lock();
    assert!(matches!(
        allow_write_now(&session, &state, permission_for("Edit", &own.join("a.txt"))),
        AgentEvent::QuestionAsked { .. }
    ));
    // Der andere Master darf dort sofort schreiben: der Test greift also nicht nur ins Leere.
    let other = registry.get("n").expect("Session");
    let other_state = other.lock();
    assert!(matches!(
        allow_write_now(
            &other,
            &other_state,
            permission_for("Edit", &own.join("a.txt"))
        ),
        AgentEvent::SessionToolPermission { .. }
    ));
}

#[test]
fn a_refused_request_names_need_and_free_space() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let (answer, changed) =
        registry.request_worktree_by_tool("p", "m", "repo", "feat/gross", None, &tiny);
    assert!(!changed);
    let parent = fixture.repo.parent().expect("Elternordner");
    assert_eq!(
        answer.expect_err("abgelehnt"),
        format!(
            "Abgelehnt: Platz reicht nicht. Frei 1,0 GB auf {}, Bedarf ≈ 10,0 GB. Der Nutzer hat einen \
             Aufräumvorschlag im Postfach. Versuche es erneut, wenn er aufgeräumt hat, oder gib einen \
             eigenen Worktree frei (worktree_list).",
            parent.display()
        )
    );
    assert!(registry.active_worktrees("p").expect("aktive").is_empty());
    assert_eq!(registry.space_refusals("p").len(), 1);
}

#[test]
fn a_release_with_unsafe_work_waits_for_the_user() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let (answer, _) =
        registry.request_worktree_by_tool("p", "m", "repo", "feat/offen", None, &plenty);
    answer.expect("angelegt");
    let folder = fixture.repo.with_file_name("repo-wt-feat-offen");
    fs::write(folder.join("neu.txt"), "ungesichert").expect("Datei");
    let (answer, changed) = registry.release_worktree_by_tool("p", "m", &folder.to_string_lossy());
    assert!(changed);
    let answer = answer.expect("Antwort");
    assert!(answer.starts_with("Nicht gelöscht: "), "{answer}");
    assert!(
        answer.ends_with(
            ". Der Nutzer entscheidet im Postfach; du bekommst seine Antwort als Nachricht."
        ),
        "{answer}"
    );
    assert!(!answer.contains("Nicht sicher"), "{answer}");
    assert!(folder.join("neu.txt").exists(), "nichts gelöscht");
    let active = registry.active_worktrees("p").expect("aktive");
    let request = active[0].release_requested.as_ref().expect("Bitte");
    assert_eq!(request.by_session_id.as_deref(), Some("m"));
}

#[test]
fn a_clean_merged_release_deletes_the_worktree_and_its_branch() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let (answer, _) =
        registry.request_worktree_by_tool("p", "m", "repo", "feat/leer", None, &plenty);
    answer.expect("angelegt");
    let folder = fixture.repo.with_file_name("repo-wt-feat-leer");
    let (answer, _) = registry.release_worktree_by_tool("p", "m", &folder.to_string_lossy());
    assert_eq!(
        answer.expect("gelöscht"),
        format!(
            "Gelöscht: {}; Branch feat/leer gelöscht (gemergt)",
            folder.display()
        )
    );
}

#[test]
fn git_worktree_add_and_remove_are_denied_for_every_session() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    registry.add_station_session_for_test("st", "p", "i", SessionStatus::Completed);
    registry.add_sprint_session_for_test("sm", "sp", SessionStatus::Completed);
    for session_id in ["m", "st", "sm"] {
        let session = registry.get(session_id).expect("Session");
        let rules = process_rules(&session, Vec::new());
        let denied = tool_denials(&rules);
        for tool in WORKTREE_DENIED_TOOLS {
            assert!(
                denied.iter().any(|rule| rule == tool),
                "{session_id}: {tool}"
            );
        }
    }
    let session = registry.get("m").expect("Session");
    let mut command = crate::processes::command("claude");
    common_args(
        &mut command,
        &SpawnOptions {
            exe: PathBuf::from("claude"),
            leading_args: Vec::new(),
            cwd: PathBuf::from("workspace"),
            session_id: "m".to_owned(),
            resume: false,
            model: ModelId::Sonnet,
            codex_model: None,
            effort: Effort::High,
            mode: Mode::Auto,
            add_dirs: Vec::new(),
            allowed_rules: process_rules(&session, Vec::new()),
            local: None,
            scratchpad: None,
            artifacts: None,
            artifact_folders: Vec::new(),
            chrome: false,
            codex_exe: None,
            verwalter_mcp: None,
            agent_prompt: None,
        },
        "auto",
    )
    .expect("passt ins Budget");
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let denied_at = args
        .iter()
        .position(|arg| arg == "--disallowedTools")
        .expect("--disallowedTools");
    for tool in WORKTREE_DENIED_TOOLS {
        assert!(
            args[denied_at + 1..].iter().any(|arg| arg == tool),
            "{args:?}"
        );
    }
}

#[test]
fn the_planned_folder_of_a_station_is_the_created_one_in_the_repository() {
    let fixture = fixture();
    let registry = registry_in_repository(&fixture);
    plan_with(
        &registry,
        r#"{"repository":"repo","branch":"feat/plan","base":"dev"}"#,
    );
    let (view, station) = station_view(&registry, "s");
    let folder = fixture.repo.join(".worktrees").join("feat-plan");
    assert_eq!(
        station.worktree_path.as_deref(),
        Some(folder.to_string_lossy().as_ref()),
        "geplant vor dem Start: die Ablage aus der Einstellung"
    );
    let (started, _) = registry.prepare_station_worktree_with(&view, &station, &plenty);
    assert_eq!(
        started.expect("Start"),
        WorktreeStart::Ready { created: true }
    );
    let active = registry.active_worktrees("p").expect("aktive");
    assert_eq!(active.len(), 1);
    assert_eq!(
        Path::new(&active[0].path),
        folder,
        "angelegt, wo es geplant war"
    );
    assert!(folder.is_dir());
    assert_eq!(git(&fixture.repo, &["status", "--porcelain"]), "");
}

#[test]
fn a_planned_worktree_of_a_station_follows_the_setting_when_it_changes() {
    let fixture = fixture();
    let registry = registry_in_repository(&fixture);
    plan_with(
        &registry,
        r#"{"repository":"repo","branch":"feat/plan","base":"dev"}"#,
    );
    let planned = |registry: &SessionRegistry| station_view(registry, "s").1.worktree_path;
    assert_eq!(
        planned(&registry).as_deref(),
        Some(
            fixture
                .repo
                .join(".worktrees")
                .join("feat-plan")
                .to_string_lossy()
                .as_ref()
        )
    );
    set_location(&registry.database, WorktreeLocation::BesideRepository);
    assert_eq!(
        planned(&registry).as_deref(),
        Some(
            fixture
                .repo
                .with_file_name("repo-wt-feat-plan")
                .to_string_lossy()
                .as_ref()
        )
    );
}

#[test]
fn a_station_keeps_its_existing_worktree_after_the_location_changed() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let made = registry
        .create_worktree_with(
            "p",
            "repo",
            "feat/plan",
            None,
            WorktreeOrigin::Tool,
            None,
            &plenty,
        )
        .map(|created| created.view)
        .expect("angelegt neben dem Repository");
    set_location(&registry.database, WorktreeLocation::InRepository);
    plan_with(
        &registry,
        r#"{"repository":"repo","branch":"feat/plan","base":"dev"}"#,
    );
    let (view, station) = station_view(&registry, "s");
    assert_eq!(
        station.worktree_path.as_deref(),
        Some(made.path.as_str()),
        "geplanter Ordner = Pfad der Zeile"
    );
    let (started, _) = registry.prepare_station_worktree_with(&view, &station, &plenty);
    assert_eq!(
        started.expect("Start"),
        WorktreeStart::Ready { created: false }
    );
    let active = registry.active_worktrees("p").expect("aktive");
    assert_eq!(active.len(), 1, "kein zweiter Worktree");
    assert_eq!(active[0].path, made.path);
    let lookup = registry.folder_lookup("p");
    let (row, folder) = lookup
        .folder_for(&fixture.repo, "feat/plan")
        .expect("Ordner");
    assert_eq!(row.map(|row| row.id), Some(made.id));
    assert_eq!(
        folder,
        PathBuf::from(&made.path),
        "Schreiber-Prüfung am selben Ordner"
    );
}

#[test]
fn the_folder_of_a_station_is_the_existing_worktree_in_either_location() {
    let fixture = fixture();
    let registry = registry_in_repository(&fixture);
    let made = registry
        .create_worktree_with(
            "p",
            "repo",
            "feat/plan",
            None,
            WorktreeOrigin::Tool,
            None,
            &plenty,
        )
        .map(|created| created.view)
        .expect("angelegt im Repository");
    set_location(&registry.database, WorktreeLocation::BesideRepository);
    let lookup = registry.folder_lookup("p");
    assert_eq!(
        lookup
            .folder_for(&fixture.repo, "feat/plan")
            .expect("Ordner")
            .1,
        PathBuf::from(&made.path),
        "gefunden an dem Ordner der anderen Ablage"
    );
    assert_eq!(
        lookup
            .folder_for(&fixture.repo, "feat/new")
            .expect("Ordner")
            .1,
        fixture.repo.with_file_name("repo-wt-feat-new"),
        "ohne Worktree gilt der Ordner der aktuellen Ablage"
    );
}

#[test]
fn a_planned_worktree_is_created_when_the_station_starts() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    plan_with(
        &registry,
        r#"{"repository":"repo","branch":"feat/plan","base":"dev"}"#,
    );
    let (view, station) = station_view(&registry, "s");
    let folder = fixture.repo.with_file_name("repo-wt-feat-plan");
    assert_eq!(
        station.worktree_path.as_deref(),
        Some(folder.to_string_lossy().as_ref()),
        "geplant vor dem Start"
    );
    let (started, changed) = registry.prepare_station_worktree_with(&view, &station, &plenty);
    assert!(changed, "angelegt: worktrees://changed und neue Regeln");
    let started = started.expect("Start");
    assert_eq!(started, WorktreeStart::Ready { created: true });
    let active = registry.active_worktrees("p").expect("aktive");
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].origin, WorktreeOrigin::Plan);
    assert_eq!(active[0].base.as_deref(), Some("dev"));
    let row = registry
        .database
        .with(|connection| worktree_rows::get(connection, active[0].id))
        .expect("Zeile")
        .expect("da");
    assert_eq!(
        row.created_by.as_deref(),
        Some("m"),
        "der Master der Umsetzung"
    );
    let rows = registry.station_rows("i").expect("Stationen");
    assert_eq!(rows[0].worktree_id, Some(active[0].id));
    // Die Session der Station darf nur diesen Worktree schreiben.
    registry.add_station_session_for_test("st", "p", "i", SessionStatus::Completed);
    set_repositories(&registry, "st", &fixture);
    registry
        .database
        .with(|connection| {
            connection.execute_batch(
                "UPDATE implementation_stations SET session_id = 'st', started_at = 2.0 WHERE id = 's'",
            )?;
            Ok(())
        })
        .expect("gebunden");
    let session = registry.get("st").expect("Session");
    let repositories = session.repositories();
    let dirs = project_worktree_dirs(&session, &repositories);
    assert_eq!(
        dirs.scope,
        WorktreeScope::Station(Some((folder.clone(), WorktreeAccess::Write)))
    );
    let rules = rules_of(&repositories, &dirs, &[]);
    assert!(
        rules
            .iter()
            .any(|rule| rule.starts_with("Edit(") && rule.contains("repo-wt-feat-plan")),
        "{rules:?}"
    );
}

#[test]
fn a_station_waits_for_space_without_error() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    plan_with(&registry, r#"{"repository":"repo","branch":"feat/platz"}"#);
    registry
        .database
        .with(|connection| {
            connection.execute_batch("UPDATE implementations SET auto_start = 1")?;
            Ok(())
        })
        .expect("Umsetzung");
    let (view, station) = station_view(&registry, "s");
    assert!(
        schedule::due_for_countdown(&view.phases)
            .iter()
            .any(|(_, due)| due.id == "s"),
        "bereit vor dem Versuch"
    );
    let (started, changed) = registry.prepare_station_worktree_with(&view, &station, &tiny);
    assert!(!changed, "nichts angelegt");
    let started = started.expect("ohne Fehler");
    assert_eq!(started, WorktreeStart::Waits);
    let (view, station) = station_view(&registry, "s");
    assert_eq!(
        station.waits_for.as_deref(),
        Some("wartet auf Platz: Bedarf ≈ 10,0 GB, frei 1,0 GB")
    );
    assert_eq!(station.start_error, None);
    assert_eq!(station.state, StationState::Ready);
    assert!(
        !schedule::due_for_countdown(&view.phases)
            .iter()
            .any(|(_, due)| due.id == "s"),
        "kein Countdown, solange sie wartet"
    );
    assert_eq!(
        registry.stations_waiting_for_space("p"),
        vec!["a-1 · Umsetzung".to_owned()]
    );
    assert!(registry.active_worktrees("p").expect("aktive").is_empty());
    // Der nächste Versuch mit Platz legt an und beendet das Warten.
    let (started, changed) = registry.prepare_station_worktree_with(&view, &station, &plenty);
    assert!(changed, "angelegt: worktrees://changed und neue Regeln");
    let started = started.expect("Start");
    assert_eq!(started, WorktreeStart::Ready { created: true });
    assert!(registry.stations_waiting_for_space("p").is_empty());
}

#[test]
fn a_writer_waits_while_another_station_writes_in_its_worktree() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let view = registry
        .create_worktree_with(
            "p",
            "repo",
            "feat/eins",
            None,
            WorktreeOrigin::Tool,
            Some("m"),
            &plenty,
        )
        .expect("angelegt")
        .view;
    let worktree = format!(r#"{{"path":"{}"}}"#, view.path.replace('\\', "\\\\"));
    plan_with(&registry, &worktree);
    registry
        .database
        .with(|connection| {
            connection.execute_batch(&format!(
                "INSERT INTO implementation_stations (id, phase_id, position, stage, plan_id, worktree, \
                     started_at, worktree_id) \
                 VALUES ('w', 'ph', 1, 'Umsetzung', 'b-1', '{worktree}', 2.0, {})",
                view.id
            ))?;
            Ok(())
        })
        .expect("Schreiber");
    let (implementation, station) = station_view(&registry, "s");
    let (started, changed) =
        registry.prepare_station_worktree_with(&implementation, &station, &plenty);
    assert!(!changed, "wartet auf den Schreiber, nichts angelegt");
    let started = started.expect("ohne Fehler");
    assert_eq!(started, WorktreeStart::Waits);
    let (_, station) = station_view(&registry, "s");
    assert_eq!(
        station.waits_for,
        Some(format!("wartet: b-1 · Umsetzung schreibt in {}", view.path))
    );
    registry
        .database
        .with(|connection| {
            connection.execute_batch(
                "UPDATE implementation_stations SET reported_at = 3.0 WHERE id = 'w'",
            )?;
            Ok(())
        })
        .expect("gemeldet");
    registry.recheck_station_waits();
    let (_, station) = station_view(&registry, "s");
    assert_eq!(station.waits_for, None, "der Durchgang sieht neu nach");
}

#[test]
fn a_station_without_worktree_writes_no_repository() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let (answer, _) =
        registry.request_worktree_by_tool("p", "m", "repo", "feat/frei", None, &plenty);
    answer.expect("angelegt");
    plan_with(&registry, "");
    registry
        .database
        .with(|connection| {
            connection.execute_batch(
                "UPDATE implementation_stations SET worktree = NULL, session_id = 'st' WHERE id = 's'",
            )?;
            Ok(())
        })
        .expect("ohne Worktree");
    registry.add_station_session_for_test("st", "p", "i", SessionStatus::Completed);
    set_repositories(&registry, "st", &fixture);
    let session = registry.get("st").expect("Session");
    let repositories = session.repositories();
    let dirs = project_worktree_dirs(&session, &repositories);
    assert_eq!(dirs.scope, WorktreeScope::Station(None));
    let rules = rules_of(&repositories, &dirs, &[]);
    assert!(
        !rules.iter().any(|rule| rule.starts_with("Edit(")),
        "{rules:?}"
    );
    let denials = write_denials(&rules).expect("passt ins Budget");
    assert!(
        denials
            .iter()
            .any(|denial| denial.contains("repo-wt-feat-frei")),
        "{denials:?}"
    );
    assert!(
        denials
            .iter()
            .any(|denial| denial.ends_with(&format!("/{}/**)", "repo"))),
        "der Haupt-Checkout ist nur lesbar: {denials:?}"
    );
    // Der Master derselben Umsetzung ist keine Station: Er schreibt jeden aktiven Worktree.
    let master = registry.get("m").expect("Master");
    let dirs = project_worktree_dirs(&master, &master.repositories());
    assert_eq!(dirs.scope, WorktreeScope::Free);
    assert_eq!(dirs.active.len(), 1);
}

#[test]
fn two_simultaneous_requests_for_one_branch_get_one_worktree() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let ids: Vec<i64> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..2)
            .map(|_| {
                scope.spawn(|| {
                    registry
                        .create_worktree_with(
                            "p",
                            "repo",
                            "feat/zwei",
                            None,
                            WorktreeOrigin::Plan,
                            Some("m"),
                            &plenty,
                        )
                        .expect("angelegt oder vorhanden")
                        .view
                        .id
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("Faden"))
            .collect()
    });
    assert_eq!(ids[0], ids[1]);
    assert_eq!(registry.active_worktrees("p").expect("aktive").len(), 1);
    let rows: i64 = registry
        .database
        .with(|connection| {
            Ok(connection.query_row("SELECT COUNT(*) FROM worktrees", [], |row| row.get(0))?)
        })
        .expect("Zählung");
    assert_eq!(rows, 1);
}

#[test]
fn a_planned_folder_and_its_path_count_as_one_worktree() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let view = registry
        .create_worktree_with(
            "p",
            "repo",
            "feat/x",
            None,
            WorktreeOrigin::Tool,
            Some("m"),
            &plenty,
        )
        .expect("angelegt")
        .view;
    let by_path = StationInput {
        stage: "Umsetzung".to_owned(),
        worktree: Some(StationWorktree {
            path: Some(view.path.clone()),
            ..StationWorktree::default()
        }),
        ..StationInput::default()
    };
    let by_branch = StationInput {
        stage: "Umsetzung".to_owned(),
        worktree: Some(StationWorktree {
            repository: Some("repo".to_owned()),
            branch: Some("feat/x".to_owned()),
            ..StationWorktree::default()
        }),
        ..StationInput::default()
    };
    let plan = [
        crate::implementation::station_row("ph", 0, "a-1".to_owned(), &by_path),
        crate::implementation::station_row("ph", 1, "b-1".to_owned(), &by_branch),
    ];
    let error = registry
        .check_worktree_writers(Home::Project("p"), &plan)
        .expect_err("derselbe Ordner");
    assert!(error.starts_with("Abgelehnt: b-1 und a-1"), "{error}");
    registry
        .check_station_worktrees(
            Home::Project("p"),
            &[("s".to_owned(), &by_path), ("t".to_owned(), &by_branch)],
            &[],
        )
        .expect("Ordner und Repository gehören zum Vorhaben");
    let elsewhere = StationInput {
        stage: "Umsetzung".to_owned(),
        worktree: Some(StationWorktree {
            path: Some(
                fixture
                    .repo
                    .with_file_name("fremd")
                    .to_string_lossy()
                    .into_owned(),
            ),
            ..StationWorktree::default()
        }),
        ..StationInput::default()
    };
    let error = registry
        .check_station_worktrees(Home::Project("p"), &[("s".to_owned(), &elsewhere)], &[])
        .expect_err("kein aktiver Worktree");
    assert!(error.starts_with("s.worktree.path: "), "{error}");
    assert_eq!(
        registry
            .check_station_worktrees(Home::Sprint("sp"), &[("s".to_owned(), &by_branch)], &[])
            .expect_err("Sprint"),
        IN_SPRINT
    );
}

/// Eine Agenten-Station ohne Vorgänger, die `repository`+`branch` mit `write` nennt.
fn writer_on(repository: &str, branch: &str) -> StationInput {
    StationInput {
        stage: "Umsetzung".to_owned(),
        after: Some(Vec::new()),
        worktree: Some(StationWorktree {
            repository: Some(repository.to_owned()),
            branch: Some(branch.to_owned()),
            ..StationWorktree::default()
        }),
        ..StationInput::default()
    }
}

fn lane(stations: Vec<StationInput>) -> Vec<PhaseInput> {
    vec![PhaseInput {
        key: "a".to_owned(),
        title: "A".to_owned(),
        description: None,
        wave: None,
        stations,
    }]
}

fn refusal(result: Result<impl std::fmt::Debug, CommandError>) -> String {
    match result {
        Err(CommandError::Implementation(sentence)) => sentence,
        other => panic!("abgelehnt erwartet: {other:?}"),
    }
}

/// `repo/inner`: ein inneres Repository im Haupt-Checkout der Wegwerf-Welt.
fn with_inner_repository(fixture: &Fixture) -> PathBuf {
    let inner = fixture.repo.join("inner");
    fs::create_dir_all(&inner).expect("Ordner");
    git(&inner, &["init", "-q", "-b", "dev"]);
    inner
}

#[test]
fn creating_two_unordered_writers_on_one_worktree_is_refused() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let sentence = refusal(registry.create_implementation(
        "m",
        "U",
        "",
        &lane(vec![
            writer_on("repo", "feat/x"),
            writer_on("repo", "feat/x"),
        ]),
    ));
    assert_eq!(
        sentence,
        format!(
            "Abgelehnt: a-2 und a-1 könnten gleichzeitig in {} schreiben. Ein Worktree hat zu jeder \
             Zeit höchstens einen Schreiber. Ordne a-2 nach a-1 (after) oder nenne einen eigenen \
             Worktree (worktree: {{ repository, branch }}).",
            fixture.repo.with_file_name("repo-wt-feat-x").display()
        )
    );
    assert!(
        registry
            .implementation_of_session("m")
            .expect("Abfrage")
            .is_none(),
        "nichts angelegt"
    );
}

#[test]
fn an_edit_beside_a_started_writer_is_refused() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let view = registry
        .create_implementation("m", "U", "", &lane(vec![writer_on("repo", "feat/x")]))
        .expect("ein Schreiber");
    registry
        .database
        .with(|connection| {
            connection.execute_batch("UPDATE implementation_stations SET started_at = 2.0")?;
            Ok(())
        })
        .expect("gestartet");
    let view = registry.implementation_view(&view.id).expect("Umsetzung");
    let parallel = PlanEdit {
        add: vec![StationAddition {
            lane: "a".to_owned(),
            station: writer_on("repo", "feat/x"),
        }],
        ..PlanEdit::default()
    };
    let sentence = refusal(crate::implementation::edit::plan_of(
        &registry, &view, &parallel,
    ));
    assert!(
        sentence.starts_with("Abgelehnt: a-2 und a-1 könnten gleichzeitig in"),
        "der gestartete Schreiber zählt: {sentence}"
    );
    let ordered = PlanEdit {
        add: vec![StationAddition {
            lane: "a".to_owned(),
            station: StationInput {
                after: Some(vec!["a-1".to_owned()]),
                ..writer_on("repo", "feat/x")
            },
        }],
        ..PlanEdit::default()
    };
    crate::implementation::edit::plan_of(&registry, &view, &ordered).expect("nach a-1");
}

#[test]
fn creating_a_station_with_a_foreign_worktree_path_is_refused() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let foreign = StationInput {
        stage: "Umsetzung".to_owned(),
        worktree: Some(StationWorktree {
            path: Some(
                fixture
                    .repo
                    .with_file_name("fremd")
                    .to_string_lossy()
                    .into_owned(),
            ),
            ..StationWorktree::default()
        }),
        ..StationInput::default()
    };
    let sentence = refusal(registry.create_implementation("m", "U", "", &lane(vec![foreign])));
    assert!(
        sentence.contains(".worktree.path: ") && sentence.contains("kein aktiver Worktree"),
        "{sentence}"
    );
}

#[test]
fn a_worktree_inside_a_main_checkout_is_refused() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let inner = with_inner_repository(&fixture);
    let (answer, changed) =
        registry.request_worktree_by_tool("p", "m", "repo/inner", "feat/i", None, &plenty);
    assert!(!changed);
    assert_eq!(
        answer.expect_err("abgelehnt"),
        format!(
            "Ein Worktree von repo/inner läge im Haupt-Checkout {}, den kein Agent schreiben darf. Leg \
             ihn dort von Hand an oder hänge das Repository als eigenes an.",
            fixture.repo.display()
        )
    );
    assert!(
        !fixture.repo.join("inner-wt-feat-i").exists(),
        "kein Ordner"
    );
    assert!(
        git(&inner, &["branch", "--list", "feat/i"]).is_empty(),
        "kein Branch"
    );
    assert!(
        registry.active_worktrees("p").expect("aktive").is_empty(),
        "keine Zeile"
    );
}

#[test]
fn a_planned_worktree_inside_a_main_checkout_is_refused() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    with_inner_repository(&fixture);
    let sentence = refusal(registry.create_implementation(
        "m",
        "U",
        "",
        &lane(vec![writer_on("repo/inner", "feat/i")]),
    ));
    assert!(
        sentence.ends_with(&format!(
            ".worktree.repository: Ein Worktree von repo/inner läge im Haupt-Checkout {}, den kein \
             Agent schreiben darf. Leg ihn dort von Hand an oder hänge das Repository als eigenes an.",
            fixture.repo.display()
        )),
        "{sentence}"
    );
    // Auch eine Änderung des Plans legt ihn nicht fest.
    let view = registry
        .create_implementation("m", "U", "", &lane(vec![writer_on("repo", "feat/x")]))
        .expect("Umsetzung");
    let edit = PlanEdit {
        change: vec![StationPatch {
            id: "a-1".to_owned(),
            worktree: writer_on("repo/inner", "feat/i").worktree,
            ..StationPatch::default()
        }],
        ..PlanEdit::default()
    };
    let sentence = refusal(crate::implementation::edit::plan_of(
        &registry, &view, &edit,
    ));
    assert!(sentence.contains("läge im Haupt-Checkout"), "{sentence}");
    assert!(registry.active_worktrees("p").expect("aktive").is_empty());
}

#[test]
fn a_removed_station_no_longer_waits() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    plan_with(&registry, r#"{"repository":"repo","branch":"feat/platz"}"#);
    // Wenig Platz, unabhängig vom Rechner: Nur das Entfernen beendet das Warten.
    let low = |_: &Path| Ok((GB, 100 * GB, "v".to_owned()));
    registry
        .database
        .with(|connection| {
            connection.execute_batch(
                "INSERT INTO implementation_stations (id, phase_id, position, stage, plan_id, worktree) \
                 VALUES ('t', 'ph', 1, 'Umsetzung', 'b-1', '{\"repository\":\"repo\",\"branch\":\"feat/b\"}')",
            )?;
            Ok(())
        })
        .expect("zweite Station");
    // So viel Platz gibt es nie: Nur das Entfernen beendet das Warten.
    for (id, label) in [("s", "a-1 · Umsetzung"), ("t", "b-1 · Umsetzung")] {
        registry.lock_station_waits().insert(
            id.to_owned(),
            StationWait::Space {
                project_id: "p".to_owned(),
                label: label.to_owned(),
                parent: fixture.repo.clone(),
                need_bytes: u64::MAX,
                free_bytes: GB,
            },
        );
    }
    registry.recheck_station_waits_with(&low);
    let mut waiting = registry.stations_waiting_for_space("p");
    waiting.sort();
    assert_eq!(waiting, ["a-1 · Umsetzung", "b-1 · Umsetzung"]);
    registry
        .database
        .with(|connection| {
            connection.execute_batch("DELETE FROM implementation_stations WHERE id = 's'")?;
            Ok(())
        })
        .expect("entfernt");
    registry.recheck_station_waits_with(&low);
    assert_eq!(
        registry.stations_waiting_for_space("p"),
        ["b-1 · Umsetzung"]
    );
    registry
        .database
        .with(|connection| {
            connection.execute_batch(
                "UPDATE implementations SET cancelled_at = 3.0, finished_at = 3.0 WHERE id = 'i'",
            )?;
            Ok(())
        })
        .expect("abgebrochen");
    registry.recheck_station_waits_with(&low);
    assert!(registry.stations_waiting_for_space("p").is_empty());
}

/// Die zweite Station `t` („b-1 · Umsetzung“) in derselben Phase wie `s`, mit diesem Feld und ohne Ordnung.
fn second_station(registry: &SessionRegistry, worktree: &str) {
    registry
        .database
        .with(|connection| {
            connection.execute_batch(&format!(
                "INSERT INTO implementation_stations (id, phase_id, position, stage, plan_id, worktree) \
                 VALUES ('t', 'ph', 1, 'Umsetzung', 'b-1', '{worktree}')"
            ))?;
            Ok(())
        })
        .expect("zweite Station");
}

const WRITER_ON_C: &str = r#"{"repository":"repo","branch":"feat/c"}"#;

/// `s` und `t` schreiben beide in `repo-wt-feat-c` und starten (`claim_start`), wie Countdown und ▶.
fn two_starting_writers(registry: &SessionRegistry) {
    plan_with(registry, WRITER_ON_C);
    second_station(registry, WRITER_ON_C);
    registry.claim_start("i", "s").expect("s startet");
    registry.claim_start("i", "t").expect("t startet");
}

fn set_station(registry: &SessionRegistry, sql: &str) {
    registry
        .database
        .with(|connection| {
            connection.execute_batch(sql)?;
            Ok(())
        })
        .expect("Station");
}

#[test]
fn two_writers_preparing_at_once_start_one_after_the_other() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    two_starting_writers(&registry);
    let folder = fixture.repo.with_file_name("repo-wt-feat-c");
    let (view, first) = station_view(&registry, "s");
    let (started, _) = registry.prepare_station_worktree_with(&view, &first, &plenty);
    assert_eq!(started.expect("s"), WorktreeStart::Ready { created: true });
    // `s` ist noch nicht gebunden (kein `started_at`): Ihr Anspruch hält den Ordner.
    let (view, second) = station_view(&registry, "t");
    let (started, changed) = registry.prepare_station_worktree_with(&view, &second, &plenty);
    assert!(!changed, "nichts angelegt");
    assert_eq!(started.expect("ohne Fehler"), WorktreeStart::Waits);
    let (_, second) = station_view(&registry, "t");
    assert_eq!(
        second.waits_for,
        Some(format!(
            "wartet: a-1 · Umsetzung schreibt in {}",
            folder.display()
        ))
    );
    // Bindung, dann Ende des Starts: Ab da zählt `started_at`, ohne Lücke.
    set_station(
        &registry,
        "UPDATE implementation_stations SET session_id = 'st', started_at = 2.0 WHERE id = 's'",
    );
    registry.release_start("s");
    registry.recheck_station_waits();
    let (_, second) = station_view(&registry, "t");
    assert!(second.waits_for.is_some(), "s schreibt weiter");
    set_station(
        &registry,
        "UPDATE implementation_stations SET reported_at = 3.0 WHERE id = 's'",
    );
    registry.recheck_station_waits();
    let (view, second) = station_view(&registry, "t");
    assert_eq!(second.waits_for, None, "s hat gemeldet");
    let (started, _) = registry.prepare_station_worktree_with(&view, &second, &plenty);
    assert_eq!(started.expect("t"), WorktreeStart::Ready { created: false });
}

#[test]
fn a_recheck_while_the_claim_holds_leaves_the_other_writer_waiting() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    two_starting_writers(&registry);
    let (view, first) = station_view(&registry, "s");
    let (started, _) = registry.prepare_station_worktree_with(&view, &first, &plenty);
    assert_eq!(started.expect("s"), WorktreeStart::Ready { created: true });
    let (view, second) = station_view(&registry, "t");
    let (started, _) = registry.prepare_station_worktree_with(&view, &second, &plenty);
    assert_eq!(started.expect("t"), WorktreeStart::Waits);
    // `s` hält den Anspruch und hat noch kein `started_at`: Der Durchgang der Warteschlange darf `t` nicht
    // freigeben.
    registry.recheck_station_waits_with(&plenty);
    let (_, second) = station_view(&registry, "t");
    assert!(
        second.waits_for.is_some(),
        "der Anspruch von s hält den Ordner"
    );
    // Endet der Start von `s` ohne Bindung, gibt der Anspruch den Ordner frei.
    registry.release_start("s");
    registry.recheck_station_waits_with(&plenty);
    let (_, second) = station_view(&registry, "t");
    assert_eq!(second.waits_for, None, "ohne Anspruch wartet t nicht mehr");
}

#[test]
fn the_list_counts_one_file_and_one_commit_in_the_singular() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let (answer, _) =
        registry.request_worktree_by_tool("p", "m", "repo", "feat/eins", None, &plenty);
    answer.expect("angelegt");
    let folder = fixture.repo.with_file_name("repo-wt-feat-eins");
    crate::worktrees::test_support::commit_file(&folder, "a.txt", "a");
    fs::write(folder.join("b.txt"), "b").expect("Datei");
    let (text, _) = registry.list_worktrees_by_tool("p").expect("Liste");
    assert!(
        text.contains("1 Datei geändert, 1 Commit nicht gepusht"),
        "{text}"
    );
    fs::write(folder.join("c.txt"), "c").expect("Datei");
    let (text, _) = registry.list_worktrees_by_tool("p").expect("Liste");
    assert!(text.contains("2 Dateien geändert"), "{text}");
}

#[test]
fn two_writers_with_slow_setup_start_one_after_the_other() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    // Ein Einrichten mit Pause, ohne Shell, wie in der Probe des Reviews.
    let pause = if cfg!(windows) {
        "ping -n 3 127.0.0.1"
    } else {
        "sleep 2"
    };
    crate::settings::update(
        &registry.database,
        crate::settings::model::SettingsChange::WorktreeSetup {
            repository: fixture.repo.to_string_lossy().into_owned(),
            command: Some(pause.to_owned()),
        },
    )
    .expect("Einrichten");
    two_starting_writers(&registry);
    let starts: Vec<WorktreeStart> = std::thread::scope(|scope| {
        let handles: Vec<_> = ["s", "t"]
            .into_iter()
            .map(|id| {
                let registry = &registry;
                scope.spawn(move || {
                    let (view, station) = station_view(registry, id);
                    registry
                        .prepare_station_worktree_with(&view, &station, &plenty)
                        .0
                        .expect("ohne Fehler")
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("Faden"))
            .collect()
    });
    assert_eq!(
        starts
            .iter()
            .filter(|start| matches!(start, WorktreeStart::Ready { .. }))
            .count(),
        1,
        "{starts:?}"
    );
    assert_eq!(
        starts
            .iter()
            .filter(|start| **start == WorktreeStart::Waits)
            .count(),
        1,
        "{starts:?}"
    );
    assert_eq!(registry.active_worktrees("p").expect("aktive").len(), 1);
}

#[test]
fn a_failed_start_releases_the_claim() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    two_starting_writers(&registry);
    // `s` scheitert beim Anlegen (Basis fehlt auf origin): Startfehler, ihr Anspruch endet sofort.
    set_station(
        &registry,
        r#"UPDATE implementation_stations SET worktree = '{"repository":"repo","branch":"feat/c","base":"fehlt"}' WHERE id = 's'"#,
    );
    let (view, first) = station_view(&registry, "s");
    let (started, _) = registry.prepare_station_worktree_with(&view, &first, &plenty);
    started.expect_err("Startfehler");
    let (view, second) = station_view(&registry, "t");
    let (started, _) = registry.prepare_station_worktree_with(&view, &second, &plenty);
    assert_eq!(
        started.expect("t"),
        WorktreeStart::Ready { created: true },
        "der gescheiterte Start hält den Ordner nicht"
    );
    // Scheitert `t` nach dem Anlegen (etwa die Session), endet ihr Anspruch mit `release_start`.
    registry.release_start("t");
    registry.claim_start("i", "s").ok();
    set_station(
        &registry,
        &format!("UPDATE implementation_stations SET worktree = '{WRITER_ON_C}' WHERE id = 's'"),
    );
    let (view, first) = station_view(&registry, "s");
    let (started, _) = registry.prepare_station_worktree_with(&view, &first, &plenty);
    assert_eq!(started.expect("s"), WorktreeStart::Ready { created: false });
}

#[test]
fn a_reader_starts_beside_a_claiming_writer() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    plan_with(&registry, WRITER_ON_C);
    second_station(
        &registry,
        r#"{"repository":"repo","branch":"feat/c","access":"read"}"#,
    );
    registry.claim_start("i", "s").expect("s startet");
    registry.claim_start("i", "t").expect("t startet");
    let (view, writer) = station_view(&registry, "s");
    let (started, _) = registry.prepare_station_worktree_with(&view, &writer, &plenty);
    assert_eq!(started.expect("s"), WorktreeStart::Ready { created: true });
    let (view, reader) = station_view(&registry, "t");
    let (started, _) = registry.prepare_station_worktree_with(&view, &reader, &plenty);
    assert_eq!(started.expect("t"), WorktreeStart::Ready { created: false });
}

#[test]
fn a_claim_of_a_station_no_longer_starting_does_not_block() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    two_starting_writers(&registry);
    let (view, first) = station_view(&registry, "s");
    let (started, _) = registry.prepare_station_worktree_with(&view, &first, &plenty);
    assert_eq!(started.expect("s"), WorktreeStart::Ready { created: true });
    // Der Start von `s` endet ohne Bindung, und niemand gibt den Anspruch frei: Er zählt trotzdem nicht mehr.
    registry.lock_countdowns().release_start("s");
    let (view, second) = station_view(&registry, "t");
    let (started, _) = registry.prepare_station_worktree_with(&view, &second, &plenty);
    assert_eq!(started.expect("t"), WorktreeStart::Ready { created: false });
}

#[test]
fn a_planned_path_that_is_not_active_is_a_start_error() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let gone = fixture.repo.with_file_name("repo-wt-feat-weg");
    plan_with(
        &registry,
        &format!(
            r#"{{"path":"{}"}}"#,
            gone.to_string_lossy().replace('\\', "\\\\")
        ),
    );
    let (view, station) = station_view(&registry, "s");
    let (started, changed) = registry.prepare_station_worktree_with(&view, &station, &plenty);
    assert!(!changed);
    assert_eq!(
        started.expect_err("Startfehler"),
        format!(
            "worktree.path: {} ist kein aktiver Worktree dieses Vorhabens.",
            gone.display()
        )
    );
}

#[test]
fn a_planned_path_inside_a_main_checkout_is_refused() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let inner = with_inner_repository(&fixture);
    // Von Hand angelegt und aktiv: Das Werkzeug legt dort keinen an.
    let folder = fixture.repo.join("inner-wt-feat-i");
    fs::create_dir_all(&folder).expect("Ordner");
    registry
        .database
        .with(|connection| {
            worktree_rows::insert(
                connection,
                &worktree_rows::NewWorktree {
                    project_id: "p",
                    repository_path: &inner.to_string_lossy(),
                    path: &folder.to_string_lossy(),
                    branch: "feat/i",
                    base: None,
                    origin: "user",
                    created_by: None,
                    created_at: 1.0,
                },
            )
        })
        .expect("aktive Zeile");
    let by_path = StationInput {
        stage: "Umsetzung".to_owned(),
        worktree: Some(StationWorktree {
            path: Some(folder.to_string_lossy().into_owned()),
            ..StationWorktree::default()
        }),
        ..StationInput::default()
    };
    let sentence = refusal(registry.create_implementation("m", "U", "", &lane(vec![by_path])));
    assert!(
        sentence.ends_with(&format!(
            ".worktree.path: Ein Worktree von repo/inner läge im Haupt-Checkout {}, den kein Agent \
             schreiben darf. Leg ihn dort von Hand an oder hänge das Repository als eigenes an.",
            fixture.repo.display()
        )),
        "{sentence}"
    );
}

#[test]
fn set_phases_refuses_two_unordered_writers_on_one_worktree() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let created = registry
        .create_implementation("m", "U", "", &lane(vec![writer_on("repo", "feat/x")]))
        .expect("ein Schreiber");
    let rows = registry.station_rows(&created.id).expect("Zeilen");
    let parallel = lane(vec![
        writer_on("repo", "feat/x"),
        writer_on("repo", "feat/x"),
    ]);
    let sentence = match crate::implementation::changes::checked_replacement(
        &registry, &created, &parallel, &rows, None,
    ) {
        Err(sentence) => sentence,
        Ok(_) => panic!("abgelehnt erwartet"),
    };
    // Die neuen Stationen bekommen neue Kennungen (a-2, a-3).
    assert_eq!(
        sentence,
        format!(
            "Abgelehnt: a-3 und a-2 könnten gleichzeitig in {} schreiben. Ein Worktree hat zu jeder \
             Zeit höchstens einen Schreiber. Ordne a-3 nach a-2 (after) oder nenne einen eigenen \
             Worktree (worktree: {{ repository, branch }}).",
            fixture.repo.with_file_name("repo-wt-feat-x").display()
        )
    );
    let single = lane(vec![writer_on("repo", "feat/x")]);
    if let Err(sentence) = crate::implementation::changes::checked_replacement(
        &registry, &created, &single, &rows, None,
    ) {
        panic!("ein Schreiber angenommen erwartet: {sentence}");
    }
}

#[test]
fn an_unadopted_wt_folder_is_found_at_the_start() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let (answer, _) =
        registry.request_worktree_by_tool("p", "m", "repo", "feat/aktiv", None, &plenty);
    answer.expect("angelegt");
    // Bestand: Git kennt den Ordner, der Verwalter hat keine Zeile.
    let old = fixture.repo.with_file_name("repo-wt-alt");
    git(
        &fixture.repo,
        &["worktree", "add", "-q", "-b", "alt", &old.to_string_lossy()],
    );
    let master = registry.get("m").expect("Master");
    let dirs = project_worktree_dirs(&master, &master.repositories());
    assert_eq!(dirs.active.len(), 1);
    assert_eq!(dirs.unmanaged.len(), 1, "{:?}", dirs.unmanaged);
    assert!(
        worktrees::same_repository(&dirs.unmanaged[0], &old),
        "{:?}",
        dirs.unmanaged
    );
}

#[test]
fn a_waiting_station_measures_its_need_again_with_the_current_settings() {
    use crate::settings::model::SettingsChange;
    let fixture = fixture();
    let registry = registry_for(&fixture);
    plan_with(&registry, r#"{"repository":"repo","branch":"feat/platz"}"#);
    let set_min_need = |value: u32| {
        crate::settings::update(
            &registry.database,
            SettingsChange::WorktreeMinNeedGb { value },
        )
        .expect("Einstellung");
    };
    let five = |_: &Path| Ok((5 * GB, 100 * GB, "v".to_owned()));
    set_min_need(1000);
    registry.lock_station_waits().insert(
        "s".to_owned(),
        StationWait::Space {
            project_id: "p".to_owned(),
            label: "a-1 · Umsetzung".to_owned(),
            parent: fixture.repo.clone(),
            need_bytes: 10 * GB,
            free_bytes: GB,
        },
    );
    registry.recheck_station_waits_with(&five);
    let (_, station) = station_view(&registry, "s");
    assert_eq!(
        station.waits_for.as_deref(),
        Some("wartet auf Platz: Bedarf ≈ 1000,0 GB, frei 5,0 GB"),
        "bei weiter 1000 GB bleibt das Warten, mit den neuen Zahlen"
    );
    set_min_need(1);
    registry.recheck_station_waits_with(&five);
    let (_, station) = station_view(&registry, "s");
    assert_eq!(
        station.waits_for, None,
        "bei 1 GB Bedarf und 5 GB frei ist das Warten weg"
    );
    assert!(registry.stations_waiting_for_space("p").is_empty());
}

#[test]
fn a_worktree_of_an_inner_repository_is_created_in_its_worktrees_folder() {
    let fixture = fixture();
    let registry = registry_in_repository(&fixture);
    let inner = with_inner_repository(&fixture);
    let origin = fixture.base.path().join("inner-origin.git");
    git(
        fixture.base.path(),
        &["init", "-q", "--bare", "-b", "dev", "inner-origin.git"],
    );
    crate::worktrees::test_support::commit_file(&inner, "a.txt", "a\n");
    git(
        &inner,
        &["remote", "add", "origin", &origin.to_string_lossy()],
    );
    git(&inner, &["push", "-q", "origin", "dev"]);
    let planned = managed::folder_for(&inner, "feat/i", WorktreeLocation::InRepository)
        .expect("geplanter Ordner");
    assert_eq!(planned, inner.join(".worktrees").join("feat-i"));
    let (answer, changed) =
        registry.request_worktree_by_tool("p", "m", "repo/inner", "feat/i", None, &plenty);
    answer.expect("im Ordner des inneren Repositorys angelegt");
    assert!(changed);
    assert!(planned.exists(), "der geplante Ordner ist der angelegte");
    // Die Form neben dem inneren Repository läge im Haupt-Checkout des äußeren und bleibt abgelehnt.
    set_location(&registry.database, WorktreeLocation::BesideRepository);
    let (answer, changed) =
        registry.request_worktree_by_tool("p", "m", "repo/inner", "feat/j", None, &plenty);
    assert!(!changed);
    assert!(answer.expect_err("abgelehnt").contains("Haupt-Checkout"));
}

#[test]
fn write_now_holds_in_a_worktree_in_the_repository_with_its_limits() {
    let fixture = fixture();
    let registry = registry_in_repository(&fixture);
    registry.add_session_for_test("n", "q", SessionStatus::Completed);
    set_repositories(&registry, "n", &fixture);
    for (project, session, branch) in [("p", "m", "feat/neu"), ("q", "n", "feat/fremd")] {
        let (answer, _) =
            registry.request_worktree_by_tool(project, session, "repo", branch, None, &plenty);
        answer.expect("angelegt");
    }
    let own = fixture.repo.join(".worktrees").join("feat-neu");
    let foreign = fixture.repo.join(".worktrees").join("feat-fremd");
    let session = registry.get("m").expect("Session");
    let state = session.lock();
    let answered = |event: AgentEvent| {
        matches!(
            allow_write_now(&session, &state, event),
            AgentEvent::SessionToolPermission { .. }
        )
    };
    assert!(answered(permission_for("Write", &own.join("a.txt"))));
    // Die Regel für sensible Pfade gilt im Worktree im Repository wie im Worktree daneben.
    let mut envrc = permission_for("Write", &own.join(".envrc"));
    if let AgentEvent::QuestionAsked { reason_type, .. } = &mut envrc {
        *reason_type = Some("safetyCheck".to_owned());
    }
    assert!(!answered(envrc));
    // Ein Worktree eines anderen Vorhabens im selben Repository und der Haupt-Checkout fragen weiter.
    assert!(!answered(permission_for("Write", &foreign.join("a.txt"))));
    assert!(!answered(permission_for(
        "Write",
        &fixture.repo.join("a.txt")
    )));
}
