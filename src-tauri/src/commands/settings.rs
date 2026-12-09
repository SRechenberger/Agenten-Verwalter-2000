use std::sync::Arc;

use crate::db::Database;
use crate::error::CommandError;
use crate::guide;
use crate::sessions::registry::schedule_pass;
use crate::settings::{
    self,
    model::{Settings, SettingsChange, SettingsOverview},
};
use crate::skins;
use crate::usage::UsageService;

// `async`, damit Datenbank und Skill-Ordner nicht auf dem Haupt-Thread gelesen werden.

#[tauri::command]
pub async fn settings_load(
    app: tauri::AppHandle,
    database: tauri::State<'_, Arc<Database>>,
) -> Result<SettingsOverview, CommandError> {
    settings::overview(&app, &database)
}

#[tauri::command]
pub async fn settings_update(
    app: tauri::AppHandle,
    database: tauri::State<'_, Arc<Database>>,
    usage: tauri::State<'_, UsageService>,
    change: SettingsChange,
) -> Result<Settings, CommandError> {
    let changes_operating_mode = matches!(change, SettingsChange::OperatingMode { .. });
    let changes_skin_style = matches!(change, SettingsChange::SkinStyle { .. });
    // Die Betriebsart zählt mit: Der Halt bei knappem Kontingent gilt nur in Claude.
    let changes_limit = matches!(
        change,
        SettingsChange::MaxAgents { .. }
            | SettingsChange::MaxAgentsClaude { .. }
            | SettingsChange::MaxAgentsCodex { .. }
            | SettingsChange::QuotaHoldPercent { .. }
            | SettingsChange::MasterQueue { .. }
            | SettingsChange::OperatingMode { .. }
    );
    let updated = settings::update(&database, change)?;
    // Neue Prozesse bekommen die geänderte Ergänzung im Kern der Anleitung (ADR 092).
    guide::set_addenda(updated.guide_addenda.clone());
    // Das Fenster-Symbol folgt dem gewählten Theme (ADR 086).
    if changes_skin_style {
        skins::icon::apply_with(&app, &database);
    }
    // Eine höhere Grenze oder ein aufgehobener Halt lässt sofort nachrücken, eine niedrigere Grenze
    // beendet nichts (ADR 068).
    if changes_limit {
        schedule_pass(&app);
    }
    // Das Kontingent gehört zum Abo der Betriebsart; der Stand der alten gilt nicht weiter.
    if changes_operating_mode {
        usage.restart(&app);
    }
    Ok(updated)
}
