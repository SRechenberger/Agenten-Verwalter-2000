//! Das Feld `worktree` im Plan (ADR 093): ein Schreiber je Worktree, nur an Agenten-Stationen, und die
//! Fix-Runde erbt es.
use std::collections::HashMap;
use std::path::PathBuf;

use super::check_single_writers;
use crate::db::implementations::{ImplementationRow, PhaseRow, StationRow, StoredImplementation};
use crate::implementation::edit::edited_plan;
use crate::implementation::model::{
    PhaseView, PlanEdit, StationAddition, StationInput, StationPatch, StationWorktree,
    validate_station,
};
use crate::implementation::{build_view, fix_stations, station_row};
use crate::worktrees::model::WorktreeAccess;

fn folder() -> PathBuf {
    std::env::temp_dir().join("work").join("repo-wt-feat-x")
}

fn spec(access: WorktreeAccess) -> StationWorktree {
    StationWorktree {
        path: Some(folder().to_string_lossy().into_owned()),
        access: Some(access),
        ..StationWorktree::default()
    }
}

fn input(stage: &str, after: &[&str], worktree: Option<StationWorktree>) -> StationInput {
    StationInput {
        stage: stage.to_owned(),
        after: Some(after.iter().map(|id| (*id).to_owned()).collect()),
        worktree,
        ..StationInput::default()
    }
}

fn row(plan_id: &str, after: &[&str], worktree: Option<StationWorktree>) -> StationRow {
    station_row(
        "phase",
        0,
        plan_id.to_owned(),
        &input("Umsetzung", after, worktree),
    )
}

fn folder_of(row: &StationRow) -> Option<PathBuf> {
    row.worktree
        .as_ref()
        .and_then(|spec| spec.path.as_ref())
        .map(PathBuf::from)
}

#[test]
fn two_unordered_writers_on_one_worktree_are_refused() {
    let plan = [
        row("a-1", &[], Some(spec(WorktreeAccess::Write))),
        row("b-1", &[], Some(spec(WorktreeAccess::Write))),
    ];
    let error = check_single_writers(&plan, &folder_of).expect_err("zwei Schreiber");
    assert_eq!(
        error,
        format!(
            "Abgelehnt: b-1 und a-1 könnten gleichzeitig in {} schreiben. Ein Worktree hat zu jeder \
             Zeit höchstens einen Schreiber. Ordne b-1 nach a-1 (after) oder nenne einen eigenen \
             Worktree (worktree: {{ repository, branch }}).",
            folder().display()
        )
    );
}

#[test]
fn ordered_writers_on_one_worktree_are_accepted() {
    // Über eine Zwischenstation ohne Worktree: Die Ordnung gilt transitiv.
    let plan = [
        row("a-1", &[], Some(spec(WorktreeAccess::Write))),
        row("r-1", &["a-1"], None),
        row("b-1", &["r-1"], Some(spec(WorktreeAccess::Write))),
    ];
    check_single_writers(&plan, &folder_of).expect("geordnet");
}

#[test]
fn a_reader_beside_a_writer_is_accepted() {
    let plan = [
        row("a-1", &[], Some(spec(WorktreeAccess::Write))),
        row("r-1", &[], Some(spec(WorktreeAccess::Read))),
    ];
    check_single_writers(&plan, &folder_of).expect("ein Leser stört nicht");
}

#[test]
fn a_finished_writer_no_longer_counts() {
    let mut first = row("a-1", &[], Some(spec(WorktreeAccess::Write)));
    first.completed_at = Some(1.0);
    let plan = [first, row("b-1", &[], Some(spec(WorktreeAccess::Write)))];
    check_single_writers(&plan, &folder_of).expect("der erste ist fertig");
}

#[test]
fn an_edit_that_adds_a_parallel_writer_is_refused() {
    let phases = [PhaseView {
        id: "phase".to_owned(),
        key: "a".to_owned(),
        title: "A".to_owned(),
        description: String::new(),
        wave: None,
        mark: None,
        stations: Vec::new(),
    }];
    let rows = [row("a-1", &[], Some(spec(WorktreeAccess::Write)))];
    let parallel = PlanEdit {
        add: vec![StationAddition {
            lane: "a".to_owned(),
            station: input("Umsetzung", &[], Some(spec(WorktreeAccess::Write))),
        }],
        ..PlanEdit::default()
    };
    let edited = edited_plan("implementation", &phases, &rows, &parallel, &[]).expect("Delta");
    let error = check_single_writers(&edited.plan, &folder_of).expect_err("parallel");
    assert!(
        error.starts_with("Abgelehnt: a-2 und a-1 könnten gleichzeitig in"),
        "{error}"
    );
    let ordered = PlanEdit {
        add: vec![StationAddition {
            lane: "a".to_owned(),
            station: input("Umsetzung", &["a-1"], Some(spec(WorktreeAccess::Write))),
        }],
        ..PlanEdit::default()
    };
    let edited = edited_plan("implementation", &phases, &rows, &ordered, &[]).expect("Delta");
    check_single_writers(&edited.plan, &folder_of).expect("nach a-1");
}

#[test]
fn a_command_station_cannot_name_a_worktree() {
    let command = StationInput {
        stage: "Prüfen".to_owned(),
        by: Some("command".to_owned()),
        command: Some(vec!["git status".to_owned()]),
        worktree: Some(spec(WorktreeAccess::Read)),
        ..StationInput::default()
    };
    let error = validate_station("phases[0].stations[0]", &command).expect_err("Befehl");
    assert!(
        error.starts_with("phases[0].stations[0].worktree: nur an Agenten-Stationen"),
        "{error}"
    );
    for by in ["you", "message"] {
        let station = StationInput {
            stage: "X".to_owned(),
            by: Some(by.to_owned()),
            to: (by == "message").then(|| "master".to_owned()),
            text: (by == "message").then(|| "Hallo".to_owned()),
            worktree: Some(spec(WorktreeAccess::Write)),
            ..StationInput::default()
        };
        let error = validate_station("s", &station).expect_err(by);
        assert!(
            error.starts_with("s.worktree: nur an Agenten-Stationen"),
            "{error}"
        );
    }
}

#[test]
fn an_edit_cannot_give_a_station_by_you_a_worktree() {
    let phases = [PhaseView {
        id: "phase".to_owned(),
        key: "a".to_owned(),
        title: "A".to_owned(),
        description: String::new(),
        wave: None,
        mark: None,
        stations: Vec::new(),
    }];
    let yours = StationInput {
        stage: "Freigabe".to_owned(),
        by: Some("you".to_owned()),
        ..StationInput::default()
    };
    let rows = [station_row("phase", 0, "a-1".to_owned(), &yours)];
    let edit = PlanEdit {
        change: vec![StationPatch {
            id: "a-1".to_owned(),
            worktree: Some(spec(WorktreeAccess::Write)),
            ..StationPatch::default()
        }],
        ..PlanEdit::default()
    };
    let error = edited_plan("implementation", &phases, &rows, &edit, &[]).expect_err("durch dich");
    assert!(
        error.starts_with("change[0].worktree: nur an Agenten-Stationen"),
        "{error}"
    );
}

#[test]
fn the_worktree_has_exactly_one_form() {
    let both = StationWorktree {
        repository: Some("repo".to_owned()),
        branch: Some("feat/x".to_owned()),
        ..spec(WorktreeAccess::Write)
    };
    let without_branch = StationWorktree {
        repository: Some("repo".to_owned()),
        ..StationWorktree::default()
    };
    let relative = StationWorktree {
        path: Some("repo-wt-x".to_owned()),
        ..StationWorktree::default()
    };
    for (worktree, expected) in [
        (
            both,
            "s.worktree: genau eines von path oder repository mit branch",
        ),
        (
            without_branch,
            "s.worktree: genau eines von path oder repository mit branch",
        ),
        (
            relative,
            "s.worktree.path: ein absoluter Ordner, nicht „repo-wt-x“",
        ),
    ] {
        let station = input("Umsetzung", &[], Some(worktree));
        assert_eq!(
            validate_station("s", &station).expect_err(expected),
            expected
        );
    }
    let planned = StationWorktree {
        repository: Some("repo".to_owned()),
        branch: Some("feat/x".to_owned()),
        base: Some("dev".to_owned()),
        access: Some(WorktreeAccess::Read),
        path: None,
    };
    validate_station("s", &input("Umsetzung", &[], Some(planned))).expect("repository mit branch");
}

#[test]
fn the_fix_round_inherits_the_worktree() {
    let builder = row("a-1", &[], Some(spec(WorktreeAccess::Write)));
    let mut review = station_row(
        "phase",
        1,
        "a-2".to_owned(),
        &input("Review", &["a-1"], Some(spec(WorktreeAccess::Read))),
    );
    review.session_id = Some("review".to_owned());
    review.started_at = Some(2.0);
    let stored = StoredImplementation {
        row: ImplementationRow {
            id: "implementation".to_owned(),
            project_id: Some("project".to_owned()),
            sprint_id: None,
            name: "Umsetzung".to_owned(),
            source: String::new(),
            created_by_session_id: None,
            master_session_id: None,
            created_at: 1.0,
            finished_at: None,
            auto_start: false,
            stop_after_current: false,
            pending_change: None,
            auto_resume: false,
            cancelled_at: None,
            pending_cancel: None,
        },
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
    let reporting = &phase.stations[1];
    let rows = fix_stations(phase, reporting, &[]);
    assert_eq!(rows[0].stage, "Fix-Runde");
    assert_eq!(rows[0].worktree, Some(spec(WorktreeAccess::Write)));
    assert_eq!(rows[1].stage, "Review");
    assert_eq!(rows[1].worktree, Some(spec(WorktreeAccess::Read)));
}
