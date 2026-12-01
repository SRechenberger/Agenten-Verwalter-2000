//! Stationen auf Endpunkten (ADR 083, Abschnitt „Stationen“; ADR 048, Nachtrag): `<Endpunktname>/<Modell>` in
//! den Werkzeugen, Typ mit Endpunkt-Modell, „Anbieter umstellen“, „Mit Claude wiederholen“, V8 und das
//! Zugende ohne Meldung.
use std::sync::atomic::AtomicBool;

use super::*;
use crate::agents::claude::local;
use crate::db::implementations::PlannedProvider;
use crate::endpoints::fake_server::{self, FakeServer, Recorded};
use crate::endpoints::model::{Endpoint, EndpointInput, EndpointKind, EndpointModel};
use crate::endpoints::{self, label_of};
use crate::implementation::model::{StationAddition, StationInput, StationPatch};
use crate::implementation::provider::{
    self, ProviderSwitch, ProviderTarget, RetryPlan, handoff_lines, place_of, plan_retry,
    resolve_edit, resolve_phases, switch_in,
};
use crate::standalone::llm::{self, ChatRequest};

/// Ein Modellname mit „/“: Der Endpunktname endet am ersten „/“, der Rest ist das Modell.
const MODEL: &str = "Qwen/Qwen3-32B";

fn endpoint_model(id: &str, has_tools: bool) -> EndpointModel {
    EndpointModel {
        id: id.to_owned(),
        context_window: 40_960,
        has_vision: false,
        has_tools,
    }
}

fn input(base_url: &str) -> EndpointInput {
    EndpointInput {
        name: "GPU".to_owned(),
        kind: EndpointKind::Vllm,
        base_url: base_url.to_owned(),
        key_variable: None,
        max_agents: None,
        models: vec![
            endpoint_model(MODEL, true),
            endpoint_model("nur-text", false),
        ],
    }
}

/// Der Ersatz-Server: `/v1/models` wie vLLM und Chat-Antworten.
fn server() -> FakeServer {
    FakeServer::start(|request: &Recorded| {
        fake_server::chat_completions(request).unwrap_or_else(|| fake_server::vllm(request))
    })
}

fn endpoint_at(server: &FakeServer) -> Endpoint {
    let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
    endpoints::create(&database, &input(&server.url)).expect("Endpunkt angelegt")
}

fn label() -> String {
    format!("GPU/{MODEL}")
}

fn choice_of(endpoint: &Endpoint) -> EndpointChoice {
    EndpointChoice {
        endpoint_id: endpoint.id.clone(),
        model: MODEL.to_owned(),
    }
}

fn a_station(model: Option<&str>) -> StationInput {
    StationInput {
        stage: "Umsetzung".to_owned(),
        model: model.map(str::to_owned),
        ..StationInput::default()
    }
}

fn a_lane(model: Option<&str>) -> PhaseInput {
    PhaseInput {
        key: "1".to_owned(),
        title: "Lane".to_owned(),
        description: None,
        wave: None,
        stations: vec![a_station(model)],
    }
}

/// Die einzige Station einer neuen Umsetzung als Zeile, wie `implementation_create` sie speichert.
fn created_station(phases: &[PhaseInput]) -> StationRow {
    validate(phases).expect("gültig");
    let (_, _, mut stations) =
        new_rows("project", "session", "Name", "", phases, 1.0, false).expect("angelegt");
    let mut row = stations.remove(0);
    row.phase_id = "phase".to_owned();
    row
}

fn view_of(row: StationRow, types: &[AgentType]) -> ImplementationView {
    view_with(vec![row], types)
}

fn first_station(view: &ImplementationView) -> &StationView {
    &view.phases[0].stations[0]
}

fn complete(backend_url: &str, model: &str) {
    let messages = [json!({ "role": "user", "content": "Lies die README." })];
    let request = ChatRequest {
        base_url: backend_url,
        model,
        messages: &messages,
        tools: &[],
        response_format: None,
    };
    llm::complete_with_key(&request, None, &AtomicBool::new(false)).expect("Antwort");
}

// ── V6: `model` der Werkzeuge ──────────────────────────────────────────────────────────────────

#[test]
fn create_with_an_endpoint_label_plans_a_station_that_runs_on_the_endpoint_and_the_server_gets_its_model_name()
 {
    let server = server();
    let endpoint = endpoint_at(&server);
    let mut phases = vec![a_lane(Some(&label()))];
    resolve_phases("phases", &mut phases, std::slice::from_ref(&endpoint)).expect("aufgelöst");
    assert_eq!(phases[0].stations[0].model, None, "kein Claude-Modell mehr");
    let row = created_station(&phases);
    assert_eq!(row.endpoint, Some(choice_of(&endpoint)));
    assert_eq!(row.model, None);
    let view = view_of(row, &[]);
    let station = first_station(&view);
    assert_eq!(station.agent_endpoint, Some(choice_of(&endpoint)));
    assert_eq!(station.agent_endpoint_from, Some(AgentValueSource::Station));
    assert_eq!(station.agent_model, None, "der Endpunkt ersetzt das Modell");
    let started_on = start::start_endpoint(&[], station).expect("Endpunkt der Station");
    let backend =
        local::resolve_in(&endpoint, &started_on.model, |_: &str| None).expect("startbar");
    complete(&backend.base_url, &backend.model);
    assert_eq!(
        server.chat_models(),
        [MODEL],
        "die Anfrage trägt den Modellnamen"
    );
}

#[test]
fn an_unknown_model_names_the_field_and_the_known_values_in_create_set_phases_and_edit() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let endpoints = std::slice::from_ref(&endpoint);
    let known = format!("fable, opusplan, opus, sonnet, haiku, {}", label());
    let mut phases = vec![a_lane(Some("GPU/gibt-es-nicht"))];
    assert_eq!(
        resolve_phases("phases", &mut phases, endpoints),
        Err(format!(
            "phases[0].stations[0].model: unbekanntes Modell „GPU/gibt-es-nicht“ (bekannt: {known})"
        )),
        "implementation_create und implementation_set_phases"
    );
    let mut edit = PlanEdit {
        lanes: vec![a_lane(Some("Anderer/x"))],
        ..PlanEdit::default()
    };
    assert!(
        resolve_edit(&mut edit, endpoints)
            .expect_err("Lane")
            .starts_with("lanes[0].stations[0].model: unbekanntes Modell „Anderer/x“")
    );
    let mut added = PlanEdit {
        add: vec![StationAddition {
            lane: "1".to_owned(),
            station: a_station(Some("nope")),
        }],
        ..PlanEdit::default()
    };
    assert!(
        resolve_edit(&mut added, endpoints)
            .expect_err("Ergänzung")
            .starts_with("add[0].model: unbekanntes Modell „nope“")
    );
    let mut changed = PlanEdit {
        change: vec![StationPatch {
            id: "1-1".to_owned(),
            model: Some("GPU/nur-text".to_owned()),
            ..StationPatch::default()
        }],
        ..PlanEdit::default()
    };
    assert!(
        resolve_edit(&mut changed, endpoints)
            .expect_err("Änderung")
            .starts_with("change[0].model: unbekanntes Modell „GPU/nur-text“"),
        "ein Modell ohne Werkzeuge wird nicht angeboten (A8)"
    );
}

#[test]
fn set_phases_and_edit_resolve_a_known_label_to_the_endpoint_choice() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let endpoints = std::slice::from_ref(&endpoint);
    let mut edit = PlanEdit {
        lanes: vec![a_lane(Some(&label()))],
        add: vec![StationAddition {
            lane: "1".to_owned(),
            station: a_station(Some(&label())),
        }],
        change: vec![StationPatch {
            id: "1-1".to_owned(),
            model: Some(label()),
            ..StationPatch::default()
        }],
        ..PlanEdit::default()
    };
    resolve_edit(&mut edit, endpoints).expect("aufgelöst");
    let expected = Some(choice_of(&endpoint));
    assert_eq!(edit.lanes[0].stations[0].endpoint, expected);
    assert_eq!(edit.add[0].station.endpoint, expected);
    assert_eq!(edit.change[0].endpoint, expected);
    assert_eq!(edit.change[0].model, None);
}

#[test]
fn a_caller_cannot_name_an_endpoint_choice_directly() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let mut phases = vec![a_lane(None)];
    phases[0].stations[0].endpoint = Some(choice_of(&endpoint));
    resolve_phases("phases", &mut phases, std::slice::from_ref(&endpoint)).expect("geprüft");
    assert_eq!(phases[0].stations[0].endpoint, None);
}

#[test]
fn a_claude_model_and_an_endpoint_model_exclude_each_other_on_a_station() {
    let mut both = a_station(Some("sonnet"));
    both.endpoint = Some(EndpointChoice {
        endpoint_id: "e1".to_owned(),
        model: MODEL.to_owned(),
    });
    let error = model::validate_station("phases[0].stations[0]", &both).expect_err("Fehler");
    assert!(error.starts_with("phases[0].stations[0].model:"), "{error}");
    both.model = None;
    both.effort = Some("high".to_owned());
    let error = model::validate_station("phases[0].stations[0]", &both).expect_err("Fehler");
    assert!(
        error.starts_with("phases[0].stations[0].effort:"),
        "{error}"
    );
}

// ── V6: Typ mit Endpunkt-Modell ────────────────────────────────────────────────────────────────

fn endpoint_type(choice: &EndpointChoice) -> AgentType {
    let mut agent_type = agent_type("developer", &["Umsetzung"], None);
    agent_type.endpoint = Some(choice.clone());
    agent_type
}

#[test]
fn an_agent_type_with_an_endpoint_model_applies_in_both_operating_modes_and_drops_model_and_effort()
{
    let choice = EndpointChoice {
        endpoint_id: "e1".to_owned(),
        model: MODEL.to_owned(),
    };
    let types = vec![endpoint_type(&choice)];
    let mut row = station_row("a", 0, "Umsetzung");
    row.effort = Some(Effort::Max);
    let view = view_of(row, &types);
    let station = first_station(&view);
    assert_eq!(start::start_endpoint(&types, station), Some(choice.clone()));
    assert_eq!(station.agent_endpoint_from, Some(AgentValueSource::Type));
    for mode in [OperatingMode::Claude, OperatingMode::Codex] {
        let plan = start_plan(&types, station, Provider::from(mode)).expect("Plan");
        assert_eq!(
            (plan.agent_type.as_deref(), plan.model, plan.effort),
            (Some("developer"), None, None),
            "{mode:?}: kein Claude-Modell und kein Denkaufwand bei einem Endpunkt-Modell"
        );
    }
}

#[test]
fn a_model_of_the_station_beats_the_endpoint_model_of_its_type_and_the_endpoint_of_the_station_beats_the_model_of_the_type()
 {
    let choice = EndpointChoice {
        endpoint_id: "e1".to_owned(),
        model: MODEL.to_owned(),
    };
    let mut with_model = station_row("a", 0, "Umsetzung");
    with_model.model = Some(ModelId::Haiku);
    let view = view_of(with_model, &[endpoint_type(&choice)]);
    assert_eq!(
        start::start_endpoint(&[endpoint_type(&choice)], first_station(&view)),
        None,
        "das Claude-Modell der Station gilt"
    );
    let other = EndpointChoice {
        endpoint_id: "e2".to_owned(),
        model: "klein".to_owned(),
    };
    let mut with_endpoint = station_row("b", 0, "Umsetzung");
    with_endpoint.endpoint = Some(other.clone());
    let types = vec![agent_type(
        "developer",
        &["Umsetzung"],
        Some((ModelId::Opus, Effort::High)),
    )];
    let view = view_of(with_endpoint, &types);
    let plan = start_plan(&types, first_station(&view), Provider::Claude).expect("Plan");
    assert_eq!(
        start::start_endpoint(&types, first_station(&view)),
        Some(other)
    );
    assert_eq!((plan.model, plan.effort), (None, None));
}

#[test]
fn an_agent_type_with_an_endpoint_model_may_not_carry_a_claude_model_or_an_effort() {
    let mut input = crate::agent_types::model::AgentTypeInput::from(&agent_type(
        "developer",
        &["Umsetzung"],
        None,
    ));
    input.endpoint = Some(EndpointChoice {
        endpoint_id: "e1".to_owned(),
        model: MODEL.to_owned(),
    });
    assert!(crate::agent_types::validate(&input, &[], None).is_ok());
    input.effort = Some(Effort::High);
    let errors = crate::agent_types::validate(&input, &[], None).expect_err("Fehler");
    assert_eq!(errors.len(), 1);
    assert_eq!(
        errors[0].field,
        crate::agent_types::model::AgentTypeField::Model
    );
}

#[test]
fn implementation_agent_types_names_the_endpoint_models() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let mut with_endpoint = agent_type("kleinkram", &["Doku"], None);
    with_endpoint.endpoint = Some(choice_of(&endpoint));
    let ToolResult::Ok {
        structured: Some(structured),
        ..
    } = tools::agent_types_answer_with(&[with_endpoint], Some(std::slice::from_ref(&endpoint)))
    else {
        panic!("Erwartet: die Liste als Ergebnis");
    };
    assert_eq!(structured["endpointModels"], json!([label()]));
    assert_eq!(structured["agentTypes"][0]["endpoint"], json!(label()));
}

// ── Fix-Runde ─────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_fix_round_and_the_second_review_carry_the_endpoint_of_their_template() {
    let choice = EndpointChoice {
        endpoint_id: "e1".to_owned(),
        model: MODEL.to_owned(),
    };
    let mut build = station("Umsetzung", ModelId::Opus, "implement");
    build.model = None;
    build.endpoint = Some(choice.clone());
    let mut review = station("Review", ModelId::Opus, "review");
    review.model = None;
    review.endpoint = Some(choice.clone());
    let (fix_round, second_review) = fix_round_and_second_review(vec![build, review], 1);
    assert_eq!(fix_round.endpoint, Some(choice.clone()));
    assert_eq!(second_review.endpoint, Some(choice));
}

// ── A7: „Anbieter umstellen …“ ────────────────────────────────────────────────────────────────

/// Zwei Lanes: `a` wartet, `b` hat begonnen (Lane 1); `c` wartet, `d` ist eine Befehls-Station (Lane 2).
fn two_lanes(endpoint: &Endpoint) -> crate::sessions::registry::SessionRegistry {
    let mut a = node("a", &[]);
    a.model = Some(ModelId::Opus);
    let mut b = node("b", &[]);
    b.session_id = Some("session".to_owned());
    b.started_at = Some(1.0);
    b.model = Some(ModelId::Opus);
    let mut c = node("c", &[]);
    c.phase_id = "second".to_owned();
    c.model = Some(ModelId::Sonnet);
    let mut d = node("d", &[]);
    d.phase_id = "second".to_owned();
    d.kind = model::StationKind::Command;
    d.command = Some(crate::db::implementations::CommandRow {
        steps: vec!["gh pr list".to_owned()],
        ..crate::db::implementations::CommandRow::default()
    });
    let second = PhaseRow {
        id: "second".to_owned(),
        position: 1,
        key: "2".to_owned(),
        ..phase_row()
    };
    let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
    database
        .with(|connection| {
            connection.execute(
                "INSERT INTO projects (id, name, created_at) VALUES ('project', 'Vorhaben', 1.0)",
                [],
            )?;
            connection.execute(
                "INSERT INTO sessions (id, project_id, name, status, model, effort, mode, \
                     created_at, running_ms, context_used, context_window, has_agent_history) \
                 VALUES ('session', 'project', 'Session 1', 'running', 'opus', 'high', 'auto', \
                     1.0, 0, 0, 0, 0)",
                [],
            )?;
            implementation_rows::insert(
                connection,
                &implementation_row(),
                &[phase_row(), second],
                &[a, b, c, d],
            )
        })
        .expect("schreibbar");
    let created = database
        .with(|connection| {
            crate::db::endpoints::insert(connection, &endpoint.id, &input_of(endpoint))
        })
        .expect("Endpunkt gespeichert");
    assert_eq!(created.id, endpoint.id);
    registry_with_station_session(database, SessionStatus::Running)
}

fn input_of(endpoint: &Endpoint) -> EndpointInput {
    EndpointInput {
        name: endpoint.name.clone(),
        kind: endpoint.kind,
        base_url: endpoint.base_url.clone(),
        key_variable: endpoint.key_variable.clone(),
        max_agents: endpoint.max_agents,
        models: endpoint.models.clone(),
    }
}

fn stored(registry: &crate::sessions::registry::SessionRegistry, id: &str) -> StationRow {
    registry
        .station_rows("implementation")
        .expect("lesbar")
        .into_iter()
        .find(|row: &StationRow| row.id == id)
        .expect("Station")
}

fn to_endpoint(endpoint: &Endpoint, lane: Option<&str>) -> ProviderSwitch {
    ProviderSwitch {
        lane: lane.map(str::to_owned),
        target: ProviderTarget::Endpoint {
            endpoint: choice_of(endpoint),
        },
    }
}

#[test]
fn switching_the_whole_implementation_moves_waiting_stations_and_keeps_begun_and_locked_ones() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let registry = two_lanes(&endpoint);
    let outcome =
        switch_in(&registry, "implementation", &to_endpoint(&endpoint, None)).expect("umgestellt");
    assert_eq!(outcome.switched, ["a", "c"]);
    assert_eq!(
        outcome.kept,
        ["b", "d"],
        "begonnen und gesperrt (Befehl) bleiben"
    );
    for id in ["a", "c"] {
        let row = stored(&registry, id);
        assert_eq!(
            (row.model, row.endpoint.clone()),
            (None, Some(choice_of(&endpoint)))
        );
        assert!(
            row.edited,
            "die Marke schützt die Wahl vor einer Plan-Änderung"
        );
    }
    assert_eq!(stored(&registry, "b").model, Some(ModelId::Opus));
    assert_eq!(stored(&registry, "b").endpoint, None);
    assert_eq!(stored(&registry, "d").endpoint, None);
}

#[test]
fn switching_one_lane_leaves_the_other_lanes_alone() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let registry = two_lanes(&endpoint);
    let outcome = switch_in(
        &registry,
        "implementation",
        &to_endpoint(&endpoint, Some("2")),
    )
    .expect("umgestellt");
    assert_eq!(outcome.switched, ["c"]);
    assert_eq!(outcome.kept, ["d"]);
    assert_eq!(stored(&registry, "a").model, Some(ModelId::Opus));
    assert_eq!(stored(&registry, "a").endpoint, None);
    let refused = switch_in(
        &registry,
        "implementation",
        &to_endpoint(&endpoint, Some("9")),
    )
    .expect_err("Lane unbekannt");
    assert!(refused.to_string().contains("lane:"), "{refused}");
}

#[test]
fn switching_to_a_claude_model_replaces_an_endpoint_model_and_as_planned_restores_the_plan() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let registry = two_lanes(&endpoint);
    switch_in(&registry, "implementation", &to_endpoint(&endpoint, None))
        .expect("auf den Endpunkt");
    let claude = ProviderSwitch {
        lane: None,
        target: ProviderTarget::Claude {
            model: ModelId::Haiku,
        },
    };
    switch_in(&registry, "implementation", &claude).expect("auf Claude");
    let row = stored(&registry, "a");
    assert_eq!(
        (row.model, row.endpoint.clone()),
        (Some(ModelId::Haiku), None)
    );
    assert_eq!(
        row.planned,
        Some(PlannedProvider {
            model: Some(ModelId::Opus),
            endpoint: None,
        }),
        "der Plan wird einmal gemerkt, bei der ersten Umstellung"
    );
    let planned = ProviderSwitch {
        lane: None,
        target: ProviderTarget::Planned,
    };
    switch_in(&registry, "implementation", &planned).expect("wie geplant");
    for (id, model) in [("a", ModelId::Opus), ("c", ModelId::Sonnet)] {
        let row = stored(&registry, id);
        assert_eq!(
            (row.model, row.endpoint.clone(), row.planned.clone()),
            (Some(model), None, None)
        );
    }
}

#[test]
fn switching_to_an_endpoint_model_that_is_not_offered_is_refused_before_any_station_changes() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let registry = two_lanes(&endpoint);
    let request = ProviderSwitch {
        lane: None,
        target: ProviderTarget::Endpoint {
            endpoint: EndpointChoice {
                endpoint_id: endpoint.id.clone(),
                model: "nur-text".to_owned(),
            },
        },
    };
    assert!(switch_in(&registry, "implementation", &request).is_err());
    assert_eq!(stored(&registry, "a").endpoint, None);
}

#[test]
fn the_switch_commands_have_the_class_of_set_station_agent() {
    use crate::remote::access::class_of;
    for name in [
        "implementation_switch_provider",
        "implementation_retry_with_claude",
    ] {
        assert_eq!(
            class_of(name),
            class_of("implementation_set_station_agent"),
            "{name}"
        );
    }
}

// ── V7a: „Mit Claude wiederholen“ ─────────────────────────────────────────────────────────────

/// Eine Station mit der Session `session` im Status, auf einem Endpunkt, in der Ansicht der Registry.
fn failed_endpoint_station(
    endpoint: &Endpoint,
    status: SessionStatus,
) -> (
    crate::sessions::registry::SessionRegistry,
    ImplementationView,
) {
    let mut row = station_row("a", 0, "Umsetzung");
    row.session_id = Some("session".to_owned());
    row.started_at = Some(1.0);
    row.endpoint = Some(choice_of(endpoint));
    let registry = registry_with_station_session(database_with(&[row]), status);
    registry.set_session_endpoint_for_test("session", Some(choice_of(endpoint)));
    let view = registry
        .implementation_view("implementation")
        .expect("Ansicht");
    (registry, view)
}

#[test]
fn a_station_that_failed_on_an_endpoint_may_be_repeated_with_claude() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let (registry, view) = failed_endpoint_station(&endpoint, SessionStatus::Error);
    let station = first_station(&view);
    assert_eq!(station.state, StationState::Error);
    assert_eq!(
        plan_retry(&registry, station).expect("wiederholbar"),
        RetryPlan::Session {
            session_id: "session".to_owned(),
            choice: choice_of(&endpoint),
            outcome: "mit einem Fehler",
        }
    );
}

#[test]
fn a_session_on_claude_or_a_reported_or_running_station_is_not_repeated() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let (registry, view) = failed_endpoint_station(&endpoint, SessionStatus::Error);
    registry.set_session_endpoint_for_test("session", None);
    assert!(
        plan_retry(&registry, first_station(&view)).is_err(),
        "lief auf Claude"
    );
    let (registry, view) = failed_endpoint_station(&endpoint, SessionStatus::Running);
    assert!(
        plan_retry(&registry, first_station(&view)).is_err(),
        "läuft noch"
    );
    let (registry, mut view) = failed_endpoint_station(&endpoint, SessionStatus::Error);
    view.phases[0].stations[0].completed_at = Some(2.0);
    assert!(
        plan_retry(&registry, first_station(&view)).is_err(),
        "fertig"
    );
}

#[test]
fn a_start_error_on_an_endpoint_is_repeated_without_an_old_session_and_without_a_handoff() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let mut row = station_row("a", 0, "Umsetzung");
    row.endpoint = Some(choice_of(&endpoint));
    row.start_error = Some("Endpunkt „GPU“: nicht erreichbar".to_owned());
    let registry = registry_with_station_session(database_with(&[row]), SessionStatus::Completed);
    let view = registry
        .implementation_view("implementation")
        .expect("Ansicht");
    assert_eq!(
        plan_retry(&registry, first_station(&view)).expect("wiederholbar"),
        RetryPlan::StartError
    );
}

#[test]
fn the_handoff_names_endpoint_model_number_outcome_changes_and_summary_but_no_transcript() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let place = place_of(std::slice::from_ref(&endpoint), &choice_of(&endpoint));
    let lines = handoff_lines(
        &place,
        5,
        "ohne Meldung",
        "2 Commits, 5 Dateien, 1 nicht committet",
        "Migration angelegt.",
    );
    let text = lines.join("\n");
    for expected in [
        "dem Endpunkt „GPU“ mit dem Modell „Qwen/Qwen3-32B“",
        "(Session #5)",
        "endete ohne Meldung",
        "Changes von #5 (vom Verwalter ermittelt): 2 Commits, 5 Dateien, 1 nicht committet",
        "Kurzfassung von #5: Migration angelegt.",
        "verwalter_get_session_tldr",
    ] {
        assert!(text.contains(expected), "{expected} fehlt in:\n{text}");
    }
    assert!(
        place_of(&[], &choice_of(&endpoint)).contains("den es nicht mehr gibt"),
        "auch ein gelöschter Endpunkt steht da"
    );
}

#[test]
fn the_first_message_of_a_repetition_carries_the_brief_and_then_the_handoff() {
    let row = station_row("a", 0, "Umsetzung");
    let view = view_of(
        StationRow {
            brief: "Baue die Migration.".to_owned(),
            ..row
        },
        &[],
    );
    let handoff = handoff_lines("dem Endpunkt „GPU“", 5, "mit einem Fehler", "keine", "kurz");
    let message = start::first_message_with(
        &view,
        &view.phases[0],
        first_station(&view),
        &[],
        None,
        &handoff,
    );
    let at = |needle: &str| {
        message
            .find(needle)
            .unwrap_or_else(|| panic!("{needle} fehlt:\n{message}"))
    };
    assert!(at("Auftrag: Baue die Migration.") < at("Diese Station lief zuerst auf"));
    assert!(at("Kurzfassung von #5: kurz") < at("Melde diese Station"));
    assert_eq!(
        message,
        start::first_message(&view, &view.phases[0], first_station(&view), &[], None).replace(
            "\n\nMelde diese Station",
            &format!("\n\n{}\n\nMelde diese Station", handoff.join("\n"))
        ),
        "ohne Übergabe bleibt die erste Nachricht, wie sie war"
    );
}

#[test]
fn repeating_with_claude_ignores_the_endpoint_of_the_station_and_of_its_type_and_keeps_the_old_session()
 {
    let server = server();
    let endpoint = endpoint_at(&server);
    let types = vec![endpoint_type(&choice_of(&endpoint))];
    let mut row = station_row("a", 0, "Umsetzung");
    row.session_id = Some("session".to_owned());
    row.started_at = Some(1.0);
    row.endpoint = Some(choice_of(&endpoint));
    row.start_error = Some("alt".to_owned());
    let registry = registry_with_station_session(database_with(&[row]), SessionStatus::Error);
    assert!(
        registry
            .reset_station_for_retry("a", Some("session"))
            .expect("zurückgesetzt")
    );
    let after = stored(&registry, "a");
    assert_eq!(
        (
            after.session_id.clone(),
            after.started_at,
            after.endpoint.clone(),
            after.start_error.clone()
        ),
        (None, None, None, None),
        "die Station ist wieder unbegonnen und ohne Endpunkt"
    );
    assert_eq!(
        registry.session_count_for_test(),
        1,
        "die alte Session bleibt"
    );
    let view = view_of(after, &types);
    let station = first_station(&view);
    let plan = start::start_plan_in(&types, station, Provider::Claude, true).expect("Plan");
    assert_eq!(
        (plan.model, plan.effort),
        (None, None),
        "allgemeine Regel statt Typ-Werte"
    );
    assert_eq!(
        start::start_endpoint(&types, station),
        Some(choice_of(&endpoint)),
        "ohne die Wiederholung gälte der Endpunkt des Typs weiter"
    );
}

#[test]
fn a_reset_for_a_retry_changes_nothing_when_the_station_is_no_longer_as_the_check_saw_it() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let mut row = station_row("a", 0, "Umsetzung");
    row.session_id = Some("session".to_owned());
    row.started_at = Some(1.0);
    row.endpoint = Some(choice_of(&endpoint));
    let registry = registry_with_station_session(database_with(&[row]), SessionStatus::Error);
    let reset = |seen: Option<&str>| registry.reset_station_for_retry("a", seen).expect("lesbar");
    assert!(!reset(Some("eine andere")), "veraltete Session");
    assert!(!reset(None), "eine Session ist kein Startfehler");
    assert_eq!(
        stored(&registry, "a").session_id.as_deref(),
        Some("session"),
        "nichts geändert"
    );
    assert!(reset(Some("session")), "der erste Klick");
    assert!(
        !reset(Some("session")),
        "der zweite Klick, während Haiku für den ersten lief"
    );

    let mut row = station_row("a", 0, "Umsetzung");
    row.endpoint = Some(choice_of(&endpoint));
    row.start_error = Some("Endpunkt „GPU“: nicht erreichbar".to_owned());
    let registry = registry_with_station_session(database_with(&[row]), SessionStatus::Completed);
    assert!(
        registry.reset_station_for_retry("a", None).expect("lesbar"),
        "Startfehler"
    );
    assert!(
        !registry.reset_station_for_retry("a", None).expect("lesbar"),
        "der Startfehler ist schon zurückgesetzt"
    );
}

#[test]
fn after_a_retry_with_claude_the_old_session_no_longer_belongs_to_the_station_in_memory() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let mut row = station_row("a", 0, "Umsetzung");
    row.session_id = Some("session".to_owned());
    row.started_at = Some(1.0);
    row.endpoint = Some(choice_of(&endpoint));
    let registry = registry_with_station_session(database_with(&[row]), SessionStatus::Error);
    let station_of = || {
        registry
            .list()
            .into_iter()
            .find(|summary| summary.id == "session")
            .expect("Session")
            .station_of
    };
    assert_eq!(station_of().as_deref(), Some("implementation"));
    assert!(
        !registry
            .reset_station_for_retry("a", Some("andere"))
            .expect("lesbar")
    );
    assert_eq!(
        station_of().as_deref(),
        Some("implementation"),
        "nichts zurückgesetzt"
    );
    assert!(
        registry
            .reset_station_for_retry("a", Some("session"))
            .expect("lesbar")
    );
    assert_eq!(
        station_of(),
        None,
        "`session_list` liefert sie ohne `stationOf`"
    );
}

// ── V7: Zugende ohne Meldung ──────────────────────────────────────────────────────────────────

#[test]
fn a_turn_that_ends_without_a_report_reaches_the_master_for_an_endpoint_station_as_for_a_claude_station()
 {
    let server = server();
    let endpoint = endpoint_at(&server);
    let mut events = Vec::new();
    for choice in [Some(choice_of(&endpoint)), None] {
        let mut row = station_row("a", 0, "Umsetzung");
        row.session_id = Some("session".to_owned());
        row.started_at = Some(1.0);
        let registry =
            registry_with_station_session(database_with(&[row]), SessionStatus::Completed);
        registry.set_session_endpoint_for_test("session", choice);
        let (event, _) = turn_end_wake(&registry, "implementation", "session", false)
            .expect("lesbar")
            .expect("das Zugende weckt den Master");
        events.push(event);
    }
    // Die Zugmarke ist eine Zeit und je Session verschieden; alles andere muss gleich sein.
    let [
        wake::WakeEvent::Unreported {
            station_id: first_station,
            returns: first_returns,
            ..
        },
        wake::WakeEvent::Unreported {
            station_id: second_station,
            returns: second_returns,
            ..
        },
    ] = &events[..]
    else {
        panic!("Zugende ohne Meldung erwartet, da: {events:?}");
    };
    assert_eq!(
        (first_station, first_returns),
        (second_station, second_returns)
    );
}

// ── V8: Start ohne Session ────────────────────────────────────────────────────────────────────

#[test]
fn check_endpoint_refuses_a_stopped_or_deleted_endpoint_with_its_name_and_creates_no_session() {
    let server = server();
    let endpoint = endpoint_at(&server);
    let registry = two_lanes(&endpoint);
    drop(server);
    // Beide Wege rufen vor `create_fresh_in` dieselbe Prüfung (`check_start_endpoint`): ein Satz mit dem
    // Grund, und eine Session entsteht nicht.
    let sessions_before = registry.session_count_for_test();
    let refused = registry
        .check_endpoint(&choice_of(&endpoint))
        .expect_err("nicht erreichbar");
    assert!(
        refused.to_string().contains("GPU"),
        "der Satz nennt den Endpunkt: {refused}"
    );
    assert_eq!(
        registry.session_count_for_test(),
        sessions_before,
        "keine Session"
    );
    let deleted = EndpointChoice {
        endpoint_id: "weg".to_owned(),
        model: MODEL.to_owned(),
    };
    assert!(registry.check_endpoint(&deleted).is_err(), "gelöscht");
}

#[test]
fn a_label_in_a_tool_is_resolved_against_the_endpoint_names_without_regard_to_case() {
    let server = server();
    let endpoint = endpoint_at(&server);
    assert_eq!(
        label_of(std::slice::from_ref(&endpoint), &choice_of(&endpoint)),
        Some(label())
    );
    let mut phases = vec![a_lane(Some(&format!("gpu/{MODEL}")))];
    resolve_phases("phases", &mut phases, std::slice::from_ref(&endpoint)).expect("aufgelöst");
    assert_eq!(phases[0].stations[0].endpoint, Some(choice_of(&endpoint)));
    let _ = provider::endpoint_models(std::slice::from_ref(&endpoint));
}
