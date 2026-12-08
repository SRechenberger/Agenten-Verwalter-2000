//! Das Feld `folders` im Plan (ADR 094): nur an Agenten-Stationen, `edit` ersetzt oder leert, die Fix-Runde
//! erbt es, und es überlebt die Datenbank.
use std::collections::HashMap;
use std::path::Path;

use crate::db::Database;
use crate::db::implementations::{self, ImplementationRow, PhaseRow, StoredImplementation};
use crate::implementation::edit::edited_plan;
use crate::implementation::model::{
    FOLDERS_ONLY_AT_AGENTS, PhaseView, PlanEdit, ProjectInput, StationInput, StationPatch,
    validate_station,
};
use crate::implementation::{build_view, fix_stations, station_row};

fn folders(paths: &[&str]) -> Option<Vec<String>> {
    Some(paths.iter().map(|path| (*path).to_owned()).collect())
}

fn agent(paths: &[&str]) -> StationInput {
    StationInput {
        stage: "Umsetzung".to_owned(),
        after: Some(Vec::new()),
        folders: folders(paths),
        ..StationInput::default()
    }
}

fn phase() -> PhaseView {
    PhaseView {
        id: "phase".to_owned(),
        key: "a".to_owned(),
        title: "A".to_owned(),
        description: String::new(),
        wave: None,
        mark: None,
        stations: Vec::new(),
    }
}

#[test]
fn an_agent_station_may_name_folders() {
    validate_station("s", &agent(&["/work/repo/src"])).expect("Agenten-Station");
}

#[test]
fn a_station_that_is_no_agent_station_cannot_name_folders() {
    let command = StationInput {
        stage: "Prüfen".to_owned(),
        by: Some("command".to_owned()),
        command: Some(vec!["git status".to_owned()]),
        folders: folders(&["/work/repo"]),
        ..StationInput::default()
    };
    let project = StationInput {
        stage: "Vorhaben".to_owned(),
        kind: Some("project".to_owned()),
        project: Some(ProjectInput {
            name: "Basis".to_owned(),
            repositories: vec!["verwalter".to_owned()],
            group: None,
            priority: None,
        }),
        folders: folders(&["/work/repo"]),
        ..StationInput::default()
    };
    let mut stations = vec![command, project];
    for by in ["you", "message"] {
        stations.push(StationInput {
            stage: "X".to_owned(),
            by: Some(by.to_owned()),
            to: (by == "message").then(|| "master".to_owned()),
            text: (by == "message").then(|| "Hallo".to_owned()),
            folders: folders(&["/work/repo"]),
            ..StationInput::default()
        });
    }
    for station in &stations {
        let error = validate_station("s", station).expect_err("keine Agenten-Station");
        assert_eq!(
            error,
            "Abgelehnt: folders gilt nur für Agenten-Stationen (nicht bei by command, message, you und nicht bei kind project)."
        );
        assert_eq!(error, FOLDERS_ONLY_AT_AGENTS);
    }
}

#[test]
fn an_edit_replaces_the_folders_and_an_empty_list_removes_them() {
    let phases = [phase()];
    let rows = [station_row(
        "phase",
        0,
        "a-1".to_owned(),
        &agent(&["/work/repo/a"]),
    )];
    assert_eq!(rows[0].folders, folders(&["/work/repo/a"]));
    let patch = |list: Option<Vec<String>>| PlanEdit {
        change: vec![StationPatch {
            id: "a-1".to_owned(),
            folders: list,
            ..StationPatch::default()
        }],
        ..PlanEdit::default()
    };
    let replaced = edited_plan(
        "implementation",
        &phases,
        &rows,
        &patch(folders(&["/work/repo/b"])),
        &[],
    )
    .expect("ersetzt");
    assert_eq!(replaced.updated[0].folders, folders(&["/work/repo/b"]));
    let removed =
        edited_plan("implementation", &phases, &rows, &patch(folders(&[])), &[]).expect("entfernt");
    assert_eq!(removed.updated[0].folders, None);
    // Ohne das Feld bleibt die Liste, auch wenn ein anderes Feld sich ändert.
    let untouched = edited_plan(
        "implementation",
        &phases,
        &rows,
        &PlanEdit {
            change: vec![StationPatch {
                id: "a-1".to_owned(),
                stage: Some("Neu".to_owned()),
                ..StationPatch::default()
            }],
            ..PlanEdit::default()
        },
        &[],
    )
    .expect("andere Änderung");
    assert_eq!(untouched.updated[0].folders, folders(&["/work/repo/a"]));
}

#[test]
fn an_edit_cannot_give_a_station_by_you_folders() {
    let yours = StationInput {
        stage: "Freigabe".to_owned(),
        by: Some("you".to_owned()),
        ..StationInput::default()
    };
    let rows = [station_row("phase", 0, "a-1".to_owned(), &yours)];
    let edit = PlanEdit {
        change: vec![StationPatch {
            id: "a-1".to_owned(),
            folders: folders(&["/work/repo"]),
            ..StationPatch::default()
        }],
        ..PlanEdit::default()
    };
    let error =
        edited_plan("implementation", &[phase()], &rows, &edit, &[]).expect_err("durch dich");
    assert_eq!(error, FOLDERS_ONLY_AT_AGENTS);
}

#[test]
fn the_fix_round_inherits_the_folders() {
    let builder = station_row("phase", 0, "a-1".to_owned(), &agent(&["/work/repo/a"]));
    let mut review = station_row(
        "phase",
        1,
        "a-2".to_owned(),
        &StationInput {
            stage: "Review".to_owned(),
            after: Some(vec!["a-1".to_owned()]),
            folders: folders(&["/work/repo/b"]),
            ..StationInput::default()
        },
    );
    review.session_id = Some("review".to_owned());
    review.started_at = Some(2.0);
    let stored = StoredImplementation {
        row: implementation_row(),
        phases: vec![PhaseRow {
            id: "phase".to_owned(),
            implementation_id: "implementation".to_owned(),
            position: 0,
            key: "a".to_owned(),
            title: "A".to_owned(),
            description: String::new(),
            wave: None,
            mark: None,
        }],
        stations: vec![builder, review],
        changes: Vec::new(),
    };
    let view = build_view(
        &stored,
        &HashMap::new(),
        &HashMap::new(),
        &HashMap::new(),
        &[],
    );
    let phase = &view.phases[0];
    assert_eq!(phase.stations[0].folders, folders(&["/work/repo/a"]));
    let rows = fix_stations(phase, &phase.stations[1], &[]);
    assert_eq!(rows[0].stage, "Fix-Runde");
    assert_eq!(rows[0].folders, folders(&["/work/repo/a"]));
    assert_eq!(rows[1].stage, "Review");
    assert_eq!(rows[1].folders, folders(&["/work/repo/b"]));
}

fn implementation_row() -> ImplementationRow {
    ImplementationRow {
        id: "implementation".to_owned(),
        project_id: Some("project".to_owned()),
        sprint_id: None,
        name: "Umsetzung".to_owned(),
        source: String::new(),
        created_by_session_id: None,
        created_at: 1.0,
        finished_at: None,
        auto_start: false,
        stop_after_current: false,
        pending_change: None,
        auto_resume: false,
        cancelled_at: None,
        pending_cancel: None,
        master_session_id: None,
    }
}

#[test]
fn the_folders_survive_the_database_and_none_stays_none() {
    let database = Database::open(Path::new(":memory:")).expect("Datenbank");
    let with = station_row(
        "phase",
        0,
        "a-1".to_owned(),
        &agent(&["/work/repo/a", "/work/repo/b"]),
    );
    let without = station_row("phase", 1, "a-2".to_owned(), &agent(&[]));
    assert_eq!(without.folders, None);
    let phase_row = PhaseRow {
        id: "phase".to_owned(),
        implementation_id: "implementation".to_owned(),
        position: 0,
        key: "a".to_owned(),
        title: "A".to_owned(),
        description: String::new(),
        wave: None,
        mark: None,
    };
    database
        .with(|connection| {
            connection.execute_batch("PRAGMA foreign_keys = OFF")?;
            implementations::insert(
                connection,
                &implementation_row(),
                &[phase_row],
                &[with, without],
            )
        })
        .expect("angelegt");
    let loaded = database
        .with(|connection| implementations::load(connection, "implementation"))
        .expect("gelesen")
        .expect("vorhanden");
    assert_eq!(
        loaded.stations[0].folders,
        folders(&["/work/repo/a", "/work/repo/b"])
    );
    assert_eq!(loaded.stations[1].folders, None);
    // Eine Änderung schreibt die Liste neu, eine leere löscht sie.
    let edit = PlanEdit {
        change: vec![StationPatch {
            id: "a-1".to_owned(),
            folders: folders(&[]),
            ..StationPatch::default()
        }],
        ..PlanEdit::default()
    };
    let edited =
        edited_plan("implementation", &[phase()], &loaded.stations, &edit, &[]).expect("Delta");
    database
        .with(|connection| {
            implementations::apply_plan_edit(connection, "implementation", &edited, None)
        })
        .expect("geschrieben");
    let reloaded = database
        .with(|connection| implementations::load(connection, "implementation"))
        .expect("gelesen")
        .expect("vorhanden");
    assert_eq!(reloaded.stations[0].folders, None);
}
