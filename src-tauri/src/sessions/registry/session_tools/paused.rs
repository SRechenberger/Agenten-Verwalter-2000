//! Vorhaben pausiert (Taiga 288): `deliver` beansprucht keinen Platz; „Jetzt einspielen“ stellt ohne
//! Tor zu.
use super::{ForceStep, claims_slot, force_resumes, force_step};

#[test]
fn deliver_claims_no_slot_for_a_paused_project_and_asks_the_gate_otherwise() {
    assert!(
        !claims_slot(true, || panic!("das Tor wird nicht gefragt")),
        "pausiert: kein Anspruch, die Nachricht wartet (`queued`)"
    );
    assert!(
        claims_slot(false, || true),
        "nicht pausiert: der Platz vom Tor"
    );
    assert!(
        !claims_slot(false, || false),
        "nicht pausiert, Tor voll: wie bisher kein Platz"
    );
}

/// Spielt einen Posteingang (ID, eigene?, in der Reihenfolge des Eingangs) über `force_step` ein, wie
/// `force_session` es tut: Eigene gehen alle hintereinander hinaus (`deliver_user_messages`), eine
/// fremde einzeln. Liefert die IDs in der Reihenfolge der Zustellung.
fn forced_order(mut inbox: Vec<(i64, bool)>) -> Vec<i64> {
    let mut sent = Vec::new();
    let mut previous = None;
    loop {
        let oldest = inbox.first().copied();
        match force_step(oldest, previous) {
            Some(ForceStep::OwnMessages) => {
                sent.extend(inbox.iter().filter(|(_, own)| *own).map(|(id, _)| *id));
                inbox.retain(|(_, own)| !own);
            }
            Some(ForceStep::Oldest) => sent.push(inbox.remove(0).0),
            None => return sent,
        }
        previous = oldest.map(|(id, _)| id);
    }
}

#[test]
fn force_session_delivers_every_waiting_message_oldest_first_with_all_own_ones_together() {
    // Eingang F1, U2, F3, U4: die älteste fremde, dann alle eigenen, dann die übrige fremde.
    assert_eq!(
        forced_order(vec![(1, false), (2, true), (3, false), (4, true)]),
        [1, 2, 4, 3]
    );
    // Eingang U1, F2, U3: beide eigenen vor der fremden (Vorrang aus Taiga-Story 190).
    assert_eq!(
        forced_order(vec![(1, true), (2, false), (3, true)]),
        [1, 3, 2]
    );
    assert!(forced_order(Vec::new()).is_empty());
}

#[test]
fn force_session_stops_when_the_oldest_message_stays_and_resumes_only_without_a_sent_message() {
    // Stillstand: Nach einer Runde steht dieselbe Zeile vorn (Compact-Sperre, gescheiterter Start).
    assert_eq!(force_step(Some((7, false)), Some(7)), None);
    assert_eq!(force_step(Some((7, true)), Some(7)), None);
    assert_eq!(force_step(None, Some(7)), None);
    assert_eq!(
        force_step(Some((8, false)), Some(7)),
        Some(ForceStep::Oldest)
    );
    // Das fällige Fortsetzen nur, wenn keine Nachricht ging.
    assert!(force_resumes(false, Some(5.0), 5.0));
    assert!(
        !force_resumes(true, Some(5.0), 5.0),
        "eine Nachricht ging: kein Fortsetzen dazu"
    );
    assert!(!force_resumes(false, Some(6.0), 5.0), "noch nicht fällig");
    assert!(!force_resumes(false, None, 5.0), "kein Fortsetzen offen");
}
