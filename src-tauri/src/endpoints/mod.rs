//! OpenAI-kompatible Endpunkte aus den Einstellungen (ADR 083): Speicher, Prüfung, „Modelle
//! abfragen“, der Anbieter einer Session und der Umzug der alten Betriebsarten. Ohne Tauri; das
//! Ereignis sendet der Command.
pub mod migrate;
pub mod model;
pub mod query;
pub mod validate;

#[cfg(test)]
pub(crate) mod fake_server;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod tests;

use crate::db::{Database, endpoints as endpoint_rows, settings as setting_rows};
use crate::error::CommandError;
use crate::settings::KEY_DEFAULT_ENDPOINT;
use crate::settings::model::OperatingMode;
use model::{Endpoint, EndpointChoice, EndpointInput, EndpointModel};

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

/// Löscht den Endpunkt. War er der Standard-Endpunkt, leert dieselbe Transaktion `default_endpoint`:
/// Neue Sessions laufen dann auf Claude oder Codex nach der Betriebsart; ein anderer Standard bleibt.
pub fn delete(database: &Database, id: &str) -> Result<(), CommandError> {
    database.with(|connection| {
        let transaction = connection.transaction()?;
        endpoint_rows::delete(&transaction, id)?;
        let is_default = setting_rows::read_all(&transaction)?
            .get(KEY_DEFAULT_ENDPOINT)
            .and_then(|text: &String| serde_json::from_str::<EndpointChoice>(text).ok())
            .is_some_and(|choice: EndpointChoice| choice.endpoint_id == id);
        if is_default {
            setting_rows::write(&transaction, KEY_DEFAULT_ENDPOINT, "")?;
        }
        transaction.commit()?;
        Ok(())
    })
}

/// Was der Systemprompt des eigenen Agenten samt Werkzeugen an Kontext belegt, in Tokens (Zeichen / 4,
/// wie `standalone::prompt::estimated_tokens`); Messweg und Wert stehen in ADR 083, ein Test
/// schlägt an, wenn die Messung darüber liegt. Die Warnung der Abfrage nennt ihn.
pub const AGENT_OVERHEAD_TOKENS: u32 = 2_500;

/// Worauf eine Session läuft (ADR 083, A1): Claude nur ohne Endpunkt und bei Betriebsart Claude.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Provider {
    Claude,
    Codex,
    Endpoint(EndpointChoice),
}

impl Provider {
    /// Die eine Regel; `Registry::provider_of` fragt sie mit der Betriebsart aus den Einstellungen.
    pub fn of(mode: OperatingMode, endpoint: Option<&EndpointChoice>) -> Provider {
        match (endpoint, mode) {
            (Some(choice), _) => Provider::Endpoint(choice.clone()),
            (None, OperatingMode::Claude) => Provider::Claude,
            (None, OperatingMode::Codex) => Provider::Codex,
        }
    }

    /// Schlüssel in der Warteschlange und bei den Grenzen: `claude`, `codex` oder die Id des Endpunkts
    /// (die Grenze gilt je Endpunkt, nicht je Modell).
    pub fn key(&self) -> String {
        match self {
            Provider::Claude => "claude".to_owned(),
            Provider::Codex => "codex".to_owned(),
            Provider::Endpoint(choice) => choice.endpoint_id.clone(),
        }
    }
}

/// Der Name des Agenten in Texten an den Benutzer (ADR 083, Nachtrag Taiga 366): „Claude“, „Codex“ oder der
/// Name des Endpunkts; ein gelöschter Endpunkt heißt „Ein lokales Modell“.
pub fn agent_name(provider: &Provider, endpoints: &[Endpoint]) -> String {
    match provider {
        Provider::Claude => "Claude".to_owned(),
        Provider::Codex => "Codex".to_owned(),
        Provider::Endpoint(choice) => endpoints
            .iter()
            .find(|endpoint: &&Endpoint| endpoint.id == choice.endpoint_id)
            .map_or_else(
                || "Ein lokales Modell".to_owned(),
                |endpoint: &Endpoint| endpoint.name.clone(),
            ),
    }
}

/// Eine Session ohne Endpunkt.
impl From<OperatingMode> for Provider {
    fn from(mode: OperatingMode) -> Provider {
        Provider::of(mode, None)
    }
}

/// Ein Modell, das der Verwalter für Sessions anbietet: ausgewählt und mit Werkzeugen (A8).
fn is_offered(model: &EndpointModel) -> bool {
    model.has_tools
}

/// Prüft eine Wahl für eine Session oder die Einstellungen: Der Endpunkt gibt es, das Modell ist
/// ausgewählt und ruft Werkzeuge auf. Ein Fehler ist ein Satz.
pub fn check_choice(endpoints: &[Endpoint], choice: &EndpointChoice) -> Result<(), CommandError> {
    let endpoint = endpoints
        .iter()
        .find(|endpoint: &&Endpoint| endpoint.id == choice.endpoint_id)
        .ok_or_else(|| CommandError::Endpoint("Diesen Endpunkt gibt es nicht mehr.".to_owned()))?;
    match endpoint
        .models
        .iter()
        .find(|model| model.id == choice.model)
    {
        Some(model) if is_offered(model) => Ok(()),
        Some(_) => Err(CommandError::Endpoint(format!(
            "Das Modell „{}“ ruft keine Werkzeuge auf und wird für Sessions nicht angeboten.",
            choice.model
        ))),
        None => Err(CommandError::Endpoint(format!(
            "Das Modell „{}“ ist am Endpunkt „{}“ nicht ausgewählt.",
            choice.model, endpoint.name
        ))),
    }
}

/// `<Endpunktname>/<Modell>` (A6); `None`, wenn der Endpunkt fehlt.
pub fn label_of(endpoints: &[Endpoint], choice: &EndpointChoice) -> Option<String> {
    endpoints
        .iter()
        .find(|endpoint: &&Endpoint| endpoint.id == choice.endpoint_id)
        .map(|endpoint: &Endpoint| format!("{}/{}", endpoint.name, choice.model))
}

/// Liest `<Endpunktname>/<Modell>` (A6): getrennt am ersten „/“, der Name ohne Beachtung der
/// Schreibweise. Nur angebotene Modelle (ausgewählt, mit Werkzeugen) treffen.
pub fn parse_label(endpoints: &[Endpoint], text: &str) -> Option<EndpointChoice> {
    let (name, model) = text.trim().split_once('/')?;
    let key = name_key(name);
    let endpoint = endpoints
        .iter()
        .find(|endpoint: &&Endpoint| name_key(&endpoint.name) == key)?;
    endpoint
        .models
        .iter()
        .find(|candidate| candidate.id == model && is_offered(candidate))
        .map(|candidate| EndpointChoice {
            endpoint_id: endpoint.id.clone(),
            model: candidate.id.clone(),
        })
}

/// Alle angebotenen Modelle als `<Endpunktname>/<Modell>`, in der Reihenfolge der Anlage.
pub fn offered_labels(endpoints: &[Endpoint]) -> Vec<String> {
    endpoints
        .iter()
        .flat_map(|endpoint: &Endpoint| {
            endpoint
                .models
                .iter()
                .filter(|model| is_offered(model))
                .map(move |model| format!("{}/{}", endpoint.name, model.id))
        })
        .collect()
}
