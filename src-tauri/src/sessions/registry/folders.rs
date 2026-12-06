//! Zugewiesene Ordner einer Session (ADR 094): Lesen, Ändern und die Ordner einer Reichweite für die Changes.
//! Die Arbeit liegt in `session_folders::store`; hier hängt sie an der Session.
//!
//! Wie bei den Worktrees sendet `change_folders` kein Ereignis: Wer ohne `app` ändert, meldet danach
//! `session-folders://changed` mit `emit_session_folders_changed`.
use std::sync::Arc;

use tauri::{AppHandle, Emitter};

use super::{Session, SessionRegistry, now_ms};
use crate::error::CommandError;
use crate::session_folders::model::{FolderOrigin, SessionFolder, SessionFoldersChangedEvent};
use crate::session_folders::store::{self, Change};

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
