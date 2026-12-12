//! Tabellen `implementations`, `implementation_phases`, `implementation_stations` und
//! `implementation_changes` (ADR 048). Der Zustand einer Station steht hier nicht: er folgt aus
//! ihrer Session.
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::agent_types::name_key;
use crate::agents::event::{Effort, ModelId};
use crate::db::{enum_from_text, enum_to_text, session_inbox};
use crate::endpoints::model::EndpointChoice;
use crate::error::CommandError;
use crate::implementation::edit::EditedPlan;
use std::collections::BTreeMap;

use crate::implementation::model::{
    BriefChange, OnError, PhaseMark, PredecessorsMay, StationKind, StationOptions, StationSettings,
    StationWorktree,
};
use crate::implementation::schedule;
use crate::projects::model::ProjectPriority;
use crate::worktrees::model::WorktreeAccess;

#[derive(Debug, Clone)]
pub struct ImplementationRow {
    pub id: String,
    /// Genau eines von `project_id` und `sprint_id` ist gesetzt (ADR 084): Die Umsetzung eines Sprints ist
    /// sein Plan und gehört zu keinem Vorhaben.
    pub project_id: Option<String>,
    pub sprint_id: Option<String>,
    pub name: String,
    pub source: String,
    pub created_by_session_id: Option<String>,
    /// Die Session, die die Umsetzung leitet und die Meldungen der Stationen entscheidet (ADR 070);
    /// anfangs der Ersteller, der Benutzer kann sie wechseln.
    pub master_session_id: Option<String>,
    pub created_at: f64,
    pub finished_at: Option<f64>,
    pub auto_start: bool,
    pub stop_after_current: bool,
    /// `PendingChange` als JSON.
    pub pending_change: Option<String>,
    /// „Automatisch fortsetzen“ nach aufgebrauchtem Kontingent (ADR 064).
    pub auto_resume: bool,
    /// Abgebrochen (ADR 066); dann ist auch `finished_at` gesetzt.
    pub cancelled_at: Option<f64>,
    /// `PendingCancel` als JSON.
    pub pending_cancel: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PhaseRow {
    pub id: String,
    pub implementation_id: String,
    pub position: u32,
    pub key: String,
    pub title: String,
    pub description: String,
    pub wave: Option<u32>,
    pub mark: Option<PhaseMark>,
}

#[derive(Debug, Clone)]
pub struct StationRow {
    pub id: String,
    pub phase_id: String,
    pub position: u32,
    pub stage: String,
    pub model: Option<ModelId>,
    /// Art der Station (ADR 073); die Quelle, nicht mehr die Spalte `by_user`.
    pub kind: StationKind,
    pub skill: Option<String>,
    pub brief: String,
    pub session_id: Option<String>,
    pub started_at: Option<f64>,
    pub completed_at: Option<f64>,
    pub result: Option<String>,
    /// Ausdrücklich genannter Agententyp (ADR 060).
    pub agent: Option<String>,
    /// Name des Typs, als der die Station gestartet ist.
    pub agent_used: Option<String>,
    /// Ausdrücklicher Denkaufwand der Station.
    pub effort: Option<Effort>,
    /// Zusatztext zum Systemprompt.
    pub prompt: Option<String>,
    /// Warum der letzte Start vor der Session scheiterte; hält den automatischen Start an.
    pub start_error: Option<String>,
    /// Auf der Karte angepasst (N15): Eine Plan-Änderung behält dann, was der Planer nicht nennt.
    pub edited: bool,
    /// Plan-Kennung, in der Umsetzung eindeutig (ADR 061).
    pub plan_id: String,
    /// Plan-Kennungen der Vorgänger; leer = Startstation. In der Datenbank als JSON-Liste.
    pub after: Vec<String>,
    /// Vorrang unter bereiten Stationen, höher zuerst.
    pub priority: i32,
    /// „Automatisch starten“ der Station; `None` = wie die Umsetzung (ADR 061, Station konfigurierbar).
    pub auto_start: Option<bool>,
    pub on_error: OnError,
    pub predecessors_may: PredecessorsMay,
    /// Änderungen am Auftrag durch Vorgänger, in ihrer Reihenfolge; in der Datenbank als JSON-Liste.
    pub brief_changes: Vec<BriefChange>,
    /// Neustarts nach einem Fehler, die „Bei Fehler“ schon verbraucht hat.
    pub restarts: u32,
    /// „Automatisch fortsetzen“ der Station; `None` = wie die Umsetzung (ADR 064).
    pub auto_resume: Option<bool>,
    /// Seit wann die Meldung beim Master liegt (ADR 070); `completed_at` heißt „angenommen“.
    pub reported_at: Option<f64>,
    /// `StoredReport` als JSON, bis der Master entscheidet; eine Rückgabe löscht sie.
    pub report: Option<String>,
    /// Rückgaben des Masters bisher (höchstens `model::MAX_RETURNS`).
    pub returns: u32,
    /// Der Master hat die Station „durch dich“ freigegeben.
    pub released_at: Option<f64>,
    /// Werte, die die Station mit ihrer Meldung hinterlässt (ADR 073); in der Datenbank als JSON-Objekt.
    pub vars: BTreeMap<String, String>,
    /// Schritte und Lauf einer Befehls-Station; `None` bei einer anderen Art.
    pub command: Option<CommandRow>,
    /// Empfänger, Vorlage und Ergebnis einer Station „Nachricht“; `None` bei einer anderen Art.
    pub message: Option<MessageRow>,
    /// Das Vorhaben einer Sprint-Station und ihre Bindung (ADR 084); `None` bei einer anderen Art.
    pub project: Option<ProjectStationRow>,
    /// Endpunkt-Modell der Station (ADR 083); schließt `model` aus.
    pub endpoint: Option<EndpointChoice>,
    /// Der geplante Anbieter, den „Anbieter umstellen“ vor der ersten Umstellung merkt (ADR 048, Nachtrag);
    /// in der Datenbank als JSON.
    pub planned: Option<PlannedProvider>,
    /// Der Worktree aus dem Plan (ADR 093); in der Datenbank als JSON.
    pub worktree: Option<StationWorktree>,
    /// `worktrees.id`, sobald die Station beim Start ihren Worktree hat.
    pub worktree_id: Option<i64>,
    /// Die Ordner aus dem Plan (ADR 094); in der Datenbank als JSON-Liste, `None` ohne Feld.
    pub folders: Option<Vec<String>>,
    /// Wann der Master die gescheiterte Station verworfen hat (Taiga 426), ms seit 1970; `None` = nicht verworfen.
    pub discarded_at: Option<f64>,
}

/// Modell oder Endpunkt-Modell, wie der Plan sie nannte, bevor „Anbieter umstellen“ sie ersetzte.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PlannedProvider {
    pub model: Option<ModelId>,
    pub endpoint: Option<EndpointChoice>,
}

/// Was eine Sprint-Station speichert (ADR 084): das Vorhaben, das sie anlegt, und danach die Bindung an
/// dieses Vorhaben und seinen Master. Die Bindung geht nie über `session_id` (S6, D9).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProjectStationRow {
    pub name: String,
    /// Pfade oder Namen bekannter Repositories; in der Datenbank als JSON-Liste.
    pub repositories: Vec<String>,
    /// Name einer Gruppe von Vorhaben.
    pub group: Option<String>,
    pub priority: ProjectPriority,
    pub child_project_id: Option<String>,
    pub child_master_session_id: Option<String>,
}

/// Was eine Station „Nachricht“ speichert (ADR 073, Nachtrag Taiga 133).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MessageRow {
    /// `master` oder die Plan-Kennung einer Station derselben Umsetzung.
    pub to: String,
    /// Die Vorlage (Mustache, Umfang V1).
    pub text: String,
    /// Der zugestellte Text, nach dem Lauf.
    pub sent: Option<String>,
    /// Grund des Fehlers.
    pub error: Option<String>,
}

/// Was eine Befehls-Station speichert (ADR 073).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandRow {
    /// Die Schritte der Vorlage; in der Datenbank als JSON-Liste.
    pub steps: Vec<String>,
    pub cwd: Option<String>,
    /// Der laufende Schritt, 1-basiert; `None`, solange keiner läuft.
    pub step: Option<u32>,
    /// Die letzten Zeilen der Ausgabe.
    pub output: Option<String>,
    /// Grund des Fehlers (`command::step_failed`, `REASON_*`).
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ChangeRow {
    pub id: String,
    pub implementation_id: String,
    pub session_id: Option<String>,
    pub at: f64,
    /// `ChangeSummary` als JSON.
    pub summary: String,
    pub after_station_id: Option<String>,
    pub stations_before: u32,
    pub stations_after: u32,
}

/// Eine Umsetzung mit allem, was an ihr hängt; Phasen und Stationen nach `position`.
#[derive(Debug, Clone)]
pub struct StoredImplementation {
    pub row: ImplementationRow,
    pub phases: Vec<PhaseRow>,
    pub stations: Vec<StationRow>,
    pub changes: Vec<ChangeRow>,
}

const IMPLEMENTATION_COLUMNS: &str = "id, project_id, name, source, created_by_session_id, \
     created_at, finished_at, auto_start, stop_after_current, pending_change, auto_resume, \
     cancelled_at, pending_cancel, master_session_id, sprint_id";
const PHASE_COLUMNS: &str = "id, implementation_id, position, key, title, description, wave, mark";
/// Die Reihenfolge muss mit `StoredStation::read` übereinstimmen.
const STATION_COLUMNS: &str = "s.id, s.phase_id, s.position, s.stage, s.model, s.kind, \
     s.skill, s.brief, s.session_id, s.started_at, s.completed_at, s.result, s.agent, \
     s.agent_used, s.effort, s.prompt, s.start_error, s.edited, s.plan_id, s.after_ids, s.priority, \
     s.auto_start, s.on_error, s.predecessors_may, s.brief_changes, s.restarts, s.auto_resume, \
     s.reported_at, s.report, s.returns, s.released_at, s.command, s.cwd, s.vars, s.step, s.output, \
     s.command_error, s.message_to, s.message_text, s.message_sent, s.message_error, \
     s.project_name, s.project_repositories, s.project_group, s.project_priority, \
     s.child_project_id, s.child_master_session_id, s.endpoint_id, s.endpoint_model, s.planned_provider, \
     s.worktree, s.worktree_id, s.folders, s.discarded_at";

/// Legt die Umsetzung mit ihren Phasen und Stationen in einem Zug an.
pub fn insert(
    connection: &mut Connection,
    row: &ImplementationRow,
    phases: &[PhaseRow],
    stations: &[StationRow],
) -> Result<(), CommandError> {
    let transaction = connection.transaction()?;
    transaction.execute(
        &format!(
            "INSERT INTO implementations ({IMPLEMENTATION_COLUMNS}) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)"
        ),
        params![
            row.id,
            row.project_id,
            row.name,
            row.source,
            row.created_by_session_id,
            row.created_at,
            row.finished_at,
            row.auto_start,
            row.stop_after_current,
            row.pending_change,
            row.auto_resume,
            row.cancelled_at,
            row.pending_cancel,
            row.master_session_id,
            row.sprint_id,
        ],
    )?;
    insert_phases(&transaction, phases, stations)?;
    transaction.commit()?;
    Ok(())
}

fn insert_phases(
    connection: &Connection,
    phases: &[PhaseRow],
    stations: &[StationRow],
) -> Result<(), CommandError> {
    for phase in phases {
        connection.execute(
            &format!(
                "INSERT INTO implementation_phases ({PHASE_COLUMNS}) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"
            ),
            params![
                phase.id,
                phase.implementation_id,
                phase.position,
                phase.key,
                phase.title,
                phase.description,
                phase.wave,
                phase.mark.as_ref().map(enum_to_text).transpose()?,
            ],
        )?;
    }
    for station in stations {
        connection.execute(
            "INSERT INTO implementation_stations (id, phase_id, position, stage, model, kind, \
                 skill, brief, session_id, started_at, completed_at, result, agent, agent_used, \
                 effort, prompt, start_error, edited, plan_id, after_ids, priority, auto_start, \
                 on_error, predecessors_may, brief_changes, restarts, auto_resume, reported_at, \
                 report, returns, released_at, command, cwd, vars, step, output, command_error, \
                 message_to, message_text, message_sent, message_error, project_name, \
                 project_repositories, project_group, project_priority, child_project_id, \
                 child_master_session_id, endpoint_id, endpoint_model, planned_provider, worktree, \
                 worktree_id, folders, discarded_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, \
                 ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33, ?34, ?35, \
                 ?36, ?37, ?38, ?39, ?40, ?41, ?42, ?43, ?44, ?45, ?46, ?47, ?48, ?49, ?50, ?51, ?52, ?53, ?54)",
            params![
                station.id,
                station.phase_id,
                station.position,
                station.stage,
                station.model.as_ref().map(enum_to_text).transpose()?,
                enum_to_text(&station.kind)?,
                station.skill,
                station.brief,
                station.session_id,
                station.started_at,
                station.completed_at,
                station.result,
                station.agent,
                station.agent_used,
                station.effort.as_ref().map(enum_to_text).transpose()?,
                station.prompt,
                station.start_error,
                station.edited,
                station.plan_id,
                after_json(&station.after)?,
                station.priority,
                station.auto_start,
                enum_to_text(&station.on_error)?,
                enum_to_text(&station.predecessors_may)?,
                changes_json(&station.brief_changes)?,
                station.restarts,
                station.auto_resume,
                station.reported_at,
                station.report,
                station.returns,
                station.released_at,
                station.command.as_ref().map(|command: &CommandRow| after_json(&command.steps)).transpose()?,
                station.command.as_ref().and_then(|command: &CommandRow| command.cwd.clone()),
                vars_json(&station.vars)?,
                station.command.as_ref().and_then(|command: &CommandRow| command.step),
                station.command.as_ref().and_then(|command: &CommandRow| command.output.clone()),
                station.command.as_ref().and_then(|command: &CommandRow| command.error.clone()),
                station.message.as_ref().map(|message: &MessageRow| message.to.clone()),
                station.message.as_ref().map(|message: &MessageRow| message.text.clone()),
                station.message.as_ref().and_then(|message: &MessageRow| message.sent.clone()),
                station.message.as_ref().and_then(|message: &MessageRow| message.error.clone()),
                station.project.as_ref().map(|project: &ProjectStationRow| project.name.clone()),
                station.project.as_ref().map(|project: &ProjectStationRow| after_json(&project.repositories)).transpose()?,
                station.project.as_ref().and_then(|project: &ProjectStationRow| project.group.clone()),
                station.project.as_ref().map(|project: &ProjectStationRow| enum_to_text(&project.priority)).transpose()?,
                station.project.as_ref().and_then(|project: &ProjectStationRow| project.child_project_id.clone()),
                station.project.as_ref().and_then(|project: &ProjectStationRow| project.child_master_session_id.clone()),
                station.endpoint.as_ref().map(|choice: &EndpointChoice| choice.endpoint_id.clone()),
                station.endpoint.as_ref().map(|choice: &EndpointChoice| choice.model.clone()),
                planned_json(station.planned.as_ref())?,
                worktree_json(station.worktree.as_ref())?,
                station.worktree_id,
                folders_json(station.folders.as_deref())?,
                station.discarded_at,
            ],
        )?;
    }
    Ok(())
}

fn worktree_json(worktree: Option<&StationWorktree>) -> Result<Option<String>, CommandError> {
    worktree
        .map(|worktree: &StationWorktree| {
            serde_json::to_string(worktree)
                .map_err(|error| CommandError::Database(error.to_string()))
        })
        .transpose()
}

fn folders_json(folders: Option<&[String]>) -> Result<Option<String>, CommandError> {
    folders
        .map(|folders: &[String]| {
            serde_json::to_string(folders)
                .map_err(|error| CommandError::Database(error.to_string()))
        })
        .transpose()
}

fn vars_json(vars: &BTreeMap<String, String>) -> Result<Option<String>, CommandError> {
    if vars.is_empty() {
        return Ok(None);
    }
    serde_json::to_string(vars)
        .map(Some)
        .map_err(|error| CommandError::Database(error.to_string()))
}

fn after_json(after: &[String]) -> Result<String, CommandError> {
    serde_json::to_string(after).map_err(|error| CommandError::Database(error.to_string()))
}

fn changes_json(changes: &[BriefChange]) -> Result<String, CommandError> {
    serde_json::to_string(changes).map_err(|error| CommandError::Database(error.to_string()))
}

/// Alle Umsetzungen, neueste zuerst.
pub fn load_all(connection: &Connection) -> Result<Vec<StoredImplementation>, CommandError> {
    let mut statement = connection.prepare(&format!(
        "SELECT {IMPLEMENTATION_COLUMNS} FROM implementations ORDER BY created_at DESC"
    ))?;
    let rows: Vec<ImplementationRow> = statement
        .query_map([], read_implementation)?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|row: ImplementationRow| load_parts(connection, row))
        .collect()
}

/// `None`, wenn es die Umsetzung nicht gibt.
pub fn load(
    connection: &Connection,
    id: &str,
) -> Result<Option<StoredImplementation>, CommandError> {
    let row = connection
        .query_row(
            &format!("SELECT {IMPLEMENTATION_COLUMNS} FROM implementations WHERE id = ?1"),
            params![id],
            read_implementation,
        )
        .optional()?;
    row.map(|row: ImplementationRow| load_parts(connection, row))
        .transpose()
}

/// Das Vorhaben einer Umsetzung; `None`, wenn es sie nicht gibt oder sie zu einem Sprint gehört.
pub fn project_of(connection: &Connection, id: &str) -> Result<Option<String>, CommandError> {
    let project_id: Option<Option<String>> = connection
        .query_row(
            "SELECT project_id FROM implementations WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(project_id.flatten())
}

/// Die unfertige Umsetzung, die die Session als Master führt (ADR 076); es gibt höchstens eine (Index
/// `implementations_one_unfinished_per_master`). `except` nimmt eine Umsetzung aus, für den Masterwechsel.
pub fn unfinished_led_by(
    connection: &Connection,
    session_id: &str,
    except: Option<&str>,
) -> Result<Option<(String, String)>, CommandError> {
    let found = connection
        .query_row(
            "SELECT id, name FROM implementations \
             WHERE master_session_id = ?1 AND finished_at IS NULL AND id IS NOT ?2 \
             ORDER BY created_at DESC LIMIT 1",
            params![session_id, except],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(found)
}

/// Die neueste Umsetzung ohne Ende (weder fertig noch abgebrochen; ein Abbruch setzt auch `finished_at`),
/// die die Session als Master führt (ADR 048, ADR 070).
pub fn latest_open_led_by(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<String>, CommandError> {
    let found = connection
        .query_row(
            "SELECT id FROM implementations WHERE master_session_id = ?1 \
             AND finished_at IS NULL AND cancelled_at IS NULL \
             ORDER BY created_at DESC LIMIT 1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found)
}

/// Die zuletzt angelegte Umsetzung, die die Session als Master führt, auch eine fertige oder abgebrochene.
pub fn latest_led_by(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<String>, CommandError> {
    let found = connection
        .query_row(
            "SELECT id FROM implementations WHERE master_session_id = ?1 \
             ORDER BY created_at DESC LIMIT 1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found)
}

fn load_parts(
    connection: &Connection,
    row: ImplementationRow,
) -> Result<StoredImplementation, CommandError> {
    let mut phase_statement = connection.prepare(&format!(
        "SELECT {PHASE_COLUMNS} FROM implementation_phases \
         WHERE implementation_id = ?1 ORDER BY position"
    ))?;
    let phases: Vec<PhaseRow> = phase_statement
        .query_map(params![row.id], StoredPhase::read)?
        .collect::<rusqlite::Result<Vec<StoredPhase>>>()?
        .into_iter()
        .map(StoredPhase::into_row)
        .collect::<Result<_, CommandError>>()?;
    let mut station_statement = connection.prepare(&format!(
        "SELECT {STATION_COLUMNS} FROM implementation_stations s \
         JOIN implementation_phases p ON p.id = s.phase_id \
         WHERE p.implementation_id = ?1 ORDER BY p.position, s.position"
    ))?;
    let stations: Vec<StationRow> = station_statement
        .query_map(params![row.id], StoredStation::read)?
        .collect::<rusqlite::Result<Vec<StoredStation>>>()?
        .into_iter()
        .map(StoredStation::into_row)
        .collect::<Result<_, CommandError>>()?;
    let mut change_statement = connection.prepare(
        "SELECT id, implementation_id, session_id, at, summary, after_station_id, \
             stations_before, stations_after \
         FROM implementation_changes WHERE implementation_id = ?1 ORDER BY at",
    )?;
    let changes: Vec<ChangeRow> = change_statement
        .query_map(params![row.id], |change| {
            Ok(ChangeRow {
                id: change.get(0)?,
                implementation_id: change.get(1)?,
                session_id: change.get(2)?,
                at: change.get(3)?,
                summary: change.get(4)?,
                after_station_id: change.get(5)?,
                stations_before: change.get(6)?,
                stations_after: change.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(StoredImplementation {
        row,
        phases,
        stations,
        changes,
    })
}

fn read_implementation(row: &Row<'_>) -> rusqlite::Result<ImplementationRow> {
    Ok(ImplementationRow {
        id: row.get(0)?,
        project_id: row.get(1)?,
        name: row.get(2)?,
        source: row.get(3)?,
        created_by_session_id: row.get(4)?,
        created_at: row.get(5)?,
        finished_at: row.get(6)?,
        auto_start: row.get(7)?,
        stop_after_current: row.get(8)?,
        pending_change: row.get(9)?,
        auto_resume: row.get(10)?,
        cancelled_at: row.get(11)?,
        pending_cancel: row.get(12)?,
        master_session_id: row.get(13)?,
        sprint_id: row.get(14)?,
    })
}

/// Die Zeile, wie sie in der Datenbank steht; `mark` wird erst danach umgewandelt.
struct StoredPhase {
    row: PhaseRow,
    mark: Option<String>,
}

impl StoredPhase {
    fn read(row: &Row<'_>) -> rusqlite::Result<StoredPhase> {
        Ok(StoredPhase {
            row: PhaseRow {
                id: row.get(0)?,
                implementation_id: row.get(1)?,
                position: row.get(2)?,
                key: row.get(3)?,
                title: row.get(4)?,
                description: row.get(5)?,
                wave: row.get(6)?,
                mark: None,
            },
            mark: row.get(7)?,
        })
    }

    fn into_row(self) -> Result<PhaseRow, CommandError> {
        Ok(PhaseRow {
            mark: self.mark.as_deref().map(enum_from_text).transpose()?,
            ..self.row
        })
    }
}

/// Die Zeile, wie sie in der Datenbank steht; `model`, `effort`, `after`, `on_error`,
/// `predecessors_may` und `brief_changes` werden erst danach umgewandelt.
struct StoredStation {
    row: StationRow,
    model: Option<String>,
    effort: Option<String>,
    after: String,
    on_error: String,
    predecessors_may: String,
    brief_changes: String,
    kind: String,
    command: Option<String>,
    cwd: Option<String>,
    vars: Option<String>,
    step: Option<u32>,
    output: Option<String>,
    command_error: Option<String>,
    message_to: Option<String>,
    message_text: Option<String>,
    message_sent: Option<String>,
    message_error: Option<String>,
    project_name: Option<String>,
    project_repositories: Option<String>,
    project_group: Option<String>,
    project_priority: Option<String>,
    child_project_id: Option<String>,
    child_master_session_id: Option<String>,
    endpoint_id: Option<String>,
    endpoint_model: Option<String>,
    planned: Option<String>,
    worktree: Option<String>,
    folders: Option<String>,
}

fn planned_json(planned: Option<&PlannedProvider>) -> Result<Option<String>, CommandError> {
    planned
        .map(|planned: &PlannedProvider| {
            serde_json::to_string(planned)
                .map_err(|error| CommandError::Database(error.to_string()))
        })
        .transpose()
}

impl StoredStation {
    fn read(row: &Row<'_>) -> rusqlite::Result<StoredStation> {
        Ok(StoredStation {
            row: StationRow {
                id: row.get(0)?,
                phase_id: row.get(1)?,
                position: row.get(2)?,
                stage: row.get(3)?,
                model: None,
                kind: StationKind::Agent,
                skill: row.get(6)?,
                brief: row.get(7)?,
                session_id: row.get(8)?,
                started_at: row.get(9)?,
                completed_at: row.get(10)?,
                result: row.get(11)?,
                agent: row.get(12)?,
                agent_used: row.get(13)?,
                effort: None,
                prompt: row.get(15)?,
                start_error: row.get(16)?,
                edited: row.get(17)?,
                plan_id: row.get(18)?,
                after: Vec::new(),
                priority: row.get(20)?,
                auto_start: row.get(21)?,
                on_error: OnError::default(),
                predecessors_may: PredecessorsMay::default(),
                brief_changes: Vec::new(),
                restarts: row.get(25)?,
                auto_resume: row.get(26)?,
                reported_at: row.get(27)?,
                report: row.get(28)?,
                returns: row.get(29)?,
                released_at: row.get(30)?,
                vars: BTreeMap::new(),
                command: None,
                message: None,
                project: None,
                endpoint: None,
                planned: None,
                worktree: None,
                worktree_id: row.get(51)?,
                folders: None,
                discarded_at: row.get(53)?,
            },
            kind: row.get(5)?,
            command: row.get(31)?,
            cwd: row.get(32)?,
            vars: row.get(33)?,
            step: row.get(34)?,
            output: row.get(35)?,
            command_error: row.get(36)?,
            message_to: row.get(37)?,
            message_text: row.get(38)?,
            message_sent: row.get(39)?,
            message_error: row.get(40)?,
            project_name: row.get(41)?,
            project_repositories: row.get(42)?,
            project_group: row.get(43)?,
            project_priority: row.get(44)?,
            child_project_id: row.get(45)?,
            child_master_session_id: row.get(46)?,
            endpoint_id: row.get(47)?,
            endpoint_model: row.get(48)?,
            planned: row.get(49)?,
            worktree: row.get(50)?,
            folders: row.get(52)?,
            model: row.get(4)?,
            effort: row.get(14)?,
            after: row.get(19)?,
            on_error: row.get(22)?,
            predecessors_may: row.get(23)?,
            brief_changes: row.get(24)?,
        })
    }

    fn into_row(self) -> Result<StationRow, CommandError> {
        Ok(StationRow {
            model: self.model.as_deref().map(enum_from_text).transpose()?,
            effort: self.effort.as_deref().map(enum_from_text).transpose()?,
            after: serde_json::from_str(&self.after)
                .map_err(|error| CommandError::Database(error.to_string()))?,
            on_error: enum_from_text(&self.on_error)?,
            predecessors_may: enum_from_text(&self.predecessors_may)?,
            brief_changes: serde_json::from_str(&self.brief_changes)
                .map_err(|error| CommandError::Database(error.to_string()))?,
            kind: enum_from_text(&self.kind)?,
            vars: match &self.vars {
                Some(json) => serde_json::from_str(json)
                    .map_err(|error| CommandError::Database(error.to_string()))?,
                None => BTreeMap::new(),
            },
            command: match &self.command {
                Some(json) => Some(CommandRow {
                    steps: serde_json::from_str(json)
                        .map_err(|error| CommandError::Database(error.to_string()))?,
                    cwd: self.cwd,
                    step: self.step,
                    output: self.output,
                    error: self.command_error,
                }),
                None => None,
            },
            message: self.message_to.map(|to: String| MessageRow {
                to,
                text: self.message_text.unwrap_or_default(),
                sent: self.message_sent,
                error: self.message_error,
            }),
            project: match self.project_name {
                Some(name) => Some(ProjectStationRow {
                    name,
                    repositories: match &self.project_repositories {
                        Some(json) => serde_json::from_str(json)
                            .map_err(|error| CommandError::Database(error.to_string()))?,
                        None => Vec::new(),
                    },
                    group: self.project_group,
                    priority: self
                        .project_priority
                        .as_deref()
                        .map(enum_from_text)
                        .transpose()?
                        .unwrap_or_default(),
                    child_project_id: self.child_project_id,
                    child_master_session_id: self.child_master_session_id,
                }),
                None => None,
            },
            endpoint: match (self.endpoint_id, self.endpoint_model) {
                (Some(endpoint_id), Some(model)) => Some(EndpointChoice { endpoint_id, model }),
                _ => None,
            },
            planned: self
                .planned
                .as_deref()
                .map(|json: &str| {
                    serde_json::from_str(json)
                        .map_err(|error| CommandError::Database(error.to_string()))
                })
                .transpose()?,
            // Eine unlesbare Angabe gilt als keine: Die Station läuft dann ohne Worktree und schreibt kein
            // Repository, statt die ganze Umsetzung unlesbar zu machen.
            worktree: self
                .worktree
                .as_deref()
                .and_then(|json: &str| serde_json::from_str(json).ok()),
            // Wie beim Worktree: eine unlesbare Liste gilt als keine.
            folders: self
                .folders
                .as_deref()
                .and_then(|json: &str| serde_json::from_str(json).ok()),
            ..self.row
        })
    }
}

/// Setzt den Worktree, den die Station beim Start bekommen hat (ADR 093).
pub fn set_station_worktree_id(
    connection: &Connection,
    station_id: &str,
    worktree_id: i64,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementation_stations SET worktree_id = ?2 WHERE id = ?1",
        params![station_id, worktree_id],
    )?;
    Ok(())
}

pub fn update_phase_text(
    connection: &Connection,
    phase_id: &str,
    title: &str,
    description: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementation_phases SET title = ?2, description = ?3 WHERE id = ?1",
        params![phase_id, title, description],
    )?;
    Ok(())
}

/// Bindet die Station an ihre frisch gestartete Session.
pub fn set_station_session(
    connection: &Connection,
    station_id: &str,
    session_id: &str,
    started_at: f64,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementation_stations SET session_id = ?2, started_at = ?3 WHERE id = ?1",
        params![station_id, session_id, started_at],
    )?;
    Ok(())
}

/// `None` räumt den Fehler aus.
pub fn set_start_error(
    connection: &Connection,
    station_id: &str,
    start_error: Option<&str>,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementation_stations SET start_error = ?2 WHERE id = ?1",
        params![station_id, start_error],
    )?;
    Ok(())
}

/// Hält den Typ des Starts fest und räumt einen Startfehler aus: Die Station ist gestartet.
pub fn set_agent_used(
    connection: &Connection,
    station_id: &str,
    agent_used: Option<&str>,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementation_stations SET agent_used = ?2, start_error = NULL WHERE id = ?1",
        params![station_id, agent_used],
    )?;
    Ok(())
}

/// Schreibt die fünf Einstellungen einer Station von der Karte und die Marke `edited` (N15) in einem
/// Schritt, nur solange sie weder eine Session hat noch fertig ist. `false`: Die Station hat
/// inzwischen begonnen, nichts ist geschrieben.
pub fn set_station_settings(
    connection: &Connection,
    station_id: &str,
    settings: &StationSettings,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations \
         SET agent = ?2, model = ?3, effort = ?4, prompt = ?5, skill = ?6, edited = 1, \
             endpoint_id = ?7, endpoint_model = ?8 \
         WHERE id = ?1 AND session_id IS NULL AND completed_at IS NULL",
        params![
            station_id,
            settings.agent,
            settings.model.as_ref().map(enum_to_text).transpose()?,
            settings.effort.as_ref().map(enum_to_text).transpose()?,
            settings.prompt,
            settings.skill,
            settings
                .endpoint
                .as_ref()
                .map(|choice: &EndpointChoice| choice.endpoint_id.clone()),
            settings
                .endpoint
                .as_ref()
                .map(|choice: &EndpointChoice| choice.model.clone()),
        ],
    )?;
    Ok(changed == 1)
}

/// „Anbieter umstellen“ (ADR 048, Nachtrag): Modell oder Endpunkt-Modell und der gemerkte geplante
/// Wert in einem Schritt, nur solange die Station weder begonnen noch fertig ist. `false`: Sie hat
/// inzwischen begonnen, nichts ist geschrieben.
pub fn set_station_provider(
    connection: &Connection,
    station_id: &str,
    model: Option<&ModelId>,
    endpoint: Option<&EndpointChoice>,
    planned: Option<&PlannedProvider>,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations \
         SET model = ?2, endpoint_id = ?3, endpoint_model = ?4, planned_provider = ?5, edited = 1 \
         WHERE id = ?1 AND session_id IS NULL AND started_at IS NULL AND completed_at IS NULL",
        params![
            station_id,
            model.map(enum_to_text).transpose()?,
            endpoint.map(|choice: &EndpointChoice| choice.endpoint_id.clone()),
            endpoint.map(|choice: &EndpointChoice| choice.model.clone()),
            planned_json(planned)?,
        ],
    )?;
    Ok(changed == 1)
}

/// „Mit Claude wiederholen“ (V7a): löst die Station von ihrer Session und ihrem Startfehler und nimmt ihr
/// Endpunkt-Modell; die Session bleibt. Nur, wenn die Station noch so steht, wie die Prüfung sie sah:
/// an der Session `seen_session`, ohne sie (`None`) ohne Session und mit Startfehler. `false`: Die Station
/// ist fertig, gemeldet oder hat sich seit der Prüfung geändert (etwa schon wiederholt).
pub fn reset_station_for_retry(
    connection: &Connection,
    station_id: &str,
    seen_session: Option<&str>,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations \
         SET session_id = NULL, started_at = NULL, start_error = NULL, endpoint_id = NULL, \
             endpoint_model = NULL, edited = 1 \
         WHERE id = ?1 AND completed_at IS NULL AND report IS NULL AND discarded_at IS NULL \
             AND (session_id = ?2 \
                  OR (?2 IS NULL AND session_id IS NULL AND start_error IS NOT NULL))",
        params![station_id, seen_session],
    )?;
    Ok(changed == 1)
}

/// Schreibt „Automatisch starten“, „Bei Fehler“ und „Vorgänger dürfen“ samt Marke `edited` in einem
/// Schritt (ADR 061): bis zum Start alle drei, danach nur „Bei Fehler“, nie an einer fertigen Station.
/// `false`: Die Station ist inzwischen fertig oder hat begonnen und der Aufruf ändert einen der zwei
/// festgeschriebenen Werte; nichts ist geschrieben.
pub fn set_station_options(
    connection: &Connection,
    station_id: &str,
    options: &StationOptions,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations \
         SET auto_start = ?2, on_error = ?3, predecessors_may = ?4, edited = 1 \
         WHERE id = ?1 AND completed_at IS NULL \
             AND (session_id IS NULL OR (auto_start IS ?2 AND predecessors_may = ?4))",
        params![
            station_id,
            options.auto_start,
            enum_to_text(&options.on_error)?,
            enum_to_text(&options.predecessors_may)?,
        ],
    )?;
    Ok(changed == 1)
}

/// Ersetzt die Änderungen am Auftrag einer Station, nur solange sie weder eine Session hat noch fertig
/// ist. `false`: Sie hat inzwischen begonnen, nichts ist geschrieben.
pub fn set_brief_changes(
    connection: &Connection,
    station_id: &str,
    changes: &[BriefChange],
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations SET brief_changes = ?2 \
         WHERE id = ?1 AND session_id IS NULL AND completed_at IS NULL",
        params![station_id, changes_json(changes)?],
    )?;
    Ok(changed == 1)
}

/// Zählt einen Neustart nach einem Fehler, nur wenn noch `seen` gezählt sind: Von zwei gleichzeitigen
/// Aufrufern startet so nur einer neu. `false`: Ein anderer war schneller, oder die Station ist fertig.
pub fn count_restart(
    connection: &Connection,
    station_id: &str,
    seen: u32,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations SET restarts = restarts + 1 \
         WHERE id = ?1 AND restarts = ?2 AND completed_at IS NULL AND discarded_at IS NULL",
        params![station_id, seen],
    )?;
    Ok(changed == 1)
}

/// Führt das Feld `agent` noch nicht gestarteter Stationen auf den neuen Namen eines Typs nach (N4).
/// Verglichen wird wie bei der Auflösung (`name_key`), deshalb in Rust und nicht mit `lower()`, das
/// nur ASCII kennt.
pub fn rename_agent(connection: &Connection, old: &str, new: &str) -> Result<(), CommandError> {
    let mut statement = connection.prepare(
        "SELECT id, agent FROM implementation_stations \
         WHERE agent IS NOT NULL AND session_id IS NULL AND completed_at IS NULL",
    )?;
    let named: Vec<(String, String)> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (station_id, _) in named
        .iter()
        .filter(|(_, agent): &&(String, String)| name_key(agent) == name_key(old))
    {
        connection.execute(
            "UPDATE implementation_stations SET agent = ?2 WHERE id = ?1",
            params![station_id, new],
        )?;
    }
    Ok(())
}

pub fn complete_station(
    connection: &Connection,
    station_id: &str,
    completed_at: f64,
    result: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementation_stations SET completed_at = ?2, result = ?3 WHERE id = ?1",
        params![station_id, completed_at, result],
    )?;
    Ok(())
}

/// Meldet die Station fertig und hängt `followups` direkt dahinter in dieselbe Phase (Fix-Runde
/// und zweites Review); alles in einem Zug. Die Stationen dahinter rücken nach, und wer die Station
/// in `after` führt, wartet danach auf die letzte der `followups` (ADR 061).
pub fn complete_station_with_followups(
    connection: &mut Connection,
    station_id: &str,
    completed_at: f64,
    result: &str,
    followups: &[StationRow],
) -> Result<(), CommandError> {
    accept_station_with_followups(
        connection,
        station_id,
        completed_at,
        result,
        followups,
        false,
    )
    .map(|_accepted: bool| ())
}

/// Nimmt die Station an (ADR 070) wie `complete_station_with_followups`, aber nur, solange sie noch
/// nicht angenommen ist und, mit `needs_report`, noch eine Meldung liegt: Von zwei gleichzeitigen
/// Annahmen und gegen eine Rückgabe dazwischen gewinnt genau eine. `false`: nichts ist geschrieben.
pub fn accept_station_with_followups(
    connection: &mut Connection,
    station_id: &str,
    completed_at: f64,
    result: &str,
    followups: &[StationRow],
    needs_report: bool,
) -> Result<bool, CommandError> {
    let transaction = connection.transaction()?;
    let changed = transaction.execute(
        "UPDATE implementation_stations SET completed_at = ?2, result = ?3, step = NULL \
         WHERE id = ?1 AND completed_at IS NULL AND (?4 = 0 OR report IS NOT NULL)",
        params![station_id, completed_at, result, needs_report],
    )?;
    if changed != 1 {
        return Ok(false);
    }
    session_inbox::delete_wakes_of_station(&transaction, station_id)?;
    if !followups.is_empty() {
        let (phase_id, position, plan_id): (String, u32, String) = transaction.query_row(
            "SELECT phase_id, position, plan_id FROM implementation_stations WHERE id = ?1",
            params![station_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        if let Some(last) = followups.last() {
            hand_over_successors(&transaction, &phase_id, &plan_id, &last.plan_id)?;
        }
        let shift = u32::try_from(followups.len()).unwrap_or(u32::MAX);
        transaction.execute(
            "UPDATE implementation_stations SET position = position + ?3 \
             WHERE phase_id = ?1 AND position > ?2",
            params![phase_id, position, shift],
        )?;
        for (offset, followup) in (1..).zip(followups) {
            transaction.execute(
                "INSERT INTO implementation_stations (id, phase_id, position, stage, model, \
                     kind, skill, brief, agent, agent_used, effort, prompt, start_error, edited, \
                     plan_id, after_ids, priority, auto_start, on_error, predecessors_may, \
                     auto_resume, endpoint_id, endpoint_model, worktree, folders) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
                     ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
                params![
                    followup.id,
                    phase_id,
                    position + offset,
                    followup.stage,
                    followup.model.as_ref().map(enum_to_text).transpose()?,
                    enum_to_text(&followup.kind)?,
                    followup.skill,
                    followup.brief,
                    followup.agent,
                    followup.agent_used,
                    followup.effort.as_ref().map(enum_to_text).transpose()?,
                    followup.prompt,
                    followup.start_error,
                    followup.edited,
                    followup.plan_id,
                    after_json(&followup.after)?,
                    followup.priority,
                    followup.auto_start,
                    enum_to_text(&followup.on_error)?,
                    enum_to_text(&followup.predecessors_may)?,
                    followup.auto_resume,
                    followup.endpoint.as_ref().map(|choice: &EndpointChoice| choice.endpoint_id.clone()),
                    followup.endpoint.as_ref().map(|choice: &EndpointChoice| choice.model.clone()),
                    worktree_json(followup.worktree.as_ref())?,
                    folders_json(followup.folders.as_deref())?,
                ],
            )?;
        }
    }
    transaction.commit()?;
    Ok(true)
}

/// Legt die Meldung der Station ab und ersetzt eine frühere (ADR 070), solange sie nicht angenommen ist.
/// `false`: Sie ist inzwischen angenommen, nichts ist geschrieben.
pub fn set_report(
    connection: &Connection,
    station_id: &str,
    reported_at: f64,
    report: &str,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations SET reported_at = ?2, report = ?3 \
         WHERE id = ?1 AND completed_at IS NULL",
        params![station_id, reported_at, report],
    )?;
    Ok(changed == 1)
}

/// Gibt die Meldung zurück (ADR 070): löscht sie und zählt `returns` hoch, aber nur, wenn noch `seen`
/// Rückgaben gezählt sind und die Meldung liegt: Von zwei gleichzeitigen Rückgaben zählt eine, und gegen
/// eine Annahme dazwischen gewinnt genau eine. `false`: nichts ist geschrieben.
pub fn return_report(
    connection: &Connection,
    station_id: &str,
    seen: u32,
) -> Result<bool, CommandError> {
    let transaction = connection.unchecked_transaction()?;
    let changed = transaction.execute(
        "UPDATE implementation_stations \
         SET report = NULL, reported_at = NULL, returns = returns + 1 \
         WHERE id = ?1 AND completed_at IS NULL AND report IS NOT NULL AND returns = ?2",
        params![station_id, seen],
    )?;
    if changed != 1 {
        return Ok(false);
    }
    session_inbox::delete_wakes_of_station(&transaction, station_id)?;
    transaction.commit()?;
    Ok(true)
}

/// Der Master gibt eine Station „durch dich“ oder, im Sprint, eine Befehls-Station frei (ADR 070): setzt nur
/// `released_at`. `false`: Die Station ist angenommen oder gehört dem Agenten, nichts ist geschrieben.
pub fn release_station(
    connection: &Connection,
    station_id: &str,
    at: f64,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations SET released_at = ?2 \
         WHERE id = ?1 AND completed_at IS NULL AND kind IN ('user', 'command')",
        params![station_id, at],
    )?;
    Ok(changed == 1)
}

/// Setzt den Master der Umsetzung (ADR 070).
pub fn set_master(
    connection: &Connection,
    implementation_id: &str,
    session_id: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementations SET master_session_id = ?2 WHERE id = ?1",
        params![implementation_id, session_id],
    )?;
    Ok(())
}

/// Ersetzt `from` durch `to` in den Vorgängern aller Stationen der Umsetzung, zu der die Phase gehört.
fn hand_over_successors(
    connection: &Connection,
    phase_id: &str,
    from: &str,
    to: &str,
) -> Result<(), CommandError> {
    let mut statement = connection.prepare(
        "SELECT s.id, s.after_ids FROM implementation_stations s \
         JOIN implementation_phases p ON p.id = s.phase_id \
         WHERE p.implementation_id = \
             (SELECT implementation_id FROM implementation_phases WHERE id = ?1)",
    )?;
    let rows: Vec<(String, String)> = statement
        .query_map(params![phase_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, json) in rows {
        let after: Vec<String> = serde_json::from_str(&json)
            .map_err(|error| CommandError::Database(error.to_string()))?;
        if !after.iter().any(|before: &String| before == from) {
            continue;
        }
        let handed: Vec<String> = after
            .into_iter()
            .map(|before: String| {
                if before == from {
                    to.to_owned()
                } else {
                    before
                }
            })
            .collect();
        connection.execute(
            "UPDATE implementation_stations SET after_ids = ?2 WHERE id = ?1",
            params![id, after_json(&handed)?],
        )?;
    }
    Ok(())
}

/// Legt die Meldung wie `set_report` ab und die Werte dazu (ADR 073); eine neue Meldung ersetzt beide.
pub fn set_report_with_vars(
    connection: &Connection,
    station_id: &str,
    reported_at: f64,
    report: &str,
    vars: &BTreeMap<String, String>,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations SET reported_at = ?2, report = ?3, vars = ?4 \
         WHERE id = ?1 AND completed_at IS NULL",
        params![station_id, reported_at, report, vars_json(vars)?],
    )?;
    Ok(changed == 1)
}

/// Beginnt den Lauf einer Befehls-Station (ADR 073): Schritt 1, leere Ausgabe, kein Fehler. Nur, wenn sie
/// nicht fertig ist und kein Schritt läuft; so startet sie nie zweimal. `false`: nichts ist geschrieben.
pub fn begin_command_run(
    connection: &Connection,
    station_id: &str,
    started_at: f64,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations \
         SET started_at = ?2, step = 1, output = NULL, command_error = NULL, start_error = NULL \
         WHERE id = ?1 AND kind = 'command' AND completed_at IS NULL AND discarded_at IS NULL \
           AND step IS NULL",
        params![station_id, started_at],
    )?;
    Ok(changed == 1)
}

/// Schreibt den laufenden Schritt und die Ausgabe, solange die Station läuft.
pub fn set_command_progress(
    connection: &Connection,
    station_id: &str,
    step: u32,
    output: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementation_stations SET step = ?2, output = ?3 \
         WHERE id = ?1 AND step IS NOT NULL AND completed_at IS NULL",
        params![station_id, step, output],
    )?;
    Ok(())
}

/// Der Lauf endet mit einem Fehler: kein Schritt läuft mehr, der Grund steht da. `false`: Die Station
/// läuft nicht (mehr).
pub fn fail_command_run(
    connection: &Connection,
    station_id: &str,
    reason: &str,
    output: &str,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations \
         SET step = NULL, output = COALESCE(NULLIF(?3, ''), output), command_error = ?2 \
         WHERE id = ?1 AND step IS NOT NULL AND completed_at IS NULL",
        params![station_id, reason, output],
    )?;
    Ok(changed == 1)
}

/// „Bei Fehler“ (ADR 073): Zählt einen Neustart und beginnt die Schritte von vorn, nur wenn noch `seen`
/// gezählt sind und die Station läuft.
pub fn restart_command_run(
    connection: &Connection,
    station_id: &str,
    seen: u32,
    started_at: f64,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations \
         SET restarts = restarts + 1, started_at = ?3, step = 1, output = NULL, command_error = NULL \
         WHERE id = ?1 AND restarts = ?2 AND step IS NOT NULL AND completed_at IS NULL",
        params![station_id, seen, started_at],
    )?;
    Ok(changed == 1)
}

/// Beim Start der App (ADR 073, Regel 4): Eine Befehls-Station, die lief, ist danach im Fehler
/// „unterbrochen“ und startet nicht von selbst. Gibt die Zahl der Stationen zurück.
pub fn interrupt_command_runs(
    connection: &Connection,
    reason: &str,
) -> Result<usize, CommandError> {
    let commands = connection.execute(
        "UPDATE implementation_stations SET step = NULL, command_error = ?1 \
         WHERE kind = 'command' AND step IS NOT NULL AND completed_at IS NULL",
        params![reason],
    )?;
    // Eine Station „Nachricht“, die beim Ende der App mitten im Lauf stand, steht danach im Fehler.
    let messages = connection.execute(
        "UPDATE implementation_stations SET message_error = ?1 \
         WHERE kind = 'message' AND started_at IS NOT NULL AND message_error IS NULL \
           AND completed_at IS NULL",
        params![reason],
    )?;
    Ok(commands + messages)
}

/// Beginnt den Lauf einer Station „Nachricht“: Beginn vermerkt, Fehler gelöscht. Nur, wenn sie nicht fertig
/// ist und entweder noch nie lief oder im Fehler steht; so stellt sie nie zweimal zu. `false`: nichts ist
/// geschrieben.
pub fn begin_message_run(
    connection: &Connection,
    station_id: &str,
    started_at: f64,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations \
         SET started_at = ?2, message_error = NULL, start_error = NULL \
         WHERE id = ?1 AND kind = 'message' AND completed_at IS NULL AND discarded_at IS NULL \
           AND (started_at IS NULL OR message_error IS NOT NULL)",
        params![station_id, started_at],
    )?;
    Ok(changed == 1)
}

/// Hält den zugestellten Text fest, bevor die Station fertig gemeldet wird.
pub fn set_message_sent(
    connection: &Connection,
    station_id: &str,
    sent: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementation_stations SET message_sent = ?2 WHERE id = ?1 AND kind = 'message'",
        params![station_id, sent],
    )?;
    Ok(())
}

/// Der Lauf scheitert mit `reason`. `false`: Die Station lief nicht (mehr).
pub fn fail_message_run(
    connection: &Connection,
    station_id: &str,
    reason: &str,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations SET message_error = ?2 \
         WHERE id = ?1 AND kind = 'message' AND completed_at IS NULL \
           AND started_at IS NOT NULL AND message_error IS NULL",
        params![station_id, reason],
    )?;
    Ok(changed == 1)
}

/// Migration 25 (ADR 061): gibt jeder bestehenden Station die Plan-Kennung
/// `<Phasenschlüssel>-<Nummer>` und Kanten nach Regel R1 aus Position und Welle
/// (`schedule::legacy_after`), damit bestehende Umsetzungen unverändert weiterlaufen.
pub fn backfill_edges(connection: &Connection) -> Result<(), CommandError> {
    let mut implementation_statement = connection.prepare("SELECT id FROM implementations")?;
    let implementation_ids: Vec<String> = implementation_statement
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut phase_statement = connection.prepare(
        "SELECT id, key, wave FROM implementation_phases WHERE implementation_id = ?1 \
         ORDER BY position",
    )?;
    let mut station_statement = connection
        .prepare("SELECT id FROM implementation_stations WHERE phase_id = ?1 ORDER BY position")?;
    for implementation_id in implementation_ids {
        let phases: Vec<(String, String, Option<u32>)> = phase_statement
            .query_map(params![implementation_id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut station_ids: Vec<Vec<String>> = Vec::with_capacity(phases.len());
        let mut waves: Vec<(Option<u32>, Vec<String>)> = Vec::with_capacity(phases.len());
        for (phase_id, key, wave) in &phases {
            let ids: Vec<String> = station_statement
                .query_map(params![phase_id], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let plan_ids = (1..=ids.len())
                .map(|number: usize| format!("{key}-{number}"))
                .collect();
            station_ids.push(ids);
            waves.push((*wave, plan_ids));
        }
        let derived = schedule::legacy_after(&waves);
        for ((ids, (_, plan_ids)), after_of) in station_ids.iter().zip(&waves).zip(derived) {
            for ((id, plan_id), after) in ids.iter().zip(plan_ids).zip(after_of) {
                connection.execute(
                    "UPDATE implementation_stations SET plan_id = ?2, after_ids = ?3 WHERE id = ?1",
                    params![id, plan_id, after_json(&after)?],
                )?;
            }
        }
    }
    Ok(())
}

/// „Automatisch fortsetzen“ der Umsetzung (ADR 064): Die letzte Aktion gewinnt, also stehen alle nicht
/// fertigen Stationen danach wieder auf „wie die Umsetzung“; ein Schritt.
pub fn set_auto_resume(
    connection: &mut Connection,
    implementation_id: &str,
    enabled: bool,
) -> Result<(), CommandError> {
    let transaction = connection.transaction()?;
    transaction.execute(
        "UPDATE implementations SET auto_resume = ?2 WHERE id = ?1",
        params![implementation_id, enabled],
    )?;
    transaction.execute(
        "UPDATE implementation_stations SET auto_resume = NULL \
         WHERE completed_at IS NULL AND phase_id IN \
             (SELECT id FROM implementation_phases WHERE implementation_id = ?1)",
        params![implementation_id],
    )?;
    transaction.commit()?;
    Ok(())
}

/// „Automatisch fortsetzen“ einer Station samt Marke `edited` (ADR 064), auch mit Session, nie an einer
/// fertigen Station oder einer des Benutzers. `false`: nichts ist geschrieben.
pub fn set_station_auto_resume(
    connection: &Connection,
    station_id: &str,
    value: Option<bool>,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations SET auto_resume = ?2, edited = 1 \
         WHERE id = ?1 AND completed_at IS NULL AND kind = 'agent'",
        params![station_id, value],
    )?;
    Ok(changed == 1)
}

pub fn set_flags(
    connection: &Connection,
    implementation_id: &str,
    auto_start: bool,
    stop_after_current: bool,
    finished_at: Option<f64>,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementations SET auto_start = ?2, stop_after_current = ?3, finished_at = ?4 \
         WHERE id = ?1",
        params![
            implementation_id,
            auto_start,
            stop_after_current,
            finished_at
        ],
    )?;
    Ok(())
}

pub fn rename(
    connection: &Connection,
    implementation_id: &str,
    name: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementations SET name = ?2 WHERE id = ?1",
        params![implementation_id, name],
    )?;
    Ok(())
}

/// Bricht die Umsetzung ab (ADR 066): abgeschlossen und abgebrochen zugleich, Automatik und Halt
/// aus, offene Vorschläge und Anfragen verworfen. Phasen, Stationen und Verlauf bleiben. `false`: sie
/// war schon fertig, nichts ist geschrieben.
pub fn cancel(
    connection: &Connection,
    implementation_id: &str,
    at: f64,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementations SET finished_at = ?2, cancelled_at = ?2, auto_start = 0, \
             stop_after_current = 0, pending_change = NULL, pending_cancel = NULL \
         WHERE id = ?1 AND finished_at IS NULL",
        params![implementation_id, at],
    )?;
    Ok(changed == 1)
}

/// Löscht die Umsetzung; Phasen, Stationen und Änderungen gehen per Kaskade mit. Rückfragen zeigen
/// danach auf keine Umsetzung mehr, die Sessions selbst bleiben. Ein Zug.
pub fn delete(connection: &mut Connection, implementation_id: &str) -> Result<(), CommandError> {
    let transaction = connection.transaction()?;
    transaction.execute(
        "UPDATE sessions SET inquiry_of = NULL WHERE inquiry_of = ?1",
        params![implementation_id],
    )?;
    transaction.execute(
        "DELETE FROM implementations WHERE id = ?1",
        params![implementation_id],
    )?;
    transaction.commit()?;
    Ok(())
}

/// `true`, wenn die Umsetzung abgebrochen ist (ADR 066); eine unbekannte ist es nicht.
pub fn is_cancelled(
    connection: &Connection,
    implementation_id: &str,
) -> Result<bool, CommandError> {
    let cancelled_at: Option<Option<f64>> = connection
        .query_row(
            "SELECT cancelled_at FROM implementations WHERE id = ?1",
            params![implementation_id],
            |row: &Row<'_>| row.get(0),
        )
        .optional()?;
    Ok(cancelled_at.flatten().is_some())
}

/// `PendingCancel` als JSON; `None` verwirft die Anfrage.
pub fn set_pending_cancel(
    connection: &Connection,
    implementation_id: &str,
    pending_cancel: Option<&str>,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementations SET pending_cancel = ?2 WHERE id = ?1",
        params![implementation_id, pending_cancel],
    )?;
    Ok(())
}

pub fn set_pending_change(
    connection: &Connection,
    implementation_id: &str,
    pending_change: Option<&str>,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementations SET pending_change = ?2 WHERE id = ?1",
        params![implementation_id, pending_change],
    )?;
    Ok(())
}

/// Ersetzt die kommenden Phasen: löscht `removed_phase_ids` samt ihren Stationen, legt
/// `phases`/`stations` neu an (die Positionen der Phasen zählen ab 0 und werden hinter die
/// verbleibenden gesetzt), verwirft einen offenen Vorschlag und hält die Änderung fest.
pub fn replace_upcoming_phases(
    connection: &mut Connection,
    implementation_id: &str,
    removed_phase_ids: &[String],
    phases: &[PhaseRow],
    stations: &[StationRow],
    change: Option<&ChangeRow>,
) -> Result<(), CommandError> {
    let transaction = connection.transaction()?;
    for phase_id in removed_phase_ids {
        transaction.execute(
            "DELETE FROM implementation_phases WHERE id = ?1",
            params![phase_id],
        )?;
    }
    let first_position: u32 = transaction.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM implementation_phases \
         WHERE implementation_id = ?1",
        params![implementation_id],
        |row| row.get(0),
    )?;
    let shifted: Vec<PhaseRow> = phases
        .iter()
        .map(|phase: &PhaseRow| PhaseRow {
            position: first_position + phase.position,
            ..phase.clone()
        })
        .collect();
    insert_phases(&transaction, &shifted, stations)?;
    if let Some(change) = change {
        insert_change(&transaction, change)?;
    }
    set_pending_change(&transaction, implementation_id, None)?;
    transaction.commit()?;
    Ok(())
}

/// Wendet eine Plan-Änderung als Delta in einem Zug an (ADR 061, Werkzeuge): entfernt und ändert nur
/// Stationen, die weder eine Session haben noch fertig sind (gescheiterte verwirft sie, `edited.discarded`),
/// löscht danach leere Lanes, legt neue Lanes
/// hinter die bestehenden und die neuen Stationen an. Mit `change` (ein
/// übernommener Vorschlag) hält sie die Änderung fest und verwirft den Vorschlag. `false`: Eine Station
/// hat inzwischen begonnen; nichts ist geschrieben.
pub fn apply_plan_edit(
    connection: &mut Connection,
    implementation_id: &str,
    edited: &EditedPlan,
    change: Option<&ChangeRow>,
) -> Result<bool, CommandError> {
    let transaction = connection.transaction()?;
    for station_id in &edited.removed {
        let removed = transaction.execute(
            "DELETE FROM implementation_stations \
             WHERE id = ?1 AND session_id IS NULL AND started_at IS NULL AND completed_at IS NULL",
            params![station_id],
        )?;
        if removed != 1 {
            return Ok(false);
        }
    }
    // Verwerfen (Taiga 426): Die Wache lässt nur eine Station durch, die seit der Prüfung weder wieder
    // gestartet noch gemeldet noch fertig ist; sonst rollt die ganze Änderung zurück.
    for station_id in &edited.discarded {
        let discarded = transaction.execute(
            "UPDATE implementation_stations SET discarded_at = ?1 \
             WHERE id = ?2 AND completed_at IS NULL AND discarded_at IS NULL AND reported_at IS NULL",
            params![edited.discarded_at, station_id],
        )?;
        if discarded != 1 {
            return Ok(false);
        }
    }
    for station in &edited.updated {
        let changed = transaction.execute(
            "UPDATE implementation_stations SET stage = ?2, model = ?3, skill = ?4, brief = ?5, \
                 agent = ?6, effort = ?7, prompt = ?8, after_ids = ?9, priority = ?10, \
                 brief_changes = ?11, command = ?12, cwd = ?13, message_to = ?14, message_text = ?15, \
                 endpoint_id = ?16, endpoint_model = ?17, worktree = ?18, folders = ?19 \
             WHERE id = ?1 AND session_id IS NULL AND started_at IS NULL AND completed_at IS NULL",
            params![
                station.id,
                station.stage,
                station.model.as_ref().map(enum_to_text).transpose()?,
                station.skill,
                station.brief,
                station.agent,
                station.effort.as_ref().map(enum_to_text).transpose()?,
                station.prompt,
                after_json(&station.after)?,
                station.priority,
                changes_json(&station.brief_changes)?,
                station
                    .command
                    .as_ref()
                    .map(|command: &CommandRow| after_json(&command.steps))
                    .transpose()?,
                station
                    .command
                    .as_ref()
                    .and_then(|command: &CommandRow| command.cwd.clone()),
                station.message.as_ref().map(|message: &MessageRow| message.to.clone()),
                station.message.as_ref().map(|message: &MessageRow| message.text.clone()),
                station.endpoint.as_ref().map(|choice: &EndpointChoice| choice.endpoint_id.clone()),
                station.endpoint.as_ref().map(|choice: &EndpointChoice| choice.model.clone()),
                worktree_json(station.worktree.as_ref())?,
                folders_json(station.folders.as_deref())?,
            ],
        )?;
        if changed != 1 {
            return Ok(false);
        }
    }
    for phase_id in &edited.removed_phases {
        transaction.execute(
            "DELETE FROM implementation_phases WHERE id = ?1",
            params![phase_id],
        )?;
    }
    let first_position: u32 = transaction.query_row(
        "SELECT COALESCE(MAX(position) + 1, 0) FROM implementation_phases \
         WHERE implementation_id = ?1",
        params![implementation_id],
        |row| row.get(0),
    )?;
    let shifted: Vec<PhaseRow> = edited
        .phases
        .iter()
        .map(|phase: &PhaseRow| PhaseRow {
            position: first_position + phase.position,
            ..phase.clone()
        })
        .collect();
    insert_phases(&transaction, &shifted, &edited.inserted)?;
    if let Some(change) = change {
        insert_change(&transaction, change)?;
        set_pending_change(&transaction, implementation_id, None)?;
    }
    transaction.commit()?;
    Ok(true)
}

/// Nimmt die Marke „neu“/„vorgezogen“ von der Phase, sobald ihre erste Station startet.
pub fn clear_phase_mark(connection: &Connection, phase_id: &str) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementation_phases SET mark = NULL WHERE id = ?1",
        params![phase_id],
    )?;
    Ok(())
}

pub fn insert_change(connection: &Connection, change: &ChangeRow) -> Result<(), CommandError> {
    connection.execute(
        "INSERT INTO implementation_changes (id, implementation_id, session_id, at, summary, \
             after_station_id, stations_before, stations_after) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            change.id,
            change.implementation_id,
            change.session_id,
            change.at,
            change.summary,
            change.after_station_id,
            change.stations_before,
            change.stations_after,
        ],
    )?;
    Ok(())
}

/// (Umsetzung, Station) zu einer Session, die eine Station ist.
pub fn station_of_session(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<(String, String)>, CommandError> {
    let found = connection
        .query_row(
            "SELECT p.implementation_id, s.id FROM implementation_stations s \
             JOIN implementation_phases p ON p.id = s.phase_id WHERE s.session_id = ?1",
            params![session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(found)
}

/// Der Worktree einer Station, die eine Session ist (ADR 093): die Angabe aus dem Plan (eine unlesbare gilt als
/// keine) und der Ordner ihres aktiven Worktrees, sobald sie ihn hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionStationWorktree {
    pub spec: Option<StationWorktree>,
    pub path: Option<String>,
}

/// `None`, wenn die Session keine Station ist.
pub fn station_worktree_of_session(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<SessionStationWorktree>, CommandError> {
    let found: Option<(Option<String>, Option<String>)> = connection
        .query_row(
            "SELECT s.worktree, w.path FROM implementation_stations s \
             LEFT JOIN worktrees w ON w.id = s.worktree_id AND w.released_at IS NULL \
             WHERE s.session_id = ?1",
            params![session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(found.map(
        |(json, path): (Option<String>, Option<String>)| SessionStationWorktree {
            spec: json.and_then(|json: String| serde_json::from_str(&json).ok()),
            path,
        },
    ))
}

/// Eine Station, die gerade in einem Worktree arbeitet (`working_in_worktree`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkingStation {
    pub id: String,
    pub plan_id: String,
    pub stage: String,
    pub spec: Option<StationWorktree>,
}

impl WorkingStation {
    /// Sie arbeitet mit `access: write`.
    pub fn writes(&self) -> bool {
        self.spec
            .as_ref()
            .is_some_and(|spec: &StationWorktree| spec.access() == WorktreeAccess::Write)
    }
}

/// Die Stationen, die gerade in diesem Worktree arbeiten (ADR 093): gestartet, weder gemeldet noch fertig noch
/// freigegeben, in einer nicht abgebrochenen Umsetzung.
pub fn working_in_worktree(
    connection: &Connection,
    worktree_id: i64,
) -> Result<Vec<WorkingStation>, CommandError> {
    let mut statement = connection.prepare(
        "SELECT s.id, s.plan_id, s.stage, s.worktree FROM implementation_stations s \
         JOIN implementation_phases p ON p.id = s.phase_id \
         JOIN implementations i ON i.id = p.implementation_id \
         WHERE s.worktree_id = ?1 AND s.started_at IS NOT NULL AND s.reported_at IS NULL \
         AND s.completed_at IS NULL AND s.discarded_at IS NULL AND s.released_at IS NULL \
         AND i.cancelled_at IS NULL",
    )?;
    let rows = statement
        .query_map(params![worktree_id], |row| {
            Ok(WorkingStation {
                id: row.get(0)?,
                plan_id: row.get(1)?,
                stage: row.get(2)?,
                spec: row
                    .get::<_, Option<String>>(3)?
                    .and_then(|json: String| serde_json::from_str(&json).ok()),
            })
        })?
        .collect::<rusqlite::Result<Vec<WorkingStation>>>()?;
    Ok(rows)
}

/// Eine Station, die einen Worktree hat (`stations_of_worktree`), für die Spalte „Station“ der Karte.
#[derive(Debug, Clone, PartialEq)]
pub struct WorktreeStationRow {
    pub implementation_id: String,
    pub id: String,
    pub plan_id: String,
    pub stage: String,
    pub spec: Option<StationWorktree>,
    /// Gestartet, weder gemeldet noch fertig noch verworfen.
    pub running: bool,
    /// Gemeldet, fertig oder verworfen.
    pub done: bool,
    pub started_at: f64,
}

/// Die Stationen nicht abgebrochener Umsetzungen mit diesem Worktree (`worktree_id`).
pub fn stations_of_worktree(
    connection: &Connection,
    worktree_id: i64,
) -> Result<Vec<WorktreeStationRow>, CommandError> {
    let mut statement = connection.prepare(
        "SELECT p.implementation_id, s.plan_id, s.stage, s.worktree, \
         s.started_at IS NOT NULL AND s.reported_at IS NULL AND s.completed_at IS NULL \
             AND s.discarded_at IS NULL, \
         s.reported_at IS NOT NULL OR s.completed_at IS NOT NULL OR s.discarded_at IS NOT NULL, \
         COALESCE(s.started_at, 0), s.id \
         FROM implementation_stations s \
         JOIN implementation_phases p ON p.id = s.phase_id \
         JOIN implementations i ON i.id = p.implementation_id \
         WHERE s.worktree_id = ?1 AND i.cancelled_at IS NULL",
    )?;
    let rows = statement
        .query_map(params![worktree_id], |row| {
            Ok(WorktreeStationRow {
                implementation_id: row.get(0)?,
                plan_id: row.get(1)?,
                stage: row.get(2)?,
                spec: row
                    .get::<_, Option<String>>(3)?
                    .and_then(|json: String| serde_json::from_str(&json).ok()),
                running: row.get(4)?,
                done: row.get(5)?,
                started_at: row.get(6)?,
                id: row.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<WorktreeStationRow>>>()?;
    Ok(rows)
}

/// Die Angabe `worktree` einer Station aus dem Plan (ADR 093); `None` ohne Station oder Angabe.
pub fn station_worktree_spec(
    connection: &Connection,
    station_id: &str,
) -> Result<Option<StationWorktree>, CommandError> {
    let json: Option<Option<String>> = connection
        .query_row(
            "SELECT worktree FROM implementation_stations WHERE id = ?1",
            params![station_id],
            |row: &Row<'_>| row.get(0),
        )
        .optional()?;
    Ok(json
        .flatten()
        .and_then(|json: String| serde_json::from_str(&json).ok()))
}

/// Eine Station dieses Worktrees hat gemeldet oder ist fertig (ADR 093): Ihr Build-Ordner steht im
/// Aufräumvorschlag.
pub fn worktree_has_finished_station(
    connection: &Connection,
    worktree_id: i64,
) -> Result<bool, CommandError> {
    let found: Option<i64> = connection
        .query_row(
            "SELECT 1 FROM implementation_stations WHERE worktree_id = ?1 \
             AND (reported_at IS NOT NULL OR completed_at IS NOT NULL OR discarded_at IS NOT NULL) LIMIT 1",
            params![worktree_id],
            |row: &Row<'_>| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// `true`, solange die Station noch starten kann (ADR 093, Warten auf ihren Worktree): Sie besteht, ist weder
/// gestartet noch fertig, und ihre Umsetzung läuft. Eine entfernte Station ist es nicht.
pub fn station_may_start(connection: &Connection, station_id: &str) -> Result<bool, CommandError> {
    let found: Option<i64> = connection
        .query_row(
            "SELECT 1 FROM implementation_stations s \
             JOIN implementation_phases p ON p.id = s.phase_id \
             JOIN implementations i ON i.id = p.implementation_id \
             WHERE s.id = ?1 AND s.started_at IS NULL AND s.completed_at IS NULL \
             AND s.discarded_at IS NULL AND s.released_at IS NULL AND i.cancelled_at IS NULL AND i.finished_at IS NULL",
            params![station_id],
            |row: &Row<'_>| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// `true`, wenn die Station der Session angenommen ist (`completed_at`, ADR 070); eine Session ohne Station ist es nicht.
pub fn session_station_is_completed(
    connection: &Connection,
    session_id: &str,
) -> Result<bool, CommandError> {
    let completed_at: Option<Option<f64>> = connection
        .query_row(
            "SELECT completed_at FROM implementation_stations WHERE session_id = ?1",
            params![session_id],
            |row: &Row<'_>| row.get(0),
        )
        .optional()?;
    Ok(completed_at.flatten().is_some())
}

/// Alle Sessions, die Stationen sind, als (Session, Umsetzung) — für den App-Start.
pub fn station_sessions(connection: &Connection) -> Result<Vec<(String, String)>, CommandError> {
    let mut statement = connection.prepare(
        "SELECT s.session_id, p.implementation_id FROM implementation_stations s \
         JOIN implementation_phases p ON p.id = s.phase_id WHERE s.session_id IS NOT NULL",
    )?;
    let pairs = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(pairs)
}

/// Beginnt den Start einer Sprint-Station (ADR 084): setzt `started_at`, nur solange sie weder begonnen
/// noch an ein Vorhaben gebunden ist und, mit `parallel_max`, weniger gestartete, nicht angenommene
/// Sprint-Stationen in ihrer Umsetzung sind. Von zwei gleichzeitigen Starts gewinnt genau einer, und die
/// Grenze hält auch gegen einen zweiten Durchgang. `false`: nichts ist geschrieben.
pub fn begin_project_run(
    connection: &Connection,
    station_id: &str,
    at: f64,
    parallel_max: Option<u32>,
) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE implementation_stations SET started_at = ?2, start_error = NULL \
         WHERE id = ?1 AND kind = 'project' AND completed_at IS NULL AND started_at IS NULL \
           AND child_project_id IS NULL \
           AND (?3 IS NULL OR ?3 > (SELECT COUNT(*) FROM implementation_stations o \
               JOIN implementation_phases op ON op.id = o.phase_id \
               WHERE o.kind = 'project' AND o.started_at IS NOT NULL AND o.completed_at IS NULL \
                 AND op.implementation_id = (SELECT p.implementation_id FROM implementation_phases p \
                     JOIN implementation_stations s ON s.phase_id = p.id WHERE s.id = ?1)))",
        params![station_id, at, parallel_max],
    )?;
    Ok(changed == 1)
}

/// Der Start einer Sprint-Station scheiterte, bevor ein Vorhaben entstand: Sie steht wieder bereit (▶)
/// und trägt den Grund.
pub fn fail_project_run(
    connection: &Connection,
    station_id: &str,
    reason: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementation_stations SET started_at = NULL, start_error = ?2 \
         WHERE id = ?1 AND kind = 'project' AND child_project_id IS NULL",
        params![station_id, reason],
    )?;
    Ok(())
}

/// Bindet die Sprint-Station an das angelegte Vorhaben und seinen Master (ADR 084).
pub fn bind_project_child(
    connection: &Connection,
    station_id: &str,
    project_id: &str,
    master_session_id: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE implementation_stations SET child_project_id = ?2, child_master_session_id = ?3 \
         WHERE id = ?1 AND kind = 'project'",
        params![station_id, project_id, master_session_id],
    )?;
    Ok(())
}

/// (Umsetzung, Station) der Sprint-Station, deren Kind-Vorhaben die Session als Master führt; die zuletzt
/// gestartete, wenn es mehrere gäbe.
pub fn project_station_of_master(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<(String, String)>, CommandError> {
    Ok(connection
        .query_row(
            "SELECT p.implementation_id, s.id FROM implementation_stations s \
             JOIN implementation_phases p ON p.id = s.phase_id \
             WHERE s.kind = 'project' AND s.child_master_session_id = ?1 \
             ORDER BY s.started_at DESC LIMIT 1",
            params![session_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?)
}

/// Alle Master von Kind-Vorhaben offener Sprint-Stationen als (Session, Umsetzung des Sprints) — für den
/// App-Start, wie `station_sessions`.
pub fn child_master_sessions(
    connection: &Connection,
) -> Result<Vec<(String, String)>, CommandError> {
    let mut statement = connection.prepare(
        "SELECT s.child_master_session_id, p.implementation_id FROM implementation_stations s \
         JOIN implementation_phases p ON p.id = s.phase_id \
         WHERE s.kind = 'project' AND s.child_master_session_id IS NOT NULL \
           AND s.completed_at IS NULL",
    )?;
    let pairs = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(pairs)
}

/// Übergabe des Masters im Kind-Vorhaben (ADR 084): Ist der bisherige Master der Umsetzung `implementation_id`
/// an eine Sprint-Station gebunden, folgt die Bindung dem neuen. Vor `set_master` aufrufen. Gibt den
/// bisherigen Master und die Umsetzung des Sprints zurück, wenn eine Bindung umzog.
pub fn hand_over_child_master(
    connection: &Connection,
    implementation_id: &str,
    to: &str,
) -> Result<Option<(String, String)>, CommandError> {
    let from: Option<String> = connection
        .query_row(
            "SELECT master_session_id FROM implementations WHERE id = ?1",
            params![implementation_id],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    let Some(from) = from.filter(|from: &String| from != to) else {
        return Ok(None);
    };
    let Some((sprint_implementation, _)) = project_station_of_master(connection, &from)? else {
        return Ok(None);
    };
    connection.execute(
        "UPDATE implementation_stations SET child_master_session_id = ?2 \
         WHERE kind = 'project' AND child_master_session_id = ?1",
        params![from, to],
    )?;
    Ok(Some((from, sprint_implementation)))
}

/// Fortschritt eines Kind-Vorhabens: (angenommene, alle) Stationen aller seiner Umsetzungen; `None` ohne
/// Station.
pub fn project_progress(
    connection: &Connection,
    project_id: &str,
) -> Result<Option<(u32, u32)>, CommandError> {
    let (done, total): (u32, u32) = connection.query_row(
        "SELECT COUNT(s.completed_at), COUNT(*) FROM implementation_stations s \
         JOIN implementation_phases p ON p.id = s.phase_id \
         JOIN implementations i ON i.id = p.implementation_id \
         WHERE i.project_id = ?1 AND s.discarded_at IS NULL",
        params![project_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok((total > 0).then_some((done, total)))
}
