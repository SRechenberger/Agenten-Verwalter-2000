//! Master über Vorhaben hinweg (Taiga 141): die Liste der fremden Master, die Kopfzeile der Nachricht
//! und der Kasten ohne Zurücksetzen der Kette.
use std::sync::Arc;

use serde_json::Value;

use super::{agent_message, is_abroad};
use crate::agents::event::{OtherProject, SessionRef, ToolRequest};
use crate::db::Database;
use crate::db::implementations::{self, ImplementationRow};
use crate::db::sessions as session_rows;
use crate::remote::RemoteControl;
use crate::sessions::model::SessionStatus;
use crate::sessions::registry::{SessionRegistry, row_of};

fn implementation(
    id: &str,
    project: &str,
    master: &str,
    finished: bool,
    cancelled: bool,
) -> ImplementationRow {
    ImplementationRow {
        id: id.to_owned(),
        project_id: project.to_owned(),
        name: format!("Umsetzung {id}"),
        source: String::new(),
        created_by_session_id: None,
        master_session_id: Some(master.to_owned()),
        created_at: 1.0,
        finished_at: (finished || cancelled).then_some(2.0),
        auto_start: false,
        stop_after_current: false,
        pending_change: None,
        auto_resume: false,
        cancelled_at: cancelled.then_some(2.0),
        pending_cancel: None,
    }
}

/// Zwei Vorhaben „Vorhaben A“ und „Vorhaben B“, in A der Master `ma` und die freie Session `fa`, in B
/// der Master `mb` (Umsetzung `ib`, wie `finished`/`cancelled` sie lassen) und eine zweite Umsetzung
/// `ic` mit dem Master `mc` in B (immer fertig). Echte Datenbank im Speicher, Sessions und Vorhaben auch
/// dort, wie die Kopfzeile sie liest.
fn world(mb_status: SessionStatus, finished: bool, cancelled: bool) -> SessionRegistry {
    let database = Database::open(std::path::Path::new(":memory:")).expect("Datenbank");
    database
        .with(|connection| {
            connection.execute_batch("PRAGMA foreign_keys = OFF")?;
            for (id, name) in [("a", "Vorhaben A"), ("b", "Vorhaben B")] {
                connection.execute(
                    "INSERT INTO projects (id, name, created_at) VALUES (?1, ?2, 1.0)",
                    [id, name],
                )?;
            }
            implementations::insert(
                connection,
                &implementation("ia", "a", "ma", false, false),
                &[],
                &[],
            )?;
            implementations::insert(
                connection,
                &implementation("ib", "b", "mb", finished, cancelled),
                &[],
                &[],
            )?;
            implementations::insert(
                connection,
                &implementation("ic", "b", "mc", true, false),
                &[],
                &[],
            )
        })
        .expect("Umsetzungen");
    let registry = SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()));
    registry.add_project_for_test("a", "Vorhaben A");
    registry.add_project_for_test("b", "Vorhaben B");
    registry.add_session_for_test("ma", "a", SessionStatus::Completed);
    registry.add_session_for_test("fa", "a", SessionStatus::Completed);
    registry.add_session_for_test("mb", "b", mb_status);
    registry.add_session_for_test("mc", "b", SessionStatus::Completed);
    registry
}

fn masters_seen_by(registry: &SessionRegistry, caller: &str) -> Option<Vec<Value>> {
    let reply = registry.tool_get_sessions(caller).expect("Liste");
    reply
        .get("otherProjectMasters")
        .map(|list| list.as_array().expect("Liste").clone())
}

#[test]
fn a_master_sees_the_masters_of_other_projects_with_project_implementation_and_title() {
    let registry = world(SessionStatus::Completed, false, false);
    let masters = masters_seen_by(&registry, "ma").expect("Feld für den Master");
    assert_eq!(masters.len(), 1, "{masters:?}");
    assert_eq!(masters[0]["id"], "mb");
    assert_eq!(masters[0]["project"], "Vorhaben B");
    assert_eq!(masters[0]["implementation"], "Umsetzung ib");
    assert_eq!(masters[0]["title"], "Session 1");
}

#[test]
fn a_session_that_leads_no_open_implementation_sees_no_foreign_masters() {
    let registry = world(SessionStatus::Completed, false, false);
    assert!(masters_seen_by(&registry, "fa").is_none(), "freie Session");
    // Ein Master einer fertigen Umsetzung ist kein Master mehr.
    assert!(
        masters_seen_by(&registry, "mc").is_none(),
        "Master einer fertigen Umsetzung"
    );
    // Die bisherige Liste bleibt gleich: nur das eigene Vorhaben.
    let reply = registry.tool_get_sessions("fa").expect("Liste");
    let ids: Vec<&str> = reply["sessions"]
        .as_array()
        .expect("Liste")
        .iter()
        .map(|item| item["id"].as_str().expect("ID"))
        .collect();
    assert_eq!(ids, ["ma"]);
}

#[test]
fn a_finished_cancelled_or_stopped_master_is_not_listed_for_another_master() {
    for (status, finished, cancelled, why) in [
        (SessionStatus::Completed, true, false, "Umsetzung fertig"),
        (
            SessionStatus::Completed,
            false,
            true,
            "Umsetzung abgebrochen",
        ),
        (
            SessionStatus::Cancelled,
            false,
            false,
            "Session abgebrochen",
        ),
        (SessionStatus::Error, false, false, "Session auf Fehler"),
        (SessionStatus::New, false, false, "Session nie gestartet"),
    ] {
        let registry = world(status, finished, cancelled);
        let masters = masters_seen_by(&registry, "ma").expect("ma bleibt Master");
        assert!(masters.is_empty(), "{why}: {masters:?}");
    }
}

#[test]
fn a_master_does_not_see_the_masters_of_its_own_project() {
    let registry = world(SessionStatus::Completed, false, false);
    registry.add_session_for_test("ma2", "a", SessionStatus::Completed);
    let database = Arc::clone(&registry.database);
    database
        .with(|connection| {
            implementations::insert(
                connection,
                &implementation("ia2", "a", "ma2", false, false),
                &[],
                &[],
            )
        })
        .expect("zweite Umsetzung in A");
    let masters = masters_seen_by(&registry, "ma").expect("Master");
    assert!(
        masters
            .iter()
            .all(|master| master["project"] == "Vorhaben B"),
        "{masters:?}"
    );
}

fn sender(id: &str) -> SessionRef {
    SessionRef {
        id: id.to_owned(),
        number: 4,
        title: "Architekt".to_owned(),
    }
}

/// Schreibt die Session mit ihrem Vorhaben in die Datenbank, wie die Zustellung sie liest.
fn persist(registry: &SessionRegistry, id: &str) {
    let session = registry.get(id).expect("Session");
    let row = row_of(&session, &session.lock());
    registry
        .database
        .with(|connection| session_rows::upsert(connection, &row))
        .expect("gespeichert");
}

#[test]
fn the_header_names_the_senders_project_across_projects_and_stays_unchanged_within_one() {
    let registry = world(SessionStatus::Completed, false, false);
    for id in ["ma", "fa", "mb"] {
        persist(&registry, id);
    }
    let recipient = registry.get("mb").expect("Empfänger in B");
    let across = agent_message(&recipient, &sender("ma"), "Hallo", None).expect("Text");
    assert_eq!(
        across,
        "[Nachricht von Session 4 „Architekt“ aus Vorhaben „Vorhaben A“, ID ma]\n\nHallo"
    );
    // Im selben Vorhaben bleibt die erste Zeile, wie sie war.
    let home = registry.get("ma").expect("Empfänger in A");
    let within = agent_message(&home, &sender("fa"), "Hallo", None).expect("Text");
    assert_eq!(
        within,
        "[Nachricht von Session 4 „Architekt“, ID fa]\n\nHallo"
    );
    // Auch über eine Referenz.
    let reference = crate::db::session_inbox::Reference {
        subject: "Plan",
        note: None,
    };
    let by_reference =
        agent_message(&recipient, &sender("ma"), "Hallo", Some(reference)).expect("Text");
    assert!(
        by_reference.starts_with(
            "[Nachricht von Session 4 „Architekt“ aus Vorhaben „Vorhaben A“, ID ma]\nBetreff: Plan\n"
        ),
        "{by_reference}"
    );
    // Ein Absender ohne Session (der Verwalter) hat kein Vorhaben.
    let from_manager =
        agent_message(&recipient, &sender("verwalter"), "Hallo", None).expect("Text");
    assert!(!from_manager.contains("aus Vorhaben"), "{from_manager}");
}

fn send_request(other_projects: Vec<OtherProject>) -> ToolRequest {
    ToolRequest::SendMessage {
        recipients: vec![sender("mb")],
        message: "Hallo".to_owned(),
        subject: Some("Plan".to_owned()),
        other_projects,
        chain: None,
    }
}

#[test]
fn only_a_box_with_recipients_from_another_project_keeps_the_chain_on_approval() {
    let abroad = send_request(vec![OtherProject {
        session_id: "mb".to_owned(),
        project: "Vorhaben B".to_owned(),
    }]);
    assert!(is_abroad(&abroad));
    assert!(
        !is_abroad(&send_request(Vec::new())),
        "im eigenen Vorhaben setzt die Freigabe zurück"
    );
    assert!(!is_abroad(&ToolRequest::GetTldr {
        target: sender("mb")
    }));
}
