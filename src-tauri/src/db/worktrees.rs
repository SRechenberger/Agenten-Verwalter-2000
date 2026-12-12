//! Tabelle `worktrees`: die Worktrees der Vorhaben (ADR 093). Die Zeile bleibt nach dem Freigeben
//! (`released_at`), denn die Größe freigegebener Worktrees fließt in den Bedarf des nächsten ein.
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::error::CommandError;

#[derive(Debug, Clone, PartialEq)]
pub struct WorktreeRow {
    pub id: i64,
    pub project_id: String,
    pub repository_path: String,
    pub path: String,
    pub branch: String,
    pub base: Option<String>,
    /// `tool`, `plan`, `user` oder `adopted` (`WorktreeOrigin`).
    pub origin: String,
    pub created_by: Option<String>,
    pub created_at: f64,
    pub released_at: Option<f64>,
    pub release_requested_at: Option<f64>,
    pub release_requested_by: Option<String>,
    pub release_reason: Option<String>,
    pub size_bytes: Option<i64>,
    pub measured_at: Option<f64>,
}

/// Was beim Anlegen einer Zeile feststeht.
#[derive(Debug, Clone)]
pub struct NewWorktree<'a> {
    pub project_id: &'a str,
    pub repository_path: &'a str,
    pub path: &'a str,
    pub branch: &'a str,
    pub base: Option<&'a str>,
    pub origin: &'a str,
    pub created_by: Option<&'a str>,
    pub created_at: f64,
}

const COLUMNS: &str = "id, project_id, repository_path, path, branch, base, origin, created_by, \
    created_at, released_at, release_requested_at, release_requested_by, release_reason, \
    size_bytes, measured_at";

fn read(row: &Row<'_>) -> rusqlite::Result<WorktreeRow> {
    Ok(WorktreeRow {
        id: row.get(0)?,
        project_id: row.get(1)?,
        repository_path: row.get(2)?,
        path: row.get(3)?,
        branch: row.get(4)?,
        base: row.get(5)?,
        origin: row.get(6)?,
        created_by: row.get(7)?,
        created_at: row.get(8)?,
        released_at: row.get(9)?,
        release_requested_at: row.get(10)?,
        release_requested_by: row.get(11)?,
        release_reason: row.get(12)?,
        size_bytes: row.get(13)?,
        measured_at: row.get(14)?,
    })
}

/// Legt die Zeile an und gibt ihre ID zurück. Ein zweiter aktiver Worktree am selben Pfad scheitert
/// am Index.
pub fn insert(connection: &Connection, new: &NewWorktree<'_>) -> Result<i64, CommandError> {
    connection.execute(
        "INSERT INTO worktrees (project_id, repository_path, path, branch, base, origin, \
         created_by, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            new.project_id,
            new.repository_path,
            new.path,
            new.branch,
            new.base,
            new.origin,
            new.created_by,
            new.created_at
        ],
    )?;
    Ok(connection.last_insert_rowid())
}

pub fn get(connection: &Connection, id: i64) -> Result<Option<WorktreeRow>, CommandError> {
    let row = connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM worktrees WHERE id = ?1"),
            params![id],
            read,
        )
        .optional()?;
    Ok(row)
}

/// Die aktiven Worktrees des Vorhabens, die ältesten zuerst.
pub fn active_of_project(
    connection: &Connection,
    project_id: &str,
) -> Result<Vec<WorktreeRow>, CommandError> {
    let mut statement = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM worktrees WHERE project_id = ?1 AND released_at IS NULL \
         ORDER BY created_at, id"
    ))?;
    let rows: Vec<WorktreeRow> = statement
        .query_map(params![project_id], read)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// Der aktive Worktree an diesem Pfad, gleich welches Vorhaben ihn hält.
pub fn active_at_path(
    connection: &Connection,
    path: &str,
) -> Result<Option<WorktreeRow>, CommandError> {
    let row = connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM worktrees WHERE path = ?1 AND released_at IS NULL"),
            params![path],
            read,
        )
        .optional()?;
    Ok(row)
}

/// Alle aktiven Worktrees aller Vorhaben (für den Takt der Größen).
pub fn all_active(connection: &Connection) -> Result<Vec<WorktreeRow>, CommandError> {
    let mut statement = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM worktrees WHERE released_at IS NULL ORDER BY created_at, id"
    ))?;
    let rows: Vec<WorktreeRow> = statement
        .query_map([], read)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// Setzt `released_at`; `false`, wenn die Zeile schon freigegeben war oder fehlt. Die Anforderung
/// erledigt sich damit.
pub fn release(connection: &Connection, id: i64, at: f64) -> Result<bool, CommandError> {
    let changed = connection.execute(
        "UPDATE worktrees SET released_at = ?2, release_requested_at = NULL, \
         release_requested_by = NULL, release_reason = NULL \
         WHERE id = ?1 AND released_at IS NULL",
        params![id, at],
    )?;
    Ok(changed > 0)
}

/// Merkt die Bitte, den Worktree freizugeben; `by` ist die Session, die ihn bat, `None` beim
/// Archivieren.
pub fn set_release_request(
    connection: &Connection,
    id: i64,
    at: f64,
    by: Option<&str>,
    reason: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE worktrees SET release_requested_at = ?2, release_requested_by = ?3, \
         release_reason = ?4 WHERE id = ?1 AND released_at IS NULL",
        params![id, at, by, reason],
    )?;
    Ok(())
}

pub fn clear_release_request(connection: &Connection, id: i64) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE worktrees SET release_requested_at = NULL, release_requested_by = NULL, \
         release_reason = NULL WHERE id = ?1",
        params![id],
    )?;
    Ok(())
}

pub fn set_size(
    connection: &Connection,
    id: i64,
    size_bytes: i64,
    at: f64,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE worktrees SET size_bytes = ?2, measured_at = ?3 WHERE id = ?1",
        params![id, size_bytes, at],
    )?;
    Ok(())
}

/// Die zuletzt gemessenen Größen von Worktrees dieses Repositorys, freigegebene eingeschlossen,
/// die jüngste Messung zuerst.
pub fn recent_sizes(
    connection: &Connection,
    repository_path: &str,
    limit: usize,
) -> Result<Vec<i64>, CommandError> {
    let mut statement = connection.prepare(
        "SELECT size_bytes FROM worktrees WHERE repository_path = ?1 AND size_bytes IS NOT NULL \
         ORDER BY measured_at DESC, id DESC LIMIT ?2",
    )?;
    let sizes: Vec<i64> = statement
        .query_map(
            params![repository_path, i64::try_from(limit).unwrap_or(i64::MAX)],
            |row| row.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(sizes)
}

/// Die Station, die in diesem Worktree arbeitet: gestartet, weder gemeldet noch fertig, in einer
/// nicht abgebrochenen Umsetzung. `(Kennung im Plan, Stufe)` für `station_label`.
pub fn working_station(
    connection: &Connection,
    worktree_id: i64,
) -> Result<Option<(String, String)>, CommandError> {
    let station = connection
        .query_row(
            "SELECT s.plan_id, s.stage FROM implementation_stations s \
             JOIN implementation_phases p ON p.id = s.phase_id \
             JOIN implementations i ON i.id = p.implementation_id \
             WHERE s.worktree_id = ?1 AND s.started_at IS NOT NULL AND s.reported_at IS NULL \
             AND s.completed_at IS NULL AND s.discarded_at IS NULL AND s.released_at IS NULL \
             AND i.cancelled_at IS NULL LIMIT 1",
            params![worktree_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(station)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::migrations;

    /// Eine Datenbank im Stand vor Migration 052 mit einer Station, dann gewandert.
    fn migrated_from_before() -> Connection {
        let mut connection = Connection::open_in_memory().expect("Datenbank");
        connection
            .execute_batch("PRAGMA foreign_keys = ON")
            .expect("Fremdschlüssel");
        let before = migrations::first(usize::MAX)
            .position(|script| script == include_str!("migrations/052_worktrees.sql"))
            .expect("Migration 052 in der Liste");
        for script in migrations::first(before) {
            connection.execute_batch(script).expect("alte Migration");
        }
        connection
            .execute_batch(&format!("PRAGMA user_version = {before}"))
            .expect("Version");
        migrations::run(&mut connection).expect("wandert");
        connection
    }

    fn new<'a>(path: &'a str, branch: &'a str) -> NewWorktree<'a> {
        NewWorktree {
            project_id: "p",
            repository_path: "/r",
            path,
            branch,
            base: Some("dev"),
            origin: "tool",
            created_by: Some("s"),
            created_at: 1.0,
        }
    }

    #[test]
    fn migration_052_adds_the_table_and_the_station_columns_to_an_older_database() {
        let connection = migrated_from_before();
        let version: u32 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("Version");
        assert_eq!(version, migrations::LATEST);
        let columns: Vec<String> = connection
            .prepare("SELECT name FROM pragma_table_info('implementation_stations')")
            .expect("Spalten")
            .query_map([], |row| row.get(0))
            .expect("lesbar")
            .collect::<rusqlite::Result<_>>()
            .expect("Zeilen");
        assert!(columns.iter().any(|name| name == "worktree"));
        assert!(columns.iter().any(|name| name == "worktree_id"));
        let id = insert(&connection, &new("/r-wt-x", "x")).expect("einfügen");
        let row = get(&connection, id).expect("lesen").expect("Zeile");
        assert_eq!(row.base.as_deref(), Some("dev"));
        assert_eq!(row.released_at, None);
    }

    #[test]
    fn two_active_worktrees_cannot_share_a_path_but_a_released_one_does_not_count() {
        let connection = migrated_from_before();
        let first = insert(&connection, &new("/r-wt-x", "x")).expect("einfügen");
        assert!(insert(&connection, &new("/r-wt-x", "y")).is_err());
        assert!(release(&connection, first, 2.0).expect("freigeben"));
        assert!(!release(&connection, first, 3.0).expect("zweimal"));
        insert(&connection, &new("/r-wt-x", "y")).expect("Pfad wieder frei");
        let active = active_of_project(&connection, "p").expect("aktive");
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].branch, "y");
    }

    #[test]
    fn a_release_request_is_set_cleared_and_ended_by_the_release() {
        let connection = migrated_from_before();
        let id = insert(&connection, &new("/r-wt-x", "x")).expect("einfügen");
        set_release_request(&connection, id, 5.0, Some("s"), "fertig").expect("bitten");
        let row = get(&connection, id).expect("lesen").expect("Zeile");
        assert_eq!(row.release_requested_at, Some(5.0));
        assert_eq!(row.release_requested_by.as_deref(), Some("s"));
        clear_release_request(&connection, id).expect("zurücksetzen");
        let row = get(&connection, id).expect("lesen").expect("Zeile");
        assert_eq!(row.release_requested_at, None);
        set_release_request(&connection, id, 6.0, None, "archiviert").expect("bitten");
        release(&connection, id, 7.0).expect("freigeben");
        let row = get(&connection, id).expect("lesen").expect("Zeile");
        assert_eq!(row.release_requested_at, None);
        assert_eq!(row.released_at, Some(7.0));
    }

    #[test]
    fn the_last_five_sizes_of_a_repository_include_released_worktrees() {
        let connection = migrated_from_before();
        for index in 0..7_u32 {
            let path = format!("/r-wt-{index}");
            let id = insert(&connection, &new(&path, &path)).expect("einfügen");
            set_size(&connection, id, i64::from(index) * 10, f64::from(index)).expect("Größe");
            if index.is_multiple_of(2) {
                release(&connection, id, 100.0).expect("freigeben");
            }
        }
        let other = NewWorktree {
            repository_path: "/anderes",
            ..new("/anderes-wt-x", "x")
        };
        let other_id = insert(&connection, &other).expect("einfügen");
        set_size(&connection, other_id, 999, 50.0).expect("Größe");
        let sizes = recent_sizes(&connection, "/r", 5).expect("Größen");
        assert_eq!(sizes, vec![60, 50, 40, 30, 20]);
    }
}
