//! Typen der Endpunkte über die Tauri-Grenze (ADR 083, Vertrag V-E).
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Welcher Server hinter der Adresse läuft; sie bestimmt, wie „Modelle abfragen“ fragt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum EndpointKind {
    Vllm,
    Ollama,
    LmStudio,
    Other,
}

/// Ein ausgewähltes Modell eines Endpunkts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EndpointModel {
    pub id: String,
    /// Ganzzahlig, größer als 0.
    pub context_window: u32,
    pub has_vision: bool,
    pub has_tools: bool,
}

/// Ein Endpunkt aus den Einstellungen; die Liste kommt in der Reihenfolge der Anlage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Endpoint {
    /// UUID.
    pub id: String,
    /// Getrimmt, 1 bis 40 Zeichen, ohne „/“, ohne Beachtung der Schreibweise eindeutig.
    pub name: String,
    pub kind: EndpointKind,
    /// `http(s)://…`, ohne „/v1“ und ohne „/“ am Ende.
    pub base_url: String,
    /// Name einer Umgebungsvariable mit dem Schlüssel, nie der Wert.
    pub key_variable: Option<String>,
    /// `None` = unbegrenzt, sonst mindestens 1.
    pub max_agents: Option<u32>,
    /// Die ausgewählten Modelle, null bis 50.
    pub models: Vec<EndpointModel>,
}

/// Eingabe für Anlegen und Ändern: wie `Endpoint` ohne `id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EndpointInput {
    pub name: String,
    pub kind: EndpointKind,
    pub base_url: String,
    pub key_variable: Option<String>,
    pub max_agents: Option<u32>,
    pub models: Vec<EndpointModel>,
}

/// Ein Modell, wie der Server es meldet. `None` heißt: der Server sagt es nicht, der Nutzer setzt es.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct QueriedModel {
    pub id: String,
    pub context_window: Option<u32>,
    pub has_vision: Option<bool>,
    pub has_tools: Option<bool>,
    pub warning: Option<String>,
}

/// Antwort von „Modelle abfragen“. Ein Fehler ist kein Command-Fehler: `error` ist ein Satz mit
/// Adresse (und Statuscode), die Liste ist dann leer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ModelQuery {
    pub models: Vec<QueriedModel>,
    pub error: Option<String>,
}

/// Endpunkt und Modell, die eine Session, Station oder ein Typ nutzt. Verwender kommen mit `anbieter`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EndpointChoice {
    pub endpoint_id: String,
    pub model: String,
}

impl From<&Endpoint> for EndpointInput {
    fn from(endpoint: &Endpoint) -> EndpointInput {
        EndpointInput {
            name: endpoint.name.clone(),
            kind: endpoint.kind,
            base_url: endpoint.base_url.clone(),
            key_variable: endpoint.key_variable.clone(),
            max_agents: endpoint.max_agents,
            models: endpoint.models.clone(),
        }
    }
}
