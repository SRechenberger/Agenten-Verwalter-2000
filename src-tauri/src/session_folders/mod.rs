//! Zugewiesene Ordner einer Session (ADR 094): die Prüfung, die ohne Tauri auskommt, und die Typen. Die
//! Registry speichert und liest (`sessions/registry/folders.rs`), `changes` rechnet damit.
pub mod model;
pub mod store;

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::changes::attribution::{NORMALIZED_SEPARATOR, is_within, normalize_path};
use crate::filesystem::display_path;
use crate::worktrees::{SessionRepository, is_folder_character};

/// Zwischen Ordnername und Name des Worktrees: `<Repository>-wt-<Name>`.
const WORKTREE_INFIX: &str = "-wt-";

fn not_absolute(input: &str) -> String {
    format!("Abgelehnt: {input} ist kein absoluter Pfad ohne „..“.")
}

fn not_a_folder(input: &str) -> String {
    format!("Abgelehnt: {input} ist kein vorhandener Ordner.")
}

fn outside(input: &str) -> String {
    format!(
        "Abgelehnt: {input} liegt nicht im Vorhaben. Erlaubt sind seine Repositories, ihre Unterordner und ihre Worktrees <Repository>-wt-*."
    )
}

/// Für Nutzer, Werkzeug und Stationsstart: Form, Ort und vorhandener Ordner. Gibt den kanonischen Pfad in
/// der Form von `display_path` zurück; ein Link aus dem Vorhaben heraus fällt durch.
pub fn check(path: &str, repositories: &[SessionRepository]) -> Result<PathBuf, String> {
    let planned = check_planned(path, repositories)?;
    if !planned.is_dir() {
        return Err(not_a_folder(path));
    }
    let canonical = fs::canonicalize(&planned).map_err(|_| not_a_folder(path))?;
    let canonical = display_path(&canonical.to_string_lossy());
    if !is_allowed(&canonical, &roots(repositories, true)) {
        return Err(outside(path));
    }
    Ok(PathBuf::from(canonical))
}

/// Für `implementation_create`, `implementation_edit` und `implementation_set_phases`: nur Form und Ort,
/// ohne das Dateisystem zu fragen. Der Ort gilt in der eingetragenen oder in der kanonischen Form eines
/// Repositorys: Ein Repository unter einem Link oder Kurznamen (`RUNNER~1`) nimmt auch den kanonischen
/// Pfad an, den `check` zurückgibt.
pub fn check_planned(path: &str, repositories: &[SessionRepository]) -> Result<PathBuf, String> {
    let planned = PathBuf::from(path);
    let has_parent_part = planned
        .components()
        .any(|part: Component<'_>| matches!(part, Component::ParentDir));
    if !planned.is_absolute() || has_parent_part {
        return Err(not_absolute(path));
    }
    if !is_allowed(path, &roots(repositories, false))
        && !is_allowed(path, &roots(repositories, true))
    {
        return Err(outside(path));
    }
    Ok(planned)
}

/// Ein Repository der Session als Vergleichsschlüssel: es selbst und der Ordner, in dem seine Worktrees liegen.
struct Root {
    repository: String,
    parent: String,
    /// `<Ordnername>-wt-` in ASCII-Kleinbuchstaben.
    prefix: String,
}

/// Die Wurzeln der Session; mit `canonical` über `fs::canonicalize`, soweit der Pfad sich auflösen lässt.
fn roots(repositories: &[SessionRepository], canonical: bool) -> Vec<Root> {
    repositories
        .iter()
        .filter_map(|repository: &SessionRepository| {
            let path = if canonical {
                fs::canonicalize(&repository.repository_path)
                    .unwrap_or_else(|_| repository.repository_path.clone())
            } else {
                repository.repository_path.clone()
            };
            let path = display_path(&path.to_string_lossy());
            let path = Path::new(&path);
            let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
            Some(Root {
                repository: normalize_path(&path.to_string_lossy()),
                parent: normalize_path(&path.parent()?.to_string_lossy()),
                prefix: format!("{name}{WORKTREE_INFIX}"),
            })
        })
        .collect()
}

/// `path` ist gleich oder unter einem Repository oder unter einem seiner Worktrees.
fn is_allowed(path: &str, roots: &[Root]) -> bool {
    let key = normalize_path(path);
    roots
        .iter()
        .any(|root: &Root| is_within(&key, &root.repository) || is_in_worktree(&key, root))
}

/// Unter `<Elternordner>/<Ordnername>-wt-<Name>`, `<Name>` nicht leer und aus Ordnerzeichen.
fn is_in_worktree(key: &str, root: &Root) -> bool {
    let Some(rest) = key.strip_prefix(&root.parent) else {
        return false;
    };
    let Some(rest) = rest.strip_prefix(NORMALIZED_SEPARATOR) else {
        return false;
    };
    let folder = rest.split(NORMALIZED_SEPARATOR).next().unwrap_or_default();
    let lower = folder.to_ascii_lowercase();
    lower
        .strip_prefix(&root.prefix)
        .is_some_and(|name: &str| !name.is_empty() && name.chars().all(is_folder_character))
}

#[cfg(test)]
mod store_tests;
#[cfg(test)]
mod tests;
