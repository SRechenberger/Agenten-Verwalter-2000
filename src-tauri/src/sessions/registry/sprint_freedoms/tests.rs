//! Freiheiten im Sprint (ADR 084, V-F): je Regel ein Test, über die Wege der Registry ohne `AppHandle`.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use serde_json::Value;

use super::super::session_tools::{PendingTool, Waiter};
use super::super::sprint_station::SprintProject;
use super::super::{Outbox, Session, apply_answer, with_sprint_denials};
use super::release::{Confirmed, ReleasePlan};
use super::*;
use crate::agents::event::{Effort, ModelId, QuestionKind, QuestionOption, ToolRequest};
use crate::db::Database;
use crate::implementation::CompleteOutcome;
use crate::implementation::master;
use crate::implementation::model::{
    PhaseInput, ProjectInput, StationInput, StationState, StoredReport,
};
use crate::implementation::start::switch_on_for_start;
use crate::projects::model::ProjectPriority;
use crate::remote::RemoteControl;
use crate::sessions::model::{ReleaseForwardedBy, ReleaseHolder, SessionStatus};
use crate::settings;
use crate::sprints::model::{HandStations, SprintInput};
use crate::worktrees;

pub(in crate::sessions::registry) struct Scratch(PathBuf);

impl Scratch {
    pub(in crate::sessions::registry) fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "verwalter-sprint-freedoms-{name}-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).expect("Ordner anlegen");
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Ein Sprint mit Master und Plan aus drei Sprint-Stationen (a und b parallel, c danach), a und b gestartet
/// mit Kind-Vorhaben samt Master, dazu ein Vorhaben außerhalb mit einer Session.
pub(in crate::sessions::registry) struct World {
    pub registry: SessionRegistry,
    pub sprint: Sprint,
    pub sprint_master: Arc<Session>,
    pub plan: ImplementationView,
    pub child_a: Arc<Session>,
    pub child_b: Arc<Session>,
    pub project_a: String,
    pub _scratch: Scratch,
}

pub(in crate::sessions::registry) fn world(name: &str) -> World {
    let scratch = Scratch::new(name);
    let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
    let registry = SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()));
    let loaded = settings::load(&registry.database).expect("Einstellungen");
    let data = scratch.0.join("daten");
    let staging = scratch.0.join("zwischen");
    let (sprint, sprint_master) = registry
        .create_sprint_with_master(
            &data,
            &staging,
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
            group: None,
            priority: None,
        }),
        ..StationInput::default()
    };
    let plan = registry
        .create_implementation(
            &sprint_master.id,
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
    let mut children: Vec<(String, Arc<Session>)> = Vec::new();
    for (index, letter) in ["a", "b"].into_iter().enumerate() {
        let station = &plan.phases[0].stations[index];
        assert!(
            registry
                .begin_project_station(&station.id, Some(2))
                .expect("Beginn")
        );
        let (project_id, master) = registry
            .create_sprint_project_in(
                &data,
                &staging,
                SprintProject {
                    sprint_id: sprint.id.clone(),
                    sprint_implementation_id: plan.id.clone(),
                    name: format!("Vorhaben {letter}"),
                    repositories: Vec::new(),
                    group_id: None,
                    priority: ProjectPriority::Normal,
                    first_message: "Auftrag".to_owned(),
                    model: Some(ModelId::Sonnet),
                    endpoint: None,
                    effort: None,
                    agent_prompt: None,
                },
                &loaded,
            )
            .expect("Kind-Vorhaben");
        registry
            .bind_project_station(&station.id, &project_id, &master.id)
            .expect("gebunden");
        children.push((project_id, master));
    }
    start_sprint(&registry, &sprint.id);
    registry.add_project_for_test("aussen", "Außerhalb");
    registry.add_session_for_test("fremd", "aussen", SessionStatus::Completed);
    let sprint = registry
        .sprint(&sprint.id)
        .expect("lesbar")
        .expect("Sprint");
    let (project_b, child_b) = children.pop().expect("b");
    let (project_a, child_a) = children.pop().expect("a");
    let _ = project_b;
    World {
        registry,
        sprint,
        sprint_master,
        plan,
        child_a,
        child_b,
        project_a,
        _scratch: scratch,
    }
}

/// Wie der Start der ersten Sprint-Station (`mark_sprint_started`).
fn start_sprint(registry: &SessionRegistry, sprint_id: &str) {
    registry
        .database
        .with(|connection| sprint_rows::mark_started(connection, sprint_id))
        .expect("gestartet");
}

fn finish(world: &World) {
    world
        .registry
        .database
        .with(|connection| {
            sprint_rows::mark_finished(connection, &world.sprint.id, "2026-12-01T00:00:00Z")
        })
        .expect("fertig");
}

fn cancel(world: &World) {
    world
        .registry
        .database
        .with(|connection| {
            sprint_rows::mark_cancelled(connection, &world.sprint.id, "2026-12-01T00:00:00Z")
        })
        .expect("abgebrochen");
}

fn one_agent_station() -> Vec<PhaseInput> {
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

fn question() -> Question {
    Question {
        question: "Soll der Ersatz-Server auch /api/v0/models beantworten?".to_owned(),
        header: String::new(),
        options: vec![
            QuestionOption {
                label: "Ja".to_owned(),
                hint: String::new(),
            },
            QuestionOption {
                label: "Nein".to_owned(),
                hint: String::new(),
            },
        ],
        multi_select: false,
    }
}

/// Die Session fragt, wie `verwalter_notify_user` mit `questions`; die Antwort kommt über `answers`.
fn ask(session: &Session, kind: QuestionKind, request_id: &str) -> mpsc::Receiver<QuestionAnswer> {
    let (reply, answers) = mpsc::channel::<QuestionAnswer>();
    session.lock().ask(
        &mut Outbox::default(),
        request_id.to_owned(),
        kind,
        vec![question()],
        Value::Null,
        Some(PendingTool {
            reply: Waiter::Answer(reply),
            call_id: format!("call-{request_id}"),
            request: ToolRequest::AskUser,
            chain_limited: false,
        }),
    );
    answers
}

/// Eine Station im Kind-Vorhaben a: Umsetzung des Kind-Masters mit einer Agent-Station und ihrer Session.
fn station_in_child(world: &World) -> Arc<Session> {
    let view = world
        .registry
        .create_implementation(&world.child_a.id, "Basis", "", &one_agent_station())
        .expect("Umsetzung des Kind-Masters");
    world.registry.add_station_session_for_test(
        "station-a",
        &world.project_a,
        &view.id,
        SessionStatus::Running,
    );
    // Gespeichert und gebunden wie beim Start der Station.
    let station = world.registry.get("station-a").expect("Station");
    let row = super::super::row_of(&station, &station.lock());
    world
        .registry
        .database
        .with(|connection| {
            crate::db::sessions::upsert(connection, &row)?;
            connection.execute(
                "UPDATE implementation_stations SET session_id = 'station-a', started_at = 1.0 \
                 WHERE id = ?1",
                [&view.phases[0].stations[0].id],
            )?;
            Ok(())
        })
        .expect("gebunden");
    world.registry.get("station-a").expect("Station")
}

/// Was `tool_answer_question` nach der Prüfung tut, ohne `AppHandle`: die Antwort an die fragende Session.
fn answer_as(world: &World, caller: &str, question_id: &str, choice: &str) {
    let (asker, count) = world
        .registry
        .held_question(caller, question_id)
        .expect("die Frage liegt beim Aufrufer");
    assert_eq!(count, 1);
    apply_answer(
        &mut asker.lock(),
        &mut Outbox::default(),
        question_id,
        &QuestionAnswer::Options {
            answers: vec![choice.to_owned()],
        },
        None,
    )
    .expect("beantwortet");
}

fn assert_answered(answers: &mpsc::Receiver<QuestionAnswer>, choice: &str) {
    match answers.try_recv() {
        Ok(QuestionAnswer::Options { answers }) => assert_eq!(answers, [choice]),
        other => panic!("keine Antwort an der fragenden Session: {other:?}"),
    }
}

#[test]
fn sprint_masters_are_the_sprint_master_and_the_child_masters_of_started_stations_while_it_runs() {
    let world = world("menge");
    let masters = world.registry.sprint_masters(&world.sprint.id);
    let expected: HashSet<String> = [
        world.sprint_master.id.clone(),
        world.child_a.id.clone(),
        world.child_b.id.clone(),
    ]
    .into_iter()
    .collect();
    assert_eq!(masters, expected);
    finish(&world);
    assert!(
        world.registry.sprint_masters(&world.sprint.id).is_empty(),
        "nach dem Ende gilt keine Freiheit mehr"
    );
}

#[test]
fn f1_the_implementation_of_a_child_master_starts_without_play_only_while_the_sprint_runs() {
    let world = world("f1");
    let registry = &world.registry;
    assert!(registry.frees_own_plan(&world.child_a.id));
    let view = registry
        .create_implementation(&world.child_a.id, "Basis", "", &one_agent_station())
        .expect("angelegt");
    let waits = |registry: &SessionRegistry| {
        registry
            .waiters(crate::implementation::now_ms())
            .iter()
            .any(|waiter| waiter.entry.implementation_id.as_deref() == Some(view.id.as_str()))
    };
    assert!(!waits(registry), "angelegt wartet sie wie heute auf ▶");
    // Was `implementation_create` im laufenden Sprint danach tut, `start_implementation` ohne Oberfläche:
    // Automatik an, scharf, die bereiten Stationen in die Warteschlange.
    switch_on_for_start(registry, &view.id).expect("gestartet");
    registry.arm_implementation(&view.id);
    assert!(waits(registry), "ihre Station wartet auf einen Platz");

    assert!(
        !registry.frees_own_plan(&world.sprint_master.id),
        "den Plan des Sprints startet der Nutzer"
    );
    assert!(
        !registry.frees_own_plan("fremd"),
        "außerhalb eines Sprints wie heute"
    );
    finish(&world);
    assert!(
        !registry.frees_own_plan(&world.child_a.id),
        "nach dem Ende des Sprints wie heute"
    );
}

#[test]
fn f1_a_sprint_that_has_not_started_or_is_cancelled_frees_nothing() {
    let world = world("f1-abbruch");
    cancel(&world);
    assert!(!world.registry.frees_own_plan(&world.child_a.id));
    assert!(world.registry.sprint_masters(&world.sprint.id).is_empty());
}

#[test]
fn f2_an_edit_of_the_child_master_on_its_own_implementation_applies_at_once() {
    let world = world("f2");
    let registry = &world.registry;
    let own = registry
        .create_implementation(&world.child_a.id, "Basis", "", &one_agent_station())
        .expect("angelegt");
    assert!(registry.applies_edit_at_once(&world.child_a.id, &own));
    assert!(
        !registry.applies_edit_at_once(&world.child_b.id, &own),
        "nur an der eigenen Umsetzung"
    );
    finish(&world);
    assert!(
        !registry.applies_edit_at_once(&world.child_a.id, &own),
        "nach dem Ende wieder Vorschlag"
    );
}

#[test]
fn f5_an_edit_of_the_sprint_plan_stays_a_proposal_for_the_user() {
    let world = world("f5-plan");
    assert!(
        !world
            .registry
            .applies_edit_at_once(&world.sprint_master.id, &world.plan),
        "Änderungen am Sprint-Plan übernimmt der Nutzer (E6)"
    );
}

#[test]
fn f3_masters_of_the_same_running_sprint_reach_each_other_and_a_session_outside_does_not() {
    let world = world("f3");
    let registry = &world.registry;
    let (sprint, a, b) = (
        world.sprint_master.id.as_str(),
        world.child_a.id.as_str(),
        world.child_b.id.as_str(),
    );
    for (sender, recipient) in [(sprint, a), (a, sprint), (a, b), (b, a)] {
        assert!(
            registry.in_same_running_sprint(sender, recipient),
            "{sender} → {recipient}"
        );
    }
    for (sender, recipient) in [(a, "fremd"), ("fremd", a), (sprint, "fremd")] {
        assert!(
            !registry.in_same_running_sprint(sender, recipient),
            "{sender} → {recipient}: außerhalb mit Kasten"
        );
    }
    cancel(&world);
    assert!(!registry.in_same_running_sprint(sprint, a));
}

#[test]
fn f4_a_question_goes_station_child_master_sprint_master_user_with_the_chain_on_the_card() {
    let world = world("f4-kette");
    let registry = &world.registry;
    let station = station_in_child(&world);
    let answers = ask(&station, QuestionKind::AskUser, "ask-1");

    let (holder, message) = registry
        .begin_relay(&station, "ask-1")
        .expect("reicht hoch");
    assert_eq!(holder, world.child_a.id, "zuerst der Kind-Master");
    assert!(message.contains("Frage-ID: ask-1"), "{message}");
    assert!(message.contains("an den Sprint-Master weiter"), "{message}");
    assert!(
        station.lock().is_held_by_master("ask-1"),
        "keine Karte beim Nutzer"
    );
    assert_eq!(
        registry
            .held_question(&world.sprint_master.id, "ask-1")
            .err()
            .as_deref(),
        Some(NOT_HELD),
        "nur der Master, bei dem sie liegt"
    );

    let (_, next) = registry
        .forward_relay(
            &world.child_a.id,
            "ask-1",
            Some("Betrifft den Umfang.".to_owned()),
        )
        .expect("weitergereicht");
    let (next_id, message) = next.expect("an den Sprint-Master");
    assert_eq!(next_id, world.sprint_master.id);
    assert!(message.contains("„Betrifft den Umfang.“"), "{message}");
    assert!(message.contains("an den Nutzer weiter"), "{message}");

    let (_, next) = registry
        .forward_relay(
            &world.sprint_master.id,
            "ask-1",
            Some("Empfehlung: Ja.".to_owned()),
        )
        .expect("weitergereicht");
    assert!(next.is_none(), "jetzt beim Nutzer");
    {
        let state = station.lock();
        assert!(!state.is_held_by_master("ask-1"), "die Karte erscheint");
        let relay = state.open_relay().expect("Kette").clone();
        assert_eq!(relay.holder, None);
        let labels: Vec<&str> = relay.hops.iter().map(|hop| hop.label.as_str()).collect();
        assert_eq!(labels, ["Master „Vorhaben a“", "Sprint-Master"]);
        let notes: Vec<Option<&str>> = relay.hops.iter().map(|hop| hop.note.as_deref()).collect();
        assert_eq!(
            notes,
            [Some("Betrifft den Umfang."), Some("Empfehlung: Ja.")]
        );
        assert!(relay.asker.starts_with("Station "), "{}", relay.asker);
        assert_eq!(
            state.relay_title("ask-1", "Frage?").as_deref(),
            Some("Frage aus Sprint „Release 0.81.0“: Frage?")
        );
    }
    // Beim Nutzer antwortet er selbst, wie heute.
    apply_answer(
        &mut station.lock(),
        &mut Outbox::default(),
        "ask-1",
        &QuestionAnswer::Options {
            answers: vec!["Ja".to_owned()],
        },
        None,
    )
    .expect("der Nutzer antwortet");
    assert_answered(&answers, "Ja");
    assert_eq!(
        registry
            .lock_sprint_user_questions()
            .get(&world.sprint.id)
            .copied(),
        Some(1),
        "zählt für „Sprint fertig“"
    );
}

#[test]
fn f4_the_answer_of_the_child_master_reaches_the_asking_station() {
    let world = world("f4-kind");
    let station = station_in_child(&world);
    let answers = ask(&station, QuestionKind::AskUser, "ask-2");
    world.registry.begin_relay(&station, "ask-2").expect("hoch");
    answer_as(&world, &world.child_a.id, "ask-2", "Nein");
    assert_answered(&answers, "Nein");
    assert!(
        world
            .registry
            .held_question(&world.child_a.id, "ask-2")
            .is_err(),
        "beantwortet ist sie nicht mehr offen"
    );
}

#[test]
fn f4_the_answer_of_the_sprint_master_reaches_the_asking_station() {
    let world = world("f4-sprint");
    let station = station_in_child(&world);
    let answers = ask(&station, QuestionKind::AskUser, "ask-3");
    world.registry.begin_relay(&station, "ask-3").expect("hoch");
    world
        .registry
        .forward_relay(&world.child_a.id, "ask-3", None)
        .expect("weiter");
    answer_as(&world, &world.sprint_master.id, "ask-3", "Ja");
    assert_answered(&answers, "Ja");
}

#[test]
fn f4_a_question_of_the_child_master_itself_goes_to_the_sprint_master() {
    let world = world("f4-selbst");
    let _answers = ask(&world.child_a, QuestionKind::AskUser, "ask-4");
    let (holder, message) = world
        .registry
        .begin_relay(&world.child_a, "ask-4")
        .expect("hoch");
    assert_eq!(holder, world.sprint_master.id);
    assert!(message.contains("Master „Vorhaben a“ fragt"), "{message}");
    assert!(message.contains("an den Nutzer weiter"), "{message}");
}

#[test]
fn f4_a_question_of_the_sprint_master_and_one_outside_the_sprint_go_to_the_user() {
    let world = world("f4-nutzer");
    let _sprint = ask(&world.sprint_master, QuestionKind::AskUser, "ask-5");
    assert!(
        world
            .registry
            .begin_relay(&world.sprint_master, "ask-5")
            .is_none()
    );
    let outside = world.registry.get("fremd").expect("außerhalb");
    let _outside = ask(&outside, QuestionKind::AskUser, "ask-6");
    assert!(world.registry.begin_relay(&outside, "ask-6").is_none());
}

#[test]
fn f4_a_question_stays_with_the_user_when_the_next_master_takes_no_message() {
    let world = world("f4-unerreichbar");
    let station = station_in_child(&world);
    let _answers = ask(&station, QuestionKind::AskUser, "ask-8");
    world.child_a.lock().status = SessionStatus::Error;
    assert!(
        world.registry.begin_relay(&station, "ask-8").is_none(),
        "der Kind-Master im Fehler hält keine Frage"
    );
    assert!(
        !station.lock().is_held_by_master("ask-8"),
        "die Karte bleibt"
    );

    world.child_a.lock().status = SessionStatus::Completed;
    world.registry.begin_relay(&station, "ask-8").expect("hoch");
    world.sprint_master.lock().status = SessionStatus::Cancelled;
    let (_, next) = world
        .registry
        .forward_relay(&world.child_a.id, "ask-8", None)
        .expect("weitergereicht");
    assert!(next.is_none(), "nicht an den abgebrochenen Sprint-Master");
    let state = station.lock();
    assert!(!state.is_held_by_master("ask-8"), "die Karte erscheint");
    assert_eq!(state.open_relay().expect("Kette").holder, None);
}

#[test]
fn f4_forwarding_master_hears_unreachable_only_when_the_sprint_master_takes_no_message() {
    let world = world("f4-antworttext");
    assert_eq!(
        world.registry.reply_at_user(&world.child_a.id),
        SPRINT_MASTER_UNREACHABLE,
        "der Kind-Master reichte an einen Sprint-Master, der nichts annimmt"
    );
    assert_eq!(
        world.registry.reply_at_user(&world.sprint_master.id),
        TO_USER,
        "der Sprint-Master reicht an den Nutzer wie vorgesehen"
    );
    finish(&world);
    assert_eq!(
        world.registry.reply_at_user(&world.child_a.id),
        TO_USER,
        "nach dem Ende des Sprints wie vorgesehen"
    );
}

#[test]
fn f5_a_permission_question_of_a_sprint_station_never_goes_to_a_master() {
    let world = world("f5-recht");
    let station = station_in_child(&world);
    let _answers = ask(&station, QuestionKind::Permission, "perm-1");
    assert!(world.registry.begin_relay(&station, "perm-1").is_none());
    assert!(!station.lock().is_held_by_master("perm-1"));
    let _own = ask(&world.child_a, QuestionKind::Permission, "perm-2");
    assert!(
        world
            .registry
            .begin_relay(&world.child_a, "perm-2")
            .is_none()
    );
}

#[test]
fn f5_sessions_in_projects_of_a_running_sprint_get_git_push_and_gh_pr_merge_as_denied_tools() {
    use crate::agents::claude::process::{SpawnOptions, common_args};
    use crate::agents::event::Mode;
    let world = world("f5-push");
    let rules = with_sprint_denials(&world.child_a, Vec::new());
    let mut command = crate::processes::command("claude");
    common_args(
        &mut command,
        &SpawnOptions {
            exe: PathBuf::from("claude"),
            leading_args: Vec::new(),
            cwd: PathBuf::from("workspace"),
            session_id: "s".to_owned(),
            resume: false,
            model: ModelId::Sonnet,
            codex_model: None,
            effort: Effort::High,
            mode: Mode::Auto,
            add_dirs: Vec::new(),
            allowed_rules: rules,
            local: None,
            rules_file: crate::agents::claude::process::test_rules_file(),
            scratchpad: None,
            artifacts: None,
            artifact_folders: Vec::new(),
            chrome: false,
            codex_exe: None,
            verwalter_mcp: None,
            agent_prompt: None,
        },
        "auto",
    )
    .expect("passt ins Budget");
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let denied = crate::agents::claude::process::rules_in_settings(&args, "deny");
    for tool in worktrees::SPRINT_DENIED_TOOLS {
        assert!(denied.iter().any(|rule| rule == tool), "{tool}: {denied:?}");
    }
    assert!(
        !args.iter().any(|arg| arg.starts_with('!')),
        "kein Kennzeichen erreicht die Kommandozeile: {args:?}"
    );
    assert!(
        !args.iter().any(|arg| arg == "--allowedTools"),
        "ein Verbot ist keine Freigabe: {args:?}"
    );
    let allowed = crate::agents::claude::process::rules_in_settings(&args, "allow");
    assert!(
        !allowed.iter().any(|rule| rule.starts_with('!')),
        "kein Kennzeichen erreicht die Regeldatei: {allowed:?}"
    );
    for tool in worktrees::SPRINT_DENIED_TOOLS {
        assert!(
            !allowed.iter().any(|rule| rule == tool),
            "ein Verbot ist keine Freigabe: {tool}: {allowed:?}"
        );
    }
    assert!(
        !denied.iter().any(|rule| rule.starts_with('!')),
        "kein Kennzeichen steht in deny: {denied:?}"
    );

    let outside = world.registry.get("fremd").expect("außerhalb");
    assert!(
        with_sprint_denials(&outside, Vec::new()).is_empty(),
        "außerhalb wie heute"
    );
    assert!(
        with_sprint_denials(&world.sprint_master, Vec::new()).is_empty(),
        "der Sprint-Master hat kein Vorhaben und keine Repositories"
    );
    finish(&world);
    assert!(
        with_sprint_denials(&world.child_a, Vec::new()).is_empty(),
        "nach dem Ende des Sprints wie heute"
    );
}

#[test]
fn f5_git_push_with_a_folder_is_denied_bare_and_with_arguments() {
    // So pushen unsere Sessions (nie `cd`). Eine Regel auf `:*` ist in Claude Code ein Präfix, ein `*`
    // davor gilt darin wörtlich; darum je eine Regel ohne `:*`, nackt und mit Argumenten.
    let rules = with_sprint_denials(&world("f5-push-c").child_a, Vec::new());
    for tool in ["Bash(git -C * push)", "Bash(git -C * push *)"] {
        assert!(
            worktrees::tool_denials(&rules)
                .iter()
                .any(|rule| rule == tool),
            "{tool}: {rules:?}"
        );
    }
    assert!(
        !worktrees::SPRINT_DENIED_TOOLS
            .iter()
            .any(|tool| tool.contains("* push:*")),
        "eine Regel auf `:*` ist ein Präfix, ein `*` davor gilt darin wörtlich"
    );
}

#[test]
fn f5_a_command_station_in_a_project_of_a_running_sprint_never_starts_by_itself() {
    let world = world("f5-befehl");
    let own = world
        .registry
        .create_implementation(&world.child_a.id, "Basis", "", &one_agent_station())
        .expect("angelegt");
    assert!(world.registry.holds_commands(&own));
    assert!(
        !world.registry.holds_commands(&world.plan),
        "der Plan des Sprints hat keine Befehls-Stationen"
    );
    finish(&world);
    assert!(
        !world.registry.holds_commands(&own),
        "nach dem Ende wie heute"
    );
}

#[test]
fn f6_after_the_last_acceptance_exactly_one_sprint_finished_with_the_numbers() {
    let world = world("f6");
    let registry = &world.registry;
    let c = world.plan.phases[0].stations[2].id.clone();
    assert!(registry.begin_project_station(&c, None).expect("c"));
    for station in &world.plan.phases[0].stations {
        assert!(
            registry
                .store_report(
                    &station.id,
                    &StoredReport {
                        result: "fertig".to_owned(),
                        note: String::new(),
                        fix_needed: false,
                        handoff_note: None,
                        handoff_replace: Vec::new(),
                    },
                )
                .expect("gemeldet")
        );
        assert!(
            registry
                .store_station_completion(&station.id, "fertig", &[], true)
                .expect("angenommen")
        );
    }
    *registry
        .lock_sprint_user_questions()
        .entry(world.sprint.id.clone())
        .or_insert(0) += 2;
    let done = registry
        .implementation_view(&world.plan.id)
        .expect("Ansicht");
    assert_eq!(done.stations_done, done.stations_total);
    let (master, message) = registry.sprint_finished(&done).expect("Sprint fertig");
    assert_eq!(master, world.sprint_master.id);
    for part in [
        "Der Sprint „Release 0.81.0“ ist fertig",
        "Sprint-Ziel: 0.81.0 ausliefern",
        "sprint-auswertung.html",
        "Vorhaben „Vorhaben a“: Dauer",
        "Rückgaben 0",
        "Rückfragen, die bis zum Nutzer kamen: 2.",
    ] {
        assert!(message.contains(part), "{part} fehlt in {message}");
    }
    assert!(
        registry.sprint_finished(&done).is_none(),
        "genau ein Weckruf, auch über einen zweiten Weg"
    );
    let sprint = registry
        .sprint(&world.sprint.id)
        .expect("lesbar")
        .expect("Sprint");
    assert!(sprint.finished_at.is_some(), "der Sprint ist fertig");
    assert!(registry.sprint_masters(&sprint.id).is_empty());
}

#[test]
fn f6_the_end_of_an_implementation_of_a_project_wakes_no_sprint_master() {
    let world = world("f6-vorhaben");
    let own = world
        .registry
        .create_implementation(&world.child_a.id, "Basis", "", &one_agent_station())
        .expect("angelegt");
    assert!(world.registry.sprint_finished(&own).is_none());
}

// Handstationen im Sprint (Taiga 436): ein Master gibt frei, der Sprint-Master bestätigt oder gibt weiter.

fn set_setting(registry: &SessionRegistry, sprint_id: &str, setting: HandStations) {
    let mut sprint = registry.sprint(sprint_id).expect("lesbar").expect("Sprint");
    sprint.hand_stations = setting;
    registry
        .database
        .with(|connection| sprint_rows::update_fields(connection, &sprint))
        .expect("Einstellung gespeichert");
}

/// Eine Umsetzung mit einer Station „durch dich“ (`you`) oder einer Befehls-Station (`command`).
fn hand_station(by: &str) -> Vec<PhaseInput> {
    vec![PhaseInput {
        key: "H".to_owned(),
        title: "Hand".to_owned(),
        description: None,
        wave: None,
        stations: vec![StationInput {
            stage: "Merge".to_owned(),
            by: Some(by.to_owned()),
            brief: (by == "you").then(|| "Teste die Karte in der App.".to_owned()),
            command: (by == "command").then(|| vec!["gh pr merge 12 --squash".to_owned()]),
            ..StationInput::default()
        }],
    }]
}

/// Die Umsetzung des Kind-Masters a mit einer Hand-Station und die `id` der Station.
fn child_hand_station(world: &World, by: &str) -> (ImplementationView, String) {
    let view = world
        .registry
        .create_implementation(&world.child_a.id, "Basis", "", &hand_station(by))
        .expect("Umsetzung des Kind-Masters");
    let station_id = view.phases[0].stations[0].id.clone();
    (view, station_id)
}

/// Ein zweiter, laufender Sprint mit eigenem Master.
fn second_sprint(world: &World, title: &str) -> (Sprint, Arc<Session>) {
    let loaded = settings::load(&world.registry.database).expect("Einstellungen");
    let (sprint, master) = world
        .registry
        .create_sprint_with_master(
            &world._scratch.0.join("daten-2"),
            &world._scratch.0.join("zwischen-2"),
            SprintInput {
                title: title.to_owned(),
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
        .expect("zweiter Sprint");
    start_sprint(&world.registry, &sprint.id);
    (sprint, master)
}

/// Ein Vorhaben außerhalb des Sprints mit Zeile in der Datenbank; `fremd` ist seine Session.
fn outside_project(world: &World) {
    use crate::db::projects::{self as project_rows, ProjectRow};
    world
        .registry
        .database
        .with(|connection| {
            project_rows::insert(
                connection,
                &ProjectRow {
                    id: "aussen".to_owned(),
                    name: "Außerhalb".to_owned(),
                    created_at: 1.0,
                    tldr: None,
                    tldr_at: None,
                    tldr_sources: None,
                    name_auto: false,
                    self_release: crate::session_tools::model::SelfRelease::OFF,
                    group_id: None,
                    priority: ProjectPriority::Normal,
                    position: 0,
                },
            )
        })
        .expect("Vorhaben außerhalb");
}

fn release(world: &World, by: &str) -> (ReleasePlan, String) {
    let (view, station_id) = child_hand_station(world, by);
    let plan = world
        .registry
        .begin_release(&world.child_a.id, &view.id, &station_id)
        .expect("freigegeben");
    (plan, station_id)
}

#[test]
fn h1_a_child_master_releases_a_station_by_you_in_a_running_sprint() {
    let world = world("h1-durch-dich");
    let (view, station_id) = child_hand_station(&world, "you");
    let plan = world
        .registry
        .begin_release(&world.child_a.id, &view.id, &station_id)
        .expect("im laufenden Sprint freigegeben");
    assert!(plan.reply.starts_with("Freigegeben: "), "{}", plan.reply);
    let station = &world
        .registry
        .implementation_view(&view.id)
        .expect("Ansicht")
        .phases[0]
        .stations[0];
    assert!(station.released, "die Marke steht");
    assert!(world.registry.release_relay_of(&station_id).is_some());
    finish(&world);
    let (view, station_id) = {
        let other = world
            .registry
            .create_implementation(&world.child_b.id, "Basis b", "", &hand_station("you"))
            .expect("Umsetzung b");
        let id = other.phases[0].stations[0].id.clone();
        (other, id)
    };
    let after = world
        .registry
        .begin_release(&world.child_b.id, &view.id, &station_id)
        .expect("nach dem Ende des Sprints wie vorher");
    assert!(world.registry.release_relay_of(&station_id).is_none());
    assert!(after.message.is_none());
}

#[test]
fn h1_a_child_master_releases_a_waiting_command_station_in_a_running_sprint() {
    let world = world("h1-befehl");
    let (view, station_id) = child_hand_station(&world, "command");
    assert_eq!(view.phases[0].stations[0].state, StationState::Ready);
    world
        .registry
        .begin_release(&world.child_a.id, &view.id, &station_id)
        .expect("Befehls-Station freigegeben");
    let released = world
        .registry
        .implementation_view(&view.id)
        .expect("Ansicht");
    assert!(
        released.phases[0].stations[0].released,
        "released_at auch bei kind=command"
    );
    assert!(
        world.registry.holds_commands(&released),
        "die Freigabe startet nichts: Der Halt bleibt"
    );
}

#[test]
fn h2_the_release_reaches_the_sprint_master_with_project_station_and_release_id() {
    for setting in [HandStations::Confirm, HandStations::Forward] {
        for by in ["you", "command"] {
            let world = world("h2-nachricht");
            set_setting(&world.registry, &world.sprint.id, setting);
            let (plan, station_id) = release(&world, by);
            let (master_id, message) = plan.message.expect("Nachricht an den Sprint-Master");
            assert_eq!(master_id, world.sprint_master.id);
            for part in [
                "Meldung des Verwalters",
                "Sprint „Release 0.81.0“",
                "Vorhaben „Vorhaben a“",
                "Umsetzung „Basis“",
                "Merge",
                &format!("Freigabe-ID: {station_id}"),
            ] {
                assert!(message.contains(part), "{part} fehlt in {message}");
            }
            let tool = format!("mcp__verwalter__{}", freedoms::CONFIRM_STATION);
            assert_eq!(
                message.contains(&tool),
                setting == HandStations::Confirm,
                "{setting:?} {by}: {message}"
            );
        }
    }
}

#[test]
fn h3_forward_leaves_the_station_with_the_user_who_completes_or_starts_it_as_today() {
    use crate::dashboard::{self, model::DashboardTaskKind};
    for (by, kind) in [
        ("you", DashboardTaskKind::ByYou),
        ("command", DashboardTaskKind::Ready),
    ] {
        let world = world("h3-weitergeben");
        let (view, station_id) = child_hand_station(&world, by);
        let before = dashboard::build(
            &world.registry.dashboard_snapshot().expect("Snapshot"),
            1e12,
        );
        let cards_before = before
            .tasks
            .iter()
            .filter(|task| task.station_id.as_deref() == Some(station_id.as_str()))
            .count();
        assert_eq!(cards_before, usize::from(by == "you"), "{by}: vorher");
        world
            .registry
            .begin_release(&world.child_a.id, &view.id, &station_id)
            .expect("freigegeben");
        let after = dashboard::build(
            &world.registry.dashboard_snapshot().expect("Snapshot"),
            1e12,
        );
        let card = after
            .tasks
            .iter()
            .find(|task| task.station_id.as_deref() == Some(station_id.as_str()))
            .unwrap_or_else(|| panic!("{by}: Karte fehlt"));
        assert_eq!(card.kind, kind, "{by}");
        assert!(card.released, "{by}");
        let relay = card.release_relay.as_ref().expect("releaseRelay");
        assert_eq!(relay.holder, ReleaseHolder::User);
        assert_eq!(relay.forwarded_by, Some(ReleaseForwardedBy::Setting));
    }
}

#[test]
fn h3_a_command_card_waits_while_the_sprint_master_holds_it() {
    use crate::dashboard::{self, model::DashboardTaskKind};
    let world = world("h3-befehl-karte");
    set_setting(&world.registry, &world.sprint.id, HandStations::Confirm);
    let (plan, station_id) = release(&world, "command");
    assert!(plan.message.is_some());
    let cards = |world: &World| {
        dashboard::build(
            &world.registry.dashboard_snapshot().expect("Snapshot"),
            1e12,
        )
        .tasks
        .into_iter()
        .filter(|task| task.station_id.as_deref() == Some(station_id.as_str()))
        .collect::<Vec<_>>()
    };
    assert!(
        cards(&world).is_empty(),
        "beim Sprint-Master noch keine Karte"
    );
    world
        .registry
        .confirm_release(
            &world.sprint_master.id,
            &station_id,
            "forward",
            Some("Prüfe den Merge selbst.".to_owned()),
        )
        .expect("weitergegeben");
    let [card] = &cards(&world)[..] else {
        panic!("Erwartet: eine Karte");
    };
    assert_eq!(card.kind, DashboardTaskKind::Ready);
    let relay = card.release_relay.as_ref().expect("releaseRelay");
    assert_eq!(relay.forwarded_by, Some(ReleaseForwardedBy::SprintMaster));
    assert_eq!(relay.note.as_deref(), Some("Prüfe den Merge selbst."));
}

#[test]
fn h4_confirm_completes_the_station_by_you_and_starts_the_command_station_without_a_click() {
    for (by, completes) in [("you", true), ("command", false)] {
        let world = world("h4-bestaetigen");
        set_setting(&world.registry, &world.sprint.id, HandStations::Confirm);
        let (plan, station_id) = release(&world, by);
        assert!(plan.reply.contains("Sprint-Master"), "{}", plan.reply);
        let confirmed = world
            .registry
            .confirm_release(&world.sprint_master.id, &station_id, "confirm", None)
            .expect("bestätigt");
        match confirmed {
            Confirmed::Complete { station_id: id, .. } => assert!(completes && id == station_id),
            Confirmed::Start { station_id: id, .. } => assert!(!completes && id == station_id),
            other @ Confirmed::Forwarded { .. } => panic!("{other:?}"),
        }
        assert_eq!(
            world
                .registry
                .confirm_release(&world.sprint_master.id, &station_id, "confirm", None),
            Err(freedoms::no_open_release(&station_id)),
            "die Freigabe ist danach zu"
        );
        assert!(world.registry.release_relay_of(&station_id).is_none());
    }
}

#[test]
fn h5_without_a_release_the_sprint_master_confirms_nothing() {
    let world = world("h5-ohne-freigabe");
    let (_, station_id) = child_hand_station(&world, "you");
    for id in [station_id.as_str(), "gibt-es-nicht"] {
        assert_eq!(
            world
                .registry
                .confirm_release(&world.sprint_master.id, id, "confirm", None),
            Err(freedoms::no_open_release(id))
        );
    }
}

#[test]
fn h5_a_session_outside_the_sprint_and_the_master_of_another_sprint_confirm_nothing() {
    let world = world("h5-fremde");
    set_setting(&world.registry, &world.sprint.id, HandStations::Confirm);
    let (_, station_id) = release(&world, "you");
    let (other, other_master) = second_sprint(&world, "Anderer Sprint");
    set_setting(&world.registry, &other.id, HandStations::Confirm);
    for caller in [
        "fremd",
        &other_master.id,
        &world.child_a.id,
        &world.child_b.id,
    ] {
        assert_eq!(
            world
                .registry
                .confirm_release(caller, &station_id, "confirm", None),
            Err(freedoms::no_open_release(&station_id)),
            "{caller}"
        );
    }
    assert!(
        world.registry.release_relay_of(&station_id).is_some(),
        "die Freigabe bleibt offen"
    );
}

#[test]
fn h5_confirm_of_a_release_held_by_the_user_says_it_is_not_open() {
    let world = world("h5-einstellung");
    let (plan, station_id) = release(&world, "you");
    assert!(plan.reply.contains(freedoms::RELEASE_AT_USER_BY_SETTING));
    assert_eq!(
        world
            .registry
            .confirm_release(&world.sprint_master.id, &station_id, "confirm", None),
        Err(freedoms::no_open_release(&station_id))
    );
    assert_eq!(
        world
            .registry
            .confirm_release(&world.sprint_master.id, &station_id, "forward", None),
        Err(freedoms::no_open_release(&station_id)),
        "beim Nutzer liegt sie nicht beim Sprint-Master"
    );
}

#[test]
fn h5_confirm_needs_the_setting_when_it_was_switched_after_the_release() {
    let world = world("h5-umgestellt");
    set_setting(&world.registry, &world.sprint.id, HandStations::Confirm);
    let (_, station_id) = release(&world, "you");
    set_setting(&world.registry, &world.sprint.id, HandStations::Forward);
    assert_eq!(
        world
            .registry
            .confirm_release(&world.sprint_master.id, &station_id, "confirm", None),
        Err(freedoms::CONFIRM_NEEDS_SETTING.to_owned())
    );
    assert!(
        world
            .registry
            .confirm_release(&world.sprint_master.id, &station_id, "forward", None)
            .is_ok()
    );
}

fn discard(world: &World, station_id: &str) {
    world
        .registry
        .database
        .with(|connection| {
            connection.execute(
                "UPDATE implementation_stations SET discarded_at = 1 WHERE id = ?1",
                [station_id],
            )?;
            Ok(())
        })
        .expect("verworfen");
}

#[test]
fn h5_a_station_discarded_after_the_release_is_closed_without_a_start() {
    for by in ["you", "command"] {
        let world = world("h5-verworfen");
        set_setting(&world.registry, &world.sprint.id, HandStations::Confirm);
        let (_, station_id) = release(&world, by);
        discard(&world, &station_id);
        for answer in ["confirm", "forward"] {
            assert_eq!(
                world
                    .registry
                    .confirm_release(&world.sprint_master.id, &station_id, answer, None),
                Err(freedoms::no_open_release(&station_id)),
                "{by} {answer}"
            );
        }
        assert!(world.registry.release_relay_of(&station_id).is_none());
    }
}

#[test]
fn h1_a_discarded_station_cannot_be_released() {
    for by in ["you", "command"] {
        let world = world("h1-verworfen");
        let (view, station_id) = child_hand_station(&world, by);
        discard(&world, &station_id);
        assert!(
            world
                .registry
                .begin_release(&world.child_a.id, &view.id, &station_id)
                .is_err(),
            "{by}"
        );
        assert!(world.registry.release_relay_of(&station_id).is_none());
    }
}

#[test]
fn h5_a_station_the_user_finished_meanwhile_has_no_open_release() {
    let world = world("h5-erledigt");
    set_setting(&world.registry, &world.sprint.id, HandStations::Confirm);
    let (_, station_id) = release(&world, "you");
    assert!(
        world
            .registry
            .store_station_completion(&station_id, "erledigt", &[], false)
            .expect("vom Nutzer erledigt")
    );
    assert_eq!(
        world
            .registry
            .confirm_release(&world.sprint_master.id, &station_id, "confirm", None),
        Err(freedoms::no_open_release(&station_id))
    );
    assert!(world.registry.release_relay_of(&station_id).is_none());
}

#[test]
fn h5_answer_and_note_are_checked() {
    let world = world("h5-eingabe");
    set_setting(&world.registry, &world.sprint.id, HandStations::Confirm);
    let (_, station_id) = release(&world, "you");
    assert_eq!(
        world
            .registry
            .confirm_release(&world.sprint_master.id, &station_id, "yes", None),
        Err(freedoms::UNKNOWN_ANSWER.to_owned())
    );
    let long = "x".repeat(freedoms::MAX_RELAY_NOTE_CHARS + 1);
    assert_eq!(
        world
            .registry
            .confirm_release(&world.sprint_master.id, &station_id, "forward", Some(long)),
        Err(NOTE_TOO_LONG.to_owned())
    );
}

#[test]
fn h6_an_unreachable_sprint_master_leaves_the_station_with_the_user() {
    for setting in [HandStations::Confirm, HandStations::Forward] {
        let world = world("h6-unerreichbar");
        set_setting(&world.registry, &world.sprint.id, setting);
        world.sprint_master.lock().status = SessionStatus::Cancelled;
        let (plan, station_id) = release(&world, "command");
        assert!(
            plan.message.is_none(),
            "nichts für einen, der nichts annimmt"
        );
        assert!(
            plan.reply
                .contains(freedoms::RELEASE_SPRINT_MASTER_UNREACHABLE)
        );
        let relay = world
            .registry
            .release_relay_of(&station_id)
            .expect("Freigabe");
        assert_eq!(relay.holder, ReleaseHolder::User);
        assert_eq!(relay.forwarded_by, Some(ReleaseForwardedBy::Unreachable));
        assert!(
            world
                .child_a
                .lock()
                .log
                .iter()
                .any(|line| line.contains("Freigabe im Sprint bleibt beim Nutzer")),
            "eine Zeile im Protokoll des freigebenden Masters"
        );
    }
}

#[test]
fn h7_the_sprint_master_releases_a_station_by_you_of_the_sprint_plan_by_the_same_setting() {
    for setting in [HandStations::Confirm, HandStations::Forward] {
        let world = world("h7-sprint-plan");
        let (other, master) = second_sprint(&world, "Plan mit Handstation");
        set_setting(&world.registry, &other.id, setting);
        let view = world
            .registry
            .create_implementation(&master.id, "Sprint-Plan", "", &hand_station("you"))
            .expect("Plan");
        let station_id = view.phases[0].stations[0].id.clone();
        let plan = world
            .registry
            .begin_release(&master.id, &view.id, &station_id)
            .expect("freigegeben");
        assert!(plan.message.is_none(), "er schreibt sich nichts");
        let relay = world
            .registry
            .release_relay_of(&station_id)
            .expect("Freigabe");
        let tool = format!("mcp__verwalter__{}", freedoms::CONFIRM_STATION);
        match setting {
            HandStations::Confirm => {
                assert_eq!(relay.holder, ReleaseHolder::SprintMaster);
                assert!(plan.reply.contains(&tool) && plan.reply.contains(&station_id));
                assert!(matches!(
                    world
                        .registry
                        .confirm_release(&master.id, &station_id, "confirm", None),
                    Ok(Confirmed::Complete { .. })
                ));
            }
            HandStations::Forward => {
                assert_eq!(relay.holder, ReleaseHolder::User);
                assert!(!plan.reply.contains(&tool));
            }
        }
    }
}

#[test]
fn h8_outside_a_sprint_release_still_refuses_a_command_station() {
    let world = world("h8-ausserhalb");
    outside_project(&world);
    let view = world
        .registry
        .create_implementation("fremd", "Außen", "", &hand_station("command"))
        .expect("Umsetzung außerhalb");
    let station_id = view.phases[0].stations[0].id.clone();
    assert!(!world.registry.holds_commands(&view));
    assert_eq!(
        world.registry.begin_release("fremd", &view.id, &station_id),
        Err(master::NOT_FOR_RELEASE.to_owned())
    );
}

#[test]
fn h8_outside_a_sprint_a_station_by_you_is_released_as_before_without_a_release_in_memory() {
    let world = world("h8-ausserhalb-durch-dich");
    outside_project(&world);
    let view = world
        .registry
        .create_implementation("fremd", "Außen", "", &hand_station("you"))
        .expect("Umsetzung außerhalb");
    let id = view.phases[0].stations[0].id.clone();
    let plan = world
        .registry
        .begin_release("fremd", &view.id, &id)
        .expect("wie vorher");
    assert!(plan.reply.starts_with("Freigegeben: "), "{}", plan.reply);
    assert!(plan.message.is_none() && world.registry.release_relay_of(&id).is_none());
}

#[test]
fn h1_the_accept_reply_names_a_ready_command_station_in_a_running_sprint() {
    let world = world("h1-accept-befehl");
    let (view, station_id) = child_hand_station(&world, "command");
    let due = world.registry.commands_for_release(&view);
    assert_eq!(
        due.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
        [station_id.as_str()],
        "dieselbe Regel wie `release`"
    );
    let text = CompleteOutcome {
        commands_for_release: due,
        ..CompleteOutcome::default()
    }
    .text();
    assert!(
        text.contains(&format!("(id {station_id})"))
            && text.contains("An der Reihe als Befehl")
            && text.contains("freigeben mit `release`"),
        "{text}"
    );
    assert!(
        world
            .registry
            .begin_release(&world.child_a.id, &view.id, &station_id)
            .is_ok(),
        "und `release` nimmt sie an"
    );
    finish(&world);
    assert!(
        world.registry.commands_for_release(&view).is_empty(),
        "nach dem Ende des Sprints kein Hinweis mehr"
    );
}

#[test]
fn h1_the_accept_reply_names_no_command_station_outside_a_sprint_or_for_a_station_by_you() {
    let world = world("h1-accept-ausserhalb");
    outside_project(&world);
    let outside = world
        .registry
        .create_implementation("fremd", "Außen", "", &hand_station("command"))
        .expect("Umsetzung außerhalb");
    assert!(world.registry.commands_for_release(&outside).is_empty());
    let (by_you, _) = child_hand_station(&world, "you");
    assert!(
        world.registry.commands_for_release(&by_you).is_empty(),
        "eine Station „durch dich“ nennt weiter nur `due_for_user`"
    );
    assert!(
        !CompleteOutcome::default()
            .text()
            .contains("An der Reihe als Befehl")
    );
}
