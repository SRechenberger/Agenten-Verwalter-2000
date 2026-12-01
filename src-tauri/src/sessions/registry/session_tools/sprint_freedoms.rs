//! Master desselben laufenden Sprints schreiben einander ohne Kasten und ohne Kettenbremse (ADR 084, F3,
//! S3), über den echten Sendeweg (`send_box`, `tldr_box`); an eine Session außerhalb des Sprints bleibt der
//! Kasten (Taiga 141).
use super::super::sprint_freedoms::tests::{World, world};
use super::Release;
use crate::implementation::model::{PhaseInput, StationInput};
use crate::session_tools::reach::CHAIN_LIMIT;

fn one_station() -> Vec<PhaseInput> {
    vec![PhaseInput {
        key: "1".to_owned(),
        title: "Lane".to_owned(),
        description: None,
        wave: None,
        stations: vec![StationInput {
            stage: "Umsetzung".to_owned(),
            ..StationInput::default()
        }],
    }]
}

/// Dazu: Kind-Master a führt eine Umsetzung, und „fremd“ ist Master einer Umsetzung außerhalb des Sprints.
fn with_master_outside(name: &str) -> World {
    let world = world(name);
    world
        .registry
        .database
        .with(|connection| {
            connection.execute(
                "INSERT INTO projects (id, name, created_at) VALUES ('aussen', 'Außerhalb', 1.0)",
                [],
            )?;
            let outside = world.registry.get("fremd")?;
            crate::db::sessions::upsert(
                connection,
                &super::super::row_of(&outside, &outside.lock()),
            )
        })
        .expect("Vorhaben außerhalb");
    world
        .registry
        .create_implementation("fremd", "Außen", "", &one_station())
        .expect("Umsetzung außerhalb");
    world
        .registry
        .create_implementation(&world.child_a.id, "Basis", "", &one_station())
        .expect("Umsetzung des Kind-Masters");
    world
}

#[test]
fn f3_sprint_master_and_child_master_send_without_box_and_brake_even_at_the_chain_limit() {
    let world = with_master_outside("f3-senden");
    for (sender, recipient) in [
        (&world.sprint_master, &world.child_a),
        (&world.child_a, &world.sprint_master),
        (&world.child_a, &world.child_b),
    ] {
        sender.lock().auto_chain = CHAIN_LIMIT;
        let send = world
            .registry
            .send_box(
                sender,
                std::slice::from_ref(&recipient.id),
                "Merge",
                "Ich merge zuerst.",
            )
            .expect("erlaubt");
        assert!(send.free, "{} → {}", sender.id, recipient.id);
        assert!(
            matches!(send.release, Release::Free(true)),
            "kein Kasten, keine Bremse: {} → {}",
            sender.id,
            recipient.id
        );
    }
}

#[test]
fn f3_a_message_to_a_master_outside_the_sprint_still_opens_the_box() {
    let world = with_master_outside("f3-kasten");
    for recipients in [
        vec!["fremd".to_owned()],
        vec![world.child_b.id.clone(), "fremd".to_owned()],
    ] {
        let send = world
            .registry
            .send_box(&world.child_a, &recipients, "Merge", "Ich merge zuerst.")
            .expect("Master an Master");
        assert!(!send.free, "{recipients:?}");
        assert!(
            matches!(send.release, Release::Chained(false)),
            "Kasten trotz Selbstfreigabe: {recipients:?}"
        );
    }
}

#[test]
fn f3_the_tldr_between_masters_of_the_same_sprint_needs_no_box() {
    let world = with_master_outside("f3-tldr");
    let (_, release, _) = world
        .registry
        .tldr_box(&world.child_b, &world.child_a.id)
        .expect("lesbar");
    assert!(matches!(release, Release::Free(true)));
}
