//! Master über Vorhaben hinweg (Taiga 141): die Liste der fremden Master, die Kopfzeile der Nachricht,
//! die Zielprüfung, der Kasten vor dem Senden und vor dem TL;DR und die Freigabe ohne Zurücksetzen der
//! Kette, ohne `AppHandle`.
use std::sync::{Arc, mpsc};

use serde_json::Value;

use super::super::{Outbox, SessionState, apply_answer};
use super::{Release, SendBox, Waiter, agent_message, ask_tool};
use crate::agents::event::{
    Effort, Mode, ModelId, OtherProject, QuestionAnswer, SessionRef, ToolRequest,
};
use crate::db::Database;
use crate::db::implementations::{self, ImplementationRow};
use crate::db::sessions as session_rows;
use crate::implementation::master;
use crate::remote::RemoteControl;
use crate::session_tools::model::SelfRelease;
use crate::session_tools::reach::{CHAIN_LIMIT, Tool};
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
        project_id: Some(project.to_owned()),
        sprint_id: None,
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

/// `world` mit der freien Session `fb` und der Station `sb` (Umsetzung `ib`) in B und der Station `sa`
/// (Umsetzung `ia`) in A; beide Vorhaben geben Nachrichten und TL;DR selbst frei.
fn world_with_stations() -> SessionRegistry {
    let registry = world(SessionStatus::Completed, false, false);
    registry.add_session_for_test("fb", "b", SessionStatus::Completed);
    registry.add_station_session_for_test("sb", "b", "ib", SessionStatus::Completed);
    registry.add_station_session_for_test("sa", "a", "ia", SessionStatus::Completed);
    for project in ["a", "b"] {
        registry
            .lock_projects()
            .get_mut(project)
            .expect("Vorhaben")
            .self_release = SelfRelease {
            messages: true,
            tldr: true,
            ..SelfRelease::OFF
        };
    }
    registry
}

#[test]
fn tool_target_lets_a_master_reach_only_the_master_of_another_project() {
    let registry = world_with_stations();
    let master = registry.get("ma").expect("Master A");
    for tool in [Tool::Send, Tool::Tldr] {
        let Ok((target, _)) = registry.tool_target(&master, "mb", tool, true) else {
            panic!("{tool:?}: Master A erreicht Master B");
        };
        assert_eq!(target.id, "mb");
        // Eine freie Session, eine Station und der Master einer fertigen Umsetzung in B.
        for id in ["fb", "sb", "mc"] {
            let Err(refusal) = registry.tool_target(&master, id, tool, true) else {
                panic!("{tool:?}: Master A erreicht {id} nicht");
            };
            assert!(refusal.contains("anderen Vorhaben"), "{refusal}");
        }
        // Eine freie Session und eine Station aus A an den Master von B.
        for caller in ["fa", "sa"] {
            let caller = registry.get(caller).expect("Session in A");
            assert!(
                registry.tool_target(&caller, "mb", tool, true).is_err(),
                "{tool:?}: {} erreicht Master B nicht",
                caller.id
            );
        }
    }
}

fn send_box_of(registry: &SessionRegistry, caller: &str, ids: &[&str]) -> Result<SendBox, String> {
    let caller = registry.get(caller).expect("Absender");
    let ids: Vec<String> = ids.iter().map(|id: &&str| (*id).to_owned()).collect();
    registry.send_box(&caller, &ids, "Plan", "Hallo")
}

#[test]
fn a_message_across_projects_opens_the_box_despite_self_release_and_carries_the_sender_chain() {
    let registry = world_with_stations();
    for (chain, carried) in [(2, 3), (CHAIN_LIMIT, CHAIN_LIMIT)] {
        registry.get("ma").expect("Master A").lock().auto_chain = chain;
        // Auch mit einem Empfänger aus dem eigenen Vorhaben dabei: Kasten und Zähler gelten für alle.
        for ids in [&["mb"][..], &["fa", "mb"][..]] {
            let Ok(send) = send_box_of(&registry, "ma", ids) else {
                panic!("{ids:?}: Master A schreibt");
            };
            assert!(
                matches!(send.release, Release::Chained(false)),
                "{ids:?}: Kasten trotz Selbstfreigabe beider Vorhaben"
            );
            assert_eq!(
                send.approved_chain, carried,
                "{ids:?} chain={chain}: Absender + 1, gedeckelt"
            );
            let ToolRequest::SendMessage {
                chain: hint,
                other_projects,
                ..
            } = &send.request
            else {
                panic!("Kasten einer Nachricht");
            };
            assert_eq!(
                *hint,
                Some(carried),
                "der Hinweis, und die Freigabe setzt nicht zurück"
            );
            assert_eq!(
                other_projects,
                &[OtherProject {
                    session_id: "mb".to_owned(),
                    project: "Vorhaben B".to_owned(),
                }]
            );
        }
    }
}

#[test]
fn a_message_within_the_project_keeps_self_release_and_approval_resets_the_chain() {
    let registry = world_with_stations();
    registry.get("ma").expect("Master A").lock().auto_chain = 2;
    let Ok(send) = send_box_of(&registry, "ma", &["fa"]) else {
        panic!("im eigenen Vorhaben");
    };
    assert!(matches!(send.release, Release::Chained(true)));
    assert_eq!(send.approved_chain, 0);
    let ToolRequest::SendMessage {
        chain,
        other_projects,
        ..
    } = &send.request
    else {
        panic!("Kasten einer Nachricht");
    };
    assert_eq!(*chain, None);
    assert!(other_projects.is_empty());
}

#[test]
fn on_the_send_path_only_a_master_reaches_the_master_of_another_project() {
    let registry = world_with_stations();
    for (caller, id) in [
        ("fa", "mb"),
        ("sa", "mb"),
        ("ma", "fb"),
        ("ma", "sb"),
        ("ma", "mc"),
    ] {
        assert!(
            send_box_of(&registry, caller, &[id]).is_err(),
            "{caller} an {id}"
        );
    }
    assert!(
        send_box_of(&registry, "ma", &["mb", "fb"]).is_err(),
        "ein verbotener Empfänger sperrt den ganzen Aufruf"
    );
}

/// Öffnet den Kasten einer Nachricht mit `chain`, wie `send_box` ihn baut, bei einem Absender mit dem
/// Zähler 4, und beantwortet ihn; liefert den Zähler des Absenders danach.
fn chain_after(chain: Option<u32>, answer: &QuestionAnswer) -> u32 {
    let mut state = SessionState::new("S".to_owned(), ModelId::Sonnet, Effort::High, Mode::Auto);
    state.status = SessionStatus::Running;
    state.auto_chain = 4;
    let mut outbox = Outbox::default();
    let (reply, answers) = mpsc::channel();
    let request = ToolRequest::SendMessage {
        recipients: vec![sender("mb")],
        message: "Hallo".to_owned(),
        subject: Some("Plan".to_owned()),
        other_projects: Vec::new(),
        chain,
    };
    ask_tool(
        &mut state,
        &mut outbox,
        "c1",
        request,
        Waiter::Answer(reply),
        false,
    );
    let request_id = state.pending[0].0.clone();
    apply_answer(&mut state, &mut outbox, &request_id, answer, None).expect("Antwort");
    assert!(answers.try_recv().is_ok(), "die Antwort geht an den Aufruf");
    state.auto_chain
}

#[test]
fn approving_a_box_across_projects_keeps_the_sender_chain_and_within_one_resets_it() {
    let edit = QuestionAnswer::Edit {
        message: "Hallo B".to_owned(),
        model: None,
        effort: None,
    };
    for answer in [QuestionAnswer::Allow, edit] {
        assert_eq!(
            chain_after(Some(5), &answer),
            4,
            "{answer:?} über Vorhaben hinweg"
        );
        assert_eq!(
            chain_after(None, &answer),
            0,
            "{answer:?} im eigenen Vorhaben"
        );
    }
    let deny = QuestionAnswer::Deny {
        message: "Nein".to_owned(),
    };
    assert_eq!(chain_after(None, &deny), 4, "eine Ablehnung zählt nicht");
}

#[test]
fn on_the_send_path_a_station_reaches_only_its_master_and_hears_the_station_refusal() {
    let registry = world_with_stations();
    let master = registry.master_of_station_in("ia").expect("Master von ia");
    let refusal = master::send_refusal(Some(&master), "mb").expect("der Satz der Station");
    // Der Master eines anderen Vorhabens und eine freie Session des eigenen.
    for id in ["mb", "fa"] {
        let Err(error) = send_box_of(&registry, "sa", &[id]) else {
            panic!("sa an {id}");
        };
        assert_eq!(
            error, refusal,
            "sa an {id}: der Satz der Station, nicht der aus judge"
        );
    }
    assert!(
        send_box_of(&registry, "sa", &["ma"]).is_ok(),
        "sa an ihren Master"
    );
}

/// Ob `tldr_box` den TL;DR von `id` für `caller` ohne Kasten freigibt.
fn tldr_free(registry: &SessionRegistry, caller: &str, id: &str) -> bool {
    let caller = registry.get(caller).expect("Aufrufer");
    match registry.tldr_box(&caller, id) {
        Ok((target, Release::Free(free), _)) => {
            assert_eq!(target.id, id);
            free
        }
        Ok(_) => panic!("ein TL;DR zählt nicht für die Kette"),
        Err(error) => panic!("{}: {error}", caller.id),
    }
}

#[test]
fn the_tldr_across_projects_needs_no_box_and_within_one_follows_self_release() {
    let registry = world_with_stations();
    for on in [false, true] {
        for project in ["a", "b"] {
            registry
                .lock_projects()
                .get_mut(project)
                .expect("Vorhaben")
                .self_release
                .tldr = on;
        }
        assert!(
            tldr_free(&registry, "ma", "mb"),
            "über Vorhaben hinweg ohne Kasten (K3), Selbstfreigabe {on}"
        );
        assert_eq!(
            tldr_free(&registry, "ma", "fa"),
            on,
            "im eigenen Vorhaben entscheidet die Selbstfreigabe"
        );
    }
}

fn send_summary(recipients: Vec<SessionRef>, other_projects: Vec<OtherProject>) -> String {
    super::tool_question(&ToolRequest::SendMessage {
        recipients,
        message: "Hallo".to_owned(),
        subject: Some("Plan".to_owned()),
        other_projects,
        chain: None,
    })
    .question
}

#[test]
fn the_summary_of_a_message_to_another_project_names_that_project() {
    let text = send_summary(
        vec![sender("mb")],
        vec![OtherProject {
            session_id: "mb".to_owned(),
            project: "B".to_owned(),
        }],
    );
    assert!(
        text.starts_with(
            "Claude möchte eine Nachricht an Session 4 „Architekt“ · Vorhaben „B“ senden:"
        ),
        "{text}"
    );
}

#[test]
fn the_summary_of_a_message_in_the_own_project_has_no_project_addition() {
    let text = send_summary(vec![sender("fa")], Vec::new());
    assert!(
        text.starts_with("Claude möchte eine Nachricht an Session 4 „Architekt“ senden:"),
        "{text}"
    );
}

#[test]
fn the_summary_names_the_project_only_for_the_recipient_in_another_project() {
    let text = send_summary(
        vec![sender("fa"), sender("mb")],
        vec![OtherProject {
            session_id: "mb".to_owned(),
            project: "B".to_owned(),
        }],
    );
    assert!(
        text.starts_with(
            "Claude möchte eine Nachricht an Session 4 „Architekt“, Session 4 „Architekt“ · Vorhaben „B“ senden:"
        ),
        "{text}"
    );
}

#[test]
fn the_summary_of_a_box_names_the_agent_that_asks_not_always_claude() {
    let request = ToolRequest::SendMessage {
        recipients: vec![sender("fa")],
        message: "Hallo".to_owned(),
        subject: None,
        other_projects: Vec::new(),
        chain: None,
    };
    let text = super::tool_question_by(&request, "GPU-Server").question;
    assert!(
        text.starts_with("GPU-Server möchte eine Nachricht an Session 4 „Architekt“ senden:"),
        "{text}"
    );
    let proposal = ToolRequest::GetTldr {
        target: sender("fa"),
    };
    assert_eq!(
        super::tool_question_by(&proposal, "Codex").question,
        "Codex möchte das TL;DR von Session 4 „Architekt“ lesen."
    );
}
