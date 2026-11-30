//! Regeln für Name, Adresse, Schlüsselvariable, Grenze und Modelle eines Endpunkts (ADR 083). Eine
//! Verletzung ist ein Satz in `CommandError::Endpoint`; gespeichert ist dann nichts.
use super::model::{Endpoint, EndpointInput};
use crate::error::CommandError;

pub const MAX_NAME_CHARS: usize = 40;
pub const MAX_MODELS: usize = 50;

fn refused(message: impl Into<String>) -> CommandError {
    CommandError::Endpoint(message.into())
}

/// Vergleichsschlüssel für Namen: getrimmt, ohne Beachtung der Schreibweise.
pub fn name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Prüft die Eingabe gegen die übrigen Endpunkte (`own_id`: der, der geändert wird) und gibt sie
/// bereinigt zurück: Name getrimmt, Adresse ohne „/“ am Ende und ohne „/v1“, leere Variable als `None`.
pub fn validate(
    input: &EndpointInput,
    existing: &[Endpoint],
    own_id: Option<&str>,
) -> Result<EndpointInput, CommandError> {
    let mut input = input.clone();
    input.name = input.name.trim().to_owned();
    let length = input.name.chars().count();
    if length == 0 || length > MAX_NAME_CHARS {
        return Err(refused(format!(
            "Der Name braucht 1 bis {MAX_NAME_CHARS} Zeichen."
        )));
    }
    if input.name.contains('/') {
        return Err(refused(
            "Der Name darf kein „/“ enthalten: „<Endpunkt>/<Modell>“ trennt dort.",
        ));
    }
    let key = name_key(&input.name);
    if existing
        .iter()
        .any(|other| Some(other.id.as_str()) != own_id && name_key(&other.name) == key)
    {
        return Err(refused(format!(
            "Es gibt schon einen Endpunkt „{}“ (ohne Beachtung der Schreibweise).",
            input.name
        )));
    }
    input.base_url = normalize_url(&input.base_url)?;
    input.key_variable = match input.key_variable.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(name) if is_variable_name(name) => Some(name.to_owned()),
        Some(name) => {
            return Err(refused(format!(
                "„{name}“ ist kein Name einer Umgebungsvariable (Buchstaben, Ziffern und „_“, nicht mit einer Ziffer am Anfang). Der Wert der Variable gehört nicht hierher."
            )));
        }
    };
    if input.max_agents == Some(0) {
        return Err(refused(
            "Die Grenze der Agenten braucht mindestens 1; leer heißt unbegrenzt.",
        ));
    }
    if input.models.len() > MAX_MODELS {
        return Err(refused(format!(
            "Höchstens {MAX_MODELS} Modelle je Endpunkt."
        )));
    }
    for (index, model) in input.models.iter().enumerate() {
        if model.id.trim().is_empty() {
            return Err(refused("Ein Modell braucht eine Kennung."));
        }
        if model.context_window == 0 {
            return Err(refused(format!(
                "Das Modell „{}“ braucht ein Kontextfenster über 0.",
                model.id
            )));
        }
        if input.models[..index]
            .iter()
            .any(|other| other.id == model.id)
        {
            return Err(refused(format!(
                "Das Modell „{}“ steht doppelt da.",
                model.id
            )));
        }
    }
    Ok(input)
}

/// `http(s)://host…` ohne „/“ am Ende; ein angehängtes „/v1“ fällt weg, denn der Verwalter hängt
/// seine Pfade selbst an.
pub(crate) fn normalize_url(raw: &str) -> Result<String, CommandError> {
    let mut url = raw.trim().trim_end_matches('/');
    if let Some(stripped) = url.strip_suffix("/v1") {
        url = stripped.trim_end_matches('/');
    }
    let host = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"));
    match host {
        Some(host) if !host.is_empty() && !host.contains(char::is_whitespace) => Ok(url.to_owned()),
        _ => Err(refused(
            "Die Adresse muss mit http:// oder https:// beginnen und einen Rechner nennen.",
        )),
    }
}

fn is_variable_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
