//! Sprints in der Registry (ADR 084): Anlegen samt Sprint-Master, Liste, Ändern und Löschen. Der Master
//! ist eine Session ohne Vorhaben im Workspace des Sprints; sein Planungsauftrag wartet wie eine eigene
//! Nachricht des Benutzers auf einen Platz der globalen Grenze und geht als Planungszug hinaus
//! (`plan_prompt` und Wächter wie „Plane Vorhaben“, ADR 062).
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

use tauri::{AppHandle, Emitter, Manager};

use super::{
    Outbox, Session, SessionRegistry, SessionState, persist, queue_user_turn, row_of,
    schedule_pass, update,
};
use crate::agents::claude::locate::find_claude;
use crate::attachments;
use crate::db::sessions as session_rows;
use crate::db::sprints as sprint_rows;
use crate::error::CommandError;
use crate::filesystem::workspace::data_dir;
use crate::mcp_access::McpAccess;
use crate::sessions::model::SessionStatus;
use crate::sessions::name_from_task;
use crate::settings::{
    self,
    model::{OperatingMode, Settings},
};
use crate::sprints::{
    self, SPRINTS_CHANGED_EVENT,
    model::{Sprint, SprintCreated, SprintInput, SprintPatch},
};

const SPRINT_NEEDS_CLAUDE: &str = "Ein Sprint-Master plant nur in der Betriebsart „Claude“: Nur dort \
     hat die Session die Werkzeuge des Verwalters.";

/// Der Planungsauftrag des Sprint-Masters: Sprint, Ziel, Zeitraum und wie sein Plan aussieht vor dem
/// Auftrag des Benutzers.
/// Der Chat zeigt ihn so; an den Agenten geht er in `plan_prompt` (ADR 062).
pub fn sprint_task(sprint: &Sprint, task: &str) -> String {
    let mut lines: Vec<String> = vec![format!("Sprint „{}“", sprint.title)];
    if !sprint.goal.is_empty() {
        lines.push(format!("Sprint-Ziel: {}", sprint.goal));
    }
    match (&sprint.starts_on, &sprint.ends_on) {
        (Some(starts_on), Some(ends_on)) => {
            lines.push(format!("Zeitraum: {starts_on} bis {ends_on}"));
        }
        (Some(starts_on), None) => lines.push(format!("Zeitraum: ab {starts_on}")),
        (None, Some(ends_on)) => lines.push(format!("Zeitraum: bis {ends_on}")),
        (None, None) => {}
    }
    lines.push(SPRINT_STATIONS_HINT.to_owned());
    format!("{}\n\n{}", lines.join("\n"), task.trim())
}

/// Wie der Plan eines Sprints aussieht (ADR 084, Abschnitt „Sprint-Stationen“); die Feldnamen nennt die
/// Beschreibung von `implementation_create`.
const SPRINT_STATIONS_HINT: &str = "Der Plan des Sprints besteht aus Sprint-Stationen (Art \
     „Vorhaben“, kind: \"project\"): Jede legt ein Vorhaben an und startet darin einen Master mit ihrem \
     Auftrag. Bekannte Repositories, Gruppen und Prompt-Vorlagen liest du mit sprint_context.";

impl SessionRegistry {
    /// Alle Sprints, neueste zuerst.
    pub fn sprint_list(&self) -> Result<Vec<Sprint>, CommandError> {
        self.database
            .with(|connection| sprint_rows::load_all(connection))
    }

    /// Der Sprint, zu dem die Session gehört: ihr eigener (Sprint-Master und Stationen der
    /// Sprint-Umsetzung) oder der, der ihr Vorhaben angelegt hat (`projects.sprint_id`). `None` bei einer
    /// Session ohne Sprint oder einer unbekannten. Nie unter einer Sperre aufrufen.
    pub fn sprint_of_session(&self, session_id: &str) -> Option<String> {
        let session = self.get(session_id).ok()?;
        if let Some(sprint_id) = session.sprint_id() {
            return Some(sprint_id.to_owned());
        }
        let project_id = session.project_id()?;
        self.database
            .with(|connection| sprint_rows::of_project(connection, project_id))
            .ok()
            .flatten()
    }

    /// Legt Sprint, Workspace und Sprint-Master an. Der Master steht danach auf „pausiert“ mit dem
    /// Planungsauftrag als wartender eigener Nachricht; der nächste Durchgang der Warteschlange gibt sie
    /// frei, sobald ein Platz frei ist (nicht am Tor vorbei).
    pub fn sprint_create(
        &self,
        app: &AppHandle,
        input: SprintInput,
    ) -> Result<SprintCreated, CommandError> {
        let loaded = settings::load(&self.database)?;
        if loaded.operating_mode != OperatingMode::Claude {
            return Err(CommandError::Implementation(SPRINT_NEEDS_CLAUDE.to_owned()));
        }
        find_claude().ok_or(CommandError::ClaudeNotFound)?;
        let staging = attachments::staging_dir(app)?;
        let (sprint, session) =
            self.create_sprint_with_master(&data_dir(app)?, &staging, input, &loaded)?;
        // Die Oberfläche bekommt die neue Session; ihren Chat liest sie beim Öffnen.
        update(
            app,
            &session,
            |_state: &mut SessionState, outbox: &mut Outbox| {
                outbox.summary_dirty = true;
                Ok(())
            },
        )?;
        schedule_pass(app);
        self.emit_sprints_changed(app);
        Ok(SprintCreated {
            sprint,
            session_id: session.id.clone(),
        })
    }

    /// Der Teil von `sprint_create` ohne Oberfläche: Sprint-Zeile, Workspace unter `data_dir`, Master in
    /// der Map und der eingereihte Planungsauftrag. Alles oder nichts: Scheitert ein Schritt, bleiben
    /// weder Zeilen noch Workspace zurück.
    pub(super) fn create_sprint_with_master(
        &self,
        data_dir: &Path,
        staging: &Path,
        input: SprintInput,
        loaded: &Settings,
    ) -> Result<(Sprint, Arc<Session>), CommandError> {
        sprints::require_task(&input.task)?;
        let sprint_id = uuid::Uuid::new_v4().to_string();
        let session_id = uuid::Uuid::new_v4().to_string();
        let mut sprint = Sprint {
            id: sprint_id.clone(),
            title: input.title.trim().to_owned(),
            goal: input.goal.trim().to_owned(),
            starts_on: input.starts_on,
            ends_on: input.ends_on,
            parallel_max: input.parallel_max,
            hand_stations: input.hand_stations.unwrap_or_default(),
            paused: false,
            started: false,
            workspace: String::new(),
            master_session_id: Some(session_id.clone()),
            implementation_id: None,
            created_at: sprints::now_text(),
            finished_at: None,
            cancelled_at: None,
        };
        sprints::validate(&sprint)?;
        let workspace = sprints::create_workspace(data_dir, &sprint_id)?;
        sprint.workspace = workspace.to_string_lossy().into_owned();
        let task = sprint_task(&sprint, &input.task);
        let mut state = SessionState::new(
            name_from_task(&input.task),
            input.model,
            input.effort,
            loaded.default_mode,
        );
        state.name_auto = true;
        state.codex_model = loaded.default_codex_model.clone();
        // Nie gestartet, aber nicht „neu“: Nur so wartet die eigene Nachricht auf einen Platz.
        state.status = SessionStatus::Paused;
        let session = Arc::new(Session {
            id: session_id.clone(),
            project_id: None,
            sprint_id: Some(sprint_id.clone()),
            number: 1,
            workspace: workspace.clone(),
            repositories: RwLock::new(Vec::new()),
            database: Arc::clone(&self.database),
            state: Mutex::new(state),
            deleted: AtomicBool::new(false),
        });
        let row = row_of(&session, &session.lock());
        let saved = self.database.with(|connection| {
            sprint_rows::insert(connection, &sprint)?;
            session_rows::upsert(connection, &row)
        });
        let queued = saved.and_then(|()| {
            let mut state = session.lock();
            let mut outbox = Outbox::default();
            let queued = queue_user_turn(
                staging,
                &session,
                &mut state,
                &mut outbox,
                &task,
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
            let _ = self
                .database
                .with(|connection| sprint_rows::delete(connection, &sprint_id));
            let _ = fs::remove_dir_all(&workspace);
            return Err(error);
        }
        self.lock_sessions()
            .insert(session_id, Arc::clone(&session));
        Ok((sprint, session))
    }

    /// Ändert Titel, Ziel, Zeitraum, „Parallel max.“ oder „Handstationen“ eines Sprints.
    pub fn sprint_update(
        &self,
        app: &AppHandle,
        id: &str,
        patch: SprintPatch,
    ) -> Result<Sprint, CommandError> {
        let mut sprint = self.load_sprint(id)?;
        sprints::apply_patch(&mut sprint, patch);
        sprints::validate(&sprint)?;
        self.database
            .with(|connection| sprint_rows::update_fields(connection, &sprint))?;
        self.emit_sprints_changed(app);
        Ok(sprint)
    }

    /// Löscht einen Sprint, solange keine Station seiner Umsetzung gestartet ist: seine Sessions (deren
    /// Agenten vorher beendet), seine Umsetzung, seine Zeile und seinen Workspace. Vorhaben, die er
    /// angelegt hat, bleiben.
    pub fn sprint_delete(&self, app: &AppHandle, id: &str) -> Result<(), CommandError> {
        let members = self.delete_sprint_with(id, |member| self.cancel(app, &member.id))?;
        if let Some(access) = app.try_state::<Arc<McpAccess>>() {
            for member in &members {
                access.forget(&member.id);
            }
        }
        self.emit_sprints_changed(app);
        Ok(())
    }

    /// Der Teil von `sprint_delete` ohne Oberfläche: Prüfung, `stop` je Session des Sprints, Zeilen, Map
    /// und Workspace. Gibt die gelöschten Sessions zurück.
    pub(super) fn delete_sprint_with(
        &self,
        id: &str,
        mut stop: impl FnMut(&Session) -> Result<(), CommandError>,
    ) -> Result<Vec<Arc<Session>>, CommandError> {
        let sprint = self.load_sprint(id)?;
        let has_started = self
            .database
            .with(|connection| sprint_rows::has_started_station(connection, id))?;
        sprints::refuse_delete_after_start(has_started)?;
        let members = self.sprint_members(id);
        for member in &members {
            stop(member)?;
            member
                .deleted
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
        self.database
            .with(|connection| sprint_rows::delete(connection, id))?;
        {
            let mut sessions = self.lock_sessions();
            for member in &members {
                sessions.remove(&member.id);
            }
        }
        // Ein Ordner, den Windows noch festhält, bleibt liegen; für den Nutzer kein Fehler.
        let _ = fs::remove_dir_all(&sprint.workspace);
        Ok(members)
    }

    fn load_sprint(&self, id: &str) -> Result<Sprint, CommandError> {
        self.database
            .with(|connection| sprint_rows::load(connection, id))?
            .ok_or_else(|| CommandError::Implementation(format!("Sprint nicht gefunden: {id}")))
    }

    /// Ob der nächste Zug der Session ein Planungszug ist: Sie ist Master eines Sprints, der noch keine
    /// Umsetzung hat, oder Master eines Kind-Vorhabens einer Sprint-Station. Den Rest
    /// (`has_agent_history`) prüft der Aufrufer unter der Sperre.
    pub(super) fn plans_sprint(&self, session: &Session) -> bool {
        // Der Master eines Kind-Vorhabens plant mit seinem ersten Zug (ADR 084, Sprint-Stationen).
        if session.lock().sprint_station_of.is_some() {
            return true;
        }
        let Some(sprint_id) = session.sprint_id() else {
            return false;
        };
        self.database
            .with(|connection| sprint_rows::load(connection, sprint_id))
            .ok()
            .flatten()
            .is_some_and(|sprint: Sprint| {
                sprint.master_session_id.as_deref() == Some(session.id.as_str())
                    && sprint.implementation_id.is_none()
            })
    }

    /// Nur für Tests ohne `AppHandle`: eine Session des Sprints ohne Agent, nur im Speicher.
    #[cfg(test)]
    pub(crate) fn add_sprint_session_for_test(
        &self,
        session_id: &str,
        sprint_id: &str,
        status: SessionStatus,
    ) {
        use crate::agents::event::{Effort, Mode, ModelId};
        let mut state = SessionState::new(
            "Session 2".to_owned(),
            ModelId::Sonnet,
            Effort::High,
            Mode::Auto,
        );
        state.status = status;
        let session = Arc::new(Session {
            id: session_id.to_owned(),
            project_id: None,
            sprint_id: Some(sprint_id.to_owned()),
            number: 2,
            workspace: std::path::PathBuf::new(),
            repositories: RwLock::new(Vec::new()),
            database: Arc::clone(&self.database),
            state: Mutex::new(state),
            deleted: AtomicBool::new(false),
        });
        self.lock_sessions().insert(session_id.to_owned(), session);
    }

    /// Meldet die ganze Liste (`sprints://changed`); eine unlesbare Liste meldet nichts.
    pub(crate) fn emit_sprints_changed(&self, app: &AppHandle) {
        if let Ok(all) = self.sprint_list() {
            let _ = app.emit(SPRINTS_CHANGED_EVENT, all);
        }
    }
}

#[cfg(test)]
mod tests;
