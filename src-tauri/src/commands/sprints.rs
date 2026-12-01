//! Sprints (ADR 084): anlegen samt Sprint-Master, auflisten, ändern, löschen, pausieren. Alle Klasse
//! `LocalOnly`.
use tauri::AppHandle;

use crate::error::CommandError;
use crate::sessions::registry::SessionRegistry;
use crate::sprints::model::{Sprint, SprintCreated, SprintInput, SprintPatch};

// `async`, damit die Datenbank und das Anlegen des Workspaces nicht auf dem Haupt-Thread laufen. Jede
// Änderung meldet danach die ganze Liste (`sprints://changed`).

#[tauri::command]
pub async fn sprint_list(
    registry: tauri::State<'_, SessionRegistry>,
) -> Result<Vec<Sprint>, CommandError> {
    registry.sprint_list()
}

#[tauri::command]
pub async fn sprint_create(
    app: AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    input: SprintInput,
) -> Result<SprintCreated, CommandError> {
    registry.sprint_create(&app, input)
}

#[tauri::command]
pub async fn sprint_update(
    app: AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    id: String,
    patch: SprintPatch,
) -> Result<Sprint, CommandError> {
    registry.sprint_update(&app, &id, patch)
}

/// Pausiert den Sprint oder setzt ihn fort (V8): keine neue Sprint-Station, seine Vorhaben gelten als
/// pausiert; ihre eigene Priorität bleibt.
#[tauri::command]
pub async fn sprint_set_paused(
    app: AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    id: String,
    paused: bool,
) -> Result<Sprint, CommandError> {
    registry.sprint_set_paused(&app, &id, paused)
}

#[tauri::command]
pub async fn sprint_delete(
    app: AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    id: String,
) -> Result<(), CommandError> {
    registry.sprint_delete(&app, &id)
}
