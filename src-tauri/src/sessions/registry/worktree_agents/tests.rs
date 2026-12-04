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
use crate::implementation::model::StationState;
use crate::implementation::schedule;
use crate::remote::RemoteControl;
use crate::sessions::model::SessionStatus;
use crate::worktrees::space::GB;
use crate::worktrees::test_support::{Fixture, fixture, git, plenty};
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
             Platz: 1000.0 GB frei, Bedarf ≈ 10.0 GB\n\
             Schreibrecht: ab deinem nächsten Zug; eine Station nur, wenn der Plan ihn im Feld worktree nennt.",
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
             Schreibrecht: ab deinem nächsten Zug; eine Station nur, wenn der Plan ihn im Feld worktree nennt.",
            folder.display()
        )
    );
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
            "Abgelehnt: Platz reicht nicht. Frei 1.0 GB auf {}, Bedarf ≈ 10.0 GB. Der Nutzer hat einen \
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
    );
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
    let started = registry
        .prepare_station_worktree_with(None, &view, &station, &plenty)
        .expect("Start");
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
    let started = registry
        .prepare_station_worktree_with(None, &view, &station, &tiny)
        .expect("ohne Fehler");
    assert_eq!(started, WorktreeStart::Waits);
    let (view, station) = station_view(&registry, "s");
    assert_eq!(
        station.waits_for.as_deref(),
        Some("wartet auf Platz: Bedarf ≈ 10.0 GB, frei 1.0 GB")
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
    let started = registry
        .prepare_station_worktree_with(None, &view, &station, &plenty)
        .expect("Start");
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
    let started = registry
        .prepare_station_worktree_with(None, &implementation, &station, &plenty)
        .expect("ohne Fehler");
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
    let denials = write_denials(&rules);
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
