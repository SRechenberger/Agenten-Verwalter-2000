//! Die Typen der Session-Dateien über die Tauri-Grenze (ADR 091, Nachtrag Stufe 2). Feldnamen wie im
//! Upstream-Typ, damit die Oberfläche sie übernehmen kann.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::artifacts::model::ArtifactKind;

// Woher eine Datei der Liste kommt; die Reihenfolge der Varianten ist die der Liste.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SessionFileOrigin {
    Scratchpad,
    CliScratchpad,
    Elsewhere,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionFile {
    // Absolut und nativ: `filesystem::display_path` des kanonischen Pfads.
    pub path: String,
    // Bei den Scratchpad-Orten relativ zur Wurzel mit `/` (leer: die Wurzel selbst), bei `elsewhere`
    // der absolute Elternordner, nativ.
    pub folder: String,
    pub name: String,
    pub origin: SessionFileOrigin,
    // Der Agent hat die Datei geschrieben (`session_files`).
    pub written: bool,
    // Der Agent hat die Datei in einer Antwort genannt (`session_links`).
    pub linked: bool,
    // serde schreibt eine JSON-Zahl, kein `bigint`; bis 2^53 Bytes ist sie in TypeScript genau.
    #[ts(type = "number")]
    pub bytes: u64,
    // Letzte Änderung in ms seit 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub modified_at: Option<f64>,
    pub kind: ArtifactKind,
    // Bild, Video, Ton oder PDF: das zeigt der Betrachter.
    pub viewer: bool,
    // Das Standardprogramm darf sie nicht öffnen (`artifacts::is_program_locked`).
    pub executable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionFileGroup {
    pub session_id: String,
    pub number: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scratchpad_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cli_scratchpad_dir: Option<String>,
    // Nach Ort, dann Ordner, dann Name.
    pub files: Vec<SessionFile>,
    pub truncated: bool,
    // Je Ort, der sich nicht lesen ließ, ein Satz.
    pub errors: Vec<String>,
}

// Die anfragende Session steht zuerst, danach die übrigen nach Nummer absteigend; eine Gruppe ohne
// Dateien und ohne Fehler fehlt.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionFilesListing {
    pub groups: Vec<SessionFileGroup>,
}
