//! Typen, die einen Sprint über die Tauri-Grenze beschreiben (ADR 084).
use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;

use crate::agents::event::{Effort, ModelId};

// „Handstationen“ eines Sprints (ADR 084, Nachtrag 2026-12-09): Was geschieht mit einer vom Master
// freigegebenen Station „durch dich“ oder Befehls-Station? `forward` gibt sie an den Nutzer weiter
// (Standard), `confirm` lässt der Sprint-Master bestätigen. In der Datenbank liegt der serde-Text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum HandStations {
    #[default]
    Forward,
    Confirm,
}

// Ein Sprint: eine Ebene über allen Vorhaben mit eigenem Workspace. Sein Master ist eine Session ohne
// Vorhaben, sein Plan eine Umsetzung ohne Vorhaben. `startsOn` und `endsOn` (YYYY-MM-DD) dienen nur der
// Anzeige; `createdAt`, `finishedAt` und `cancelledAt` sind Zeiten nach RFC 3339.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Sprint {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub starts_on: Option<String>,
    pub ends_on: Option<String>,
    pub parallel_max: Option<u32>,
    pub hand_stations: HandStations,
    pub paused: bool,
    pub started: bool,
    pub workspace: String,
    pub master_session_id: Option<String>,
    pub implementation_id: Option<String>,
    pub created_at: String,
    pub finished_at: Option<String>,
    pub cancelled_at: Option<String>,
}

// Eingabe von `sprint_create`: Sprint und Planungsauftrag des Sprint-Masters mit Modell und Denkaufwand.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SprintInput {
    pub title: String,
    pub goal: String,
    pub starts_on: Option<String>,
    pub ends_on: Option<String>,
    pub parallel_max: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hand_stations: Option<HandStations>,
    pub task: String,
    pub model: ModelId,
    pub effort: Effort,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SprintCreated {
    pub sprint: Sprint,
    pub session_id: String,
}

// Änderung von `sprint_update`: Ein fehlendes Feld bleibt, wie es ist; `null` leert ein nullbares Feld.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SprintPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub goal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "string | null")]
    pub starts_on: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "string | null")]
    pub ends_on: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number | null")]
    pub parallel_max: Option<Option<u32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub hand_stations: Option<HandStations>,
}

/// Liest `SprintPatch`; eigener Typ, weil ts-rs `deserialize_with` nicht lesen kann.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredPatch {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    goal: Option<String>,
    #[serde(default, deserialize_with = "present")]
    starts_on: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    ends_on: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    parallel_max: Option<Option<u32>>,
    #[serde(default)]
    hand_stations: Option<HandStations>,
}

impl<'de> Deserialize<'de> for SprintPatch {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let stored = StoredPatch::deserialize(deserializer)?;
        Ok(SprintPatch {
            title: stored.title,
            goal: stored.goal,
            starts_on: stored.starts_on,
            ends_on: stored.ends_on,
            parallel_max: stored.parallel_max,
            hand_stations: stored.hand_stations,
        })
    }
}

/// Ein vorhandenes Feld, auch `null`, ist `Some`; nur ein fehlendes bleibt über `default` `None`.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}
