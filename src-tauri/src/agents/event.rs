//! Anbieterneutrale Typen: was ein Agent tut, ohne Wissen über sein Protokoll.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::agent_types::model::{AgentType, AgentTypeInput};
use crate::artifacts::model::ArtifactKind;
use crate::context::model::ContextBreakdown;
use crate::mcp::model::McpServer;
use crate::notices::model::{Denial, Notice};
use crate::prompt_templates::model::{PromptTemplate, PromptTemplateInput};
use crate::review::model::ReviewComment;
use crate::skills::model::SkillRef;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ModelId {
    Fable,
    Opus,
    Opusplan,
    Sonnet,
    Haiku,
}

impl ModelId {
    pub fn cli_id(self) -> &'static str {
        match self {
            ModelId::Fable => "claude-fable-5-1",
            ModelId::Opus => "claude-opus-5-5",
            ModelId::Opusplan => "opusplan",
            ModelId::Sonnet => "claude-sonnet-5-5",
            ModelId::Haiku => "claude-haiku-5-5",
        }
    }

    const ALL: [ModelId; 5] = [
        ModelId::Fable,
        ModelId::Opus,
        ModelId::Opusplan,
        ModelId::Sonnet,
        ModelId::Haiku,
    ];

    /// Das Modell zu einer Kennung, wie die Kommandozeile sie meldet; `None` bei einer fremden.
    pub fn from_cli_id(id: &str) -> Option<ModelId> {
        ModelId::ALL
            .into_iter()
            .find(|model: &ModelId| model.cli_id() == id)
    }

    /// Kontextfenster bis zum ersten abgeschlossenen Turn; danach meldet die CLI den echten Wert.
    pub fn initial_context_window(self) -> u32 {
        match self {
            ModelId::Fable | ModelId::Opus | ModelId::Opusplan | ModelId::Sonnet => 1_000_000,
            ModelId::Haiku => 200_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl Effort {
    pub fn cli_value(self) -> &'static str {
        match self {
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
            Effort::Xhigh => "xhigh",
            Effort::Max => "max",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Manual,
    Edit,
    Plan,
    Auto,
}

impl Mode {
    pub fn cli_value(self) -> &'static str {
        match self {
            Mode::Manual => "default",
            Mode::Edit => "acceptEdits",
            Mode::Plan => "plan",
            Mode::Auto => "auto",
        }
    }

    /// Der Modus zu einem `permissionMode` der Kommandozeile; `None` bei einem unbekannten Wert.
    pub fn from_cli_value(value: &str) -> Option<Mode> {
        match value {
            "default" => Some(Mode::Manual),
            "acceptEdits" => Some(Mode::Edit),
            "plan" => Some(Mode::Plan),
            "auto" => Some(Mode::Auto),
            _ => None,
        }
    }
}

/// Ein unterbrochener Aufruf kann trotzdem ausgeführt worden sein —
/// deshalb gibt es `Interrupted` und bewusst kein „nicht ausgeführt“.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ToolState {
    Running,
    Done,
    Failed,
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum TodoState {
    Done,
    Active,
    Todo,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TodoItem {
    pub label: String,
    pub state: TodoState,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct QuestionOption {
    pub label: String,
    pub hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub question: String,
    /// Kurzname der Frage aus Claudes AskUserQuestion (`header`); leer, wenn keiner kam (ADR 045).
    #[serde(default)]
    pub header: String,
    pub options: Vec<QuestionOption>,
    pub multi_select: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum QuestionKind {
    AskUser,
    Permission,
    /// Ein Aufruf eines Session-Werkzeugs; der Agent wartet auf den Werkzeug-Aufruf, nicht auf eine Zeile.
    SessionTool,
}

/// Eine Session als Absender oder Ziel eines Session-Werkzeugs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionRef {
    pub id: String,
    pub number: u32,
    pub title: String,
}

/// Ein Empfänger aus einem anderen Vorhaben im Kasten (Taiga 141): der Name dieses Vorhabens, damit die
/// Oberfläche ihn nicht aus eigenen Listen raten muss, auch beim Gast.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OtherProject {
    pub session_id: String,
    pub project: String,
}

/// Worum ein Agent im Kasten bittet.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ToolRequest {
    SendMessage {
        recipients: Vec<SessionRef>,
        message: String,
        /// Einträge von vorher haben den Betreff nicht (ADR 072).
        #[serde(default)]
        subject: Option<String>,
        /// Empfänger aus einem anderen Vorhaben (Taiga 141); bei einem älteren Eintrag leer.
        #[serde(default)]
        other_projects: Vec<OtherProject>,
        /// Über Vorhaben hinweg die Kette, die der Empfänger nach der Freigabe hat („Kette k von 6“). Ist
        /// sie gesetzt, setzt die Freigabe den Zähler des Absenders nicht zurück (`reach::combine`).
        #[serde(default)]
        chain: Option<u32>,
    },
    GetTldr {
        target: SessionRef,
    },
    OpenSession {
        message: String,
        #[serde(default)]
        subject: Option<String>,
        model: ModelId,
        effort: Effort,
    },
    // Die Rückfrage von `verwalter_notify_user` (ADR 077): eine gewöhnliche Rückfrage der Art `AskUser`,
    // deren Antwort über den Kanal des Aufrufs statt an den Agenten geht. Sie steht nie in einem
    // Eintrag (`SessionState::ask` lässt `tool_request` leer) und geht deshalb nicht über die Grenze.
    #[ts(skip)]
    AskUser,
    // Vorschlag eines Agententyps (ADR 063): nie Selbstfreigabe, entschieden wird nur über
    // `agent_type_proposal_answer`.
    AgentType {
        // Gespeicherter Stand beim Vorschlag; `None` bei einem neuen Typ. `Box` nur der Größe des
        // Enums wegen; serde und ts-rs sehen den Typ selbst.
        base: Option<Box<AgentType>>,
        // Vollständige Eingabe des Vorschlags (bei einer Änderung: `base` plus Änderungen), so, wie
        // `validate` sie zurückgibt (getrimmt, doppelte Stationsnamen entfernt).
        proposal: Box<AgentTypeInput>,
    },
    // Vorschlag einer Prompt-Vorlage (ADR 075, „Per MCP“): wie `AgentType`, entschieden wird nur über
    // `prompt_template_proposal_answer`.
    PromptTemplate {
        // Gespeicherter Stand beim Vorschlag; `None` bei einer neuen Vorlage.
        base: Option<Box<PromptTemplate>>,
        // Vollständige Eingabe (bei einer Änderung: `base` plus Änderungen), so, wie `validate` sie
        // zurückgibt.
        proposal: Box<PromptTemplateInput>,
    },
}

/// `Image` richtet sich nur nach der Endung — ob ein Bild als Inhalt oder als Pfad an den
/// Agenten geht, entscheidet zusätzlich seine Größe (`attachments::message_content`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AttachmentKind {
    Image,
    File,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub kind: AttachmentKind,
    /// serde schreibt eine JSON-Zahl, kein `bigint`; bis 2^53 Bytes ist sie in TypeScript genau.
    #[ts(type = "number")]
    pub size_bytes: u64,
    /// Absolut: vor dem Senden im Zwischenordner, danach `<Workspace>\.anhaenge\<id>\<name>`.
    pub path: String,
}

/// Ein Eintrag im Chat-Verlauf. `seq` ist sein Index in der Session; ein geänderter
/// Eintrag behält seine `seq` und wird erneut gesendet.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ChatEntry {
    User {
        seq: u32,
        text: String,
        sent_at: f64,
        /// Einträge aus der Zeit vor Anhängen haben das Feld nicht.
        #[serde(default)]
        attachments: Vec<Attachment>,
        /// Der Skill, den die Nachricht mit `/name` aufruft.
        #[serde(default)]
        skill: Option<SkillRef>,
        /// Review-Kommentare aus der Ansicht „Dateien“; Einträge von vorher haben das Feld nicht.
        #[serde(default)]
        comments: Vec<ReviewComment>,
        /// Name des Geräts, von dem ein Gast die Nachricht schickte (ADR 059); `None`: die eigene
        /// Oberfläche. Der Agent bekommt es nie zu sehen.
        #[serde(default)]
        origin: Option<String>,
        /// Wartet auf einen freien Platz (Taiga-Story 190): steht schon im Chat, ist aber noch nicht beim
        /// Agenten. Die Freigabe setzt es zurück; Einträge von vorher haben das Feld nicht.
        #[serde(default)]
        queued: bool,
        /// Verworfen, solange sie wartete (Taiga-Story 218): Die Nachricht ging nie an den Agenten, der
        /// Eintrag bleibt als „verworfen“ stehen (`queued` ist dann zurückgesetzt).
        #[serde(default)]
        discarded: bool,
    },
    Text {
        seq: u32,
        text: String,
        /// Pfade, Datei:Zeile-Angaben und Zahlen des Textes ohne Fundstelle (ADR 036), so
        /// geschrieben wie im Text; Einträge von vorher haben das Feld nicht.
        #[serde(default)]
        unsourced: Vec<String>,
        // Zeitpunkt der Anlage in ms seit 1970; Einträge von vorher haben das Feld nicht.
        #[serde(default)]
        at: Option<f64>,
    },
    Thinking {
        seq: u32,
        text: String,
        seconds: u32,
        // Zeitpunkt der Anlage in ms seit 1970; Einträge von vorher haben das Feld nicht.
        #[serde(default)]
        at: Option<f64>,
    },
    Tool {
        seq: u32,
        tool_use_id: String,
        tool: String,
        target: String,
        state: ToolState,
        // Zeitpunkt der Anlage in ms seit 1970; Einträge von vorher haben das Feld nicht.
        #[serde(default)]
        at: Option<f64>,
        // Was der Befehl bewirkt (Bash, PowerShell); Einträge von vorher haben das Feld nicht.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        description: Option<String>,
    },
    Todos {
        seq: u32,
        items: Vec<TodoItem>,
        // Zeitpunkt der Anlage in ms seit 1970; Einträge von vorher haben das Feld nicht.
        #[serde(default)]
        at: Option<f64>,
    },
    /// Der Hauptagent hat mit `Write` ein Artefakt geschrieben (ADR 026, 047).
    Artifact {
        seq: u32,
        /// Ungekürzt, wie das Werkzeug ihn nannte.
        path: String,
        /// Name des Artefakts; bei einer Datei in einem Ordner der Ordner.
        file: String,
        /// Einträge von vorher haben das Feld nicht; sie waren alle HTML.
        #[serde(default = "ArtifactKind::legacy_card")]
        artifact_kind: ArtifactKind,
        // Zeitpunkt der Anlage in ms seit 1970; Einträge von vorher haben das Feld nicht.
        #[serde(default)]
        at: Option<f64>,
    },
    Question {
        seq: u32,
        request_id: String,
        question_kind: QuestionKind,
        questions: Vec<Question>,
        answer: Option<String>,
        /// Nur bei `QuestionKind::SessionTool`; Einträge von vorher haben das Feld nicht.
        #[serde(default)]
        tool_request: Option<ToolRequest>,
        /// Allein die Kettenbremse hat den Kasten erzwungen; Einträge von vorher haben das Feld nicht.
        #[serde(default)]
        chain_limited: bool,
        /// Name des Geräts, von dem ein Gast geantwortet hat (ADR 059); `None`: die eigene
        /// Oberfläche oder niemand. Der Agent bekommt es nie zu sehen.
        #[serde(default)]
        origin: Option<String>,
        // Zeitpunkt der Anlage in ms seit 1970; Einträge von vorher haben das Feld nicht.
        #[serde(default)]
        at: Option<f64>,
    },
    /// Nachricht einer anderen Session; löst eine Antwort des Agenten aus wie eine Nutzernachricht.
    SessionMessage {
        seq: u32,
        text: String,
        sent_at: f64,
        sender: SessionRef,
        /// Der Betreff, mit dem die Nachricht beim Agenten ankam (ADR 072); Einträge von vorher
        /// haben ihn nicht.
        #[serde(default)]
        subject: Option<String>,
    },
    Error {
        seq: u32,
        title: String,
        text: String,
        // Zeitpunkt der Anlage in ms seit 1970; Einträge von vorher haben das Feld nicht.
        #[serde(default)]
        at: Option<f64>,
    },
    /// Hinweis im Verlauf, ADR 033.
    Notice {
        seq: u32,
        notice: Notice,
        // Zeitpunkt der Anlage in ms seit 1970; Einträge von vorher haben das Feld nicht.
        #[serde(default)]
        at: Option<f64>,
    },
}

impl ChatEntry {
    pub fn seq(&self) -> u32 {
        match self {
            ChatEntry::User { seq, .. }
            | ChatEntry::Text { seq, .. }
            | ChatEntry::Thinking { seq, .. }
            | ChatEntry::Tool { seq, .. }
            | ChatEntry::Todos { seq, .. }
            | ChatEntry::Artifact { seq, .. }
            | ChatEntry::Question { seq, .. }
            | ChatEntry::SessionMessage { seq, .. }
            | ChatEntry::Error { seq, .. }
            | ChatEntry::Notice { seq, .. } => *seq,
        }
    }

    /// Zeitpunkt der Anlage in ms seit 1970: `sent_at` bei Nachrichten, sonst `at`; `None` bei
    /// Einträgen aus der Zeit vor der Änderung.
    pub fn at(&self) -> Option<f64> {
        match self {
            ChatEntry::User { sent_at, .. } | ChatEntry::SessionMessage { sent_at, .. } => {
                Some(*sent_at)
            }
            ChatEntry::Text { at, .. }
            | ChatEntry::Thinking { at, .. }
            | ChatEntry::Tool { at, .. }
            | ChatEntry::Todos { at, .. }
            | ChatEntry::Artifact { at, .. }
            | ChatEntry::Question { at, .. }
            | ChatEntry::Error { at, .. }
            | ChatEntry::Notice { at, .. } => *at,
        }
    }

    /// Setzt `at` auf `now`, wenn der Eintrag keinen Zeitpunkt trägt. Nachrichten haben ihr
    /// `sent_at` und bleiben unberührt.
    pub fn stamp(&mut self, now: f64) {
        if let Some(at) = self.at_slot().filter(|at| at.is_none()) {
            *at = Some(now);
        }
    }

    /// Übernimmt den Zeitpunkt des ersetzten Eintrags, wenn dieser keinen trägt. Hatte der alte
    /// keinen, bleibt es dabei: Ein Eintrag bekommt nicht die Zeit seiner Änderung.
    pub fn keep_time_of(&mut self, old: &ChatEntry) {
        if let Some(at) = self.at_slot().filter(|at| at.is_none()) {
            *at = old.at();
        }
    }

    /// Das Feld `at`; `None` bei Nachrichten, deren Zeit `sent_at` ist.
    fn at_slot(&mut self) -> Option<&mut Option<f64>> {
        match self {
            ChatEntry::User { .. } | ChatEntry::SessionMessage { .. } => None,
            ChatEntry::Text { at, .. }
            | ChatEntry::Thinking { at, .. }
            | ChatEntry::Tool { at, .. }
            | ChatEntry::Todos { at, .. }
            | ChatEntry::Artifact { at, .. }
            | ChatEntry::Question { at, .. }
            | ChatEntry::Error { at, .. }
            | ChatEntry::Notice { at, .. } => Some(at),
        }
    }
}

/// Eingabe und Ausgabe eines Werkzeug-Aufrufs, geladen erst beim Aufklappen (ADR 042). Beide
/// Texte sind auf ihren Deckel gekürzt; `output` ist leer, solange der Aufruf läuft.
#[derive(Debug, Clone, Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ToolDetail {
    pub input: String,
    pub input_truncated: bool,
    pub output: String,
    pub output_truncated: bool,
    /// Es gibt keine Zeile zu diesem Aufruf (älterer Verlauf oder Aufruf ohne Ergebnis).
    pub missing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum QuestionAnswer {
    /// Eine Antwort je Frage, in der Reihenfolge der Fragen.
    Options {
        answers: Vec<String>,
    },
    Allow,
    Deny {
        message: String,
    },
    /// Nur im Kasten eines Session-Werkzeugs. Modell und Denkaufwand nur bei einer neuen Session.
    Edit {
        message: String,
        #[serde(default)]
        model: Option<ModelId>,
        #[serde(default)]
        effort: Option<Effort>,
    },
}

/// Stand des Kontingents aus `rate_limit_event`; bleibt im Core.
#[derive(Debug, Clone, PartialEq)]
pub struct RateLimitInfo {
    /// `"allowed"`, sonst Warnung oder Sperre — wie geliefert.
    pub status: String,
    /// `"five_hour"`, `"seven_day"`, … wie geliefert.
    pub rate_limit_type: Option<String>,
    /// Sekunden seit 1970.
    pub resets_at: Option<i64>,
    /// Anteil 0–1.
    pub five_hour: Option<f64>,
    /// Anteil 0–1.
    pub seven_day: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnEnd {
    Completed,
    Aborted,
    Failed(String),
    /// Die Antwort endete am aufgebrauchten Kontingent (ADR 051). `resets_at` in Sekunden seit 1970,
    /// nur der strukturierte Wert; den Text wertet erst die Registry aus.
    QuotaExhausted {
        text: String,
        resets_at: Option<i64>,
    },
}

/// Was im Hintergrund läuft: ein Prozess (Bash mit `run_in_background`) oder ein Subagent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    Process,
    Subagent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskEnd {
    Completed,
    Failed,
    Stopped,
}

/// Was aus einer Zeile des Agenten folgt — anbieterneutral, ohne Session-Zustand.
#[derive(Debug, Clone)]
pub enum AgentEvent {
    Ready {
        model: String,
        /// Liste der Kommandozeile; Autark und Codex schicken keine.
        slash_commands: Option<Vec<String>>,
    },
    Text(String),
    /// Der Agent beginnt zu denken; der Gedankengang selbst folgt erst als `Thinking`.
    ThinkingStarted,
    Thinking {
        text: String,
        seconds: u32,
    },
    ToolStarted {
        tool_use_id: String,
        tool: String,
        target: String,
        /// `description` der Eingabe bei Bash und PowerShell.
        description: Option<String>,
        /// Ungekürzte Werte von `file_path`, `notebook_path`, `path` und `command` aus der Eingabe
        /// des Werkzeugs; daraus ordnet die Session Ticket-Worktrees zu.
        used_paths: Vec<String>,
        /// Text der Eingabe für die Werkzeug-Details, gekürzt auf `MAX_TOOL_INPUT_BYTES`.
        input: String,
        input_truncated: bool,
    },
    ToolFinished {
        tool_use_id: String,
        failed: bool,
    },
    /// Ausgabe eines Werkzeugs des Hauptagenten; Quelle für den Abgleich der Antwort (ADR 036).
    ToolOutput {
        tool_use_id: String,
        /// Ungekürzt: der Abgleich soll dasselbe sehen wie der Agent.
        text: String,
        /// `text` gekürzt auf `MAX_TOOL_OUTPUT_BYTES`, für die Werkzeug-Details.
        detail: String,
        truncated: bool,
    },
    Todos(Vec<TodoItem>),
    QuestionAsked {
        request_id: String,
        question_kind: QuestionKind,
        questions: Vec<Question>,
        /// Das Werkzeug der Rechte-Abfrage; bei `AskUser` der Name des Fragewerkzeugs.
        tool: String,
        /// Warum die Kommandozeile fragt (`decision_reason_type`: `workingDir`, `safetyCheck`, `rule`, …);
        /// `None`, wo sie keinen Grund nennt. Nur `workingDir` lässt den Core sofort antworten.
        reason_type: Option<String>,
        input: serde_json::Value,
    },
    /// `can_use_tool`, das der Core ohne Kasten erlaubt: für ein Session-Werkzeug (kommt im Modus `plan` trotz
    /// der Freigabe in `allow` der Regeldatei; der Server des Verwalters fragt selbst) und für ein Schreibwerkzeug in
    /// einem aktiven Worktree des Vorhabens (`worktrees::may_write_now`).
    SessionToolPermission {
        request_id: String,
        input: serde_json::Value,
    },
    ContextUsed(u32),
    /// Cache-Angaben einer Zeile des Hauptagenten. `tokens` = input + cache_creation + cache_read;
    /// `written_5m`/`written_1h` = neu geschriebene Token je Haltedauer (fehlend = 0).
    CacheUsed {
        message_id: Option<String>,
        tokens: u32,
        written_5m: u32,
        written_1h: u32,
    },
    /// Die Token einer Antwort des Modells (Hauptagent und Subagent, ADR 080). Eine Antwort kommt in
    /// mehreren Zeilen mit derselben `message_id`; die spätere ersetzt die Zahlen der früheren.
    TokensUsed {
        message_id: Option<String>,
        model: Option<String>,
        input: u32,
        cache_write: u32,
        cache_read: u32,
        output: u32,
    },
    /// `system/compact_boundary`; ohne `compact_metadata` alles `None`.
    Compacted {
        trigger: Option<String>,
        pre_tokens: Option<u32>,
        post_tokens: Option<u32>,
    },
    /// Text der Zusammenfassung (erste synthetische `user`-Zeile nach `Compacted`).
    CompactSummary(String),
    RateLimit(RateLimitInfo),
    /// Claude hat für eine Antwort auf ein anderes Modell ausweichen müssen.
    ModelFallback {
        original_model: String,
        fallback_model: String,
        direction: String,
        text: Option<String>,
    },
    /// Allgemeiner Hinweis der Kommandozeile (`system/informational`).
    Info(String),
    /// `permissionMode` aus `system/status`, roh.
    PermissionMode(String),
    TurnEnded {
        end: TurnEnd,
        context_window: Option<u32>,
        denials: Vec<Denial>,
        /// Über alle Antworten des Prozesses aufsummiert.
        total_cost_usd: Option<f64>,
    },
    /// Antwort auf `get_context_usage`.
    ContextBreakdown(ContextBreakdown),
    /// Antwort auf `mcp_status`.
    McpServers(Vec<McpServer>),
    /// Antwort auf `mcp_authenticate` mit Inhalt.
    McpAuthStarted {
        request_id: String,
        auth_url: Option<String>,
        callback_expected: bool,
    },
    /// Erfolgreiche Antwort auf eine Steueranfrage ohne auswertbaren Inhalt.
    ControlSucceeded {
        request_id: String,
    },
    /// Fehlerantwort auf eine Steueranfrage.
    ControlFailed {
        request_id: String,
        error: String,
    },
    /// Der eigene temporäre Ordner, den der Agent für diese Session benutzt.
    ScratchpadDir(String),
    /// Befehl des Hauptagenten im Vordergrund.
    CommandStarted {
        tool_use_id: String,
        command: String,
        description: Option<String>,
    },
    CommandFinished {
        tool_use_id: String,
        output: String,
        exit_code: Option<i32>,
    },
    /// Vorgang der Kommandozeile zu einem laufenden Vordergrund-Befehl.
    CommandTask {
        tool_use_id: String,
        task_id: String,
    },
    /// Ein Vordergrund-Befehl hat sein Zeitlimit überschritten und wandert in den Hintergrund.
    CommandBackgrounded {
        tool_use_id: String,
        task_id: String,
    },
    /// Ein Bash- oder PowerShell-Aufruf mit `git` im Befehl ist beendet — vom Hauptagenten oder
    /// einem Subagenten, nicht im Hintergrund. Zeiten in Millisekunden seit 1970, gemessen beim
    /// Eingang.
    GitCommandEnded {
        started_at: f64,
        ended_at: f64,
    },
    TaskStarted {
        task_id: String,
        tool_use_id: String,
        kind: TaskKind,
        title: String,
        subagent_type: Option<String>,
        /// Beschreibung eines Prozesses, wenn sie neben dem Befehl als Titel steht.
        description: Option<String>,
    },
    /// Die Datei, in die ein Hintergrundprozess seine Ausgabe schreibt.
    TaskOutputFile {
        tool_use_id: String,
        path: String,
    },
    TaskProgress {
        task_id: String,
        tool_uses: u32,
    },
    TaskEnded {
        task_id: String,
        end: TaskEnd,
        summary: Option<String>,
        output_file: Option<String>,
    },
    /// Werkzeugaufruf eines Subagenten; `parent_tool_use_id` ist sein `Agent`-Aufruf.
    SubagentStep {
        parent_tool_use_id: String,
        tool: String,
        target: String,
        /// Ungekürzte Werte von `file_path`, `notebook_path`, `path` und `command` aus der Eingabe
        /// des Werkzeugs; daraus ordnet die Session Ticket-Worktrees zu.
        used_paths: Vec<String>,
    },
    SubagentText {
        parent_tool_use_id: String,
        text: String,
    },
    SubagentModel {
        tool_use_id: String,
        model: String,
    },
    Unknown(String),
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Ein Payload je Variante, wie ihn `chat_entries` vor der Änderung hielt: ohne `at`.
    pub(crate) fn old_payloads() -> Vec<&'static str> {
        vec![
            r#"{"kind":"user","seq":0,"text":"Hallo","sentAt":1000.0}"#,
            r#"{"kind":"text","seq":1,"text":"Antwort"}"#,
            r#"{"kind":"thinking","seq":2,"text":"Hmm","seconds":3}"#,
            r#"{"kind":"tool","seq":3,"toolUseId":"t1","tool":"Read","target":"a.rs","state":"done"}"#,
            r#"{"kind":"todos","seq":4,"items":[{"label":"Eins","state":"done"}]}"#,
            r#"{"kind":"artifact","seq":5,"path":"/x/a.html","file":"a.html"}"#,
            r#"{"kind":"question","seq":6,"requestId":"r1","questionKind":"askUser","questions":[],"answer":null}"#,
            r#"{"kind":"sessionMessage","seq":7,"text":"Von dort","sentAt":2000.0,"sender":{"id":"s","number":2,"title":"Zwei"}}"#,
            r#"{"kind":"error","seq":8,"title":"Fehler","text":"kaputt"}"#,
            r#"{"kind":"notice","seq":9,"notice":{"kind":"planMissing","task":"t","settled":false}}"#,
        ]
    }

    fn parse(json: &str) -> ChatEntry {
        serde_json::from_str(json).unwrap_or_else(|error| panic!("{json}: {error}"))
    }

    fn text(at: Option<f64>) -> ChatEntry {
        ChatEntry::Text {
            seq: 0,
            text: "x".to_owned(),
            unsourced: Vec::new(),
            at,
        }
    }

    #[test]
    fn old_payload_without_at_parses_for_every_kind() {
        let entries: Vec<ChatEntry> = old_payloads().into_iter().map(parse).collect();
        assert_eq!(entries.len(), 10);
        for entry in &entries {
            match entry {
                ChatEntry::User { sent_at, .. } | ChatEntry::SessionMessage { sent_at, .. } => {
                    assert_eq!(entry.at(), Some(*sent_at));
                }
                _ => assert_eq!(entry.at(), None, "seq {}", entry.seq()),
            }
        }
    }

    #[test]
    fn at_round_trips_through_json() {
        for json in old_payloads() {
            let mut entry = parse(json);
            entry.stamp(1234.5);
            let back: ChatEntry = parse(&serde_json::to_string(&entry).expect("serialisiert"));
            assert_eq!(back.at(), entry.at(), "seq {}", entry.seq());
        }
        let json = serde_json::to_value(text(Some(7.0))).expect("serialisiert");
        assert_eq!(json["at"], 7.0);
    }

    #[test]
    fn stamp_sets_time_only_when_missing() {
        let mut entry = text(None);
        entry.stamp(10.0);
        assert_eq!(entry.at(), Some(10.0));
        entry.stamp(20.0);
        assert_eq!(entry.at(), Some(10.0));
    }

    #[test]
    fn stamp_leaves_message_time_alone() {
        let mut entry = parse(old_payloads()[0]);
        entry.stamp(99.0);
        assert_eq!(entry.at(), Some(1000.0));
    }

    #[test]
    fn keep_time_of_takes_the_old_time() {
        let mut entry = text(None);
        entry.keep_time_of(&text(Some(5.0)));
        assert_eq!(entry.at(), Some(5.0));
        let mut own = text(Some(6.0));
        own.keep_time_of(&text(Some(5.0)));
        assert_eq!(own.at(), Some(6.0));
    }

    #[test]
    fn keep_time_of_does_not_invent_a_time() {
        let mut entry = text(None);
        entry.keep_time_of(&text(None));
        assert_eq!(entry.at(), None);
    }

    #[test]
    fn user_and_session_message_report_sent_at() {
        let payloads = old_payloads();
        assert_eq!(parse(payloads[0]).at(), Some(1000.0));
        assert_eq!(parse(payloads[7]).at(), Some(2000.0));
    }

    #[test]
    fn an_old_session_message_entry_without_subject_reads() {
        let old = parse(old_payloads()[7]);
        let ChatEntry::SessionMessage { text, subject, .. } = old else {
            panic!("keine Nachricht einer Session");
        };
        assert_eq!(text, "Von dort");
        assert_eq!(subject, None);
        // Auch die Anfragen im Kasten: ein Eintrag von vorher hat den Betreff nicht.
        let request: ToolRequest =
            serde_json::from_str(r#"{"kind":"sendMessage","recipients":[],"message":"Hallo"}"#)
                .expect("alter Kasten liest");
        assert!(matches!(
            request,
            ToolRequest::SendMessage { subject: None, .. }
        ));
        let request: ToolRequest = serde_json::from_str(
            r#"{"kind":"openSession","message":"Hallo","model":"sonnet","effort":"medium"}"#,
        )
        .expect("alter Kasten liest");
        assert!(matches!(
            request,
            ToolRequest::OpenSession { subject: None, .. }
        ));
    }

    #[test]
    fn the_subject_of_a_session_message_survives_json() {
        let entry = ChatEntry::SessionMessage {
            seq: 1,
            text: "Inhalt".to_owned(),
            sent_at: 5.0,
            sender: SessionRef {
                id: "s".to_owned(),
                number: 2,
                title: "Zwei".to_owned(),
            },
            subject: Some("Betreff".to_owned()),
        };
        let json = serde_json::to_string(&entry).expect("schreibt");
        assert!(json.contains(r#""subject":"Betreff""#), "{json}");
        let ChatEntry::SessionMessage { subject, .. } = parse(&json) else {
            panic!("keine Nachricht einer Session");
        };
        assert_eq!(subject.as_deref(), Some("Betreff"));
    }
}
