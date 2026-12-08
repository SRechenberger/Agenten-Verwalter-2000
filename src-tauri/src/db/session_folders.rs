//! Tabelle `session_folders`: die gespeicherten zugewiesenen Ordner einer Session (ADR 094).
use rusqlite::{Connection, params, params_from_iter};

use crate::error::CommandError;

/// Eine Zeile: Pfad, Herkunft als Text (`user`, `tool`, `plan`) und Zeitpunkt in ms.
#[derive(Debug, Clone, PartialEq)]
pub struct FolderRow {
    pub path: String,
    pub origin: String,
    pub added_at: f64,
}

/// Die Ordner einer Session, die ältesten zuerst.
pub fn load(connection: &Connection, session_id: &str) -> Result<Vec<FolderRow>, CommandError> {
    load_for(connection, &[session_id.to_owned()])
}

/// Die Ordner mehrerer Sessions, die ältesten zuerst; derselbe Pfad kann mehrfach vorkommen.
pub fn load_for(
    connection: &Connection,
    session_ids: &[String],
) -> Result<Vec<FolderRow>, CommandError> {
    if session_ids.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; session_ids.len()].join(", ");
    let mut statement = connection.prepare(&format!(
        "SELECT path, origin, added_at FROM session_folders WHERE session_id IN ({marks}) \
         ORDER BY added_at, path"
    ))?;
    let rows = statement
        .query_map(params_from_iter(session_ids), |row| {
            Ok(FolderRow {
                path: row.get(0)?,
                origin: row.get(1)?,
                added_at: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<FolderRow>>>()?;
    Ok(rows)
}

/// Fügt `add` hinzu (ein schon gespeicherter Pfad bleibt mit seiner Herkunft) und entfernt `remove`, alles
/// in einer Transaktion.
pub fn apply(
    connection: &mut Connection,
    session_id: &str,
    add: &[FolderRow],
    remove: &[String],
) -> Result<(), CommandError> {
    let transaction = connection.transaction()?;
    for path in remove {
        transaction.execute(
            "DELETE FROM session_folders WHERE session_id = ?1 AND path = ?2",
            params![session_id, path],
        )?;
    }
    for row in add {
        transaction.execute(
            "INSERT OR IGNORE INTO session_folders (session_id, path, origin, added_at) \
             VALUES (?1, ?2, ?3, ?4)",
            params![session_id, row.path, row.origin, row.added_at],
        )?;
    }
    transaction.commit()?;
    Ok(())
}
