//! Arbeitsordner der Sessions: die Sicherheitsgrenze, in der ein Agent arbeitet.
//!
//! Der Arbeitsordner einer Session ändert sich nie: Claude legt den Verlauf unter dem
//! Arbeitsordner ab, und `--resume` fände ihn nach einem Wechsel nicht mehr.
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use tauri::Manager;

use crate::error::CommandError;

pub const DATA_DIR_NAME: &str = ".verwalter";
/// Legt den Datenordner an eine andere Stelle, nur für Tests und Nachweise (ADR 004). Gilt nur absolut.
pub const DATA_DIR_VARIABLE: &str = "VERWALTER_DATA_DIR";
pub const WORKSPACES_DIR: &str = "workspaces";
const SHORT_ID_CHARS: usize = 8;

pub fn home_dir(app: &tauri::AppHandle) -> Result<PathBuf, CommandError> {
    app.path()
        .home_dir()
        .map_err(|error| CommandError::Io(error.to_string()))
}

/// `<Benutzerordner>\.verwalter` oder der Ordner aus `VERWALTER_DATA_DIR` — hier liegen Datenbank
/// und Session-Arbeitsordner. Legt nichts an.
pub fn data_dir(app: &tauri::AppHandle) -> Result<PathBuf, CommandError> {
    Ok(data_dir_under(&home_dir(app)?))
}

/// Der Datenordner zum Benutzerordner `home`; liest `VERWALTER_DATA_DIR`. Jede Stelle, die den
/// Datenordner braucht, geht hierüber.
pub fn data_dir_under(home: &Path) -> PathBuf {
    data_dir_from(std::env::var_os(DATA_DIR_VARIABLE), home)
}

/// Reiner Kern von `data_dir_under`: Ein absoluter, nicht leerer Wert gilt, ein leerer oder relativer
/// wird mit einer Warnung ignoriert, sonst `home/.verwalter`.
pub fn data_dir_from(explicit: Option<OsString>, home: &Path) -> PathBuf {
    if let Some(value) = explicit {
        let path = PathBuf::from(&value);
        if !value.is_empty() && path.is_absolute() {
            return path;
        }
        eprintln!(
            "{DATA_DIR_VARIABLE} wird ignoriert: Es gilt nur ein absoluter Pfad ({}).",
            path.display()
        );
    }
    home.join(DATA_DIR_NAME)
}

/// Legt den Arbeitsordner einer neuen Session an: `workspaces\<erste 8 Zeichen der ID>`, und
/// wenn den schon eine andere Session belegt, `workspaces\<volle ID>`.
pub fn new_session_workspace(
    app: &tauri::AppHandle,
    session_id: &str,
) -> Result<PathBuf, CommandError> {
    new_workspace_in(&data_dir(app)?, session_id)
}

/// Wie `new_session_workspace` unter dem Datenordner `data_dir`.
pub fn new_workspace_in(data_dir: &Path, session_id: &str) -> Result<PathBuf, CommandError> {
    let root = data_dir.join(WORKSPACES_DIR);
    let short_id: String = session_id.chars().take(SHORT_ID_CHARS).collect();
    let mut workspace = root.join(short_id);
    if workspace.exists() {
        workspace = root.join(session_id);
    }
    fs::create_dir_all(&workspace)?;
    Ok(workspace)
}

/// Der gespeicherte Arbeitsordner einer Session, bei Bedarf wieder angelegt.
pub fn stored_session_workspace(
    app: &tauri::AppHandle,
    session_id: &str,
    workspace_dir: Option<&str>,
) -> Result<PathBuf, CommandError> {
    let Some(dir) = workspace_dir else {
        return legacy_session_workspace(app, session_id);
    };
    let workspace = PathBuf::from(dir);
    fs::create_dir_all(&workspace)?;
    Ok(workspace)
}

/// Ordner der Sessions von vor Meilenstein 3: `workspaces\<volle ID>`, bei Bedarf angelegt.
fn legacy_session_workspace(
    app: &tauri::AppHandle,
    session_id: &str,
) -> Result<PathBuf, CommandError> {
    let workspace = data_dir(app)?.join(WORKSPACES_DIR).join(session_id);
    fs::create_dir_all(&workspace)?;
    Ok(workspace)
}

#[cfg(test)]
mod tests {
    use super::{DATA_DIR_NAME, data_dir_from};
    use std::ffi::OsString;
    use std::path::Path;

    #[test]
    fn without_the_variable_the_data_dir_is_dot_verwalter_in_the_home_folder() {
        let home = Path::new("home").join("a");
        assert_eq!(data_dir_from(None, &home), home.join(DATA_DIR_NAME));
    }

    #[test]
    fn an_absolute_variable_value_replaces_the_data_dir() {
        let target = std::env::temp_dir().join("verwalter-daten");
        let home = Path::new("home").join("a");
        assert_eq!(data_dir_from(Some(OsString::from(&target)), &home), target);
    }

    #[test]
    fn an_empty_or_relative_variable_value_is_ignored() {
        let home = Path::new("home").join("a");
        for value in ["", "relativ", "relativ/daten"] {
            assert_eq!(
                data_dir_from(Some(OsString::from(value)), &home),
                home.join(DATA_DIR_NAME),
                "{value:?}"
            );
        }
    }
}
