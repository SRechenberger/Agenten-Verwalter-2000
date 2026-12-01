//! Der Anbieter einer Station (ADR 083, Abschnitt „Stationen“; ADR 048, Nachtrag): `<Endpunktname>/<Modell>`
//! in den Werkzeugen (V6), „Anbieter umstellen“ im Kopf der Umsetzung (A7) und „Mit Claude wiederholen“
//! (V7a). Ohne Oberfläche außer dem Ereignis der Ansicht.
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use ts_rs::TS;

use super::model::{PhaseInput, PhaseView, PlanEdit, StationKind, StationState, StationView};
use super::start::{self, ClaudeRetry};
use super::{announce, station_in};
use crate::agent_types::model::AgentType;
use crate::agents::event::ModelId;
use crate::changes::{self, model::ChangesReach};
use crate::db::enum_from_text;
use crate::db::implementations::{PlannedProvider, StationRow};
use crate::endpoints::model::{Endpoint, EndpointChoice};
use crate::endpoints::{Provider, offered_labels, parse_label};
use crate::error::CommandError;
use crate::sessions::registry::SessionRegistry;

const CLAUDE_MODELS: &str = "fable, opusplan, opus, sonnet, haiku";

/// Das Ziel von „Anbieter umstellen“: der geplante Wert, ein Claude-Modell oder ein Endpunkt-Modell.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ProviderTarget {
    /// „Wie geplant“: stellt zurück, was der Plan nannte, bevor ein Umstellen es ersetzte.
    Planned,
    Claude {
        model: ModelId,
    },
    Endpoint {
        endpoint: EndpointChoice,
    },
}

/// Der Umfang und das Ziel von „Anbieter umstellen“. `lane`: der Schlüssel einer Lane; ohne sie gilt die
/// ganze Umsetzung.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSwitch {
    #[serde(default)]
    pub lane: Option<String>,
    pub target: ProviderTarget,
}

/// Was „Anbieter umstellen“ getan hat, als Kennungen der Stationen im Plan.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSwitched {
    pub switched: Vec<String>,
    pub kept: Vec<String>,
}

/// `model` einer Station als `ModelId` stehen lassen, als `<Endpunktname>/<Modell>` in `endpoint` auflösen;
/// alles andere ist ein Fehler mit Feld und bekannten Werten (V6). Ein `endpoint`, den der Aufrufer
/// mitschickt, gilt nicht: Die Werkzeuge nennen Endpunkt-Modelle nur über `model`.
pub fn resolve_station(
    field: &str,
    model: &mut Option<String>,
    endpoint: &mut Option<EndpointChoice>,
    endpoints: &[Endpoint],
) -> Result<(), String> {
    *endpoint = None;
    let Some(text) = model.as_deref() else {
        return Ok(());
    };
    if enum_from_text::<ModelId>(text).is_ok() {
        return Ok(());
    }
    let Some(choice) = parse_label(endpoints, text) else {
        let offered = offered_labels(endpoints);
        let known = if offered.is_empty() {
            CLAUDE_MODELS.to_owned()
        } else {
            format!("{CLAUDE_MODELS}, {}", offered.join(", "))
        };
        return Err(format!(
            "{field}.model: unbekanntes Modell „{}“ (bekannt: {known})",
            text.trim()
        ));
    };
    *endpoint = Some(choice);
    *model = None;
    Ok(())
}

/// `resolve_station` für jede Station der Lanes; `root` heißt das Feld (`phases` oder `lanes`).
pub fn resolve_phases(
    root: &str,
    phases: &mut [PhaseInput],
    endpoints: &[Endpoint],
) -> Result<(), String> {
    for (index, phase) in phases.iter_mut().enumerate() {
        for (station_index, station) in phase.stations.iter_mut().enumerate() {
            resolve_station(
                &format!("{root}[{index}].stations[{station_index}]"),
                &mut station.model,
                &mut station.endpoint,
                endpoints,
            )?;
        }
    }
    Ok(())
}

/// `resolve_station` für alle Teile von `implementation_edit`.
pub fn resolve_edit(edit: &mut PlanEdit, endpoints: &[Endpoint]) -> Result<(), String> {
    resolve_phases("lanes", &mut edit.lanes, endpoints)?;
    for (index, addition) in edit.add.iter_mut().enumerate() {
        resolve_station(
            &format!("add[{index}]"),
            &mut addition.station.model,
            &mut addition.station.endpoint,
            endpoints,
        )?;
    }
    for (index, patch) in edit.change.iter_mut().enumerate() {
        resolve_station(
            &format!("change[{index}]"),
            &mut patch.model,
            &mut patch.endpoint,
            endpoints,
        )?;
    }
    Ok(())
}

/// Die Modelle, die `implementation_agent_types` zusätzlich nennt: `<Endpunktname>/<Modell>`.
pub fn endpoint_models(endpoints: &[Endpoint]) -> Vec<String> {
    offered_labels(endpoints)
}

/// Ob „Anbieter umstellen“ die Station anfasst: eine Agenten- oder Sprint-Station, die weder begonnen
/// noch gemeldet noch fertig ist. Befehls-, Nachrichten- und eigene Stationen sind gesperrt.
fn is_switchable(station: &StationView) -> bool {
    matches!(station.kind, StationKind::Agent | StationKind::Project)
        && !station.by_user
        && station.session_id.is_none()
        && station.started_at.is_none()
        && station.completed_at.is_none()
        && station.report.is_none()
        && !matches!(station.state, StationState::Starting)
}

/// „Anbieter umstellen …“ (A7): setzt Modell oder Endpunkt-Modell aller noch nicht begonnenen, nicht
/// gesperrten Stationen im Umfang; die übrigen bleiben. „Wie geplant“ stellt zurück, was der Plan nannte.
pub fn switch_provider(
    app: &AppHandle,
    implementation_id: &str,
    request: &ProviderSwitch,
) -> Result<ProviderSwitched, CommandError> {
    let registry = app.state::<SessionRegistry>();
    let outcome = switch_in(&registry, implementation_id, request)?;
    announce(app, &registry.implementation_view(implementation_id)?);
    Ok(outcome)
}

/// `switch_provider` ohne Ereignis.
pub(super) fn switch_in(
    registry: &SessionRegistry,
    implementation_id: &str,
    request: &ProviderSwitch,
) -> Result<ProviderSwitched, CommandError> {
    let view = registry.implementation_view(implementation_id)?;
    if let ProviderTarget::Endpoint { endpoint } = &request.target {
        registry.check_endpoint_offered(endpoint)?;
    }
    if let Some(key) = &request.lane
        && !view
            .phases
            .iter()
            .any(|phase: &PhaseView| phase.key == *key)
    {
        return Err(CommandError::Implementation(format!(
            "lane: Lane „{key}“ gibt es nicht."
        )));
    }
    let rows = registry.station_rows(&view.id)?;
    let mut outcome = ProviderSwitched::default();
    for phase in &view.phases {
        if request
            .lane
            .as_deref()
            .is_some_and(|key: &str| key != phase.key)
        {
            continue;
        }
        for station in &phase.stations {
            let row = rows.iter().find(|row: &&StationRow| row.id == station.id);
            let is_stored = match row {
                Some(row) if is_switchable(station) => {
                    let (model, endpoint, planned) = switched_values(row, &request.target);
                    registry.store_station_provider(
                        &station.id,
                        model.as_ref(),
                        endpoint.as_ref(),
                        planned.as_ref(),
                    )?
                }
                _ => false,
            };
            if is_stored {
                outcome.switched.push(station.plan_id.clone());
            } else {
                outcome.kept.push(station.plan_id.clone());
            }
        }
    }
    Ok(outcome)
}

/// Modell, Endpunkt-Modell und gemerkter Plan der Station nach dem Umstellen. Der Plan wird einmal
/// gemerkt, bei der ersten Umstellung; „wie geplant“ gibt ihn zurück und löscht ihn.
fn switched_values(
    row: &StationRow,
    target: &ProviderTarget,
) -> (
    Option<ModelId>,
    Option<EndpointChoice>,
    Option<PlannedProvider>,
) {
    let current = || PlannedProvider {
        model: row.model,
        endpoint: row.endpoint.clone(),
    };
    match target {
        ProviderTarget::Planned => match &row.planned {
            Some(planned) => (planned.model, planned.endpoint.clone(), None),
            None => (row.model, row.endpoint.clone(), None),
        },
        ProviderTarget::Claude { model } => (
            Some(*model),
            None,
            row.planned.clone().or_else(|| Some(current())),
        ),
        ProviderTarget::Endpoint { endpoint } => (
            None,
            Some(endpoint.clone()),
            row.planned.clone().or_else(|| Some(current())),
        ),
    }
}

/// „Mit Claude wiederholen“ (V7a) an einer Endpunkt-Station mit Fehler, Startfehler oder Zugende ohne
/// Meldung: Die Station startet neu als Claude-Session (Modell und Denkaufwand nach der allgemeinen
/// Regel) mit demselben Auftrag; die alte Session bleibt. Die erste Nachricht trägt die Übergabe:
/// Endpunkt, Modell, Nummer und Ausgang der alten Session, ihre Changes (ADR 014), ihr TL;DR und den
/// Hinweis, sie mit den Session-Werkzeugen nachzulesen. Ein Startfehler hat keine alte Session und
/// keine Übergabe. Blockiert bis `TLDR_TIMEOUT` (Haiku); der Befehl ruft es mit `spawn_blocking`.
pub fn retry_with_claude(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
) -> Result<(), CommandError> {
    let registry = app.state::<SessionRegistry>();
    let view = registry.implementation_view(implementation_id)?;
    let (_, station) = station_in(&view, station_id)?;
    let plan = plan_retry(&registry, station)?;
    let handoff = retry_handoff(app, &registry, station, &plan)?;
    // Während Haiku lief, kann die alte Session fortgesetzt worden sein: noch einmal prüfen.
    let view = registry.implementation_view(implementation_id)?;
    if plan_retry(&registry, station_in(&view, station_id)?.1)? != plan {
        return Err(CommandError::Implementation(
            "Die Station hat sich während der Übergabe geändert.".to_owned(),
        ));
    }
    // Das Zurücksetzen trägt den geprüften Stand als Bedingung: Ein zweiter Aufruf ändert nichts.
    let seen_session = match &plan {
        RetryPlan::StartError => None,
        RetryPlan::Session { session_id, .. } => Some(session_id.as_str()),
    };
    if !registry.reset_station_for_retry(station_id, seen_session)? {
        return Err(CommandError::Implementation(
            "Die Station ist gemeldet, fertig oder wird schon wiederholt.".to_owned(),
        ));
    }
    if let Some(session_id) = seen_session {
        registry.announce_released(app, session_id)?;
    }
    announce(app, &registry.implementation_view(implementation_id)?);
    start::start_now_with(
        app,
        implementation_id,
        station_id,
        Some(&ClaudeRetry { handoff }),
    )
}

/// Woher die Wiederholung ihre Übergabe nimmt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RetryPlan {
    /// Startfehler: keine alte Session, keine Übergabe.
    StartError,
    /// Die Session lief auf dem Endpunkt und endete mit Fehler oder ohne Meldung.
    Session {
        session_id: String,
        choice: EndpointChoice,
        outcome: &'static str,
    },
}

/// Prüft, dass die Station wiederholbar ist: eine Agenten-Station auf einem Endpunkt, weder gemeldet noch
/// fertig, mit Startfehler, Fehler oder Zugende ohne Meldung.
pub(super) fn plan_retry(
    registry: &SessionRegistry,
    station: &StationView,
) -> Result<RetryPlan, CommandError> {
    let refuse = |reason: &str| Err(CommandError::Implementation(reason.to_owned()));
    if station.kind != StationKind::Agent || station.by_user {
        return refuse("Nur eine Agenten-Station lässt sich mit Claude wiederholen.");
    }
    if station.completed_at.is_some() || station.report.is_some() {
        return refuse("Die Station ist schon gemeldet oder fertig.");
    }
    let Some(session_id) = station.session_id.as_deref() else {
        let types: Vec<AgentType> = registry.agent_types()?;
        let planned = start::start_endpoint(&types, station);
        let on_default = matches!(registry.new_session_provider()?, Provider::Endpoint(_));
        if station.start_error.is_some() && (planned.is_some() || on_default) {
            return Ok(RetryPlan::StartError);
        }
        return refuse("Die Station lief nicht auf einem Endpunkt und hat keinen Startfehler.");
    };
    let Some(choice) = registry.endpoint_of(session_id)? else {
        return refuse("Die Session lief nicht auf einem Endpunkt.");
    };
    let outcome = match station.state {
        StationState::Error => "mit einem Fehler",
        StationState::WaitsForYou => "ohne Meldung",
        _ => return refuse("Die Session läuft noch oder hat gemeldet."),
    };
    Ok(RetryPlan::Session {
        session_id: session_id.to_owned(),
        choice,
        outcome,
    })
}

/// Die Zeilen der Übergabe in der ersten Nachricht; leer bei einem Startfehler.
fn retry_handoff(
    app: &AppHandle,
    registry: &SessionRegistry,
    station: &StationView,
    plan: &RetryPlan,
) -> Result<Vec<String>, CommandError> {
    let RetryPlan::Session {
        session_id,
        choice,
        outcome,
    } = plan
    else {
        return Ok(Vec::new());
    };
    let number = station.session_number.unwrap_or_default();
    let tldr = registry
        .handoff_tldr(app, session_id)
        .unwrap_or_else(|reason: String| format!("keine ({reason})"));
    Ok(handoff_lines(
        &place_of(&registry.endpoint_list()?, choice),
        number,
        outcome,
        &changes_summary(registry, session_id),
        &tldr,
    ))
}

/// „dem Endpunkt „GPU-Server“ mit dem Modell „Qwen3““, auch wenn es den Endpunkt nicht mehr gibt.
pub(super) fn place_of(endpoints: &[Endpoint], choice: &EndpointChoice) -> String {
    match endpoints
        .iter()
        .find(|endpoint: &&Endpoint| endpoint.id == choice.endpoint_id)
    {
        Some(endpoint) => format!(
            "dem Endpunkt „{}“ mit dem Modell „{}“",
            endpoint.name, choice.model
        ),
        None => format!(
            "einem Endpunkt, den es nicht mehr gibt, mit dem Modell „{}“",
            choice.model
        ),
    }
}

/// Was die erste Nachricht der Wiederholung nach dem Auftrag trägt (V7a): Endpunkt und Modell, Nummer und
/// Ausgang der alten Session, ihre Changes, ihre Kurzfassung und der Hinweis zum Nachlesen; kein Verlauf.
pub(super) fn handoff_lines(
    place: &str,
    number: u32,
    outcome: &str,
    changes: &str,
    tldr: &str,
) -> Vec<String> {
    vec![
        "---".to_owned(),
        format!("Diese Station lief zuerst auf {place} (Session #{number}) und endete {outcome}."),
        format!("Changes von #{number} (vom Verwalter ermittelt): {changes}"),
        format!("Kurzfassung von #{number}: {tldr}"),
        format!(
            "Prüfe den Stand, bevor du weitermachst; #{number} liest du mit den Session-Werkzeugen \
             nach, etwa mit verwalter_get_session_tldr."
        ),
    ]
}

/// „2 Commits, 5 Dateien, 1 nicht committet“ nach ADR 014; ein Satz, wo sie sich nicht ermitteln lassen.
fn changes_summary(registry: &SessionRegistry, session_id: &str) -> String {
    let Ok(input) = registry.changes_input(session_id, ChangesReach::Session) else {
        return "nicht ermittelt".to_owned();
    };
    let loaded = changes::load(&input);
    let commits: u32 = loaded
        .repositories
        .iter()
        .map(|repository| repository.commit_count)
        .sum();
    let files = loaded
        .repositories
        .iter()
        .flat_map(|repository| repository.files.iter())
        .count();
    let uncommitted = loaded
        .repositories
        .iter()
        .flat_map(|repository| repository.files.iter())
        .filter(|file| file.uncommitted.is_some())
        .count();
    format!("{commits} Commits, {files} Dateien, {uncommitted} nicht committet")
}
