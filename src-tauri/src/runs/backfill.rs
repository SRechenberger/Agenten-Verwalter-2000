//! Füllt das Laufzeit-Gedächtnis einmalig aus den Hintergrund-Einträgen, die es vor Migration 48 gab.
use std::collections::HashMap;

use rusqlite::Connection;

use crate::background::model::{BackgroundItem, BackgroundKind};
use crate::db::runs as run_rows;
use crate::db::settings as setting_rows;
use crate::error::CommandError;
use crate::runs::normalize::command_key;
use crate::runs::{KEPT_RUNS, MIN_RECORDED_MS};

/// Einstellung, die merkt, dass das Übernehmen gelaufen ist.
const DONE_KEY: &str = "runs_backfilled";

/// Eine erfolgreiche Dauer eines Befehls im Vorhaben.
struct PastRun {
    duration_ms: i64,
    finished_at: f64,
}

/// Gibt die Zahl der übernommenen Läufe zurück; 0, wenn es schon gelaufen ist.
pub fn run(connection: &mut Connection) -> Result<usize, CommandError> {
    if setting_rows::read_all(connection)?.contains_key(DONE_KEY) {
        return Ok(0);
    }
    let payloads = load_payloads(connection)?;
    let grouped = group_runs(&payloads);
    let transaction = connection.transaction()?;
    let mut taken = 0_usize;
    for ((project_id, key), mut runs) in grouped {
        runs.sort_by(|left: &PastRun, right: &PastRun| {
            left.finished_at.total_cmp(&right.finished_at)
        });
        let skip = runs.len().saturating_sub(KEPT_RUNS);
        for past in runs.iter().skip(skip) {
            run_rows::insert(
                &transaction,
                &project_id,
                &key,
                past.duration_ms,
                past.finished_at,
                KEPT_RUNS,
            )?;
            taken += 1;
        }
    }
    setting_rows::write(&transaction, DONE_KEY, "1")?;
    transaction.commit()?;
    Ok(taken)
}

/// Eine Abfrage, ganz im Speicher: keine Leseabfrage bleibt über die Schreibphase offen.
fn load_payloads(connection: &Connection) -> Result<Vec<(String, String)>, CommandError> {
    let mut statement = connection.prepare(
        "SELECT s.project_id, b.payload FROM background_items b \
         JOIN sessions s ON s.id = b.session_id WHERE s.project_id IS NOT NULL",
    )?;
    let rows: Vec<(String, String)> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn group_runs(payloads: &[(String, String)]) -> HashMap<(String, String), Vec<PastRun>> {
    let mut grouped: HashMap<(String, String), Vec<PastRun>> = HashMap::new();
    for (project_id, payload) in payloads {
        let Ok(item) = serde_json::from_str::<BackgroundItem>(payload) else {
            continue;
        };
        let Some(past) = successful_run(&item) else {
            continue;
        };
        grouped
            .entry((project_id.clone(), command_key(&item.title)))
            .or_default()
            .push(past);
    }
    grouped
}

fn successful_run(item: &BackgroundItem) -> Option<PastRun> {
    if !matches!(item.kind, BackgroundKind::Command | BackgroundKind::Process)
        || item.exit_code != Some(0)
    {
        return None;
    }
    let ended_at = item.ended_at?;
    let duration = ended_at - item.started_at;
    if duration < MIN_RECORDED_MS {
        return None;
    }
    Some(PastRun {
        duration_ms: duration.round() as i64,
        finished_at: ended_at,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::db::Database;

    const OLD_ITEM: &str = r#"{"id":"a","toolUseId":"t","kind":"command","state":"completed","title":"make","startedAt":1000.0,"endedAt":9000.0,"exitCode":0,"url":null,"outputFile":null,"subagentType":null,"model":null,"toolUses":0,"steps":[],"result":null}"#;

    #[test]
    fn an_old_successful_command_without_the_new_fields_is_taken_over() {
        let grouped = group_runs(&[("p".to_owned(), OLD_ITEM.to_owned())]);
        let runs = grouped
            .get(&("p".to_owned(), command_key("make")))
            .expect("Lauf übernommen");
        assert_eq!(runs[0].duration_ms, 8000);
    }

    #[test]
    fn a_failed_or_short_command_is_not_taken_over() {
        let failed = OLD_ITEM.replace("\"exitCode\":0", "\"exitCode\":1");
        let short = OLD_ITEM.replace("9000.0", "2000.0");
        let grouped = group_runs(&[("p".to_owned(), failed), ("p".to_owned(), short)]);
        assert!(grouped.is_empty());
    }

    /// Je eine Session mit Vorhaben und eine eines Sprints, beide mit demselben erfolgreichen Befehl.
    fn seed(connection: &Connection) {
        let columns: Vec<String> = connection
            .prepare(
                "SELECT name FROM pragma_table_info('sessions') \
                 WHERE \"notnull\" = 1 AND dflt_value IS NULL AND name <> 'id'",
            )
            .expect("Spalten")
            .query_map([], |row| row.get(0))
            .expect("lesbar")
            .collect::<rusqlite::Result<_>>()
            .expect("Zeilen");
        let names = columns.join(", ");
        let values = vec!["'x'"; columns.len()].join(", ");
        connection
            .execute_batch(&format!(
                "INSERT INTO projects (id, name, created_at) VALUES ('p', 'Vorhaben', 1.0); \
                 INSERT INTO sprints (id, title, workspace, created_at) \
                     VALUES ('sp', 'Sprint', 'w', '2026-11-30T10:00:00Z'); \
                 INSERT INTO sessions (id, {names}) VALUES ('mit', {values}), ('ohne', {values}); \
                 UPDATE sessions SET project_id = 'p' WHERE id = 'mit'; \
                 UPDATE sessions SET project_id = NULL, sprint_id = 'sp' WHERE id = 'ohne';"
            ))
            .expect("Sessions");
        for session in ["mit", "ohne"] {
            connection
                .execute(
                    "INSERT INTO background_items (session_id, id, started_at, payload) \
                     VALUES (?1, 'a', 1000.0, ?2)",
                    rusqlite::params![session, OLD_ITEM],
                )
                .expect("Eintrag");
        }
    }

    fn stored_runs(connection: &Connection) -> i64 {
        connection
            .query_row("SELECT COUNT(*) FROM command_runs", [], |row| row.get(0))
            .expect("Zahl")
    }

    #[test]
    fn the_backfill_runs_only_once() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank");
        database
            .with(|connection| {
                seed(connection);
                assert_eq!(run(connection)?, 1, "nur die Session mit Vorhaben");
                assert_eq!(run(connection)?, 0, "ein zweiter Lauf übernimmt nichts");
                assert_eq!(stored_runs(connection), 1);
                Ok(())
            })
            .expect("Nachfüllen");
    }
}
