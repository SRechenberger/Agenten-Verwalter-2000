//! Vorhaben pausiert (Taiga 288): `deliver` beansprucht keinen Platz.
use super::claims_slot;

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
