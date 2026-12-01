//! Umzug der alten Betriebsarten (ADR 083, A2): Stand die Betriebsart auf Autark (`standalone`) oder
//! Claude Code + LM Studio (`claudeCodeLocal`), legt der erste Start nach dem Update den Endpunkt
//! „LM Studio“ an, setzt ihn mit dem bisherigen lokalen Modell als Standard, trägt ihn bei allen
//! vorhandenen Sessions ein und stellt die Betriebsart auf Claude. Einmal, gemerkt in `settings`.
use std::collections::HashMap;

use rusqlite::params;

use super::model::{EndpointChoice, EndpointInput, EndpointKind, EndpointModel, QueriedModel};
use super::validate::{name_key, normalize_url};
use crate::db::{Database, endpoints as endpoint_rows, settings as setting_rows};
use crate::error::CommandError;
use crate::settings::{KEY_DEFAULT_ENDPOINT, KEY_LOCAL_MODEL, KEY_OPERATING_MODE};

/// Gesetzt, sobald der Umzug gelaufen ist, gleich mit welchem Ergebnis.
const KEY_DONE: &str = "endpoint_migration";
const OLD_MODES: [&str; 2] = ["standalone", "claudeCodeLocal"];
pub const ENDPOINT_NAME: &str = "LM Studio";
/// Adresse von LM Studio wie bisher (`VERWALTER_LMSTUDIO_URL`, sonst der Standard).
pub const URL_VARIABLE: &str = "VERWALTER_LMSTUDIO_URL";
const DEFAULT_URL: &str = "http://localhost:1234";
/// Fenster, wenn LM Studio beim Umzug nicht antwortet oder das Modell nicht kennt.
pub const FALLBACK_WINDOW: u32 = 32_768;

/// Ergebnis für das Protokoll beim Start; `None`, wenn nichts umzuziehen war.
#[derive(Debug, PartialEq, Eq)]
pub struct Migrated {
    pub choice: Option<EndpointChoice>,
    /// Satz, wenn das Fenster der Ersatzwert ist.
    pub warning: Option<String>,
}

/// Beim Start vor dem Laden der Sessions. `lookup` liest die Umgebung (Tests geben eine eigene).
pub fn run(
    database: &Database,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Option<Migrated>, CommandError> {
    let stored: HashMap<String, String> =
        database.with(|connection| setting_rows::read_all(connection))?;
    if stored.contains_key(KEY_DONE) {
        return Ok(None);
    }
    let was_local = stored
        .get(KEY_OPERATING_MODE)
        .is_some_and(|mode: &String| OLD_MODES.contains(&mode.as_str()));
    if !was_local {
        database.with(|connection| setting_rows::write(connection, KEY_DONE, "1"))?;
        return Ok(None);
    }
    let base_url = lookup(URL_VARIABLE)
        .map(|url: String| url.trim().to_owned())
        .filter(|url: &String| !url.is_empty())
        .and_then(|url: String| normalize_url(&url).ok())
        .unwrap_or_else(|| DEFAULT_URL.to_owned());
    let model = stored
        .get(KEY_LOCAL_MODEL)
        .map(|text: &String| text.trim().to_owned())
        .filter(|text: &String| !text.is_empty());
    // Vor jeder Sperre: höchstens 5 s.
    let (window, has_vision, warning) = match &model {
        Some(id) => window_of(&base_url, id),
        None => (FALLBACK_WINDOW, false, None),
    };
    let models: Vec<EndpointModel> = model
        .iter()
        .map(|id: &String| EndpointModel {
            id: id.clone(),
            context_window: window,
            has_vision,
            has_tools: true,
        })
        .collect();
    let endpoint_id = database.with(|connection| {
        // Ein abgebrochener Umzug fand den Endpunkt schon angelegt: weiterverwenden.
        let existing = endpoint_rows::list(connection)?
            .into_iter()
            .find(|endpoint| name_key(&endpoint.name) == name_key(ENDPOINT_NAME));
        match existing {
            Some(endpoint) => {
                let mut input = EndpointInput::from(&endpoint);
                for model in &models {
                    if !input.models.iter().any(|known| known.id == model.id) {
                        input.models.push(model.clone());
                    }
                }
                endpoint_rows::update(connection, &endpoint.id, &input).map(|endpoint| endpoint.id)
            }
            None => {
                let input = EndpointInput {
                    name: ENDPOINT_NAME.to_owned(),
                    kind: EndpointKind::LmStudio,
                    base_url: base_url.clone(),
                    key_variable: None,
                    max_agents: None,
                    models: models.clone(),
                };
                let id = uuid::Uuid::new_v4().to_string();
                endpoint_rows::insert(connection, &id, &input).map(|endpoint| endpoint.id)
            }
        }
    })?;
    let choice = model.map(|model: String| EndpointChoice { endpoint_id, model });
    database.with(|connection| {
        let transaction = connection.transaction()?;
        if let Some(choice) = &choice {
            let text = serde_json::to_string(choice)
                .map_err(|error| CommandError::Internal(error.to_string()))?;
            setting_rows::write(&transaction, KEY_DEFAULT_ENDPOINT, &text)?;
            transaction.execute(
                "UPDATE sessions SET endpoint_id = ?1, endpoint_model = ?2",
                params![choice.endpoint_id, choice.model],
            )?;
        }
        setting_rows::write(&transaction, KEY_OPERATING_MODE, "claude")?;
        setting_rows::write(&transaction, KEY_DONE, "1")?;
        transaction.commit()?;
        Ok(())
    })?;
    Ok(Some(Migrated { choice, warning }))
}

/// Fenster und Bilder aus LM Studio (`/api/v0/models`, wie „Modelle abfragen“); sonst der Ersatzwert
/// mit einem Satz.
fn window_of(base_url: &str, model: &str) -> (u32, bool, Option<String>) {
    let query = super::query_models(EndpointKind::LmStudio, base_url, None);
    let found = query
        .models
        .iter()
        .find(|queried: &&QueriedModel| queried.id == model);
    match found.and_then(|queried: &QueriedModel| queried.context_window.map(|w| (w, queried))) {
        Some((window, queried)) => (window, queried.has_vision.unwrap_or(false), None),
        None => (
            FALLBACK_WINDOW,
            found
                .and_then(|queried| queried.has_vision)
                .unwrap_or(false),
            Some(format!(
                "Umzug auf den Endpunkt „{ENDPOINT_NAME}“: Kontextfenster von „{model}“ unbekannt \
                 ({}), Ersatzwert {FALLBACK_WINDOW} Tokens; prüfe es in den Einstellungen unter \
                 „Endpunkte“.",
                query
                    .error
                    .as_deref()
                    .unwrap_or("LM Studio kennt das Modell nicht")
            )),
        ),
    }
}
