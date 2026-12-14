//! Tabelle `sprints` (ADR 084): ein Sprint je Zeile, über allen Vorhaben.
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::db::{enum_from_text, enum_to_text};
use crate::error::CommandError;
use crate::sprints::model::Sprint;

const COLUMNS: &str = "id, title, goal, starts_on, ends_on, parallel_max, paused, started, workspace, \
     master_session_id, implementation_id, created_at, finished_at, cancelled_at, hand_stations";

fn read(row: &Row<'_>) -> rusqlite::Result<Sprint> {
    let hand_stations: String = row.get(14)?;
    Ok(Sprint {
        id: row.get(0)?,
        title: row.get(1)?,
        goal: row.get(2)?,
        starts_on: row.get(3)?,
        ends_on: row.get(4)?,
        parallel_max: row.get(5)?,
        paused: row.get(6)?,
        started: row.get(7)?,
        workspace: row.get(8)?,
        master_session_id: row.get(9)?,
        implementation_id: row.get(10)?,
        created_at: row.get(11)?,
        finished_at: row.get(12)?,
        cancelled_at: row.get(13)?,
        hand_stations: enum_from_text(&hand_stations).map_err(|error: CommandError| {
            rusqlite::Error::FromSqlConversionFailure(
                14,
                rusqlite::types::Type::Text,
                error.to_string().into(),
            )
        })?,
    })
}

pub fn insert(connection: &Connection, sprint: &Sprint) -> Result<(), CommandError> {
    connection.execute(
        &format!(
            "INSERT INTO sprints ({COLUMNS}) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)"
        ),
        params![
            sprint.id,
            sprint.title,
            sprint.goal,
            sprint.starts_on,
            sprint.ends_on,
            sprint.parallel_max,
            sprint.paused,
            sprint.started,
            sprint.workspace,
            sprint.master_session_id,
            sprint.implementation_id,
            sprint.created_at,
            sprint.finished_at,
            sprint.cancelled_at,
            enum_to_text(&sprint.hand_stations)?,
        ],
    )?;
    Ok(())
}

/// Alle Sprints, neueste zuerst.
pub fn load_all(connection: &Connection) -> Result<Vec<Sprint>, CommandError> {
    let mut statement = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM sprints ORDER BY created_at DESC, id"
    ))?;
    let sprints = statement
        .query_map([], read)?
        .collect::<rusqlite::Result<Vec<Sprint>>>()?;
    Ok(sprints)
}

/// `None`, wenn es den Sprint nicht gibt.
pub fn load(connection: &Connection, id: &str) -> Result<Option<Sprint>, CommandError> {
    Ok(connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM sprints WHERE id = ?1"),
            params![id],
            read,
        )
        .optional()?)
}

/// Schreibt die Felder, die `sprint_update` ändern darf.
pub fn update_fields(connection: &Connection, sprint: &Sprint) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE sprints SET title = ?2, goal = ?3, starts_on = ?4, ends_on = ?5, parallel_max = ?6, \
         hand_stations = ?7 WHERE id = ?1",
        params![
            sprint.id,
            sprint.title,
            sprint.goal,
            sprint.starts_on,
            sprint.ends_on,
            sprint.parallel_max,
            enum_to_text(&sprint.hand_stations)?,
        ],
    )?;
    Ok(())
}

/// Setzt den Master des Sprints.
pub fn set_master(
    connection: &Connection,
    id: &str,
    master_session_id: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE sprints SET master_session_id = ?2 WHERE id = ?1",
        params![id, master_session_id],
    )?;
    Ok(())
}

/// Die Umsetzung des Sprints ist sein Plan; `implementation_create` des Sprint-Masters setzt sie.
pub fn set_implementation(
    connection: &Connection,
    id: &str,
    implementation_id: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE sprints SET implementation_id = ?2 WHERE id = ?1",
        params![id, implementation_id],
    )?;
    Ok(())
}

/// Der Sprint, zu dem die Session gehört; `None` bei einer Session eines Vorhabens oder einer unbekannten.
pub fn of_session(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<String>, CommandError> {
    Ok(connection
        .query_row(
            "SELECT sprint_id FROM sessions WHERE id = ?1",
            params![session_id],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

/// Der Sprint, der das Vorhaben angelegt hat (`projects.sprint_id`); `None` bei einem gewöhnlichen.
pub fn of_project(
    connection: &Connection,
    project_id: &str,
) -> Result<Option<String>, CommandError> {
    Ok(connection
        .query_row(
            "SELECT sprint_id FROM projects WHERE id = ?1",
            params![project_id],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

/// Ob der Sprint des Vorhabens pausiert ist; ein Vorhaben ohne Sprint ist es nie.
pub fn project_sprint_paused(
    connection: &Connection,
    project_id: &str,
) -> Result<bool, CommandError> {
    Ok(connection
        .query_row(
            "SELECT s.paused FROM projects p JOIN sprints s ON s.id = p.sprint_id WHERE p.id = ?1",
            params![project_id],
            |row| row.get::<_, bool>(0),
        )
        .optional()?
        .unwrap_or(false))
}

/// Ob der Sprint pausiert ist; ein unbekannter ist es nicht.
pub fn is_paused(connection: &Connection, id: &str) -> Result<bool, CommandError> {
    Ok(connection
        .query_row(
            "SELECT paused FROM sprints WHERE id = ?1",
            params![id],
            |row| row.get::<_, bool>(0),
        )
        .optional()?
        .unwrap_or(false))
}

/// Die Vorhaben, die eine Station des Sprints angelegt hat (`projects.sprint_id`), nicht archiviert.
pub fn projects_of(connection: &Connection, id: &str) -> Result<Vec<String>, CommandError> {
    let mut statement = connection.prepare(
        "SELECT id FROM projects WHERE sprint_id = ?1 AND archived_at IS NULL ORDER BY id",
    )?;
    let ids = statement
        .query_map(params![id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(ids)
}

/// Ob eine Station der Umsetzung des Sprints gestartet ist; `sprint_delete` lehnt dann ab.
pub fn has_started_station(connection: &Connection, id: &str) -> Result<bool, CommandError> {
    Ok(connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM implementation_stations s \
             JOIN implementation_phases p ON p.id = s.phase_id \
             JOIN implementations i ON i.id = p.implementation_id \
             WHERE i.sprint_id = ?1 AND s.started_at IS NOT NULL)",
        params![id],
        |row| row.get(0),
    )?)
}

/// Löscht den Sprint mit seinen Sessions (samt deren Zeilen über `ON DELETE CASCADE`) und seinen
/// Umsetzungen in einer Transaktion. Vorhaben, die er angelegt hat, bleiben und verlieren den Verweis.
pub fn delete(connection: &mut Connection, id: &str) -> Result<(), CommandError> {
    let transaction = connection.transaction()?;
    transaction.execute(
        "DELETE FROM implementations WHERE sprint_id = ?1",
        params![id],
    )?;
    transaction.execute("DELETE FROM sessions WHERE sprint_id = ?1", params![id])?;
    transaction.execute(
        "UPDATE projects SET sprint_id = NULL WHERE sprint_id = ?1",
        params![id],
    )?;
    transaction.execute("DELETE FROM sprints WHERE id = ?1", params![id])?;
    transaction.commit()?;
    Ok(())
}

/// Merkt am Vorhaben den Sprint, dessen Station es angelegt hat (`projects.sprint_id`).
pub fn set_project_sprint(
    connection: &Connection,
    project_id: &str,
    sprint_id: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE projects SET sprint_id = ?2 WHERE id = ?1",
        params![project_id, sprint_id],
    )?;
    Ok(())
}

/// Pausiert den Sprint oder setzt ihn fort (`sprint_set_paused`).
pub fn set_paused(connection: &Connection, id: &str, paused: bool) -> Result<(), CommandError> {
    let changed = connection.execute(
        "UPDATE sprints SET paused = ?2 WHERE id = ?1",
        params![id, paused],
    )?;
    if changed == 0 {
        return Err(CommandError::Implementation(format!(
            "Sprint nicht gefunden: {id}"
        )));
    }
    Ok(())
}

/// Markiert den Sprint als gestartet; `true`, wenn er es vorher nicht war.
pub fn mark_started(connection: &Connection, id: &str) -> Result<bool, CommandError> {
    Ok(connection.execute(
        "UPDATE sprints SET started = 1 WHERE id = ?1 AND started = 0",
        params![id],
    )? == 1)
}

/// Merkt den Abbruch des Sprints (Abbrechen seiner Umsetzung, V8).
pub fn mark_cancelled(connection: &Connection, id: &str, at: &str) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE sprints SET cancelled_at = ?2 WHERE id = ?1 AND cancelled_at IS NULL",
        params![id, at],
    )?;
    Ok(())
}

/// Merkt das Ende des Sprints (die letzte Sprint-Station ist angenommen); `true` nur beim ersten Mal, so
/// weckt „Sprint fertig“ genau einmal (ADR 084, F6).
pub fn mark_finished(connection: &Connection, id: &str, at: &str) -> Result<bool, CommandError> {
    Ok(connection.execute(
        "UPDATE sprints SET finished_at = ?2 WHERE id = ?1 AND finished_at IS NULL",
        params![id, at],
    )? == 1)
}

/// Ob das Vorhaben von einem Sprint stammt, der läuft (gestartet, nicht fertig, nicht abgebrochen).
pub fn project_in_running_sprint(
    connection: &Connection,
    project_id: &str,
) -> Result<bool, CommandError> {
    Ok(connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM projects p JOIN sprints s ON s.id = p.sprint_id \
             WHERE p.id = ?1 AND s.started = 1 AND s.finished_at IS NULL AND s.cancelled_at IS NULL)",
        params![project_id],
        |row| row.get(0),
    )?)
}

/// Die Master der Kind-Vorhaben aller gestarteten Sprint-Stationen des Sprints (`child_master_session_id`).
pub fn child_masters(connection: &Connection, id: &str) -> Result<Vec<String>, CommandError> {
    let mut statement = connection.prepare(
        "SELECT DISTINCT s.child_master_session_id FROM implementation_stations s \
         JOIN implementation_phases p ON p.id = s.phase_id \
         JOIN implementations i ON i.id = p.implementation_id \
         WHERE i.sprint_id = ?1 AND s.kind = 'project' AND s.started_at IS NOT NULL \
           AND s.child_master_session_id IS NOT NULL",
    )?;
    let ids = statement
        .query_map(params![id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(ids)
}

#[cfg(test)]
mod tests;
