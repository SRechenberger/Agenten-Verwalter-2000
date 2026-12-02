//! Tabelle `skin_packs` (Migration 48, ADR 086): ein Paket je Zeile, `data` ist der Inhalt des Pakets
//! als JSON. Was die Daten bedeuten und prüfen, weiß `crate::skins`. `changed_by` und `deleted_at`
//! der Tabelle bleiben ungenutzt (NULL).
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::error::CommandError;

pub struct SkinRow {
    pub id: String,
    /// Der Text der Art, bei einer Zeile mit unbekannter Art auch ein Text, den der Kern nicht kennt.
    pub kind: String,
    pub name: String,
    pub data: String,
    pub changed_at: String,
}

const COLUMNS: &str = "id, kind, name, data, changed_at";

fn read(row: &Row<'_>) -> rusqlite::Result<SkinRow> {
    Ok(SkinRow {
        id: row.get(0)?,
        kind: row.get(1)?,
        name: row.get(2)?,
        data: row.get(3)?,
        changed_at: row.get(4)?,
    })
}

/// Alle Pakete nach Name, ohne Rücksicht auf die Art.
pub fn list(connection: &Connection) -> Result<Vec<SkinRow>, CommandError> {
    let mut statement = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM skin_packs ORDER BY name COLLATE NOCASE, id"
    ))?;
    let rows: Vec<SkinRow> = statement
        .query_map([], read)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn get(connection: &Connection, id: &str) -> Result<Option<SkinRow>, CommandError> {
    let row: Option<SkinRow> = connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM skin_packs WHERE id = ?1"),
            params![id],
            read,
        )
        .optional()?;
    Ok(row)
}

/// Der Text der Art eines Pakets; `None`, wenn es das Paket nicht gibt.
pub fn kind_of(connection: &Connection, id: &str) -> Result<Option<String>, CommandError> {
    let kind: Option<String> = connection
        .query_row(
            "SELECT kind FROM skin_packs WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(kind)
}

pub fn insert(connection: &Connection, row: &SkinRow) -> Result<(), CommandError> {
    connection.execute(
        "INSERT INTO skin_packs (id, kind, name, data, changed_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![row.id, row.kind, row.name, row.data, row.changed_at],
    )?;
    Ok(())
}

pub fn update_data(
    connection: &Connection,
    id: &str,
    data: &str,
    changed_at: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE skin_packs SET data = ?2, changed_at = ?3 WHERE id = ?1",
        params![id, data, changed_at],
    )?;
    Ok(())
}

pub fn rename(
    connection: &Connection,
    id: &str,
    name: &str,
    changed_at: &str,
) -> Result<(), CommandError> {
    connection.execute(
        "UPDATE skin_packs SET name = ?2, changed_at = ?3 WHERE id = ?1",
        params![id, name, changed_at],
    )?;
    Ok(())
}

/// Entfernt die Zeile endgültig (E9).
pub fn delete(connection: &Connection, id: &str) -> Result<(), CommandError> {
    connection.execute("DELETE FROM skin_packs WHERE id = ?1", params![id])?;
    Ok(())
}
