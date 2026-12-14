use std::sync::Arc;

use crate::db::Database;
use crate::error::CommandError;
use crate::guide;
use tauri::Manager;

use crate::sessions::registry::{SessionRegistry, schedule_pass};
use crate::settings::{
    self,
    model::{Settings, SettingsChange, SettingsOverview},
};
use crate::skins;
use crate::usage::UsageService;

/// Ändert die Einstellung, was `worktrees::space` für Wartende und Warnkarten misst (ADR 093)?
fn changes_worktree_space(change: &SettingsChange) -> bool {
    matches!(
        change,
        SettingsChange::WorktreeMinNeedGb { .. }
            | SettingsChange::WorktreeWarnBelowGb { .. }
            | SettingsChange::WorktreeCheckMinutes { .. }
    )
}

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
    let changes_worktree_space = changes_worktree_space(&change);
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
    // Mindestbedarf, Warngrenze und Prüftakt wirken sofort: Wartende Stationen prüfen neu, und der Platz wird
    // gleich gemessen statt erst im nächsten Takt.
    if changes_worktree_space {
        schedule_pass(&app);
        app.state::<SessionRegistry>().check_disks_now(&app);
    }
    // Das Kontingent gehört zum Abo der Betriebsart; der Stand der alten gilt nicht weiter.
    if changes_operating_mode {
        usage.restart(&app);
    }
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_three_worktree_space_settings_trigger_an_immediate_check() {
        assert!(changes_worktree_space(&SettingsChange::WorktreeMinNeedGb {
            value: 5
        }));
        assert!(changes_worktree_space(
            &SettingsChange::WorktreeWarnBelowGb { value: 5 }
        ));
        assert!(changes_worktree_space(
            &SettingsChange::WorktreeCheckMinutes { value: 5 }
        ));
        assert!(!changes_worktree_space(&SettingsChange::MaxAgents {
            value: Some(3)
        }));
    }
}
