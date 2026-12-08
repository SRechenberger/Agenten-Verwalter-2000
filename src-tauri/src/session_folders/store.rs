//! Lesen und Ändern der zugewiesenen Ordner einer Session (ADR 094): die gespeicherten aus `session_folders`,
//! die abgeleiteten (E10) aus den Zeilen der Worktrees. Die Registry ruft es auf, die Tests ohne sie.
use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::Connection;

use super::check;
use super::model::{FolderOrigin, SessionFolder};
use crate::changes::attribution::normalize_path;
use crate::db::implementations::{self as implementation_rows, SessionStationWorktree};
use crate::db::session_folders::{self as folder_rows, FolderRow};
use crate::db::worktrees::{self as worktree_rows, WorktreeRow};
use crate::db::{Database, enum_from_text, enum_to_text};
use crate::error::CommandError;
use crate::filesystem::{canonical_path, display_path};
use crate::worktrees::{self, DiscoveredWorktree, SessionRepository};

/// Die Ordner der Session: erst die gespeicherten nach `added_at`, dann die abgeleiteten nach Pfad. Ein
/// abgeleiteter Pfad, der auch gespeichert ist, steht nur einmal, als gespeicherter.
pub fn list(
    database: &Database,
    session_id: &str,
    project_id: Option<&str>,
) -> Result<Vec<SessionFolder>, CommandError> {
    let stored = database.with(|connection| folder_rows::load(connection, session_id))?;
    let derived = derived(database, session_id, project_id)?;
    let mut folders = stored_folders(&stored)?;
    let known: HashSet<String> = folders
        .iter()
        .map(|folder: &SessionFolder| normalize_path(&folder.path))
        .collect();
    folders.extend(
        derived
            .into_iter()
            .filter(|folder: &SessionFolder| !known.contains(&normalize_path(&folder.path))),
    );
    Ok(folders)
}

/// Fügt `add` hinzu und entfernt `remove`, beides oder nichts: Scheitert ein Eintrag, ändert sich nichts, und
/// der Fehler nennt den ersten. Gibt die Ordner danach zurück.
pub fn change(
    database: &Database,
    session_id: &str,
    project_id: Option<&str>,
    repositories: &[SessionRepository],
    changes: &Change<'_>,
) -> Result<Vec<SessionFolder>, CommandError> {
    if !changes.origin.is_stored() {
        return Err(CommandError::Internal(format!(
            "Ordner mit der Herkunft {:?} lassen sich nicht speichern",
            changes.origin
        )));
    }
    let stored = database.with(|connection| folder_rows::load(connection, session_id))?;
    let mut known: HashSet<String> = stored
        .iter()
        .map(|row: &FolderRow| normalize_path(&row.path))
        .collect();
    let mut added: Vec<FolderRow> = Vec::new();
    for input in changes.add {
        let checked = check(input, repositories).map_err(CommandError::Io)?;
        let path = display_path(&checked.to_string_lossy());
        if known.insert(normalize_path(&path)) {
            added.push(FolderRow {
                path,
                origin: enum_to_text(&changes.origin)?,
                added_at: changes.now,
            });
        }
    }
    let mut removed: Vec<String> = Vec::new();
    let derived = if changes.remove.is_empty() {
        Vec::new()
    } else {
        derived(database, session_id, project_id)?
    };
    for input in changes.remove {
        let key = normalize_path(input);
        if let Some(row) = stored
            .iter()
            .find(|row: &&FolderRow| normalize_path(&row.path) == key)
        {
            removed.push(row.path.clone());
        } else if derived
            .iter()
            .any(|folder: &SessionFolder| normalize_path(&folder.path) == key)
        {
            return Err(CommandError::Io(format!(
                "Abgelehnt: {input} ist ein Worktree dieser Session und gehört automatisch dazu."
            )));
        } else {
            return Err(CommandError::Io(format!(
                "Abgelehnt: {input} ist kein zugewiesener Ordner dieser Session."
            )));
        }
    }
    if !added.is_empty() || !removed.is_empty() {
        database.with(|connection| folder_rows::apply(connection, session_id, &added, &removed))?;
    }
    list(database, session_id, project_id)
}

/// Was `change` tut: hinzufügen und entfernen, mit Herkunft und Zeitpunkt der neuen Einträge.
pub struct Change<'a> {
    pub add: &'a [String],
    pub remove: &'a [String],
    pub origin: FolderOrigin,
    /// ms seit 1970.
    pub now: f64,
}

/// Die Ordner einer Reichweite: die Vereinigung der gespeicherten und abgeleiteten Pfade aller `sessions`
/// (`(ID, Vorhaben)`), ohne Doppelte nach `normalize_path`.
pub fn scope_paths(
    database: &Database,
    sessions: &[(String, Option<String>)],
) -> Result<Vec<String>, CommandError> {
    let ids: Vec<String> = sessions
        .iter()
        .map(|(id, _): &(String, Option<String>)| id.clone())
        .collect();
    let mut paths: Vec<String> = database
        .with(|connection| folder_rows::load_for(connection, &ids))?
        .into_iter()
        .map(|row: FolderRow| row.path)
        .collect();
    for (id, project_id) in sessions {
        // Gespeicherte Ordner sind kanonisch (`check`), abgeleitete werden es hier, damit `changes` sie mit dem
        // kanonischen Pfad eines Eintrags vergleichen kann.
        paths.extend(
            derived(database, id, project_id.as_deref())?
                .into_iter()
                .map(|folder: SessionFolder| {
                    canonical_path(Path::new(&folder.path))
                        .to_string_lossy()
                        .into_owned()
                }),
        );
    }
    let mut seen: HashSet<String> = HashSet::new();
    paths.retain(|path: &String| seen.insert(normalize_path(path)));
    Ok(paths)
}

fn stored_folders(rows: &[FolderRow]) -> Result<Vec<SessionFolder>, CommandError> {
    rows.iter()
        .map(|row: &FolderRow| {
            Ok(SessionFolder {
                path: row.path.clone(),
                origin: enum_from_text(&row.origin)?,
            })
        })
        .collect()
}

/// E10: die Worktrees einer Session als Ordner, nach Pfad. Eine Station hat ihren eigenen (gleich ob `write` oder
/// `read`), eine Nicht-Station jeden aktiven Worktree ihres Vorhabens; freigegebene zählen nicht. Ohne Vorhaben,
/// etwa im Sprint, gibt es keine.
fn derived(
    database: &Database,
    session_id: &str,
    project_id: Option<&str>,
) -> Result<Vec<SessionFolder>, CommandError> {
    let Some(project_id) = project_id else {
        return Ok(Vec::new());
    };
    let (station, rows) = database.with(|connection| {
        let station = implementation_rows::station_worktree_of_session(connection, session_id)?;
        let rows = match station {
            Some(_) => Vec::new(),
            None => worktree_rows::active_of_project(connection, project_id)?,
        };
        Ok((station, rows))
    })?;
    let mut folders: Vec<SessionFolder> = match station {
        Some(SessionStationWorktree { path, .. }) => path
            .into_iter()
            .map(|path: String| SessionFolder {
                path: display_path(&path),
                origin: FolderOrigin::StationWorktree,
            })
            .collect(),
        None => rows
            .into_iter()
            .map(|row: WorktreeRow| SessionFolder {
                path: display_path(&row.path),
                origin: FolderOrigin::ProjectWorktree,
            })
            .collect(),
    };
    folders.sort_by(|first: &SessionFolder, second: &SessionFolder| first.path.cmp(&second.path));
    Ok(folders)
}

/// Der Branch, von dem jeder aktive Worktree abgezweigt wurde, je Ordner
/// (`worktrees.base`, O1); Zeilen ohne `base` fehlen. Der Ordner steht roh da: `worktrees::same_dir` ordnet
/// ihn zu, auch über Kurzname oder Link, und dafür muss das Dateisystem ihn noch auflösen können.
pub fn worktree_bases(connection: &Connection) -> Result<Vec<(String, String)>, CommandError> {
    Ok(worktree_rows::all_active(connection)?
        .into_iter()
        .filter_map(|row: worktree_rows::WorktreeRow| {
            let base = row.base?;
            Some((row.path, base))
        })
        .collect())
}

/// Die Arbeitsbäume, in denen ein zugewiesener Ordner liegt und die `known` noch nicht nennt: Sie kommen
/// über denselben Weg in die Changes wie die, die die geschriebenen Dateien verraten (E1).
pub fn folder_worktrees(
    repositories: &[SessionRepository],
    folders: &[String],
    known: &[DiscoveredWorktree],
) -> Vec<DiscoveredWorktree> {
    // Eine Datei im Ordner genügt `discover`, um aufzusteigen.
    let probes: HashMap<String, f64> = folders
        .iter()
        .map(|folder: &String| {
            (
                Path::new(folder).join("-").to_string_lossy().into_owned(),
                0.0,
            )
        })
        .collect();
    worktrees::discover(repositories, &probes)
        .into_iter()
        .filter(|found: &DiscoveredWorktree| {
            // Kanonisch, damit ein Worktree nicht doppelt zählt, nur weil er einmal über einen Link geschrieben ist.
            let key = worktrees::normalized_dir(&canonical_path(&found.path));
            !known.iter().any(|other: &DiscoveredWorktree| {
                worktrees::normalized_dir(&canonical_path(&other.path)) == key
            })
        })
        .collect()
}
