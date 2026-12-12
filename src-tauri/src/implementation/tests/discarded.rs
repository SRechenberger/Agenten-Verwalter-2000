//! Verwerfen (Taiga 426): `remove` nimmt eine gescheiterte Station aus dem Ablauf. Sie bleibt mit Fehler und
//! Ausgabe, zählt nicht mehr, startet nie wieder, und keine Station darf auf sie warten.
use super::*;
use crate::db::implementations::CommandRow;
use crate::implementation::model::{ChangeSummary, StationWorktree};
use crate::implementation::worktree::check_single_writers;
use crate::worktrees::model::WorktreeAccess;

const REASON: &str = "Schritt 2: Exit 1";

/// Eine gescheiterte Befehls-Station: begonnen, kein Schritt läuft, Grund und Ausgabe stehen da.
fn failed_command(id: &str, after: &[&str]) -> StationRow {
    let mut row = command_node(id, after, &["git --version", "git status"]);
    row.started_at = Some(1.0);
    row.command = Some(CommandRow {
        error: Some(REASON.to_owned()),
        output: Some("fatal: nein".to_owned()),
        ..row.command.take().unwrap_or_default()
    });
    row
}

/// Eine Agenten-Station mit der Session `session`, die der Test beschreibt.
fn agent_with_session(id: &str, after: &[&str]) -> StationRow {
    let mut row = node(id, after);
    row.session_id = Some("session".to_owned());
    row.started_at = Some(1.0);
    row
}

/// Die Ansicht dieser Zeilen mit der Session `session` im gegebenen Zustand.
fn view_with_session(rows: Vec<StationRow>, session: SessionLive) -> ImplementationView {
    let stored = StoredImplementation {
        row: implementation_row(),
        phases: vec![phase_row()],
        stations: rows,
        changes: Vec::new(),
    };
    let live = HashMap::from([("session".to_owned(), session)]);
    build_view(&stored, &live, &HashMap::new(), &HashMap::new(), &[])
}

fn edited_in(
    view: &ImplementationView,
    rows: &[StationRow],
    edit: Value,
) -> Result<edit::EditedPlan, String> {
    edit::edited_plan("implementation", &view.phases, rows, &delta(edit), &[])
}

fn refusal(view: &ImplementationView, rows: &[StationRow], id: &str) -> String {
    edited_in(view, rows, json!({ "remove": [id] }))
        .map(|_| ())
        .expect_err("abgelehnt")
}

fn discard_sentence(id: &str, reason: &str) -> String {
    format!(
        "remove[0]: Station „{id}“ {reason} und lässt sich nicht verwerfen; verwerfen lassen sich nur gescheiterte Stationen."
    )
}

fn store(database: &Database, edited: &edit::EditedPlan) -> bool {
    database
        .with(|connection| {
            implementation_rows::apply_plan_edit(connection, "implementation", edited, None)
        })
        .expect("schreibbar")
}

#[test]
fn a_failed_command_station_is_discarded_by_remove_and_keeps_error_and_output() {
    let rows = vec![failed_command("c", &[])];
    let before = graph(rows.clone());
    assert_eq!(shown(&before, "c").state, StationState::Error);
    assert!(may_be_marked_done(&before, shown(&before, "c")));
    let edited = edited_with(rows.clone(), json!({ "remove": ["c"] })).expect("verwirft");
    assert_eq!(edited.discarded, ["c"]);
    assert!(edited.removed.is_empty(), "die Zeile wird nicht gelöscht");
    assert_eq!(edited.summary.discarded, [format!("c (Fehler: {REASON})")]);
    let database = database_with(&rows);
    assert!(store(&database, &edited));
    let view = view_from(&database);
    let station = station_of(&view, "c");
    assert_eq!(station.state, StationState::Discarded);
    assert_eq!(station.discarded_at, Some(edited.discarded_at));
    assert_eq!(station.start_error.as_deref(), Some(REASON));
    assert_eq!(station.output.as_deref(), Some("fatal: nein"));
    assert!(!may_be_marked_done(&view, station));
    assert!(matches!(
        start::refuse_discarded(station),
        Err(CommandError::Implementation(sentence))
            if sentence == "Station „c“ ist verworfen und startet nicht mehr."
    ));
}

#[test]
fn remove_discards_a_failed_station_only_once_and_refuses_it_again_in_the_same_change() {
    let rows = vec![failed_command("c", &[])];
    assert_eq!(
        edited_with(rows, json!({ "remove": ["c", "c"] })).map(|_| ()),
        Err("remove[1]: Station „c“ ist schon verworfen.".to_owned())
    );
}

#[test]
fn the_database_never_starts_a_discarded_station() {
    let mut command = failed_command("c", &[]);
    let mut message = node("m", &[]);
    message.kind = model::StationKind::Message;
    message.started_at = Some(1.0);
    message.message = Some(crate::db::implementations::MessageRow {
        to: "master".to_owned(),
        text: "x".to_owned(),
        sent: None,
        error: Some("keine Session".to_owned()),
    });
    // Nicht begonnen und verworfen: nur die Sperre selbst hält `station_may_start` falsch.
    let mut waiting = node("w", &[]);
    for row in [&mut command, &mut message, &mut waiting] {
        row.discarded_at = Some(5.0);
    }
    let database = database_with(&[command, message, waiting]);
    let ((command_started, message_started), may_start) = database
        .with(|connection| {
            Ok((
                (
                    implementation_rows::begin_command_run(connection, "c", 9.0)?,
                    implementation_rows::begin_message_run(connection, "m", 9.0)?,
                ),
                implementation_rows::station_may_start(connection, "w")?,
            ))
        })
        .expect("lesbar");
    assert!(!command_started, "begin_command_run startet sie nicht");
    assert!(!message_started, "begin_message_run startet sie nicht");
    assert!(!may_start, "station_may_start sagt nein");
    assert!(
        stored_stations(&database)
            .iter()
            .all(|row: &StationRow| row.started_at != Some(9.0)),
        "nichts wurde geschrieben"
    );
}

#[test]
fn a_discarded_station_without_a_reason_is_named_with_error_only() {
    let mut row = agent_with_session("a", &[]);
    row.start_error = None;
    let view = view_with_session(vec![row.clone()], error_session(false));
    let edited = edited_in(&view, &[row], json!({ "remove": ["a"] })).expect("verwirft");
    assert_eq!(edited.summary.discarded, ["a (Fehler)"]);
}

#[test]
fn remove_refuses_each_state_that_is_not_failed_with_its_own_sentence() {
    let mut running = command_node("c", &[], &["git --version"]);
    running.started_at = Some(1.0);
    if let Some(run) = running.command.as_mut() {
        run.step = Some(1);
    }
    let rows = vec![running];
    assert_eq!(
        refusal(&graph(rows.clone()), &rows, "c"),
        discard_sentence("c", "läuft")
    );

    let mut restarting = agent_with_session("a", &[]);
    restarting.on_error = OnError::RestartOnce;
    let rows = vec![restarting];
    let view = view_with_session(rows.clone(), error_session(true));
    assert!(shown(&view, "a").restarting);
    assert_eq!(
        refusal(&view, &rows, "a"),
        discard_sentence("a", "wartet auf ihren Neustart „Bei Fehler“")
    );

    let mut reported = reported_row(0);
    reported.id = "r".to_owned();
    reported.plan_id = "r".to_owned();
    reported.session_id = Some("session".to_owned());
    let rows = vec![reported];
    let view = view_with_session(rows.clone(), session_live(SessionStatus::Completed));
    assert_eq!(shown(&view, "r").state, StationState::Reported);
    assert_eq!(
        refusal(&view, &rows, "r"),
        discard_sentence("r", "ist gemeldet")
    );

    let rows = vec![finished(node("d", &[]))];
    assert_eq!(
        refusal(&graph(rows.clone()), &rows, "d"),
        discard_sentence("d", "ist fertig")
    );

    let mut gone = failed_command("g", &[]);
    gone.discarded_at = Some(5.0);
    let rows = vec![gone];
    assert_eq!(
        refusal(&graph(rows.clone()), &rows, "g"),
        "remove[0]: Station „g“ ist schon verworfen."
    );
}

#[test]
fn remove_still_deletes_a_station_that_has_not_begun_and_hands_on_its_predecessors() {
    let mut waiting = node("w", &["a"]);
    waiting.start_error = Some("Agent fehlt".to_owned());
    let rows = vec![finished(node("a", &[])), waiting, node("n", &["w"])];
    let edited = edited_with(rows, json!({ "remove": ["w"] })).expect("entfernt");
    assert_eq!(edited.removed, ["w"]);
    assert!(edited.discarded.is_empty(), "auch mit Startfehler");
    assert_eq!(after_in(&edited.updated, "n"), ["a"]);
}

#[test]
fn a_successor_that_is_neither_rehung_nor_removed_fails_the_change() {
    let rows = vec![
        finished(node("a", &[])),
        failed_command("k", &["a"]),
        node("s1", &["k"]),
        node("s2", &["k"]),
    ];
    let one = vec![rows[0].clone(), rows[1].clone(), rows[2].clone()];
    assert_eq!(
        edited_with(one, json!({ "remove": ["k"] })).map(|_| ()),
        Err("remove[0]: k wird verworfen, aber s1 wartet noch auf sie; hänge s1 mit change.after um oder entferne sie.".to_owned())
    );
    assert_eq!(
        edited_with(rows.clone(), json!({ "remove": ["k"] })).map(|_| ()),
        Err("remove[0]: k wird verworfen, aber s1, s2 warten noch auf sie; hänge sie mit change.after um oder entferne sie.".to_owned())
    );
    let rehung = json!({ "remove": ["k"], "change": [
        { "id": "s1", "after": ["a"] }, { "id": "s2", "after": ["a"] }
    ] });
    let edited = edited_with(rows.clone(), rehung).expect("umgehängt");
    assert_eq!(edited.discarded, ["k"]);
    let removed = edited_with(rows, json!({ "remove": ["k", "s1", "s2"] })).expect("entfernt");
    assert_eq!((removed.discarded.len(), removed.removed.len()), (1, 2));
}

#[test]
fn a_new_station_after_an_earlier_discarded_one_fails_with_the_third_sentence() {
    let mut gone = failed_command("k", &[]);
    gone.discarded_at = Some(5.0);
    let rows = vec![gone];
    let edit = json!({ "add": [{ "lane": "1", "stage": "Neu", "id": "neu", "after": ["k"] }] });
    assert_eq!(
        edited_with(rows.clone(), edit).map(|_| ()),
        Err(
            "neu wartet auf k, die verworfen ist; hänge neu mit change.after um oder entferne sie."
                .to_owned()
        )
    );
    let fine = json!({ "add": [{ "lane": "1", "stage": "Neu", "id": "neu", "after": [] }] });
    assert!(edited_with(rows, fine).is_ok());
}

#[test]
fn set_phases_refuses_a_new_station_that_waits_for_a_discarded_one() {
    let mut gone = failed_command("k", &[]);
    gone.discarded_at = Some(5.0);
    let rows = vec![gone];
    let view = graph(rows.clone());
    let waits = inputs(json!([{ "key": "2", "title": "Neu", "stations": [
        { "stage": "Merge 2", "id": "m2", "after": ["k"] }
    ] }]));
    assert_eq!(
        changes::replanned(&view, &waits, &rows).map(|_| ()),
        Err(
            "m2 wartet auf k, die verworfen ist; hänge m2 mit change.after um oder entferne sie."
                .to_owned()
        )
    );
    let free = inputs(json!([{ "key": "2", "title": "Neu", "stations": [
        { "stage": "Merge 2", "id": "m2", "after": [] }
    ] }]));
    assert!(changes::replanned(&view, &free, &rows).is_ok());
}

#[test]
fn a_failed_agent_station_with_a_write_worktree_is_discarded_and_no_longer_a_writer() {
    let folder = std::env::temp_dir()
        .join("verwerfen")
        .join("repo-wt-feat-x");
    let spec = StationWorktree {
        path: Some(folder.to_string_lossy().into_owned()),
        access: Some(WorktreeAccess::Write),
        ..StationWorktree::default()
    };
    let folder_of = |row: &StationRow| -> Option<std::path::PathBuf> {
        row.worktree
            .as_ref()
            .and_then(|spec: &StationWorktree| spec.path.as_ref())
            .map(std::path::PathBuf::from)
    };
    let mut writer = agent_with_session("w", &[]);
    writer.worktree = Some(spec.clone());
    writer.worktree_id = Some(7);
    let rows = vec![writer];
    let view = view_with_session(rows.clone(), error_session(false));
    assert_eq!(shown(&view, "w").state, StationState::Error);
    let add = json!({ "lane": "1", "stage": "Neu", "id": "n", "after": [],
        "worktree": { "path": spec.path, "access": "write" } });
    let blocked = edited_in(&view, &rows, json!({ "add": [add.clone()] })).expect("gültig");
    assert!(check_single_writers(&blocked.plan, &folder_of).is_err());
    let database = database_with(&rows);
    let working = |database: &Database| {
        database
            .with(|connection| implementation_rows::working_in_worktree(connection, 7))
            .expect("lesbar")
    };
    assert_eq!(working(&database).len(), 1, "vorher ein Schreiber");
    let edited =
        edited_in(&view, &rows, json!({ "remove": ["w"], "add": [add] })).expect("verwirft");
    assert_eq!(edited.discarded, ["w"]);
    check_single_writers(&edited.plan, &folder_of).expect("die verworfene schreibt nicht mehr");
    assert!(store(&database, &edited));
    assert!(working(&database).is_empty(), "nach dem Verwerfen keiner");
    assert!(
        database
            .with(|connection| implementation_rows::worktree_has_finished_station(connection, 7))
            .expect("lesbar"),
        "eine verworfene zählt wie eine fertige"
    );
}

#[test]
fn the_answer_names_each_station_that_is_still_failed_and_not_discarded() {
    let rows = vec![failed_command("k", &[]), failed_command("l", &[])];
    let view = graph(rows);
    let sentence = |id: &str| {
        format!(
            " {id} steht noch im Fehler: verwirf sie mit remove, oder der Nutzer wiederholt sie mit ▶."
        )
    };
    assert_eq!(
        edit::still_failed(&view, &[]),
        format!("{}{}", sentence("k"), sentence("l")),
        "in der Reihenfolge des Plans"
    );
    assert_eq!(edit::still_failed(&view, &["k".to_owned()]), sentence("l"));
    assert_eq!(
        edit::still_failed(&view, &["k".to_owned(), "l".to_owned()]),
        ""
    );
}

#[test]
fn a_discarded_station_is_not_counted_and_does_not_raise_urgency_or_a_card() {
    use crate::dashboard::model::{DashboardFlowState, DashboardTaskKind, ProjectFacts, Snapshot};
    let mut gone = failed_command("k", &["a"]);
    gone.discarded_at = Some(5.0);
    let view = graph(vec![finished(node("a", &[])), gone]);
    assert_eq!(shown(&view, "k").state, StationState::Discarded);
    assert_eq!((view.stations_done, view.stations_total), (1, 1));
    assert_eq!(view.current_phase, 1);
    let all = view.phases.iter().flat_map(|phase| phase.stations.iter());
    assert_eq!(urgency_of(all), StationState::Done);
    assert_ne!(view.urgency, StationState::Error);
    let snapshot = Snapshot {
        projects: vec![ProjectFacts {
            id: "project".to_owned(),
            name: "Vorhaben".to_owned(),
            group_name: None,
        }],
        sessions: Vec::new(),
        flows: vec![crate::dashboard::flow_facts(&view)],
        ..Snapshot::default()
    };
    let dashboard = crate::dashboard::build(&snapshot, 100.0);
    let kinds: Vec<DashboardTaskKind> = dashboard.tasks.iter().map(|task| task.kind).collect();
    assert!(!kinds.contains(&DashboardTaskKind::Error), "{kinds:?}");
    // Die Umsetzung hat hier keinen Master; sonst legt die verworfene Station keine Karte an.
    assert!(
        kinds
            .iter()
            .all(|kind: &DashboardTaskKind| *kind == DashboardTaskKind::MasterMissing),
        "keine Karte der Station: {kinds:?}"
    );
    let flow = dashboard.flows.first().expect("eine Umsetzung");
    assert_ne!(flow.state, DashboardFlowState::Error);
    assert_eq!((flow.stations_done, flow.stations_total), (1, 1));
}

#[test]
fn project_progress_leaves_a_discarded_station_out() {
    let mut gone = failed_command("k", &[]);
    gone.discarded_at = Some(5.0);
    let database = database_with(&[finished(node("a", &[])), gone, node("p", &["a"])]);
    let progress = database
        .with(|connection| implementation_rows::project_progress(connection, "project"))
        .expect("lesbar");
    assert_eq!(progress, Some((1, 2)));
}

#[test]
fn discarding_the_last_open_station_finishes_the_implementation_and_wakes_the_master() {
    let rows = vec![finished(node("a", &[])), failed_command("c", &["a"])];
    let before = graph(rows.clone());
    assert_ne!(before.stations_done, before.stations_total);
    let edited = edited_with(rows.clone(), json!({ "remove": ["c"] })).expect("verwirft");
    let database = database_with(&rows);
    assert!(store(&database, &edited));
    let view = view_from(&database);
    assert_eq!(view.stations_done, view.stations_total, "keine offene mehr");
    let finished = view.stations_done == view.stations_total;
    assert_eq!(
        wake::events_after_own_finish("c", finished, false),
        [wake::WakeEvent::Finished {
            station_id: "c".to_owned()
        }]
    );
    assert!(
        wake::events_after_own_finish("c", finished, true).is_empty(),
        "im Sprint weckt allein „Sprint fertig“"
    );
    assert!(wake::events_after_own_finish("c", false, false).is_empty());
}

#[test]
fn the_note_of_a_change_names_the_discarded_station_and_its_count_drops() {
    let summary = ChangeSummary {
        added: vec!["C-8".to_owned(), "C-9".to_owned()],
        changed: vec!["C-6".to_owned()],
        discarded: vec!["C-7 (Fehler: Schritt 2: Exit 1)".to_owned()],
        ..ChangeSummary::default()
    };
    assert_eq!(
        changes::describe(&summary),
        "neu C-8/C-9, geändert C-6, verwirft C-7 (Fehler: Schritt 2: Exit 1)"
    );
    let rows = vec![finished(node("a", &[])), failed_command("c", &["a"])];
    let view = graph(rows.clone());
    let edited = edited_in(
        &view,
        &rows,
        json!({ "remove": ["c"], "add": [{ "lane": "1", "stage": "Neu", "after": ["a"] }] }),
    )
    .expect("verwirft und fügt an");
    let row = edit::change_row(&view, &edited, "session");
    assert_eq!((row.stations_before, row.stations_after), (2, 2));
    let summary: ChangeSummary = serde_json::from_str(&row.summary).expect("lesbar");
    assert_eq!(summary.discarded, [format!("c (Fehler: {REASON})")]);
    assert!(changes::describe(&edited.summary).contains(&format!("verwirft c (Fehler: {REASON})")));
}

#[test]
fn a_proposed_discard_fails_when_the_station_was_restarted_before_it_was_taken() {
    let rows = vec![failed_command("c", &[])];
    let edit = json!({ "remove": ["c"] });
    assert!(edited_with(rows.clone(), edit.clone()).is_ok());
    // Bis zum „Übernehmen“ läuft sie wieder: Der Stand von jetzt lehnt mit dem Satz des Vertrags ab.
    let mut restarted = rows[0].clone();
    if let Some(run) = restarted.command.as_mut() {
        run.error = None;
        run.step = Some(1);
    }
    let rows = vec![restarted];
    assert_eq!(
        edited_with(rows.clone(), edit).map(|_| ()),
        Err(discard_sentence("c", "läuft"))
    );
    assert_eq!(
        graph(rows).phases[0].stations[0].state,
        StationState::Running
    );
}

#[test]
fn the_write_guard_rolls_the_whole_change_back_when_a_station_was_accepted_meanwhile() {
    let rows = vec![failed_command("c", &[]), failed_command("d", &[])];
    let edited = edited_with(rows.clone(), json!({ "remove": ["c", "d"] })).expect("verwirft");
    let database = database_with(&rows);
    database
        .with(|connection| implementation_rows::complete_station(connection, "d", 9.0, "von Hand"))
        .expect("schreibbar");
    assert!(!store(&database, &edited), "d ist inzwischen fertig");
    assert!(
        stored_stations(&database)
            .iter()
            .all(|row: &StationRow| row.discarded_at.is_none()),
        "auch c bleibt unverworfen"
    );
}

#[test]
fn the_migration_adds_discarded_at_to_existing_stations_as_null() {
    use crate::db::migrations;
    let previous = migrations::LATEST as usize - 1;
    let mut connection = rusqlite::Connection::open_in_memory().expect("Datenbank");
    for script in migrations::first(previous) {
        connection.execute_batch(script).expect("alte Migration");
    }
    connection
        .execute_batch(&format!(
            "PRAGMA user_version = {previous}; \
             INSERT INTO projects (id, name, created_at) VALUES ('project', 'V', 1.0); \
             INSERT INTO implementations (id, project_id, name, source, created_at) \
                 VALUES ('implementation', 'project', 'U', '', 1.0); \
             INSERT INTO implementation_phases (id, implementation_id, position, key, title, description) \
                 VALUES ('phase', 'implementation', 0, '1', 'P', ''); \
             INSERT INTO implementation_stations (id, phase_id, position, stage) \
                 VALUES ('a', 'phase', 0, 'Umsetzung'), ('b', 'phase', 1, 'Review');"
        ))
        .expect("Bestand");
    migrations::run(&mut connection).expect("wandert");
    let version: u32 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .expect("Version");
    assert_eq!(version, migrations::LATEST);
    let (all, discarded): (u32, u32) = connection
        .query_row(
            "SELECT COUNT(*), COUNT(discarded_at) FROM implementation_stations",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("Spalte da");
    assert_eq!((all, discarded), (2, 0));
}

#[test]
fn a_finish_without_the_masters_decision_wakes_him_with_finished_outside_a_sprint() {
    let finished = || wake::WakeEvent::Finished {
        station_id: "m".to_owned(),
    };
    assert_eq!(
        wake::events_after_own_finish("m", true, false),
        [finished()]
    );
    assert!(
        wake::events_after_own_finish("m", true, true).is_empty(),
        "im Sprint F6"
    );
    assert!(
        wake::events_after_own_finish("m", false, false).is_empty(),
        "nicht fertig"
    );
    assert!(
        wake::events_after_acceptance("m", true, true).is_empty(),
        "die Annahme durch den Master selbst bleibt, wie sie war"
    );
}

#[test]
fn the_finished_wake_names_the_last_station_as_discarded_with_or_without_a_reason() {
    assert_eq!(
        wake::discarded_result(Some("Schritt 1: Exit 1")),
        "verworfen (Fehler: Schritt 1: Exit 1)"
    );
    assert_eq!(wake::discarded_result(None), "verworfen");
    assert_eq!(wake::discarded_result(Some("")), "verworfen");
}
