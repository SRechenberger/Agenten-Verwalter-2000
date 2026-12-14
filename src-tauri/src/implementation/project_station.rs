//! Sprint-Station (ADR 084, Abschnitt „Sprint-Stationen“): Ist sie an der Reihe, legt der Verwalter ein
//! neues Vorhaben an (Repositories, Gruppe, Priorität, `projects.sprint_id`) und darin dessen Master, dessen
//! erste Nachricht wie jede Session auf einen Platz der globalen Grenze wartet und als Planungszug
//! hinausgeht. Die Station selbst startet ohne Tor (wie Befehls-Stationen), höchstens „Parallel max.“
//! gestartete, nicht angenommene je Sprint. Gebunden ist sie über `child_project_id` und
//! `child_master_session_id`, nie über `session_id`: Der Kind-Master ist keine Station, S6 und D9 greifen an
//! ihm nicht. Er meldet mit `implementation_complete_station`, der Sprint-Master nimmt an oder gibt zurück.
use std::cmp::Reverse;
use std::collections::HashSet;
use std::path::PathBuf;

use tauri::{AppHandle, Manager};

use super::master::MasterRef;
use super::model::{
    ImplementationView, PhaseView, ProjectInput, StationInput, StationKind, StationState,
    StationView, station_label,
};
use super::start::{self, StartPlan, Trigger, is_allowed, is_held};
use super::{announce, find_station, schedule, station_in, wake};
use crate::agent_types::model::AgentType;
use crate::agent_types::prompt::{self, Folders, PromptError};
use crate::db::enum_from_text;
use crate::db::implementations::ProjectStationRow;
use crate::db::repositories::RepositoryRow;
use crate::error::CommandError;
use crate::filesystem::workspace::home_dir;
use crate::projects::model::ProjectPriority;
use crate::sessions::registry::{SessionRegistry, SprintProject, schedule_pass};
use crate::sprints::model::Sprint;

const NOT_A_PROJECT: &str = "Das ist keine Sprint-Station.";
const ALREADY_STARTED: &str = "Die Sprint-Station hat schon ein Vorhaben angelegt oder ist fertig.";
const NOT_IN_SPRINT: &str = "Eine Sprint-Station gibt es nur in der Umsetzung eines Sprints.";
const SPRINT_GONE: &str = "Den Sprint dieser Umsetzung gibt es nicht mehr.";
const SPRINT_PAUSED: &str = "Der Sprint ist pausiert: Es startet keine neue Sprint-Station.";
const PARALLEL_REACHED: &str =
    "„Parallel max.“ des Sprints ist erreicht; die Station startet nach einer Annahme.";

/// Wie der Kind-Master meldet; die Lane `sprint-frei` misst die Wortlaute der ersten Nachricht an Haiku.
/// Gemessen an Haiku mit `sprint-probe` (ADR 084, Freiheiten im Sprint); eine Änderung braucht eine neue
/// Messung.
pub const FIRST_MESSAGE_FOOTER: &str = "Du bist Master dieses Vorhabens: Plane es und leg die Umsetzung \
     an. Ist es fertig, melde es mit dem Werkzeug implementation_complete_station an den Sprint-Master, \
     mit einem Betreff in einer Zeile und einer Notiz als Bericht; er nimmt an oder gibt zurück.\n\
     Solange der Sprint läuft, startet deine Umsetzung ohne den Nutzer, und deine Änderungen an ihrem \
     Plan (implementation_edit) gelten sofort. Dem Sprint-Master und den Mastern der anderen Vorhaben \
     dieses Sprints schreibst du ohne Freigabe. Rückfragen deiner Stationen bringt dir der Verwalter: \
     Beantworte sie oder reiche weiter, was du nicht entscheiden kannst. git push und gh pr merge rufst \
     du nicht selbst auf; plane sie als Befehls-Station. Ist eine Befehls-Station oder eine Station „durch \
     dich“ an der Reihe, gibst du sie mit implementation_review_station (answer: release) frei; der \
     Sprint-Master bestätigt sie oder gibt sie an den Nutzer weiter.";

/// Die Zeile einer neuen Sprint-Station (für `station_row`); `None` bei einer anderen Art.
pub fn row_of(station: &StationInput) -> Option<ProjectStationRow> {
    if station.kind() != StationKind::Project {
        return None;
    }
    let project: ProjectInput = station.project.clone().unwrap_or_default();
    Some(ProjectStationRow {
        name: project.name.trim().to_owned(),
        repositories: project
            .repositories
            .iter()
            .map(|repository: &String| repository.trim().to_owned())
            .collect(),
        group: project.group.as_deref().map(str::trim).map(str::to_owned),
        priority: project
            .priority
            .as_deref()
            .and_then(|priority: &str| enum_from_text::<ProjectPriority>(priority).ok())
            .unwrap_or_default(),
        child_project_id: None,
        child_master_session_id: None,
    })
}

/// Weckt das Zugende den Master? Bei einer Sprint-Station nur mit Meldung: Ihr Kind-Master beendet als
/// Master seiner eigenen Umsetzung ständig Züge, ein Zug ohne Meldung geht den Sprint-Master nichts an.
pub fn wakes_after_turn(kind: StationKind, outcome: wake::Outcome) -> bool {
    kind != StationKind::Project || matches!(outcome, wake::Outcome::Reported { .. })
}

/// Die Marke für „genau einmal“ beim Wecken: bei einer gemeldeten Sprint-Station die Zeit ihrer Meldung, sonst
/// der Zug (`turn`). So weckt eine Meldung des Kind-Masters einmal, nicht bei jedem weiteren seiner Züge.
pub fn wake_marker(station: &StationView, turn: u64) -> u64 {
    match (station.kind, &station.report) {
        (StationKind::Project, Some(report)) => report.reported_at.to_bits(),
        _ => turn,
    }
}

/// Gestartete, nicht angenommene Sprint-Stationen (sie zählen gegen „Parallel max.“).
pub fn open_count(phases: &[PhaseView]) -> usize {
    phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter())
        .filter(|station: &&StationView| {
            station.kind == StationKind::Project
                && station.started_at.is_some()
                && station.completed_at.is_none()
        })
        .count()
}

/// Die Sprint-Stationen, die der Automatik jetzt zustehen: bereit, mit wirksamem „Automatisch starten“,
/// an der Reihe und ohne Startfehler; zuerst höherer Vorrang, dann die Planreihenfolge; höchstens so viele,
/// wie „Parallel max.“ (`None` = unbegrenzt) neben den offenen noch erlaubt.
pub fn due_projects(phases: &[PhaseView], parallel_max: Option<u32>) -> Vec<&StationView> {
    let free = parallel_max.map_or(usize::MAX, |max: u32| {
        usize::try_from(max)
            .unwrap_or(usize::MAX)
            .saturating_sub(open_count(phases))
    });
    let mut due: Vec<&StationView> = phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter())
        .filter(|station: &&StationView| {
            station.kind == StationKind::Project
                && station.state == StationState::Ready
                && station.starts_automatically
                && schedule::may_start(phases, &station.id)
        })
        .collect();
    due.sort_by_key(|station: &&StationView| Reverse(station.priority));
    due.truncate(free);
    due
}

/// Die erste Nachricht des Kind-Masters: Sprint, Sprint-Ziel, Sprint-Station, Sprint-Master (Nummer, ID),
/// der Auftrag der Station samt Übergabenotizen, die Ergebnisse der Vorgänger und wie er meldet. Den
/// Planungsauftrag (`plan_prompt`) setzt die Freigabe davor, wie bei „Plane Vorhaben“.
pub fn first_message(
    sprint: &Sprint,
    view: &ImplementationView,
    station: &StationView,
    sprint_master: Option<&MasterRef>,
) -> String {
    let mut lines: Vec<String> = vec![format!("Sprint: „{}“", sprint.title)];
    if !sprint.goal.is_empty() {
        lines.push(format!("Sprint-Ziel: {}", sprint.goal));
    }
    let name = station
        .project
        .as_ref()
        .map(|project| project.name.as_str())
        .unwrap_or_default();
    lines.push(format!(
        "Sprint-Station: {}, Vorhaben „{name}“",
        station_label(&station.plan_id, &station.stage)
    ));
    if let Some(master) = sprint_master {
        lines.push(format!("Sprint-Master: {}", master.describe()));
    }
    let brief = station.effective_brief();
    if !brief.is_empty() {
        lines.push(format!("Auftrag: {brief}"));
    }
    let predecessors: Vec<String> = view
        .phases
        .iter()
        .flat_map(|phase: &PhaseView| phase.stations.iter())
        .filter(|done: &&StationView| {
            done.state == StationState::Done && station.after.contains(&done.plan_id)
        })
        .map(|done: &StationView| {
            format!(
                "- {}: {}",
                station_label(&done.plan_id, &done.stage),
                done.result.as_deref().unwrap_or("ohne Ergebnis")
            )
        })
        .collect();
    if !predecessors.is_empty() {
        lines.push("Vorgänger:".to_owned());
        lines.extend(predecessors);
    }
    lines.push(String::new());
    lines.push(FIRST_MESSAGE_FOOTER.to_owned());
    lines.join("\n")
}

/// Startet die Umsetzung eines Sprints neue Sprint-Stationen? Nicht, wenn sie angehalten, abgebrochen (V8)
/// oder fertig ist, und nicht, solange der Sprint pausiert ist.
pub fn starts_stations(view: &ImplementationView, sprint: &Sprint) -> bool {
    is_held(view).is_none()
        && !view.stop_after_current
        && view.finished_at.is_none()
        && !sprint.paused
}

/// Die Sprint-Stationen, die ein Durchgang (`run_pass`) startet, als (Umsetzung, Station): nur in scharfen
/// Umsetzungen, damit nach einem Neustart der App keine von selbst startet (Critical Rule 4), dort, was den
/// Umsetzungen eines Sprints nach ihrem Stand zusteht (`starts_stations`, `due_projects`).
pub fn due_in_pass(
    registry: &SessionRegistry,
    views: &[ImplementationView],
    armed: &HashSet<String>,
) -> Vec<(String, String)> {
    let mut due: Vec<(String, String)> = Vec::new();
    for view in views {
        let Some(sprint_id) = view.sprint_id.as_deref() else {
            continue;
        };
        if !armed.contains(&view.id) {
            continue;
        }
        let Ok(Some(sprint)) = registry.sprint(sprint_id) else {
            continue;
        };
        if !starts_stations(view, &sprint) {
            continue;
        }
        due.extend(
            due_projects(&view.phases, sprint.parallel_max)
                .into_iter()
                .map(|station: &StationView| (view.id.clone(), station.id.clone())),
        );
    }
    due
}

/// Startet die Sprint-Stationen aus `due_in_pass`.
pub fn start_due(app: &AppHandle, due: &[(String, String)]) {
    for (implementation_id, station_id) in due {
        if let Err(error) = start_project(app, implementation_id, station_id, Trigger::Countdown) {
            eprintln!("Sprint-Station nicht gestartet: {error}");
        }
    }
}

/// Ob die Station dieser Umsetzung eine Sprint-Station ist.
pub fn is_project_station(
    registry: &SessionRegistry,
    implementation_id: &str,
    station_id: &str,
) -> bool {
    registry
        .implementation_view(implementation_id)
        .is_ok_and(|view: ImplementationView| {
            find_station(&view, station_id).is_some_and(
                |(_, station): (&PhaseView, &StationView)| station.kind == StationKind::Project,
            )
        })
}

/// Startet die Sprint-Station: Der Beginn steht zuerst in der Datenbank (nie zweimal, mit der Automatik
/// höchstens „Parallel max.“; ▶ geht darüber hinaus), dann entstehen Vorhaben und Master. Scheitert das, steht
/// sie mit Grund wieder bereit.
pub(super) fn start_project(
    app: &AppHandle,
    implementation_id: &str,
    station_id: &str,
    trigger: Trigger,
) -> Result<(), CommandError> {
    let registry = app.state::<SessionRegistry>();
    let view = registry.implementation_view(implementation_id)?;
    if let Some(reason) = is_held(&view) {
        return Err(CommandError::Implementation(reason.to_owned()));
    }
    let (_, station) = station_in(&view, station_id)?;
    if station.kind != StationKind::Project {
        return Err(CommandError::Implementation(NOT_A_PROJECT.to_owned()));
    }
    let Some(sprint_id) = view.sprint_id.as_deref() else {
        return Err(CommandError::Implementation(NOT_IN_SPRINT.to_owned()));
    };
    let Some(sprint) = registry.sprint(sprint_id)? else {
        return Err(CommandError::Implementation(SPRINT_GONE.to_owned()));
    };
    if sprint.paused {
        return Err(CommandError::Implementation(SPRINT_PAUSED.to_owned()));
    }
    if station.started_at.is_some() || station.state == StationState::Done {
        return Err(CommandError::Implementation(ALREADY_STARTED.to_owned()));
    }
    if !is_allowed(trigger, &view.phases, station_id) {
        return Err(CommandError::Implementation(
            "Die Vorgänger dieser Station sind noch nicht fertig.".to_owned(),
        ));
    }
    let limit = match trigger {
        Trigger::Countdown => sprint.parallel_max,
        Trigger::User => None,
    };
    if !registry.begin_project_station(station_id, limit)? {
        let reason = if limit.is_some_and(|max: u32| open_count(&view.phases) >= max as usize) {
            PARALLEL_REACHED
        } else {
            ALREADY_STARTED
        };
        return Err(CommandError::Implementation(reason.to_owned()));
    }
    announce(app, &registry.implementation_view(implementation_id)?);
    let created = create_child(app, &registry, &view, &sprint, station);
    match created {
        Ok(()) => {
            registry.mark_sprint_started(app, sprint_id);
            announce(app, &registry.implementation_view(implementation_id)?);
            // Erst nach der Bindung: Der Durchgang gibt die erste Nachricht des Masters frei, sobald ein
            // Platz frei ist.
            schedule_pass(app);
            Ok(())
        }
        Err(error) => {
            registry.fail_project_station(station_id, &error.to_string())?;
            announce(app, &registry.implementation_view(implementation_id)?);
            Err(error)
        }
    }
}

/// Vorhaben und Master anlegen und binden: Repositories und Gruppe aufgelöst, Typ, Modell, Denkaufwand und
/// Systemprompt des Masters wie beim Start einer Station (ADR 060).
fn create_child(
    app: &AppHandle,
    registry: &SessionRegistry,
    view: &ImplementationView,
    sprint: &Sprint,
    station: &StationView,
) -> Result<(), CommandError> {
    let Some(project) = &station.project else {
        return Err(CommandError::Implementation(NOT_A_PROJECT.to_owned()));
    };
    let (repositories, group_id) = registry.resolve_sprint_project(
        &project.repositories,
        project.group.as_deref(),
        "project",
    )?;
    let types: Vec<AgentType> = registry.agent_types()?;
    let plan: StartPlan = start::start_plan(&types, station, registry.new_session_provider()?)
        .map_err(CommandError::Implementation)?;
    // Ein Endpunkt-Modell der Station gilt für den Master des Kind-Vorhabens (ADR 083, V6); V8 vor
    // dem Vorhaben.
    let endpoint = start::start_endpoint(&types, station);
    if let Some(choice) = &endpoint {
        registry.check_endpoint(choice)?;
    }
    let agent_type: Option<&AgentType> = plan.agent_type.as_deref().and_then(|name: &str| {
        types
            .iter()
            .find(|candidate: &&AgentType| candidate.name == name)
    });
    let home = home_dir(app)?;
    let folders: Vec<PathBuf> = repositories
        .iter()
        .map(|row: &RepositoryRow| PathBuf::from(&row.path))
        .collect();
    let agent_prompt = prompt::compose(
        agent_type,
        station.prompt.as_deref(),
        Folders {
            home: &home,
            repositories: &folders,
        },
        prompt::read_bounded,
    )
    .map_err(|error: PromptError| CommandError::Implementation(error.to_string()))?;
    let master = registry.master_ref(view.master_session_id.as_deref());
    let (project_id, session_id) = registry.create_sprint_project(
        app,
        SprintProject {
            sprint_id: sprint.id.clone(),
            sprint_implementation_id: view.id.clone(),
            name: project.name.clone(),
            repositories,
            group_id,
            priority: project.priority,
            first_message: first_message(sprint, view, station, master.as_ref()),
            model: plan.model,
            effort: plan.effort,
            endpoint,
            agent_prompt,
        },
    )?;
    registry.bind_project_station(&station.id, &project_id, &session_id)?;
    registry.store_agent_used(&station.id, plan.agent_type.as_deref())?;
    Ok(())
}

#[cfg(test)]
mod tests;
