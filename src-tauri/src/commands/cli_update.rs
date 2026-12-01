use crate::cli_update::CliUpdateService;
use crate::cli_update::model::CliVersionStatus;
use crate::error::CommandError;

// `async`, damit das Warten auf die Kommandozeile nicht den Haupt-Thread blockiert.

/// Liest installierte und jüngste Version neu und wartet dafür bis zu 15 s.
#[tauri::command]
pub async fn cli_update_load(
    service: tauri::State<'_, CliUpdateService>,
) -> Result<CliVersionStatus, CommandError> {
    Ok(service.load())
}

/// Startet `claude update`; Start und Ende melden `cli-update://changed`.
#[tauri::command]
pub async fn cli_update_run(
    app: tauri::AppHandle,
    service: tauri::State<'_, CliUpdateService>,
) -> Result<(), CommandError> {
    service.update(&app);
    Ok(())
}
