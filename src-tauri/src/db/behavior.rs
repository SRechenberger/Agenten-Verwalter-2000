//! Spalten `behavior` der Tabellen `projects`, `agent_types` und `sessions` sowie
//! `sessions.system_prompt` (Migration 50, ADR 092): JSON, NULL = erbt alles bzw. nie aufgezeichnet.
use rusqlite::{Connection, OptionalExtension, params};

use crate::behavior::{BehaviorOverrides, SystemPromptRecord};
use crate::error::CommandError;

/// Leere Überschreibungen speichern NULL. Ein Text, der sich nicht lesen lässt, erbt alles.
pub fn overrides_to_column(overrides: &BehaviorOverrides) -> Result<Option<String>, CommandError> {
    if overrides.is_empty() {
        return Ok(None);
    }
    serde_json::to_string(overrides)
        .map(Some)
        .map_err(|error| CommandError::Internal(error.to_string()))
}

pub fn overrides_from_column(text: Option<String>) -> Option<BehaviorOverrides> {
    text.and_then(|text: String| serde_json::from_str(&text).ok())
        .filter(|overrides: &BehaviorOverrides| !overrides.is_empty())
}

fn read_overrides(
    connection: &Connection,
    sql: &str,
    id: &str,
) -> Result<Option<BehaviorOverrides>, CommandError> {
    let text: Option<Option<String>> = connection
        .query_row(sql, params![id], |row| row.get(0))
        .optional()?;
    Ok(overrides_from_column(text.flatten()))
}

fn write_overrides(
    connection: &Connection,
    sql: &str,
    id: &str,
    overrides: &BehaviorOverrides,
) -> Result<(), CommandError> {
    let changed = connection.execute(sql, params![id, overrides_to_column(overrides)?])?;
    if changed == 0 {
        return Err(CommandError::Internal(format!("Unbekannte Zeile: {id}")));
    }
    Ok(())
}

pub fn project(
    connection: &Connection,
    id: &str,
) -> Result<Option<BehaviorOverrides>, CommandError> {
    read_overrides(
        connection,
        "SELECT behavior FROM projects WHERE id = ?1",
        id,
    )
}

pub fn set_project(
    connection: &Connection,
    id: &str,
    overrides: &BehaviorOverrides,
) -> Result<(), CommandError> {
    write_overrides(
        connection,
        "UPDATE projects SET behavior = ?2 WHERE id = ?1",
        id,
        overrides,
    )
}

pub fn session(
    connection: &Connection,
    id: &str,
) -> Result<Option<BehaviorOverrides>, CommandError> {
    read_overrides(
        connection,
        "SELECT behavior FROM sessions WHERE id = ?1",
        id,
    )
}

pub fn set_session(
    connection: &Connection,
    id: &str,
    overrides: &BehaviorOverrides,
) -> Result<(), CommandError> {
    write_overrides(
        connection,
        "UPDATE sessions SET behavior = ?2 WHERE id = ?1",
        id,
        overrides,
    )
}

/// Die Aufzeichnung des letzten Starts; `None`, wenn der Agent noch nie lief oder der Text sich nicht
/// lesen lässt.
pub fn record(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<SystemPromptRecord>, CommandError> {
    let text: Option<Option<String>> = connection
        .query_row(
            "SELECT system_prompt FROM sessions WHERE id = ?1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(text
        .flatten()
        .and_then(|text: String| serde_json::from_str(&text).ok()))
}

pub fn set_record(
    connection: &Connection,
    session_id: &str,
    record: &SystemPromptRecord,
) -> Result<(), CommandError> {
    let text =
        serde_json::to_string(record).map_err(|error| CommandError::Internal(error.to_string()))?;
    connection.execute(
        "UPDATE sessions SET system_prompt = ?2 WHERE id = ?1",
        params![session_id, text],
    )?;
    Ok(())
}

/// Der Name des Agententyps, als der die Station dieser Session läuft (`agent_used`); `None` für eine
/// Session ohne Station oder ohne Typ.
pub fn station_agent(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<String>, CommandError> {
    let found: Option<Option<String>> = connection
        .query_row(
            "SELECT agent_used FROM implementation_stations WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.flatten())
}
