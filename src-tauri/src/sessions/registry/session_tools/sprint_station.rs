//! Der Master eines Kind-Vorhabens einer Sprint-Station (ADR 084) ist keine Station: Die Sperre D9
//! („eine Station schreibt nur ihrem Master“) greift an ihm nicht, er schreibt seinen eigenen Stationen.
use std::sync::Arc;

use crate::db::Database;
use crate::db::implementations::{self, ImplementationRow};
use crate::remote::RemoteControl;
use crate::sessions::model::SessionStatus;
use crate::sessions::registry::SessionRegistry;

fn child_world() -> SessionRegistry {
    let database = Database::open(std::path::Path::new(":memory:")).expect("Datenbank");
    database
        .with(|connection| {
            connection.execute_batch("PRAGMA foreign_keys = OFF")?;
            connection.execute(
                "INSERT INTO projects (id, name, created_at) VALUES ('k', 'Kind', 1.0)",
                [],
            )?;
            implementations::insert(
                connection,
                &ImplementationRow {
                    id: "ik".to_owned(),
                    project_id: Some("k".to_owned()),
                    sprint_id: None,
                    name: "Basis".to_owned(),
                    source: String::new(),
                    created_by_session_id: Some("km".to_owned()),
                    master_session_id: Some("km".to_owned()),
                    created_at: 1.0,
                    finished_at: None,
                    auto_start: false,
                    stop_after_current: false,
                    pending_change: None,
                    auto_resume: false,
                    cancelled_at: None,
                    pending_cancel: None,
                },
                &[],
                &[],
            )
        })
        .expect("Umsetzung des Kind-Vorhabens");
    let registry = SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()));
    registry.add_project_for_test("k", "Kind");
    registry.add_session_for_test("km", "k", SessionStatus::Completed);
    registry
        .get("km")
        .expect("Kind-Master")
        .lock()
        .sprint_station_of = Some("sprint-plan".to_owned());
    registry.add_station_session_for_test("ks", "k", "ik", SessionStatus::Completed);
    registry
}

#[test]
fn the_child_master_of_a_sprint_station_messages_its_own_station_without_the_lock_of_a_station() {
    let registry = child_world();
    let master = registry.get("km").expect("Kind-Master");
    assert_eq!(registry.station_lock(&master), None, "D9 greift nicht");
    registry
        .send_box(&master, &["ks".to_owned()], "Plan", "Weiter so")
        .expect("der Kind-Master schreibt seiner Station");
}
