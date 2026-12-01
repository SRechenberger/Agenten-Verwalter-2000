//! Vorhaben pausiert (Taiga 288): das Tor hält alle Wartenden des Vorhabens, ohne Platz und ohne
//! jemanden aufzuhalten; `position` 0 hinter allen anderen.
use super::*;
use crate::sessions::model::WaitsFor;

fn pass_with(
    countdowns: &mut Countdowns,
    limit: Option<u32>,
    waiters: Vec<slots::Waiter>,
) -> Vec<String> {
    let seen = countdowns.releases();
    let claimed = countdowns
        .pass(seen, limit, &[], waiters, 1.0, 2.0)
        .expect("frische Zählung");
    claimed_keys(claimed)
}

fn in_project(project: &str, mut waiter: slots::Waiter) -> slots::Waiter {
    waiter.entry.project_id = Some(project.to_owned());
    waiter
}

#[test]
fn a_paused_project_takes_no_slot_and_blocks_nobody() {
    let mut countdowns = Countdowns::default();
    let waiters = vec![
        in_project("p", station_waiter("held", ProjectPriority::Paused, 9)),
        in_project(
            "p",
            session_waiter(
                "held-message",
                slots::QueueKind::Message,
                ProjectPriority::Paused,
                0.5,
            ),
        ),
        in_project("q", station_waiter("other", ProjectPriority::Low, 0)),
    ];
    // Ein Platz, der Wartende eines anderen Vorhabens rückt an den gehaltenen vorbei.
    assert_eq!(pass_with(&mut countdowns, Some(1), waiters), ["other"]);
    assert_eq!(countdowns.queue().used, 1);
    // Gegenfall: Dieselben Wartenden mit der Stufe niedrig bekommen den Platz zuerst (Vorrang 9).
    let mut countdowns = Countdowns::default();
    let waiters = vec![
        station_waiter("held", ProjectPriority::Low, 9),
        station_waiter("other", ProjectPriority::Low, 0),
    ];
    assert_eq!(pass_with(&mut countdowns, Some(1), waiters), ["held"]);
}

#[test]
fn a_paused_project_gets_no_slot_even_when_the_gate_is_unlimited() {
    let mut countdowns = Countdowns::default();
    let waiters = vec![
        station_waiter("held", ProjectPriority::Paused, 0),
        session_waiter(
            "resume",
            slots::QueueKind::Resume,
            ProjectPriority::Paused,
            0.5,
        ),
    ];
    assert!(pass_with(&mut countdowns, None, waiters).is_empty());
    assert_eq!(countdowns.queue().entries.len(), 2);
    assert_eq!(countdowns.queue().used, 0);
}

#[test]
fn held_waiters_stand_behind_all_others_with_position_zero_and_the_rest_count_from_one() {
    let mut countdowns = Countdowns::default();
    let waiters = vec![
        in_project("p", station_waiter("held", ProjectPriority::Paused, 9)),
        in_project("q", station_waiter("low", ProjectPriority::Low, 0)),
        in_project("r", station_waiter("high", ProjectPriority::High, 0)),
        in_project(
            "p",
            session_waiter(
                "held-message",
                slots::QueueKind::Message,
                ProjectPriority::Paused,
                0.5,
            ),
        ),
    ];
    assert!(pass_with(&mut countdowns, Some(0), waiters).is_empty());
    let rows: Vec<(&str, u32, ProjectPriority)> = countdowns
        .queue()
        .entries
        .iter()
        .map(|entry: &slots::QueueEntry| (entry.title.as_str(), entry.position, entry.priority))
        .collect();
    assert_eq!(
        rows,
        [
            ("high", 1, ProjectPriority::High),
            ("low", 2, ProjectPriority::Low),
            ("held", 0, ProjectPriority::Paused),
            ("held-message", 0, ProjectPriority::Paused),
        ]
    );
}

#[test]
fn switching_a_paused_project_to_low_lets_its_waiters_move_up_in_their_order() {
    let mut countdowns = Countdowns::default();
    let held = || {
        vec![
            station_waiter("first", ProjectPriority::Paused, 5),
            station_waiter("second", ProjectPriority::Paused, 0),
            station_waiter("normal", ProjectPriority::Normal, 0),
        ]
    };
    assert_eq!(pass_with(&mut countdowns, Some(1), held()), ["normal"]);
    // Dieselben Wartenden, jetzt auf niedrig: hinter „normal“, vor allem in der Reihenfolge von Vorrang.
    let mut countdowns = Countdowns::default();
    let moved: Vec<slots::Waiter> = held()
        .into_iter()
        .map(|mut waiter: slots::Waiter| {
            if waiter.entry.priority == ProjectPriority::Paused {
                waiter.entry.priority = ProjectPriority::Low;
            }
            waiter
        })
        .collect();
    assert_eq!(pass_with(&mut countdowns, Some(1), moved), ["normal"]);
    let positions: Vec<(&str, u32)> = countdowns
        .queue()
        .entries
        .iter()
        .map(|entry: &slots::QueueEntry| (entry.title.as_str(), entry.position))
        .collect();
    assert_eq!(positions, [("first", 1), ("second", 2)]);
}

#[test]
fn a_waiting_compact_passes_in_a_paused_project_but_a_resume_after_the_quota_does_not() {
    let compact_stage = slots::compact_stage(ProjectPriority::Paused);
    assert_eq!(compact_stage, ProjectPriority::Low);
    assert_eq!(
        slots::compact_stage(ProjectPriority::High),
        ProjectPriority::High,
        "andere Stufen bleiben"
    );
    let mut countdowns = Countdowns::default();
    let waiters = vec![
        in_project(
            "p",
            session_waiter("compact", slots::QueueKind::Resume, compact_stage, 0.5),
        ),
        in_project(
            "p",
            session_waiter(
                "resume",
                slots::QueueKind::Resume,
                ProjectPriority::Paused,
                0.5,
            ),
        ),
    ];
    assert_eq!(pass_with(&mut countdowns, Some(5), waiters), ["compact"]);
}

#[test]
fn a_paused_project_beats_the_quota_hold_so_no_station_is_reported_as_waiting_for_the_quota() {
    let mut countdowns = Countdowns::default();
    countdowns.set_quota_hold(quota_hold());
    let waiters = vec![station_waiter("held", ProjectPriority::Paused, 0)];
    assert!(pass_with(&mut countdowns, Some(5), waiters).is_empty());
    assert_eq!(
        countdowns.queue().quota_until,
        None,
        "die Station wartet auf das Vorhaben, nicht auf das Kontingent"
    );
}

#[test]
fn paused_serializes_as_paused_and_survives_reading_from_the_database() {
    assert_eq!(
        serde_json::to_string(&ProjectPriority::Paused).expect("serialisiert"),
        "\"paused\""
    );
    assert_eq!(
        serde_json::from_str::<ProjectPriority>("\"paused\"").expect("gelesen"),
        ProjectPriority::Paused
    );
    assert!(
        ProjectPriority::Low < ProjectPriority::Paused,
        "Paused ist der letzte Rang"
    );
    assert_eq!(
        serde_json::to_string(&WaitsFor::ProjectPaused).expect("serialisiert"),
        "\"projectPaused\""
    );
    let mut connection = rusqlite::Connection::open_in_memory().expect("Datenbank im Speicher");
    crate::db::migrations::run(&mut connection).expect("Migrationen laufen");
    connection
        .execute(
            "INSERT INTO projects (id, name, created_at, position) VALUES ('p', 'p', 1.0, 1)",
            [],
        )
        .expect("Vorhaben angelegt");
    crate::db::projects::set_priority(&connection, "p", ProjectPriority::Paused)
        .expect("gespeichert");
    let row = crate::db::projects::load_one(&connection, "p")
        .expect("lesbar")
        .expect("vorhanden");
    assert_eq!(row.priority, ProjectPriority::Paused);
}

#[test]
fn queue_force_session_has_a_class_in_the_remote_table() {
    assert!(
        crate::remote::access::class_of("queue_force_session").is_some(),
        "ein neuer Befehl braucht eine Klasse (ADR 059)"
    );
}

#[test]
fn a_forced_waiter_starts_alone_and_the_others_of_the_paused_project_keep_position_zero() {
    let held = |key: &str| {
        in_project(
            "p",
            session_waiter(key, slots::QueueKind::Message, ProjectPriority::Paused, 0.5),
        )
    };
    let mut countdowns = Countdowns::default();
    assert!(pass_with(&mut countdowns, Some(2), vec![held("a"), held("b")]).is_empty());
    // „Jetzt einspielen“ an A, ohne Tor: A läuft und zählt (`busy`). B wartet weiter ohne Platz,
    // obwohl einer frei ist; den bekommt der Wartende eines anderen Vorhabens.
    let seen = countdowns.releases();
    let claimed = countdowns
        .pass(
            seen,
            Some(2),
            &["a".to_owned()],
            vec![
                held("b"),
                in_project("q", station_waiter("other", ProjectPriority::Low, 0)),
            ],
            1.0,
            2.0,
        )
        .expect("frische Zählung");
    assert_eq!(claimed_keys(claimed), ["other"]);
    assert_eq!(countdowns.queue().used, 2);
    let rows: Vec<(&str, u32)> = countdowns
        .queue()
        .entries
        .iter()
        .map(|entry: &slots::QueueEntry| (entry.title.as_str(), entry.position))
        .collect();
    assert_eq!(rows, [("b", 0)]);
}
