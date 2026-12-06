//! Zugewiesene Ordner einer Session (ADR 094): die Befehle der Oberfläche. Jeder ändernde meldet danach
//! `session-folders://changed`.
use crate::error::CommandError;
use crate::session_folders::model::{FolderOrigin, SessionFolder};
use crate::sessions::registry::{SessionRegistry, emit_session_folders_changed};

#[tauri::command]
pub async fn session_folders(
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
) -> Result<Vec<SessionFolder>, CommandError> {
    registry.session_folders(&session_id)
}

#[tauri::command]
pub async fn session_folders_start(
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
) -> Result<Option<String>, CommandError> {
    registry.session_folders_start(&session_id)
}

#[tauri::command]
pub async fn session_folders_change(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
    add: Vec<String>,
    remove: Vec<String>,
) -> Result<Vec<SessionFolder>, CommandError> {
    let folders = registry.change_folders(&session_id, &add, &remove, FolderOrigin::User)?;
    emit_session_folders_changed(&app, &session_id);
    Ok(folders)
}
