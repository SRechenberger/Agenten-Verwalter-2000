//! Laufzeit-Gedächtnis: merkt sich, wie lange ein Befehl in einem Vorhaben dauert, und schätzt
//! daraus die Dauer beim nächsten Start.
pub mod backfill;
pub mod model;
pub mod normalize;
pub mod progress;

use rusqlite::Connection;

use crate::db::runs as run_rows;
use crate::error::CommandError;

/// Kürzere Läufe sagen nichts über die Dauer und werden nicht gemerkt.
pub const MIN_RECORDED_MS: f64 = 3000.0;
/// So viele der jüngsten Läufe gehen in die Schätzung ein.
pub const ESTIMATE_RUNS: usize = 5;
/// So viele Läufe bleiben je Vorhaben und Befehl gespeichert.
pub const KEPT_RUNS: usize = 10;

/// Median der jüngsten Läufe im Vorhaben; ohne eigene Läufe der über alle Vorhaben.
pub fn estimate(
    connection: &Connection,
    project_id: &str,
    command: &str,
) -> Result<Option<f64>, CommandError> {
    let key = normalize::command_key(command);
    let own = run_rows::recent_durations(connection, &key, Some(project_id), ESTIMATE_RUNS)?;
    if !own.is_empty() {
        return Ok(Some(median(own)));
    }
    let all = run_rows::recent_durations(connection, &key, None, ESTIMATE_RUNS)?;
    if all.is_empty() {
        return Ok(None);
    }
    Ok(Some(median(all)))
}

/// Die Läufe, die in die Schätzung eingingen — für das Prüfprogramm.
pub fn sample_size(
    connection: &Connection,
    project_id: &str,
    command: &str,
) -> Result<usize, CommandError> {
    let key = normalize::command_key(command);
    let own = run_rows::recent_durations(connection, &key, Some(project_id), ESTIMATE_RUNS)?;
    if !own.is_empty() {
        return Ok(own.len());
    }
    Ok(run_rows::recent_durations(connection, &key, None, ESTIMATE_RUNS)?.len())
}

/// Merkt einen erfolgreichen Lauf; zu kurze ignoriert sie.
pub fn record(
    connection: &Connection,
    project_id: &str,
    command: &str,
    duration_ms: f64,
    finished_at: f64,
) -> Result<(), CommandError> {
    if duration_ms < MIN_RECORDED_MS {
        return Ok(());
    }
    run_rows::insert(
        connection,
        project_id,
        &normalize::command_key(command),
        duration_ms.round() as i64,
        finished_at,
        KEPT_RUNS,
    )
}

fn median(mut durations: Vec<i64>) -> f64 {
    durations.sort_unstable();
    let middle = durations.len() / 2;
    if durations.len() % 2 == 1 {
        return durations[middle] as f64;
    }
    (durations[middle - 1] as f64 + durations[middle] as f64) / 2.0
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::db::Database;

    fn record_all(connection: &Connection, project: &str, command: &str, durations: &[f64]) {
        for (index, duration) in durations.iter().enumerate() {
            record(connection, project, command, *duration, index as f64).expect("gemerkt");
        }
    }

    #[test]
    fn two_spellings_of_one_command_share_a_key() {
        let key = normalize::command_key("cargo test 2>&1 | tail -20");
        assert_eq!(key, normalize::command_key("cargo   test"));
        assert_eq!(
            key,
            normalize::command_key("cargo test | grep ok | tee out.txt")
        );
    }

    #[test]
    fn a_folder_before_the_command_makes_another_key() {
        assert_ne!(
            normalize::command_key("cd repo-a && cargo test"),
            normalize::command_key("cd repo-b && cargo test")
        );
    }

    #[test]
    fn the_estimate_is_the_median_of_the_last_five_runs() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank");
        let estimate = database
            .with(|connection| {
                // Der älteste Lauf (100 s) fällt aus den letzten fünf heraus.
                record_all(
                    connection,
                    "p",
                    "make",
                    &[100_000.0, 4_000.0, 5_000.0, 9_000.0, 6_000.0, 7_000.0],
                );
                super::estimate(connection, "p", "make")
            })
            .expect("geschätzt");
        assert_eq!(estimate, Some(6_000.0));
    }

    #[test]
    fn a_run_shorter_than_three_seconds_is_not_remembered() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank");
        let estimate = database
            .with(|connection| {
                record_all(connection, "p", "ls", &[2_999.0]);
                super::estimate(connection, "p", "ls")
            })
            .expect("geschätzt");
        assert_eq!(estimate, None);
    }

    #[test]
    fn only_the_last_ten_runs_stay_stored() {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank");
        let kept = database
            .with(|connection| {
                let durations: Vec<f64> = (0..15).map(|n: i32| 4_000.0 + f64::from(n)).collect();
                record_all(connection, "p", "make", &durations);
                let rows: i64 =
                    connection
                        .query_row("SELECT COUNT(*) FROM command_runs", [], |row| row.get(0))?;
                Ok(rows)
            })
            .expect("gezählt");
        assert_eq!(kept, KEPT_RUNS as i64);
    }
}
