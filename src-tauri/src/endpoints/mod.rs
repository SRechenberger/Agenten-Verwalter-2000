//! OpenAI-kompatible Endpunkte aus den Einstellungen (ADR 083): Speicher, Prüfung und „Modelle
//! abfragen“. Ohne Tauri; das Ereignis sendet der Command. Sessions nutzen Endpunkte erst mit der
//! Lane `anbieter`.
pub mod model;
pub mod query;
pub mod validate;

#[cfg(test)]
pub(crate) mod fake_server;
#[cfg(test)]
mod tests;

use crate::db::{Database, endpoints as endpoint_rows};
use crate::error::CommandError;
use model::{Endpoint, EndpointInput};

pub use query::query_models;
pub use validate::{name_key, validate};

/// Nach jeder Änderung, mit der ganzen Liste als Nutzlast.
pub const ENDPOINTS_CHANGED_EVENT: &str = "endpoints://changed";

/// In der Reihenfolge der Anlage.
pub fn list(database: &Database) -> Result<Vec<Endpoint>, CommandError> {
    database.with(|connection| endpoint_rows::list(connection))
}

pub fn create(database: &Database, input: &EndpointInput) -> Result<Endpoint, CommandError> {
    let id = uuid::Uuid::new_v4().to_string();
    database.with(|connection| endpoint_rows::insert(connection, &id, input))
}

pub fn update(
    database: &Database,
    id: &str,
    input: &EndpointInput,
) -> Result<Endpoint, CommandError> {
    database.with(|connection| endpoint_rows::update(connection, id, input))
}

pub fn delete(database: &Database, id: &str) -> Result<(), CommandError> {
    database.with(|connection| endpoint_rows::delete(connection, id))
}

/// Was der Systemprompt des eigenen Agenten samt Werkzeugen an Kontext belegt, in Tokens (Zeichen / 4,
/// wie `standalone::prompt::estimated_tokens`); Messweg und Wert stehen in ADR 083, ein Test
/// schlägt an, wenn die Messung darüber liegt. Die Warnung der Abfrage nennt ihn.
pub const AGENT_OVERHEAD_TOKENS: u32 = 2_500;
