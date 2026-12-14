//! Sprint-Stationen in der Registry (ADR 084): Kind-Vorhaben samt Master, Warten auf die globale Grenze,
//! Doppelrolle des Kind-Masters (S6, D9), Melden, Zugende, Übergabe, Pause, Lesegrenze, `sprint_context`.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::super::{Home, Outbox, Session, allowed_rules};
use super::*;
use crate::agents::event::{ChatEntry, Effort, ModelId};
use crate::db::Database;
use crate::implementation::master::Decider;
use crate::implementation::model::{
    ImplementationView, PhaseInput, ProjectInput, StationInput, StationView, StoredReport,
};
use crate::implementation::project_station;
use crate::implementation::start::switch_on_for_start;
use crate::implementation::{store_return_of, turn_end_wake};
use crate::prompt_templates::model::PromptTemplateInput;
use crate::remote::RemoteControl;
use crate::settings::model::SettingsChange;
use crate::sprints::model::SprintInput;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "verwalter-sprint-station-{name}-{}",
            uuid::Uuid::new_v4()
        ));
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
    database
        .with(|connection| {
            group_rows::insert(
                connection,
                &ProjectGroup {
                    id: "g-release".to_owned(),
                    name: "Release".to_owned(),
                    collapsed: false,
                },
                1.0,
            )
        })
        .expect("Gruppe");
    SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()))
}

/// Sprint mit Master und dessen Plan: zwei Sprint-Stationen parallel, eine danach.
fn sprint_with_plan(
    registry: &SessionRegistry,
    scratch: &Scratch,
) -> (Sprint, Arc<Session>, ImplementationView) {
    let loaded = settings::load(&registry.database).expect("Einstellungen");
    let (sprint, master) = registry
        .create_sprint_with_master(
            &scratch.data(),
            &scratch.staging(),
            SprintInput {
                title: "Release 0.81.0".to_owned(),
                goal: "0.81.0 ausliefern".to_owned(),
                starts_on: None,
                ends_on: None,
                parallel_max: Some(2),
                hand_stations: None,
                task: "Plane das Release.".to_owned(),
                model: ModelId::Opus,
                effort: Effort::High,
            },
            &loaded,
        )
        .expect("Sprint angelegt");
    let station = |id: &str, after: &[&str]| StationInput {
        stage: "Vorhaben".to_owned(),
        brief: Some(format!("Baue {id}.")),
        id: Some(id.to_owned()),
        after: Some(after.iter().map(|before| (*before).to_owned()).collect()),
        kind: Some("project".to_owned()),
        project: Some(ProjectInput {
            name: format!("Vorhaben {id}"),
            repositories: Vec::new(),
            group: Some("release".to_owned()),
            priority: Some("high".to_owned()),
        }),
        ..StationInput::default()
    };
    let view = registry
        .create_implementation(
            &master.id,
            "Release 0.81.0",
            "",
            &[PhaseInput {
                key: "S".to_owned(),
                title: "Sprint".to_owned(),
                description: None,
                wave: None,
                stations: vec![
                    station("a", &[]),
                    station("b", &[]),
                    station("c", &["a", "b"]),
                ],
            }],
        )
        .expect("Plan des Sprints");
    let sprint = registry
        .sprint(&sprint.id)
        .expect("lesbar")
        .expect("Sprint");
    (sprint, master, view)
}

fn first_station(view: &ImplementationView) -> &StationView {
    &view.phases[0].stations[0]
}

/// Legt das Kind-Vorhaben der ersten Station an und bindet sie, wie `project_station::start_project`.
fn start_first(
    registry: &SessionRegistry,
    scratch: &Scratch,
    sprint: &Sprint,
    view: &ImplementationView,
) -> (String, Arc<Session>) {
    let station = first_station(view);
    assert!(
        registry
            .begin_project_station(&station.id, Some(2))
            .expect("Beginn")
    );
    let loaded = settings::load(&registry.database).expect("Einstellungen");
    let (project_id, master) = registry
        .create_sprint_project_in(
            &scratch.data(),
            &scratch.staging(),
            SprintProject {
                sprint_id: sprint.id.clone(),
                sprint_implementation_id: view.id.clone(),
                name: "Vorhaben a".to_owned(),
                repositories: Vec::new(),
                group_id: Some("g-release".to_owned()),
                priority: ProjectPriority::High,
                first_message: "Sprint: „Release 0.81.0“\nAuftrag: Baue a.".to_owned(),
                model: Some(ModelId::Sonnet),
                effort: None,
                endpoint: None,
                agent_prompt: None,
            },
            &loaded,
        )
        .expect("Kind-Vorhaben");
    registry
        .bind_project_station(&station.id, &project_id, &master.id)
        .expect("gebunden");
    (project_id, master)
}

fn one_phase() -> Vec<PhaseInput> {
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

#[test]
fn a_due_sprint_station_creates_a_project_with_group_priority_and_sprint_and_its_master_waits_for_the_global_limit()
 {
    let scratch = Scratch::new("anlegen");
    let registry = registry_with(Some(1));
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    registry.add_session_for_test("anderer", "fremd", SessionStatus::Running);
    let (project_id, master) = start_first(&registry, &scratch, &sprint, &view);

    let (group_id, priority, sprint_of) = registry
        .database
        .with(|connection| {
            Ok(connection.query_row(
                "SELECT group_id, priority, sprint_id FROM projects WHERE id = ?1",
                [&project_id],
                |row| {
                    Ok((
                        row.get::<_, Option<String>>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                },
            )?)
        })
        .expect("Zeile des Vorhabens");
    assert_eq!(group_id.as_deref(), Some("g-release"));
    assert_eq!(priority, "high");
    assert_eq!(sprint_of.as_deref(), Some(sprint.id.as_str()));
    assert_eq!(master.project_id(), Some(project_id.as_str()));
    assert_eq!(
        master.sprint_id(),
        None,
        "der Kind-Master gehört zum Vorhaben"
    );
    assert_eq!(
        registry.sprint_of_session(&master.id),
        Some(sprint.id.clone())
    );
    {
        let state = master.lock();
        assert_eq!(state.status, SessionStatus::Paused, "nicht gestartet");
        assert!(state.process.is_none(), "kein Agent am Tor vorbei");
        assert_eq!(state.station_of, None, "keine Station");
        assert_eq!(state.sprint_station_of.as_deref(), Some(view.id.as_str()));
        let Some(ChatEntry::User {
            queued: true, text, ..
        }) = state.entries.first()
        else {
            panic!("keine wartende erste Nachricht: {:?}", state.entries);
        };
        assert!(text.contains("Auftrag: Baue a."), "{text}");
    }
    assert!(
        !registry.claim_session_slot(&master.id),
        "der einzige Platz ist belegt: Der Master wartet auf die globale Grenze"
    );
    let waiter = registry
        .waiters(crate::implementation::now_ms())
        .into_iter()
        .find(|waiter| waiter.key == master.id)
        .expect("der Master wartet in der Warteschlange");
    assert_eq!(
        waiter.entry.project_id.as_deref(),
        Some(project_id.as_str())
    );
    assert_eq!(waiter.entry.priority, ProjectPriority::High);
    assert!(
        registry.plans_sprint(&master),
        "sein erster Zug ist ein Planungszug"
    );

    let shown = registry.implementation_view(&view.id).expect("Ansicht");
    let project = first_station(&shown)
        .project
        .clone()
        .expect("Sprint-Station");
    assert_eq!(
        project.child_project_id.as_deref(),
        Some(project_id.as_str())
    );
    assert_eq!(
        project.child_master_session_id.as_deref(),
        Some(master.id.as_str())
    );
    assert_eq!(project.master_state.as_deref(), Some("paused"));
    assert_eq!(
        project.progress, None,
        "noch keine Umsetzung im Kind-Vorhaben"
    );
}

#[test]
fn the_parallel_max_of_the_sprint_holds_in_the_database_until_an_acceptance() {
    let scratch = Scratch::new("parallel");
    let registry = registry_with(None);
    let (_, _, view) = sprint_with_plan(&registry, &scratch);
    let ids: Vec<&str> = view.phases[0]
        .stations
        .iter()
        .map(|station| station.id.as_str())
        .collect();
    assert!(registry.begin_project_station(ids[0], Some(1)).expect("a"));
    assert!(
        !registry.begin_project_station(ids[1], Some(1)).expect("b"),
        "„Parallel max.“ 1 ist belegt"
    );
    assert!(
        !registry.begin_project_station(ids[0], None).expect("a"),
        "nie zweimal"
    );
    assert!(registry.begin_project_station(ids[1], Some(2)).expect("b"));
}

#[test]
fn the_child_master_creates_its_implementation_without_the_refusal_of_a_station() {
    let scratch = Scratch::new("s6");
    let registry = registry_with(None);
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    let (project_id, master) = start_first(&registry, &scratch, &sprint, &view);
    let created = registry
        .create_implementation(&master.id, "Basis", "", &one_phase())
        .expect("S6 greift am Kind-Master nicht");
    assert_eq!(created.project_id.as_deref(), Some(project_id.as_str()));
    assert_eq!(
        created.master_session_id.as_deref(),
        Some(master.id.as_str())
    );
    let progress = first_station(&registry.implementation_view(&view.id).expect("Ansicht"))
        .project
        .clone()
        .and_then(|project| project.progress)
        .expect("Fortschritt");
    assert_eq!((progress.done, progress.total), (0, 1));
}

#[test]
fn a_sprint_station_in_the_plan_of_a_project_is_refused_when_created() {
    let scratch = Scratch::new("art");
    let registry = registry_with(None);
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    let (_, master) = start_first(&registry, &scratch, &sprint, &view);
    let mut phases = one_phase();
    phases[0].stations[0].kind = Some("project".to_owned());
    phases[0].stations[0].project = Some(ProjectInput {
        name: "Enkel".to_owned(),
        ..ProjectInput::default()
    });
    let Err(CommandError::Implementation(sentence)) =
        registry.create_implementation(&master.id, "Basis", "", &phases)
    else {
        panic!("abgelehnt erwartet");
    };
    assert!(
        sentence.starts_with("phases[0].stations[0].kind:"),
        "{sentence}"
    );
}

#[test]
fn an_unknown_group_or_repository_of_a_sprint_station_is_refused_when_created() {
    let scratch = Scratch::new("gruppe");
    let registry = registry_with(None);
    let loaded = settings::load(&registry.database).expect("Einstellungen");
    let (_, master) = registry
        .create_sprint_with_master(
            &scratch.data(),
            &scratch.staging(),
            SprintInput {
                title: "S".to_owned(),
                goal: String::new(),
                starts_on: None,
                ends_on: None,
                parallel_max: None,
                hand_stations: None,
                task: "Plane.".to_owned(),
                model: ModelId::Opus,
                effort: Effort::High,
            },
            &loaded,
        )
        .expect("Sprint");
    for (project, field) in [
        (
            ProjectInput {
                name: "X".to_owned(),
                group: Some("Gibt es nicht".to_owned()),
                ..ProjectInput::default()
            },
            "phases[0].stations[0].project.group:",
        ),
        (
            ProjectInput {
                name: "X".to_owned(),
                repositories: vec!["unbekannt".to_owned()],
                ..ProjectInput::default()
            },
            "phases[0].stations[0].project.repositories[0]:",
        ),
    ] {
        let mut phases = one_phase();
        phases[0].stations[0].kind = Some("project".to_owned());
        phases[0].stations[0].project = Some(project);
        let Err(CommandError::Implementation(sentence)) =
            registry.create_implementation(&master.id, "Plan", "", &phases)
        else {
            panic!("abgelehnt erwartet");
        };
        assert!(sentence.starts_with(field), "{sentence}");
    }
}

#[test]
fn repositories_of_a_sprint_station_resolve_by_path_or_name() {
    let known = vec![
        RepositoryRow {
            id: "r1".to_owned(),
            name: "verwalter".to_owned(),
            path: "C:\\Coding\\Verwalter".to_owned(),
            added_at: 1.0,
        },
        RepositoryRow {
            id: "r2".to_owned(),
            name: "vault".to_owned(),
            path: "/home/x/vault".to_owned(),
            added_at: 1.0,
        },
    ];
    let wanted = vec![
        "c:/coding/verwalter/".to_owned(),
        "VAULT".to_owned(),
        "verwalter".to_owned(),
    ];
    let rows = resolve_repositories(&wanted, &known, "p").expect("bekannt");
    let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["r1", "r2"], "ohne Doppelte");
    let error = resolve_repositories(&["fremd".to_owned()], &known, "p").expect_err("unbekannt");
    assert!(error.starts_with("p.repositories[0]:"), "{error}");
}

#[test]
fn the_child_master_reports_its_sprint_station_and_its_turn_end_goes_to_the_sprint_plan() {
    let scratch = Scratch::new("melden");
    let registry = registry_with(None);
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    let (_, master) = start_first(&registry, &scratch, &sprint, &view);
    assert_eq!(
        registry
            .project_station_of_master(&master.id)
            .expect("lesbar"),
        Some((view.id.clone(), first_station(&view).id.clone()))
    );
    assert_eq!(
        registry.station_of_session(&master.id).expect("lesbar"),
        None
    );
    let mut state = master.lock();
    state.status = SessionStatus::Running;
    let mut outbox = Outbox::default();
    state.set_status(&mut outbox, SessionStatus::Completed);
    assert_eq!(
        outbox.station_idle.as_deref(),
        Some(view.id.as_str()),
        "das Zugende geht an den Haken der Sprint-Umsetzung, der den Sprint-Master bei einer Meldung weckt"
    );
}

#[test]
fn a_handover_of_the_child_master_moves_the_binding_of_the_sprint_station() {
    let scratch = Scratch::new("uebergabe");
    let registry = registry_with(None);
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    let (project_id, master) = start_first(&registry, &scratch, &sprint, &view);
    let created = registry
        .create_implementation(&master.id, "Basis", "", &one_phase())
        .expect("Umsetzung");
    registry.add_session_for_test("neuer", &project_id, SessionStatus::Completed);
    registry
        .store_master(&created.id, Home::Project(&project_id), "neuer")
        .expect("Übergabe");
    assert_eq!(
        registry.project_station_of_master("neuer").expect("lesbar"),
        Some((view.id.clone(), first_station(&view).id.clone()))
    );
    assert_eq!(
        registry
            .project_station_of_master(&master.id)
            .expect("lesbar"),
        None
    );
    assert_eq!(master.lock().sprint_station_of, None);
    assert_eq!(
        registry
            .get("neuer")
            .expect("Session")
            .lock()
            .sprint_station_of
            .as_deref(),
        Some(view.id.as_str())
    );
    let shown = registry.implementation_view(&view.id).expect("Ansicht");
    assert_eq!(
        first_station(&shown)
            .project
            .as_ref()
            .and_then(|project| project.child_master_session_id.as_deref()),
        Some("neuer")
    );
}

#[test]
fn after_a_restart_the_child_master_knows_its_sprint_station_again() {
    let scratch = Scratch::new("neustart");
    let registry = registry_with(None);
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    let (_, master) = start_first(&registry, &scratch, &sprint, &view);
    master.lock().sprint_station_of = None;
    registry.restore_sprint_stations();
    assert_eq!(
        master.lock().sprint_station_of.as_deref(),
        Some(view.id.as_str())
    );
    assert!(
        registry.lock_countdowns().armed().is_empty(),
        "nichts ist scharf: keine Sprint-Station startet von selbst"
    );
}

#[test]
fn pausing_the_sprint_pauses_its_projects_and_keeps_their_own_priority() {
    let scratch = Scratch::new("pause");
    let registry = registry_with(None);
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    let (project_id, _) = start_first(&registry, &scratch, &sprint, &view);
    assert!(!registry.project_is_paused(&project_id));
    let paused = registry
        .store_sprint_paused(&sprint.id, true)
        .expect("pausiert");
    assert!(paused.paused);
    assert!(
        registry.project_is_paused(&project_id),
        "Vorhaben gilt als pausiert"
    );
    assert_eq!(
        registry
            .lock_projects()
            .get(&project_id)
            .expect("Vorhaben")
            .priority,
        ProjectPriority::High,
        "die eigene Priorität bleibt"
    );
    let resumed = registry
        .store_sprint_paused(&sprint.id, false)
        .expect("fortgesetzt");
    assert!(!resumed.paused);
    assert!(!registry.project_is_paused(&project_id));
}

#[test]
fn the_sprint_master_may_read_workspace_and_main_checkouts_of_each_child_project_and_not_write() {
    let scratch = Scratch::new("lesen");
    let registry = registry_with(None);
    let (sprint, sprint_master, view) = sprint_with_plan(&registry, &scratch);
    let (_, child_master) = start_first(&registry, &scratch, &sprint, &view);
    let checkout = scratch.0.join("repo");
    *child_master.repositories.write().expect("Repositories") = vec![SessionRepository {
        name: "repo".to_owned(),
        repository_path: checkout.clone(),
        base_ref: "dev".to_owned(),
        base_commit: String::new(),
        checkout: RepositoryCheckout::Main,
    }];
    registry.refresh_sprint_reads(&sprint.id);
    let dirs = sprint_master.lock().read_only_dirs.clone();
    assert_eq!(dirs, vec![child_master.workspace.clone(), checkout]);
    let rules = allowed_rules(&[], &dirs);
    assert_eq!(rules.len(), 2);
    for rule in &rules {
        assert!(
            rule.starts_with("Read(") && rule.ends_with("/**)"),
            "{rules:?}"
        );
    }
    let denials = worktrees::write_denials(&rules).expect("passt ins Budget");
    assert_eq!(
        denials.len(),
        4,
        "Edit und Write je Ordner verboten: {denials:?}"
    );
    assert!(
        child_master.lock().read_only_dirs.is_empty(),
        "nur der Sprint-Master liest fremde Vorhaben"
    );
}

#[test]
fn sprint_context_lists_repositories_groups_and_prompt_templates_for_the_sprint_master_only() {
    let scratch = Scratch::new("kontext");
    let registry = registry_with(None);
    let (sprint, sprint_master, view) = sprint_with_plan(&registry, &scratch);
    let (_, child_master) = start_first(&registry, &scratch, &sprint, &view);
    registry
        .database
        .with(|connection| {
            repository_rows::insert(
                connection,
                &RepositoryRow {
                    id: "r1".to_owned(),
                    name: "verwalter".to_owned(),
                    path: "/repos/verwalter".to_owned(),
                    added_at: 1.0,
                },
            )
        })
        .expect("Repository");
    registry
        .database
        .with(|connection| {
            template_rows::insert(
                connection,
                "t1",
                &PromptTemplateInput {
                    name: "Release".to_owned(),
                    text: "Baue {{was}}".to_owned(),
                    name_template: String::new(),
                },
            )
        })
        .expect("Vorlage");
    let context = registry.sprint_context().expect("Kontext");
    assert_eq!(
        context,
        SprintContext {
            repositories: vec![ContextRepository {
                path: "/repos/verwalter".to_owned(),
                name: "verwalter".to_owned(),
            }],
            groups: vec!["Release".to_owned()],
            prompt_templates: vec![ContextTemplate {
                id: "t1".to_owned(),
                name: "Release".to_owned(),
            }],
        }
    );
    assert!(registry.is_sprint_master(&sprint_master.id));
    assert!(!registry.is_sprint_master(&child_master.id));
}

#[test]
fn the_sprint_master_accepts_only_a_reported_sprint_station_and_then_the_next_one_is_due() {
    use crate::implementation::model::{StationState, StoredReport};
    use crate::implementation::project_station::due_projects;
    let scratch = Scratch::new("annahme");
    let registry = registry_with(None);
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    let (_, _) = start_first(&registry, &scratch, &sprint, &view);
    let b = view.phases[0].stations[1].id.clone();
    assert!(registry.begin_project_station(&b, None).expect("b"));
    let a = first_station(&view).id.clone();
    assert!(
        !registry
            .store_station_completion(&a, "fertig", &[], true)
            .expect("lesbar"),
        "ohne Meldung keine Annahme"
    );
    for station_id in [&a, &b] {
        assert!(
            registry
                .store_report(
                    station_id,
                    &StoredReport {
                        result: "Basis gemergt".to_owned(),
                        note: "PR 181".to_owned(),
                        fix_needed: false,
                        handoff_note: None,
                        handoff_replace: Vec::new(),
                    },
                )
                .expect("gemeldet")
        );
    }
    let reported = registry.implementation_view(&view.id).expect("Ansicht");
    assert_eq!(first_station(&reported).state, StationState::Reported);
    assert!(due_projects(&reported.phases, None).is_empty());
    for station_id in [&a, &b] {
        assert!(
            registry
                .store_station_completion(station_id, "Basis gemergt", &[], true)
                .expect("angenommen")
        );
    }
    let accepted = registry.implementation_view(&view.id).expect("Ansicht");
    let due: Vec<&str> = due_projects(&accepted.phases, Some(2))
        .iter()
        .map(|station| station.plan_id.as_str())
        .collect();
    assert_eq!(due, [view.phases[0].stations[2].plan_id.as_str()]);
}

#[test]
fn cancelling_the_sprint_plan_stops_no_child_master_so_running_projects_go_on() {
    let scratch = Scratch::new("abbruch");
    let registry = registry_with(None);
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    let (_, child_master) = start_first(&registry, &scratch, &sprint, &view);
    let running = registry.implementation_view(&view.id).expect("Ansicht");
    let stopped = crate::implementation::changes::sessions_to_stop(&running, |_| true);
    assert!(
        !stopped.contains(&child_master.id),
        "der Kind-Master läuft weiter: {stopped:?}"
    );
}

/// Der Kind-Master meldet die erste Station, wie `implementation_complete_station`.
fn report_first(registry: &SessionRegistry, view: &ImplementationView, result: &str) {
    let report = StoredReport {
        result: result.to_owned(),
        note: "Notiz".to_owned(),
        fix_needed: false,
        handoff_note: None,
        handoff_replace: Vec::new(),
    };
    assert!(
        registry
            .store_report(&first_station(view).id, &report)
            .expect("gemeldet")
    );
}

/// Ein Zug des Kind-Masters endet (die Zeit seiner letzten Aktivität ist die Zugmarke), und der Haken
/// am Zugende weckt vielleicht den Sprint-Master: wie `wake_master_after_turn`, ohne die Zustellung.
fn turn_ends(
    registry: &SessionRegistry,
    view: &ImplementationView,
    child_master: &Session,
    at: f64,
) -> Option<(Arc<Session>, String)> {
    {
        let mut state = child_master.lock();
        state.status = SessionStatus::Completed;
        state.last_activity_at = at;
    }
    let (event, facts) =
        turn_end_wake(registry, &view.id, &child_master.id, false).expect("lesbar")?;
    registry.wake_text(&view.id, &event, &facts)
}

#[test]
fn a_report_of_the_child_master_wakes_the_sprint_master_once_per_report_not_per_turn() {
    let scratch = Scratch::new("wecken");
    let registry = registry_with(None);
    let (sprint, sprint_master, view) = sprint_with_plan(&registry, &scratch);
    let (_, child_master) = start_first(&registry, &scratch, &sprint, &view);
    assert!(
        turn_ends(&registry, &view, &child_master, 1.0).is_none(),
        "ein Zug ohne Meldung weckt niemanden"
    );

    report_first(&registry, &view, "Vorhaben a fertig");
    let (woken, text) = turn_ends(&registry, &view, &child_master, 2.0).expect("die Meldung weckt");
    assert_eq!(woken.id, sprint_master.id, "geweckt wird der Sprint-Master");
    assert!(text.contains("Vorhaben a fertig"), "{text}");
    assert!(
        turn_ends(&registry, &view, &child_master, 3.0).is_none(),
        "ein weiterer Zug ohne neue Meldung weckt nicht"
    );
    assert!(turn_ends(&registry, &view, &child_master, 4.0).is_none());

    store_return_of(
        &registry,
        &view.id,
        &first_station(&view).id,
        "Bitte nachbessern.",
        Decider::Master,
    )
    .expect("zurückgegeben");
    report_first(&registry, &view, "Vorhaben a nachgebessert");
    let (woken, text) = turn_ends(&registry, &view, &child_master, 5.0)
        .expect("die neue Meldung weckt ein zweites Mal");
    assert_eq!(woken.id, sprint_master.id);
    assert!(text.contains("Vorhaben a nachgebessert"), "{text}");
}

#[test]
fn a_return_of_a_sprint_station_goes_to_the_child_master_as_a_message_of_the_sprint_master() {
    let scratch = Scratch::new("rueckgabe");
    let registry = registry_with(None);
    let (sprint, sprint_master, view) = sprint_with_plan(&registry, &scratch);
    let (_, child_master) = start_first(&registry, &scratch, &sprint, &view);
    report_first(&registry, &view, "Vorhaben a fertig");

    let returned = store_return_of(
        &registry,
        &view.id,
        &first_station(&view).id,
        "Bitte nachbessern.",
        Decider::Master,
    )
    .expect("zurückgegeben");
    assert_eq!(
        returned.session_id, child_master.id,
        "die Rückgabe geht an den Kind-Master"
    );
    assert_eq!(
        returned.master_session_id.as_deref(),
        Some(sprint_master.id.as_str()),
        "Absender ist der Sprint-Master"
    );
    assert!(
        returned.text.contains("Bitte nachbessern."),
        "{}",
        returned.text
    );
    assert_eq!(returned.returns, 1);
    let shown = registry.implementation_view(&view.id).expect("Ansicht");
    assert_eq!(
        first_station(&shown).report,
        None,
        "die Meldung ist gelöscht"
    );
}

#[test]
fn after_a_restart_run_pass_starts_no_due_sprint_station_of_an_implementation_that_is_not_armed() {
    let scratch = Scratch::new("durchgang");
    let registry = registry_with(None);
    let (_, _, view) = sprint_with_plan(&registry, &scratch);
    switch_on_for_start(&registry, &view.id).expect("Automatisch starten");
    let pass = |registry: &SessionRegistry| {
        let views = registry.implementation_views().expect("Umsetzungen");
        let armed = registry.lock_countdowns().armed();
        project_station::due_in_pass(registry, &views, &armed)
    };

    registry.restore_sprint_stations();
    assert_eq!(
        pass(&registry),
        Vec::new(),
        "nach dem Neustart ist nichts scharf: Der Durchgang startet keine Sprint-Station"
    );

    registry.arm_implementation(&view.id);
    let ids: Vec<String> = pass(&registry)
        .into_iter()
        .map(|(implementation_id, station_id)| {
            assert_eq!(implementation_id, view.id);
            station_id
        })
        .collect();
    assert_eq!(
        ids,
        [
            view.phases[0].stations[0].id.clone(),
            view.phases[0].stations[1].id.clone()
        ],
        "erst ein Ereignis schaltet scharf; dann startet der Durchgang die fälligen bis „Parallel max.“"
    );
}

#[test]
fn a_sprint_station_with_an_endpoint_model_starts_its_child_master_on_the_endpoint() {
    let scratch = Scratch::new("endpunkt");
    let registry = registry_with(None);
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    let station = first_station(&view);
    assert!(
        registry
            .begin_project_station(&station.id, Some(2))
            .expect("Beginn")
    );
    let loaded = settings::load(&registry.database).expect("Einstellungen");
    let choice = crate::endpoints::model::EndpointChoice {
        endpoint_id: "e1".to_owned(),
        model: "qwen3-coder".to_owned(),
    };
    let (_, master) = registry
        .create_sprint_project_in(
            &scratch.data(),
            &scratch.staging(),
            SprintProject {
                sprint_id: sprint.id.clone(),
                sprint_implementation_id: view.id.clone(),
                name: "Vorhaben a".to_owned(),
                repositories: Vec::new(),
                group_id: None,
                priority: ProjectPriority::High,
                first_message: "Sprint: „Release 0.81.0“\nAuftrag: Baue a.".to_owned(),
                model: None,
                effort: None,
                endpoint: Some(choice.clone()),
                agent_prompt: None,
            },
            &loaded,
        )
        .expect("Kind-Vorhaben");
    assert_eq!(
        registry.endpoint_of(&master.id).expect("lesbar"),
        Some(choice),
        "der Master des Kind-Vorhabens läuft auf dem Endpunkt der Sprint-Station"
    );
}

#[test]
fn the_plan_of_a_sprint_binds_its_implementation_and_the_view_carries_the_sprint() {
    let scratch = Scratch::new("b1");
    let registry = registry_with(None);
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    assert_eq!(sprint.implementation_id.as_deref(), Some(view.id.as_str()));
    assert_eq!(view.sprint_id.as_deref(), Some(sprint.id.as_str()));
}

#[test]
fn a_cancelled_sprint_never_shows_its_resting_station_as_running() {
    use crate::implementation::model::StationState;

    let scratch = Scratch::new("abgebrochen");
    let registry = registry_with(None);
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    let (_, child_master) = start_first(&registry, &scratch, &sprint, &view);
    let state_of = || {
        let shown = registry.implementation_view(&view.id).expect("Ansicht");
        (first_station(&shown).state, shown.urgency)
    };
    assert_eq!(state_of().0, StationState::Running, "vor dem Abbruch");
    registry
        .database
        .with(|connection| implementation_rows::cancel(connection, &view.id, 1.0))
        .expect("abgebrochen");

    child_master.lock().status = SessionStatus::Completed;
    let (state, urgency) = state_of();
    assert_eq!(state, StationState::Pending, "der Master ruht");
    assert_eq!(urgency, StationState::Pending, "keine neue Dringlichkeit");
    let shown = registry.implementation_view(&view.id).expect("Ansicht");
    assert_eq!(
        first_station(&shown)
            .project
            .as_ref()
            .and_then(|project| project.master_state.as_deref()),
        Some("completed"),
        "die Karte sagt wie heute „Master ruht“"
    );

    child_master.lock().status = SessionStatus::Running;
    assert_eq!(state_of().0, StationState::Running, "der Master arbeitet");
}

#[test]
fn a_waiting_child_master_shows_asking_only_when_its_question_lies_with_the_user() {
    use crate::agents::event::{Question, QuestionKind, SessionRef};
    use crate::sessions::model::QuestionRelay;

    let scratch = Scratch::new("fragt");
    let registry = registry_with(None);
    let (sprint, sprint_master, view) = sprint_with_plan(&registry, &scratch);
    let (_, child_master) = start_first(&registry, &scratch, &sprint, &view);
    let master_state = || {
        let shown = registry.implementation_view(&view.id).expect("Ansicht");
        first_station(&shown)
            .project
            .as_ref()
            .and_then(|project| project.master_state.clone())
    };
    assert_eq!(master_state().as_deref(), Some("paused"));

    child_master.lock().ask(
        &mut Outbox::default(),
        "ask-1".to_owned(),
        QuestionKind::AskUser,
        vec![Question {
            question: "Soll es auch /api/v0/models geben?".to_owned(),
            header: String::new(),
            options: Vec::new(),
            multi_select: false,
        }],
        serde_json::Value::Null,
        None,
    );
    assert_eq!(
        master_state().as_deref(),
        Some("asking"),
        "ohne Kette liegt die Frage beim Nutzer"
    );

    let relay = |holder: Option<SessionRef>| QuestionRelay {
        question_id: "ask-1".to_owned(),
        sprint: sprint.title.clone(),
        asker: "Master „Vorhaben a“".to_owned(),
        hops: Vec::new(),
        holder,
    };
    child_master.lock().question_relay = Some(relay(Some(SessionRef {
        id: sprint_master.id.clone(),
        number: sprint_master.number,
        title: "Sprint-Master".to_owned(),
    })));
    assert_eq!(
        master_state().as_deref(),
        Some("waiting"),
        "bei einem Master der Kette fragt der Master nicht den Nutzer (F4)"
    );

    child_master.lock().question_relay = Some(relay(None));
    assert_eq!(
        master_state().as_deref(),
        Some("asking"),
        "hochgereicht bis zum Nutzer"
    );
}

#[test]
fn a_child_master_reports_the_sprint_implementation_with_its_fresh_master_state() {
    use crate::agents::event::{Question, QuestionKind};

    let scratch = Scratch::new("kind-master-meldet");
    let registry = registry_with(None);
    let (sprint, sprint_master, view) = sprint_with_plan(&registry, &scratch);
    let (_, child_master) = start_first(&registry, &scratch, &sprint, &view);
    let reported = |session: &Session| {
        registry.child_master_view(&session.id).map(|shown| {
            first_station(&shown)
                .project
                .as_ref()
                .and_then(|project| project.master_state.clone())
        })
    };
    assert_eq!(reported(&child_master), Some(Some("paused".to_owned())));
    assert_eq!(reported(&sprint_master), None, "nur der Kind-Master meldet");

    child_master.lock().ask(
        &mut Outbox::default(),
        "ask-1".to_owned(),
        QuestionKind::AskUser,
        vec![Question {
            question: "Soll es auch /api/v0/models geben?".to_owned(),
            header: String::new(),
            options: Vec::new(),
            multi_select: false,
        }],
        serde_json::Value::Null,
        None,
    );
    assert_eq!(
        reported(&child_master),
        Some(Some("asking".to_owned())),
        "die gemeldete Umsetzung trägt den neuen Zustand"
    );
}

#[test]
fn a_discarded_sprint_station_reports_no_child_master_view_an_open_one_still_does() {
    let scratch = Scratch::new("kind-master-verworfen");
    let registry = registry_with(None);
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    let (_, child_master) = start_first(&registry, &scratch, &sprint, &view);
    assert!(registry.child_master_view(&child_master.id).is_some());
    let station_id = first_station(&view).id.clone();
    registry
        .database
        .with(|connection| {
            connection
                .execute(
                    "UPDATE implementation_stations SET discarded_at = 5 WHERE id = ?1",
                    [&station_id],
                )
                .map_err(|error| CommandError::Database(error.to_string()))
        })
        .expect("verworfen");
    assert!(
        registry.child_master_view(&child_master.id).is_none(),
        "keine Ereignisse mehr für eine verworfene Station (Taiga 426)"
    );
}

#[test]
fn an_accepted_sprint_station_reports_no_child_master_view_but_the_master_stays_known() {
    let scratch = Scratch::new("kind-master-fertig");
    let registry = registry_with(None);
    let (sprint, _, view) = sprint_with_plan(&registry, &scratch);
    let (_, child_master) = start_first(&registry, &scratch, &sprint, &view);
    report_first(&registry, &view, "Vorhaben a fertig");
    assert!(registry.child_master_view(&child_master.id).is_some());
    assert!(
        registry
            .store_station_completion(&first_station(&view).id, "Vorhaben a fertig", &[], true)
            .expect("angenommen")
    );
    assert!(
        registry.child_master_view(&child_master.id).is_none(),
        "keine Ereignisse mehr für eine fertige Station"
    );
    assert_eq!(
        registry
            .project_station_of_master(&child_master.id)
            .expect("lesbar"),
        Some((view.id.clone(), first_station(&view).id.clone())),
        "complete_station erkennt den fertigen Kind-Master weiter (Antwort „schon angenommen“)"
    );
}
