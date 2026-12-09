//! Typen einer Umsetzung über die Tauri-Grenze und die Eingaben der Werkzeuge (ADR 048).
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{command, message};
use crate::agent_types::model::{AgentType, AgentValueSource};
use crate::agent_types::name_key;
use crate::agent_types::validate::MAX_NAME_CHARS as MAX_AGENT_CHARS;
use crate::agents::event::{Attachment, Effort, ModelId};
use crate::db::enum_from_text;
use crate::endpoints::model::EndpointChoice;
use crate::projects::model::ProjectPriority;
use crate::sessions::model::SessionSummary;
use crate::worktrees::model::WorktreeAccess;

pub const MAX_NAME_CHARS: usize = 80;
pub const MAX_SOURCE_CHARS: usize = 300;
pub const MAX_KEY_CHARS: usize = 12;
pub const MAX_TITLE_CHARS: usize = 80;
pub const MAX_DESCRIPTION_CHARS: usize = 500;
pub const MAX_STAGE_CHARS: usize = 40;
pub const MAX_SKILL_CHARS: usize = 40;
pub const MAX_BRIEF_CHARS: usize = 1000;
/// Zusatztext einer Station zum Systemprompt (ADR 060); die Gesamtgrenze von 16 000 prüft der Start.
pub const MAX_PROMPT_CHARS: usize = 4000;
/// Plan-Kennung einer Station (ADR 061), getrimmt.
pub const MAX_PLAN_ID_CHARS: usize = 40;
/// Grund einer Anfrage zum Abbrechen (ADR 066), getrimmt.
pub const MAX_CANCEL_REASON_CHARS: usize = 300;
/// Notiz einer Meldung an den Master (ADR 070), getrimmt.
pub const MAX_NOTE_CHARS: usize = 1000;
/// Nachricht einer Rückgabe (ADR 070), getrimmt.
pub const MAX_RETURN_CHARS: usize = 4000;
/// Das Ergebnis einer Station: bei der Meldung, bei „Erledigt“ und beim Markieren von Hand.
pub const MAX_STATION_RESULT_CHARS: usize = 200;
/// So oft darf der Master eine Meldung zurückgeben; danach entscheidet der Benutzer (ADR 070).
pub const MAX_RETURNS: u32 = 3;

/// Eine neue Rückfrage: die Session und der Lagebericht, der als ungesendeter Anhang an ihr hängt.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct InquiryCreated {
    pub session: SessionSummary,
    pub attachment: Attachment,
}

/// Art der Station (ADR 073): ein Agent, der Benutzer („durch dich“), ein Befehl des Verwalters, eine
/// Nachricht aus einer Vorlage (Nachtrag Taiga 133) oder ein Vorhaben (Sprint-Station, ADR 084).
/// Die Quelle ist `implementation_stations.kind`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum StationKind {
    #[default]
    Agent,
    User,
    Command,
    Message,
    /// Text „Vorhaben“: legt ein Vorhaben an und startet darin seinen Master; nur in der Umsetzung eines
    /// Sprints.
    Project,
}

/// Zustand einer Station, abgeleitet aus ihrer Session; nie gespeichert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum StationState {
    Pending,
    Ready,
    Countdown,
    Starting,
    Running,
    /// Antwort abgegeben, ein Hintergrund-Befehl (etwa der Testlauf) läuft noch; der Agent setzt
    /// fort, sobald er endet. Der Benutzer muss nichts tun.
    WaitsForScript,
    // Pausiert am aufgebrauchten Kontingent, der Zeitgeber von „Automatisch fortsetzen“ ist scharf
    // (ADR 064); der Benutzer muss nichts tun.
    WaitsForQuota,
    Asking,
    WaitsForYou,
    // Gemeldet (ADR 070): Der Master entscheidet; die Station wartet nicht auf den Benutzer.
    Reported,
    Done,
    Error,
    // Der Master hat die gescheiterte Station verworfen (Taiga 426): Sie bleibt mit Fehler und Ausgabe im Plan,
    // zählt aber nicht mehr und startet nie wieder.
    Discarded,
}

impl StationState {
    /// Rang für `ImplementationView::urgency`; höher ist dringender.
    pub fn urgency_rank(self) -> u8 {
        match self {
            StationState::Asking => 7,
            StationState::WaitsForYou => 6,
            StationState::Error => 5,
            StationState::Countdown => 4,
            StationState::Running
            | StationState::WaitsForScript
            | StationState::WaitsForQuota
            | StationState::Reported
            | StationState::Starting => 3,
            StationState::Ready => 2,
            StationState::Pending => 1,
            StationState::Done | StationState::Discarded => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PhaseMark {
    New,
    Moved,
}

// Die Meldung einer Station an ihren Master (ADR 070), solange er nicht entschieden hat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StationReport {
    pub result: String,
    pub note: String,
    pub fix_needed: bool,
    #[ts(type = "number")]
    pub reported_at: f64,
}

/// Die Meldung, wie sie als JSON in `implementation_stations.report` steht: dazu die Übergabenotiz, die
/// erst die Annahme an die Nachfolger weitergibt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredReport {
    pub result: String,
    pub note: String,
    pub fix_needed: bool,
    #[serde(default)]
    pub handoff_note: Option<String>,
    #[serde(default)]
    pub handoff_replace: Vec<(String, String)>,
}

impl StoredReport {
    pub fn handoff(&self) -> Handoff {
        Handoff {
            note: self.handoff_note.clone(),
            replace: self.handoff_replace.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StationView {
    pub id: String,
    pub position: u32,
    pub stage: String,
    pub model: Option<ModelId>,
    // ADR 073: die Art der Station; `by_user` folgt aus ihr (`kind == User`).
    pub kind: StationKind,
    pub by_user: bool,
    pub skill: Option<String>,
    pub brief: String,
    pub session_id: Option<String>,
    pub session_number: Option<u32>,
    pub state: StationState,
    /// Ende des Countdowns, ms seit der Epoche.
    #[ts(type = "number | null")]
    pub starts_at: Option<f64>,
    #[ts(type = "number | null")]
    pub started_at: Option<f64>,
    #[ts(type = "number | null")]
    pub completed_at: Option<f64>,
    pub result: Option<String>,
    /// Text der ersten offenen Rückfrage der Session; nur bei `Asking`.
    pub question: Option<String>,
    /// Laufzeit der Session in ms (abgeschlossene Abschnitte + laufender).
    #[ts(type = "number")]
    pub running_ms: f64,
    // Ab hier ADR 060: die Felder der Station, ihre Auflösung und ein Startfehler.
    pub agent: Option<String>,
    pub effort: Option<Effort>,
    pub prompt: Option<String>,
    // Typ, als der die Station läuft oder laufen wird; nach dem Start der gespeicherte Name.
    pub agent_type: Option<String>,
    // Vor dem Start aufgelöst, unabhängig von der Betriebsart; `None` = allgemeine Regel. Nach dem
    // Start gelten Modell und Denkaufwand der Session.
    pub agent_model: Option<ModelId>,
    pub agent_model_from: Option<AgentValueSource>,
    pub agent_effort: Option<Effort>,
    pub agent_effort_from: Option<AgentValueSource>,
    // Ab hier ADR 083, Station auf einem Endpunkt: das Endpunkt-Modell der Station selbst, vor dem Start das
    // aufgelöste (Station vor Typ, `None` = Claude oder Codex nach der Regel) mit seiner Herkunft, nach dem
    // Start das der Session. `model` und `endpoint` schließen sich aus.
    pub endpoint: Option<EndpointChoice>,
    pub agent_endpoint: Option<EndpointChoice>,
    pub agent_endpoint_from: Option<AgentValueSource>,
    pub start_error: Option<String>,
    // Ab hier ADR 061: Plan-Kennung, Vorgänger als Plan-Kennungen, Nachfolger (abgeleitet) als `id`
    // der Stationen dieser Ansicht, Vorrang, Stufe (längste Kette, Wurzeln 1) und Platz in der
    // Warteschlange (1 = rückt als Nächstes nach).
    pub plan_id: String,
    pub after: Vec<String>,
    pub next: Vec<String>,
    pub priority: i32,
    pub level: u32,
    pub queue_position: Option<u32>,
    // Ab hier ADR 061, Station konfigurierbar: „Automatisch starten“ der Station (`None` = wie die
    // Umsetzung) und der wirksame Wert, „Bei Fehler“ mit der Zahl der Neustarts, „Vorgänger dürfen“,
    // die Änderungen am Auftrag (`brief` bleibt der ursprüngliche) und ob die Station gleich neu
    // startet (Fehler in diesem Lauf der App, Neustarts übrig; ihr Platz bleibt belegt).
    pub auto_start: Option<bool>,
    pub starts_automatically: bool,
    pub on_error: OnError,
    pub restarts: u32,
    pub predecessors_may: PredecessorsMay,
    pub brief_changes: Vec<BriefChange>,
    pub restarting: bool,
    // ADR 064: „Automatisch fortsetzen“ der Station (`None` = wie die Umsetzung) und der wirksame Wert.
    pub auto_resume: Option<bool>,
    pub resumes_automatically: bool,
    // Ab hier ADR 070: die Meldung an den Master (`None` nach einer Rückgabe und vor der ersten), die
    // Rückgaben bisher und die übrigen (3 − `returns`, nie negativ) und ob der Master die Station
    // „durch dich“ freigegeben hat.
    pub report: Option<StationReport>,
    pub returns: u32,
    pub returns_left: u32,
    pub released: bool,
    // Zustand der Session einer fertigen oder gemeldeten Station, solange sie nicht ruht; `state`
    // bleibt, was der Ablauf braucht. `None`: ruht, hat keine Session oder die Station ist weder
    // fertig noch gemeldet.
    pub live: Option<StationState>,
    // Warum die Session pausiert ist; `None`, solange sie nicht pausiert.
    pub pause: Option<StationPause>,
    // Ab hier ADR 073, Befehls-Station: die Schritte der Vorlage, ihr Ordner, die Schritte mit eingesetzten
    // Werten (`{{env:…}}` bleibt stehen; `None`, solange ein Wert fehlt), die letzten Zeilen der Ausgabe und
    // der laufende Schritt (1-basiert). Alle `None` bei einer anderen Art.
    pub command: Option<Vec<String>>,
    pub cwd: Option<String>,
    pub resolved: Option<Vec<String>>,
    pub output: Option<String>,
    pub step: Option<u32>,
    // Ab hier Nachtrag Taiga 133, Station „Nachricht“: Empfänger, Vorlage, zugestellter Text. `None` bei
    // einer anderen Art. Ein Fehler steht in `start_error`.
    pub message: Option<MessageView>,
    // ADR 084, Sprint-Station: das Vorhaben, seine Bindung, sein Fortschritt und der Zustand seines Masters.
    // `None` bei einer anderen Art.
    pub project: Option<ProjectStation>,
    // Ab hier ADR 093: der Worktree aus dem Plan, sein Ordner (aufgelöst, sobald die Station ihn hat, sonst
    // geplant) und worauf die Station wartet („wartet auf Platz: …“, „wartet: <label> schreibt in …“).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub worktree: Option<StationWorktree>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub worktree_path: Option<String>,
    // ADR 094: die Ordner aus dem Plan; `None` ohne Feld.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub folders: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub waits_for: Option<String>,
    // Taiga 426: wann der Master die Station verworfen hat (`state` ist dann `Discarded`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub discarded_at: Option<f64>,
}

/// Das Vorhaben einer Sprint-Station (ADR 084). `child_*` sind gesetzt, sobald die Station es angelegt hat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectStation {
    pub name: String,
    pub repositories: Vec<String>,
    pub group: Option<String>,
    pub priority: ProjectPriority,
    pub child_project_id: Option<String>,
    pub child_master_session_id: Option<String>,
    /// Angenommene von allen Stationen der Umsetzungen des Kind-Vorhabens; `None` ohne Station.
    pub progress: Option<ProjectProgress>,
    /// Zustand der Kind-Master-Session (`SessionStatus` als Text, dazu `asking`, wenn der wartende Master eine
    /// Frage beim Nutzer hat); `None` ohne Master.
    pub master_state: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectProgress {
    pub done: u32,
    pub total: u32,
}

/// Das Vorhaben einer neuen Sprint-Station, wie der Planer es übergibt (`kind: "project"`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInput {
    #[serde(default)]
    pub name: String,
    /// Pfade oder Namen bekannter Repositories (`sprint_context`).
    #[serde(default)]
    pub repositories: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub group: Option<String>,
    /// Als Text, damit ein unbekannter Wert mit seinem Feld gemeldet wird.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "'high' | 'normal' | 'low' | 'paused'")]
    pub priority: Option<String>,
}

// Der Worktree einer Agenten-Station im Plan (ADR 093): genau eines von `path` (Ordner eines aktiven
// Worktrees des Vorhabens) oder `repository` mit `branch` (der Verwalter legt ihn beim Start an, `base` wie
// beim Anlegen). `access` ohne Angabe `write`; ein Worktree hat zu jeder Zeit höchstens einen Schreiber.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StationWorktree {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub access: Option<WorktreeAccess>,
}

impl StationWorktree {
    /// `write` ohne Angabe.
    pub fn access(&self) -> WorktreeAccess {
        self.access.unwrap_or(WorktreeAccess::Write)
    }

    pub fn trimmed(&self) -> StationWorktree {
        let text = |value: &Option<String>| {
            value
                .as_deref()
                .map(str::trim)
                .filter(|value: &&str| !value.is_empty())
                .map(str::to_owned)
        };
        StationWorktree {
            path: text(&self.path),
            repository: text(&self.repository),
            branch: text(&self.branch),
            base: text(&self.base),
            access: self.access,
        }
    }
}

/// Der Satz, wenn eine Station, die keine Agenten-Station ist, `worktree` nennt (ADR 093).
pub(crate) fn worktree_only_at_agents(field: &str) -> String {
    format!(
        "{field}.worktree: nur an Agenten-Stationen, nicht bei by \"{BY_USER}\", \"{BY_COMMAND}\", \"{BY_MESSAGE}\" oder kind \"{KIND_PROJECT}\""
    )
}

/// Die Form des Feldes `folders` (ADR 094): nur an Agenten-Stationen. Ob jeder Eintrag zum Vorhaben gehört,
/// prüft die Registry (`check_station_folders`).
fn check_folders_field(station: &StationInput) -> Result<(), String> {
    if station.folders.is_some() && station.kind() != StationKind::Agent {
        return Err(FOLDERS_ONLY_AT_AGENTS.to_owned());
    }
    Ok(())
}

/// Der Satz, wenn eine Station, die keine Agenten-Station ist, `folders` nennt (ADR 094).
pub(crate) const FOLDERS_ONLY_AT_AGENTS: &str = "Abgelehnt: folders gilt nur für Agenten-Stationen (nicht bei by command, message, you und nicht bei kind project).";

/// Die Form des Feldes `worktree` (ADR 093): nur an Agenten-Stationen, genau eines von `path` (absolut) und
/// `repository` mit `branch`, `base` nur dort. Ob der Ordner und das Repository zum Vorhaben gehören, prüft die
/// Registry (`check_station_worktrees`).
fn check_worktree_field(field: &str, station: &StationInput) -> Result<(), String> {
    let Some(worktree) = station.worktree_spec() else {
        return Ok(());
    };
    if station.kind() != StationKind::Agent {
        return Err(worktree_only_at_agents(field));
    }
    match (&worktree.path, &worktree.repository, &worktree.branch) {
        (Some(path), None, None) => {
            if worktree.base.is_some() {
                return Err(format!(
                    "{field}.worktree.base: nur mit repository und branch"
                ));
            }
            if !std::path::Path::new(path).is_absolute() {
                return Err(format!(
                    "{field}.worktree.path: ein absoluter Ordner, nicht „{path}“"
                ));
            }
            Ok(())
        }
        (None, Some(_), Some(_)) => Ok(()),
        _ => Err(format!(
            "{field}.worktree: genau eines von path oder repository mit branch"
        )),
    }
}

/// Empfänger, Vorlage und zugestellter Text einer Station „Nachricht“.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MessageView {
    /// `master` oder die Plan-Kennung der Station, deren Session die Nachricht bekommt.
    pub to: String,
    pub text: String,
    /// Der Text, wie er zugestellt wurde; `None` vor dem Lauf.
    pub sent: Option<String>,
}

// Grund der Pause einer Session an der Station.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StationPause {
    pub reason: StationPauseReason,
    /// Rücksetzzeit des Kontingents, ms seit der Epoche; nur bei `Quota` und bekannter Zeit.
    #[ts(type = "number | null")]
    pub resets_at: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum StationPauseReason {
    Quota,
    // Vom Benutzer pausiert oder nach dem Neustart der App (ADR 051: dann ist der Grund gelöscht).
    Other,
}

impl StationView {
    /// Der Auftrag samt Änderungen durch Vorgänger, wie die erste Nachricht ihn sendet.
    pub fn effective_brief(&self) -> String {
        effective_brief(&self.brief, &self.brief_changes)
    }
}

// „Bei Fehler“ (ADR 061): Endet die Session der Station mit Fehler, startet der Verwalter sie so oft
// neu, danach wartet sie auf den Benutzer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum OnError {
    #[default]
    Halt,
    RestartOnce,
    RestartUpToThree,
}

impl OnError {
    pub fn max_restarts(self) -> u32 {
        match self {
            OnError::Halt => 0,
            OnError::RestartOnce => 1,
            OnError::RestartUpToThree => 3,
        }
    }
}

// „Vorgänger dürfen“ (ADR 061): was ein Vorgänger per `handoff` am Auftrag der Station tun darf.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PredecessorsMay {
    #[default]
    Append,
    AppendAndChange,
    HandsOff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum BriefChangeKind {
    Append,
    Replace,
}

// Eine Änderung am Auftrag mit Quelle (ADR 061): `source_station_id` ist die `id` der Station, von der
// sie kommt, `at` ms seit der Epoche. Bis zum Start lässt sie sich entfernen (Ergänzung) bzw.
// zurücksetzen (Ersatz).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BriefChange {
    pub id: String,
    pub kind: BriefChangeKind,
    pub text: String,
    pub source_station_id: String,
    #[ts(type = "number")]
    pub at: f64,
}

/// Der Auftrag nach den Änderungen in ihrer Reihenfolge: Eine Ergänzung hängt eine Zeile an, ein Ersatz
/// ersetzt den Text bis dahin.
pub fn effective_brief(brief: &str, changes: &[BriefChange]) -> String {
    changes.iter().fold(
        brief.to_owned(),
        |text: String, change: &BriefChange| match change.kind {
            BriefChangeKind::Replace => change.text.clone(),
            BriefChangeKind::Append if text.is_empty() => change.text.clone(),
            BriefChangeKind::Append => format!("{text}\n{}", change.text),
        },
    )
}

// Die Einstellungen von „Automatik“ und „Vorgänger dürfen“ einer Station (ADR 061):
// `implementation_set_station_options` ersetzt alle drei auf einmal. Nur der Benutzer setzt sie.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StationOptions {
    // `None` = wie die Umsetzung.
    pub auto_start: Option<bool>,
    pub on_error: OnError,
    pub predecessors_may: PredecessorsMay,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PhaseView {
    pub id: String,
    pub key: String,
    pub title: String,
    pub description: String,
    pub wave: Option<u32>,
    pub mark: Option<PhaseMark>,
    pub stations: Vec<StationView>,
}

/// Schlüssel der Phasen, die eine Plan-Änderung hinzufügt, vorzieht oder streicht.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChangeSummary {
    pub added: Vec<String>,
    pub moved: Vec<String>,
    pub removed: Vec<String>,
    // ADR 061, Werkzeuge: Plan-Kennungen der Stationen, die eine Änderung als Delta (`PlanEdit`) ändert;
    // `added` und `removed` nennen dort neue Lanes und Plan-Kennungen.
    #[serde(default)]
    pub changed: Vec<String>,
    // Taiga 426: die Stationen, die `remove` verworfen hat, je als `<Kennung> (Fehler: <Grund>)`.
    #[serde(default)]
    pub discarded: Vec<String>,
    // ADR 061, Nachtrag 2026-11-23: Plan-Kennungen der Stationen, die eine übernommene
    // `implementation_set_phases` ersetzt hat, ohne die mit ihrer Kennung genannten; nur für `used_ids`.
    #[serde(default)]
    #[ts(skip)]
    pub replaced: Vec<String>,
    // Nachprüfung des Sprints (B2): Die Änderung schrieb `apply_at_once`, ohne dass der Benutzer sie übernahm.
    // Alte Zeilen ohne das Feld und übernommene Vorschläge lesen sich als `false`.
    #[serde(default)]
    pub at_once: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChangeView {
    pub id: String,
    #[ts(type = "number")]
    pub at: f64,
    pub session_id: String,
    pub session_number: u32,
    pub summary: ChangeSummary,
    /// Station, nach der die Marke auf der Linie steht; `None` = ganz oben.
    pub after_station_id: Option<String>,
    pub stations_before: u32,
    pub stations_after: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PendingChange {
    pub session_id: String,
    pub session_number: u32,
    #[ts(type = "number")]
    pub at: f64,
    pub summary: ChangeSummary,
    pub phases: Vec<PhaseInput>,
    // ADR 061, Werkzeuge: Vorschlag von `implementation_edit`; dann ist `phases` leer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub edit: Option<PlanEdit>,
}

// Eine Plan-Änderung als Delta (ADR 061, Werkzeuge): `implementation_edit` schlägt sie vor, der Befehl
// `implementation_edit_plan` wendet sie für den Benutzer direkt an. Reihenfolge: entfernen (die
// Nachfolger erben die Vorgänger), ändern, Stationen an bestehende Lanes hängen, neue Lanes hinter die
// bestehenden. Eine Station ohne `after` ist eine Startstation; Position und Welle gelten hier nicht.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PlanEdit {
    #[serde(default)]
    pub lanes: Vec<PhaseInput>,
    #[serde(default)]
    pub add: Vec<StationAddition>,
    #[serde(default)]
    pub change: Vec<StationPatch>,
    #[serde(default)]
    pub remove: Vec<String>,
}

impl PlanEdit {
    pub fn is_empty(&self) -> bool {
        self.lanes.is_empty()
            && self.add.is_empty()
            && self.change.is_empty()
            && self.remove.is_empty()
    }

    /// Alle Stationen, die das Delta neu anlegt, mit dem Feld, unter dem sie stehen.
    pub fn new_stations(&self) -> Vec<(String, &StationInput)> {
        let mut stations = stations_in("lanes", &self.lanes);
        stations.extend(self.add.iter().enumerate().map(
            |(index, addition): (usize, &StationAddition)| {
                (format!("add[{index}]"), &addition.station)
            },
        ));
        stations
    }
}

// Eine neue Station in der Lane `lane` (Schlüssel), mit den Feldern von `implementation_create`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StationAddition {
    #[serde(default)]
    pub lane: String,
    #[serde(flatten)]
    pub station: StationInput,
}

// Die Änderung einer nicht gestarteten Station über ihre Plan-Kennung `id`; ein fehlendes Feld bleibt.
// Ein neuer `brief` verwirft die Änderungen durch Vorgänger, ein leerer `prompt` löscht den Zusatztext.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StationPatch {
    #[serde(default)]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub brief: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub after: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub priority: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "'fable' | 'opusplan' | 'opus' | 'sonnet' | 'haiku'")]
    pub model: Option<String>,
    // ADR 083, wie bei `StationInput`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub endpoint: Option<EndpointChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "'low' | 'medium' | 'high' | 'xhigh' | 'max'")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub skill: Option<String>,
    // ADR 073: nur bei einer nicht gestarteten Befehls-Station.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub command: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cwd: Option<String>,
    // Nachtrag Taiga 133: nur bei einer nicht gestarteten Station „Nachricht“.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<String>,
    // ADR 093: nur bei einer nicht gestarteten Agenten-Station; ersetzt die Angabe ganz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub worktree: Option<StationWorktree>,
    // ADR 094: nur bei einer nicht gestarteten Agenten-Station; ersetzt die Liste, eine leere entfernt sie.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub folders: Option<Vec<String>>,
}

/// Die Übergabenotiz einer Fertigmeldung (ADR 061, Werkzeuge): `note` ergänzt den Auftrag jedes
/// wartenden Nachfolgers, `replace` ersetzt ihn bei einzelnen (Plan-Kennung, Text). Nur im Werkzeug,
/// nicht über die Tauri-Grenze.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Handoff {
    pub note: Option<String>,
    pub replace: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ImplementationView {
    pub id: String,
    /// Genau eines von `project_id` und `sprint_id` ist gesetzt; die Umsetzung eines Sprints ist sein
    /// Plan (ADR 084).
    pub project_id: Option<String>,
    pub sprint_id: Option<String>,
    pub name: String,
    pub source: String,
    #[ts(type = "number")]
    pub created_at: f64,
    #[ts(type = "number | null")]
    pub finished_at: Option<f64>,
    pub auto_start: bool,
    pub stop_after_current: bool,
    pub phases: Vec<PhaseView>,
    pub changes: Vec<ChangeView>,
    pub pending_change: Option<PendingChange>,
    pub stations_done: u32,
    pub stations_total: u32,
    /// Phase der ersten nicht fertigen Station (1-basiert in Plan-Reihenfolge); `phases.len()`,
    /// wenn alles fertig ist.
    pub current_phase: u32,
    /// Dringendster Zustand über alle Stationen (`StationState::urgency_rank`).
    pub urgency: StationState,
    #[ts(type = "number")]
    pub last_activity_at: f64,
    pub unread: bool,
    // Zahl der Stationen dieser Umsetzung in der globalen Warteschlange (ADR 068).
    pub queued: u32,
    // ADR 064: „Automatisch fortsetzen“ nach aufgebrauchtem Kontingent.
    pub auto_resume: bool,
    // ADR 066: abgebrochen (dann ist auch `finishedAt` gesetzt) und die offene Anfrage eines Agenten;
    // solange sie liegt, startet keine Station.
    #[ts(type = "number | null")]
    pub cancelled_at: Option<f64>,
    pub pending_cancel: Option<PendingCancel>,
    // ADR 070: die Session, die die Meldungen entscheidet, und ob sie ausfällt (gelöscht, Fehler; eine
    // Kontingent-Pause ist kein Ausfall) oder fehlt.
    pub master_session_id: Option<String>,
    pub master_missing: bool,
}

// Anfrage eines Agenten (`implementation_cancel`), die Umsetzung abzubrechen und bei `delete` danach zu
// löschen (ADR 066); wirkt erst, wenn der Benutzer sie bestätigt.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PendingCancel {
    pub session_id: String,
    pub session_number: u32,
    #[ts(type = "number")]
    pub at: f64,
    pub reason: String,
    pub delete: bool,
}

// Gesendet als `implementation://removed`, nachdem die Umsetzung gelöscht ist (ADR 066).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ImplementationRemovedEvent {
    pub id: String,
    /// Das Vorhaben der gelöschten Umsetzung: Daran findet die Fernsteuerung den Gast, der es hält.
    /// `None` bei der Umsetzung eines Sprints, die kein Gast sieht (ADR 084).
    pub project_id: Option<String>,
}

/// Gesendet als `implementation://changed`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ImplementationChangedEvent {
    pub implementation: ImplementationView,
}

/// Eine Phase, wie der Agent sie übergibt. Fehlende Texte werden leer gelesen, damit `validate`
/// das Feld beim Namen nennt statt eines allgemeinen Fehlers beim Lesen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PhaseInput {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub wave: Option<u32>,
    #[serde(default)]
    pub stations: Vec<StationInput>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StationInput {
    #[serde(default)]
    pub stage: String,
    /// Als Text, damit ein unbekannter Name in `validate` mit seinem Feld gemeldet wird.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "'fable' | 'opusplan' | 'opus' | 'sonnet' | 'haiku'")]
    pub model: Option<String>,
    /// ADR 083: Endpunkt-Modell. Die Werkzeuge nennen es als `model: "<Endpunktname>/<Modell>"`; der Kern
    /// löst es vor dem Speichern in diese Wahl auf und leert `model`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub endpoint: Option<EndpointChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "'agent' | 'you' | 'command' | 'message'")]
    pub by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub skill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub brief: Option<String>,
    // Ab hier ADR 060; `default`, damit gespeicherte Vorschläge (`PendingChange`) lesbar bleiben.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub agent: Option<String>,
    // Als Text wie `model`, damit `validate` einen unbekannten Wert mit seinem Feld meldet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "'low' | 'medium' | 'high' | 'xhigh' | 'max'")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub prompt: Option<String>,
    // Ab hier ADR 061. `id`: Alias nur für diesen Aufruf, fehlt er, gilt `<Phasenschlüssel>-<Nummer>`;
    // die Kennung `<Lane>-<n>` vergibt der Verwalter (Nachtrag 2026-11-22). `after`: Kennungen oder
    // Aliasse der Vorgänger, leer = Startstation; nennt keine Station des Plans `after`, gelten
    // Position und Welle (Regel R1). `priority`: höher zuerst unter bereiten Stationen, Standard 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub after: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub priority: Option<i32>,
    // Ab hier ADR 061, Station konfigurierbar; ohne Angabe wie die Umsetzung, „anhalten“ und „nur
    // ergänzen“.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub auto_start: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub on_error: Option<OnError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub predecessors_may: Option<PredecessorsMay>,
    // Ab hier ADR 073: Schritte und Ordner einer Befehls-Station (`by: "command"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub command: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cwd: Option<String>,
    // Ab hier Nachtrag Taiga 133: Empfänger und Vorlage einer Station „Nachricht“ (`by: "message"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<String>,
    // Ab hier ADR 084, Sprint-Station: `kind: "project"` und das Vorhaben, das sie anlegt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "'project'")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project: Option<ProjectInput>,
    // ADR 093: der Worktree einer Agenten-Station.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub worktree: Option<StationWorktree>,
    // ADR 094: Ordner, die die Station beim Start als zugewiesene Ordner bekommt (nur Agenten-Stationen).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub folders: Option<Vec<String>>,
}

/// Die Einstellungen einer Station von der Karte (ADR 060): `implementation_set_station_agent`
/// ersetzt alle fünf auf einmal; `None` löscht eine Abweichung.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StationSettings {
    /// `None` = nach Stationsname; sonst der Name eines Typs.
    pub agent: Option<String>,
    /// `None` = vom Typ.
    pub model: Option<ModelId>,
    /// ADR 083: Endpunkt-Modell der Station; schließt `model` aus. `None` = vom Typ.
    #[serde(default)]
    pub endpoint: Option<EndpointChoice>,
    /// `None` = vom Typ.
    pub effort: Option<Effort>,
    /// `None` oder leer = kein Zusatztext; bis 4 000 Zeichen.
    pub prompt: Option<String>,
    /// `None` = keiner; 1 bis 40 Zeichen, ein führender „/“ fällt weg.
    pub skill: Option<String>,
}

const BY_AGENT: &str = "agent";
const BY_USER: &str = "you";
const BY_COMMAND: &str = "command";
const BY_MESSAGE: &str = "message";
/// `kind` einer Sprint-Station (ADR 084).
pub const KIND_PROJECT: &str = "project";
/// Höchstlänge der Repositories einer Sprint-Station.
pub const MAX_PROJECT_REPOSITORIES: usize = 20;
/// Höchstlänge der Vorlage einer Station „Nachricht“, wie der Zusatztext einer Station.
pub const MAX_MESSAGE_CHARS: usize = MAX_PROMPT_CHARS;
/// Der Empfänger „Master“ einer Station „Nachricht“.
pub const TO_MASTER: &str = "master";

impl StationInput {
    /// Nur nach `validate` aufrufen: dann ist ein gesetzter Name bekannt.
    pub fn model_id(&self) -> Option<ModelId> {
        self.model
            .as_deref()
            .and_then(|name: &str| enum_from_text::<ModelId>(name).ok())
    }

    /// Getrimmt; ob es den Typ gibt, prüft `check_agents`.
    pub fn agent_name(&self) -> Option<String> {
        self.agent
            .as_deref()
            .map(|agent: &str| agent.trim().to_owned())
    }

    /// Nur nach `validate` aufrufen: dann ist ein gesetzter Wert bekannt.
    pub fn effort_level(&self) -> Option<Effort> {
        self.effort
            .as_deref()
            .and_then(|name: &str| enum_from_text::<Effort>(name).ok())
    }

    /// Getrimmt; ein leerer Text ist keiner.
    pub fn prompt_text(&self) -> Option<String> {
        self.prompt
            .as_deref()
            .map(str::trim)
            .filter(|prompt: &&str| !prompt.is_empty())
            .map(str::to_owned)
    }

    pub fn endpoint_choice(&self) -> Option<EndpointChoice> {
        self.endpoint.clone()
    }

    pub fn is_by_user(&self) -> bool {
        self.by.as_deref() == Some(BY_USER)
    }

    /// Der Worktree aus dem Plan, getrimmt; leere Texte fallen weg (ADR 093).
    pub fn worktree_spec(&self) -> Option<StationWorktree> {
        self.worktree.as_ref().map(StationWorktree::trimmed)
    }

    /// Die Ordner aus dem Plan, getrimmt; leere Einträge und eine leere Liste fallen weg (ADR 094).
    pub fn folders_spec(&self) -> Option<Vec<String>> {
        let folders: Vec<String> = self
            .folders
            .iter()
            .flatten()
            .map(|folder: &String| folder.trim().to_owned())
            .filter(|folder: &String| !folder.is_empty())
            .collect();
        (!folders.is_empty()).then_some(folders)
    }

    pub fn kind(&self) -> StationKind {
        if self.kind.as_deref() == Some(KIND_PROJECT) {
            return StationKind::Project;
        }
        match self.by.as_deref() {
            Some(BY_USER) => StationKind::User,
            Some(BY_COMMAND) => StationKind::Command,
            Some(BY_MESSAGE) => StationKind::Message,
            _ => StationKind::Agent,
        }
    }

    /// Die vorläufige Kennung im Aufruf: der Alias, getrimmt; ohne Angabe `<Phasenschlüssel>-<Nummer>`
    /// (1-basiert). Gespeichert wird die Kennung, die `number_stations` vergibt.
    pub fn plan_id(&self, phase_key: &str, number: usize) -> String {
        self.id
            .as_deref()
            .map(str::trim)
            .map_or_else(|| format!("{}-{number}", phase_key.trim()), str::to_owned)
    }

    /// Die Vorgänger, getrimmt; ohne Angabe keine.
    pub fn after_ids(&self) -> Vec<String> {
        self.after
            .iter()
            .flatten()
            .map(|before: &String| before.trim().to_owned())
            .collect()
    }

    /// Ohne führenden „/“, wie die erste Nachricht ihn voranstellt.
    pub fn skill_name(&self) -> Option<String> {
        self.skill
            .as_deref()
            .map(|skill: &str| skill.trim().trim_start_matches('/').to_owned())
            .filter(|skill: &String| !skill.is_empty())
    }
}

/// Prüft Längen, Eindeutigkeit der Schlüssel, Modell- und Bearbeiter-Namen. Der Satz nennt das Feld.
pub fn validate(phases: &[PhaseInput]) -> Result<(), String> {
    if phases.is_empty() {
        return Err("phases: mindestens eine Phase".to_owned());
    }
    validate_in("phases", phases)
}

/// Wie `validate`, unter dem Feldnamen `root` (`lanes` in `implementation_edit`); eine leere Liste ist
/// hier erlaubt.
pub fn validate_in(root: &str, phases: &[PhaseInput]) -> Result<(), String> {
    let mut keys: Vec<&str> = Vec::with_capacity(phases.len());
    for (index, phase) in phases.iter().enumerate() {
        let field = format!("{root}[{index}]");
        let key = phase.key.trim();
        check_length(&format!("{field}.key"), key, 1, MAX_KEY_CHARS)?;
        if keys.contains(&key) {
            return Err(format!("{field}.key: Schlüssel „{key}“ kommt doppelt vor"));
        }
        keys.push(key);
        check_length(
            &format!("{field}.title"),
            phase.title.trim(),
            1,
            MAX_TITLE_CHARS,
        )?;
        if let Some(description) = &phase.description {
            check_length(
                &format!("{field}.description"),
                description,
                0,
                MAX_DESCRIPTION_CHARS,
            )?;
        }
        if phase.wave == Some(0) {
            return Err(format!("{field}.wave: mindestens 1"));
        }
        if phase.stations.is_empty() {
            return Err(format!("{field}.stations: mindestens eine Station"));
        }
        for (station_index, station) in phase.stations.iter().enumerate() {
            validate_station(&format!("{field}.stations[{station_index}]"), station)?;
        }
    }
    Ok(())
}

/// Prüft eine Station; `field` ist der Feldname, unter dem sie steht.
pub fn validate_station(field: &str, station: &StationInput) -> Result<(), String> {
    check_length(
        &format!("{field}.stage"),
        station.stage.trim(),
        1,
        MAX_STAGE_CHARS,
    )?;
    if let Some(model) = &station.model
        && enum_from_text::<ModelId>(model).is_err()
    {
        return Err(format!(
            "{field}.model: unbekanntes Modell „{model}“ (fable, opusplan, opus, sonnet, haiku)"
        ));
    }
    if station.endpoint.is_some() {
        if station.model.is_some() {
            return Err(format!(
                "{field}.model: Modell und Endpunkt-Modell schließen sich aus"
            ));
        }
        if station.effort.is_some() {
            return Err(format!(
                "{field}.effort: bei einem Endpunkt-Modell entfällt der Denkaufwand"
            ));
        }
    }
    if let Some(by) = &station.by
        && by != BY_AGENT
        && by != BY_USER
        && by != BY_COMMAND
        && by != BY_MESSAGE
    {
        return Err(format!(
            "{field}.by: „{BY_AGENT}“, „{BY_USER}“, „{BY_COMMAND}“ oder „{BY_MESSAGE}“, nicht „{by}“"
        ));
    }
    check_command_fields(field, station)?;
    message::check_fields(field, station)?;
    check_project_fields(field, station)?;
    check_worktree_field(field, station)?;
    check_folders_field(station)?;
    if let Some(skill) = &station.skill {
        check_length(
            &format!("{field}.skill"),
            skill.trim().trim_start_matches('/'),
            1,
            MAX_SKILL_CHARS,
        )?;
    }
    if let Some(brief) = &station.brief {
        check_length(&format!("{field}.brief"), brief, 0, MAX_BRIEF_CHARS)?;
    }
    if let Some(agent) = &station.agent {
        check_length(&format!("{field}.agent"), agent.trim(), 1, MAX_AGENT_CHARS)?;
    }
    if let Some(effort) = &station.effort
        && enum_from_text::<Effort>(effort).is_err()
    {
        return Err(format!(
            "{field}.effort: unbekannter Denkaufwand „{effort}“ (low, medium, high, xhigh, max)"
        ));
    }
    if let Some(prompt) = &station.prompt {
        check_length(&format!("{field}.prompt"), prompt, 0, MAX_PROMPT_CHARS)?;
    }
    if let Some(id) = &station.id {
        check_length(&format!("{field}.id"), id.trim(), 1, MAX_PLAN_ID_CHARS)?;
    }
    Ok(())
}

/// Die Felder einer Station nach ihrer Art (ADR 073): `command` genau bei `by: "command"`, `cwd` nur
/// dort, und die Felder einer Agenten-Station sind dort verboten.
fn check_command_fields(field: &str, station: &StationInput) -> Result<(), String> {
    if station.kind() != StationKind::Command {
        for (name, is_set) in [
            ("command", station.command.is_some()),
            ("cwd", station.cwd.is_some()),
        ] {
            if is_set {
                return Err(format!("{field}.{name}: nur bei by: \"{BY_COMMAND}\""));
            }
        }
        return Ok(());
    }
    for (name, is_set) in [
        ("agent", station.agent.is_some()),
        (
            "model",
            station.model.is_some() || station.endpoint.is_some(),
        ),
        ("effort", station.effort.is_some()),
        ("prompt", station.prompt.is_some()),
        ("skill", station.skill.is_some()),
    ] {
        if is_set {
            return Err(format!(
                "{field}.{name}: bei einer Befehls-Station nicht erlaubt"
            ));
        }
    }
    let Some(command) = &station.command else {
        return Err(format!(
            "{field}.command: bei by: \"{BY_COMMAND}\" Pflicht (1 bis 5 Schritte)"
        ));
    };
    command::check_command(field, command, station.cwd.as_deref())
}

/// Die Felder einer Sprint-Station (ADR 084): `kind` nur „project“, dann `project` Pflicht und `by`, `skill`
/// sowie die Felder von Befehl und Nachricht verboten; `project` nur bei `kind: "project"`.
fn check_project_fields(field: &str, station: &StationInput) -> Result<(), String> {
    if let Some(kind) = &station.kind
        && kind != KIND_PROJECT
    {
        return Err(format!(
            "{field}.kind: nur „{KIND_PROJECT}“ (Sprint-Station), nicht „{kind}“"
        ));
    }
    if station.kind() != StationKind::Project {
        if station.project.is_some() {
            return Err(format!("{field}.project: nur bei kind: \"{KIND_PROJECT}\""));
        }
        return Ok(());
    }
    for (name, is_set) in [
        ("by", station.by.is_some()),
        ("skill", station.skill.is_some()),
        ("command", station.command.is_some()),
        ("cwd", station.cwd.is_some()),
        ("to", station.to.is_some()),
        ("text", station.text.is_some()),
    ] {
        if is_set {
            return Err(format!(
                "{field}.{name}: bei einer Sprint-Station (kind: \"{KIND_PROJECT}\") nicht erlaubt"
            ));
        }
    }
    let Some(project) = &station.project else {
        return Err(format!(
            "{field}.project: bei kind: \"{KIND_PROJECT}\" Pflicht (name, repositories, group, priority)"
        ));
    };
    check_length(
        &format!("{field}.project.name"),
        project.name.trim(),
        1,
        MAX_NAME_CHARS,
    )?;
    if project.repositories.len() > MAX_PROJECT_REPOSITORIES {
        return Err(format!(
            "{field}.project.repositories: höchstens {MAX_PROJECT_REPOSITORIES}"
        ));
    }
    for (index, repository) in project.repositories.iter().enumerate() {
        check_length(
            &format!("{field}.project.repositories[{index}]"),
            repository.trim(),
            1,
            MAX_SOURCE_CHARS,
        )?;
    }
    if let Some(group) = &project.group {
        check_length(
            &format!("{field}.project.group"),
            group.trim(),
            1,
            MAX_NAME_CHARS,
        )?;
    }
    if let Some(priority) = &project.priority
        && enum_from_text::<ProjectPriority>(priority).is_err()
    {
        return Err(format!(
            "{field}.project.priority: unbekannte Priorität „{priority}“ (high, normal, low, paused)"
        ));
    }
    Ok(())
}

/// Erlaubte Arten nach dem Zuhause der Umsetzung (ADR 084): In der Umsetzung eines Sprints nur
/// Sprint-Stationen und Stationen „durch dich“, in der eines Vorhabens keine Sprint-Station. `stations`
/// sind (Feldname, Station); der Satz nennt Feld und Grund.
pub fn check_kinds_at_home(
    is_sprint: bool,
    stations: &[(String, &StationInput)],
) -> Result<(), String> {
    for (field, station) in stations {
        let kind = station.kind();
        if is_sprint && !matches!(kind, StationKind::Project | StationKind::User) {
            return Err(format!(
                "{field}: In der Umsetzung eines Sprints sind nur Sprint-Stationen (kind: \"{KIND_PROJECT}\") \
                 und Stationen „durch dich“ (by: \"{BY_USER}\") erlaubt."
            ));
        }
        if !is_sprint && kind == StationKind::Project {
            return Err(format!(
                "{field}.kind: Eine Sprint-Station (kind: \"{KIND_PROJECT}\") gibt es nur in der \
                 Umsetzung eines Sprints, nicht in der eines Vorhabens."
            ));
        }
    }
    Ok(())
}

/// Satz für einen Planer, der noch `max_parallel` übergibt (ADR 068): Statt es still zu übergehen,
/// nennt der Verwalter die Einstellung, die jetzt gilt.
pub const MAX_PARALLEL_GONE: &str = "`max_parallel` gibt es nicht mehr: Die Grenze gilt app-weit \
     (Einstellung „Gleichzeitige Agenten max.“).";

/// Lehnt ein übergebenes `max_parallel` mit `MAX_PARALLEL_GONE` ab.
pub fn refuse_max_parallel(value: Option<&serde_json::Value>) -> Result<(), String> {
    match value {
        Some(_) => Err(MAX_PARALLEL_GONE.to_owned()),
        None => Ok(()),
    }
}

/// Prüft das Feld `agent` jeder Station gegen die Typen (ADR 060); wie die Auflösung getrimmt und
/// ohne Beachtung der Schreibweise. Die Meldung nennt Feld, Wert und die bekannten Namen.
pub fn check_agents(phases: &[PhaseInput], types: &[AgentType]) -> Result<(), String> {
    for (index, phase) in phases.iter().enumerate() {
        for (station_index, station) in phase.stations.iter().enumerate() {
            if let Some(agent) = station.agent.as_deref() {
                check_agent(
                    &format!("phases[{index}].stations[{station_index}]"),
                    agent,
                    types,
                )?;
            }
        }
    }
    Ok(())
}

/// Wie `check_agents` für eine Station unter dem Feldnamen `field`.
pub fn check_agent(field: &str, agent: &str, types: &[AgentType]) -> Result<(), String> {
    if types
        .iter()
        .any(|agent_type: &AgentType| name_key(&agent_type.name) == name_key(agent))
    {
        return Ok(());
    }
    let names: Vec<&str> = types
        .iter()
        .map(|agent_type: &AgentType| agent_type.name.as_str())
        .collect();
    let known = if names.is_empty() {
        "keine".to_owned()
    } else {
        names.join(", ")
    };
    Err(format!(
        "{field}.agent: unbekannter Agententyp „{}“; bekannt: {known}",
        agent.trim()
    ))
}

/// „Automatisch starten“, „Bei Fehler“ und „Vorgänger dürfen“ setzt nur der Benutzer (ADR 061): Die
/// Werkzeuge lehnen eine Station ab, die eines davon nennt. `stations` sind (Feldname, Station).
pub fn refuse_user_options(stations: &[(String, &StationInput)]) -> Result<(), String> {
    for (field, station) in stations {
        let named = [
            ("auto_start", station.auto_start.is_some()),
            ("on_error", station.on_error.is_some()),
            ("predecessors_may", station.predecessors_may.is_some()),
        ];
        if let Some((name, _)) = named.iter().find(|(_, is_named): &&(&str, bool)| *is_named) {
            return Err(format!(
                "{field}.{name}: setzt nur der Benutzer, nicht das Werkzeug."
            ));
        }
    }
    Ok(())
}

/// Ein Alias darf keine Station des Plans verdecken (ADR 061, Nachtrag 2026-11-22): Gleicht er der
/// Kennung einer Station in `plan`, lehnt das Werkzeug den Aufruf ab. `stations` sind (Feldname, Station).
pub fn refuse_taken_aliases(
    stations: &[(String, &StationInput)],
    plan: &[&str],
) -> Result<(), String> {
    for (field, station) in stations {
        let Some(alias) = station.id.as_deref().map(str::trim) else {
            continue;
        };
        if plan.contains(&alias) {
            return Err(format!(
                "{field}.id: „{alias}“ ist schon die Kennung einer Station im Plan. Ein Alias gilt nur \
                 in diesem Aufruf, die Kennung `<Lane>-<n>` vergibt der Verwalter: wähle einen \
                 anderen Alias und nenne bestehende Stationen mit ihrer Kennung."
            ));
        }
    }
    Ok(())
}

/// Wie eine Station überall heißt (ADR 061, Nachtrag 2026-11-22): `<Kennung> · <Stufe>`, etwa
/// „C-5 · Review“; ältere Umsetzungen mit ihrer gespeicherten Kennung („a-umsetzung · Umsetzung“).
pub fn station_label(plan_id: &str, stage: &str) -> String {
    format!("{plan_id} · {stage}")
}

/// Die Stationen aller Phasen mit ihrem Feldnamen unter `root`.
pub fn stations_in<'a>(root: &str, phases: &'a [PhaseInput]) -> Vec<(String, &'a StationInput)> {
    phases
        .iter()
        .enumerate()
        .flat_map(|(index, phase): (usize, &'a PhaseInput)| {
            phase.stations.iter().enumerate().map(
                move |(station_index, station): (usize, &'a StationInput)| {
                    (
                        format!("{root}[{index}].stations[{station_index}]"),
                        station,
                    )
                },
            )
        })
        .collect()
}

pub fn check_length(field: &str, text: &str, min: usize, max: usize) -> Result<(), String> {
    let length = text.chars().count();
    if length < min {
        return Err(format!("{field}: darf nicht leer sein"));
    }
    if length > max {
        return Err(format!("{field}: höchstens {max} Zeichen, nicht {length}"));
    }
    Ok(())
}
