//! Sessions auf einem Endpunkt (ADR 083, „Anbieter je Session“): der eigene Agent des Verwalters
//! (ADR 017) gegen einen OpenAI-kompatiblen Server. Vor jedem Start prüft `resolve`, dass Endpunkt und
//! Modell noch da sind und der Server das Modell anbietet (V8); ohne das startet keine Session.
use std::env;
use std::process::Command;

use crate::db::Database;
use crate::endpoints::model::{Endpoint, EndpointChoice};
use crate::endpoints::{self, query};
use crate::error::CommandError;
use crate::standalone;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalBackend {
    pub base_url: String,
    pub model: String,
    pub context_window: u32,
    /// Ob das Modell Bilder versteht.
    pub has_vision: bool,
    /// Name der Umgebungsvariable mit dem Schlüssel, nie der Wert (V9).
    pub key_variable: Option<String>,
}

/// Endpunkt und Modell einer Session als Backend des eigenen Agenten. Fragt den Server (höchstens 5 s)
/// — nie unter einer Session-Sperre aufrufen. Jeder Fehler ist ein Satz für die Oberfläche.
pub fn resolve(database: &Database, choice: &EndpointChoice) -> Result<LocalBackend, CommandError> {
    let endpoints = endpoints::list(database)?;
    let endpoint = endpoints
        .iter()
        .find(|endpoint: &&Endpoint| endpoint.id == choice.endpoint_id)
        .ok_or_else(|| {
            CommandError::Endpoint(format!(
                "Der Endpunkt des Modells „{}“ ist gelöscht — wähle ein anderes Modell oder lege den \
                 Endpunkt neu an.",
                choice.model
            ))
        })?;
    resolve_in(endpoint, &choice.model, |name: &str| env::var(name).ok())
}

/// Wie `resolve`, mit dem Endpunkt in der Hand und der Umgebung als Funktion (Tests).
pub fn resolve_in(
    endpoint: &Endpoint,
    model: &str,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<LocalBackend, CommandError> {
    let name = &endpoint.name;
    let selected = endpoint
        .models
        .iter()
        .find(|candidate| candidate.id == model)
        .ok_or_else(|| {
            CommandError::Endpoint(format!(
                "Das Modell „{model}“ ist am Endpunkt „{name}“ nicht mehr ausgewählt."
            ))
        })?;
    if !selected.has_tools {
        return Err(CommandError::Endpoint(format!(
            "Das Modell „{model}“ am Endpunkt „{name}“ ruft keine Werkzeuge auf; der eigene Agent \
             braucht sie."
        )));
    }
    let bearer = query::bearer_from(endpoint.key_variable.as_deref(), lookup);
    let offered = query::offered_models(&endpoint.base_url, bearer.as_deref()).map_err(
        |sentence: String| CommandError::Endpoint(format!("Endpunkt „{name}“: {sentence}")),
    )?;
    if !offered.iter().any(|id: &String| id == model) {
        return Err(CommandError::Endpoint(format!(
            "Endpunkt „{name}“ bietet das Modell „{model}“ nicht mehr an ({}/v1/models).",
            endpoint.base_url
        )));
    }
    Ok(LocalBackend {
        base_url: endpoint.base_url.clone(),
        model: model.to_owned(),
        context_window: selected.context_window,
        has_vision: selected.has_vision,
        key_variable: endpoint.key_variable.clone(),
    })
}

/// Setzt die Umgebung des eigenen Agenten: Adresse, Fenster, Bilder und den Schlüssel in
/// `VERWALTER_AGENT_API_KEY`, nur wenn die Variable des Endpunkts nicht leer ist (V9). Der Wert geht
/// nie auf die Kommandozeile.
pub fn apply(command: &mut Command, backend: &LocalBackend) {
    apply_with(command, backend, |name: &str| env::var(name).ok());
}

/// Wie `apply`, mit der Umgebung als Funktion (Tests).
pub fn apply_with(
    command: &mut Command,
    backend: &LocalBackend,
    lookup: impl Fn(&str) -> Option<String>,
) {
    command
        .env(standalone::BASE_URL_VARIABLE, &backend.base_url)
        .env(
            standalone::CONTEXT_WINDOW_VARIABLE,
            backend.context_window.to_string(),
        )
        .env(
            standalone::VISION_VARIABLE,
            if backend.has_vision { "1" } else { "0" },
        );
    match query::bearer_from(backend.key_variable.as_deref(), lookup) {
        Some(key) => command.env(standalone::API_KEY_VARIABLE, key),
        // Ein geerbter Wert gehörte zu keinem Endpunkt.
        None => command.env_remove(standalone::API_KEY_VARIABLE),
    };
}
