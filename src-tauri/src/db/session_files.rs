//! Tabelle `session_files`: Dateien, die der Agent einer Session geschrieben hat, mit der letzten
//! (ADR 014) und der ersten Uhrzeit (ADR 047).
use std::collections::HashMap;
#[cfg(not(windows))]
use std::path::PathBuf;

use rusqlite::{Connection, params};

use crate::error::CommandError;

/// Schreibt `(normalisierter Pfad, ms)`-Paare in einer Transaktion; die letzte Uhrzeit steigt nur,
/// die erste setzt nur der erste Eintrag.
pub fn upsert_all(
    connection: &mut Connection,
    session_id: &str,
    files: &[(String, f64)],
) -> Result<(), CommandError> {
    let transaction = connection.transaction()?;
    {
        let mut statement = transaction.prepare(
            "INSERT INTO session_files (session_id, path, touched_at, first_touched_at) \
             VALUES (?1, ?2, ?3, ?3) \
             ON CONFLICT(session_id, path) DO UPDATE SET \
             touched_at = max(touched_at, excluded.touched_at)",
        )?;
        for (path, touched_at) in files {
            statement.execute(params![session_id, path, touched_at])?;
        }
    }
    transaction.commit()?;
    Ok(())
}

/// Pfad → letzte Uhrzeit über alle genannten Sessions; bei gleichem Pfad gilt der größere Wert.
pub fn load_for(
    connection: &Connection,
    session_ids: &[String],
) -> Result<HashMap<String, f64>, CommandError> {
    let mut statement =
        connection.prepare("SELECT path, touched_at FROM session_files WHERE session_id = ?1")?;
    let mut files: HashMap<String, f64> = HashMap::new();
    for session_id in session_ids {
        let rows = statement.query_map(params![session_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
        })?;
        for row in rows {
            let (path, touched_at) = row?;
            let latest = files.entry(path).or_insert(touched_at);
            if touched_at > *latest {
                *latest = touched_at;
            }
        }
    }
    Ok(files)
}

/// Pfad → (letzte, erste Uhrzeit) einer Session; bei Einträgen vor Migration 17 ist die erste die
/// damals letzte.
pub fn load_with_first(
    connection: &Connection,
    session_id: &str,
) -> Result<HashMap<String, (f64, Option<f64>)>, CommandError> {
    let mut statement = connection.prepare(
        "SELECT path, touched_at, first_touched_at FROM session_files WHERE session_id = ?1",
    )?;
    let rows = statement.query_map(params![session_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            (row.get::<_, f64>(1)?, row.get::<_, Option<f64>>(2)?),
        ))
    })?;
    let mut files: HashMap<String, (f64, Option<f64>)> = HashMap::new();
    for row in rows {
        let (path, times) = row?;
        files.insert(path, times);
    }
    Ok(files)
}

/// Migration 50 (ADR 090), nur unter Linux und macOS: Schlüssel aus früheren Versionen (`\` und kleingeschrieben)
/// werden zu echten Pfaden. Je Bestandteil ab `/` gilt der genaue Treffer im Ordner, sonst der eine Treffer
/// ohne Rücksicht auf die Schreibung; bei zwei Treffern oder keinem bleibt der Rest, wie er war (mit `/`).
/// Fallen zwei Zeilen einer Session auf denselben Schlüssel, gilt die jüngere letzte und die ältere erste Zeit.
#[cfg(not(windows))]
pub fn rekey_to_file_system(connection: &Connection) -> Result<(), CommandError> {
    let rows: Vec<(String, String)> = {
        let mut statement = connection.prepare("SELECT session_id, path FROM session_files")?;
        let mapped = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        mapped.collect::<Result<_, _>>()?
    };
    // Je Ordner einmal gelesen, nicht je Zeile.
    let mut listings: HashMap<PathBuf, Option<Vec<String>>> = HashMap::new();
    for (session_id, old) in rows {
        let new = real_path(&old, &mut listings);
        if new == old {
            continue;
        }
        connection.execute(
            "UPDATE session_files SET path = ?3 WHERE session_id = ?1 AND path = ?2 \
             AND NOT EXISTS (SELECT 1 FROM session_files WHERE session_id = ?1 AND path = ?3)",
            params![session_id, old, new],
        )?;
        // Der Schlüssel gehörte schon einer anderen Zeile: beide Zeiten zusammenführen.
        connection.execute(
            "UPDATE session_files SET \
             touched_at = max(touched_at, (SELECT touched_at FROM session_files WHERE session_id = ?1 AND path = ?2)), \
             first_touched_at = CASE \
               WHEN first_touched_at IS NULL THEN (SELECT first_touched_at FROM session_files WHERE session_id = ?1 AND path = ?2) \
               WHEN (SELECT first_touched_at FROM session_files WHERE session_id = ?1 AND path = ?2) IS NULL THEN first_touched_at \
               ELSE min(first_touched_at, (SELECT first_touched_at FROM session_files WHERE session_id = ?1 AND path = ?2)) END \
             WHERE session_id = ?1 AND path = ?3 \
             AND EXISTS (SELECT 1 FROM session_files WHERE session_id = ?1 AND path = ?2)",
            params![session_id, old, new],
        )?;
        connection.execute(
            "DELETE FROM session_files WHERE session_id = ?1 AND path = ?2",
            params![session_id, old],
        )?;
    }
    Ok(())
}

/// Der Schlüssel `old` (mit `\` oder `/`, klein) als echter Pfad; siehe `rekey_to_file_system`.
#[cfg(not(windows))]
fn real_path(old: &str, listings: &mut HashMap<PathBuf, Option<Vec<String>>>) -> String {
    let slashed = old.replace('\\', "/");
    let parts: Vec<&str> = slashed
        .split('/')
        .filter(|part: &&str| !part.is_empty())
        .collect();
    if parts.is_empty() {
        return old.to_owned();
    }
    let mut current = PathBuf::from("/");
    let mut result = String::new();
    for (index, part) in parts.iter().enumerate() {
        let names = listings.entry(current.clone()).or_insert_with(|| {
            let entries = std::fs::read_dir(&current).ok()?;
            Some(
                entries
                    .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
                    .collect(),
            )
        });
        let found = names
            .as_deref()
            .and_then(|names: &[String]| pick(names, part));
        let Some(name) = found else {
            for rest in &parts[index..] {
                result.push('/');
                result.push_str(rest);
            }
            return result;
        };
        result.push('/');
        result.push_str(name);
        current.push(name);
    }
    result
}

/// Der genaue Treffer, sonst der eine ohne Rücksicht auf die Schreibung; bei zwei Treffern keiner.
#[cfg(not(windows))]
fn pick<'a>(names: &'a [String], part: &str) -> Option<&'a str> {
    if let Some(exact) = names.iter().find(|name: &&String| name.as_str() == part) {
        return Some(exact);
    }
    let lower = part.to_lowercase();
    let mut matching = names
        .iter()
        .filter(|name: &&String| name.to_lowercase() == lower);
    let first = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    Some(first)
}

#[cfg(all(test, not(windows)))]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::db::Database;

    /// Der Schlüssel, den frühere Versionen schrieben: alles klein, `\` statt `/`.
    fn old_key(path: &Path) -> String {
        path.to_string_lossy().to_lowercase().replace('/', "\\")
    }

    fn folder_with_main() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("verwalter-rekey-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(dir.join("Src")).expect("Ordner");
        fs::write(dir.join("Src/Main.RS"), "x").expect("Datei");
        dir
    }

    /// Schreibt die Zeilen `(Session, Pfad, zuletzt, zuerst)`, lässt die Migration über sie laufen und
    /// liest alle Zeilen sortiert zurück.
    fn rekeyed(
        rows: &[(&str, String, f64, Option<f64>)],
    ) -> Vec<(String, String, f64, Option<f64>)> {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        database
            .with(|connection: &mut Connection| {
                connection.execute_batch("PRAGMA foreign_keys = OFF")?;
                for (session, path, touched, first) in rows {
                    connection.execute(
                        "INSERT INTO session_files (session_id, path, touched_at, first_touched_at) \
                         VALUES (?1, ?2, ?3, ?4)",
                        params![session, path, touched, first],
                    )?;
                }
                rekey_to_file_system(connection)?;
                let mut statement = connection.prepare(
                    "SELECT session_id, path, touched_at, first_touched_at FROM session_files \
                     ORDER BY session_id, path",
                )?;
                let mapped = statement.query_map([], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })?;
                Ok(mapped.collect::<Result<Vec<_>, _>>()?)
            })
            .expect("Migration")
    }

    #[test]
    fn the_key_migration_turns_an_old_row_into_the_real_path() {
        let dir = folder_with_main();
        let old = old_key(&dir.join("Src/Main.RS"));
        assert!(old.contains('\\') && !old.contains('/'), "{old}");
        let rows = rekeyed(&[("s", old, 5.0, Some(2.0))]);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(
            rows,
            vec![(
                "s".to_owned(),
                dir.join("Src/Main.RS").to_string_lossy().into_owned(),
                5.0,
                Some(2.0)
            )]
        );
    }

    #[test]
    fn the_key_migration_keeps_the_rest_of_a_path_that_no_longer_exists() {
        let dir = folder_with_main();
        let old = old_key(&dir.join("Src/Gone/Datei.RS"));
        let rows = rekeyed(&[("s", old, 1.0, None)]);
        let _ = fs::remove_dir_all(&dir);
        // Der vorhandene Teil bekommt seine Schreibung, der Rest bleibt klein, mit `/`.
        let expected = format!("{}/Src/gone/datei.rs", dir.to_string_lossy());
        assert_eq!(rows[0].1, expected);
    }

    #[test]
    fn the_key_migration_merges_colliding_rows_with_max_and_min_times() {
        let dir = folder_with_main();
        let real = dir.join("Src/Main.RS").to_string_lossy().into_owned();
        let rows = rekeyed(&[
            // Alter Schlüssel und schon richtiger Schlüssel derselben Datei.
            ("a", old_key(&dir.join("Src/Main.RS")), 5.0, Some(2.0)),
            ("a", real.clone(), 9.0, Some(4.0)),
            // Ohne erste Zeit auf einer Seite gilt die andere.
            ("b", old_key(&dir.join("Src/Main.RS")), 3.0, None),
            ("b", real.clone(), 1.0, Some(7.0)),
        ]);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(
            rows,
            vec![
                ("a".to_owned(), real.clone(), 9.0, Some(2.0)),
                ("b".to_owned(), real, 3.0, Some(7.0)),
            ]
        );
    }
}
