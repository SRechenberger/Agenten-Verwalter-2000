//! Arbeitsordner der Sessions: die Sicherheitsgrenze, in der ein Agent arbeitet.
//!
//! Der Arbeitsordner einer Session ändert sich nie: Claude legt den Verlauf unter dem
//! Arbeitsordner ab, und `--resume` fände ihn nach einem Wechsel nicht mehr.
use std::fs;
use std::path::{Path, PathBuf};

use tauri::Manager;

use crate::error::CommandError;

pub const DATA_DIR_NAME: &str = ".verwalter";
pub const WORKSPACES_DIR: &str = "workspaces";
const SHORT_ID_CHARS: usize = 8;

pub fn home_dir(app: &tauri::AppHandle) -> Result<PathBuf, CommandError> {
    app.path()
        .home_dir()
        .map_err(|error| CommandError::Io(error.to_string()))
}

/// `<Benutzerordner>\.verwalter` — hier liegen Datenbank und Session-Arbeitsordner. Legt nichts an.
pub fn data_dir(app: &tauri::AppHandle) -> Result<PathBuf, CommandError> {
    Ok(home_dir(app)?.join(DATA_DIR_NAME))
}

/// Legt den Arbeitsordner einer neuen Session an: `workspaces\<erste 8 Zeichen der ID>`, und
/// wenn den schon eine andere Session belegt, `workspaces\<volle ID>`.
pub fn new_session_workspace(
    app: &tauri::AppHandle,
    session_id: &str,
) -> Result<PathBuf, CommandError> {
    new_workspace_in(&data_dir(app)?, session_id)
}

/// Wie `new_session_workspace` unter dem Datenordner `data_dir`.
pub fn new_workspace_in(data_dir: &Path, session_id: &str) -> Result<PathBuf, CommandError> {
    let root = data_dir.join(WORKSPACES_DIR);
    let short_id: String = session_id.chars().take(SHORT_ID_CHARS).collect();
    let mut workspace = root.join(short_id);
    if workspace.exists() {
        workspace = root.join(session_id);
    }
    fs::create_dir_all(&workspace)?;
    Ok(workspace)
}

/// Der gespeicherte Arbeitsordner einer Session, bei Bedarf wieder angelegt.
pub fn stored_session_workspace(
    app: &tauri::AppHandle,
    session_id: &str,
    workspace_dir: Option<&str>,
) -> Result<PathBuf, CommandError> {
    let Some(dir) = workspace_dir else {
        return legacy_session_workspace(app, session_id);
    };
    let workspace = PathBuf::from(dir);
    fs::create_dir_all(&workspace)?;
    Ok(workspace)
}

/// Ordner der Sessions von vor Meilenstein 3: `workspaces\<volle ID>`, bei Bedarf angelegt.
fn legacy_session_workspace(
    app: &tauri::AppHandle,
    session_id: &str,
) -> Result<PathBuf, CommandError> {
    let workspace = data_dir(app)?.join(WORKSPACES_DIR).join(session_id);
    fs::create_dir_all(&workspace)?;
    Ok(workspace)
}
