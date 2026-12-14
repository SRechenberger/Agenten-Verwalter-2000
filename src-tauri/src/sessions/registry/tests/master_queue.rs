//! Master-Sessions in der globalen Warteschlange (ADR 068, Nachtrag „Master-Sessions“, Taiga 424): wer
//! Master ist, das Tor für Nicht-Master unter „Vorrang vor allen“ und Master ohne Platz unter
//! „Außerhalb der Warteschlange“.
use super::super::sprint_freedoms::tests::world;
use super::registry_with_message_to_master;
use super::*;
use crate::db::sprints as sprint_rows;
use crate::implementation::slots::{QueueKind, Waiter};
use crate::projects::model::ProjectPriority;
use crate::settings::model::{MasterQueue, SettingsChange};

/// `registry_with_message_to_master` (Master `m`, ruhend, Nachricht im Posteingang; `x` ebenso) mit
/// beiden Grenzen und der Einstellung; dazu die ruhende Session `y` ohne Nachricht.
fn registry_with(limit: u32, master_queue: MasterQueue) -> SessionRegistry {
    let registry = registry_with_message_to_master("p", None, None);
    settings::update(
        &registry.database,
        SettingsChange::MaxAgents { value: Some(limit) },
    )
    .expect("Grenze");
    settings::update(
        &registry.database,
        SettingsChange::MaxAgentsClaude { value: Some(limit) },
    )
    .expect("Grenze Claude");
    settings::update(
        &registry.database,
        SettingsChange::MasterQueue {
            value: master_queue,
        },
    )
    .expect("Master-Sessions");
    registry.add_session_for_test("y", "p", SessionStatus::Completed);
    registry
}

fn set_status(registry: &SessionRegistry, id: &str, status: SessionStatus) {
    registry.get(id).expect("Session").lock().status = status;
}

fn pause_project_p(registry: &SessionRegistry) {
    registry
        .lock_projects()
        .get_mut("p")
        .expect("Vorhaben")
        .priority = ProjectPriority::Paused;
}

/// Ein Durchgang des Tors ohne `AppHandle`: die beanspruchten Schlüssel.
fn pass_keys(registry: &SessionRegistry, limit: u32) -> Vec<String> {
    let now = 1e12;
    let waiters = registry.waiters(now);
    let gate = registry.provider_gate(&waiters);
    let (busy, masters_running) = registry.slot_holders();
    let gate = crate::implementation::slots::ProviderGate {
        masters_running,
        ..gate
    };
    let mut countdowns = registry.lock_countdowns();
    let seen = countdowns.releases();
    countdowns
        .pass_with(seen, Some(limit), &gate, &busy, waiters, now, now + 1.0)
        .expect("frische Zählung")
        .into_iter()
        .map(|(waiter, _): (Waiter, u64)| waiter.key)
        .collect()
}

// K7: Wer Master ist.

#[test]
fn the_master_of_an_open_implementation_is_a_master_whatever_its_project() {
    let registry = registry_with_message_to_master("q", None, None);
    assert_eq!(
        registry.master_sessions(),
        HashSet::from(["m".to_owned()]),
        "der Master der Umsetzung, auch aus einem anderen Vorhaben; `x` ist keiner"
    );
}

#[test]
fn the_master_of_a_finished_or_cancelled_implementation_is_no_master() {
    assert!(
        registry_with_message_to_master("p", Some(2.0), None)
            .master_sessions()
            .is_empty()
    );
    assert!(
        registry_with_message_to_master("p", Some(2.0), Some(2.0))
            .master_sessions()
            .is_empty()
    );
}

#[test]
fn a_child_master_in_the_planning_turn_of_a_running_sprint_is_a_master() {
    // Die Kind-Vorhaben haben noch keine Umsetzung: Nur `sprint_masters` kennt ihre Master.
    let world = world("master-queue-child");
    let implementation_masters: HashSet<String> = world
        .registry
        .implementation_views()
        .expect("Umsetzungen")
        .into_iter()
        .filter_map(|view| view.master_session_id)
        .collect();
    assert!(!implementation_masters.contains(&world.child_a.id));
    let masters = world.registry.master_sessions();
    for expected in [&world.sprint_master, &world.child_a, &world.child_b] {
        assert!(masters.contains(&expected.id), "{}", expected.id);
    }
    assert!(
        !masters.contains("fremd"),
        "eine Session außerhalb des Sprints"
    );
    world
        .registry
        .database
        .with(|connection| {
            sprint_rows::mark_cancelled(connection, &world.sprint.id, "2026-12-01T00:00:00Z")
        })
        .expect("abgebrochen");
    assert!(
        !world.registry.master_sessions().contains(&world.child_a.id),
        "ein abgebrochener Sprint hat keine Kind-Master mehr"
    );
}

// K3 (Sammeln): Jeder Wartende einer Master-Session trägt `master`.

fn waiter_of<'a>(waiters: &'a [Waiter], session_id: &str) -> &'a Waiter {
    waiters
        .iter()
        .find(|waiter| waiter.entry.session_id.as_deref() == Some(session_id))
        .expect("wartet")
}

#[test]
fn a_message_to_a_master_is_a_master_waiter_but_one_to_another_session_is_not() {
    let registry = registry_with_message_to_master("p", None, None);
    let waiters = registry.waiters(1e12);
    assert!(waiter_of(&waiters, "m").master);
    assert!(!waiter_of(&waiters, "x").master);
}

#[test]
fn a_message_to_a_master_whose_session_lives_in_another_project_is_a_master_waiter() {
    let registry = registry_with_message_to_master("q", None, None);
    assert!(waiter_of(&registry.waiters(1e12), "m").master);
}

#[test]
fn a_due_resume_of_a_master_is_a_master_waiter() {
    let registry = registry_with_message_to_master("p", None, None);
    {
        let master = registry.get("m").expect("Master");
        let mut state = master.lock();
        state.status = SessionStatus::Paused;
        state.pause_reason = Some(PauseReason::Quota {
            resets_at: Some(1.0),
            auto_resume: true,
        });
    }
    let waiters = registry.waiters(1e12);
    let resume = waiter_of(&waiters, "m");
    assert_eq!(resume.entry.kind, QueueKind::Resume);
    assert!(resume.master);
}

#[test]
fn the_message_of_a_master_of_a_finished_implementation_is_no_master_waiter() {
    let registry = registry_with_message_to_master("p", Some(2.0), None);
    assert!(!waiter_of(&registry.waiters(1e12), "m").master);
}

// K4 (`First`): Eine Zustellung an eine andere Session überholt einen wartenden Master nicht.

#[test]
fn first_a_delivery_to_another_session_does_not_overtake_a_waiting_master() {
    let registry = registry_with(4, MasterQueue::First);
    assert!(
        !registry.claim_session_slot("y"),
        "Plätze sind frei, aber `m` wartet mit einer Nachricht und geht vor"
    );
    assert!(
        registry.claim_session_slot("m"),
        "der Master beansprucht wie bisher"
    );
    registry.release_session_slot("m");
}

#[test]
fn first_a_delivery_passes_when_no_master_waits() {
    let registry = registry_with(4, MasterQueue::First);
    // Der Master läuft: Seine Nachricht wartet nicht auf einen Platz.
    set_status(&registry, "m", SessionStatus::Running);
    assert!(registry.claim_session_slot("y"));
    registry.release_session_slot("y");
}

#[test]
fn first_a_waiting_master_of_a_paused_project_does_not_hold_a_delivery_up() {
    let registry = registry_with(4, MasterQueue::First);
    pause_project_p(&registry);
    assert!(registry.claim_session_slot("y"));
    registry.release_session_slot("y");
}

#[test]
fn first_the_waiting_master_takes_the_only_free_slot_in_the_pass() {
    let registry = registry_with(2, MasterQueue::First);
    registry.add_session_for_test("laeuft", "p", SessionStatus::Running);
    assert_eq!(
        pass_keys(&registry, 2),
        ["m"],
        "ein Platz ist frei, und der Master bekommt ihn"
    );
}

// K5 (`Outside`): Ein laufender Master zählt nicht als belegt.

#[test]
fn a_running_master_counts_as_busy_under_first_and_not_under_outside() {
    let first = registry_with(4, MasterQueue::First);
    set_status(&first, "m", SessionStatus::Running);
    assert_eq!(first.busy_sessions(), ["m"]);
    let queue = first.agent_queue();
    assert_eq!((queue.used, queue.masters), (1, 0));

    let outside = registry_with(4, MasterQueue::Outside);
    set_status(&outside, "m", SessionStatus::Running);
    assert!(outside.busy_sessions().is_empty());
    let queue = outside.agent_queue();
    assert_eq!((queue.used, queue.masters), (0, 1));
}

#[test]
fn a_running_master_does_not_fill_the_limit_of_the_app_or_of_its_provider() {
    // Beide Grenzen sind 1 (Claude: `max_agents_claude`); der Master läuft, ein anderer will starten.
    let first = registry_with(1, MasterQueue::First);
    set_status(&first, "m", SessionStatus::Running);
    assert!(
        !first.claim_session_slot("x"),
        "ohne die Einstellung ist der Platz belegt"
    );

    let outside = registry_with(1, MasterQueue::Outside);
    set_status(&outside, "m", SessionStatus::Running);
    assert!(outside.claim_session_slot("x"));
    outside.release_session_slot("x");
}

#[test]
fn a_message_to_a_master_goes_out_at_once_at_a_full_gate_under_outside() {
    let first = registry_with(1, MasterQueue::First);
    set_status(&first, "y", SessionStatus::Running);
    assert!(
        !first.claim_session_slot("m"),
        "unter `First` wartet auch der Master"
    );

    let outside = registry_with(1, MasterQueue::Outside);
    set_status(&outside, "y", SessionStatus::Running);
    assert!(outside.claim_session_slot("m"));
    outside.release_session_slot("m");
}

#[test]
fn the_pass_starts_a_waiting_master_at_a_full_gate_under_outside_and_only_once() {
    let registry = registry_with(1, MasterQueue::Outside);
    set_status(&registry, "y", SessionStatus::Running);
    assert_eq!(pass_keys(&registry, 1), ["m"]);
    assert!(
        pass_keys(&registry, 1).is_empty(),
        "der Anspruch des ersten Durchgangs gilt noch: kein zweiter Start"
    );
    assert_eq!(registry.agent_queue().used, 1, "der Master zählt nicht");
}

#[test]
fn the_master_of_a_paused_project_still_waits_under_outside() {
    let registry = registry_with(1, MasterQueue::Outside);
    set_status(&registry, "y", SessionStatus::Running);
    pause_project_p(&registry);
    assert!(pass_keys(&registry, 1).is_empty());
    let queue = registry.lock_countdowns().queue().clone();
    let held = queue
        .entries
        .iter()
        .find(|entry| entry.session_id.as_deref() == Some("m"))
        .expect("wartet, gehalten");
    assert_eq!(
        held.position, 0,
        "ein pausiertes Vorhaben hält seinen Master"
    );
}
