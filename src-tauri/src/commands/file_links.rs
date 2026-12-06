use std::path::PathBuf;

use tauri_plugin_opener::OpenerExt;

use crate::artifacts;
use crate::changes::ChangesInput;
use crate::changes::model::ChangesReach;
use crate::changes::sources;
use crate::error::CommandError;
use crate::file_links::{self, FileLinkTarget, LinkRoots};
use crate::sessions::registry::SessionRegistry;
use crate::viewer;

/// Sagt, wohin ein Dateilink aus dem Chat führt (ADR 090, 091): in „Dateien“, ins Standardprogramm, zur
/// Suche nach dem Namen, zu einer Session-Datei oder zu einem Artefakt. Gesucht wird in den Wurzeln des
/// Vorhabens und in den beiden Scratchpads der Session. Öffnet und schreibt selbst nichts.
#[tauri::command]
pub async fn file_link_resolve(
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
    path: String,
) -> Result<FileLinkTarget, CommandError> {
    let input = registry.changes_input(&session_id, ChangesReach::Project)?;
    let entries: Vec<(String, PathBuf)> = sources::sources(&input)
        .into_iter()
        .map(|source: sources::Source| (source.key, source.dir))
        .collect();
    file_links::target(
        &path,
        &link_roots(&registry, &session_id, &input)?,
        &entries,
        Some(&artifacts::dir(&input.workspace)),
    )
}

/// Die Wurzeln eines Dateilinks der Session: die aus ADR 023 und die beiden Scratchpads der Session,
/// auch als Basen für relative Pfade. `file_link_resolve` und `file_link_open` holen sie hierüber, damit
/// ein Ziel, das die Auflösung meldet, sich auch öffnen lässt.
fn link_roots(
    registry: &SessionRegistry,
    session_id: &str,
    input: &ChangesInput,
) -> Result<LinkRoots, CommandError> {
    let mut roots = file_links::roots(input);
    let scratchpads = viewer::scratchpad_roots(registry, session_id)?;
    roots.relative_bases.extend(scratchpads.iter().cloned());
    roots.allowed.extend(scratchpads);
    Ok(roots)
}

/// Öffnet einen Dateiverweis aus dem Chat mit dem Standardprogramm (ADR 023). Der Pfad kommt aus
/// einer Agenten-Antwort: Endung und Sicherheitsgrenze prüft `file_links::resolve`, bevor irgendetwas
/// geöffnet wird. `async`, damit Git- und Dateizugriffe nicht auf dem Haupt-Thread laufen.
#[tauri::command]
pub async fn file_link_open(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
    path: String,
) -> Result<(), CommandError> {
    let input = registry.changes_input(&session_id, ChangesReach::Project)?;
    let target = file_links::resolve(&path, &link_roots(&registry, &session_id, &input)?)?;
    app.opener()
        .open_path(target.to_string_lossy(), None::<&str>)
        .map_err(|error| CommandError::Io(error.to_string()))
}
