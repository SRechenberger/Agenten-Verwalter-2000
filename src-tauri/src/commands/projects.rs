use std::sync::Arc;

use tauri::Emitter;

use crate::agents::event::{Effort, Mode, ModelId};
use crate::db::Database;
use crate::db::projects::MoveTarget;
use crate::endpoints::model::EndpointChoice;
use crate::error::CommandError;
use crate::projects::model::{ProjectCreated, ProjectGroup, ProjectPriority, ProjectSummary};
use crate::remote::client::RemoteClients;
use crate::remote::guest;
use crate::session_tools::model::SelfRelease;
use crate::sessions::registry::{NewSession, SessionRegistry};
use crate::terminal::TerminalService;

// Die Commands sind `async`, damit der Prozessstart nicht auf dem Haupt-Thread läuft.

const PROJECT_CHANGED_EVENT: &str = "project://changed";
const SESSION_CHANGED_EVENT: &str = "session://changed";

/// Beim Gast kommen die freigegebenen Vorhaben jedes Hosts dazu (ADR 059).
#[tauri::command]
pub async fn project_list(
    registry: tauri::State<'_, SessionRegistry>,
    clients: tauri::State<'_, Arc<RemoteClients>>,
    database: tauri::State<'_, Arc<Database>>,
) -> Result<Vec<ProjectSummary>, CommandError> {
    let mut projects = registry.list_projects();
    projects.extend(guest::projects(Arc::clone(&clients), Arc::clone(&database)).await?);
    Ok(projects)
}

// Die Parameter sind die Aufrufform der Oberfläche (`createProject`); zwei davon stellt Tauri selbst.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn project_create(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    task: String,
    name: Option<String>,
    attachment_ids: Vec<String>,
    repository_ids: Vec<String>,
    model: ModelId,
    codex_model: Option<String>,
    endpoint: Option<EndpointChoice>,
    effort: Effort,
    mode: Mode,
    group_id: Option<String>,
) -> Result<ProjectCreated, CommandError> {
    let created = registry.create_project(
        &app,
        NewSession {
            task: &task,
            attachment_ids: &attachment_ids,
            repository_ids: &repository_ids,
            model,
            codex_model,
            effort,
            mode,
            group_id,
        },
        name.as_deref(),
        endpoint,
    )?;
    // Die Oberfläche nimmt beides auch aus den Ereignissen auf (idempotent nach Id), ohne Neuladen.
    let _ = app.emit(PROJECT_CHANGED_EVENT, &created.project);
    let _ = app.emit(SESSION_CHANGED_EVENT, &created.session);
    Ok(created)
}

#[tauri::command]
pub async fn project_rename(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
    name: String,
) -> Result<(), CommandError> {
    registry.rename_project(&app, &project_id, &name)
}

#[tauri::command]
pub async fn project_set_self_release(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
    value: SelfRelease,
) -> Result<ProjectSummary, CommandError> {
    registry.set_project_self_release(&app, &project_id, value)
}

/// Stufe des Vorhabens in der globalen Warteschlange (ADR 068).
#[tauri::command]
pub async fn project_set_priority(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
    value: ProjectPriority,
) -> Result<ProjectSummary, CommandError> {
    registry.set_project_priority(&app, &project_id, value)
}

#[tauri::command]
pub async fn project_add_repository(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
    repository_id: String,
) -> Result<ProjectSummary, CommandError> {
    registry.add_repository(&app, &project_id, &repository_id)
}

#[tauri::command]
pub async fn project_archive(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    terminals: tauri::State<'_, TerminalService>,
    project_id: String,
) -> Result<(), CommandError> {
    registry.archive_project(&app, &project_id)?;
    terminals.close_project(&app, &project_id);
    Ok(())
}

#[tauri::command]
pub async fn project_group_list(
    registry: tauri::State<'_, SessionRegistry>,
) -> Result<Vec<ProjectGroup>, CommandError> {
    registry.list_project_groups()
}

#[tauri::command]
pub async fn project_group_create(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    name: String,
) -> Result<ProjectGroup, CommandError> {
    registry.create_project_group(&app, &name)
}

#[tauri::command]
pub async fn project_group_rename(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    id: String,
    name: String,
) -> Result<(), CommandError> {
    registry.rename_project_group(&app, &id, &name)
}

#[tauri::command]
pub async fn project_group_delete(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    id: String,
    stop_agents: Option<bool>,
) -> Result<(), CommandError> {
    registry.delete_project_group(&app, &id, stop_agents.unwrap_or(false))
}

#[tauri::command]
pub async fn project_group_set_collapsed(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    id: String,
    collapsed: bool,
) -> Result<(), CommandError> {
    registry.set_project_group_collapsed(&app, &id, collapsed)
}

/// Stellt ein Vorhaben vor `before` (in dessen Gruppe) oder, ohne `before`, ans Ende der Gruppe
/// `group_id` (`None` = ohne Gruppe); die Oberfläche gibt mit `before` auch dessen Gruppe an. Ein Vorhaben eines Hosts ändert beim Gast nur seine lokale
/// Gruppe, nie den Host (ADR 059); seine Reihenfolge ist dort fest.
// Die Parameter sind die Aufrufform der Oberfläche (`moveProject`); vier davon stellt Tauri selbst.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn project_move(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    clients: tauri::State<'_, Arc<RemoteClients>>,
    database: tauri::State<'_, Arc<Database>>,
    project_id: String,
    before: Option<String>,
    group_id: Option<String>,
    stop_agents: Option<bool>,
) -> Result<(), CommandError> {
    if let Some(host_id) = clients.host_of(&project_id) {
        return guest::set_group(
            &app,
            &clients,
            &database,
            &host_id,
            &project_id,
            group_id.as_deref(),
        );
    }
    let target = match &before {
        Some(before) => MoveTarget::Before(before),
        None => MoveTarget::EndOf(group_id.as_deref()),
    };
    registry.move_project(&app, &project_id, target, stop_agents.unwrap_or(false))
}

/// Ein Vorhaben eines Hosts ordnet nur die lokale Tabelle ein, nie der Host (ADR 059).
#[tauri::command]
pub async fn project_set_group(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    clients: tauri::State<'_, Arc<RemoteClients>>,
    database: tauri::State<'_, Arc<Database>>,
    project_id: String,
    group_id: Option<String>,
    stop_agents: Option<bool>,
) -> Result<(), CommandError> {
    match clients.host_of(&project_id) {
        Some(host_id) => guest::set_group(
            &app,
            &clients,
            &database,
            &host_id,
            &project_id,
            group_id.as_deref(),
        ),
        None => registry.set_project_group(
            &app,
            &project_id,
            group_id.as_deref(),
            stop_agents.unwrap_or(false),
        ),
    }
}
