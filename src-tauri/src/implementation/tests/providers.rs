//! Grenze je Anbieter (ADR 083, Taiga 200): Neben der allgemeinen Grenze braucht ein Wartender einen
//! freien Platz seines Anbieters, und ein voller Anbieter hält keinen anderen auf.
use super::*;
use crate::implementation::slots::ProviderGate;
use crate::usage::QuotaHold;

const CLAUDE: &str = "claude";
const ENDPOINT: &str = "endpoint-1";

/// Tor mit Grenzen und der Zuordnung `(Schlüssel, Anbieter)`.
fn gate(limits: &[(&str, u32)], providers: &[(&str, &str)]) -> ProviderGate {
    ProviderGate {
        limits: limits
            .iter()
            .map(|(provider, limit): &(&str, u32)| ((*provider).to_owned(), *limit))
            .collect(),
        providers: providers
            .iter()
            .map(|(key, provider): &(&str, &str)| ((*key).to_owned(), (*provider).to_owned()))
            .collect(),
        scarce: Some(CLAUDE.to_owned()),
        ..ProviderGate::default()
    }
}

fn pass(
    countdowns: &mut Countdowns,
    general: Option<u32>,
    gate: &ProviderGate,
    busy: &[String],
    waiters: Vec<slots::Waiter>,
) -> Vec<String> {
    let seen = countdowns.releases();
    claimed_keys(
        countdowns
            .pass_with(seen, general, gate, busy, waiters, 1.0, 2.0)
            .expect("frische Zählung"),
    )
}

#[test]
fn a_limit_of_one_at_an_endpoint_holds_its_second_station_while_a_claude_station_starts() {
    let mut countdowns = Countdowns::default();
    let gate = gate(
        &[(ENDPOINT, 1)],
        &[("e1", ENDPOINT), ("e2", ENDPOINT), ("c1", CLAUDE)],
    );
    let waiters = vec![
        station_waiter("e1", ProjectPriority::Normal, 3),
        station_waiter("e2", ProjectPriority::Normal, 2),
        station_waiter("c1", ProjectPriority::Normal, 1),
    ];
    assert_eq!(
        pass(&mut countdowns, None, &gate, &[], waiters),
        ["e1", "c1"]
    );
    let waiting: Vec<&str> = countdowns
        .queue()
        .entries
        .iter()
        .map(|entry: &slots::QueueEntry| entry.title.as_str())
        .collect();
    assert_eq!(waiting, ["e2"]);
}

#[test]
fn a_limit_of_one_for_claude_holds_its_second_station_while_an_endpoint_station_starts() {
    let mut countdowns = Countdowns::default();
    let gate = gate(
        &[(CLAUDE, 1)],
        &[("c1", CLAUDE), ("c2", CLAUDE), ("e1", ENDPOINT)],
    );
    let waiters = vec![
        station_waiter("c1", ProjectPriority::Normal, 3),
        station_waiter("c2", ProjectPriority::Normal, 2),
        station_waiter("e1", ProjectPriority::Normal, 1),
    ];
    assert_eq!(
        pass(&mut countdowns, None, &gate, &[], waiters),
        ["c1", "e1"]
    );
}

#[test]
fn a_full_provider_does_not_hold_back_a_message_to_a_session_of_another_provider() {
    // Der Wartende eines vollen Anbieters steht vorn, der eines anderen kommt trotzdem dran.
    let mut countdowns = Countdowns::default();
    let gate = gate(
        &[(ENDPOINT, 1)],
        &[("busy-e", ENDPOINT), ("m-e", ENDPOINT), ("m-c", CLAUDE)],
    );
    let waiters = vec![
        session_waiter("m-e", slots::QueueKind::Message, ProjectPriority::High, 0.1),
        session_waiter("m-c", slots::QueueKind::Message, ProjectPriority::Low, 0.2),
    ];
    let busy = vec!["busy-e".to_owned()];
    assert_eq!(pass(&mut countdowns, None, &gate, &busy, waiters), ["m-c"]);
}

#[test]
fn the_general_limit_counts_all_providers_together() {
    let mut countdowns = Countdowns::default();
    let gate = gate(
        &[(CLAUDE, 5), (ENDPOINT, 5)],
        &[("c1", CLAUDE), ("e1", ENDPOINT), ("e2", ENDPOINT)],
    );
    let waiters = vec![
        station_waiter("c1", ProjectPriority::Normal, 3),
        station_waiter("e1", ProjectPriority::Normal, 2),
        station_waiter("e2", ProjectPriority::Normal, 1),
    ];
    assert_eq!(
        pass(&mut countdowns, Some(2), &gate, &[], waiters),
        ["c1", "e1"]
    );
}

#[test]
fn a_busy_session_counts_against_the_limit_of_its_own_provider_only() {
    // Der Master einer Sprint-Station läuft auf Claude: Er füllt Claude, nicht den Endpunkt.
    let mut countdowns = Countdowns::default();
    let gate = gate(
        &[(CLAUDE, 1), (ENDPOINT, 1)],
        &[("sprint-master", CLAUDE), ("c1", CLAUDE), ("e1", ENDPOINT)],
    );
    let waiters = vec![
        station_waiter("c1", ProjectPriority::Normal, 2),
        station_waiter("e1", ProjectPriority::Normal, 1),
    ];
    let busy = vec!["sprint-master".to_owned()];
    assert_eq!(pass(&mut countdowns, None, &gate, &busy, waiters), ["e1"]);
}

#[test]
fn the_quota_hold_holds_a_claude_station_but_not_an_endpoint_station() {
    let mut countdowns = Countdowns::default();
    countdowns.set_quota_hold(Some(QuotaHold {
        until: "2026-12-01T00:00:00Z".to_owned(),
        until_ms: 9e12,
    }));
    let gate = gate(&[], &[("c1", CLAUDE), ("e1", ENDPOINT)]);
    let waiters = vec![
        station_waiter("c1", ProjectPriority::Normal, 2),
        station_waiter("e1", ProjectPriority::Normal, 1),
    ];
    assert_eq!(pass(&mut countdowns, None, &gate, &[], waiters), ["e1"]);
    assert!(countdowns.queue().quota_until.is_some());
}

#[test]
fn a_claimed_station_keeps_its_provider_until_it_ends() {
    // Die Station hat keine Session, die das Tor fragen könnte: Das Tor merkt sich ihren Anbieter.
    let mut countdowns = Countdowns::default();
    let gate = gate(&[(ENDPOINT, 1)], &[("e1", ENDPOINT), ("e2", ENDPOINT)]);
    assert_eq!(
        pass(
            &mut countdowns,
            None,
            &gate,
            &[],
            vec![station_waiter("e1", ProjectPriority::Normal, 0)]
        ),
        ["e1"]
    );
    // Im nächsten Durchgang kennt das Tor `e1` nicht mehr, sie zählt trotzdem.
    let later = gate_without("e1", &gate);
    assert_eq!(
        pass(
            &mut countdowns,
            None,
            &later,
            &[],
            vec![station_waiter("e2", ProjectPriority::Normal, 0)]
        ),
        Vec::<String>::new()
    );
    let used = countdowns.used_by_provider(&[], &later);
    assert_eq!(used.get(ENDPOINT), Some(&1));
}

fn gate_without(key: &str, gate: &ProviderGate) -> ProviderGate {
    let mut copy = gate.clone();
    copy.providers.remove(key);
    copy
}

#[test]
fn a_session_claim_respects_the_limit_of_its_provider() {
    let mut countdowns = Countdowns::default();
    let gate = gate(
        &[(ENDPOINT, 1)],
        &[("a", ENDPOINT), ("b", ENDPOINT), ("c", CLAUDE)],
    );
    let seen = countdowns.releases();
    assert_eq!(
        countdowns.claim_session_with(seen, None, &gate, &[], "a"),
        Some(true)
    );
    assert_eq!(
        countdowns.claim_session_with(seen, None, &gate, &[], "b"),
        Some(false)
    );
    assert_eq!(
        countdowns.claim_session_with(seen, None, &gate, &[], "c"),
        Some(true)
    );
}
