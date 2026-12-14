//! Sprint-Station (ADR 084): Arten nach dem Zuhause, Felder, Fälligkeit mit „Parallel max.“, Pause und
//! Abbruch, Zustand, erste Nachricht, Wecken und Rückgabe an den Kind-Master, Lesegrenze.
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use super::*;
use crate::agents::event::Mode;
use crate::db::implementations::{
    ImplementationRow, PhaseRow, ProjectStationRow, StationRow, StoredImplementation,
};
use crate::implementation::model::{
    ProjectStation, StationInput, check_kinds_at_home, validate_station,
};
use crate::implementation::{Countdowns, build_view, reporting_session};
use crate::standalone::paths::{Access, Roots};
use crate::worktrees;

fn project_input(by: Option<&str>) -> StationInput {
    StationInput {
        stage: "Vorhaben".to_owned(),
        by: by.map(str::to_owned),
        kind: Some("project".to_owned()),
        project: Some(ProjectInput {
            name: "Basis".to_owned(),
            repositories: vec!["verwalter".to_owned()],
            group: Some("Release".to_owned()),
            priority: Some("high".to_owned()),
        }),
        ..StationInput::default()
    }
}

fn by(by: Option<&str>) -> StationInput {
    StationInput {
        stage: "Schritt".to_owned(),
        by: by.map(str::to_owned),
        command: (by == Some("command")).then(|| vec!["gh pr list".to_owned()]),
        to: (by == Some("message")).then(|| "master".to_owned()),
        text: (by == Some("message")).then(|| "Hallo".to_owned()),
        ..StationInput::default()
    }
}

fn named(stations: &[StationInput]) -> Vec<(String, &StationInput)> {
    stations
        .iter()
        .enumerate()
        .map(|(index, station)| (format!("phases[0].stations[{index}]"), station))
        .collect()
}

#[test]
fn a_sprint_station_in_the_implementation_of_a_project_is_refused_with_field_and_reason() {
    let stations = [project_input(None)];
    let error = check_kinds_at_home(false, &named(&stations)).expect_err("abgelehnt");
    assert!(error.starts_with("phases[0].stations[0].kind:"), "{error}");
    assert!(error.contains("nur in der"), "{error}");
}

#[test]
fn in_the_implementation_of_a_sprint_only_sprint_stations_and_stations_by_you_are_allowed() {
    let allowed = [project_input(None), by(Some("you"))];
    assert_eq!(check_kinds_at_home(true, &named(&allowed)), Ok(()));
    for refused in [
        by(None),
        by(Some("agent")),
        by(Some("command")),
        by(Some("message")),
    ] {
        let stations = [refused];
        let error = check_kinds_at_home(true, &named(&stations)).expect_err("abgelehnt");
        assert!(error.starts_with("phases[0].stations[0]:"), "{error}");
        assert!(error.contains("Umsetzung eines Sprints"), "{error}");
    }
    // Im Vorhaben bleibt alles außer der Sprint-Station erlaubt.
    let usual = [
        by(None),
        by(Some("you")),
        by(Some("command")),
        by(Some("message")),
    ];
    assert_eq!(check_kinds_at_home(false, &named(&usual)), Ok(()));
}

#[test]
fn a_sprint_station_needs_its_project_and_refuses_by_skill_and_the_fields_of_other_kinds() {
    assert_eq!(validate_station("s", &project_input(None)), Ok(()));
    let without = StationInput {
        project: None,
        ..project_input(None)
    };
    let error = validate_station("s", &without).expect_err("ohne Vorhaben");
    assert!(error.starts_with("s.project: bei kind"), "{error}");
    for (field, station) in [
        ("by", project_input(Some("agent"))),
        (
            "skill",
            StationInput {
                skill: Some("implement".to_owned()),
                ..project_input(None)
            },
        ),
        (
            "to",
            StationInput {
                to: Some("master".to_owned()),
                ..project_input(None)
            },
        ),
    ] {
        let error = validate_station("s", &station).expect_err(field);
        assert!(error.starts_with(&format!("s.{field}:")), "{error}");
    }
    let stray = StationInput {
        project: project_input(None).project,
        ..by(None)
    };
    let error = validate_station("s", &stray).expect_err("project ohne kind");
    assert!(error.starts_with("s.project: nur bei kind"), "{error}");
    let wrong_kind = StationInput {
        kind: Some("vorhaben".to_owned()),
        ..project_input(None)
    };
    assert!(
        validate_station("s", &wrong_kind)
            .expect_err("unbekannte Art")
            .starts_with("s.kind:")
    );
}

#[test]
fn an_unknown_priority_or_an_empty_name_of_a_sprint_station_names_the_field() {
    let mut station = project_input(None);
    station.project.as_mut().expect("Vorhaben").priority = Some("dringend".to_owned());
    let error = validate_station("s", &station).expect_err("Priorität");
    assert!(error.starts_with("s.project.priority:"), "{error}");
    let mut station = project_input(None);
    station.project.as_mut().expect("Vorhaben").name = "  ".to_owned();
    let error = validate_station("s", &station).expect_err("Name");
    assert!(error.starts_with("s.project.name:"), "{error}");
}

#[test]
fn a_new_sprint_station_row_keeps_name_repositories_group_and_priority_unbound() {
    let row = row_of(&project_input(None)).expect("Sprint-Station");
    assert_eq!(
        row,
        ProjectStationRow {
            name: "Basis".to_owned(),
            repositories: vec!["verwalter".to_owned()],
            group: Some("Release".to_owned()),
            priority: ProjectPriority::High,
            child_project_id: None,
            child_master_session_id: None,
        }
    );
    assert!(row_of(&by(None)).is_none());
}

fn station(plan_id: &str, after: &[&str]) -> StationRow {
    StationRow {
        id: format!("id-{plan_id}"),
        phase_id: "phase".to_owned(),
        position: 0,
        stage: "Vorhaben".to_owned(),
        model: None,
        kind: StationKind::Project,
        skill: None,
        brief: format!("Auftrag {plan_id}"),
        session_id: None,
        started_at: None,
        completed_at: None,
        result: None,
        agent: None,
        agent_used: None,
        endpoint: None,
        planned: None,
        effort: None,
        prompt: None,
        start_error: None,
        edited: false,
        plan_id: plan_id.to_owned(),
        after: after.iter().map(|id| (*id).to_owned()).collect(),
        priority: 0,
        auto_start: None,
        on_error: Default::default(),
        predecessors_may: Default::default(),
        brief_changes: Vec::new(),
        restarts: 0,
        auto_resume: None,
        reported_at: None,
        report: None,
        returns: 0,
        released_at: None,
        vars: BTreeMap::new(),
        command: None,
        message: None,
        project: Some(ProjectStationRow {
            name: format!("Vorhaben {plan_id}"),
            ..ProjectStationRow::default()
        }),
        worktree: None,
        worktree_id: None,
        folders: None,
        discarded_at: None,
    }
}

fn started(mut row: StationRow) -> StationRow {
    row.started_at = Some(1.0);
    let project = row.project.as_mut().expect("Sprint-Station");
    project.child_project_id = Some(format!("p-{}", row.plan_id));
    project.child_master_session_id = Some(format!("m-{}", row.plan_id));
    row
}

fn accepted(mut row: StationRow) -> StationRow {
    row = started(row);
    row.completed_at = Some(2.0);
    row.result = Some(format!("{} fertig", row.plan_id));
    row
}

fn reported(mut row: StationRow) -> StationRow {
    row = started(row);
    row.reported_at = Some(2.0);
    row.report =
        Some(r#"{"result":"Basis gemergt","note":"PR 181","fix_needed":false}"#.to_owned());
    row
}

fn sprint_view(stations: Vec<StationRow>) -> ImplementationView {
    let stored = StoredImplementation {
        row: ImplementationRow {
            id: "sprint-plan".to_owned(),
            project_id: None,
            sprint_id: Some("sprint".to_owned()),
            name: "Release 0.81.0".to_owned(),
            source: String::new(),
            created_by_session_id: Some("sprint-master".to_owned()),
            master_session_id: Some("sprint-master".to_owned()),
            created_at: 0.0,
            finished_at: None,
            auto_start: true,
            stop_after_current: false,
            pending_change: None,
            auto_resume: false,
            cancelled_at: None,
            pending_cancel: None,
        },
        phases: vec![PhaseRow {
            id: "phase".to_owned(),
            implementation_id: "sprint-plan".to_owned(),
            position: 0,
            key: "S".to_owned(),
            title: "Sprint".to_owned(),
            description: String::new(),
            wave: None,
            mark: None,
        }],
        stations,
        changes: Vec::new(),
    };
    build_view(
        &stored,
        &HashMap::new(),
        &HashMap::new(),
        &HashMap::new(),
        &[],
    )
}

fn sprint(paused: bool, parallel_max: Option<u32>) -> Sprint {
    Sprint {
        id: "sprint".to_owned(),
        title: "Release 0.81.0".to_owned(),
        goal: "0.81.0 ausliefern".to_owned(),
        starts_on: None,
        ends_on: None,
        parallel_max,
        hand_stations: Default::default(),
        paused,
        started: true,
        workspace: String::new(),
        master_session_id: Some("sprint-master".to_owned()),
        implementation_id: Some("sprint-plan".to_owned()),
        created_at: String::new(),
        finished_at: None,
        cancelled_at: None,
    }
}

fn plan_ids(stations: &[&StationView]) -> Vec<String> {
    stations
        .iter()
        .map(|station| station.plan_id.clone())
        .collect()
}

#[test]
fn two_parallel_sprint_stations_start_together_up_to_parallel_max() {
    let view = sprint_view(vec![
        station("S-1", &[]),
        station("S-2", &[]),
        station("S-3", &["S-1", "S-2"]),
    ]);
    assert_eq!(
        plan_ids(&due_projects(&view.phases, Some(2))),
        ["S-1", "S-2"]
    );
    assert_eq!(
        plan_ids(&due_projects(&view.phases, None)),
        ["S-1", "S-2"],
        "ohne Grenze alle bereiten"
    );
    assert_eq!(
        plan_ids(&due_projects(&view.phases, Some(1))),
        ["S-1"],
        "die zweite wartet auf einen Platz von „Parallel max.“"
    );
}

#[test]
fn the_third_sprint_station_starts_after_its_edges_only_once_both_are_accepted() {
    let running = sprint_view(vec![
        started(station("S-1", &[])),
        started(station("S-2", &[])),
        station("S-3", &["S-1", "S-2"]),
    ]);
    assert_eq!(open_count(&running.phases), 2);
    assert!(due_projects(&running.phases, Some(3)).is_empty());
    let one_reported = sprint_view(vec![
        reported(station("S-1", &[])),
        accepted(station("S-2", &[])),
        station("S-3", &["S-1", "S-2"]),
    ]);
    assert!(
        due_projects(&one_reported.phases, Some(3)).is_empty(),
        "gemeldet ist nicht angenommen"
    );
    let both = sprint_view(vec![
        accepted(station("S-1", &[])),
        accepted(station("S-2", &[])),
        station("S-3", &["S-1", "S-2"]),
    ]);
    assert_eq!(open_count(&both.phases), 0, "angenommene zählen nicht");
    assert_eq!(plan_ids(&due_projects(&both.phases, Some(1))), ["S-3"]);
}

#[test]
fn an_open_sprint_station_takes_a_place_of_parallel_max_until_it_is_accepted() {
    let view = sprint_view(vec![reported(station("S-1", &[])), station("S-2", &[])]);
    assert!(
        due_projects(&view.phases, Some(1)).is_empty(),
        "die gemeldete hält ihren Platz"
    );
    assert_eq!(plan_ids(&due_projects(&view.phases, Some(2))), ["S-2"]);
}

#[test]
fn a_paused_or_cancelled_sprint_starts_no_new_sprint_station() {
    let view = sprint_view(vec![station("S-1", &[])]);
    assert!(starts_stations(&view, &sprint(false, None)));
    assert!(!starts_stations(&view, &sprint(true, None)), "pausiert");
    let mut cancelled = view.clone();
    cancelled.cancelled_at = Some(5.0);
    cancelled.finished_at = Some(5.0);
    assert!(
        !starts_stations(&cancelled, &sprint(false, None)),
        "abgebrochen"
    );
    let mut halted = view;
    halted.stop_after_current = true;
    assert!(!starts_stations(&halted, &sprint(false, None)));
}

#[test]
fn after_an_app_restart_no_implementation_is_armed_so_no_sprint_station_starts_by_itself() {
    // `run_pass` startet Sprint-Stationen nur in scharfen Umsetzungen; ein frisches Tor kennt keine.
    let mut countdowns = Countdowns::default();
    assert!(countdowns.armed().is_empty());
    countdowns.arm("sprint-plan");
    assert!(
        countdowns.armed().contains("sprint-plan"),
        "erst ein Ereignis"
    );
}

#[test]
fn a_sprint_station_shows_starting_running_and_reported_without_a_session_of_its_own() {
    let mut beginning = station("S-1", &[]);
    beginning.started_at = Some(1.0);
    let view = sprint_view(vec![
        beginning,
        started(station("S-2", &[])),
        reported(station("S-3", &[])),
        accepted(station("S-4", &[])),
        station("S-5", &[]),
    ]);
    let states: Vec<StationState> = view.phases[0]
        .stations
        .iter()
        .map(|station| station.state)
        .collect();
    assert_eq!(
        states,
        [
            StationState::Starting,
            StationState::Running,
            StationState::Reported,
            StationState::Done,
            StationState::Ready,
        ]
    );
    let bound = &view.phases[0].stations[1];
    assert_eq!(bound.session_id, None, "nicht über session_id gebunden");
    assert_eq!(
        bound.project,
        Some(ProjectStation {
            name: "Vorhaben S-2".to_owned(),
            repositories: Vec::new(),
            group: None,
            priority: ProjectPriority::Normal,
            child_project_id: Some("p-S-2".to_owned()),
            child_master_session_id: Some("m-S-2".to_owned()),
            progress: None,
            master_state: None,
        })
    );
}

#[test]
fn the_report_and_a_return_of_a_sprint_station_belong_to_the_child_master() {
    let view = sprint_view(vec![reported(station("S-1", &[])), station("S-2", &[])]);
    assert_eq!(
        reporting_session(&view.phases[0].stations[0]),
        Some("m-S-1")
    );
    assert_eq!(reporting_session(&view.phases[0].stations[1]), None);
}

#[test]
fn a_turn_of_the_child_master_wakes_the_sprint_master_only_with_a_report() {
    let reported = wake::Outcome::Reported { fix_needed: false };
    assert!(wakes_after_turn(StationKind::Project, reported));
    assert!(!wakes_after_turn(
        StationKind::Project,
        wake::Outcome::Silent
    ));
    assert!(!wakes_after_turn(
        StationKind::Project,
        wake::Outcome::Failed { stopped: false }
    ));
    assert!(
        wakes_after_turn(StationKind::Agent, wake::Outcome::Silent),
        "eine Agent-Station weckt wie bisher"
    );
}

#[test]
fn the_first_message_of_the_child_master_names_sprint_goal_station_and_sprint_master_before_the_brief()
 {
    let view = sprint_view(vec![
        accepted(station("S-1", &[])),
        station("S-2", &["S-1"]),
    ]);
    let master = MasterRef {
        id: "sprint-master".to_owned(),
        number: 1,
        title: "Release planen".to_owned(),
    };
    let message = first_message(
        &sprint(false, Some(2)),
        &view,
        &view.phases[0].stations[1],
        Some(&master),
    );
    let lines: Vec<&str> = message.lines().collect();
    assert_eq!(
        lines[..5],
        [
            "Sprint: „Release 0.81.0“",
            "Sprint-Ziel: 0.81.0 ausliefern",
            "Sprint-Station: S-2 · Vorhaben, Vorhaben „Vorhaben S-2“",
            "Sprint-Master: Session #1 „Release planen“, ID sprint-master",
            "Auftrag: Auftrag S-2",
        ]
    );
    assert!(
        message.contains("- S-1 · Vorhaben: S-1 fertig"),
        "{message}"
    );
    assert!(
        message.contains("implementation_complete_station"),
        "{message}"
    );
}

#[test]
fn a_sprint_station_gets_no_fix_round_but_is_returned_by_the_sprint_master() {
    let view = sprint_view(vec![reported(station("S-1", &[]))]);
    let (followups, hint) =
        crate::implementation::plan_completion_with_types(&view, "id-S-1", true, &[])
            .expect("geprüft");
    assert!(followups.is_empty());
    assert_eq!(hint, None);
}

/// Ein Wegwerf-Ordner unter dem Temp-Ordner; er wird beim Verlassen entfernt.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scratch() -> Scratch {
    let dir = std::env::temp_dir().join(format!("verwalter-lesegrenze-{}", uuid::Uuid::new_v4()));
    for name in ["sprint", "kind", "repo"] {
        fs::create_dir_all(dir.join(name)).expect("Ordner");
    }
    Scratch(dir)
}

#[test]
fn the_rules_of_the_sprint_master_allow_reading_and_forbid_edit_and_write_in_each_child_project() {
    let scratch = scratch();
    let dirs = [scratch.0.join("kind"), scratch.0.join("repo")];
    let rules = worktrees::read_only_rules(&dirs);
    assert_eq!(rules.len(), 2);
    for rule in &rules {
        assert!(
            rule.starts_with("Read(") && rule.ends_with("/**)"),
            "{rule}"
        );
    }
    let denials = worktrees::write_denials(&rules).expect("passt ins Budget");
    for rule in &rules {
        let pattern = &rule["Read(".len()..rule.len() - 1];
        assert!(denials.contains(&format!("Edit({pattern})")), "{denials:?}");
        assert!(
            denials.contains(&format!("Write({pattern})")),
            "{denials:?}"
        );
    }
    // Ein Ticket-Worktree hat `Edit` und `Read` mit demselben Muster: kein Verbot.
    let ticket = vec![
        "Edit(//c/repo-wt-*/**)".to_owned(),
        "Read(//c/repo-wt-*/**)".to_owned(),
    ];
    assert!(
        worktrees::write_denials(&ticket)
            .expect("passt ins Budget")
            .is_empty()
    );
}

#[test]
fn the_own_agent_reads_the_child_projects_only_and_codex_may_not_write_there() {
    let scratch = scratch();
    let workspace = scratch.0.join("sprint");
    let child = scratch.0.join("kind");
    let rules = worktrees::read_only_rules(std::slice::from_ref(&child));
    let roots = Roots::from_args(&workspace, &[], &rules, &workspace.join(".scratchpad"));
    assert_eq!(roots.access(&child.join("datei.md")), Access::ReadOnly);
    assert_eq!(roots.access(&workspace.join("brief.md")), Access::Write);
    let policy =
        crate::codex::policy::turn_policy(Mode::Auto, &workspace, &[], Path::new(""), &rules);
    let writable: Vec<String> = policy["sandboxPolicy"]["writableRoots"]
        .as_array()
        .expect("Liste")
        .iter()
        .map(|root| root.as_str().unwrap_or_default().to_owned())
        .collect();
    let child_text = child.to_string_lossy().into_owned();
    assert!(!writable.contains(&child_text), "{writable:?}");
    assert!(!writable.is_empty(), "der Workspace bleibt schreibbar");
}
