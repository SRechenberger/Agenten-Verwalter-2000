//! Tabelle `session_links`: absolute Pfade, die der Agent einer Session in seinen Antworten nennt
//! (ADR 091, Nachtrag Stufe 2), mit der ersten und der letzten Uhrzeit.
use rusqlite::{Connection, params};

use crate::error::CommandError;

/// Schreibt `(Pfad, ms)`-Paare in einer Transaktion; die erste Uhrzeit sinkt nur, die letzte steigt nur.
pub fn upsert_all(
    connection: &mut Connection,
    session_id: &str,
    links: &[(String, f64)],
) -> Result<(), CommandError> {
    let transaction = connection.transaction()?;
    {
        let mut statement = transaction.prepare(
            "INSERT INTO session_links (session_id, path, first_seen_at, last_seen_at) \
             VALUES (?1, ?2, ?3, ?3) \
             ON CONFLICT(session_id, path) DO UPDATE SET \
             first_seen_at = min(first_seen_at, excluded.first_seen_at), \
             last_seen_at = max(last_seen_at, excluded.last_seen_at)",
        )?;
        for (path, seen_at) in links {
            statement.execute(params![session_id, path, seen_at])?;
        }
    }
    transaction.commit()?;
    Ok(())
}

/// Die Pfade der Session, nach Pfad sortiert.
pub fn load_paths(connection: &Connection, session_id: &str) -> Result<Vec<String>, CommandError> {
    let mut statement =
        connection.prepare("SELECT path FROM session_links WHERE session_id = ?1 ORDER BY path")?;
    let rows = statement.query_map(params![session_id], |row| row.get::<_, String>(0))?;
    let mut paths: Vec<String> = Vec::new();
    for row in rows {
        paths.push(row?);
    }
    Ok(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::migrations;

    fn database() -> Connection {
        let mut connection = Connection::open_in_memory().expect("Datenbank");
        connection
            .execute_batch("PRAGMA foreign_keys = ON")
            .expect("Fremdschlüssel");
        migrations::run(&mut connection).expect("Migrationen");
        connection
            .execute_batch(
                "INSERT INTO sessions (id, name, status, model, effort, mode, created_at, running_ms, \
                     context_used, context_window, has_agent_history, workspace_dir, number, \
                     last_activity_at, chrome, name_auto) \
                 VALUES ('s', 'S', 'completed', 'sonnet', 'medium', 'claude', 1.0, 0.0, \
                     0, 0, 0, 'w', 1, 1.0, 0, 0)",
            )
            .expect("Session");
        connection
    }

    fn times(connection: &Connection, path: &str) -> (f64, f64) {
        connection
            .query_row(
                "SELECT first_seen_at, last_seen_at FROM session_links WHERE path = ?1",
                params![path],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("Zeile")
    }

    #[test]
    fn a_path_seen_again_raises_only_the_last_seen_time() {
        let mut connection = database();
        upsert_all(&mut connection, "s", &[("/a/b.png".to_owned(), 10.0)]).expect("erstes Mal");
        upsert_all(&mut connection, "s", &[("/a/b.png".to_owned(), 20.0)]).expect("zweites Mal");
        assert_eq!(times(&connection, "/a/b.png"), (10.0, 20.0));
        upsert_all(&mut connection, "s", &[("/a/b.png".to_owned(), 5.0)]).expect("früher");
        assert_eq!(times(&connection, "/a/b.png"), (5.0, 20.0));
        assert_eq!(load_paths(&connection, "s").expect("Pfade").len(), 1);
    }

    #[test]
    fn deleting_the_session_deletes_its_links() {
        let mut connection = database();
        upsert_all(&mut connection, "s", &[("/a/b.png".to_owned(), 10.0)]).expect("Zeile");
        crate::db::sessions::delete(&connection, "s").expect("löschen");
        assert!(load_paths(&connection, "s").expect("Pfade").is_empty());
    }

    #[test]
    fn the_migration_runs_on_a_database_of_version_50() {
        let mut connection = Connection::open_in_memory().expect("Datenbank");
        for script in migrations::first(50) {
            connection.execute_batch(script).expect("alte Migration");
        }
        connection
            .execute_batch("PRAGMA user_version = 50")
            .expect("Version");
        migrations::run(&mut connection).expect("wandert");
        let version: u32 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("Version");
        assert_eq!(version, migrations::LATEST);
        assert_eq!(version, 51);
        let columns: Vec<String> = connection
            .prepare("SELECT name FROM pragma_table_info('sessions') WHERE name IN ('cli_scratchpad_dir', 'links_scanned')")
            .expect("Spalten")
            .query_map([], |row| row.get(0))
            .expect("lesbar")
            .collect::<rusqlite::Result<_>>()
            .expect("Zeilen");
        assert_eq!(columns.len(), 2, "{columns:?}");
        let links: i64 = connection
            .query_row("SELECT COUNT(*) FROM session_links", [], |row| row.get(0))
            .expect("Tabelle");
        assert_eq!(links, 0);
    }
}
