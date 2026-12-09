//! `verwalter_session_folders` ohne `AppHandle`: Antwort, Herkunft, Ablehnung und die eigene Session.
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use crate::db::Database;
use crate::filesystem::display_path;
use crate::remote::RemoteControl;
use crate::session_tools::tools::{SESSION_FOLDERS, is_read_only};
use crate::sessions::model::SessionStatus;
use crate::sessions::registry::SessionRegistry;
use crate::worktrees::test_support::TempDir;
use crate::worktrees::{RepositoryCheckout, SessionRepository};

struct World {
    // Hält den Wegwerf-Ordner, solange der Test läuft.
    _base: TempDir,
    repo: PathBuf,
    registry: SessionRegistry,
}

/// Zwei Sessions `s1` und `s2` des Vorhabens `p` mit demselben Repository, das die Ordner `a` und `b` hat.
fn world() -> World {
    let base = TempDir::new("session-folders-tool");
    let repo = base.path().join("repo");
    for name in ["a", "b"] {
        fs::create_dir_all(repo.join(name)).expect("Ordner");
    }
    let database = Database::open(std::path::Path::new(":memory:")).expect("Datenbank");
    database
        .with(|connection| Ok(connection.execute_batch("PRAGMA foreign_keys = OFF")?))
        .expect("Schalter");
    let registry = SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()));
    registry.add_project_for_test("p", "Vorhaben");
    for id in ["s1", "s2"] {
        registry.add_session_for_test(id, "p", SessionStatus::Completed);
        registry
            .get(id)
            .expect("Session")
            .push_repository(SessionRepository {
                name: "repo".to_owned(),
                repository_path: repo.clone(),
                base_ref: "main".to_owned(),
                base_commit: String::new(),
                checkout: RepositoryCheckout::Main,
            });
    }
    World {
        _base: base,
        repo,
        registry,
    }
}

fn path(world: &World, name: &str) -> String {
    let canonical = fs::canonicalize(world.repo.join(name)).expect("kanonisch");
    display_path(&canonical.to_string_lossy())
}

fn args(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

#[test]
fn the_dialog_starts_in_the_first_repository_and_without_one_nowhere() {
    let world = world();
    assert_eq!(
        world.registry.session_folders_start("s1").expect("Start"),
        Some(world.repo.to_string_lossy().into_owned())
    );
    world
        .registry
        .add_session_for_test("ohne", "p", SessionStatus::Completed);
    assert_eq!(
        world.registry.session_folders_start("ohne").expect("Start"),
        None
    );
}

#[test]
fn the_tool_reads_without_arguments_and_says_so_without_folders() {
    let world = world();
    let reply = world.registry.session_folders_reply("s1", &[], &[]);
    assert_eq!(
        reply.as_deref(),
        Ok("Diese Session hat keine zugewiesenen Ordner.")
    );
}

#[test]
fn the_tool_adds_a_folder_with_the_origin_agent_and_lists_it() {
    let world = world();
    let a = path(&world, "a");
    let reply = world
        .registry
        .session_folders_reply("s1", &args(&[&a]), &[])
        .expect("Antwort");
    assert_eq!(reply, format!("Ordner dieser Session:\n{a} · Agent"));
    // Lesen ohne Argumente zeigt dasselbe.
    assert_eq!(
        world.registry.session_folders_reply("s1", &[], &[]),
        Ok(reply)
    );
}

#[test]
fn the_tool_removes_a_stored_folder() {
    let world = world();
    let (a, b) = (path(&world, "a"), path(&world, "b"));
    world
        .registry
        .session_folders_reply("s1", &args(&[&a, &b]), &[])
        .expect("hinzu");
    let reply = world
        .registry
        .session_folders_reply("s1", &[], &args(&[&a]))
        .expect("weg");
    assert_eq!(reply, format!("Ordner dieser Session:\n{b} · Agent"));
}

#[test]
fn the_tool_refuses_a_folder_outside_the_project_with_the_path_in_the_message() {
    let world = world();
    let outside = world
        .repo
        .parent()
        .expect("Elternordner")
        .to_string_lossy()
        .into_owned();
    let message = world
        .registry
        .session_folders_reply("s1", &args(&[&outside]), &[])
        .expect_err("außen");
    assert_eq!(
        message,
        format!(
            "Abgelehnt: {outside} liegt nicht im Vorhaben. Erlaubt sind seine Repositories, ihre Unterordner und ihre Worktrees (.worktrees/<Name> im Repository oder <Repository>-wt-* daneben)."
        )
    );
}

#[test]
fn the_tool_acts_only_on_the_session_of_the_caller() {
    let world = world();
    let a = path(&world, "a");
    world
        .registry
        .session_folders_reply("s1", &args(&[&a]), &[])
        .expect("hinzu");
    assert_eq!(
        world.registry.session_folders_reply("s2", &[], &[]),
        Ok("Diese Session hat keine zugewiesenen Ordner.".to_owned())
    );
}

#[test]
fn the_tool_is_not_read_only_so_a_side_question_cannot_call_it() {
    assert!(!is_read_only(SESSION_FOLDERS));
}

use crate::implementation::model::{StationInput, StationPatch};
use crate::session_folders::model::FolderOrigin;
use crate::sessions::registry::Home;

fn planned(folders: &[String]) -> StationInput {
    StationInput {
        stage: "Umsetzung".to_owned(),
        folders: Some(folders.to_vec()),
        ..StationInput::default()
    }
}

#[test]
fn a_planned_folder_inside_the_project_is_accepted_even_if_it_does_not_exist_yet() {
    let world = world();
    let inside = path(&world, "a");
    let later = world.repo.join("neu").to_string_lossy().into_owned();
    let station = planned(&[inside, later]);
    world
        .registry
        .check_station_folders(Home::Project("p"), &[("s".to_owned(), &station)], &[])
        .expect("Form und Ort genügen");
}

#[test]
fn a_planned_folder_outside_the_project_is_refused_with_field_and_path() {
    let world = world();
    let outside = world
        .repo
        .with_file_name("anderswo")
        .join("ordner")
        .to_string_lossy()
        .into_owned();
    let station = planned(std::slice::from_ref(&outside));
    let error = world
        .registry
        .check_station_folders(Home::Project("p"), &[("s".to_owned(), &station)], &[])
        .expect_err("außen");
    assert!(
        error.starts_with(&format!(
            "s.folders: Abgelehnt: {outside} liegt nicht im Vorhaben."
        )),
        "{error}"
    );
    let patch = StationPatch {
        id: "a-1".to_owned(),
        folders: Some(vec![outside.clone()]),
        ..StationPatch::default()
    };
    let error = world
        .registry
        .check_station_folders(Home::Project("p"), &[], &[patch])
        .expect_err("außen in der Änderung");
    assert!(
        error.starts_with(&format!("change[0].folders: Abgelehnt: {outside}")),
        "{error}"
    );
    let relative = planned(&["relativ/pfad".to_owned()]);
    let error = world
        .registry
        .check_station_folders(Home::Project("p"), &[("s".to_owned(), &relative)], &[])
        .expect_err("relativ");
    assert!(
        error.contains("ist kein absoluter Pfad ohne „..“."),
        "{error}"
    );
}

#[test]
fn a_sprint_has_no_repositories_so_every_planned_folder_fails() {
    let world = world();
    let inside = path(&world, "a");
    let station = planned(&[inside]);
    let error = world
        .registry
        .check_station_folders(Home::Sprint("sp"), &[("s".to_owned(), &station)], &[])
        .expect_err("Sprint");
    assert!(error.contains("liegt nicht im Vorhaben"), "{error}");
}

#[test]
fn an_empty_list_in_a_patch_needs_no_check() {
    let world = world();
    let patch = StationPatch {
        id: "a-1".to_owned(),
        folders: Some(Vec::new()),
        ..StationPatch::default()
    };
    world
        .registry
        .check_station_folders(Home::Sprint("sp"), &[], &[patch])
        .expect("leer");
}

#[test]
fn the_start_takes_the_planned_folders_with_the_origin_plan_and_logs_an_invalid_one() {
    let world = world();
    let (a, b) = (path(&world, "a"), path(&world, "b"));
    let missing = world.repo.join("fehlt").to_string_lossy().into_owned();
    let applied = world
        .registry
        .apply_planned_folders("s1", &[a.clone(), missing.clone(), b.clone()]);
    assert!(applied);
    let folders = world.registry.session_folders("s1").expect("Liste");
    assert_eq!(
        folders
            .iter()
            .map(|folder| (folder.path.as_str(), folder.origin))
            .collect::<Vec<_>>(),
        [
            (a.as_str(), FolderOrigin::Plan),
            (b.as_str(), FolderOrigin::Plan)
        ]
    );
    let log = world.registry.log("s1").expect("Log");
    assert!(
        log.iter().any(|line| line
            == &format!("Ordner aus dem Plan: Abgelehnt: {missing} ist kein vorhandener Ordner.")),
        "{log:?}"
    );
}

#[test]
fn the_start_with_only_invalid_folders_changes_nothing_and_does_not_fail() {
    let world = world();
    assert!(
        !world
            .registry
            .apply_planned_folders("s1", &["/anderswo".to_owned()])
    );
    assert!(
        world
            .registry
            .session_folders("s1")
            .expect("Liste")
            .is_empty()
    );
}
