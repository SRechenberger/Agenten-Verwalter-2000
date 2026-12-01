//! Tabelle `endpoints` (Migration 43, ADR 083). Anlegen und Ändern prüfen gegen den Stand in
//! derselben Transaktion, in der sie schreiben: Zwei Aufrufe ergeben nie einen doppelten Namen. Die
//! Modelle liegen als JSON-Text in der Zeile; ein Schlüssel steht nie darin, nur der Name der Variable.
use rusqlite::{Connection, Row, TransactionBehavior, params};

use crate::db::{enum_from_text, enum_to_text};
use crate::endpoints::model::{Endpoint, EndpointInput, EndpointModel};
use crate::endpoints::validate;
use crate::error::CommandError;

fn not_found(id: &str) -> CommandError {
    CommandError::Internal(format!("Endpunkt nicht gefunden: {id}"))
}

/// In der Reihenfolge der Anlage.
pub fn list(connection: &Connection) -> Result<Vec<Endpoint>, CommandError> {
    let mut statement = connection.prepare(
        "SELECT id, name, kind, base_url, key_variable, max_agents, models \
         FROM endpoints ORDER BY position",
    )?;
    let rows = statement
        .query_map([], StoredRow::read)?
        .collect::<rusqlite::Result<Vec<StoredRow>>>()?;
    rows.into_iter().map(StoredRow::into_endpoint).collect()
}

/// Legt den Endpunkt mit dieser ID an, wenn die Prüfung nichts meldet.
pub fn insert(
    connection: &mut Connection,
    id: &str,
    input: &EndpointInput,
) -> Result<Endpoint, CommandError> {
    // Sofort schreibend: Von der Prüfung bis zum Schreiben ändert niemand die Tabelle.
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let input = validate(input, &list(&transaction)?, None)?;
    transaction.execute(
        "INSERT INTO endpoints (id, name, kind, base_url, key_variable, max_agents, models, position) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, (SELECT COALESCE(MAX(position), 0) + 1 FROM endpoints))",
        params![
            id,
            input.name,
            enum_to_text(&input.kind)?,
            input.base_url,
            input.key_variable,
            input.max_agents,
            models_to_text(&input.models)?,
        ],
    )?;
    transaction.commit()?;
    Ok(with_id(id, input))
}

/// Ein unbekannter Endpunkt ist ein Fehler; sein eigener Name kollidiert nicht mit ihm selbst.
pub fn update(
    connection: &mut Connection,
    id: &str,
    input: &EndpointInput,
) -> Result<Endpoint, CommandError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let existing = list(&transaction)?;
    if !existing.iter().any(|endpoint| endpoint.id == id) {
        return Err(not_found(id));
    }
    let input = validate(input, &existing, Some(id))?;
    transaction.execute(
        "UPDATE endpoints SET name = ?2, kind = ?3, base_url = ?4, key_variable = ?5, \
         max_agents = ?6, models = ?7 WHERE id = ?1",
        params![
            id,
            input.name,
            enum_to_text(&input.kind)?,
            input.base_url,
            input.key_variable,
            input.max_agents,
            models_to_text(&input.models)?,
        ],
    )?;
    transaction.commit()?;
    Ok(with_id(id, input))
}

/// Ein unbekannter Endpunkt ist ein Fehler. Verwender prüft erst `anbieter` (A5).
pub fn delete(connection: &Connection, id: &str) -> Result<(), CommandError> {
    let deleted = connection.execute("DELETE FROM endpoints WHERE id = ?1", params![id])?;
    if deleted == 0 {
        return Err(not_found(id));
    }
    Ok(())
}

fn with_id(id: &str, input: EndpointInput) -> Endpoint {
    Endpoint {
        id: id.to_owned(),
        name: input.name,
        kind: input.kind,
        base_url: input.base_url,
        key_variable: input.key_variable,
        max_agents: input.max_agents,
        models: input.models,
    }
}

struct StoredRow {
    id: String,
    name: String,
    kind: String,
    base_url: String,
    key_variable: Option<String>,
    max_agents: Option<u32>,
    models: String,
}

impl StoredRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<StoredRow> {
        Ok(StoredRow {
            id: row.get(0)?,
            name: row.get(1)?,
            kind: row.get(2)?,
            base_url: row.get(3)?,
            key_variable: row.get(4)?,
            max_agents: row.get(5)?,
            models: row.get(6)?,
        })
    }

    fn into_endpoint(self) -> Result<Endpoint, CommandError> {
        Ok(Endpoint {
            kind: enum_from_text(&self.kind)?,
            models: serde_json::from_str(&self.models).map_err(|error| {
                CommandError::Database(format!("Modelle „{}“: {error}", self.models))
            })?,
            id: self.id,
            name: self.name,
            base_url: self.base_url,
            key_variable: self.key_variable,
            max_agents: self.max_agents,
        })
    }
}

fn models_to_text(models: &[EndpointModel]) -> Result<String, CommandError> {
    serde_json::to_string(models).map_err(|error| CommandError::Database(error.to_string()))
}
