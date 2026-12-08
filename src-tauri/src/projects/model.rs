//! Typen, die ein Vorhaben über die Tauri-Grenze beschreiben.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::behavior::BehaviorOverrides;
use crate::remote::model::ProjectAccess;
use crate::session_tools::model::SelfRelease;
use crate::sessions::model::SessionSummary;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub created_at: f64,
    /// Namen der Repositories in Positions-Reihenfolge; für alle Sessions des Vorhabens gleich.
    pub repository_names: Vec<String>,
    pub self_release: SelfRelease,
    /// Gruppe in der Leiste; `None` = ohne Gruppe.
    pub group_id: Option<String>,
    /// Wem das Vorhaben aus Sicht dieser Instanz gehört (ADR 059).
    #[serde(default)]
    pub access: ProjectAccess,
    // Stufe in der globalen Warteschlange (ADR 068); ein älterer Host schickt sie nicht.
    #[serde(default)]
    pub priority: ProjectPriority,
    /// Platz in der Leiste, kleiner = weiter oben (Taiga 101); ein älterer Host schickt ihn nicht.
    /// Entfernte Vorhaben stehen beim Gast hinter den eigenen (`guest_view`).
    #[serde(default)]
    pub position: i32,
    // Regeln dieses Vorhabens (ADR 092); `None` erbt alles von den globalen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub behavior: Option<BehaviorOverrides>,
}

// Priorität eines Vorhabens in der globalen Warteschlange (ADR 068): hoch rückt vor normal vor
// niedrig nach; `Paused` (Taiga 288) kommt zuletzt und hält alle Wartenden des Vorhabens im Tor. Die
// Reihenfolge der Varianten ist die Rangfolge.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS,
)]
#[serde(rename_all = "lowercase")]
pub enum ProjectPriority {
    High,
    #[default]
    Normal,
    Low,
    Paused,
}

/// Eine Gruppe von Vorhaben; die Liste kommt in Anlegereihenfolge.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectGroup {
    pub id: String,
    pub name: String,
    /// Der Kopf ist eingeklappt; bleibt über den Neustart erhalten.
    pub collapsed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCreated {
    pub project: ProjectSummary,
    pub session: SessionSummary,
}
