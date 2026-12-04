//! Typen, die den Hintergrund einer Session über die Tauri-Grenze beschreiben.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::artifacts::model::ArtifactKind;
use crate::runs::model::RunProgress;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum BackgroundKind {
    /// Bash-Aufruf des Hauptagenten im Vordergrund.
    Command,
    /// Bash mit `run_in_background` oder ein Vordergrund-Befehl nach seinem Zeitlimit.
    Process,
    /// Aufruf des Werkzeugs `Agent`.
    Subagent,
}

/// `Interrupted`: der Agent-Prozess endete, während der Eintrag lief. Er kann trotzdem
/// weitergelaufen sein — deshalb gibt es bewusst kein „nicht ausgeführt“.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum BackgroundState {
    Running,
    Completed,
    Failed,
    /// Von der App angehalten.
    Stopped,
    Interrupted,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SubagentStep {
    pub tool: String,
    pub target: String,
    // Textschritt: der Zwischentext des Subagenten (höchstens 2000 Zeichen); dann sind `tool` und `target` leer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<String>,
    // Zeitpunkt des Schritts, Millisekunden seit der Epoche; ältere Schritte haben keinen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub at: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundItem {
    /// `task_id` bei Prozess und Subagent, `tool_use_id` beim Befehl.
    pub id: String,
    /// Verbindet den Eintrag mit der Werkzeug-Zeile im Chat.
    pub tool_use_id: String,
    pub kind: BackgroundKind,
    pub state: BackgroundState,
    /// Der Befehl (Befehl, Prozess) bzw. die Aufgabe (Subagent).
    pub title: String,
    /// Millisekunden seit der Epoche.
    pub started_at: f64,
    pub ended_at: Option<f64>,
    pub exit_code: Option<i32>,
    pub url: Option<String>,
    pub output_file: Option<String>,
    pub subagent_type: Option<String>,
    /// Modell-ID, wie die Kommandozeile sie meldet.
    pub model: Option<String>,
    pub tool_uses: u32,
    /// Höchstens die letzten 200; ältere fallen weg.
    pub steps: Vec<SubagentStep>,
    pub result: Option<String>,
    // Vorgang der Kommandozeile zu einem Befehl; bei Prozess und Subagent steht er in `id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub task_id: Option<String>,
    // Was der Befehl bewirkt, in den Worten des Agenten; `title` bleibt der Befehl.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
    // Schätzung der Dauer beim Start, aus früheren Läufen; Millisekunden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub expected_ms: Option<f64>,
    // Fortschritt, solange der Befehl läuft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub progress: Option<RunProgress>,
    // Wann `progress` zuletzt wechselte, Millisekunden seit der Epoche. Eigenes Feld statt Teil von
    // `RunProgress`, das für den Vergleich `Eq` ableitet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub progress_at: Option<f64>,
    // Letzte Ausgabezeile, höchstens 160 Zeichen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_line: Option<String>,
}

impl BackgroundItem {
    pub fn is_running(&self) -> bool {
        self.state == BackgroundState::Running
    }

    /// Gehört der Vorgang `task_id` zu diesem Eintrag — als eigene `id` oder als Vorgang eines
    /// Befehls, auch eines, der in den Hintergrund gewandert ist.
    pub fn matches_task(&self, task_id: &str) -> bool {
        self.id == task_id || self.task_id.as_deref() == Some(task_id)
    }

    /// Die Kennung, unter der die Kommandozeile den Vorgang führt.
    pub fn task_ref(&self) -> &str {
        self.task_id.as_deref().unwrap_or(&self.id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionBackground {
    /// Nach `started_at` aufsteigend.
    pub items: Vec<BackgroundItem>,
    pub scratchpad_dir: Option<String>,
}

/// Textvorschau einer Ausgabe oder Datei. `missing`: die Datei gibt es (noch) nicht;
/// `binary`: sie enthält ein NUL-Byte, `text` bleibt dann leer.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TextPreview {
    pub text: String,
    pub truncated: bool,
    pub missing: bool,
    pub binary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ScratchpadEntry {
    /// Relativ zum Scratchpad, mit `/` getrennt.
    pub path: String,
    pub is_dir: bool,
    /// serde schreibt eine JSON-Zahl, kein `bigint`; bis 2^53 Bytes ist sie in TypeScript genau.
    #[ts(type = "number")]
    pub size_bytes: u64,
    pub modified_ms: f64,
    /// `true`: „Mit Standardprogramm öffnen“ ist gesperrt (`artifacts::is_program_locked` am
    /// kanonischen Ziel, ADR 091); für Ordner `false`.
    #[serde(default)]
    pub executable: bool,
    /// Typ der Datei aus der Endung ihres kanonischen Ziels (`artifacts::kind_of`); für Ordner `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<ArtifactKind>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ScratchpadListing {
    /// `None`, solange der Agent der Session noch nie lief.
    pub dir: Option<String>,
    pub entries: Vec<ScratchpadEntry>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundChangedEvent {
    pub session_id: String,
}
