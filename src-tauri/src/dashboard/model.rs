//! Typen des Dashboards (ADR 071): die Ansicht, die über die Tauri-Grenze geht, und die
//! Momentaufnahme aus einfachen Daten, aus der `build` sie ableitet.
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::agents::event::{ChatEntry, QuestionKind};
use crate::implementation::model::StationState;
use crate::sessions::model::{PauseReason, ReleaseRelay, SessionStatus};
use crate::worktrees::model::WorktreeCard;

// Die Art einer Karte; die Reihenfolge der Varianten ist nicht die Reihenfolge der Ansicht
// (`mod.rs`, `level`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum DashboardTaskKind {
    Question,
    Permission,
    SessionTool,
    Blocked,
    Asks,
    Requests,
    Review,
    Answer,
    PlanChange,
    CancelRequest,
    ByYou,
    ReturnsExhausted,
    MasterMissing,
    Error,
    Paused,
    Ready,
    Done,
    // Ein Worktree braucht den Nutzer: „Worktree freigeben?“ oder „Plattenplatz knapp“ (ADR 093).
    Worktree,
}

impl DashboardTaskKind {
    /// Alle Arten (für die Rollen eines Klangpakets, Taiga 368); eine neue Art gehört hierher und in `name`.
    pub const ALL: [DashboardTaskKind; 18] = [
        DashboardTaskKind::Question,
        DashboardTaskKind::Permission,
        DashboardTaskKind::SessionTool,
        DashboardTaskKind::Blocked,
        DashboardTaskKind::Asks,
        DashboardTaskKind::Requests,
        DashboardTaskKind::Review,
        DashboardTaskKind::Answer,
        DashboardTaskKind::PlanChange,
        DashboardTaskKind::CancelRequest,
        DashboardTaskKind::ByYou,
        DashboardTaskKind::ReturnsExhausted,
        DashboardTaskKind::MasterMissing,
        DashboardTaskKind::Error,
        DashboardTaskKind::Paused,
        DashboardTaskKind::Ready,
        DashboardTaskKind::Done,
        DashboardTaskKind::Worktree,
    ];

    /// Der Name, wie er in der Kennung einer Karte steht (gleich dem Namen in der Ansicht).
    pub fn name(self) -> &'static str {
        match self {
            DashboardTaskKind::Question => "question",
            DashboardTaskKind::Permission => "permission",
            DashboardTaskKind::SessionTool => "sessionTool",
            DashboardTaskKind::Blocked => "blocked",
            DashboardTaskKind::Asks => "asks",
            DashboardTaskKind::Requests => "requests",
            DashboardTaskKind::Review => "review",
            DashboardTaskKind::Answer => "answer",
            DashboardTaskKind::PlanChange => "planChange",
            DashboardTaskKind::CancelRequest => "cancelRequest",
            DashboardTaskKind::ByYou => "byYou",
            DashboardTaskKind::ReturnsExhausted => "returnsExhausted",
            DashboardTaskKind::MasterMissing => "masterMissing",
            DashboardTaskKind::Error => "error",
            DashboardTaskKind::Paused => "paused",
            DashboardTaskKind::Ready => "ready",
            DashboardTaskKind::Done => "done",
            DashboardTaskKind::Worktree => "worktree",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DashboardTask {
    // Stabil über Aufrufe: `<Art>:<Session|Umsetzung>[:<Station|Anfrage>]`.
    pub id: String,
    pub kind: DashboardTaskKind,
    // Genau bei `question`, `permission` und `sessionTool`.
    pub blocking: bool,
    // Ab wann der Zustand gilt, ms seit der Epoche wie `lastActivityAt`.
    pub since: f64,
    pub title: String,
    pub project_id: String,
    pub project_name: String,
    pub group_name: Option<String>,
    pub session_id: Option<String>,
    pub session_number: Option<u32>,
    pub session_title: Option<String>,
    pub implementation_id: Option<String>,
    pub implementation_name: Option<String>,
    pub station_id: Option<String>,
    // „<Lane> · <Stufe>“.
    pub station_label: Option<String>,
    pub request_id: Option<String>,
    // Der Chat-Eintrag der offenen Anfrage, sonst `null`.
    pub entry: Option<ChatEntry>,
    // `byYou` und `ready` einer gehaltenen Befehls-Station: vom Master freigegeben.
    pub released: bool,
    // Nur bei einer offenen Freigabe im Sprint (Taiga 436): bei wem sie liegt und warum. `default`: Ein
    // älterer Host schickt es nicht.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub release_relay: Option<ReleaseRelay>,
    // `done`: „Ja, bitte: <offer>“ geht als Nachricht des Nutzers hinaus (ADR 077). `default`: Ein älterer
    // Host schickt die drei Felder nicht.
    #[serde(default)]
    pub offer: Option<String>,
    // `review`: ein Artefaktpfad oder eine https-Adresse.
    #[serde(default)]
    pub link: Option<String>,
    // Der Agent hat die Karte mit `verwalter_notify_user` gemeldet; ohne Aufruf bleibt es bei `answer`.
    #[serde(default)]
    pub reported: bool,
    // Wann der Nutzer die Karte zuletzt gesehen hat, ms seit der Epoche; `null`: nie. Ungelesen heißt
    // `seenAt == null || seenAt < since` (`is_unread`). `default`: Ein älterer Host schickt es nicht.
    #[serde(default)]
    pub seen_at: Option<f64>,
    // `error`: der Grund des Fehlers der Station (Nachricht, Befehl), unter dem Titel. `default`: Ein
    // älterer Host schickt ihn nicht.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub detail: Option<String>,
    // `worktree`: der Inhalt der Karte (ADR 093). `default`: Ein älterer Host schickt ihn nicht.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub worktree: Option<WorktreeCard>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum DashboardFlowState {
    Running,
    WaitsForYou,
    WaitsForMaster,
    Error,
    Done,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DashboardFlow {
    pub implementation_id: String,
    pub name: String,
    pub project_id: String,
    pub project_name: String,
    pub state: DashboardFlowState,
    pub stations_done: u32,
    pub stations_total: u32,
    // Zahl der Karten dieser Umsetzung.
    pub open: u32,
    // Ordnet beim Gast eigene und entfernte Abläufe gemeinsam (`sort_flows`); die Ansicht zeigt sie
    // nicht. `default`: Ein älterer Host schickt sie nicht.
    #[serde(default)]
    #[ts(skip)]
    pub last_activity_at: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum DashboardSessionState {
    Running,
    Asking,
    WaitsForYou,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DashboardSession {
    pub session_id: String,
    pub number: u32,
    pub title: String,
    pub project_id: String,
    pub project_name: String,
    pub state: DashboardSessionState,
    // Wie bei `DashboardFlow` (`sort_sessions`).
    #[serde(default)]
    #[ts(skip)]
    pub last_activity_at: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DashboardView {
    pub tasks: Vec<DashboardTask>,
    pub flows: Vec<DashboardFlow>,
    pub sessions: Vec<DashboardSession>,
}

/// Die Art, die der Agent mit `verwalter_notify_user` meldet (Spalte `answer_kind`, ADR 077).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerKind {
    Asks,
    Requests,
    Done,
    Review,
    Blocked,
}

impl AnswerKind {
    /// Der gespeicherte Text (Spalte `answer_kind`).
    pub fn text(self) -> &'static str {
        match self {
            AnswerKind::Asks => "asks",
            AnswerKind::Requests => "requests",
            AnswerKind::Done => "done",
            AnswerKind::Review => "review",
            AnswerKind::Blocked => "blocked",
        }
    }

    /// Aus dem gespeicherten Text; ein unbekannter Wert gilt als nicht gemeldet.
    pub fn from_text(text: &str) -> Option<AnswerKind> {
        match text {
            "asks" => Some(AnswerKind::Asks),
            "requests" => Some(AnswerKind::Requests),
            "done" => Some(AnswerKind::Done),
            "review" => Some(AnswerKind::Review),
            "blocked" => Some(AnswerKind::Blocked),
            _ => None,
        }
    }
}

// Ab hier die Momentaufnahme: einfache Daten ohne Tauri-Typen, gelesen in einem Durchgang.

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub projects: Vec<ProjectFacts>,
    pub sessions: Vec<SessionFacts>,
    pub flows: Vec<FlowFacts>,
    /// Kennung der Karte → Zeitpunkt, an dem sie zuletzt gesehen wurde (Tabelle `dashboard_seen`).
    pub seen: HashMap<String, f64>,
    /// Die Karten der Worktrees, fertig berechnet (Git und Platzmessung gehören nicht in `build`).
    pub worktrees: Vec<WorktreeCardFacts>,
}

/// Eine Karte `worktree`: Kennung `worktree:<Vorhaben>:release:<Nummer>` oder
/// `worktree:<Vorhaben>:disk:<Dateisystem>`. Das Vorhaben kann archiviert sein (die Karte „Worktree
/// freigeben?“ bleibt für sie).
#[derive(Debug, Clone)]
pub struct WorktreeCardFacts {
    pub id: String,
    pub project: ProjectFacts,
    pub since: f64,
    pub title: String,
    pub detail: Option<String>,
    pub card: WorktreeCard,
}

/// Ein eigenes, nicht archiviertes Vorhaben.
#[derive(Debug, Clone)]
pub struct ProjectFacts {
    pub id: String,
    pub name: String,
    pub group_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SessionFacts {
    pub id: String,
    pub number: u32,
    pub title: String,
    pub project_id: String,
    /// Umsetzung, deren Station die Session ist.
    pub station_of: Option<String>,
    /// Roher Status: `Completed` auch mit wartendem Subagenten.
    pub status: SessionStatus,
    pub awaits_script: bool,
    pub awaits_subagent: bool,
    pub last_activity_at: f64,
    /// Seit wann die Session ruht (Pause); sonst die letzte Aktivität.
    pub idle_since: f64,
    pub pause_reason: Option<PauseReason>,
    /// Die Uhrzeit der Rücksetzung des Kontingents, schon als Text.
    pub resets_text: Option<String>,
    pub answer_at: Option<f64>,
    pub answer_excerpt: Option<String>,
    pub answer_kind: Option<AnswerKind>,
    /// Der gespeicherte Text der Spalte `answer_line`: die Zeile, mit Angebot oder Verweis ein Objekt
    /// (`notify::from_stored`).
    pub answer_line: Option<String>,
    pub dismissed_at: Option<f64>,
    pub requests: Vec<RequestFacts>,
}

/// Eine offene Anfrage einer Session, älteste zuerst.
#[derive(Debug, Clone)]
pub struct RequestFacts {
    pub request_id: String,
    pub kind: QuestionKind,
    pub since: f64,
    pub title: String,
    pub entry: Option<ChatEntry>,
}

#[derive(Debug, Clone)]
pub struct FlowFacts {
    pub id: String,
    pub name: String,
    pub project_id: String,
    pub finished_at: Option<f64>,
    pub cancelled_at: Option<f64>,
    pub last_activity_at: f64,
    pub stations_done: u32,
    pub stations_total: u32,
    pub master_missing: bool,
    pub pending_change: Option<PendingFacts>,
    pub pending_cancel: Option<PendingFacts>,
    pub stations: Vec<StationFacts>,
}

/// Ein Vorschlag oder eine Anfrage einer Session an eine Umsetzung.
#[derive(Debug, Clone)]
pub struct PendingFacts {
    pub at: f64,
    pub session_id: String,
    pub session_number: u32,
}

#[derive(Debug, Clone)]
pub struct StationFacts {
    pub id: String,
    /// „<Lane> · <Stufe>“.
    pub label: String,
    pub by_user: bool,
    pub state: StationState,
    /// Zustand der Session einer fertigen oder gemeldeten Station (`StationView::live`).
    pub live: Option<StationState>,
    pub restarting: bool,
    pub starts_automatically: bool,
    pub session_id: Option<String>,
    pub reported_at: Option<f64>,
    pub returns_left: u32,
    pub released: bool,
    /// Eine Befehls-Station, die der Halt im Sprint festhält (`SessionRegistry::holds_commands`).
    pub command_held: bool,
    /// Die offene Freigabe der Station im Sprint.
    pub release_relay: Option<ReleaseRelay>,
    /// Der Grund eines Fehlers der Station (`StationView::start_error`).
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_without_a_detail_leaves_the_field_out_of_the_json() {
        let older_host = serde_json::json!({
            "id": "error:s", "kind": "error", "blocking": false, "since": 1.0, "title": "t",
            "projectId": "p", "projectName": "P", "released": false,
        });
        let task: DashboardTask = serde_json::from_value(older_host).expect("Karte");
        assert_eq!(task.detail, None);
        let json = serde_json::to_value(&task).expect("json");
        assert!(json.get("detail").is_none(), "detail fehlt statt null");
    }
}
