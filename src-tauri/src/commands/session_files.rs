use std::path::PathBuf;

use crate::artifacts;
use crate::changes::model::ChangesReach;
use crate::changes::sources;
use crate::error::CommandError;
use crate::file_links;
use crate::files::model::FileContent;
use crate::git;
use crate::session_listing::{self, Scope, model::SessionFilesListing};
use crate::sessions::registry::SessionRegistry;
use crate::viewer;

// Die Commands sind `async`, damit Git und das Dateisystem nicht auf dem Haupt-Thread laufen (ADR 091,
// Nachtrag Stufe 2). `session_id` ist beim Lesen und Öffnen die Session, der die Datei gehört: die
// Gruppe der Liste, der Besitzer des Links. Die Grenze gilt für sie, nicht für die anfragende Session.

/// Die Session-Dateien aller Sessions des Zuhauses der Session, die anfragende zuerst.
#[tauri::command]
pub async fn session_files_list(
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
) -> Result<SessionFilesListing, CommandError> {
    let input = registry.changes_input(&session_id, ChangesReach::Project)?;
    let members = registry.listing_members(&session_id)?;
    let entries: Vec<PathBuf> = sources::sources(&input)
        .into_iter()
        .map(|source: sources::Source| source.dir)
        .collect();
    let allowed = file_links::roots(&input).allowed;
    Ok(session_listing::list(
        &session_id,
        members,
        &Scope {
            allowed: &allowed,
            entries: &entries,
            artifacts: &artifacts::dir(&input.workspace),
        },
    ))
}

/// Die Fassung einer Datei der Session (wie `files_read`): Text, Bild oder nur ihr Zustand.
#[tauri::command]
pub async fn session_file_read(
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
    path: String,
) -> Result<FileContent, CommandError> {
    session_listing::read(&registry, &session_id, &path)
}

/// Öffnet eine Datei der Session in VS Code, mit Zeile an dieser Stelle. Es gibt keine Sperre wie bei
/// `file_open_default` (`artifacts::is_program_locked`): VS Code zeigt die Datei nur an und führt sie
/// nicht aus. Die Grenze ist die von `viewer::allowed_roots` für die Besitzer-Session.
#[tauri::command]
pub async fn file_open_in_editor(
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
    path: String,
    line: Option<u32>,
) -> Result<(), CommandError> {
    let real = viewer::resolve_for_session(&registry, &session_id, &path)?;
    git::actions::open_file_in_vs_code(&real, line)
}
