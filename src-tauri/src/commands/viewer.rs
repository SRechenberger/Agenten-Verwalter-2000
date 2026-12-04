use std::path::PathBuf;

use tauri::Manager;
use tauri_plugin_opener::OpenerExt;

use crate::artifacts::{
    self,
    server::{ArtifactServer, SERVER_MISSING},
};
use crate::error::CommandError;
use crate::sessions::registry::SessionRegistry;
use crate::viewer::{self, handles::ViewHandles};

/// Die Adresse der Betrachter-Seite einer Datei im Vorhaben oder im Scratchpad der Session
/// (ADR 091); ohne `?view=1` liefert der Server darunter die Datei selbst. Der Handle hält den
/// kanonischen Pfad: Die Grenze gilt hier beim Ausgeben, der Server prüft nur, dass dort noch
/// dieselbe Datei liegt. `async`, damit Git- und Dateizugriffe nicht auf dem Haupt-Thread laufen.
#[tauri::command]
pub async fn file_view_url(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    handles: tauri::State<'_, ViewHandles>,
    session_id: String,
    path: String,
) -> Result<String, CommandError> {
    let server = app
        .try_state::<ArtifactServer>()
        .ok_or_else(|| CommandError::Io(SERVER_MISSING.to_owned()))?;
    let real: PathBuf = viewer::resolve_for_session(&registry, &session_id, &path)?;
    let Some(name) = real.file_name() else {
        return Err(CommandError::FileNotFound(path));
    };
    let name: String = name.to_string_lossy().into_owned();
    Ok(server.file_url(&handles.issue(real), &name))
}

/// Öffnet eine Datei der Session mit dem Standardprogramm. Grenze wie bei `file_view_url`; danach
/// sperrt `artifacts::is_program_locked` am kanonischen Ziel, was ein Programm starten könnte. Geöffnet
/// wird der übergebene Pfad, nicht der kanonische: `\\?\` versteht nicht jedes Programm.
#[tauri::command]
pub async fn file_open_default(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
    path: String,
) -> Result<(), CommandError> {
    let real = viewer::resolve_for_session(&registry, &session_id, &path)?;
    if artifacts::is_program_locked(&real) {
        let name = real
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        return Err(CommandError::FileNotAllowed(format!(
            "{name} könnte ein Programm starten und wird nicht geöffnet; „Im Explorer zeigen“ findet es"
        )));
    }
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|error| CommandError::Io(error.to_string()))
}
