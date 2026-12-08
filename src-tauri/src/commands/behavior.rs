use crate::behavior::{BehaviorOverrides, SessionBehavior, SessionSystemPrompt};
use crate::error::CommandError;
use crate::guide::prompt::PromptPart;
use crate::sessions::registry::SessionRegistry;

// Die Commands sind `async`, damit die Datenbank nicht auf dem Haupt-Thread liest (ADR 092).

/// Setzt die Regeln des Vorhabens; leere Überschreibungen erben alles.
#[tauri::command]
pub async fn project_set_behavior(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
    overrides: BehaviorOverrides,
) -> Result<(), CommandError> {
    registry.project_set_behavior(&app, &project_id, &overrides)
}

/// Setzt die Regeln der Session; der Agent erfährt eine Änderung mit der nächsten Nachricht.
#[tauri::command]
pub async fn session_set_behavior(
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
    overrides: BehaviorOverrides,
) -> Result<(), CommandError> {
    registry.session_set_behavior(&session_id, &overrides)
}

#[tauri::command]
pub async fn session_behavior(
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
) -> Result<SessionBehavior, CommandError> {
    registry.session_behavior(&session_id)
}

/// Der Systemprompt beim letzten Start des Agenten; `None`, wenn er noch nie lief.
#[tauri::command]
pub async fn session_system_prompt(
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
) -> Result<Option<SessionSystemPrompt>, CommandError> {
    registry.session_system_prompt(&session_id)
}

/// Die Teile einer neuen Session mit den globalen Regeln; `LocalOnly`.
#[tauri::command]
pub async fn system_prompt_preview(
    registry: tauri::State<'_, SessionRegistry>,
) -> Result<Vec<PromptPart>, CommandError> {
    Ok(registry.system_prompt_preview())
}
