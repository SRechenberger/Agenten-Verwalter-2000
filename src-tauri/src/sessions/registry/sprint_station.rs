//! Sprint-Stationen in der Registry (ADR 084, Abschnitt „Sprint-Stationen“): das Kind-Vorhaben samt
//! Master anlegen, dessen erste Nachricht wie eine eigene Nachricht des Benutzers auf einen Platz der
//! globalen Grenze wartet und als Planungszug hinausgeht; Bindung an die Station, Übergabe des Masters,
//! Lesegrenze des Sprint-Masters (S2) und das Lesewerkzeug `sprint_context`.
//!
//! Sperren wie überall in der Registry: Datenbank und Session-Sperren nacheinander, nie zwei
//! Session-Sperren zugleich.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use super::{
    Outbox, PROJECT_CHANGED_EVENT, ProjectState, Session, SessionRegistry, SessionState,
    new_session_defaults, persist, queue_user_turn, row_of, schedule_pass, update,
};
use crate::agents::event::{Effort, ModelId};
use crate::attachments;
use crate::db::implementations as implementation_rows;
use crate::db::project_groups as group_rows;
use crate::db::projects::{self as project_rows, ProjectRow};
use crate::db::repositories::{self as repository_rows, RepositoryRow};
use crate::db::sessions as session_rows;
use crate::db::sprints as sprint_rows;
use crate::db::{prompt_templates as template_rows, session_repositories};
use crate::endpoints::model::EndpointChoice;
use crate::error::CommandError;
use crate::filesystem::workspace::{data_dir, new_workspace_in};
use crate::projects::model::{ProjectGroup, ProjectPriority};
use crate::prompt_templates::model::PromptTemplate;
use crate::sessions::model::SessionStatus;
use crate::settings::{self, model::Settings};
use crate::sprints::model::Sprint;
use crate::worktrees::{self, RepositoryCheckout, SessionRepository};

/// Was eine fällige Sprint-Station anlegt: das Vorhaben (Repositories und Gruppe schon aufgelöst) und
/// seinen Master mit erster Nachricht, Modell, Denkaufwand und Systemprompt.
#[derive(Debug, Clone)]
pub struct SprintProject {
    pub sprint_id: String,
    /// Die Umsetzung des Sprints; der Master meldet an deren Master.
    pub sprint_implementation_id: String,
    pub name: String,
    pub repositories: Vec<RepositoryRow>,
    pub group_id: Option<String>,
    pub priority: ProjectPriority,
    pub first_message: String,
    pub model: Option<ModelId>,
    pub effort: Option<Effort>,
    /// Das Endpunkt-Modell der Sprint-Station (ADR 083): Der Master läuft dann auf dem Endpunkt.
    pub endpoint: Option<EndpointChoice>,
    pub agent_prompt: Option<String>,
}

/// Ein bekanntes Repository für den Planer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContextRepository {
    pub path: String,
    pub name: String,
}

/// Eine Prompt-Vorlage für den Planer, ohne Text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContextTemplate {
    pub id: String,
    pub name: String,
}

/// Antwort von `sprint_context` (V-S): bekannte Repositories, Gruppen und Prompt-Vorlagen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SprintContext {
    pub repositories: Vec<ContextRepository>,
    pub groups: Vec<String>,
    pub prompt_templates: Vec<ContextTemplate>,
}

/// Ordnergrenze beachtet, `/` und `\` gleich, ohne Groß/Klein: ein Pfad aus dem Plan gegen den
/// gespeicherten Pfad eines Repositorys.
fn same_path(left: &str, right: &str) -> bool {
    let norm = |path: &str| {
        path.trim()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    };
    norm(left) == norm(right)
}

/// Die Repositories einer Sprint-Station: je Eintrag ein bekanntes Repository mit diesem Pfad, sonst mit
/// diesem Namen (ohne Groß/Klein). Ein unbekannter Eintrag ist ein Fehler, der Feld und Wert nennt.
pub fn resolve_repositories(
    wanted: &[String],
    known: &[RepositoryRow],
    field: &str,
) -> Result<Vec<RepositoryRow>, String> {
    let mut found: Vec<RepositoryRow> = Vec::with_capacity(wanted.len());
    for (index, entry) in wanted.iter().enumerate() {
        let entry = entry.trim();
        let row = known
            .iter()
            .find(|row: &&RepositoryRow| same_path(&row.path, entry))
            .or_else(|| {
                known
                    .iter()
                    .find(|row: &&RepositoryRow| row.name.eq_ignore_ascii_case(entry))
            })
            .ok_or_else(|| {
                format!(
                    "{field}.repositories[{index}]: kein bekanntes Repository „{entry}“ (Pfad oder \
                     Name aus sprint_context)"
                )
            })?;
        if !found.iter().any(|seen: &RepositoryRow| seen.id == row.id) {
            found.push(row.clone());
        }
    }
    Ok(found)
}

/// Die Gruppe einer Sprint-Station nach Namen (ohne Groß/Klein); `None` ohne Angabe.
pub fn resolve_group(
    wanted: Option<&str>,
    groups: &[ProjectGroup],
    field: &str,
) -> Result<Option<String>, String> {
    let Some(name) = wanted.map(str::trim) else {
        return Ok(None);
    };
    groups
        .iter()
        .find(|group: &&ProjectGroup| group.name.trim().eq_ignore_ascii_case(name))
        .map(|group: &ProjectGroup| Some(group.id.clone()))
        .ok_or_else(|| format!("{field}.group: keine Gruppe „{name}“ (Gruppen aus sprint_context)"))
}

/// Die Ordner, die der Sprint-Master lesen darf (S2): je Kind-Vorhaben dessen Workspace und die
/// Haupt-Checkouts seiner Sessions, ohne Doppelte.
pub fn read_dirs_of(members: &[Arc<Session>]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for member in members {
        let mut candidates: Vec<PathBuf> = vec![member.workspace.clone()];
        candidates.extend(
            member
                .repositories()
                .iter()
                .filter(|repository: &&SessionRepository| {
                    matches!(repository.checkout, RepositoryCheckout::Main)
                })
                .map(|repository: &SessionRepository| repository.repository_path.clone()),
        );
        for dir in candidates {
            if !dir.as_os_str().is_empty() && !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    dirs
}

impl SessionRegistry {
    /// `sprint_context`: was der Planer eines Sprints für eine Sprint-Station braucht.
    pub fn sprint_context(&self) -> Result<SprintContext, CommandError> {
        self.database.with(|connection| {
            Ok(SprintContext {
                repositories: repository_rows::list(connection)?
                    .into_iter()
                    .map(|row: RepositoryRow| ContextRepository {
                        path: row.path,
                        name: row.name,
                    })
                    .collect(),
                groups: group_rows::list(connection)?
                    .into_iter()
                    .map(|group: ProjectGroup| group.name)
                    .collect(),
                prompt_templates: template_rows::list(connection)?
                    .into_iter()
                    .map(|template: PromptTemplate| ContextTemplate {
                        id: template.id,
                        name: template.name,
                    })
                    .collect(),
            })
        })
    }

    /// Ist die Session der Master eines Sprints?
    pub fn is_sprint_master(&self, session_id: &str) -> bool {
        let Some(sprint_id) = self
            .get(session_id)
            .ok()
            .and_then(|session: Arc<Session>| session.sprint_id().map(str::to_owned))
        else {
            return false;
        };
        self.sprint(&sprint_id)
            .ok()
            .flatten()
            .is_some_and(|sprint: Sprint| sprint.master_session_id.as_deref() == Some(session_id))
    }

    /// Repositories und Gruppe einer Sprint-Station gegen das, was die App kennt.
    pub fn resolve_sprint_project(
        &self,
        repositories: &[String],
        group: Option<&str>,
        field: &str,
    ) -> Result<(Vec<RepositoryRow>, Option<String>), CommandError> {
        let (known, groups) = self.database.with(|connection| {
            Ok((
                repository_rows::list(connection)?,
                group_rows::list(connection)?,
            ))
        })?;
        let rows = resolve_repositories(repositories, &known, field)
            .map_err(CommandError::Implementation)?;
        let group_id =
            resolve_group(group, &groups, field).map_err(CommandError::Implementation)?;
        Ok((rows, group_id))
    }

    /// Legt das Kind-Vorhaben einer Sprint-Station an und darin seinen Master, dessen erste Nachricht
    /// auf einen Platz wartet (nicht am Tor vorbei). Gibt (Vorhaben, Master) zurück. Den Durchgang, der
    /// ihn freigibt, stößt der Aufrufer nach der Bindung an.
    pub fn create_sprint_project(
        &self,
        app: &AppHandle,
        request: SprintProject,
    ) -> Result<(String, String), CommandError> {
        let loaded = settings::load(&self.database)?;
        let staging = attachments::staging_dir(app)?;
        let sprint_id = request.sprint_id.clone();
        let (project_id, session) =
            self.create_sprint_project_in(&data_dir(app)?, &staging, request, &loaded)?;
        update(
            app,
            &session,
            |_state: &mut SessionState, outbox: &mut Outbox| {
                outbox.summary_dirty = true;
                Ok(())
            },
        )?;
        if let Ok(summary) = self.project_summary(&project_id) {
            let _ = app.emit(PROJECT_CHANGED_EVENT, summary);
        }
        // Wie `create_project`: ein Vorhaben in einer freigegebenen Gruppe ist gleich freigegeben.
        let _ = self.sync_shared(app, false);
        self.refresh_sprint_reads(&sprint_id);
        Ok((project_id, session.id.clone()))
    }

    /// Der Teil von `create_sprint_project` ohne Oberfläche: Vorhaben mit `projects.sprint_id`, Gruppe und
    /// Priorität, Workspace unter `data_dir`, Master „pausiert“ mit der ersten Nachricht als wartender
    /// eigener Nachricht. Alles oder nichts.
    pub(super) fn create_sprint_project_in(
        &self,
        data_dir: &Path,
        staging: &Path,
        request: SprintProject,
        loaded: &Settings,
    ) -> Result<(String, Arc<Session>), CommandError> {
        let repositories = worktrees::main_checkouts(&request.repositories)?;
        let project_id = uuid::Uuid::new_v4().to_string();
        let session_id = uuid::Uuid::new_v4().to_string();
        let workspace = new_workspace_in(data_dir, &project_id)?;
        let (model, codex_model, default_effort) = new_session_defaults(loaded, request.model);
        let mut state = SessionState::new(
            request.name.clone(),
            model,
            request.effort.unwrap_or(default_effort),
            loaded.default_mode,
        );
        state.codex_model = codex_model;
        state.ticket_roots = worktrees::ticket_roots(&repositories);
        state.agent_prompt = request.agent_prompt;
        state.endpoint = request.endpoint;
        state.sprint_station_of = Some(request.sprint_implementation_id.clone());
        // Nie gestartet, aber nicht „neu“: Nur so wartet die erste Nachricht auf einen Platz.
        state.status = SessionStatus::Paused;
        let mut project = ProjectState::new(request.name.clone(), state.created_at);
        project.self_release = loaded.default_self_release;
        project.group_id.clone_from(&request.group_id);
        project.priority = request.priority;
        let session = Arc::new(Session {
            id: session_id.clone(),
            project_id: Some(project_id.clone()),
            sprint_id: None,
            number: 1,
            workspace: workspace.clone(),
            repositories: RwLock::new(repositories),
            database: Arc::clone(&self.database),
            state: Mutex::new(state),
            deleted: AtomicBool::new(false),
        });
        let row = row_of(&session, &session.lock());
        let saved = self.database.with(|connection| {
            project.position = project_rows::next_top_position(connection)?;
            project_rows::insert(
                connection,
                &ProjectRow {
                    id: project_id.clone(),
                    name: project.name.clone(),
                    created_at: project.created_at,
                    tldr: None,
                    tldr_at: None,
                    tldr_sources: None,
                    name_auto: false,
                    self_release: project.self_release,
                    group_id: project.group_id.clone(),
                    priority: project.priority,
                    position: project.position,
                },
            )?;
            sprint_rows::set_project_sprint(connection, &project_id, &request.sprint_id)?;
            session_rows::upsert(connection, &row)?;
            session_repositories::insert_all(connection, &session_id, &session.repositories())
        });
        let queued = saved.and_then(|()| {
            let mut state = session.lock();
            let mut outbox = Outbox::default();
            let queued = queue_user_turn(
                staging,
                &session,
                &mut state,
                &mut outbox,
                &request.first_message,
                &[],
                &[],
                None,
                None,
                None,
            );
            persist(&session, &mut state, &mut outbox);
            queued
        });
        if let Err(error) = queued {
            let _ = self.database.with(|connection| {
                session_rows::delete(connection, &session_id)?;
                project_rows::delete(connection, &project_id)
            });
            let _ = fs::remove_dir_all(&workspace);
            return Err(error);
        }
        self.lock_projects().insert(project_id.clone(), project);
        self.lock_sessions()
            .insert(session_id, Arc::clone(&session));
        Ok((project_id, session))
    }

    /// Bindet die Sprint-Station an ihr Kind-Vorhaben und seinen Master (nicht über `session_id`).
    pub fn bind_project_station(
        &self,
        station_id: &str,
        project_id: &str,
        master_session_id: &str,
    ) -> Result<(), CommandError> {
        self.database.with(|connection| {
            implementation_rows::bind_project_child(
                connection,
                station_id,
                project_id,
                master_session_id,
            )
        })
    }

    /// Beginnt den Start einer Sprint-Station (`begin_project_run`); `false`: Er läuft schon, oder
    /// `parallel_max` ist erreicht.
    pub fn begin_project_station(
        &self,
        station_id: &str,
        parallel_max: Option<u32>,
    ) -> Result<bool, CommandError> {
        self.database.with(|connection| {
            implementation_rows::begin_project_run(
                connection,
                station_id,
                super::now_ms(),
                parallel_max,
            )
        })
    }

    /// Der Start scheiterte vor dem Vorhaben: Die Station steht mit Grund wieder bereit.
    pub fn fail_project_station(&self, station_id: &str, reason: &str) -> Result<(), CommandError> {
        self.database.with(|connection| {
            implementation_rows::fail_project_run(connection, station_id, reason)
        })
    }

    /// (Umsetzung, Station) der Sprint-Station, deren Kind-Vorhaben die Session als Master führt.
    pub fn project_station_of_master(
        &self,
        session_id: &str,
    ) -> Result<Option<(String, String)>, CommandError> {
        self.database.with(|connection| {
            implementation_rows::project_station_of_master(connection, session_id)
        })
    }

    /// Der Sprint als Zeile; `None`, wenn es ihn nicht gibt.
    pub fn sprint(&self, id: &str) -> Result<Option<Sprint>, CommandError> {
        self.database
            .with(|connection| sprint_rows::load(connection, id))
    }

    /// Markiert den Sprint als gestartet (die erste Sprint-Station hat begonnen).
    pub fn mark_sprint_started(&self, app: &AppHandle, id: &str) {
        let changed = self
            .database
            .with(|connection| sprint_rows::mark_started(connection, id));
        if matches!(changed, Ok(true)) {
            self.emit_sprints_changed(app);
        }
    }

    /// `sprint_set_paused` (V8): Ein pausierter Sprint startet keine Sprint-Station, und seine Vorhaben
    /// gelten als pausiert (`project_is_paused`), ihre eigene Priorität bleibt gespeichert. Danach läuft
    /// ein Durchgang: Ein fortgesetzter Sprint startet, was fällig ist.
    pub fn sprint_set_paused(
        &self,
        app: &AppHandle,
        id: &str,
        paused: bool,
    ) -> Result<Sprint, CommandError> {
        let sprint = self.store_sprint_paused(id, paused)?;
        self.emit_sprints_changed(app);
        for project_id in self
            .database
            .with(|connection| sprint_rows::projects_of(connection, id))?
        {
            if let Ok(summary) = self.project_summary(&project_id) {
                let _ = app.emit(PROJECT_CHANGED_EVENT, summary);
            }
        }
        if let Some(implementation_id) = &sprint.implementation_id {
            self.arm_implementation(implementation_id);
        }
        schedule_pass(app);
        Ok(sprint)
    }

    /// Der Teil von `sprint_set_paused` ohne Oberfläche.
    pub(super) fn store_sprint_paused(
        &self,
        id: &str,
        paused: bool,
    ) -> Result<Sprint, CommandError> {
        self.database.with(|connection| {
            sprint_rows::set_paused(connection, id, paused)?;
            sprint_rows::load(connection, id)?
                .ok_or_else(|| CommandError::Implementation(format!("Sprint nicht gefunden: {id}")))
        })
    }

    /// Setzt die Lesegrenze des Sprint-Masters (S2) neu: Workspace und Haupt-Checkouts aller Vorhaben des
    /// Sprints. Wirksam beim nächsten Start oder Neustart seines Agenten.
    pub fn refresh_sprint_reads(&self, sprint_id: &str) {
        let Ok(Some(sprint)) = self.sprint(sprint_id) else {
            return;
        };
        let Some(master) = sprint
            .master_session_id
            .as_deref()
            .and_then(|id: &str| self.get(id).ok())
        else {
            return;
        };
        let projects = self
            .database
            .with(|connection| sprint_rows::projects_of(connection, sprint_id))
            .unwrap_or_default();
        let members: Vec<Arc<Session>> = projects
            .iter()
            .flat_map(|project_id: &String| self.project_members(project_id))
            .collect();
        let dirs = read_dirs_of(&members);
        master.lock().read_only_dirs = dirs;
    }

    /// Beim App-Start: die Bindung der Kind-Master an ihre Sprint-Station (für das Wecken am Zugende) und
    /// die Lesegrenze jedes Sprint-Masters.
    pub(super) fn restore_sprint_stations(&self) {
        let masters = self
            .database
            .with(|connection| implementation_rows::child_master_sessions(connection))
            .unwrap_or_default();
        for (session_id, implementation_id) in masters {
            if let Ok(session) = self.get(&session_id) {
                session.lock().sprint_station_of = Some(implementation_id);
            }
        }
        for sprint in self.sprint_list().unwrap_or_default() {
            self.refresh_sprint_reads(&sprint.id);
        }
    }

    /// Übergabe des Masters im Kind-Vorhaben (nach `hand_over_child_master`): Der neue Master weckt am Zugende den Sprint-Master, der alte nicht.
    pub(super) fn move_sprint_station_mark(&self, from: Option<&str>, to: &str, sprint: &str) {
        if let Some(old) = from.and_then(|id: &str| self.get(id).ok()) {
            old.lock().sprint_station_of = None;
        }
        if let Ok(new) = self.get(to) {
            new.lock().sprint_station_of = Some(sprint.to_owned());
        }
    }
}

#[cfg(test)]
mod tests;
