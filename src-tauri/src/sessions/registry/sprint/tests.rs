//! Sprints in der Registry (ADR 084): Anlegen samt Master ohne Vorhaben, Warten auf einen Platz,
//! Planungszug, Löschen, Pausieren und `verwalter_get_sessions` des Sprint-Masters.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;

use super::super::{Outbox, PlanTurn, Session, SessionState, release_queued_as};
use crate::agents::event::{ChatEntry, Effort, ModelId};
use crate::db::Database;
use crate::db::sessions as session_rows;
use crate::db::sprints as sprint_rows;
use crate::projects::model::ProjectPriority;
use crate::remote::RemoteControl;
use crate::sessions::model::SessionStatus;
use crate::sessions::registry::SessionRegistry;
use crate::settings::{self, model::SettingsChange};
use crate::sprints::model::{Sprint, SprintInput};

/// Ein Wegwerf-Ordner unter dem Temp-Ordner; er wird beim Verlassen entfernt.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("verwalter-sprint-{name}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("Ordner anlegen");
        Self(dir)
    }

    fn data(&self) -> PathBuf {
        self.0.join("daten")
    }

    fn staging(&self) -> PathBuf {
        self.0.join("zwischen")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn registry_with(max_agents: Option<u32>) -> SessionRegistry {
    let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
    settings::update(&database, SettingsChange::MaxAgents { value: max_agents }).expect("Grenze");
    SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()))
}

fn input() -> SprintInput {
    SprintInput {
        title: " Sprint 1 ".to_owned(),
        goal: "Release 0.81.0 ausliefern".to_owned(),
        starts_on: Some("2026-12-01".to_owned()),
        ends_on: Some("2026-12-14".to_owned()),
        parallel_max: Some(2),
        hand_stations: None,
        task: "Plane die Vorhaben aus Epic 307.".to_owned(),
        model: ModelId::Sonnet,
        effort: Effort::High,
    }
}

fn create(registry: &SessionRegistry, scratch: &Scratch) -> (Sprint, Arc<Session>) {
    let loaded = settings::load(&registry.database).expect("Einstellungen");
    registry
        .create_sprint_with_master(&scratch.data(), &scratch.staging(), input(), &loaded)
        .expect("Sprint angelegt")
}

#[test]
fn sprint_create_lays_out_sprint_workspace_and_a_master_without_project() {
    let scratch = Scratch::new("anlegen");
    let registry = registry_with(None);
    let (sprint, master) = create(&registry, &scratch);

    assert_eq!(sprint.title, "Sprint 1", "getrimmt");
    assert_eq!(registry.sprint_list().expect("Liste"), vec![sprint.clone()]);
    let workspace = PathBuf::from(&sprint.workspace);
    assert!(
        workspace.starts_with(scratch.data().join("sprints")),
        "{workspace:?}"
    );
    assert!(workspace.join(".artefakte").is_dir());
    assert!(workspace.join(".scratchpad").is_dir());

    assert_eq!(
        master.project_id(),
        None,
        "der Sprint-Master hat kein Vorhaben"
    );
    assert_eq!(master.sprint_id(), Some(sprint.id.as_str()));
    assert_eq!(
        sprint.master_session_id.as_deref(),
        Some(master.id.as_str())
    );
    assert_eq!(
        registry.sprint_of_session(&master.id),
        Some(sprint.id.clone())
    );
    assert!(
        registry
            .artifacts_dir(&master.id)
            .expect("Ordner")
            .starts_with(&workspace),
        "Artefakte des Masters liegen im Sprint-Workspace"
    );
    assert_eq!(registry.project_of(&master.id).expect("Session"), None);

    let stored = registry
        .database
        .with(|connection| session_rows::load_active(connection))
        .expect("lesbar");
    let row = stored
        .iter()
        .find(|row| row.id == master.id)
        .expect("Zeile des Masters");
    assert_eq!(row.project_id, None);
    assert_eq!(row.sprint_id.as_deref(), Some(sprint.id.as_str()));
    assert!(
        registry.list_projects().is_empty(),
        "kein verborgenes Vorhaben"
    );
}

#[test]
fn the_sprint_master_waits_for_a_slot_of_the_global_limit_with_its_planning_task() {
    let scratch = Scratch::new("tor");
    let registry = registry_with(Some(1));
    registry.add_session_for_test("anderer", "p", SessionStatus::Running);
    let (sprint, master) = create(&registry, &scratch);
    {
        let state = master.lock();
        assert_eq!(state.status, SessionStatus::Paused, "nicht gestartet");
        assert!(state.process.is_none(), "kein Agent am Tor vorbei");
        let Some(ChatEntry::User {
            queued: true, text, ..
        }) = state.entries.first()
        else {
            panic!("kein wartender Planungsauftrag: {:?}", state.entries);
        };
        for part in [
            "Sprint „Sprint 1“",
            "Sprint-Ziel: Release 0.81.0 ausliefern",
            "Zeitraum: 2026-12-01 bis 2026-12-14",
            "Plane die Vorhaben aus Epic 307.",
        ] {
            assert!(text.contains(part), "{part} fehlt in {text}");
        }
    }
    assert!(
        !registry.claim_session_slot(&master.id),
        "der einzige Platz ist belegt"
    );
    let waiter = registry
        .waiters(crate::implementation::now_ms())
        .into_iter()
        .find(|waiter| waiter.key == master.id)
        .expect("der Master wartet in der Warteschlange");
    assert!(waiter.entry.from_user);
    assert_eq!(waiter.entry.project_id, None);
    assert_eq!(waiter.entry.sprint_id.as_deref(), Some(sprint.id.as_str()));
    assert_eq!(waiter.entry.priority, ProjectPriority::Normal);

    registry.get("anderer").expect("Session").lock().status = SessionStatus::Completed;
    assert!(
        registry.claim_session_slot(&master.id),
        "frei: der Master bekommt den Platz"
    );
    registry.release_session_slot(&master.id);
}

#[test]
fn the_first_turn_of_a_sprint_master_is_its_planning_turn_until_the_sprint_has_a_plan() {
    let scratch = Scratch::new("planung");
    let registry = registry_with(None);
    let (sprint, master) = create(&registry, &scratch);
    assert!(registry.plans_sprint(&master));
    {
        let mut state = master.lock();
        let mut outbox = Outbox::default();
        let turn = release_queued_as(
            &master,
            &mut state,
            &mut outbox,
            0,
            &[],
            None,
            PlanTurn::Start,
        )
        .expect("freigegeben");
        assert!(
            turn.line.contains("Ich möchte ein Vorhaben planen"),
            "plan_prompt: {}",
            turn.line
        );
        assert!(turn.line.contains("Sprint „Sprint 1“"), "{}", turn.line);
    }
    registry
        .database
        .with(|connection| sprint_rows::set_implementation(connection, &sprint.id, "plan"))
        .expect("Plan");
    assert!(
        !registry.plans_sprint(&master),
        "mit Plan ist der nächste Zug kein Planungszug mehr"
    );
    registry.add_sprint_session_for_test("station", &sprint.id, SessionStatus::Completed);
    let station = registry.get("station").expect("Station");
    assert!(
        !registry.plans_sprint(&station),
        "nur der Master plant den Sprint"
    );
}

#[test]
fn sprint_delete_is_refused_once_a_station_of_the_sprint_implementation_has_started() {
    let scratch = Scratch::new("loeschen");
    let registry = registry_with(None);
    let (sprint, master) = create(&registry, &scratch);
    registry
        .database
        .with(|connection| {
            connection.execute_batch(&format!(
                "INSERT INTO implementations (id, sprint_id, name, created_at, master_session_id) \
                     VALUES ('plan', '{sprint}', 'Plan', 1.0, '{master}'); \
                 INSERT INTO implementation_phases (id, implementation_id, position, key, title) \
                     VALUES ('lane', 'plan', 0, 'a', 'Lane'); \
                 INSERT INTO implementation_stations (id, phase_id, position, stage, started_at) \
                     VALUES ('station', 'lane', 0, 'Umsetzung', 2.0); \
                 INSERT INTO projects (id, name, created_at, sprint_id) \
                     VALUES ('kind', 'Kind', 1.0, '{sprint}');",
                sprint = sprint.id,
                master = master.id,
            ))?;
            Ok(())
        })
        .expect("Plan des Sprints");
    let mut stopped = Vec::new();
    let refused = registry.delete_sprint_with(&sprint.id, |member| {
        stopped.push(member.id.clone());
        Ok(())
    });
    assert!(refused.is_err(), "eine Station hat begonnen");
    assert!(stopped.is_empty(), "keine Session beendet");
    assert!(registry.get(&master.id).is_ok(), "der Master bleibt");
    assert!(
        PathBuf::from(&sprint.workspace).is_dir(),
        "der Workspace bleibt"
    );

    registry
        .database
        .with(|connection| {
            connection.execute(
                "UPDATE implementation_stations SET started_at = NULL WHERE id = 'station'",
                [],
            )?;
            Ok(())
        })
        .expect("nicht gestartet");
    // Das Löschen nimmt Sessions, Umsetzung, Zeile und Workspace mit; das Vorhaben bleibt ohne Verweis.
    let deleted = registry
        .delete_sprint_with(&sprint.id, |member| {
            stopped.push(member.id.clone());
            Ok(())
        })
        .expect("gelöscht");
    assert_eq!(
        stopped,
        [master.id.as_str()],
        "der Master wurde vorher beendet"
    );
    assert_eq!(deleted.len(), 1);
    assert!(registry.get(&master.id).is_err(), "nicht mehr in der Map");
    assert!(
        !PathBuf::from(&sprint.workspace).exists(),
        "Workspace entfernt"
    );
    let counts: (i64, i64, i64, Option<String>) = registry
        .database
        .with(|connection| {
            Ok(connection.query_row(
                "SELECT (SELECT COUNT(*) FROM sprints), (SELECT COUNT(*) FROM implementations), \
                     (SELECT COUNT(*) FROM sessions), (SELECT sprint_id FROM projects WHERE id = 'kind')",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?)
        })
        .expect("lesbar");
    assert_eq!(counts, (0, 0, 0, None));
}

#[test]
fn project_is_paused_when_the_sprint_of_the_project_is_paused_and_otherwise_as_before() {
    let scratch = Scratch::new("pause");
    let registry = registry_with(None);
    let (sprint, _master) = create(&registry, &scratch);
    registry
        .database
        .with(|connection| {
            connection.execute_batch(&format!(
                "INSERT INTO projects (id, name, created_at, sprint_id) VALUES ('kind', 'Kind', 1.0, '{}'); \
                 INSERT INTO projects (id, name, created_at) VALUES ('frei', 'Frei', 1.0);",
                sprint.id
            ))?;
            Ok(())
        })
        .expect("Vorhaben");
    registry.add_project_for_test("kind", "Kind");
    registry.add_project_for_test("frei", "Frei");
    assert!(!registry.project_is_paused("kind"));
    assert!(!registry.project_is_paused("frei"));

    registry
        .database
        .with(|connection| {
            connection.execute("UPDATE sprints SET paused = 1 WHERE id = ?1", [&sprint.id])?;
            Ok(())
        })
        .expect("pausiert");
    assert!(
        registry.project_is_paused("kind"),
        "der Sprint des Vorhabens ist pausiert"
    );
    assert!(
        !registry.project_is_paused("frei"),
        "ein Vorhaben ohne Sprint bleibt, wie es ist"
    );
    assert_eq!(
        registry
            .lock_projects()
            .get("kind")
            .map(|project| project.priority),
        Some(ProjectPriority::Normal),
        "die eigene Stufe bleibt"
    );
    registry
        .lock_projects()
        .get_mut("frei")
        .expect("Vorhaben")
        .priority = ProjectPriority::Paused;
    assert!(
        registry.project_is_paused("frei"),
        "die eigene Stufe pausiert wie bisher"
    );
    assert!(!registry.project_is_paused("unbekannt"));
}

#[test]
fn get_sessions_of_the_sprint_master_names_the_sessions_of_its_sprint_and_the_masters_of_its_projects()
 {
    let scratch = Scratch::new("sessions");
    let registry = registry_with(None);
    let (sprint, master) = create(&registry, &scratch);
    registry.add_sprint_session_for_test("station", &sprint.id, SessionStatus::Completed);
    registry
        .database
        .with(|connection| {
            connection.execute(
                "INSERT INTO projects (id, name, created_at, sprint_id) VALUES ('kind', 'Kind', 1.0, ?1)",
                [&sprint.id],
            )?;
            Ok(())
        })
        .expect("Vorhaben des Sprints");
    registry.add_project_for_test("kind", "Vorhaben Kind");
    registry.add_session_for_test("kind-master", "kind", SessionStatus::Completed);
    registry.add_session_for_test("fremd", "anderes", SessionStatus::Completed);

    let reply = registry.tool_get_sessions(&master.id).expect("Liste");
    let ids: Vec<&str> = reply["sessions"]
        .as_array()
        .expect("Liste")
        .iter()
        .filter_map(|session: &Value| session["id"].as_str())
        .collect();
    assert_eq!(ids, ["station"], "die Sessions des eigenen Sprints");
    let masters = reply["sprintProjectMasters"].as_array().expect("Feld");
    assert_eq!(masters.len(), 1, "{masters:?}");
    assert_eq!(masters[0]["id"], "kind-master");
    assert_eq!(masters[0]["project"], "Vorhaben Kind");

    let of_project = registry.tool_get_sessions("kind-master").expect("Liste");
    assert_eq!(
        of_project["sessions"].as_array().map(Vec::len),
        Some(0),
        "eine Session eines Vorhabens sieht die des Sprints nicht: {of_project}"
    );
    assert!(of_project.get("sprintProjectMasters").is_none());
}

/// Wie oft `resume_with` für die Session sendet.
fn resume_sends(registry: &SessionRegistry, id: &str) -> Vec<String> {
    let mut sent = Vec::new();
    registry
        .resume_with(id, |sent_to| {
            sent.push(sent_to.to_owned());
            Ok(())
        })
        .expect("Session");
    sent
}

#[test]
fn resume_leaves_the_waiting_planning_task_of_a_fresh_sprint_master_to_the_queue() {
    let scratch = Scratch::new("fortsetzen");
    let registry = registry_with(None);
    let (_sprint, master) = create(&registry, &scratch);
    assert!(
        resume_sends(&registry, &master.id).is_empty(),
        "kein Zug am Tor vorbei, ohne plan_prompt"
    );
    {
        let state = master.lock();
        assert_eq!(state.status, SessionStatus::Paused);
        assert!(state.process.is_none(), "kein Agent gestartet");
        assert!(
            matches!(
                state.entries.first(),
                Some(ChatEntry::User { queued: true, .. })
            ),
            "der Auftrag wartet weiter"
        );
    }
    master.lock().has_agent_history = true;
    assert_eq!(
        resume_sends(&registry, &master.id),
        [master.id.as_str()],
        "nach dem ersten Zug setzt „Fortsetzen“ fort wie bisher"
    );
}

#[test]
fn resume_leaves_the_waiting_planning_task_to_the_queue_also_after_a_restart() {
    let scratch = Scratch::new("fortsetzen-neustart");
    let registry = registry_with(None);
    let (_sprint, master) = create(&registry, &scratch);
    let row = registry
        .database
        .with(|connection| session_rows::load_active(connection))
        .expect("Zeilen")
        .into_iter()
        .find(|row| row.id == master.id)
        .expect("Zeile des Masters");
    // Wie nach einem Neustart: Der Verlauf ist noch nicht geladen.
    *master.lock() = SessionState::restored(&row);
    assert!(
        resume_sends(&registry, &master.id).is_empty(),
        "kein Zug am Tor vorbei, auch mit noch nicht geladenem Verlauf"
    );
    assert_eq!(master.lock().status, SessionStatus::Paused);
    master.lock().has_agent_history = true;
    assert_eq!(resume_sends(&registry, &master.id), [master.id.as_str()]);
}
