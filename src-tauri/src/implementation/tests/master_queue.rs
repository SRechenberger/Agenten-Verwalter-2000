//! Master-Sessions in der globalen Warteschlange (ADR 068, Nachtrag „Master-Sessions“, Taiga 424):
//! Wecken vor dem Durchgang, Vorrang in `rank`, das Tor für Nicht-Master und Master ohne Platz.
use std::cell::RefCell;
use std::collections::HashSet;

use super::*;
use crate::implementation::slots::ProviderGate;
use crate::settings::model::MasterQueue;

/// Ein Wartender einer Master-Session im Vorhaben `project`.
fn master_in(
    project: &str,
    key: &str,
    kind: slots::QueueKind,
    priority: ProjectPriority,
    since_ms: f64,
) -> slots::Waiter {
    waiter_in(project, key, kind, priority, since_ms, true)
}

// K2: Am Zugende einer Station kommt die Weck-Nachricht vor dem Durchgang an.

#[test]
fn the_master_is_woken_before_the_pass_schedules_the_freed_slot() {
    let order = RefCell::new(Vec::new());
    let result = wake_then_schedule(
        || {
            order.borrow_mut().push("wake");
            Ok(())
        },
        || {
            order.borrow_mut().push("schedule");
            Ok(())
        },
    );
    assert!(result.is_ok());
    assert_eq!(*order.borrow(), ["wake", "schedule"]);
}

#[test]
fn a_failed_wake_does_not_stop_the_scheduling_and_a_failed_scheduling_does_not_stop_the_wake() {
    let order = RefCell::new(Vec::new());
    let failing = |name: &'static str| {
        let order = &order;
        move || {
            order.borrow_mut().push(name);
            Err(CommandError::Internal(name.to_owned()))
        }
    };
    let result = wake_then_schedule(failing("wake"), || {
        order.borrow_mut().push("schedule");
        Ok(())
    });
    assert!(matches!(result, Err(CommandError::Internal(ref text)) if text == "wake"));
    assert_eq!(*order.borrow(), ["wake", "schedule"]);
    order.borrow_mut().clear();
    let result = wake_then_schedule(failing("wake"), failing("schedule"));
    assert!(
        matches!(result, Err(CommandError::Internal(ref text)) if text == "schedule"),
        "wie bisher geht der Fehler des Planens vor"
    );
    assert_eq!(*order.borrow(), ["wake", "schedule"]);
}

// K3: `rank` stellt jeden Wartenden eines Masters vor alle anderen.

#[test]
fn master_of_normal_project_ranks_before_stations_of_high_project() {
    // Beispiel 1 der Story: Vorhaben B (hoch) hat Nachschub, der Master von A (normal) wartet.
    let mut waiters = vec![
        station_in("b", "station-b1", ProjectPriority::High, -900_000.0),
        station_in("b", "station-b2", ProjectPriority::High, -800_000.0),
        master_in(
            "a",
            "master-a",
            slots::QueueKind::Message,
            ProjectPriority::Normal,
            -10.0,
        ),
        station_in("a", "station-a", ProjectPriority::Normal, -700_000.0),
    ];
    slots::rank(&mut waiters);
    assert_eq!(
        keys(&waiters),
        ["master-a", "station-b1", "station-b2", "station-a"]
    );
    let positions: Vec<u32> = waiters
        .iter()
        .map(|waiter: &slots::Waiter| waiter.entry.position)
        .collect();
    assert_eq!(positions, [1, 2, 3, 4]);
}

#[test]
fn master_of_a_low_project_ranks_before_a_high_stage() {
    let mut waiters = vec![
        station_in("hoch", "station-high", ProjectPriority::High, -1_000.0),
        master_in(
            "niedrig",
            "master-low",
            slots::QueueKind::Message,
            ProjectPriority::Low,
            -10.0,
        ),
    ];
    slots::rank(&mut waiters);
    assert_eq!(keys(&waiters), ["master-low", "station-high"]);
}

#[test]
fn a_resume_of_a_master_after_the_quota_ranks_before_stations_of_a_higher_stage() {
    let mut waiters = vec![
        station_in("hoch", "station-high", ProjectPriority::High, -1_000.0),
        master_in(
            "a",
            "master-a",
            slots::QueueKind::Resume,
            ProjectPriority::Normal,
            -10.0,
        ),
    ];
    slots::rank(&mut waiters);
    assert_eq!(keys(&waiters), ["master-a", "station-high"]);
}

#[test]
fn a_waiting_compact_of_a_master_ranks_before_stations_of_a_higher_stage() {
    // Der Compact trägt in einem pausierten Vorhaben die Stufe „niedrig“ (`slots::compact_stage`).
    let mut waiters = vec![
        station_in("hoch", "station-high", ProjectPriority::High, -1_000.0),
        master_in(
            "a",
            "master-compact",
            slots::QueueKind::Resume,
            slots::compact_stage(ProjectPriority::Paused),
            -10.0,
        ),
    ];
    slots::rank(&mut waiters);
    assert_eq!(keys(&waiters), ["master-compact", "station-high"]);
}

#[test]
fn an_own_message_to_a_master_ranks_before_stations_of_a_higher_stage() {
    let mut own = own_message_in("a", "own-master", ProjectPriority::Normal, -10.0);
    own.master = true;
    let mut waiters = vec![
        station_in("hoch", "station-high", ProjectPriority::High, -1_000.0),
        own,
    ];
    slots::rank(&mut waiters);
    assert_eq!(keys(&waiters), ["own-master", "station-high"]);
}

#[test]
fn several_masters_rank_by_waiting_time_across_stages_and_projects() {
    let mut waiters = vec![
        master_in(
            "c",
            "master-late",
            slots::QueueKind::Message,
            ProjectPriority::High,
            -10.0,
        ),
        station_in("b", "station-b", ProjectPriority::High, -9_000.0),
        master_in(
            "a",
            "master-early",
            slots::QueueKind::Message,
            ProjectPriority::Low,
            -500.0,
        ),
        master_in(
            "d",
            "master-resume",
            slots::QueueKind::Resume,
            ProjectPriority::Normal,
            -100.0,
        ),
    ];
    slots::rank(&mut waiters);
    assert_eq!(
        keys(&waiters),
        ["master-early", "master-resume", "master-late", "station-b"]
    );
}

#[test]
fn a_waiter_of_a_session_that_is_no_master_keeps_its_stage() {
    let mut waiters = vec![
        station_in("hoch", "station-high", ProjectPriority::High, -1_000.0),
        waiter_in(
            "a",
            "other",
            slots::QueueKind::Message,
            ProjectPriority::Normal,
            -10.0,
            false,
        ),
    ];
    slots::rank(&mut waiters);
    assert_eq!(keys(&waiters), ["station-high", "other"]);
}

#[test]
fn an_own_message_not_to_a_master_still_goes_only_before_its_own_project() {
    // Story 190 bleibt: nur Nachrichten an einen Master rücken über alle Vorhaben.
    let mut waiters = vec![
        own_message_in("a", "own-a", ProjectPriority::Normal, -60_000.0),
        station_in("a", "station-a", ProjectPriority::Normal, -300_000.0),
        station_in("b", "station-b", ProjectPriority::Normal, -600_000.0),
    ];
    slots::rank(&mut waiters);
    assert_eq!(keys(&waiters), ["station-b", "own-a", "station-a"]);
}

#[test]
fn a_paused_project_holds_its_master_and_holds_no_one_up() {
    let mut paused = master_in(
        "pausiert",
        "master-paused",
        slots::QueueKind::Message,
        ProjectPriority::Paused,
        -10_000.0,
    );
    paused.entry.priority = ProjectPriority::Paused;
    let waiters = vec![
        paused,
        station_in("a", "station-a", ProjectPriority::Normal, 0.0),
    ];
    let mut countdowns = Countdowns::default();
    let claimed = countdowns
        .pass(0, Some(2), &[], waiters, 100.0, 200.0)
        .expect("frische Zählung");
    assert_eq!(claimed_keys(claimed), ["station-a"]);
    let queue = countdowns.queue();
    assert_eq!(queue.entries.len(), 1);
    assert_eq!(queue.entries[0].title, "master-paused");
    assert_eq!(queue.entries[0].position, 0, "ohne Platz, hinter allen");
}

#[test]
fn with_one_free_slot_the_waiting_master_gets_it_before_a_higher_station() {
    let waiters = vec![
        station_in("b", "station-b", ProjectPriority::High, -9_000.0),
        master_in(
            "a",
            "master-a",
            slots::QueueKind::Message,
            ProjectPriority::Normal,
            -10.0,
        ),
    ];
    let mut countdowns = Countdowns::default();
    let claimed = countdowns
        .pass(0, Some(1), &[], waiters, 100.0, 200.0)
        .expect("frische Zählung");
    assert_eq!(claimed_keys(claimed), ["master-a"]);
}

// K4 (`First`): Eine Zustellung an eine andere Session überholt einen wartenden Master nicht.

fn first_gate(masters: &[&str], waiting: &[&str]) -> ProviderGate {
    ProviderGate {
        masters: masters.iter().map(|key: &&str| (*key).to_owned()).collect(),
        masters_waiting: waiting.iter().map(|key: &&str| (*key).to_owned()).collect(),
        ..ProviderGate::default()
    }
}

#[test]
fn a_delivery_to_another_session_does_not_overtake_a_waiting_master() {
    let mut countdowns = Countdowns::default();
    let gate = first_gate(&["master"], &["master"]);
    let seen = countdowns.releases();
    assert_eq!(
        countdowns.claim_session_with(seen, Some(2), &gate, &[], "other"),
        Some(false),
        "ein Platz ist frei, aber der Master geht vor"
    );
    assert_eq!(
        countdowns.claim_session_with(seen, Some(2), &gate, &[], "master"),
        Some(true),
        "ein Master beansprucht wie bisher"
    );
}

#[test]
fn without_a_waiting_master_a_delivery_to_another_session_passes() {
    let mut countdowns = Countdowns::default();
    let gate = first_gate(&["master"], &[]);
    let seen = countdowns.releases();
    assert_eq!(
        countdowns.claim_session_with(seen, Some(2), &gate, &[], "other"),
        Some(true)
    );
}

#[test]
fn a_waiting_master_whose_provider_is_full_does_not_hold_deliveries_up() {
    let mut countdowns = Countdowns::default();
    let mut gate = first_gate(&["master"], &["master"]);
    gate.limits.insert("claude".to_owned(), 1);
    gate.providers
        .insert("master".to_owned(), "claude".to_owned());
    gate.providers
        .insert("running".to_owned(), "claude".to_owned());
    gate.providers
        .insert("other".to_owned(), "endpoint-1".to_owned());
    let busy = vec!["running".to_owned()];
    let seen = countdowns.releases();
    assert_eq!(
        countdowns.claim_session_with(seen, Some(3), &gate, &busy, "other"),
        Some(true),
        "der Master bekäme den Platz nicht, sein Anbieter ist voll"
    );
}

// K5 (`Outside`): Ein Master braucht keinen Platz und startet ohne Grenze.

fn outside_gate(masters: &[&str]) -> ProviderGate {
    ProviderGate {
        master_queue: MasterQueue::Outside,
        masters: masters
            .iter()
            .map(|key: &&str| (*key).to_owned())
            .collect::<HashSet<String>>(),
        ..ProviderGate::default()
    }
}

#[test]
fn an_outside_master_claims_at_a_full_gate_and_does_not_count_as_used() {
    let mut countdowns = Countdowns::default();
    let gate = outside_gate(&["master"]);
    let busy = vec!["one".to_owned()];
    let seen = countdowns.releases();
    assert_eq!(
        countdowns.claim_session_with(seen, Some(1), &gate, &busy, "other"),
        Some(false),
        "ein anderer wartet am vollen Tor"
    );
    assert_eq!(
        countdowns.claim_session_with(seen, Some(1), &gate, &busy, "master"),
        Some(true)
    );
    assert_eq!(
        countdowns.used(&busy),
        1,
        "der Anspruch des Masters zählt nicht"
    );
    assert_eq!(
        countdowns.claim_session_with(seen, Some(1), &gate, &busy, "master"),
        Some(false),
        "ein zweiter Anspruch desselben Masters"
    );
    countdowns.release_session("master");
    assert_eq!(
        countdowns.claim_session_with(countdowns.releases(), Some(1), &gate, &busy, "master"),
        Some(true)
    );
}

#[test]
fn the_pass_starts_an_outside_master_at_a_full_gate_once() {
    let mut countdowns = Countdowns::default();
    let gate = outside_gate(&["master"]);
    let busy = vec!["one".to_owned()];
    let waiters = || {
        vec![
            station_in("b", "station-b", ProjectPriority::High, -9_000.0),
            master_in(
                "a",
                "master",
                slots::QueueKind::Message,
                ProjectPriority::Normal,
                -10.0,
            ),
        ]
    };
    let seen = countdowns.releases();
    let claimed = claimed_keys(
        countdowns
            .pass_with(seen, Some(1), &gate, &busy, waiters(), 100.0, 200.0)
            .expect("frische Zählung"),
    );
    assert_eq!(claimed, ["master"], "die Station findet keinen Platz");
    assert_eq!(countdowns.queue().used, 1, "der Master zählt nicht");
    let claimed_again = claimed_keys(
        countdowns
            .pass_with(seen, Some(1), &gate, &busy, waiters(), 101.0, 201.0)
            .expect("frische Zählung"),
    );
    assert!(
        claimed_again.is_empty(),
        "ein zweiter Durchgang startet denselben Master nicht noch einmal: {claimed_again:?}"
    );
}

// Verwerfen (Taiga 426) und Master-Sessions: Eine verworfene Station gilt wie eine fertige.

#[test]
fn a_discarded_station_is_no_waiter_and_holds_no_slot_under_either_master_queue_value() {
    let station_at = |discarded: bool| {
        let mut row = node("k", &[]);
        row.session_id = Some("session".to_owned());
        row.started_at = Some(1.0);
        row.discarded_at = discarded.then_some(5.0);
        limited_view(vec![row], true, &[])
    };
    let open = station_at(false);
    assert_ne!(
        shown(&open, "k").state,
        StationState::Discarded,
        "Gegenprobe: dieselbe Station ohne Verwerfen"
    );
    let discarded = station_at(true);
    assert_eq!(shown(&discarded, "k").state, StationState::Discarded);
    assert!(
        slots::station_waiters(&discarded, true, ProjectPriority::Normal).is_empty(),
        "eine verworfene Station wartet nicht"
    );
    for master_queue in [MasterQueue::First, MasterQueue::Outside] {
        let gate = ProviderGate {
            master_queue,
            masters: HashSet::from(["master".to_owned()]),
            ..ProviderGate::default()
        };
        let mut waiters = slots::station_waiters(&discarded, true, ProjectPriority::Normal);
        waiters.push(master_in(
            "a",
            "master",
            slots::QueueKind::Message,
            ProjectPriority::Normal,
            -10.0,
        ));
        let mut countdowns = Countdowns::default();
        let seen = countdowns.releases();
        let claimed = claimed_keys(
            countdowns
                .pass_with(seen, Some(2), &gate, &[], waiters, 100.0, 200.0)
                .expect("frische Zählung"),
        );
        assert_eq!(
            claimed,
            ["master"],
            "{master_queue:?}: nur der Master startet"
        );
        let queue = countdowns.queue();
        assert!(
            queue.entries.is_empty() && queue.used <= 1,
            "{master_queue:?}: die verworfene Station belegt nichts: {queue:?}"
        );
    }
}
