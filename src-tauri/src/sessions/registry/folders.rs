//! Zugewiesene Ordner einer Session (ADR 094): Lesen, Ändern und die Ordner einer Reichweite für die Changes.
//! Die Arbeit liegt in `session_folders::store`; hier hängt sie an der Session.
//!
//! Wie bei den Worktrees sendet `change_folders` kein Ereignis: Wer ohne `app` ändert, meldet danach
//! `session-folders://changed` mit `emit_session_folders_changed`.
use std::sync::Arc;

use serde_json::Value;
use tauri::{AppHandle, Emitter};

use super::worktree::WorktreeRepository;
use super::{Home, Session, SessionRegistry, now_ms};
use crate::error::CommandError;
use crate::implementation::model::{StationInput, StationPatch};
use crate::session_folders;
use crate::session_folders::model::{FolderOrigin, SessionFolder, SessionFoldersChangedEvent};
use crate::session_folders::store::{self, Change};
use crate::session_tools::tools::ToolReply;
use crate::worktrees::{RepositoryCheckout, SessionRepository};

pub const SESSION_FOLDERS_CHANGED_EVENT: &str = "session-folders://changed";

/// Meldet `session-folders://changed`; ein Sendefehler ändert nichts an den Ordnern.
pub fn emit_session_folders_changed(app: &AppHandle, session_id: &str) {
    let _ = app.emit(
        SESSION_FOLDERS_CHANGED_EVENT,
        SessionFoldersChangedEvent {
            session_id: session_id.to_owned(),
        },
    );
}

impl SessionRegistry {
    /// Die Ordner der Session: erst die gespeicherten nach `added_at`, dann die abgeleiteten nach Pfad.
    pub fn session_folders(&self, session_id: &str) -> Result<Vec<SessionFolder>, CommandError> {
        let session = self.get(session_id)?;
        store::list(&session.database, session_id, session.project_id())
    }

    /// Startordner des Ordner-Dialogs: der Haupt-Checkout des ersten Repositorys der Session, ohne Repository nichts.
    pub fn session_folders_start(&self, session_id: &str) -> Result<Option<String>, CommandError> {
        let (_, repositories) = self.repositories_of(session_id)?;
        Ok(repositories.first().map(|repository: &SessionRepository| {
            repository.repository_path.to_string_lossy().into_owned()
        }))
    }

    /// Die eine Funktion für Befehl, Werkzeug und Stationsstart; atomar, der Fehler nennt den ersten Eintrag.
    pub fn change_folders(
        &self,
        session_id: &str,
        add: &[String],
        remove: &[String],
        origin: FolderOrigin,
    ) -> Result<Vec<SessionFolder>, CommandError> {
        let session = self.get(session_id)?;
        let repositories = session.repositories();
        store::change(
            &session.database,
            session_id,
            session.project_id(),
            &repositories,
            &Change {
                add,
                remove,
                origin,
                now: now_ms(),
            },
        )
    }

    /// `verwalter_session_folders`: wirkt nur auf die eigene Session des Aufrufers (ADR 094).
    pub fn tool_session_folders(
        &self,
        app: &AppHandle,
        caller_id: &str,
        add: &[String],
        remove: &[String],
    ) -> ToolReply {
        let reply = self.session_folders_reply(caller_id, add, remove)?;
        if !add.is_empty() || !remove.is_empty() {
            emit_session_folders_changed(app, caller_id);
        }
        Ok(Value::String(reply))
    }

    /// Der Teil von `tool_session_folders` ohne `AppHandle`: ändert, dann die Antwort mit allen Ordnern.
    fn session_folders_reply(
        &self,
        caller_id: &str,
        add: &[String],
        remove: &[String],
    ) -> Result<String, String> {
        let folders = if add.is_empty() && remove.is_empty() {
            self.session_folders(caller_id)
        } else {
            self.change_folders(caller_id, add, remove, FolderOrigin::Tool)
        }
        .map_err(|error: CommandError| match error {
            // Die Meldung der Ablehnung ohne das Präfix „Dateisystem:“.
            CommandError::Io(message) => message,
            other => other.to_string(),
        })?;
        Ok(folders_text(&folders))
    }

    /// Die Felder `folders` neuer und geänderter Stationen gegen die Repositories des Vorhabens: Form und Ort
    /// (`check_planned`), ohne Dateisystem. Ein Sprint hat keine Repositories, dort scheitert jeder Eintrag.
    pub fn check_station_folders(
        &self,
        home: Home<'_>,
        stations: &[(String, &StationInput)],
        patches: &[StationPatch],
    ) -> Result<(), String> {
        let named: Vec<(String, Vec<String>)> = stations
            .iter()
            .filter_map(|(field, station): &(String, &StationInput)| {
                station
                    .folders_spec()
                    .map(|folders| (field.clone(), folders))
            })
            .chain(patches.iter().enumerate().filter_map(|(index, patch)| {
                let folders: Vec<String> = patch
                    .folders
                    .iter()
                    .flatten()
                    .map(|folder: &String| folder.trim().to_owned())
                    .filter(|folder: &String| !folder.is_empty())
                    .collect();
                (!folders.is_empty()).then(|| (format!("change[{index}]"), folders))
            }))
            .collect();
        if named.is_empty() {
            return Ok(());
        }
        let repositories: Vec<SessionRepository> = match home {
            Home::Project(project_id) => self
                .worktree_repositories(project_id)
                .into_iter()
                .map(|repository: WorktreeRepository| SessionRepository {
                    name: repository.name,
                    repository_path: repository.path,
                    base_ref: String::new(),
                    base_commit: String::new(),
                    checkout: RepositoryCheckout::Main,
                })
                .collect(),
            Home::Sprint(_) | Home::None => Vec::new(),
        };
        for (field, folders) in &named {
            for folder in folders {
                session_folders::check_planned(folder, &repositories)
                    .map_err(|message: String| format!("{field}.folders: {message}"))?;
            }
        }
        Ok(())
    }

    /// Der Start einer Station: jeder Ordner aus dem Plan einzeln mit `change_folders` (Herkunft Plan), damit
    /// ein ungültiger die anderen nicht aufhält. Ein Eintrag, der scheitert, kommt mit seiner Meldung ins Log
    /// der Session. Gibt zurück, ob mindestens einer übernommen wurde.
    pub fn apply_planned_folders(&self, session_id: &str, folders: &[String]) -> bool {
        let mut applied = false;
        for folder in folders {
            match self.change_folders(
                session_id,
                std::slice::from_ref(folder),
                &[],
                FolderOrigin::Plan,
            ) {
                Ok(_) => applied = true,
                Err(error) => {
                    let message = match error {
                        CommandError::Io(message) => message,
                        other => other.to_string(),
                    };
                    self.log_session_line(session_id, format!("Ordner aus dem Plan: {message}"));
                }
            }
        }
        applied
    }

    /// Die Ordner aller Sessions in `ids` für `changes_input`, ohne Doppelte.
    pub(super) fn scope_folders(&self, ids: &[String]) -> Result<Vec<String>, CommandError> {
        let sessions: Vec<(String, Option<String>)> = ids
            .iter()
            .map(|id: &String| {
                let project_id = self
                    .get(id)
                    .ok()
                    .and_then(|session: Arc<Session>| session.project_id().map(str::to_owned));
                (id.clone(), project_id)
            })
            .collect();
        store::scope_paths(&self.database, &sessions)
    }
}

/// Die Antwort des Werkzeugs: je Ordner eine Zeile `<Pfad> · <Herkunft>`.
fn folders_text(folders: &[SessionFolder]) -> String {
    if folders.is_empty() {
        return "Diese Session hat keine zugewiesenen Ordner.".to_owned();
    }
    let mut text = "Ordner dieser Session:".to_owned();
    for folder in folders {
        let origin = match folder.origin {
            FolderOrigin::User => "Nutzer",
            FolderOrigin::Tool => "Agent",
            FolderOrigin::Plan => "Plan",
            FolderOrigin::StationWorktree => "Worktree der Station",
            FolderOrigin::ProjectWorktree => "Worktree des Vorhabens",
        };
        text.push_str(&format!("\n{} · {origin}", folder.path));
    }
    text
}

#[cfg(test)]
mod tool_tests;
