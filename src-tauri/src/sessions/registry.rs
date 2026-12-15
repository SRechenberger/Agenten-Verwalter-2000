//! Alle Sessions im Speicher des Core: Zustand, Chat-Verlauf und die Verbindung zum Agenten-Prozess.
//!
//! Jede Änderung läuft durch `update`: der Zustand wird gesperrt verändert, Ereignisse an die
//! Oberfläche und Zeilen an den Prozess gehen erst nach dem Freigeben der Sperre hinaus. Ein
//! Schreiben in die Pipe unter der Sperre könnte sich mit dem Lese-Thread verklemmen — der
//! Agent blockiert auf einer vollen Ausgabe-Pipe, der Lese-Thread wartet auf die Sperre.
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::agents::claude::local::{self, LocalBackend};
use crate::agents::claude::locate::{self, find_claude};
use crate::agents::claude::process::{
    ClaudeProcess, ProcessOutput, SpawnOptions, prompt_parts, spawn,
};
use crate::agents::claude::protocol::{
    allow, control_request, deny, get_context_usage, mcp_status, stop_task, user_message,
    user_message_content,
};
use crate::agents::claude::translate::Translator;
use crate::agents::codex::{self, find_codex};
use crate::agents::event::{
    AgentEvent, Attachment, ChatEntry, Effort, Mode, ModelId, Question, QuestionAnswer,
    QuestionKind, RateLimitInfo, SessionRef, TaskEnd, TaskKind, TodoItem, ToolDetail, ToolRequest,
    ToolState, TurnEnd,
};
use crate::agents::standalone;
use crate::attachments;
use crate::background::model::{
    BackgroundChangedEvent, BackgroundItem, BackgroundKind, BackgroundState, SessionBackground,
    SubagentStep, TextPreview,
};
use crate::background::output::{
    MAX_COMMAND_OUTPUT_BYTES, MAX_PREVIEW_BYTES, URL_SCAN_BYTES, exit_code_from_summary,
    find_local_url, read_head, read_tail, tail_text,
};
use crate::background::scratchpad;
use crate::behavior::{self, Behavior};
use crate::changes::ChangesInput;
use crate::changes::attribution::{self, Ownership};
use crate::changes::model::ChangesReach;
use crate::changes::sources;
use crate::context::model::{ContextBreakdown, ContextChangedEvent, SessionContext};
use crate::dashboard::notify::{self, Notification};
use crate::db::behavior as behavior_rows;
use crate::db::implementations as implementation_rows;
use crate::db::project_groups as group_rows;
use crate::db::projects::{self as project_rows, ProjectRow};
use crate::db::session_inbox::{self, Reference};
use crate::db::sessions::{self as session_rows, SessionRow};
use crate::db::sprints as sprint_rows;
use crate::db::{
    Database, background as background_rows, chat_entries, repositories as repository_rows,
    session_commits, session_files, session_links, session_repositories, session_ticket_worktrees,
    token_usage, tool_details as tool_detail_rows,
};
use crate::endpoints::Provider;
use crate::endpoints::model::EndpointChoice;
use crate::error::CommandError;
use crate::files::history::{HistoryInput, SessionRef as HistorySessionRef};
use crate::filesystem::workspace::{
    data_dir, home_dir, new_session_workspace, stored_session_workspace,
};
use crate::git::model::GitBusySession;
use crate::implementation::plan::{
    self, GuardStep, PLAN_REMINDER_TEXT, PlanGuard, advance_guard, plan_prompt,
};
use crate::implementation::{Countdowns, slots};
use crate::mcp::model::{McpAction, McpActionError, McpAuthWait, McpChangedEvent, McpServer};
use crate::mcp_access::{McpAccess, ProcessKind};
use crate::notices::model::{Denial, Notice};
use crate::projects::model::{ProjectCreated, ProjectGroup, ProjectPriority, ProjectSummary};
use crate::prompt_cache::model::PromptCache;
use crate::prompt_cache::{TTL_1H_MS, TTL_5M_MS};
use crate::remote::RemoteControl;
use crate::review::{
    self,
    model::{CommentTarget, ReviewComment},
};
use crate::runs::{self, model::RunStatus};
use crate::session_folders::store;
use crate::session_tools::model::SelfRelease;
use crate::sessions::auto_resume::{self, ArmedResume};
use crate::sessions::model::{
    ActivityCount, AwaitedScript, ChatEntryEvent, ChatPage, CompactPhase, HandoffLine, PauseReason,
    QuestionRelay, SendOutcome, SessionOverlap, SessionStatus, SessionSummary, WaitingMessage,
};
use crate::sessions::{MAX_NAME_CHARS, handoff, name_from_task};
use crate::settings;
#[cfg(test)]
use crate::settings::model::OperatingMode;
use crate::side::model::SideQuestion;
use crate::skills::{self, model::SkillRef};
use crate::sourcing::{self, Sources};
use crate::tempo;
use crate::tldr::model::{ProjectTldr, SessionTldr};
use crate::tldr::transcript::with_project_tldr;
use crate::usage::{UsageService, reset_text};
use crate::worktrees::model::SpaceRefusal;
use crate::worktrees::watch::DiskWatch;
use crate::worktrees::{self, SessionRepository, TicketRoot, WorktreeCheck};

mod artifacts;
mod commit_scan;
mod compact;
mod dashboard;
mod folders;
mod implementation;
mod inbox;
mod links;
mod mcp;
mod overlaps;
mod queue;
mod remote;
mod restore;
mod retro;
mod rules;
mod run_watch;
mod session_tools;
mod sprint;
mod sprint_freedoms;
mod sprint_station;
// Rein; die Tests der Agententypen prüfen daran, dass `chat_answer` keinen Vorschlag beantwortet.
#[cfg(test)]
pub(crate) use session_tools::tool_answer_label;
mod side;
mod terminal;
mod tldr;
mod warm;
mod worktree;
mod worktree_agents;
mod worktree_cards;

/// Die Texte der Bitte und der Erinnerung; die Probe `compact-probe` misst genau sie (ADR 070, Nachtrag).
pub use self::compact::{READY_REPLY, REMINDER_TEXT, request_text};
pub use self::folders::{SESSION_FOLDERS_CHANGED_EVENT, emit_session_folders_changed};
use self::implementation::ReportUpdate;
pub use self::inbox::INBOX_CHANGED_EVENT;
pub use self::queue::{AGENT_QUEUE_CHANGED_EVENT, schedule_pass};
pub use self::sprint_station::{SprintContext, SprintProject};
pub use self::worktree::{
    CreateDetails, CreatedWorktree, WORKTREES_CHANGED_EVENT, WorktreeRepository,
    emit_worktrees_changed,
};
use self::worktree_agents::StationWait;
pub use self::worktree_agents::{ONLY_NON_STATIONS, WorktreeStart};
pub use self::worktree_cards::{SessionNotice, SpaceWait};

const SESSION_CHANGED_EVENT: &str = "session://changed";
const PROJECT_CHANGED_EVENT: &str = "project://changed";
const PROJECT_GROUP_CHANGED_EVENT: &str = "project-group://changed";
const CHAT_ENTRY_EVENT: &str = "chat://entry";
const BACKGROUND_CHANGED_EVENT: &str = "background://changed";
const CONTEXT_CHANGED_EVENT: &str = "context://changed";
const MAX_SUBAGENT_STEPS: usize = 200;
/// Länge eines Textschritts in Zeichen (E6).
const MAX_STEP_TEXT_CHARS: usize = 2000;
const MS_PER_SECOND: f64 = 1000.0;
/// Ordner neben dem Scratchpad der Kommandozeile mit der Ausgabe ihrer Vorgänge (gemessen mit
/// Claude Code 2.1.322 unter Windows).
const CLI_TASKS_DIR: &str = "tasks";
const CLI_TASK_OUTPUT_SUFFIX: &str = ".output";
/// Werkzeuge, mit denen der Agent Dateien schreibt (ADR 014).
const WRITING_TOOLS: [&str; 4] = ["Edit", "Write", "MultiEdit", "NotebookEdit"];
const KILL_GRACE: Duration = Duration::from_secs(5);
/// Nach `KILL_GRACE` bekommt der Agent SIGTERM und so lange, bis SIGKILL seine Gruppe trifft:
/// Übersetzer und eigener Agent räumen in der Zeit ihre verschachtelten Gruppen ab (ADR 074).
const TERM_GRACE: Duration = Duration::from_secs(2);
/// Abstand zwischen dem Abschuss des Agenten und dem Aufräumen seiner Worktrees.
const CLEANUP_MARGIN: Duration = Duration::from_secs(1);
const MAX_LOG_LINES: usize = 300;
const MAX_LOG_LINE_CHARS: usize = 500;
const MAX_HISTORY_PAGE: u32 = 500;
const RESUME_MESSAGE: &str = "Mach weiter.";

const EMPTY_MESSAGE: &str = "Leere Nachricht: Text, Anhang oder Kommentar fehlt.";
const PLAN_NEEDS_TASK: &str = "„Plane Vorhaben“ braucht einen Auftrag.";
const PLAN_NEEDS_CLAUDE: &str = "„Plane Vorhaben“ gibt es nicht in einer Codex-Session: Nur Claude- und \
     Endpunkt-Sessions haben die Werkzeuge des Verwalters.";
const PLAN_ANSWER_FIRST: &str = "Beantworte zuerst die Rückfrage des Agenten; „Plane Vorhaben“ \
     beginnt einen neuen Zug.";
const PLAN_NOTICE_GONE: &str = "Dieser Hinweis „Kein Plan im Umsetzungstool“ ist nicht mehr da.";
/// Die Freigabe fand den Eintrag einer eingereihten Nachricht nicht mehr wartend (Taiga-Story 190).
const QUEUED_ENTRY_GONE: &str = "Die wartende Nachricht steht nicht mehr im Chat.";
/// „Jetzt senden“ bei offener Rückfrage (Taiga-Story 190).
const QUEUED_ANSWER_FIRST: &str = "Beantworte zuerst die Rückfrage des Agenten.";
/// Satz an den Agenten, wenn eine andere Session im selben Schreib-Ordner arbeitet (ADR 037).
const OVERLAP_HINT: &str = "Hinweis des Verwalters: Eine andere Session arbeitet gerade im selben Ordner ({folder}, Session „{name}“). Ihre uncommitteten Änderungen dort sind nicht deine.";
const ANSWER_SEPARATOR: &str = " · ";
const DEFAULT_IDLE_SECONDS: u64 = 1800;
const IDLE_CHECK_INTERVAL: Duration = Duration::from_secs(15);
const IDLE_SECONDS_VARIABLE: &str = "VERWALTER_IDLE_SECONDS";

/// Sperr-Regel: `projects` und die Sperre einer Session (`Session::lock`) werden nie gleichzeitig
/// gehalten — außer der einer neuen Session, die noch in keiner Map steht (`create_in_project`).
/// `projects` zusammen mit `sessions` (nur die Map) ist erlaubt.
pub struct SessionRegistry {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    /// Schlüssel = Vorhaben-ID.
    projects: Mutex<HashMap<String, ProjectState>>,
    /// Die Session, die jede Oberfläche gerade zeigt (ADR 059: die eigene und je Gast eine).
    /// `set_viewed` nimmt die Sperre vor der Sessions-Map und der Session-Sperre.
    viewed: Mutex<remote::Viewed>,
    database: Arc<Database>,
    /// Countdowns der Stationen (ADR 048); wird nie zusammen mit einer anderen Sperre gehalten.
    implementation_countdowns: Mutex<Countdowns>,
    /// Das Steuerrecht je Vorhaben (ADR 059), geteilt mit dem Tauri-State.
    remote: Arc<RemoteControl>,
    /// Hält `sync_shared` über Lesen der Datenbank und `Control::set_shared`: Sonst setzt eine ältere Menge
    /// die neuere zurück und ein Gast sieht ein Vorhaben, das nicht mehr freigegeben ist. Nichts anderes
    /// wird darin neu gesperrt außer der Datenbank und `Control`.
    share_sync: Mutex<()>,
    /// Die Liste der wartenden Nachrichten bei der letzten Meldung von `inbox://changed`.
    inbox_seen: Mutex<Vec<WaitingMessage>>,
    /// Je Sprint die Rückfragen, die bis zum Nutzer hochreichten (ADR 084, F4), für „Sprint fertig“ (F6).
    /// Nur im Speicher; ein Neustart der App beginnt bei 0.
    sprint_user_questions: Mutex<HashMap<String, u32>>,
    /// Je Station (Freigabe-ID) die offene Freigabe im laufenden Sprint (ADR 084, Nachtrag Taiga 436); nur im
    /// Speicher, nach einem Neustart der App liegt die Station beim Nutzer.
    release_relays: Mutex<HashMap<String, sprint_freedoms::OpenRelease>>,
    /// Je Vorhaben die Anforderungen, die wegen Platz abgelehnt wurden (ADR 093); nur im Speicher.
    worktree_refusals: Mutex<HashMap<String, Vec<SpaceRefusal>>>,
    /// Hält das Anlegen von Worktrees bis vor das Einrichten an (ADR 093): Ein zweiter Aufruf für denselben
    /// Ordner bekommt denselben Worktree.
    worktree_creation: Mutex<()>,
    /// Je Station, worauf ihr Start wartet: Platz oder einen laufenden Schreiber in ihrem Worktree (ADR 093).
    /// Nur im Speicher; jeder Durchgang der Warteschlange prüft neu.
    station_waits: Mutex<HashMap<String, StationWait>>,
    /// Je Ordner (`worktrees::normalized_dir`) der Anspruch einer startenden Station mit `write` (ADR 093):
    /// Station und Anzeige, von der Prüfung bis `release_start`. Er zählt nur, solange sie startet.
    worktree_claims: Mutex<HashMap<String, (String, String)>>,
    /// Der Merker der Karte „Plattenplatz knapp“ je Vorhaben und Dateisystem (ADR 093); nur im Speicher.
    worktree_disk_watch: Mutex<DiskWatch>,
    /// Eine Messung des Takts läuft: Es läuft nie eine zweite.
    worktree_disk_measuring: AtomicBool,
}

/// Was ein Vorhaben selbst trägt; Workspace und Repositories liegen gleich an jeder seiner Sessions.
struct ProjectState {
    name: String,
    /// Der Name ist automatisch entstanden und darf nachgezogen werden; von Hand gesetzt = `false`.
    name_auto: bool,
    self_release: SelfRelease,
    group_id: Option<String>,
    /// Stufe in der globalen Warteschlange (ADR 068).
    priority: ProjectPriority,
    /// Platz in der Leiste, kleiner = weiter oben.
    position: i32,
    created_at: f64,
    tldr: Option<ProjectTldr>,
    tldr_at: Option<f64>,
    /// Aus wie vielen Session-TL;DRs `tldr` entstand.
    tldr_sources: u32,
    /// Laufzustand und Fehler eines TL;DR-Laufs gibt es nur im Speicher.
    tldr_running: bool,
    tldr_error: Option<String>,
    /// Ein Retro-Lauf (ADR 028) läuft; nur im Speicher.
    retro_running: bool,
}

impl ProjectState {
    /// Der Titel von Haiku ersetzt nur einen automatisch entstandenen Namen (`retitle_project`); ein
    /// Name aus der Namensvorlage oder von Hand bleibt (ADR 075, A1).
    fn takes_title(&self, title: &str) -> bool {
        self.name_auto && self.name != title
    }

    fn new(name: String, created_at: f64) -> Self {
        ProjectState {
            name,
            name_auto: false,
            self_release: SelfRelease::OFF,
            group_id: None,
            priority: ProjectPriority::Normal,
            position: 0,
            created_at,
            tldr: None,
            tldr_at: None,
            tldr_sources: 0,
            tldr_running: false,
            tldr_error: None,
            retro_running: false,
        }
    }

    /// Ein gespeichertes TL;DR, das sich nicht mehr lesen lässt, gilt als nicht vorhanden.
    fn restored(row: &ProjectRow) -> Self {
        let mut state = ProjectState::new(row.name.clone(), row.created_at);
        state.name_auto = row.name_auto;
        state.priority = row.priority;
        state.position = row.position;
        state.self_release = row.self_release;
        state.group_id = row.group_id.clone();
        state.tldr = row
            .tldr
            .as_deref()
            .and_then(|json: &str| serde_json::from_str::<ProjectTldr>(json).ok());
        if state.tldr.is_some() {
            state.tldr_at = row.tldr_at;
            state.tldr_sources = row.tldr_sources.unwrap_or(0);
        }
        state
    }
}

/// Wem Sessions und Umsetzungen gehören (ADR 084): einem Vorhaben oder einem Sprint. Die Sessions eines
/// Zuhauses teilen Workspace und Repositories. `None`: weder noch, etwa eine Ansicht ohne beides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Home<'a> {
    Project(&'a str),
    Sprint(&'a str),
    None,
}

impl<'a> Home<'a> {
    pub fn of(project_id: Option<&'a str>, sprint_id: Option<&'a str>) -> Self {
        match (project_id, sprint_id) {
            (Some(project_id), _) => Home::Project(project_id),
            (None, Some(sprint_id)) => Home::Sprint(sprint_id),
            (None, None) => Home::None,
        }
    }
}

impl<'a> From<&'a str> for Home<'a> {
    fn from(project_id: &'a str) -> Self {
        Home::Project(project_id)
    }
}

impl<'a> From<&'a String> for Home<'a> {
    fn from(project_id: &'a String) -> Self {
        Home::Project(project_id)
    }
}

/// Das Vorhaben einer Ansicht; ohne Vorhaben ist sie kein Zuhause, das sich so finden ließe.
impl<'a> From<&'a Option<String>> for Home<'a> {
    fn from(project_id: &'a Option<String>) -> Self {
        Home::of(project_id.as_deref(), None)
    }
}

impl<'a> From<&'a crate::implementation::model::ImplementationView> for Home<'a> {
    fn from(view: &'a crate::implementation::model::ImplementationView) -> Self {
        view.home()
    }
}

impl crate::implementation::model::ImplementationView {
    /// Das Vorhaben oder der Sprint, dem die Umsetzung gehört (ADR 084).
    pub fn home(&self) -> Home<'_> {
        Home::of(self.project_id.as_deref(), self.sprint_id.as_deref())
    }
}

/// Die Ticket-Worktrees der Sessions ohne Doppelte. Eine Session nach der anderen gesperrt — nie zwei
/// zugleich und nie unter der Map-Sperre.
fn ticket_worktrees_of(members: &[Arc<Session>]) -> Vec<(u32, String)> {
    let mut worktrees: Vec<(u32, String)> = Vec::new();
    for session in members {
        let session_worktrees = session.lock().ticket_worktrees.clone();
        for (position, folder) in session_worktrees {
            let is_known =
                worktrees
                    .iter()
                    .any(|(known_position, known_folder): &(u32, String)| {
                        *known_position == position && known_folder.eq_ignore_ascii_case(&folder)
                    });
            if !is_known {
                worktrees.push((position, folder));
            }
        }
    }
    worktrees
}

pub struct Session {
    pub id: String,
    /// Nach dem Anlegen unveränderlich, wie `number`. Genau eines von `project_id` und `sprint_id` ist
    /// gesetzt (ADR 084): Der Sprint-Master und die Stationen der Sprint-Umsetzung gehören zu keinem
    /// Vorhaben.
    project_id: Option<String>,
    sprint_id: Option<String>,
    number: u32,
    workspace: PathBuf,
    /// Wächst nur durch `add_repository`; die Sperre ist ein Blatt — nie zusammen mit der
    /// Sessions-Map, der Vorhaben-Sperre oder der Session-Sperre über einen Aufruf hinweg halten,
    /// nur kurz lesen oder schreiben (`repositories`, `push_repository`).
    repositories: RwLock<Vec<SessionRepository>>,
    database: Arc<Database>,
    state: Mutex<SessionState>,
    /// Gesetzt von `delete_session`: danach schreibt `persist` nichts mehr. Sonst legt ein spätes
    /// `update` (etwa das `Exited` des Agenten) die gelöschte Zeile per Upsert neu an.
    deleted: AtomicBool,
}

struct PendingRequest {
    question_kind: QuestionKind,
    questions: Vec<Question>,
    /// Die Eingabe des Werkzeugs: die Antwort schickt sie als `updatedInput` zurück.
    input: Value,
    seq: u32,
    /// Nur bei `QuestionKind::SessionTool`; die Antwort geht über dessen Kanal statt an den Agenten.
    tool: Option<session_tools::PendingTool>,
}

struct SessionState {
    name: String,
    /// Der Name ist automatisch entstanden und darf vom TL;DR nachgezogen werden; von Hand gesetzt
    /// = `false`.
    name_auto: bool,
    status: SessionStatus,
    model: ModelId,
    /// Modell in der Betriebsart Codex; `None` = Standardmodell von Codex. Das Claude-Modell darüber
    /// bleibt davon unberührt und gilt nach dem Zurückschalten.
    codex_model: Option<String>,
    effort: Effort,
    /// Denkaufwand, mit dem der laufende Prozess gestartet wurde — der lässt sich nur beim Start setzen.
    process_effort: Effort,
    /// Wert von `chrome`, mit dem der laufende Prozess gestartet wurde.
    process_chrome: bool,
    /// Browser-Zugriff (Claude in Chrome) gewünscht; wirkt ab dem nächsten Start des Agenten.
    chrome: bool,
    /// Endpunkt und Modell der Session (ADR 083); `None` = Claude oder Codex nach der Betriebsart.
    /// Gespeichert. Zwischen Claude und Endpunkt wechselt eine gestartete Session nicht (V4).
    endpoint: Option<EndpointChoice>,
    /// Backend des Endpunkts, mit dem der laufende Prozess gestartet wurde; `None` ohne Endpunkt.
    process_backend: Option<LocalBackend>,
    /// Anbieter, mit dem der laufende Prozess gestartet wurde — Claude und Codex haben beide kein
    /// Backend, ein Wechsel zwischen ihnen zeigt sich nur hier.
    process_provider: Provider,
    /// Regeln, mit denen der laufende Prozess gestartet wurde: Eine geänderte Sperre braucht einen
    /// neuen Prozess (ADR 092).
    process_behavior: Option<Behavior>,
    /// Anzahl Repositories, mit denen der laufende Prozess gestartet wurde — `--add-dir` gibt es
    /// nur beim Start, ein angehängtes Repository braucht einen neuen Prozess.
    process_repository_count: usize,
    /// Seit dem Start kam ein Worktree ins Vorhaben (ADR 093, D10): Der nächste Zug startet den Prozess mit
    /// neuen Regeln, sobald er ruht.
    stale_rules: bool,
    /// `system/init` wurde mindestens einmal gesehen. Erst dann kennt Claude die Session und
    /// erlaubt `--resume`; davor bricht es mit „No conversation found“ ab.
    has_agent_history: bool,
    mode: Mode,
    created_at: f64,
    /// Letztes Senden oder Abgeben des Agenten.
    last_activity_at: f64,
    /// Einstiegszeilen „Neues Vorhaben …“ der letzten Antwort (ADR 027, ADR 052); eine
    /// Nutzernachricht löscht sie.
    handoff_lines: Vec<HandoffLine>,
    /// Stand der Kettenbremse (ADR 052): selbst freigegebene Aufrufe in Folge; 0 = von dir gestartet.
    /// Nur im Speicher.
    auto_chain: u32,
    /// Seit wann der Agent denkt (ms seit Epoche), bis Gedankengang, Werkzeug, Text oder das Ende
    /// des Laufens kommt; nur im Speicher.
    thinking_since: Option<f64>,
    /// Begründung von `Paused` (ADR 051); nur im Speicher, gesetzt nur zusammen mit `Paused`.
    pause_reason: Option<PauseReason>,
    /// Der Status `Error` kam in diesem Lauf der App; nur im Speicher. „Bei Fehler“ einer Station startet
    /// nur dann neu, nach einem App-Neustart nicht (ADR 061).
    fresh_error: bool,
    /// Ein Subagent oder Skript, auf den der Agent nach seiner Antwort wartete, ist fertig; der Agent
    /// macht gleich von selbst weiter (`wake_if_idle`). Bis zum nächsten Status oder Prozessende hält
    /// die Session so ihren Platz (ADR 068). Nur im Speicher.
    continues_by_itself: bool,
    /// `tool_use`-IDs der Session-Werkzeuge, die `gate` schon gesehen hat. Nur im Speicher.
    seen_tool_uses: HashSet<String>,
    /// Marke von „Automatisch fortsetzen“: jedes Umlegen erhöht sie, der Zeitgeber vergleicht sie. Nur
    /// im Speicher.
    auto_resume_token: u64,
    /// Wann der User die Session zuletzt gesehen hat.
    seen_at: f64,
    /// Die Oberfläche zeigt die Session gerade (`set_viewed`); nur im Speicher.
    is_viewed: bool,
    running_ms: f64,
    running_since: Option<f64>,
    context_used: u32,
    context_window: u32,
    /// Zustand des Prompt-Caches, nur in der Betriebsart Claude (ADR 033); gespeichert.
    prompt_cache: Option<PromptCache>,
    /// `message.id` der Antwort, die den Anker von `prompt_cache` gesetzt hat; nur im Speicher.
    cache_message_id: Option<String>,
    /// `seq` des Hinweises „Verlauf zusammengefasst“, bis die Kurzfassung eintrifft; nur im Speicher.
    compact_seq: Option<u32>,
    /// Der laufende Zug ist `/compact` des Verwalters (ADR 070); nur im Speicher.
    compact_turn: bool,
    /// Die laufende Eingabe des Benutzers ist nur `/compact` (Knopf oder getippt): keine Antwort;
    /// nur im Speicher.
    compact_by_hand: bool,
    /// Der Master-Compact mit Vorbereitung läuft (ADR 070, Nachtrag „Compact mit Vorbereitung“): Solange
    /// es eine Phase gibt, geht keine Nachricht in die Session. Nur im Speicher.
    compact_phase: Option<CompactPhase>,
    /// Seit wann der Compact-Wartende in `compact_phase` auf einen Platz wartet (fester Beginn, damit er
    /// wie ein Fortsetzen Wartezeit sammelt); nur im Speicher.
    compact_due_at: Option<(CompactPhase, f64)>,
    /// „Compact abbrechen“ kam während eines Vorbereitungs- oder Erinnerungszugs: Dessen Ende löst keine
    /// neue Bitte aus; nur im Speicher, verbraucht an diesem Zugende.
    compact_abort_pending: bool,
    /// Modell, auf das Claude ausgewichen ist, bis der User wählt oder der Agent neu startet;
    /// nur im Speicher.
    fallback_model: Option<String>,
    /// `total_cost_usd` der letzten Antwort dieses Prozesses; der Wert ist über den Prozess
    /// aufsummiert, die Kosten einer Antwort sind der Zuwachs. Nur im Speicher.
    last_total_cost: f64,
    /// Letzte Aufschlüsselung des Kontexts; nur im Speicher, nach einem App-Neustart leer (ADR 008).
    context_breakdown: Option<ContextBreakdown>,
    /// Letzte Antwort auf `mcp_status`; nur im Speicher und nur, solange der Prozess lebt (ADR 013).
    mcp_servers: Option<Vec<McpServer>>,
    mcp_fetched_at: Option<f64>,
    /// Laufende Aktionen als Request-ID → (Server, Aktion).
    mcp_actions: HashMap<String, (String, McpAction)>,
    mcp_error: Option<McpActionError>,
    /// Gestartete Anmeldung, bis `mcp_status` den Server nicht mehr als `needs-auth` meldet.
    mcp_auth: Option<McpAuthWait>,
    /// Seit wann die Session ruht (`completed`/`paused`) — Grundlage für `reap_idle`.
    idle_since: Option<f64>,
    /// Seit wann die Session pausiert ist. Anders als `idle_since` löschen weder der Reaper noch ein
    /// Neustart es: Grundlage dafür, welche Nachricht des Masters die Pause überhaupt aufheben darf.
    paused_since: Option<f64>,
    /// Wann der Verwalter zuletzt versucht hat, den Prompt-Cache dieses Masters mit einem Ping
    /// warmzuhalten (ADR 082); nur im Speicher. Ein gescheiterter Ping bleibt so bis zum nächsten
    /// fälligen Zeitpunkt ohne zweiten Versuch.
    warm_ping_at: Option<f64>,
    /// Eine wiederhergestellte Session lädt ihren Verlauf erst beim ersten Zugriff (`Session::lock_loaded`).
    entries_loaded: bool,
    /// Die Session war beim Beenden aktiv: beim Laden des Verlaufs werden offene Rückfragen und
    /// laufende Werkzeug-Zeilen abgeschlossen (`settle_after_restart`).
    needs_settling: bool,
    entries: Vec<ChatEntry>,
    tool_seqs: HashMap<String, u32>,
    /// Was die laufende Antwort belegen kann (ADR 036); nur im Speicher, leer zwischen Antworten.
    turn_sources: Sources,
    /// `seq` der Text-Einträge der laufenden Antwort.
    turn_texts: Vec<u32>,
    todos_seq: Option<u32>,
    /// Offene Rückfragen und Rechte-Abfragen als (request_id, Anfrage), älteste zuerst.
    pending: Vec<(String, PendingRequest)>,
    process: Option<Arc<ClaudeProcess>>,
    /// Zählt Prozessstarts: Ausgaben eines ersetzten Prozesses verändern den Zustand nicht mehr.
    generation: u32,
    translator: Translator,
    log: VecDeque<String>,
    pause_requested: bool,
    cancel_requested: bool,
    next_request: u32,
    /// Befehle, Prozesse und Subagenten, nach `started_at` aufsteigend. Wird mit dem Verlauf geladen.
    background: Vec<BackgroundItem>,
    scratchpad_dir: Option<String>,
    /// Ordner `tasks` neben dem Scratchpad, das die Kommandozeile selbst meldet: dort schreibt sie
    /// die Ausgabe laufender Vordergrund-Befehle nach `<task_id>.output`. Nicht dokumentiert, nur
    /// im Speicher.
    cli_tasks_dir: Option<PathBuf>,
    /// Das Scratchpad der Kommandozeile, wie sie es mit `system/init` meldet; gespeichert (ADR 091,
    /// Nachtrag Stufe 2) und Teil der Grenze der Session-Dateien.
    cli_scratchpad_dir: Option<String>,
    /// Einträge, deren Ausgabedatei gerade ein Wächter liest (`run_watch`); höchstens einer je Eintrag.
    watched_runs: HashSet<String>,
    /// Ordner `.artefakte` des Vorhabens, gesetzt bei jedem Agent-Start; daran erkennt `apply_event`
    /// Artefakte.
    artifacts_dir: Option<PathBuf>,
    /// Woran die Ticket-Worktrees der Repositories und ihrer inneren Repositories zu erkennen sind;
    /// beim Anlegen, Laden und jedem Agent-Start neu bestimmt (liest die Verzeichnisse der Repositories).
    ticket_roots: Vec<TicketRoot>,
    /// Ticket-Worktrees, die der Agent oder ein Subagent benutzt hat, als (Position, Ordnername).
    ticket_worktrees: Vec<(u32, String)>,
    /// Schlüssel der Überschneidung, deren Satz der Agent zuletzt bekam (ADR 037); nur im Speicher.
    last_overlap_key: Option<String>,
    tldr: Option<SessionTldr>,
    tldr_at: Option<f64>,
    /// Anzahl Chat-Einträge, die `tldr` kannte; 0 ohne TL;DR.
    tldr_seq: u32,
    /// Laufzustand und Fehler eines TL;DR-Laufs gibt es nur im Speicher.
    tldr_running: bool,
    tldr_error: Option<String>,
    /// Haken der Einstiegsansicht einer neuen Session; nur im Speicher, Standard gesetzt.
    carries_project_tldr: bool,
    /// Nebenfragen gibt es nur im Speicher (ADR 044), neueste zuletzt.
    side: Vec<SideQuestion>,
    /// Umsetzung, deren Station diese Session ist (ADR 048); beim App-Start aus der Datenbank,
    /// sonst beim Start der Station gesetzt.
    station_of: Option<String>,
    /// Umsetzung des Sprints, deren Sprint-Station diese Session als Master ihres Kind-Vorhabens meldet
    /// (ADR 084); keine Station (`station_of` bleibt leer, S6 und D9 greifen nicht). Ihr Zugende weckt den
    /// Sprint-Master, wenn eine Meldung liegt. Beim App-Start aus der Datenbank.
    sprint_station_of: Option<String>,
    /// Ordner, die der Agent nur lesen darf (S2, ADR 084): beim Sprint-Master Workspace und Haupt-Checkouts
    /// der Vorhaben seines Sprints. Wirksam beim nächsten Start des Agenten.
    read_only_dirs: Vec<PathBuf>,
    /// Die offene Rückfrage reicht im laufenden Sprint hoch (ADR 084, F4): bei welchem Master sie liegt und
    /// über wen sie ging. Nur im Speicher; gilt nur, solange die Frage offen ist (`pending`).
    question_relay: Option<QuestionRelay>,
    /// Umsetzung, zu der diese Session eine Rückfrage ist (ADR 048); gespeichert.
    inquiry_of: Option<String>,
    /// Systemprompt der Station, festgehalten beim Start der Station (ADR 060); gespeichert. Jeder
    /// Prozessstart und jede Nebenfrage nimmt genau diese Bytes (Prompt-Cache, ADR 044).
    agent_prompt: Option<String>,
    /// Lagebericht (ohne Zeile „Lage“), den diese Rückfrage zuletzt als Anhang bekam; nur im
    /// Speicher — nach einem Neustart hängt das nächste Senden den Bericht neu an.
    last_report: Option<String>,
    /// Der Wächter des laufenden Zugs, wenn er mit „Plane Vorhaben“ begann (ADR 062); nur im
    /// Speicher. Jeder neue Zug setzt ihn neu, die Antwort auf eine Rückfrage und eine Erinnerung des
    /// Wächters lassen ihn stehen.
    plan_guard: Option<PlanGuard>,
    /// Das Zugende der letzten abgegebenen Antwort einer Session ohne Station, ihr Auszug und die Art,
    /// die der Agent mit `verwalter_notify_user` gemeldet hat (Dashboard, ADR 071, ADR 077); gespeichert.
    /// `answer_kind` und `answer_line` setzt das Zugende aus `notified`, jede neue Eingabe löscht sie.
    answer_at: Option<f64>,
    answer_excerpt: Option<String>,
    answer_kind: Option<String>,
    answer_line: Option<String>,
    /// Zeitpunkt von „Gelesen“ im Dashboard; gespeichert.
    card_dismissed_at: Option<f64>,
    /// Der Wert von `card_dismissed_at` vor dem letzten „Gelesen“, für „Rückgängig“; nur im Speicher,
    /// `None`: nichts gemerkt (nach einem Neustart oder nach dem Zurücknehmen).
    card_dismissed_prev: Option<Option<f64>>,
    /// Der letzte Aufruf von `verwalter_notify_user` in diesem Zug (ADR 077); nur im Speicher. Erst ein
    /// abgeschlossenes Zugende macht daraus Art und Zeile der Karte; Pause, Fehler, Abbruch und jede neue
    /// Eingabe verwerfen ihn.
    notified: Option<Notification>,
}

/// Eine Session, wie `SessionRegistry::restore` sie aus der Datenbank liest.
struct StoredSession {
    row: SessionRow,
    repositories: Vec<SessionRepository>,
    ticket_worktrees: Vec<(u32, String)>,
    station_of: Option<String>,
}

/// Alles, woraus `SessionRegistry::create_project` ein Vorhaben mit seiner ersten Session anlegt.
pub struct NewSession<'a> {
    pub task: &'a str,
    pub attachment_ids: &'a [String],
    pub repository_ids: &'a [String],
    pub model: ModelId,
    /// Modell in der Betriebsart Codex; `None` = Standardmodell von Codex.
    pub codex_model: Option<String>,
    pub effort: Effort,
    pub mode: Mode,
    /// Gruppe, in der das Vorhaben startet; `None` = ohne Gruppe.
    pub group_id: Option<String>,
}

impl NewSession<'_> {
    /// Der Auftrag eines neuen Vorhabens ist die erste Nachricht: leer wie bei `send` nur mit Anhang.
    fn refuse_empty_task(&self) -> Result<(), CommandError> {
        refuse_empty_message(self.task, self.attachment_ids, &[])
    }
}

/// Was `start_turn` vor der Session-Sperre braucht (`prepare_turn`).
struct TurnInput {
    /// Als Text, weil eine offene Rückfrage sich auch ohne erreichbaren Endpunkt beantworten lässt.
    backend: Result<(Provider, Option<LocalBackend>), String>,
    /// Die Nachricht mit dem Stand des Vorhabens.
    carried: Option<String>,
    overlap: Option<SessionOverlap>,
}

/// Wer eine Antwort des Agenten auslöst. Eine Nachricht einer Session lässt `seen_at` und
/// `auto_chain` stehen und hat weder Anhänge noch Kommentare.
enum TurnOrigin<'a> {
    User {
        attachment_ids: &'a [String],
        comments: &'a [ReviewComment],
        folders: &'a [Option<PathBuf>],
        skill: Option<SkillRef>,
        report_update: Option<&'a ReportUpdate>,
        /// Das Gerät, von dem ein Gast sendet (ADR 059); `None`: die eigene Oberfläche.
        device: Option<&'a str>,
        /// „Plane Vorhaben“ (ADR 062): Der Agent bekommt `plan_prompt` mit dem Text, der Chat zeigt
        /// nur den Text.
        planning: PlanTurn,
        /// Betreff der ersten Nachricht einer Station (ADR 072): `/<skill>` bleibt die erste Zeile, der
        /// Rest geht über eine Referenz an den Agenten, der Chat zeigt den ganzen Text.
        station_subject: Option<(&'a str, &'a SessionRef)>,
    },
    /// `/compact` durch den Verwalter (ADR 070): keine Eingabe, kein Eintrag, keine Antwort.
    Compact,
    /// Eine eingereihte eigene Nachricht (Taiga-Story 190): Text, Anhänge, Kommentare und Skill stehen
    /// schon im Eintrag `seq`, der Zug legt keinen zweiten an und nimmt dem Eintrag nur `queued`.
    Queued {
        seq: u32,
        folders: &'a [Option<PathBuf>],
        /// Der erste Zug eines Sprint-Masters ist sein Planungszug (ADR 084): `plan_prompt` und Wächter
        /// wie bei „Plane Vorhaben“.
        planning: PlanTurn,
    },
    Session {
        sender: &'a SessionRef,
        /// Mit Betreff geht der Text über eine Referenz an den Agenten (ADR 072), wenn er sie lesen kann.
        reference: Option<Reference<'a>>,
        /// Betreff nur am Chat-Eintrag; der Text an den Agenten bleibt, wie er ist (Bitte und Erinnerung
        /// des Compacts, ADR 070). Mit `reference` gilt dessen Betreff.
        chat_subject: Option<&'a str>,
    },
}

/// Der Betreff am Chat-Eintrag einer Sitzungsnachricht: der der Referenz (außer bei „Gemeldet“, da steht
/// er schon im Text), sonst der eigene `chat_subject`.
fn session_entry_subject<'a>(
    reference: Option<Reference<'a>>,
    chat_subject: Option<&'a str>,
) -> Option<&'a str> {
    reference
        .filter(|found: &Reference<'_>| found.note.is_none())
        .map(|found: Reference<'_>| found.subject)
        .or(chat_subject)
}

/// Claude- und Endpunkt-Sessions haben `verwalter_read_message`; Codex bekommt den ganzen Text (ADR 072,
/// ADR 083). Die einzige Stelle, die das für Nachrichten, Rückgaben und erste Nachrichten entscheidet.
fn readable<T>(by_reference: Option<T>, provider: impl Into<Provider>) -> Option<T> {
    let provider: Provider = provider.into();
    by_reference.filter(|_| has_session_tools(&provider))
}

/// Die Session-Werkzeuge hat jeder Anbieter mit MCP-Zugang: Claude und die Endpunkte, nicht Codex
/// (ADR 046, 083).
fn has_session_tools(provider: &Provider) -> bool {
    *provider != Provider::Codex
}

/// Der Text der ersten Nachricht einer Station an den Agenten: mit Betreff in einer Claude-Session über
/// eine Referenz, sonst der Text selbst.
fn station_agent_text<'t>(
    session: &Session,
    text: &'t str,
    station: Option<(&str, &SessionRef)>,
    provider: impl Into<Provider>,
) -> Result<Cow<'t, str>, CommandError> {
    Ok(match readable(station, provider) {
        Some((subject, sender)) => Cow::Owned(session_tools::station_message(
            session, sender, text, subject,
        )?),
        None => Cow::Borrowed(text),
    })
}

/// V4: Vor dem ersten Start ist jeder Wechsel erlaubt, danach nur einer zwischen Modellen desselben
/// Endpunkts.
fn endpoint_change_allowed(
    status: SessionStatus,
    old: Option<&EndpointChoice>,
    new: Option<&EndpointChoice>,
) -> bool {
    status == SessionStatus::New
        || matches!((old, new), (Some(old), Some(new)) if old.endpoint_id == new.endpoint_id)
}

/// Wie ein Zug zum Wächter steht (ADR 062).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlanTurn {
    /// Ein gewöhnlicher Zug: Er beendet die Prüfung.
    No,
    /// „Plane Vorhaben“: ein neuer Wächter.
    Start,
    /// Die Erinnerung des Wächters: Er bleibt mit seinem Zähler.
    Reminder,
}

/// Angaben für einen neuen Eintrag im Hintergrund-Panel (`start_new_background`).
struct NewBackground {
    id: String,
    tool_use_id: String,
    kind: BackgroundKind,
    title: String,
    subagent_type: Option<String>,
    description: Option<String>,
}

/// Was nach dem Freigeben der Sperre hinausgeht.
#[derive(Default)]
struct Outbox {
    entries: Vec<ChatEntry>,
    summary_dirty: bool,
    summary: Option<SessionSummary>,
    /// Fortschritt oder letzte Zeile eines laufenden Eintrags hat sich geändert: nur die Oberfläche
    /// erfährt es, gespeichert wird nichts.
    live_changed: bool,
    /// Neu zu beobachtende Ausgabedateien als (ID des Eintrags, Datei); die Wächter starten nach
    /// dem Freigeben der Sperre.
    run_watches: Vec<(String, String)>,
    /// IDs neu gestarteter Einträge der Art Befehl oder Prozess; `persist` schätzt ihre Dauer.
    run_starts: Vec<String>,
    /// Erfolgreiche Läufe als (Befehl, Dauer ms, Ende ms) fürs Laufzeit-Gedächtnis.
    run_records: Vec<(String, f64, f64)>,
    lines: Vec<String>,
    process: Option<Arc<ClaudeProcess>>,
    retire: bool,
    /// Geänderte Hintergrund-Einträge (Kopien).
    background: Vec<BackgroundItem>,
    /// Ausgaben von Befehlen als (id, Ausgabe, gekürzt).
    outputs: Vec<(String, String, bool)>,
    /// Eingaben und Ausgaben von Werkzeug-Aufrufen als (tool_use_id, Text, gekürzt), ADR 042.
    tool_inputs: Vec<(String, String, bool)>,
    tool_outputs: Vec<(String, String, bool)>,
    background_changed: bool,
    context_changed: bool,
    mcp_changed: bool,
    /// Neu gemeldeter Scratchpad-Ordner, der für das Asset-Protokoll freigegeben wird.
    scratchpad_dir: Option<String>,
    /// Neu gemeldetes Scratchpad der Kommandozeile, das `persist` speichert.
    cli_scratchpad_dir: Option<String>,
    /// Absolute Pfade aus neuen Antworten als (Pfad, ms), ADR 091 (Nachtrag Stufe 2).
    links: Vec<(String, f64)>,
    /// Neu zugeordnete Ticket-Worktrees als (Position, Ordnername).
    ticket_worktrees: Vec<(u32, String)>,
    /// Von Agent oder Subagent geschriebene Dateien als (normalisierter Pfad, ms).
    touched_files: Vec<(String, f64)>,
    /// Die Token neuer Antworten des Modells (ADR 080).
    token_rows: Vec<token_usage::TokenRow>,
    /// Zeitfenster beendeter Git-Befehle; nach dem Freigeben der Sperre sucht ein Thread darin die
    /// eigenen Commits.
    commit_windows: Vec<(f64, f64)>,
    /// Adressen, die nach dem Freigeben der Sperre im Browser geöffnet werden (MCP-Anmeldung).
    open_urls: Vec<String>,
    /// Jüngster Kontingent-Stand aus einer Antwort des Claude-Abos.
    rate_limit: Option<RateLimitInfo>,
    /// Die Antwort endete als abgeschlossen; nach dem Freigeben der Sperre läuft ein Durchgang der
    /// globalen Warteschlange, der auch die Session-Nachrichten zustellt (ADR 052, 068).
    turn_completed: bool,
    /// Die Session belegt nach `update` einen Platz oder gibt ihn frei (ADR 068, `holds_slot` vorher und
    /// nachher): nach dem Freigeben der Sperre läuft ein Durchgang.
    slots_changed: bool,
    /// Die Session einer Station ist nicht mehr aktiv (fertig, pausiert, Fehler, Abbruch): nach dem
    /// Freigeben der Sperre plant die Umsetzung ihre Warteschlange neu (ADR 061).
    station_idle: Option<String>,
    /// Der Zeitgeber von „Automatisch fortsetzen“ einer Station ging ohne neuen Status aus (Schalter
    /// aus, Senden gescheitert): nach dem Freigeben der Sperre plant die Umsetzung ihre Warteschlange
    /// neu (ADR 064). Nicht `station_idle`: dessen Haken schaltete wieder scharf.
    station_disarmed: Option<String>,
    /// Eine weitere Kontingent-Meldung an eine Session mit scharfem Zeitgeber nannte eine neue
    /// Rücksetzzeit: nach dem Freigeben der Sperre startet der Zeitgeber für sie neu, denn `spawn`
    /// läuft nie unter der Sperre (ADR 064, Nachtrag 2026-11-24). Der alte ist mit der neuen Marke
    /// nicht mehr aktuell.
    restart_auto_resume: Option<ArmedResume>,
    /// Die Session einer Station hat eine Rückfrage gestellt (Umsetzung, Kennung der Rückfrage): nach
    /// dem Freigeben der Sperre weckt die Umsetzung ihren Ersteller (ADR 061).
    station_asks: Option<(String, String)>,
    /// Die Session hat eine Frage an den Nutzer gestellt (Kennung der Rückfrage): nach dem Freigeben der
    /// Sperre prüft die Registry, ob sie im laufenden Sprint an einen Master hochreicht (ADR 084, F4).
    asked_user: Option<String>,
    /// Der Wächter erinnert an `implementation_create`; nach dem Freigeben der Sperre geht die
    /// Erinnerung hinaus (ADR 062).
    plan_reminder: bool,
    /// Befehlsliste aus `system/init`; gespeichert nach dem Freigeben der Sperre.
    slash_commands: Option<Vec<String>>,
    /// Ein Zug endete abgeschlossen: nach dem Freigeben der Sperre prüft ein Thread, ob die Session
    /// `/compact` bekommt (ADR 070).
    compact: bool,
    /// Die Phase des Compacts hat gewechselt: Die wartenden Nachrichten der Session nennen einen neuen
    /// Grund (`waitsFor`), also meldet die Registry `inbox://changed`, auch ohne Durchgang.
    inbox_changed: bool,
}

/// Modell, Codex-Modell und Denkaufwand einer neuen Session (Taiga 47): die Einstellungen. Ein
/// ausdrücklich genanntes Modell gewinnt, der Denkaufwand kommt auch dann aus den Einstellungen. Das
/// Codex-Modell `None` heißt „Standard von Codex“. Der Modus bleibt der der Vorgängerin.
pub(crate) fn new_session_defaults(
    settings: &settings::model::Settings,
    model: Option<ModelId>,
) -> (ModelId, Option<String>, Effort) {
    (
        model.unwrap_or(settings.default_model),
        settings.default_codex_model.clone(),
        settings.default_effort,
    )
}

impl SessionRegistry {
    pub fn new(database: Arc<Database>, remote: Arc<RemoteControl>) -> SessionRegistry {
        SessionRegistry {
            sessions: Mutex::new(HashMap::new()),
            projects: Mutex::new(HashMap::new()),
            viewed: Mutex::new(HashMap::new()),
            database,
            implementation_countdowns: Mutex::new(Countdowns::default()),
            remote,
            share_sync: Mutex::new(()),
            inbox_seen: Mutex::new(Vec::new()),
            sprint_user_questions: Mutex::new(HashMap::new()),
            release_relays: Mutex::new(HashMap::new()),
            worktree_refusals: Mutex::new(HashMap::new()),
            worktree_creation: Mutex::new(()),
            station_waits: Mutex::new(HashMap::new()),
            worktree_claims: Mutex::new(HashMap::new()),
            worktree_disk_watch: Mutex::new(DiskWatch::default()),
            worktree_disk_measuring: AtomicBool::new(false),
        }
    }

    /// Lädt alle nicht archivierten Vorhaben und Sessions aus der Datenbank, ohne Verlauf und ohne
    /// Agenten. Eine vorher aktive Session ist danach pausiert (auch in der Datenbank).
    pub fn restore(
        app: &AppHandle,
        database: Arc<Database>,
        remote: Arc<RemoteControl>,
    ) -> Result<SessionRegistry, CommandError> {
        let (project_list, loaded): (Vec<ProjectRow>, Vec<StoredSession>) =
            database.with(|connection| {
                let project_list = project_rows::load_active(connection)?;
                let rows = session_rows::load_active(connection)?;
                let stations: HashMap<String, String> =
                    implementation_rows::station_sessions(connection)?
                        .into_iter()
                        .collect();
                let loaded = rows
                    .into_iter()
                    .map(|row: SessionRow| {
                        let repositories = session_repositories::load(connection, &row.id)?;
                        let ticket_worktrees = session_ticket_worktrees::load(connection, &row.id)?;
                        Ok(StoredSession {
                            station_of: stations.get(&row.id).cloned(),
                            row,
                            repositories,
                            ticket_worktrees,
                        })
                    })
                    .collect::<Result<Vec<StoredSession>, CommandError>>()?;
                Ok((project_list, loaded))
            })?;
        let registry = SessionRegistry::new(Arc::clone(&database), remote);
        {
            let mut projects = registry.lock_projects();
            for project in project_list {
                projects.insert(project.id.clone(), ProjectState::restored(&project));
            }
            // Kein Vorhaben wird erfunden (ADR 084): Eine Session ohne Vorhaben gehört zu einem Sprint,
            // und `load_active` lässt Zeilen ohne beides weg.
        }
        let mut interrupted: Vec<SessionRow> = Vec::new();
        let mut built: Vec<Arc<Session>> = Vec::with_capacity(loaded.len());
        for stored in loaded {
            let (session, paused_row) = build_session(app, &database, stored)?;
            built.push(session);
            interrupted.extend(paused_row);
        }
        {
            let mut sessions = registry.lock_sessions();
            for session in built {
                sessions.insert(session.id.clone(), session);
            }
        }
        write_paused(&database, &interrupted)?;
        registry.restore_sprint_stations();
        Ok(registry)
    }

    /// Anbieter einer Session (ADR 083, Vertrag V-E): die eine Abfrage im Kern. Claude nur ohne
    /// Endpunkt und bei Betriebsart Claude. Sperrt die Session kurz; nie unter ihrer Sperre aufrufen.
    pub fn provider_of(&self, session: &Session) -> Result<Provider, CommandError> {
        let endpoint = session.lock().endpoint.clone();
        Ok(Provider::of(
            settings::load(&self.database)?.operating_mode,
            endpoint.as_ref(),
        ))
    }

    /// Endpunkt und Modell der Session; `None` = Claude oder Codex nach der Betriebsart.
    pub fn endpoint_of(&self, session_id: &str) -> Result<Option<EndpointChoice>, CommandError> {
        Ok(self.get(session_id)?.lock().endpoint.clone())
    }

    /// Anbieter und, für einen Endpunkt, das geprüfte Backend (V8: Endpunkt gelöscht, nicht
    /// erreichbar, Schlüssel abgelehnt oder Modell nicht mehr im Angebot ist ein Satz). Fragt den
    /// Server — nie unter einer Session- oder Vorhaben-Sperre aufrufen.
    fn agent_backend(
        &self,
        endpoint: Option<&EndpointChoice>,
    ) -> Result<(Provider, Option<LocalBackend>), CommandError> {
        let provider = Provider::of(settings::load(&self.database)?.operating_mode, endpoint);
        let backend = match &provider {
            Provider::Endpoint(choice) => Some(local::resolve(&self.database, choice)?),
            Provider::Claude | Provider::Codex => None,
        };
        Ok((provider, backend))
    }

    /// Legt ein Vorhaben mit seiner Session `#1` an: Workspace, Basis jedes Repositorys, beide
    /// Datenbankzeilen, dann der Agent mit der Aufgabe. Alles oder nichts: scheitert ein Schritt,
    /// bleibt weder der Workspace-Ordner noch eine Datenbankzeile zurück. Worktrees und Branches
    /// legt die App nicht an (ADR 010).
    /// `name`: der Name des Vorhabens aus der Namensvorlage (ADR 075, A1); leer oder `None` wie
    /// bisher der erste Satz des Auftrags. Session 1 heißt immer nach dem ersten Satz. `endpoint`: das
    /// Endpunkt-Modell der Session (ADR 083); `None` = Claude oder Codex nach der Betriebsart.
    pub fn create_project(
        &self,
        app: &AppHandle,
        request: NewSession<'_>,
        name: Option<&str>,
        endpoint: Option<EndpointChoice>,
    ) -> Result<ProjectCreated, CommandError> {
        // Vor allem anderen: ein leerer Auftrag und eine unbekannte Gruppe lassen nichts zurück.
        request.refuse_empty_task()?;
        let NewSession {
            task,
            attachment_ids,
            repository_ids,
            model,
            codex_model,
            effort,
            mode,
            group_id,
        } = request;
        if let Some(group_id) = &group_id {
            self.database
                .with(|connection| group_rows::require(connection, group_id))?;
        }
        // Vor dem Workspace: ein Fehler (Endpunkt nicht erreichbar, V8) lässt nichts zurück.
        let (provider, backend) = self.agent_backend(endpoint.as_ref())?;
        let default_self_release = settings::load(&self.database)?.default_self_release;
        match provider {
            Provider::Codex => {
                find_codex().ok_or(CommandError::CodexNotFound)?;
            }
            Provider::Claude => {
                find_claude().ok_or(CommandError::ClaudeNotFound)?;
            }
            Provider::Endpoint(_) => {}
        }
        let rows = self
            .database
            .with(|connection| repository_rows::get_many(connection, repository_ids))?;
        let repositories = worktrees::main_checkouts(&rows)?;
        let project_id = uuid::Uuid::new_v4().to_string();
        let id = uuid::Uuid::new_v4().to_string();
        let (project_name, project_name_auto) = project_name(task, name);
        let name = name_from_task(task);
        let workspace = new_session_workspace(app, &project_id)?;
        let task_attachments =
            match attachments::take_for_workspace(app, attachment_ids, &workspace) {
                Ok(taken) => taken,
                Err(error) => {
                    let _ = fs::remove_dir_all(&workspace);
                    return Err(error);
                }
            };
        // Skills liegen im Haupt-Checkout.
        let repository_roots: Vec<(String, PathBuf)> = rows
            .iter()
            .map(|row: &repository_rows::RepositoryRow| {
                (row.name.clone(), PathBuf::from(&row.path))
            })
            .collect();
        let task_skill: Option<SkillRef> = home_dir(app).ok().and_then(|home: PathBuf| {
            skills::match_invocation(task, &skills::collect(&home, &repository_roots))
        });
        let mut state = SessionState::new(name, model, effort, mode);
        state.name_auto = true;
        state.codex_model = codex_model;
        state.endpoint = endpoint;
        state.ticket_roots = worktrees::ticket_roots(&repositories);
        let mut project = ProjectState::new(project_name, state.created_at);
        project.name_auto = project_name_auto;
        project.self_release = default_self_release;
        project.group_id.clone_from(&group_id);
        project.position = self
            .database
            .with(|connection| project_rows::next_top_position(connection))?;
        let session = Arc::new(Session {
            id: id.clone(),
            project_id: Some(project_id.clone()),
            sprint_id: None,
            number: 1,
            workspace,
            repositories: RwLock::new(repositories),
            database: Arc::clone(&self.database),
            state: Mutex::new(state),
            deleted: AtomicBool::new(false),
        });
        // Reihenfolge der Verweise: Vorhaben ← Session ← `session_repositories`.
        let row = row_of(&session, &session.lock());
        let project_row = ProjectRow {
            id: project_id.clone(),
            name: project.name.clone(),
            created_at: project.created_at,
            tldr: None,
            tldr_at: None,
            tldr_sources: None,
            name_auto: project_name_auto,
            self_release: default_self_release,
            group_id,
            priority: project.priority,
            position: project.position,
        };
        let saved = self.database.with(|connection| {
            project_rows::insert(connection, &project_row)?;
            session_rows::upsert(connection, &row)?;
            session_repositories::insert_all(connection, &id, &session.repositories())
        });
        if let Err(error) = saved {
            self.discard_created(&session);
            return Err(error);
        }
        self.lock_projects().insert(project_id.clone(), project);
        self.lock_sessions()
            .insert(id.clone(), Arc::clone(&session));
        // Ein neues Vorhaben in einer freigegebenen Gruppe ist gleich freigegeben (G1). Ein Fehler
        // beim Lesen lässt es unfreigegeben; der nächste Abgleich holt es nach.
        let _ = self.sync_shared(app, false);
        let created = update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                // Ohne diese Zeile bekäme die neue Session nie ihre Datenbankzeile.
                outbox.summary_dirty = true;
                start_process(app, &session, state, outbox, &provider, backend.as_ref())?;
                let line = message_line(task, &task_attachments)?;
                state.push_user(outbox, task, task_attachments, task_skill, Vec::new(), None);
                outbox.write(state, line)?;
                Ok(summarize(&session, state))
            },
        );
        let session_summary = match created {
            Ok(summary) => summary,
            Err(error) => {
                self.lock_sessions().remove(&id);
                self.lock_projects().remove(&project_id);
                self.discard_created(&session);
                return Err(error);
            }
        };
        self.start_auto_title(app, &id, task);
        Ok(ProjectCreated {
            project: self.project_summary(&project_id)?,
            session: session_summary,
        })
    }

    /// Legt im Vorhaben eine Session im Status „Neu“ an: kein Agent, kein Verlauf. Modell,
    /// Denkaufwand, Modus, Workspace und Repositories kommen von der Session mit der höchsten
    /// Nummer. Gibt es schon eine nicht gestartete Session, kommt diese zurück.
    pub fn create_in_project(&self, project_id: &str) -> Result<SessionSummary, CommandError> {
        for member in self.project_members(project_id) {
            let state = member.lock();
            if state.status == SessionStatus::New {
                return Ok(summarize(&member, &state));
            }
        }
        self.create_fresh_in_project(project_id)
    }

    /// Wie `create_in_project`, legt aber immer eine neue Session an — auch wenn eine im Status
    /// „Neu“ wartet (Stationen einer Umsetzung, ADR 048). Modell, Codex-Modell und Denkaufwand
    /// kommen aus den Einstellungen (Taiga 47), der Modus von der Session mit der höchsten Nummer.
    pub fn create_fresh_in_project(
        &self,
        project_id: &str,
    ) -> Result<SessionSummary, CommandError> {
        self.create_fresh_in(Home::Project(project_id))
    }

    /// Wie `create_fresh_in_project`, im Vorhaben oder im Sprint (ADR 084): Eine Station der Umsetzung
    /// eines Sprints gehört zum Sprint und arbeitet in seinem Workspace.
    pub fn create_fresh_in(&self, home: Home<'_>) -> Result<SessionSummary, CommandError> {
        let Some(latest) = self
            .members_of(home)
            .into_iter()
            .max_by_key(|session: &Arc<Session>| session.number)
        else {
            return Err(home_not_found(home));
        };
        let mode = latest.lock().mode;
        let settings = settings::load(&self.database)?;
        let (model, codex_model, effort) = new_session_defaults(&settings, None);
        // Eine neue Session übernimmt den Standard-Endpunkt (ADR 083, A1).
        let endpoint = settings.default_endpoint;
        let session = self.insert_new_session(home, |number: u32| {
            let mut state = SessionState::new(format!("Session {number}"), model, effort, mode);
            state.codex_model = codex_model;
            state.endpoint = endpoint;
            state.status = SessionStatus::New;
            state
        })?;
        let summary = summarize(&session, &session.lock());
        Ok(summary)
    }

    /// Legt eine Session im Vorhaben an, mit Workspace und Repositories der Session mit der höchsten
    /// Nummer; `build` bekommt ihre Nummer. Zwei gleichzeitige Aufrufe bekommen verschiedene Nummern.
    fn insert_new_session(
        &self,
        home: Home<'_>,
        build: impl FnOnce(u32) -> SessionState,
    ) -> Result<Arc<Session>, CommandError> {
        // Die Vorhaben-Sperre hält ein gleichzeitiges `add_repository` an, bis die neue Session in
        // der Map steht — sonst verpasste sie das angehängte Repository. Die Sperre der neuen
        // Session (`row_of`) darunter kann sich nicht verklemmen: solange sie in keiner Map steht,
        // kennt sie niemand sonst.
        let projects = self.lock_projects();
        let members = self.members_of(home);
        let Some(latest) = members.last() else {
            return Err(home_not_found(home));
        };
        let number = latest.number + 1;
        let id = uuid::Uuid::new_v4().to_string();
        let mut state = build(number);
        let repositories = latest.repositories();
        state.ticket_roots = worktrees::ticket_roots(&repositories);
        let session = Arc::new(Session {
            id: id.clone(),
            project_id: latest.project_id.clone(),
            sprint_id: latest.sprint_id.clone(),
            number,
            workspace: latest.workspace.clone(),
            repositories: RwLock::new(repositories.clone()),
            database: Arc::clone(&self.database),
            state: Mutex::new(state),
            deleted: AtomicBool::new(false),
        });
        let row = row_of(&session, &session.lock());
        let saved = self.database.with(|connection| {
            session_rows::upsert(connection, &row)?;
            session_repositories::insert_all(connection, &id, &repositories)
        });
        if let Err(error) = saved {
            // Der Workspace gehört dem Vorhaben und bleibt liegen.
            let _ = self
                .database
                .with(|connection| session_rows::delete(connection, &id));
            return Err(error);
        }
        self.lock_sessions().insert(id, Arc::clone(&session));
        drop(projects);
        Ok(session)
    }

    /// Rückbau eines Vorhabens, dessen Anlegen gescheitert ist. Die Zeilen einer nie gestarteten
    /// Session kämen sonst beim nächsten Start als Geister-Vorhaben wieder. Hält Windows den
    /// Workspace-Ordner noch fest, bleibt er liegen — für den Nutzer kein Fehler.
    fn discard_created(&self, session: &Session) {
        // Erst die Session (löscht über `ON DELETE CASCADE` auch Chat-Einträge und
        // `session_repositories`), dann das Vorhaben, auf das sie verweist.
        let _ = self.database.with(|connection| {
            session_rows::delete(connection, &session.id)?;
            match session.project_id() {
                Some(project_id) => project_rows::delete(connection, project_id),
                None => Ok(()),
            }
        });
        let _ = fs::remove_dir_all(&session.workspace);
    }

    /// Unbekanntes Vorhaben → Fehler.
    pub fn project_summary(&self, project_id: &str) -> Result<ProjectSummary, CommandError> {
        let (name, created_at, self_release, group_id, priority, position) = {
            let projects = self.lock_projects();
            let project = projects
                .get(project_id)
                .ok_or_else(|| project_not_found(project_id))?;
            (
                project.name.clone(),
                project.created_at,
                project.self_release,
                project.group_id.clone(),
                project.priority,
                project.position,
            )
        };
        Ok(ProjectSummary {
            id: project_id.to_owned(),
            name,
            created_at,
            repository_names: self.project_repository_names(project_id),
            self_release,
            group_id,
            access: self.remote.with(|control| control.access(project_id)),
            priority,
            position,
            behavior: self
                .database
                .with(|connection| behavior_rows::project(connection, project_id))
                .unwrap_or_default(),
        })
    }

    /// Legt den Schalter „Automatisch fortsetzen“ um (ADR 051); `true` startet den Zeitgeber.
    pub fn set_auto_resume(
        &self,
        app: &AppHandle,
        session_id: &str,
        enabled: bool,
    ) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        let armed: Option<ArmedResume> = update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| state.set_auto_resume(outbox, enabled),
        )?;
        if let Some(armed) = armed {
            auto_resume::spawn(app, session_id, armed);
        }
        Ok(())
    }

    /// Die Station dieser Session ist angenommen (ADR 074): Ruht die Session, endet ihr Agent wie beim
    /// Leerlauf-Reaper (`SessionState::release_agent`).
    pub fn release_agent(&self, app: &AppHandle, session_id: &str) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                state.release_agent(outbox);
                Ok(())
            },
        )
    }

    /// `false` auch, wenn die Session verschwunden ist.
    pub(crate) fn auto_resume_is_current(&self, session_id: &str, armed: ArmedResume) -> bool {
        self.get(session_id)
            .is_ok_and(|session: Arc<Session>| session.lock().auto_resume_is_current(armed))
    }

    /// Das Senden ist gescheitert: Karte im Verlauf, Schalter aus, kein Wiederholen. Die Session bleibt
    /// pausiert, außer `send` kam schon bis zum Schreiben an den Prozess: dann steht sie wie bei jeder
    /// Nachricht auf `Running`, und das Ende des Prozesses setzt `Error`.
    pub(crate) fn fail_auto_resume(&self, app: &AppHandle, session_id: &str, message: String) {
        let Ok(session) = self.get(session_id) else {
            return;
        };
        session.log_line(format!(
            "Automatisches Fortsetzen fehlgeschlagen: {message}"
        ));
        let _ = update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                state.auto_resume_failed(outbox, message);
                Ok(())
            },
        );
    }

    /// Die Repositories der Session mit der kleinsten Nummer — alle Sessions teilen dieselben.
    /// Ohne Session-Sperre; die Repositories werden erst nach dem Freigeben der Map gelesen.
    fn project_repository_names(&self, project_id: &str) -> Vec<String> {
        let first: Option<Arc<Session>> = self
            .lock_sessions()
            .values()
            .filter(|session: &&Arc<Session>| session.project_id() == Some(project_id))
            .min_by_key(|session: &&Arc<Session>| session.number)
            .cloned();
        first
            .map(|session: Arc<Session>| {
                session
                    .repositories()
                    .into_iter()
                    .map(|repository: SessionRepository| repository.name)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Neueste zuerst.
    pub fn list_projects(&self) -> Vec<ProjectSummary> {
        let ids: Vec<String> = self.lock_projects().keys().cloned().collect();
        let mut summaries: Vec<ProjectSummary> = ids
            .iter()
            .filter_map(|id: &String| self.project_summary(id).ok())
            .collect();
        summaries.sort_by(|left: &ProjectSummary, right: &ProjectSummary| {
            left.position
                .cmp(&right.position)
                .then_with(|| right.created_at.total_cmp(&left.created_at))
        });
        summaries
    }

    pub fn rename_project(
        &self,
        app: &AppHandle,
        project_id: &str,
        name: &str,
    ) -> Result<(), CommandError> {
        let name = trimmed_name(name)?;
        if !self.lock_projects().contains_key(project_id) {
            return Err(project_not_found(project_id));
        }
        self.database
            .with(|connection| project_rows::rename(connection, project_id, &name, false))?;
        if let Some(project) = self.lock_projects().get_mut(project_id) {
            project.name = name;
            project.name_auto = false;
        }
        // Wie die übrigen Ereignisse ohne Session-Protokoll: ein Sendefehler ändert nichts am Namen.
        let _ = app.emit(PROJECT_CHANGED_EVENT, self.project_summary(project_id)?);
        Ok(())
    }

    pub fn list_project_groups(&self) -> Result<Vec<ProjectGroup>, CommandError> {
        self.database
            .with(|connection| group_rows::list(connection))
    }

    pub fn create_project_group(
        &self,
        app: &AppHandle,
        name: &str,
    ) -> Result<ProjectGroup, CommandError> {
        let group = ProjectGroup {
            id: uuid::Uuid::new_v4().to_string(),
            name: trimmed_name(name)?,
            collapsed: false,
        };
        self.database
            .with(|connection| group_rows::insert(connection, &group, now_ms()))?;
        self.emit_project_groups(app)?;
        Ok(group)
    }

    pub fn rename_project_group(
        &self,
        app: &AppHandle,
        group_id: &str,
        name: &str,
    ) -> Result<(), CommandError> {
        let name = trimmed_name(name)?;
        self.database
            .with(|connection| group_rows::rename(connection, group_id, &name))?;
        self.emit_project_groups(app)
    }

    /// Die Vorhaben der Gruppe bleiben; sie stehen danach ohne Gruppe in der Liste.
    /// Eine freigegebene Gruppe gibt ihre Mitglieder mit dem Löschen frei; `stop_agents` hält dann
    /// die Sessions an, deren Freigabe endet (wie „Freigabe beenden“, E10).
    pub fn delete_project_group(
        &self,
        app: &AppHandle,
        group_id: &str,
        stop_agents: bool,
    ) -> Result<(), CommandError> {
        let members = {
            // Bis der Speicher nachgeführt ist gehalten: ein gleichzeitiges `set_project_group`
            // könnte sonst die gelöschte Gruppe wieder eintragen.
            let mut projects = self.lock_projects();
            let members = self
                .database
                .with(|connection| group_rows::delete(connection, group_id))?;
            for id in &members {
                // Archivierte Mitglieder stehen nicht in der Map; ihre Zeile ist schon zurückgesetzt.
                if let Some(project) = projects.get_mut(id) {
                    project.group_id = None;
                }
            }
            members
        };
        // Erst die Mitglieder, dann die Liste: so zeigt kein Vorhaben auf eine Gruppe, die die
        // Oberfläche nicht mehr kennt. Ohne `?`: die Gruppe ist schon gelöscht, und ein inzwischen
        // archiviertes Vorhaben darf die Ereignisse der übrigen nicht verhindern.
        for id in &members {
            if let Ok(summary) = self.project_summary(id) {
                let _ = app.emit(PROJECT_CHANGED_EVENT, summary);
            }
        }
        let synced = self.sync_shared(app, stop_agents);
        self.emit_project_groups(app)?;
        synced
    }

    pub fn set_project_group_collapsed(
        &self,
        app: &AppHandle,
        group_id: &str,
        collapsed: bool,
    ) -> Result<(), CommandError> {
        self.database
            .with(|connection| group_rows::set_collapsed(connection, group_id, collapsed))?;
        self.emit_project_groups(app)
    }

    /// `None` nimmt das Vorhaben aus seiner Gruppe. Unbekannte Gruppe, unbekanntes oder archiviertes
    /// Vorhaben (steht nicht in der Map) → Fehler, ohne dass sich etwas ändert.
    pub fn set_project_group(
        &self,
        app: &AppHandle,
        project_id: &str,
        group_id: Option<&str>,
        stop_agents: bool,
    ) -> Result<(), CommandError> {
        {
            // Über das Schreiben gehalten, siehe `delete_project_group`.
            let mut projects = self.lock_projects();
            let project = projects
                .get_mut(project_id)
                .ok_or_else(|| project_not_found(project_id))?;
            self.database
                .with(|connection| project_rows::set_group(connection, project_id, group_id))?;
            project.group_id = group_id.map(str::to_owned);
        }
        // Wer in eine freigegebene Gruppe kommt, ist freigegeben; wer sie verlässt, verliert die
        // Freigabe der Gruppe und wirft einen haltenden Gast hinaus (G3).
        let synced = self.sync_shared(app, stop_agents);
        let _ = app.emit(PROJECT_CHANGED_EVENT, self.project_summary(project_id)?);
        synced
    }

    /// Stellt das Vorhaben an `target` und in dessen Gruppe (Taiga 101); `stop_agents` wie bei
    /// `set_project_group`. Unbekanntes oder archiviertes Vorhaben, Ziel oder Gruppe → Fehler, ohne
    /// dass sich etwas ändert. Jedes Vorhaben, dessen Platz oder Gruppe sich ändert, meldet sich neu.
    pub fn move_project(
        &self,
        app: &AppHandle,
        project_id: &str,
        target: project_rows::MoveTarget<'_>,
        stop_agents: bool,
    ) -> Result<(), CommandError> {
        let changed: Vec<String> = {
            // Über das Schreiben gehalten, siehe `delete_project_group`.
            let mut projects = self.lock_projects();
            if !projects.contains_key(project_id) {
                return Err(project_not_found(project_id));
            }
            let after = self.database.with(|connection| {
                project_rows::move_to(connection, project_id, target)?;
                project_rows::load_active(connection)
            })?;
            let mut changed = Vec::new();
            for row in after {
                if let Some(project) = projects.get_mut(&row.id)
                    && (project.position != row.position || project.group_id != row.group_id)
                {
                    project.position = row.position;
                    project.group_id = row.group_id;
                    changed.push(row.id);
                }
            }
            changed
        };
        let synced = self.sync_shared(app, stop_agents);
        for id in &changed {
            if let Ok(summary) = self.project_summary(id) {
                let _ = app.emit(PROJECT_CHANGED_EVENT, summary);
            }
        }
        synced
    }

    /// Stufe des Vorhabens in der globalen Warteschlange (ADR 068); unbekanntes oder archiviertes
    /// Vorhaben → Fehler, ohne dass sich etwas ändert. Die neue Rangfolge gilt ab dem nächsten
    /// Durchgang; einer läuft gleich, damit die Liste der Wartenden sie zeigt.
    pub fn set_project_priority(
        &self,
        app: &AppHandle,
        project_id: &str,
        priority: ProjectPriority,
    ) -> Result<ProjectSummary, CommandError> {
        {
            // Über das Schreiben gehalten wie in `set_project_group`.
            let mut projects = self.lock_projects();
            let project = projects
                .get_mut(project_id)
                .ok_or_else(|| project_not_found(project_id))?;
            self.database
                .with(|connection| project_rows::set_priority(connection, project_id, priority))?;
            project.priority = priority;
        }
        let summary = self.project_summary(project_id)?;
        let _ = app.emit(PROJECT_CHANGED_EVENT, &summary);
        schedule_pass(app);
        Ok(summary)
    }

    /// Immer die volle Liste: die Oberfläche ersetzt ihre Gruppen, statt Änderungen einzuarbeiten.
    fn emit_project_groups(&self, app: &AppHandle) -> Result<(), CommandError> {
        let _ = app.emit(PROJECT_GROUP_CHANGED_EVENT, self.list_project_groups()?);
        Ok(())
    }

    /// Blendet das Vorhaben aus: jeder Agent seiner Sessions wird beendet, Vorhaben und Sessions
    /// werden als archiviert markiert und verlassen die Liste. Der Verlauf bleibt; App-Worktrees ohne
    /// offene Änderungen werden nach dem Ende der Agenten entfernt, Branches, Haupt-Checkouts und
    /// Ticket-Worktrees bleiben.
    pub fn archive_project(&self, app: &AppHandle, project_id: &str) -> Result<(), CommandError> {
        let mut members: Vec<Arc<Session>> = self
            .lock_sessions()
            .values()
            .filter(|session: &&Arc<Session>| session.project_id() == Some(project_id))
            .cloned()
            .collect();
        let is_known = self.lock_projects().contains_key(project_id);
        if members.is_empty() && !is_known {
            return Err(project_not_found(project_id));
        }
        // Vor dem ersten Schritt: Solange ein Gast steuert, bleibt das Vorhaben unberührt.
        self.remote
            .with(|control| control.may_archive(project_id))?;
        members.sort_by_key(|session: &Arc<Session>| session.number);
        for session in &members {
            self.cancel(app, &session.id)?;
        }
        self.database
            .with(|connection| project_rows::archive(connection, project_id, now_ms()))?;
        let was_shared = self.remote.with(|control| {
            let was_shared = control.is_shared(project_id);
            control.unshare(project_id);
            was_shared
        });
        if was_shared {
            remote::announce_unshared(app, project_id);
        }
        {
            let mut sessions = self.lock_sessions();
            for session in &members {
                sessions.remove(&session.id);
            }
        }
        self.lock_projects().remove(project_id);
        // Worktrees des Vorhabens (ADR 093): sichere gelöscht, unsichere bekommen die Bitte um Freigabe.
        // Die Zeilen sind archiviert, die Karte „Worktree freigeben?“ bleibt für sie.
        worktree::schedule_release(app, Arc::clone(&self.database), project_id);
        // Alle Sessions teilen Workspace und Repositories — einmal aufräumen reicht.
        if let Some(first) = members.first() {
            let repositories = first.repositories();
            if !repositories.is_empty() {
                schedule_worktree_cleanup(first.workspace.clone(), repositories);
            }
        }
        Ok(())
    }

    /// Hängt ein bekanntes Repository an jede Session des Vorhabens, mit dem Haupt-Checkout und der
    /// Basis vor dem Anlegen des Vorhabens. Erst die Datenbank, dann der Speicher. Ein ruhender
    /// Agent wird beendet, damit sein nächster Start das Repository kennt; ein arbeitender läuft
    /// ungestört weiter und kennt es nach seinem nächsten Start.
    pub fn add_repository(
        &self,
        app: &AppHandle,
        project_id: &str,
        repository_id: &str,
    ) -> Result<ProjectSummary, CommandError> {
        let members: Vec<Arc<Session>> = {
            // Bis die Repositories im Speicher stehen gehalten: zwei gleichzeitige Aufrufe und ein
            // gleichzeitiges `create_in_project` warten aufeinander. Darunter keine Session-Sperre.
            let projects = self.lock_projects();
            let created_at = projects
                .get(project_id)
                .ok_or_else(|| project_not_found(project_id))?
                .created_at;
            let mut members: Vec<Arc<Session>> = self
                .lock_sessions()
                .values()
                .filter(|session: &&Arc<Session>| session.project_id() == Some(project_id))
                .cloned()
                .collect();
            members.sort_by_key(|session: &Arc<Session>| session.number);
            let Some(first) = members.first() else {
                return Err(project_not_found(project_id));
            };
            // `get_many` meldet eine unbekannte ID selbst; eine leere Liste gibt es danach nicht.
            let Some(row) = self
                .database
                .with(|connection| {
                    repository_rows::get_many(connection, &[repository_id.to_owned()])
                })?
                .pop()
            else {
                return Err(CommandError::Internal(format!(
                    "Unbekanntes Repository: {repository_id}"
                )));
            };
            let present = first.repositories();
            let is_present = present.iter().any(|repository: &SessionRepository| {
                worktrees::same_repository(&repository.repository_path, Path::new(&row.path))
            });
            if is_present {
                return Err(CommandError::Internal(format!(
                    "„{}“ gehört schon zu diesem Vorhaben.",
                    row.name
                )));
            }
            let repository = worktrees::main_checkout_since(&row, created_at)?;
            let position = u32::try_from(present.len())
                .map_err(|error| CommandError::Internal(error.to_string()))?;
            let ids: Vec<String> = members
                .iter()
                .map(|session: &Arc<Session>| session.id.clone())
                .collect();
            self.database.with(|connection| {
                session_repositories::append(connection, &ids, position, &repository)
            })?;
            for session in &members {
                session.push_repository(repository.clone());
            }
            drop(projects);
            members
        };
        for session in &members {
            // Vor `update`: das Verzeichnis wird nicht unter der Session-Sperre gelesen.
            let roots = worktrees::ticket_roots(&session.repositories());
            // Ein Fehler hier betrifft nur Anzeige und Ruhezustand einer Session; das Repository
            // hängt schon in Datenbank und Speicher.
            let _ = update(
                app,
                session,
                move |state: &mut SessionState, outbox: &mut Outbox| {
                    state.ticket_roots = roots;
                    outbox.summary_dirty = true;
                    if state.process.is_some() && state.is_resting() {
                        retire_idle_process(state, outbox);
                    }
                    Ok(())
                },
            );
        }
        let summary = self.project_summary(project_id)?;
        // Wie die übrigen Ereignisse ohne Session-Protokoll: ein Sendefehler ändert nichts am Vorhaben.
        let _ = app.emit(PROJECT_CHANGED_EVENT, &summary);
        Ok(summary)
    }

    /// Zuletzt aktive zuerst.
    pub fn list(&self) -> Vec<SessionSummary> {
        let sessions: Vec<Arc<Session>> = self.lock_sessions().values().cloned().collect();
        let mut summaries: Vec<SessionSummary> = sessions
            .iter()
            .map(|session: &Arc<Session>| summarize(session, &session.lock()))
            .collect();
        summaries.sort_by(|left: &SessionSummary, right: &SessionSummary| {
            right.last_activity_at.total_cmp(&left.last_activity_at)
        });
        summaries
    }

    pub fn send(
        &self,
        app: &AppHandle,
        session_id: &str,
        text: &str,
        attachment_ids: &[String],
        comments: &[ReviewComment],
        device: Option<&str>,
    ) -> Result<(), CommandError> {
        refuse_empty_message(text, attachment_ids, comments)?;
        self.send_turn(
            app,
            session_id,
            text,
            attachment_ids,
            comments,
            device,
            PlanTurn::No,
            None,
            None,
            false,
        )
        .map(|_sent: SendOutcome| ())
    }

    /// `chat_send` (Taiga-Story 190): wie `send`, aber eine eigene Nachricht an eine ruhende Session
    /// wartet, wenn kein Platz frei ist (`queues_user_message`). Sie steht dann sofort im Chat, ihre
    /// Anhänge liegen schon im Workspace, und ein Durchgang gibt sie frei (`deliver_user_messages`).
    /// Der Platz wird wie bei `deliver` vor der Session-Sperre beansprucht und danach freigegeben;
    /// entschieden wird unter der Sperre. Die automatischen Wege über `send` reihen nie ein.
    pub fn send_from_user(
        &self,
        app: &AppHandle,
        session_id: &str,
        text: &str,
        attachment_ids: &[String],
        comments: &[ReviewComment],
        device: Option<&str>,
    ) -> Result<SendOutcome, CommandError> {
        refuse_empty_message(text, attachment_ids, comments)?;
        let claimed = self.claim_session_slot(session_id);
        let sent = self.send_turn(
            app,
            session_id,
            text,
            attachment_ids,
            comments,
            device,
            PlanTurn::No,
            None,
            Some(claimed),
            false,
        );
        if claimed {
            self.release_session_slot(session_id);
        }
        if sent
            .as_ref()
            .is_ok_and(|outcome: &SendOutcome| *outcome == SendOutcome::Queued)
        {
            schedule_pass(app);
        }
        sent
    }

    /// „Jetzt senden“ (Taiga-Story 190): schickt die wartenden eigenen Nachrichten der Session sofort
    /// ab, in ihrer Reihenfolge und auch über der Grenze, wie ein Start des Benutzers.
    pub fn send_queued_now(&self, app: &AppHandle, session_id: &str) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        let sent = self.deliver_user_messages(app, &session, true);
        // Die Warteschlange verliert den Eintrag: Ein Durchgang meldet sie neu.
        schedule_pass(app);
        sent
    }

    /// Wie `send` ohne Anhänge, aber mit Betreff: In der Betriebsart Claude geht nur `/<skill>` und die
    /// Referenz an den Agenten, der Chat zeigt den ganzen Text (ADR 072). Für die erste Nachricht einer
    /// Station und die Rückgabe an eine Station, die neu starten muss.
    pub fn send_by_reference(
        &self,
        app: &AppHandle,
        session_id: &str,
        sender: &SessionRef,
        text: &str,
        subject: &str,
    ) -> Result<(), CommandError> {
        refuse_empty_message(text, &[], &[])?;
        self.send_turn(
            app,
            session_id,
            text,
            &[],
            &[],
            None,
            PlanTurn::No,
            Some((subject, sender)),
            None,
            false,
        )
        .map(|_sent: SendOutcome| ())
    }

    /// „Plane Vorhaben“ (ADR 062): setzt `plan_prompt(task)` als Nachricht ab und merkt den Zug als
    /// Planungszug. Die Werkzeuge des Verwalters hat nur die Session in der Betriebsart Claude; ohne
    /// sie wäre der Planungs-Prompt ein Auftrag, den der Agent nicht ausführen kann.
    pub fn plan_vorhaben(
        &self,
        app: &AppHandle,
        session_id: &str,
        task: &str,
        device: Option<&str>,
    ) -> Result<(), CommandError> {
        let task = task.trim();
        if task.is_empty() {
            return Err(CommandError::Implementation(PLAN_NEEDS_TASK.to_owned()));
        }
        // Jede Session mit MCP-Zugang plant: Claude oder Endpunkt, nicht Codex (ADR 083).
        let session = self.get(session_id)?;
        if self.provider_of(&session)? == Provider::Codex {
            return Err(CommandError::Implementation(PLAN_NEEDS_CLAUDE.to_owned()));
        }
        self.send_turn(
            app,
            session_id,
            task,
            &[],
            &[],
            device,
            PlanTurn::Start,
            None,
            None,
            false,
        )
        .map(|_sent: SendOutcome| ())
    }

    /// Ob der laufende Zug der Session ein Planungszug ist (ADR 062).
    pub fn is_planning_turn(&self, session_id: &str) -> Result<bool, CommandError> {
        Ok(self.get(session_id)?.lock().plan_guard.is_some())
    }

    /// Die Erinnerung des Wächters (ADR 062): geht wie eine Nachricht des Benutzers an den Agenten,
    /// aber nur, wenn die Session noch ruht und ihr Wächter noch wartet. Wer dazwischen etwas sendet,
    /// beendet die Prüfung; dann geht nichts hinaus.
    fn send_plan_reminder(&self, app: &AppHandle, session: &Arc<Session>) {
        let input = self.prepare_turn(session, PLAN_REMINDER_TEXT);
        let sent = update(
            app,
            session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                let is_waiting = state
                    .plan_guard
                    .as_ref()
                    .is_some_and(|guard: &PlanGuard| !guard.called);
                if !is_waiting || !state.rests() || state.compact_locked() {
                    return Ok(());
                }
                start_turn(
                    app,
                    session,
                    state,
                    outbox,
                    input,
                    PLAN_REMINDER_TEXT,
                    TurnOrigin::User {
                        attachment_ids: &[],
                        comments: &[],
                        folders: &[],
                        skill: None,
                        report_update: None,
                        device: None,
                        planning: PlanTurn::Reminder,
                        station_subject: None,
                    },
                )?;
                Ok(())
            },
        );
        if let Err(error) = sent {
            session.log_line(format!("Erinnerung des Wächters nicht gesendet: {error}"));
        }
    }

    /// Eine Aktion auf dem Hinweis „Kein Plan im Umsetzungstool“ an `seq` (ADR 062). `retry`
    /// („Erneut“): ein neuer Planungszug mit demselben Auftrag; sonst („Trotzdem weiter“) wird nur der
    /// Hinweis erledigt, denn seine Prüfung endete schon mit ihm. Der Hinweis verliert unter der
    /// Sperre seine Knöpfe, bevor der neue Zug beginnt: Ein zweiter Klick, etwa beim Gast (ADR 059),
    /// findet ihn erledigt. Kommt der Zug nicht zustande, bekommt der Hinweis die Knöpfe zurück.
    pub fn settle_plan_notice(
        &self,
        app: &AppHandle,
        session_id: &str,
        seq: u32,
        retry: bool,
        device: Option<&str>,
    ) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        let mark = |settled: bool| {
            update(
                app,
                &session,
                |state: &mut SessionState, outbox: &mut Outbox| {
                    let task: String = match state.entries.get(seq as usize) {
                        Some(ChatEntry::Notice {
                            notice: Notice::PlanMissing { task, settled: was },
                            ..
                        }) if *was != settled => task.clone(),
                        _ => {
                            return Err(CommandError::Implementation(PLAN_NOTICE_GONE.to_owned()));
                        }
                    };
                    state.replace_entry(
                        outbox,
                        ChatEntry::Notice {
                            seq,
                            notice: Notice::PlanMissing {
                                task: task.clone(),
                                settled,
                            },
                            at: None,
                        },
                    );
                    Ok(task)
                },
            )
        };
        let task: String = mark(true)?;
        if retry && let Err(error) = self.plan_vorhaben(app, session_id, &task, device) {
            if let Err(undo) = mark(false) {
                session.log_line(format!("Hinweis nicht zurückgesetzt: {undo}"));
            }
            return Err(error);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn send_turn(
        &self,
        app: &AppHandle,
        session_id: &str,
        text: &str,
        attachment_ids: &[String],
        comments: &[ReviewComment],
        device: Option<&str>,
        planning: PlanTurn,
        station_subject: Option<(&str, &SessionRef)>,
        claimed: Option<bool>,
        resume: bool,
    ) -> Result<SendOutcome, CommandError> {
        let session = self.get(session_id)?;
        review::validate(comments)?;
        let input = self.prepare_turn(&session, text);
        // Dateizugriffe gehören nicht unter die Session-Sperre.
        let skill: Option<SkillRef> = skills::match_invocation(
            text,
            &skills::collect(&home_dir(app)?, &self.skill_roots(&session.id)?),
        );
        let folders: Vec<Option<PathBuf>> = self.comment_folders(session_id, comments);
        // Vor `update`: liest Dateien und Git. Auf eine offene Rückfrage des Agenten antwortet nur
        // Text, dort hätte ein Anhang keinen Platz.
        let is_answering: bool = !session.lock().pending.is_empty();
        let report_update: Option<ReportUpdate> = if is_answering {
            None
        } else {
            self.report_update(app, &session)
        };
        let mut all_attachment_ids: Vec<String> = attachment_ids.to_vec();
        if let Some(found) = &report_update {
            all_attachment_ids.push(found.attachment.id.clone());
        }
        // Gesetzt, wenn dieses Senden der Session ihren ersten Namen gibt.
        let mut titled = false;
        let mut outcome = SendOutcome::Sent;
        let sent = update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                match state.status {
                    SessionStatus::Cancelled => return Err(CommandError::SessionClosed),
                    SessionStatus::Error => return Err(CommandError::AgentStopped),
                    _ => {}
                }
                let route = route_input(&session, state, claimed)?;
                if route == InputRoute::Answer {
                    // Der Planungs-Prompt wäre hier nur der Text einer Antwort.
                    if planning != PlanTurn::No {
                        return Err(CommandError::Implementation(PLAN_ANSWER_FIRST.to_owned()));
                    }
                    // Die Antwort auf eine Rückfrage ist reiner Text — Anhänge und Kommentare hätten
                    // keinen Platz.
                    if !comments.is_empty() {
                        return Err(CommandError::CommentsWhileWaiting);
                    }
                    if !attachment_ids.is_empty() {
                        return Err(CommandError::AttachmentsWhileWaiting);
                    }
                    answer_oldest_with_text(state, outbox, text, device)?;
                    // Die Antwort läuft weiter: der Text des Users ist eine Quelle mehr.
                    state.turn_sources.push_text(text);
                    state.push_user(outbox, text, Vec::new(), skill, Vec::new(), device);
                    return Ok(());
                }
                // Die übrigen Wege (Plan, Station, Erinnerung) gehen nie hinein; nur das Fortsetzen einer
                // pausierten Session, mit dem sich der Compact fortsetzt (`send_resume`).
                if route == InputRoute::Start
                    && compact::refuses_start(state.compact_locked(), state.status, resume)
                {
                    return Err(CommandError::Implementation(
                        compact::COMPACT_LOCKED.to_owned(),
                    ));
                }
                if route == InputRoute::Queue {
                    queue_user_turn(
                        &attachments::staging_dir(app)?,
                        &session,
                        state,
                        outbox,
                        text,
                        &all_attachment_ids,
                        comments,
                        skill,
                        report_update.as_ref(),
                        device,
                    )?;
                    outcome = SendOutcome::Queued;
                    return Ok(());
                }
                titled = start_turn(
                    app,
                    &session,
                    state,
                    outbox,
                    input,
                    text,
                    TurnOrigin::User {
                        attachment_ids: &all_attachment_ids,
                        comments,
                        folders: &folders,
                        skill,
                        report_update: report_update.as_ref(),
                        device,
                        planning,
                        station_subject,
                    },
                )?;
                Ok(())
            },
        );
        if titled && sent.is_ok() {
            self.start_auto_title(app, session_id, text);
        }
        sent.map(|()| outcome)
    }

    /// Alles für `start_turn`, was nicht unter die Session-Sperre gehört: die Abfrage bei LM Studio,
    /// (Vorhaben- und Session-Sperre nie zugleich) das TL;DR des Vorhabens und die Überschneidung, die
    /// Sessions und Datenbank liest.
    fn prepare_turn(&self, session: &Session, text: &str) -> TurnInput {
        let endpoint = session.lock().endpoint.clone();
        let backend = self
            .agent_backend(endpoint.as_ref())
            .map_err(|error: CommandError| error.to_string());
        // Ein Sprint hat kein TL;DR eines Vorhabens.
        let tldr: Option<ProjectTldr> = session.project_id().and_then(|project_id: &str| {
            self.lock_projects()
                .get(project_id)
                .and_then(|project: &ProjectState| project.tldr.clone())
        });
        let carried: Option<String> = tldr
            .as_ref()
            .map(|tldr: &ProjectTldr| with_project_tldr(text, tldr));
        let overlap: Option<SessionOverlap> = self.overlap_of(&session.id);
        TurnInput {
            backend,
            carried,
            overlap,
        }
    }

    pub fn answer(
        &self,
        app: &AppHandle,
        session_id: &str,
        request_id: &str,
        answer: &QuestionAnswer,
        device: Option<&str>,
    ) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                apply_answer(state, outbox, request_id, answer, device)
            },
        )
    }

    /// Pause und Esc: unterbricht die laufende Antwort; der Status wechselt mit dem `result` des Agenten.
    pub fn pause(&self, app: &AppHandle, session_id: &str) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                let is_active = matches!(
                    state.status,
                    SessionStatus::Starting | SessionStatus::Running | SessionStatus::Waiting
                );
                if !is_active {
                    return Ok(());
                }
                state.pause_requested = true;
                interrupt_agent(state, outbox, "Vom Benutzer pausiert.", "Pausiert")
            },
        )
    }

    pub fn resume(&self, app: &AppHandle, session_id: &str) -> Result<(), CommandError> {
        self.resume_with(session_id, |id| self.send_resume(app, id, RESUME_MESSAGE))
    }

    /// „Fortsetzen“ ruft `send` nur bei einer pausierten Session. Das gilt für jede Session: Hatte sie
    /// noch nie einen Zug und wartet ihre eigene Nachricht, startet sie nur über die Warteschlange, und
    /// „Fortsetzen“ tut nichts, weil „Mach weiter.“ sonst am Tor vorbeiginge (beim Sprint-Master auch
    /// ohne `plan_prompt` und Wächter, ADR 084). Der Verlauf wird dafür geladen, auch nach einem Neustart.
    pub(super) fn resume_with(
        &self,
        session_id: &str,
        send: impl FnOnce(&str) -> Result<(), CommandError>,
    ) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        let resumes = {
            let state = session.lock_loaded()?;
            let waits_for_first_turn = !state.has_agent_history
                && state
                    .entries
                    .iter()
                    .any(|entry| matches!(entry, ChatEntry::User { queued: true, .. }));
            state.status == SessionStatus::Paused && !waits_for_first_turn
        };
        if resumes { send(session_id) } else { Ok(()) }
    }

    /// Fortsetzen einer pausierten Session, von Hand oder mit dem Zeitgeber. Pausierte der Compact in der
    /// Phase `Ready` oder `Compacting`, nimmt der Compact-Zug den Faden wieder auf (Zustandsdiagramm,
    /// „Fortsetzen nach der Meldung“); davor geht der Fortsetz-Text wie sonst.
    pub(crate) fn send_resume(
        &self,
        app: &AppHandle,
        session_id: &str,
        text: &str,
    ) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        let compacts = session
            .lock()
            .compact_phase
            .is_some_and(CompactPhase::is_after_report);
        if compacts {
            self.start_phase_turn(app, &session)
                .map(|_started: bool| ())
        } else {
            refuse_empty_message(text, &[], &[])?;
            // Das Kennzeichen „Fortsetzen“ geht an den Start; die Sperre im Compact erkennt es daran,
            // nicht am Text (Taiga 253).
            self.send_turn(
                app,
                session_id,
                text,
                &[],
                &[],
                None,
                PlanTurn::No,
                None,
                None,
                true,
            )
            .map(|_sent: SendOutcome| ())
        }
    }

    pub fn cancel(&self, app: &AppHandle, session_id: &str) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        let cancelled = update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                if state.status == SessionStatus::Cancelled {
                    return Ok(());
                }
                state.cancel_requested = true;
                if matches!(
                    state.status,
                    SessionStatus::Running | SessionStatus::Waiting
                ) {
                    interrupt_agent(state, outbox, "Vom Benutzer abgebrochen.", "Abgebrochen")?;
                }
                state.abandon_pending(outbox, "Abgebrochen");
                state.set_status(outbox, SessionStatus::Cancelled);
                state.interrupt_running_tools(outbox);
                state.interrupt_background(outbox);
                outbox.retire(state);
                Ok(())
            },
        );
        // Ein Prozess, der schon weg ist, muss nicht mehr unterbrochen werden.
        match cancelled {
            Err(CommandError::AgentStopped) => Ok(()),
            other => other,
        }
    }

    pub fn rename(
        &self,
        app: &AppHandle,
        session_id: &str,
        name: &str,
    ) -> Result<(), CommandError> {
        let name = trimmed_name(name)?;
        let session = self.get(session_id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                state.name = name;
                state.name_auto = false;
                outbox.summary_dirty = true;
                Ok(())
            },
        )
    }

    /// Löscht die Session endgültig: Agent beenden, Zeile samt Verlauf aus der Datenbank entfernen.
    /// War es die letzte Session des Vorhabens, verschwindet das Vorhaben mit (sonst bliebe ein
    /// leeres zurück) und seine App-Worktrees ohne offene Änderungen werden aufgeräumt wie beim
    /// Archivieren. `true`: das Vorhaben ist mit gelöscht.
    pub fn delete_session(&self, app: &AppHandle, session_id: &str) -> Result<bool, CommandError> {
        let session = self.get(session_id)?;
        self.cancel(app, session_id)?;
        // Unter der Session-Sperre markiert: ein laufendes `persist` ist danach durch, ein
        // späteres schreibt nichts mehr — der Agent beendet sich erst nach dem Löschen.
        session.deleted.store(true, Ordering::SeqCst);
        drop(session.state.lock().unwrap_or_else(PoisonError::into_inner));
        // Bis zum Entfernen gehalten: ein gleichzeitiges `create_in_project` wartet darauf.
        let mut projects = self.lock_projects();
        // Atomar, und „letzte“ nach der Datenbank, nicht nach der Map im Speicher.
        // Eine Session eines Sprints ist nie die letzte eines Vorhabens; der Sprint bleibt (ADR 084).
        let is_last = self.database.with(|connection| {
            let transaction = connection.transaction()?;
            session_rows::delete(&transaction, &session.id)?;
            let is_last = match session.project_id() {
                Some(project_id) => {
                    let remaining: i64 = transaction.query_row(
                        "SELECT COUNT(*) FROM sessions WHERE project_id = ?1",
                        [project_id],
                        |row| row.get(0),
                    )?;
                    remaining == 0
                }
                None => false,
            };
            if let (true, Some(project_id)) = (is_last, session.project_id()) {
                project_rows::delete(&transaction, project_id)?;
            }
            transaction.commit()?;
            Ok(is_last)
        })?;
        self.lock_sessions().remove(&session.id);
        let mut was_shared = false;
        if let (true, Some(project_id)) = (is_last, session.project_id()) {
            projects.remove(project_id);
            was_shared = self.remote.with(|control| {
                let was_shared = control.is_shared(project_id);
                control.forget(project_id);
                was_shared
            });
        }
        if let Some(access) = app.try_state::<Arc<McpAccess>>() {
            access.forget(&session.id);
        }
        for kind in ["main", "side"] {
            let _ = fs::remove_file(rules_file(app, &session.id, kind));
        }
        drop(projects);
        if let (true, Some(project_id)) = (was_shared, session.project_id()) {
            remote::announce_unshared(app, project_id);
        }
        {
            let mut viewed = self.viewed.lock().unwrap_or_else(PoisonError::into_inner);
            viewed.retain(|_, shown: &mut String| *shown != session.id);
        }
        if is_last {
            let repositories = session.repositories();
            if !repositories.is_empty() {
                schedule_worktree_cleanup(session.workspace.clone(), repositories);
            }
        }
        Ok(is_last)
    }

    /// Setzt die Session, die die Oberfläche `viewer` zeigt (`None`: die eigene; `session_id`
    /// `None`: keine). Die bisher gezeigte gilt danach nicht mehr als gesehen, sofern keine andere
    /// Oberfläche sie zeigt; die neue ist sofort gelesen.
    pub fn set_viewed(
        &self,
        app: &AppHandle,
        viewer: Option<&str>,
        session_id: Option<&str>,
    ) -> Result<(), CommandError> {
        let mut viewed = self.viewed.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(previous_id) = remote::unviewed_after(&mut viewed, viewer, session_id)
            // Eine inzwischen archivierte Session hat nichts mehr zurückzusetzen.
            && let Ok(previous) = self.get(&previous_id)
        {
            update(
                app,
                &previous,
                |state: &mut SessionState, _outbox: &mut Outbox| {
                    state.is_viewed = false;
                    Ok(())
                },
            )?;
        }
        let Some(id) = session_id else {
            return Ok(());
        };
        let session = self.get(id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                state.is_viewed = true;
                if state.seen_at < state.last_activity_at {
                    state.seen_at = state.last_activity_at;
                    outbox.summary_dirty = true;
                }
                Ok(())
            },
        )?;
        viewed.insert(viewer.map(str::to_owned), id.to_owned());
        Ok(())
    }

    pub fn restart(&self, app: &AppHandle, session_id: &str) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        let endpoint = session.lock().endpoint.clone();
        let (provider, backend) = self.agent_backend(endpoint.as_ref())?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                if state.status != SessionStatus::Error {
                    return Ok(());
                }
                start_process(app, &session, state, outbox, &provider, backend.as_ref())?;
                state.pause_requested = false;
                state.set_status(outbox, SessionStatus::Paused);
                Ok(())
            },
        )
    }

    pub fn set_model(
        &self,
        app: &AppHandle,
        session_id: &str,
        model: ModelId,
    ) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                let previous: ModelId = state.model;
                state.model = model;
                state.fallback_model = None;
                outbox.summary_dirty = true;
                // Das Claude-Modell gilt in „Codex“ erst nach dem Zurückschalten; der Übersetzer
                // kennt die Kennung nicht, der eigene Agent eines Endpunkts ebenso wenig.
                if state.process_provider != Provider::Claude {
                    return Ok(());
                }
                let recache_tokens: Option<u32> = state
                    .prompt_cache
                    .as_ref()
                    .map(|cache: &PromptCache| cache.tokens);
                if previous != model
                    && state.is_claude_process()
                    && let Some(tokens) = recache_tokens
                {
                    state.push_entry(outbox, |seq: u32| ChatEntry::Notice {
                        seq,
                        notice: Notice::ModelSwitched {
                            from: previous,
                            to: model,
                            recache_tokens: tokens,
                        },
                        at: None,
                    });
                }
                state.context_window = model.initial_context_window();
                state.send_control(
                    outbox,
                    json!({ "subtype": "set_model", "model": model.cli_id() }),
                )
            },
        )
    }

    /// Endpunkt-Modell einer Session (ADR 083, V4): vor dem ersten Start frei zwischen Claude oder Codex
    /// und jedem angebotenen Endpunkt-Modell, danach nur zwischen Modellen desselben Endpunkts, weil
    /// Programm und Verlauf andere sind. Der laufende Agent startet beim nächsten Zug mit dem neuen
    /// Modell neu (`start_turn`, wie ein neues Repository).
    pub fn set_endpoint(
        &self,
        app: &AppHandle,
        session_id: &str,
        endpoint: Option<EndpointChoice>,
    ) -> Result<(), CommandError> {
        if let Some(choice) = &endpoint {
            crate::endpoints::check_choice(&crate::endpoints::list(&self.database)?, choice)?;
        }
        let session = self.get(session_id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                if state.endpoint == endpoint {
                    return Ok(());
                }
                if !endpoint_change_allowed(
                    state.status,
                    state.endpoint.as_ref(),
                    endpoint.as_ref(),
                ) {
                    return Err(CommandError::Endpoint(
                        "Eine gestartete Session wechselt nicht zwischen Claude, Codex und einem \
                         Endpunkt, nur zwischen Modellen desselben Endpunkts."
                            .to_owned(),
                    ));
                }
                state.endpoint = endpoint.clone();
                outbox.summary_dirty = true;
                Ok(())
            },
        )
    }

    /// `None` wählt das Standardmodell von Codex. Ein laufender Übersetzer bekommt die Wahl für den
    /// nächsten Turn; ein Prozess einer anderen Betriebsart kennt die Kennung nicht.
    pub fn set_codex_model(
        &self,
        app: &AppHandle,
        session_id: &str,
        codex_model: Option<String>,
    ) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                state.codex_model = codex_model.clone();
                outbox.summary_dirty = true;
                if state.process_provider != Provider::Codex {
                    return Ok(());
                }
                state.send_control(
                    outbox,
                    json!({
                        "subtype": "set_model",
                        "model": codex_model.as_deref().unwrap_or_default(),
                    }),
                )
            },
        )
    }

    pub fn set_mode(
        &self,
        app: &AppHandle,
        session_id: &str,
        mode: Mode,
    ) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                state.mode = mode;
                outbox.summary_dirty = true;
                state.send_control(
                    outbox,
                    json!({ "subtype": "set_permission_mode", "mode": mode.cli_value() }),
                )
            },
        )
    }

    /// Wirkt in „Claude“ erst mit dem nächsten Prozessstart — die Kommandozeile kennt keine
    /// Steueranfrage dafür. Der Übersetzer von „Codex“ nimmt sie ab dem nächsten Turn an.
    pub fn set_effort(
        &self,
        app: &AppHandle,
        session_id: &str,
        effort: Effort,
    ) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                state.effort = effort;
                outbox.summary_dirty = true;
                if state.process_provider != Provider::Codex {
                    return Ok(());
                }
                // Kein Neustart nötig: der Übersetzer hat den neuen Wert.
                state.process_effort = effort;
                state.send_control(
                    outbox,
                    json!({ "subtype": "set_effort", "effort": effort.cli_value() }),
                )
            },
        )
    }

    /// Wirkt erst mit dem nächsten Start — die Kommandozeile kennt keine Steueranfrage dafür.
    pub fn set_chrome(
        &self,
        app: &AppHandle,
        session_id: &str,
        enabled: bool,
    ) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                state.chrome = enabled;
                outbox.summary_dirty = true;
                Ok(())
            },
        )
    }

    pub fn history(
        &self,
        session_id: &str,
        before: Option<u32>,
        limit: u32,
    ) -> Result<ChatPage, CommandError> {
        let session = self.get(session_id)?;
        let state = session.lock_loaded()?;
        let total = state.entries.len();
        let end = before.map_or(total, |seq: u32| (seq as usize).min(total));
        let start = end.saturating_sub(limit.clamp(1, MAX_HISTORY_PAGE) as usize);
        let entries = state
            .entries
            .get(start..end)
            .map(<[ChatEntry]>::to_vec)
            .unwrap_or_default();
        Ok(ChatPage {
            entries,
            has_more: start > 0,
        })
    }

    /// Workspace und Repositories der Session, als Kopie. Ohne Session-Sperre: der Workspace ist
    /// unveränderlich, die Repositories haben ihre eigene.
    pub fn repositories_of(
        &self,
        session_id: &str,
    ) -> Result<(PathBuf, Vec<SessionRepository>), CommandError> {
        let session = self.get(session_id)?;
        Ok((session.workspace.clone(), session.repositories()))
    }

    /// Ticket-Worktrees, die ein Agent irgendeiner Session des Vorhabens benutzt hat. Ob es sie noch
    /// gibt, prüft der Aufrufer über Git.
    pub fn project_ticket_worktrees(
        &self,
        session_id: &str,
    ) -> Result<Vec<(u32, String)>, CommandError> {
        let session = self.get(session_id)?;
        Ok(ticket_worktrees_of(&self.home_members(&session)))
    }

    /// Der Ordner zu jedem Kommentar, in dessen Reihenfolge. Der Schlüssel aus der Oberfläche wird
    /// nur mit den Einträgen verglichen, die die Changes selbst bauen (wie bei `sources::find`),
    /// nie als Pfad benutzt. Ein nicht mehr auflösbarer Eintrag nennt den Repository-Namen statt zu
    /// scheitern.
    fn comment_folders(
        &self,
        session_id: &str,
        comments: &[ReviewComment],
    ) -> Vec<Option<PathBuf>> {
        if comments.is_empty() {
            return Vec::new();
        }
        let entries: Vec<sources::Source> = if comments
            .iter()
            .any(|comment: &ReviewComment| matches!(&comment.target, CommentTarget::Diff))
        {
            let Ok(input) = self.changes_input(session_id, ChangesReach::Project) else {
                return vec![None; comments.len()];
            };
            sources::sources(&input)
        } else {
            Vec::new()
        };
        comments
            .iter()
            .map(|comment: &ReviewComment| match &comment.target {
                // Eine Datei aus einem eingetragenen Ordner: ihr eigener Ordner, wie ihn die Liste zeigt.
                CommentTarget::Artifact { file, .. }
                    if crate::artifacts::extern_files::is_extern(file) =>
                {
                    self.artifacts_dir(session_id)
                        .ok()
                        .and_then(|dir: PathBuf| {
                            crate::artifacts::extern_files::resolve(
                                &dir,
                                file,
                                &self.artifact_folders(),
                            )
                            .ok()?
                            .parent()
                            .map(Path::to_path_buf)
                        })
                }
                CommentTarget::Artifact { .. } => self.artifacts_dir(session_id).ok(),
                CommentTarget::Image { .. } => None,
                CommentTarget::Diff => entries
                    .iter()
                    .find(|entry: &&sources::Source| {
                        entry.key.eq_ignore_ascii_case(&comment.repository_key)
                    })
                    .map(|entry: &sources::Source| entry.dir.clone()),
            })
            .collect()
    }

    /// Sessions des Vorhabens, die gerade arbeiten (`Starting`, `Running`, `Waiting`, so wie die
    /// Oberfläche den Status zeigt) — sie halten die Sperre der Git-Werkzeuge (ADR 025), weil alle
    /// Sessions eines Vorhabens dieselben Ordner teilen.
    pub fn busy_in_project(&self, session_id: &str) -> Result<Vec<GitBusySession>, CommandError> {
        let session = self.get(session_id)?;
        let mut members = self.home_members(&session);
        members.sort_by_key(|member: &Arc<Session>| member.number);
        // Eine Session nach der anderen sperren — nie zwei zugleich und nie unter der Map-Sperre.
        let busy = members
            .iter()
            .filter_map(|member: &Arc<Session>| {
                let summary = summarize(member, &member.lock());
                let is_busy = matches!(
                    summary.status,
                    SessionStatus::Starting | SessionStatus::Running | SessionStatus::Waiting
                );
                is_busy.then_some(GitBusySession {
                    id: summary.id,
                    number: summary.number,
                    name: summary.name,
                })
            })
            .collect();
        Ok(busy)
    }

    /// Fehler, solange eine Session des Vorhabens arbeitet — für Git-Befehle, die Dateien im
    /// Arbeitsordner ändern.
    pub fn ensure_not_busy(&self, session_id: &str) -> Result<(), CommandError> {
        match self.busy_in_project(session_id)?.first() {
            Some(busy) => Err(CommandError::Git(format!(
                "Gesperrt: Session #{} „{}“ arbeitet gerade in diesem Ordner.",
                busy.number, busy.name
            ))),
            None => Ok(()),
        }
    }

    /// Die Sessions der Umsetzung, zu der `session` gehört: Stationen und Rückfragen derselben
    /// Umsetzung im Zuhause der Session; ohne Umsetzung ein Fehler. Eine Session ohne Umsetzung zählt nicht.
    fn implementation_members(&self, session: &Session) -> Result<Vec<Arc<Session>>, CommandError> {
        let implementation_id = {
            let state = session.lock();
            state
                .station_of
                .clone()
                .or_else(|| state.inquiry_of.clone())
        }
        .ok_or_else(|| {
            CommandError::Internal("Die Session gehört zu keiner Umsetzung.".to_owned())
        })?;
        Ok(self
            .home_members(session)
            .into_iter()
            .filter(|member: &Arc<Session>| {
                let state = member.lock();
                state.station_of.as_deref() == Some(implementation_id.as_str())
                    || state.inquiry_of.as_deref() == Some(implementation_id.as_str())
            })
            .collect())
    }

    /// Workspace, Repositories, Ticket-Worktrees und eigene Commits/Dateien der Reichweite. Nie zwei
    /// Session-Sperren zugleich; die Datenbank erst nach den Sperren.
    pub fn changes_input(
        &self,
        session_id: &str,
        reach: ChangesReach,
    ) -> Result<ChangesInput, CommandError> {
        let session = self.get(session_id)?;
        // Ein Sprint ist kein Vorhaben: ohne dessen Anlegezeit gilt die der Session.
        let project_created = session.project_id().and_then(|project_id: &str| {
            self.lock_projects()
                .get(project_id)
                .map(|project: &ProjectState| project.created_at)
        });
        let (ids, remembered, ticket_roots, since_ms) = match reach {
            ChangesReach::Session => {
                let (remembered, ticket_roots, created_at) = {
                    let state = session.lock();
                    (
                        state.ticket_worktrees.clone(),
                        state.ticket_roots.clone(),
                        state.created_at,
                    )
                };
                (
                    vec![session.id.clone()],
                    remembered,
                    ticket_roots,
                    created_at,
                )
            }
            ChangesReach::Implementation => {
                let members = self.implementation_members(&session)?;
                let ticket_roots = session.lock().ticket_roots.clone();
                let since_ms = members
                    .iter()
                    .map(|member: &Arc<Session>| member.lock().created_at)
                    .fold(f64::INFINITY, f64::min);
                (
                    members
                        .iter()
                        .map(|member: &Arc<Session>| member.id.clone())
                        .collect(),
                    ticket_worktrees_of(&members),
                    ticket_roots,
                    since_ms,
                )
            }
            ChangesReach::Project => {
                let ids: Vec<String> = self
                    .home_members(&session)
                    .iter()
                    .map(|member: &Arc<Session>| member.id.clone())
                    .collect();
                let remembered = self.project_ticket_worktrees(session_id)?;
                let (ticket_roots, created_at) = {
                    let state = session.lock();
                    (state.ticket_roots.clone(), state.created_at)
                };
                let since_ms = project_created.unwrap_or(created_at);
                (ids, remembered, ticket_roots, since_ms)
            }
        };
        let folder_paths = self.scope_folders(&ids)?;
        let (mut own, worktree_bases) = self.database.with(|connection| {
            Ok((
                Ownership {
                    commits: session_commits::load_for(connection, &ids)?,
                    touched: session_files::load_for(connection, &ids)?,
                    untracked_before: session_rows::untracked_before(connection, &ids)?,
                    folders: Vec::new(),
                },
                store::worktree_bases(connection)?,
            ))
        })?;
        own.folders = folder_paths
            .iter()
            .map(|folder: &String| attribution::normalize_path(folder))
            .collect();
        let ticket_folders = sources::scope_ticket_folders(&ticket_roots, remembered, &own.touched);
        let repositories = session.repositories();
        // Dateisystem, deshalb außerhalb der Session-Sperre.
        let mut discovered = worktrees::discover(&repositories, &own.touched);
        let found = store::folder_worktrees(&repositories, &folder_paths, &discovered);
        discovered.extend(found);
        Ok(ChangesInput {
            workspace: session.workspace.clone(),
            repositories,
            ticket_roots,
            ticket_folders,
            discovered,
            since_ms,
            worktree_bases,
            own,
        })
    }

    /// Für den Verlauf: das `ChangesInput` der Reichweite, deren Sessions (wie in `changes_input`) und die
    /// Paare `(Session, Commit)`.
    pub fn history_input(
        &self,
        session_id: &str,
        reach: ChangesReach,
    ) -> Result<HistoryInput, CommandError> {
        let input = self.changes_input(session_id, reach)?;
        let session = self.get(session_id)?;
        let members = match reach {
            ChangesReach::Session => vec![Arc::clone(&session)],
            ChangesReach::Implementation => self.implementation_members(&session)?,
            ChangesReach::Project => self.home_members(&session),
        };
        let mut sessions: Vec<HistorySessionRef> = Vec::new();
        for member in members {
            let state = member.lock();
            sessions.push(HistorySessionRef {
                id: member.id.clone(),
                number: member.number,
                name: state.name.clone(),
                created_at: state.created_at,
            });
        }
        let ids: Vec<String> = sessions
            .iter()
            .map(|session: &HistorySessionRef| session.id.clone())
            .collect();
        let pairs = self
            .database
            .with(|connection| session_commits::load_by_session(connection, &ids))?;
        Ok((input, sessions, pairs))
    }

    /// Name und Arbeitsordner jedes Repositorys der Session — dort suchen Skills und Befehle.
    pub fn skill_roots(&self, session_id: &str) -> Result<Vec<(String, PathBuf)>, CommandError> {
        let (workspace, repositories) = self.repositories_of(session_id)?;
        Ok(repositories
            .iter()
            .map(|repository: &SessionRepository| {
                (repository.name.clone(), repository.working_dir(&workspace))
            })
            .collect())
    }

    pub fn log(&self, session_id: &str) -> Result<Vec<String>, CommandError> {
        let session = self.get(session_id)?;
        let lines = session.lock().log.iter().cloned().collect();
        Ok(lines)
    }

    /// Alle Hintergrund-Einträge ohne Ausgaben. Laufende Prozesse ohne Adresse werden dabei nach
    /// einer lokalen Adresse in ihrer Ausgabe durchsucht.
    pub fn background(
        &self,
        app: &AppHandle,
        session_id: &str,
    ) -> Result<SessionBackground, CommandError> {
        let session = self.get(session_id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                state.detect_urls(outbox);
                Ok(SessionBackground {
                    items: state.background.clone(),
                    scratchpad_dir: state.scratchpad_dir.clone(),
                })
            },
        )
    }

    /// Die Ausgabe eines Befehls (aus der Datenbank) oder eines Prozesses (Ende seiner Ausgabedatei).
    /// Gelesen wird erst nach dem Freigeben der Session-Sperre.
    pub fn background_output(
        &self,
        session_id: &str,
        item_id: &str,
    ) -> Result<TextPreview, CommandError> {
        let session = self.get(session_id)?;
        let found: Option<BackgroundItem> = session
            .lock_loaded()?
            .background
            .iter()
            .find(|item: &&BackgroundItem| item.id == item_id)
            .cloned();
        let item =
            found.ok_or_else(|| CommandError::Internal("Eintrag nicht gefunden".to_owned()))?;
        let missing = TextPreview {
            missing: true,
            ..TextPreview::default()
        };
        match item.kind {
            // Solange der Befehl läuft, schreibt die Kommandozeile seine Ausgabe in die Datei und
            // löscht sie am Ende; danach gilt die gespeicherte Ausgabe.
            BackgroundKind::Command if item.is_running() && item.output_file.is_some() => {
                Ok(item.output_file.map_or(missing, |file: String| {
                    read_tail(Path::new(&file), MAX_PREVIEW_BYTES)
                }))
            }
            BackgroundKind::Command => {
                let stored = session.database.with(|connection| {
                    background_rows::load_output(connection, &session.id, &item.id)
                })?;
                Ok(stored.map_or(missing, |(text, truncated)| TextPreview {
                    text,
                    truncated,
                    missing: false,
                    binary: false,
                }))
            }
            BackgroundKind::Process => Ok(item.output_file.map_or(missing, |file: String| {
                read_tail(Path::new(&file), MAX_PREVIEW_BYTES)
            })),
            BackgroundKind::Subagent => Err(CommandError::Internal(
                "Subagenten haben keine Ausgabe".to_owned(),
            )),
        }
    }

    /// Eingabe und Ausgabe eines Werkzeug-Aufrufs (ADR 042); ohne gespeicherte Zeile `missing`.
    /// Gelesen wird ohne Session-Sperre: die Zeile schreibt nur `persist`, und das unter der
    /// Sperre der Datenbank.
    pub fn tool_detail(
        &self,
        session_id: &str,
        tool_use_id: &str,
    ) -> Result<ToolDetail, CommandError> {
        let session = self.get(session_id)?;
        let stored = session
            .database
            .with(|connection| tool_detail_rows::load(connection, &session.id, tool_use_id))?;
        Ok(stored.unwrap_or(ToolDetail {
            missing: true,
            ..ToolDetail::default()
        }))
    }

    /// Bittet den Agenten, einen Prozess oder Subagenten zu beenden. Den Zustand ändert erst dessen
    /// Meldung über das Ende.
    pub fn stop_background(
        &self,
        app: &AppHandle,
        session_id: &str,
        item_id: &str,
    ) -> Result<(), CommandError> {
        let session = self.get(session_id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                let Some(request) = state.stop_request(item_id) else {
                    return Err(CommandError::Internal("Eintrag läuft nicht".to_owned()));
                };
                state.send_control(outbox, request)
            },
        )
    }

    /// Die letzte Aufschlüsselung des Kontexts und ob der Agent gerade zuhört.
    pub fn context(&self, session_id: &str) -> Result<SessionContext, CommandError> {
        let session = self.get(session_id)?;
        let state = session.lock();
        Ok(SessionContext {
            breakdown: state.context_breakdown.clone(),
            is_agent_running: state.is_listening(),
        })
    }

    /// Fragt den Agenten nach einer frischen Aufschlüsselung; `false`, wenn er nicht zuhört.
    pub fn refresh_context(&self, app: &AppHandle, session_id: &str) -> Result<bool, CommandError> {
        let session = self.get(session_id)?;
        update(
            app,
            &session,
            |state: &mut SessionState, outbox: &mut Outbox| {
                if !state.is_listening() {
                    return Ok(false);
                }
                state.send_control(outbox, get_context_usage())?;
                Ok(true)
            },
        )
    }

    /// Claudes Scratchpad-Ordner der Session; `None`, solange der Agent nie lief.
    pub fn scratchpad_dir(&self, session_id: &str) -> Result<Option<PathBuf>, CommandError> {
        let session = self.get(session_id)?;
        let dir = session.lock().scratchpad_dir.clone();
        Ok(dir.map(PathBuf::from))
    }

    /// Das Scratchpad der Kommandozeile der Session; `None`, solange sie keines gemeldet hat.
    pub fn cli_scratchpad_dir(&self, session_id: &str) -> Result<Option<PathBuf>, CommandError> {
        let session = self.get(session_id)?;
        let dir = session.lock().cli_scratchpad_dir.clone();
        Ok(dir.map(PathBuf::from))
    }

    /// Beendet den Agenten jeder Session, die seit mindestens `idle_ms` ruht (`completed`/`paused`),
    /// noch einen Prozess hat und nichts mehr im Hintergrund laufen lässt — ein Dev-Server stürbe
    /// sonst still mit. Gibt rund 390 MB je Session frei; die nächste Nachricht startet den Agenten
    /// mit `--resume` neu.
    fn reap_idle(&self, app: &AppHandle, idle_ms: f64) {
        let sessions: Vec<Arc<Session>> = self.lock_sessions().values().cloned().collect();
        let now = now_ms();
        for session in sessions {
            let is_candidate = {
                let state = session.lock();
                state.process.is_some()
                    && state
                        .idle_since
                        .is_some_and(|since: f64| now - since >= idle_ms)
                    && !state.has_running_background()
            };
            if !is_candidate {
                continue;
            }
            // Der Zustand kann sich zwischen der Vorprüfung und hier geändert haben — deshalb erneut
            // unter `update`. Ein Fehler bedeutet nur, dass der nächste Durchlauf es erneut versucht;
            // ein nicht mehr laufender Prozess ist ohnehin das Ziel.
            let _ = update(
                app,
                &session,
                |state: &mut SessionState, outbox: &mut Outbox| {
                    if state.process.is_some()
                        && state
                            .idle_since
                            .is_some_and(|since: f64| now - since >= idle_ms)
                        && !state.has_running_background()
                    {
                        retire_idle_process(state, outbox);
                    }
                    Ok(())
                },
            );
        }
    }

    /// Startet den Hintergrund-Thread, der ruhende Agenten nach der Frist beendet
    /// (`VERWALTER_IDLE_SECONDS`, Standard 30 Minuten).
    pub fn start_reaper(app: AppHandle) {
        let idle_ms: f64 = std::env::var(IDLE_SECONDS_VARIABLE)
            .ok()
            .and_then(|value: String| value.parse::<u64>().ok())
            .filter(|seconds: &u64| *seconds > 0)
            .unwrap_or(DEFAULT_IDLE_SECONDS) as f64
            * 1000.0;
        let spawned = thread::Builder::new()
            .name("session-reaper".to_owned())
            .spawn(move || {
                loop {
                    thread::sleep(IDLE_CHECK_INTERVAL);
                    let registry = app.state::<SessionRegistry>();
                    registry.reap_idle(&app, idle_ms);
                    // Halt bei knappem Kontingent: wieder anlaufen, Stand aktuell halten.
                    registry.quota_tick(&app);
                    // Prompt-Cache der ruhenden Master warmhalten (ADR 082).
                    registry.warm_tick(&app);
                    // Freier Platz der Worktrees prüfen, wenn es fällig ist (ADR 093).
                    registry.disk_tick(&app);
                }
            });
        // Ohne den Reaper laufen ruhende Agenten nur länger — kein Grund, die App zu beenden.
        if let Err(error) = spawned {
            eprintln!("Reaper für ruhende Agenten nicht gestartet: {error}");
        }
    }

    fn get(&self, session_id: &str) -> Result<Arc<Session>, CommandError> {
        self.lock_sessions()
            .get(session_id)
            .cloned()
            .ok_or_else(|| CommandError::SessionNotFound(session_id.to_owned()))
    }

    fn lock_sessions(&self) -> MutexGuard<'_, HashMap<String, Arc<Session>>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_projects(&self) -> MutexGuard<'_, HashMap<String, ProjectState>> {
        self.projects.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Name eines neuen Vorhabens und ob er automatisch entstand (ADR 075, A1, A2): ein Name aus der
/// Namensvorlage gilt wie `project_rename`, gekürzt und von Hand gesetzt; leer oder `None` ist der
/// erste Satz des Auftrags, den Haiku später ersetzen darf.
fn project_name(task: &str, name: Option<&str>) -> (String, bool) {
    match name.and_then(|name: &str| trimmed_name(name).ok()) {
        Some(name) => (name, false),
        None => (name_from_task(task), true),
    }
}

/// Getrimmt und auf die Höchstlänge gekürzt; leer ist ein Fehler.
fn trimmed_name(name: &str) -> Result<String, CommandError> {
    let name: String = name.trim().chars().take(MAX_NAME_CHARS).collect();
    if name.is_empty() {
        return Err(CommandError::Internal(
            "Der Name darf nicht leer sein.".to_owned(),
        ));
    }
    Ok(name)
}

fn project_not_found(project_id: &str) -> CommandError {
    CommandError::Internal(format!("Vorhaben nicht gefunden: {project_id}"))
}

fn home_not_found(home: Home<'_>) -> CommandError {
    match home {
        Home::Project(project_id) => project_not_found(project_id),
        Home::Sprint(sprint_id) => {
            CommandError::Internal(format!("Sprint nicht gefunden: {sprint_id}"))
        }
        Home::None => CommandError::Internal("Weder Vorhaben noch Sprint angegeben.".to_owned()),
    }
}

/// Baut eine Session aus ihrer gespeicherten Zeile, ohne Verlauf und ohne Agenten; steht in noch
/// keiner Map. Die zweite Hälfte ist die Zeile als „pausiert“, wenn die Session beim Beenden aktiv
/// war — der Aufrufer schreibt sie mit `write_paused` zurück, nachdem er die Session eingefügt hat.
fn build_session(
    app: &AppHandle,
    database: &Arc<Database>,
    stored: StoredSession,
) -> Result<(Arc<Session>, Option<SessionRow>), CommandError> {
    let StoredSession {
        row,
        repositories,
        ticket_worktrees,
        station_of,
    } = stored;
    // Ohne Freigabe zeigt der Scratchpad-Reiter keine Bilder; alles andere geht trotzdem.
    if let Some(dir) = &row.scratchpad_dir {
        let _ = app.asset_protocol_scope().allow_directory(dir, true);
    }
    let mut state = SessionState::restored(&row);
    state.cli_scratchpad_dir = database
        .with(|connection| session_rows::load_cli_scratchpad(connection, &row.id))
        .ok()
        .flatten();
    state.ticket_roots = worktrees::ticket_roots(&repositories);
    state.ticket_worktrees = ticket_worktrees;
    state.station_of = station_of;
    let paused_row = if state.needs_settling {
        Some(SessionRow {
            status: SessionStatus::Paused,
            ..row.clone()
        })
    } else {
        None
    };
    let workspace = stored_session_workspace(app, &row.id, row.workspace_dir.as_deref())?;
    let session = Arc::new(Session {
        id: row.id,
        project_id: row.project_id,
        sprint_id: row.sprint_id,
        number: row.number,
        workspace,
        repositories: RwLock::new(repositories),
        database: Arc::clone(database),
        state: Mutex::new(state),
        deleted: AtomicBool::new(false),
    });
    Ok((session, paused_row))
}

fn write_paused(database: &Database, rows: &[SessionRow]) -> Result<(), CommandError> {
    if rows.is_empty() {
        return Ok(());
    }
    database.with(|connection| {
        for row in rows {
            session_rows::upsert(connection, row)?;
        }
        Ok(())
    })
}

impl Session {
    /// Das Vorhaben der Session; `None` bei einer Session eines Sprints (ADR 084).
    pub(crate) fn project_id(&self) -> Option<&str> {
        self.project_id.as_deref()
    }

    /// Der Sprint der Session; `None` bei einer Session eines Vorhabens.
    pub(crate) fn sprint_id(&self) -> Option<&str> {
        self.sprint_id.as_deref()
    }

    fn lock(&self) -> MutexGuard<'_, SessionState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wie `lock`, lädt aber vorher den Verlauf einer wiederhergestellten Session. Alles, was Einträge
    /// liest oder verändert, geht hierüber; `list`, `log` und Statusabfragen brauchen ihn nicht.
    fn lock_loaded(&self) -> Result<MutexGuard<'_, SessionState>, CommandError> {
        let mut state = self.lock();
        if !state.entries_loaded {
            state.load_entries(self)?;
        }
        Ok(state)
    }

    pub(crate) fn log_line(&self, line: String) {
        self.lock().push_log(line);
    }

    /// Die Repositories als Kopie; die Sperre ist danach wieder frei.
    fn repositories(&self) -> Vec<SessionRepository> {
        self.repositories
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn push_repository(&self, repository: SessionRepository) {
        self.repositories
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .push(repository);
    }
}

impl SessionState {
    fn new(name: String, model: ModelId, effort: Effort, mode: Mode) -> Self {
        let now = now_ms();
        SessionState {
            name,
            name_auto: false,
            status: SessionStatus::Starting,
            model,
            codex_model: None,
            effort,
            process_effort: effort,
            process_chrome: false,
            chrome: false,
            endpoint: None,
            process_backend: None,
            process_provider: Provider::Claude,
            process_behavior: None,
            process_repository_count: 0,
            stale_rules: false,
            has_agent_history: false,
            mode,
            created_at: now,
            last_activity_at: now,
            handoff_lines: Vec::new(),
            auto_chain: 0,
            thinking_since: None,
            pause_reason: None,
            fresh_error: false,
            continues_by_itself: false,
            seen_tool_uses: HashSet::new(),
            auto_resume_token: 0,
            seen_at: now,
            is_viewed: false,
            running_ms: 0.0,
            running_since: None,
            context_used: 0,
            context_window: model.initial_context_window(),
            prompt_cache: None,
            cache_message_id: None,
            compact_seq: None,
            compact_turn: false,
            compact_by_hand: false,
            compact_phase: None,
            compact_due_at: None,
            compact_abort_pending: false,
            fallback_model: None,
            last_total_cost: 0.0,
            context_breakdown: None,
            mcp_servers: None,
            mcp_fetched_at: None,
            mcp_actions: HashMap::new(),
            mcp_error: None,
            mcp_auth: None,
            idle_since: None,
            paused_since: None,
            warm_ping_at: None,
            entries_loaded: true,
            needs_settling: false,
            entries: Vec::new(),
            tool_seqs: HashMap::new(),
            turn_sources: Sources::default(),
            turn_texts: Vec::new(),
            todos_seq: None,
            pending: Vec::new(),
            process: None,
            generation: 0,
            translator: Translator::default(),
            log: VecDeque::new(),
            pause_requested: false,
            cancel_requested: false,
            next_request: 0,
            background: Vec::new(),
            scratchpad_dir: None,
            cli_tasks_dir: None,
            cli_scratchpad_dir: None,
            watched_runs: HashSet::new(),
            artifacts_dir: None,
            ticket_roots: Vec::new(),
            ticket_worktrees: Vec::new(),
            last_overlap_key: None,
            tldr: None,
            tldr_at: None,
            tldr_seq: 0,
            tldr_running: false,
            tldr_error: None,
            carries_project_tldr: true,
            side: Vec::new(),
            station_of: None,
            sprint_station_of: None,
            read_only_dirs: Vec::new(),
            question_relay: None,
            inquiry_of: None,
            agent_prompt: None,
            last_report: None,
            plan_guard: None,
            answer_at: None,
            answer_excerpt: None,
            answer_kind: None,
            answer_line: None,
            card_dismissed_at: None,
            card_dismissed_prev: None,
            notified: None,
        }
    }

    /// Der Zustand einer Session, wie ihn die Datenbank kennt. Der Agent-Prozess endet mit der App;
    /// eine vorher aktive Session ist deshalb pausiert und startet mit der nächsten Nachricht neu.
    fn restored(row: &SessionRow) -> Self {
        let was_active = matches!(
            row.status,
            SessionStatus::Starting | SessionStatus::Running | SessionStatus::Waiting
        );
        let mut state = SessionState::new(row.name.clone(), row.model, row.effort, row.mode);
        state.status = if was_active {
            SessionStatus::Paused
        } else {
            row.status
        };
        state.created_at = row.created_at;
        state.last_activity_at = row.last_activity_at;
        state.handoff_lines = handoff::split(row.handoff_line.as_deref());
        state.seen_at = row.seen_at;
        state.running_ms = row.running_ms;
        state.context_used = row.context_used;
        state.context_window = row.context_window;
        state.prompt_cache = row.prompt_cache.clone();
        state.name_auto = row.name_auto;
        state.has_agent_history = row.has_agent_history;
        state.chrome = row.chrome;
        state.codex_model = row.codex_model.clone();
        state.endpoint = row.endpoint.clone();
        state.process_chrome = row.chrome;
        state.scratchpad_dir = row.scratchpad_dir.clone();
        state.inquiry_of = row.inquiry_of.clone();
        state.agent_prompt = row.agent_prompt.clone();
        state.answer_at = row.answer_at;
        state.answer_excerpt = row.answer_excerpt.clone();
        state.answer_kind = row.answer_kind.clone();
        state.answer_line = row.answer_line.clone();
        state.card_dismissed_at = row.card_dismissed_at;
        state.idle_since = None;
        // Vorher eingereihte Nachrichten zählen nicht: die Pause beginnt mit dem Laden.
        state.paused_since = (state.status == SessionStatus::Paused).then(now_ms);
        state.entries_loaded = false;
        state.needs_settling = was_active;
        // Ein gespeichertes TL;DR, das sich nicht mehr lesen lässt, gilt als nicht vorhanden.
        state.tldr = row
            .tldr
            .as_deref()
            .and_then(|json: &str| serde_json::from_str::<SessionTldr>(json).ok());
        if state.tldr.is_some() {
            state.tldr_at = row.tldr_at;
            state.tldr_seq = row.tldr_seq.unwrap_or(0);
        }
        state
    }

    /// Lädt Verlauf und Hintergrund-Einträge aus der Datenbank. Schlägt das fehl, bleibt
    /// `entries_loaded` falsch und der nächste Zugriff versucht es erneut.
    fn load_entries(&mut self, session: &Session) -> Result<(), CommandError> {
        let (entries, background) = session.database.with(|connection| {
            Ok((
                chat_entries::load_all(connection, &session.id)?,
                background_rows::load_items(connection, &session.id)?,
            ))
        })?;
        self.entries = entries;
        self.background = background;
        self.entries_loaded = true;
        self.settle_background_after_restart(session);
        if self.needs_settling {
            let mut outbox = Outbox::default();
            self.settle_after_restart(&mut outbox);
            self.needs_settling = false;
            if !outbox.entries.is_empty() {
                let saved = session.database.with(|connection| {
                    chat_entries::upsert_all(connection, &session.id, &outbox.entries)
                });
                if let Err(error) = saved {
                    self.push_log(format!("Speichern fehlgeschlagen: {error}"));
                }
            }
        }
        Ok(())
    }

    /// Antworten und Ergebnisse, die nach einem Beenden der App nie mehr kommen.
    fn settle_after_restart(&mut self, outbox: &mut Outbox) {
        for entry in &mut self.entries {
            match entry {
                ChatEntry::Question { answer, .. } if answer.is_none() => {
                    *answer = Some("Nicht beantwortet".to_owned());
                }
                ChatEntry::Tool { state, .. } if *state == ToolState::Running => {
                    *state = ToolState::Interrupted;
                }
                _ => continue,
            }
            outbox.entries.push(entry.clone());
        }
    }

    /// Ein Eintrag, der beim Laden noch läuft, stammt aus einem früheren App-Lauf: sein Agent ist
    /// längst beendet. Wird sofort zurückgeschrieben, damit die Datenbank nicht weiter „läuft“ sagt.
    fn settle_background_after_restart(&mut self, session: &Session) {
        let now = now_ms();
        let mut settled: Vec<BackgroundItem> = Vec::new();
        for item in &mut self.background {
            if item.is_running() {
                item.state = BackgroundState::Interrupted;
                item.ended_at = Some(now);
                settled.push(item.clone());
            }
        }
        if settled.is_empty() {
            return;
        }
        let saved = session
            .database
            .with(|connection| background_rows::upsert_items(connection, &session.id, &settled));
        if let Err(error) = saved {
            self.push_log(format!("Speichern fehlgeschlagen: {error}"));
        }
    }

    /// Jede Änderung eines Hintergrund-Eintrags geht hierüber: speichern und die Oberfläche benachrichtigen.
    fn touch_background(&self, outbox: &mut Outbox, index: usize) {
        if let Some(item) = self.background.get(index) {
            // Jede Art: `activity` und `running_command` hängen auch an Befehlen.
            outbox.summary_dirty = true;
            outbox.background.push(item.clone());
            outbox.background_changed = true;
        }
    }

    /// Der laufende Prozess ist die Claude-Kommandozeile mit dem Claude-Abo. Prompt-Cache, Kosten,
    /// Kontingent live und Modell-Ausweichen gibt es nur hier (ADR 033).
    fn is_claude_process(&self) -> bool {
        self.process_provider == Provider::Claude
    }

    /// Hält fest, wann der Cache zuletzt beschrieben oder gelesen wurde. Eine Antwort kommt in
    /// mehreren Zeilen; nur die erste einer neuen `message.id` setzt den Anker.
    fn note_prompt_cache(
        &mut self,
        outbox: &mut Outbox,
        message_id: Option<String>,
        tokens: u32,
        written_5m: u32,
        written_1h: u32,
    ) {
        if !self.is_claude_process() {
            return;
        }
        let previous_ttl: Option<u32> = self
            .prompt_cache
            .as_ref()
            .map(|cache: &PromptCache| cache.ttl_ms);
        // Ohne Angabe gilt die kürzere Dauer als vorsichtige Annahme.
        let ttl_ms: u32 = if written_1h > 0 {
            TTL_1H_MS
        } else if written_5m > 0 {
            TTL_5M_MS
        } else {
            previous_ttl.unwrap_or(TTL_5M_MS)
        };
        let is_new_message: bool = message_id.is_none() || message_id != self.cache_message_id;
        let previous_anchor: Option<f64> = self
            .prompt_cache
            .as_ref()
            .map(|cache: &PromptCache| cache.anchor_at);
        let anchor_at: f64 = match previous_anchor {
            Some(anchor) if !is_new_message => anchor,
            _ => now_ms(),
        };
        if is_new_message {
            self.cache_message_id = message_id;
        }
        let next = PromptCache {
            anchor_at,
            ttl_ms,
            tokens,
            model: self.model,
            compacted_at: None,
        };
        if Some(&next) != self.prompt_cache.as_ref() {
            self.prompt_cache = Some(next);
            outbox.summary_dirty = true;
        }
    }

    /// Hält die Zusammenfassung im Verlauf fest. Nach ihr ist der Cache „neu“, bis die nächste
    /// Antwort ihn beschreibt; den Agenten „Autark“ gibt es ohne `prompt_cache`, dort bleibt nur
    /// die Trennlinie.
    fn note_compaction(
        &mut self,
        outbox: &mut Outbox,
        trigger: Option<String>,
        pre_tokens: Option<u32>,
        post_tokens: Option<u32>,
    ) {
        let by_verwalter = self.compact_turn;
        // Die Kommandozeile schickt danach keine `assistant`-Zeile: der neue Kontext kommt von hier.
        if let Some(tokens) = post_tokens
            && self.context_used != tokens
        {
            self.context_used = tokens;
            outbox.summary_dirty = true;
        }
        self.compact_seq = Some(self.push_entry(outbox, |seq: u32| ChatEntry::Notice {
            seq,
            notice: Notice::Compacted {
                trigger,
                pre_tokens,
                post_tokens,
                summary: None,
                by_verwalter,
            },
            at: None,
        }));
        let Some(cache) = self.prompt_cache.as_mut() else {
            return;
        };
        cache.compacted_at = Some(now_ms());
        outbox.summary_dirty = true;
    }

    /// Schreibt die Kurzfassung in die Trennlinie, die `note_compaction` angelegt hat.
    fn note_compact_summary(&mut self, outbox: &mut Outbox, text: String) {
        let Some(seq) = self.compact_seq.take() else {
            return;
        };
        let Some(ChatEntry::Notice {
            notice:
                Notice::Compacted {
                    trigger,
                    pre_tokens,
                    post_tokens,
                    by_verwalter,
                    ..
                },
            ..
        }) = self.entries.get(seq as usize)
        else {
            return;
        };
        let notice = Notice::Compacted {
            trigger: trigger.clone(),
            pre_tokens: *pre_tokens,
            post_tokens: *post_tokens,
            summary: Some(text),
            by_verwalter: *by_verwalter,
        };
        self.replace_entry(
            outbox,
            ChatEntry::Notice {
                seq,
                notice,
                at: None,
            },
        );
    }

    /// Hält ein Ausweichen auf ein anderes Modell fest. Bei `retry` und `sticky` antwortet Claude
    /// mit dem Ersatzmodell, bis der User wählt; `revert` hebt das auf.
    fn note_model_fallback(
        &mut self,
        outbox: &mut Outbox,
        original_model: String,
        fallback_model: String,
        direction: String,
        text: Option<String>,
    ) {
        let next_fallback: Option<String> = if direction == "revert" {
            None
        } else {
            Some(fallback_model.clone())
        };
        let original_id: Option<ModelId> = ModelId::from_cli_id(&original_model);
        let fallback_id: Option<ModelId> = ModelId::from_cli_id(&fallback_model);
        self.push_entry(outbox, |seq: u32| ChatEntry::Notice {
            seq,
            notice: Notice::ModelFallback {
                original_model,
                original_id,
                fallback_model,
                fallback_id,
                direction,
                text,
            },
            at: None,
        });
        if self.fallback_model != next_fallback {
            self.fallback_model = next_fallback;
            outbox.summary_dirty = true;
        }
    }

    /// Übernimmt einen Moduswechsel, den die Kommandozeile meldet. Ein Wechsel, den der User
    /// selbst ausgelöst hat, steht schon in `mode` und erzeugt keinen Hinweis; ein unbekannter
    /// Wert wird übergangen.
    fn note_permission_mode(&mut self, outbox: &mut Outbox, raw: &str) {
        let Some(mode) = Mode::from_cli_value(raw) else {
            return;
        };
        if mode == self.mode {
            return;
        }
        let previous: Mode = self.mode;
        self.mode = mode;
        outbox.summary_dirty = true;
        self.push_entry(outbox, |seq: u32| ChatEntry::Notice {
            seq,
            notice: Notice::ModeChanged {
                from: previous,
                to: mode,
            },
            at: None,
        });
    }

    /// Die Antwort des Hauptagenten ist abgegeben, ein Subagent arbeitet aber noch: der Agent
    /// setzt von selbst fort, sobald dieser fertig ist (`wake_if_idle`) — die Session ist nicht fertig.
    fn is_awaiting_subagent(&self) -> bool {
        self.status == SessionStatus::Completed
            && self.background.iter().any(|item: &BackgroundItem| {
                item.kind == BackgroundKind::Subagent && item.is_running()
            })
    }

    /// Antwort abgegeben, ein Hintergrund-Befehl ohne lokale Adresse läuft noch: der Agent setzt
    /// fort, sobald er endet (ADR 032). Ein Dev-Server mit Adresse zählt nicht.
    fn awaited_script(&self) -> Option<AwaitedScript> {
        if self.status != SessionStatus::Completed || self.is_awaiting_subagent() {
            return None;
        }
        let mut waiting = self.background.iter().filter(|item: &&BackgroundItem| {
            item.kind == BackgroundKind::Process && item.is_running() && item.url.is_none()
        });
        let first = waiting.next()?;
        let (oldest, count) = waiting.fold(
            (first, 1_u32),
            |(oldest, count): (&BackgroundItem, u32), item: &BackgroundItem| {
                let older = if item.started_at < oldest.started_at {
                    item
                } else {
                    oldest
                };
                (older, count.saturating_add(1))
            },
        );
        Some(AwaitedScript {
            title: oldest.title.clone(),
            started_at: oldest.started_at,
            count,
            description: oldest.description.clone(),
            expected_ms: oldest.expected_ms,
            progress: oldest.progress,
            progress_at: oldest.progress_at,
            last_line: oldest.last_line.clone(),
        })
    }

    /// Laufende Subagenten und Skripte (Befehl oder Prozess ohne Adresse); ein Server mit Adresse zählt nicht.
    fn activity(&self) -> Option<ActivityCount> {
        let (mut agents, mut scripts) = (0_u32, 0_u32);
        let mut since: Option<f64> = None;
        for item in self.background.iter().filter(|item| item.is_running()) {
            match item.kind {
                BackgroundKind::Subagent => agents += 1,
                _ if item.url.is_none() => scripts += 1,
                _ => continue,
            }
            since = Some(since.map_or(item.started_at, |oldest: f64| oldest.min(item.started_at)));
        }
        Some(ActivityCount {
            agents,
            scripts,
            since: since?,
        })
    }

    /// Der älteste laufende Vordergrund-Befehl des Hauptagenten.
    fn running_command(&self) -> Option<RunStatus> {
        let oldest = self
            .background
            .iter()
            .filter(|item: &&BackgroundItem| {
                item.kind == BackgroundKind::Command && item.is_running()
            })
            .min_by(|left: &&BackgroundItem, right: &&BackgroundItem| {
                left.started_at.total_cmp(&right.started_at)
            })?;
        Some(RunStatus {
            tool_use_id: oldest.tool_use_id.clone(),
            description: oldest.description.clone(),
            command: oldest.title.clone(),
            started_at: oldest.started_at,
            expected_ms: oldest.expected_ms,
            progress: oldest.progress,
            progress_at: oldest.progress_at,
            last_line: oldest.last_line.clone(),
        })
    }

    /// Belegt einen Platz der globalen Warteschlange (ADR 068, Regel a; `slots::holds_slot`). Eine
    /// pausierte Session nie, auch nicht die einer Station mit scharfem Zeitgeber (Taiga #227).
    /// Die Umsetzung, an deren Master das Zugende dieser Session geht: die ihrer Station, sonst die der
    /// Sprint-Station, deren Kind-Vorhaben sie führt (ADR 084).
    fn reporting_for(&self) -> Option<String> {
        self.station_of
            .clone()
            .or_else(|| self.sprint_station_of.clone())
    }

    pub(crate) fn holds_slot(&self) -> bool {
        slots::holds_slot(
            self.status,
            self.awaits_background() || self.continues_by_itself,
        )
    }

    /// Abgegeben, ein Subagent oder ein Skript läuft noch, nach dem der Agent von selbst weitermacht.
    fn awaits_background(&self) -> bool {
        self.is_awaiting_subagent() || self.awaited_script().is_some()
    }

    /// Pausiert am Kontingent mit scharfem Zeitgeber und bekannter Rücksetzzeit (ADR 051).
    fn waits_for_resume(&self) -> bool {
        self.status == SessionStatus::Paused
            && matches!(
                self.pause_reason,
                Some(PauseReason::Quota {
                    resets_at: Some(_),
                    auto_resume: true,
                })
            )
    }

    /// Fälligkeit der Rücksetzzeit, solange die Session am Kontingent pausiert, scharf oder nicht, mit
    /// Station oder ohne: Das Kontingent ist kontoweit, die Warteschlange hält Stationen bis dahin
    /// (`usage::pause_hold_until`, Taiga #227).
    pub(crate) fn quota_pause_due_at(&self) -> Option<f64> {
        match self.pause_reason {
            Some(PauseReason::Quota {
                resets_at: Some(resets_at),
                ..
            }) if self.status == SessionStatus::Paused => Some(auto_resume::due_at(resets_at)),
            _ => None,
        }
    }

    /// Ab wann das Fortsetzen fällig ist, solange die Session mit scharfem Zeitgeber pausiert.
    fn resume_due_at(&self) -> Option<f64> {
        match self.pause_reason {
            Some(PauseReason::Quota {
                resets_at: Some(resets_at),
                auto_resume: true,
            }) if self.status == SessionStatus::Paused => Some(auto_resume::due_at(resets_at)),
            _ => None,
        }
    }

    /// Abgeschlossen, ohne offene Rückfrage, ohne laufenden Subagent oder Skript: Eine neue Eingabe
    /// unterbricht nichts und beantwortet nichts.
    fn rests(&self) -> bool {
        self.status == SessionStatus::Completed
            && self.pending.is_empty()
            && !self.is_awaiting_subagent()
            && self.awaited_script().is_none()
    }

    fn has_running_background(&self) -> bool {
        self.background.iter().any(BackgroundItem::is_running)
    }

    /// Gibt den Agenten einer ruhenden Session frei, auf dem Weg des Leerlauf-Reapers
    /// (`retire_idle_process`); die nächste Nachricht startet ihn mit `--resume` neu. Läuft noch
    /// etwas im Hintergrund, behält die Session ihn.
    fn release_agent(&mut self, outbox: &mut Outbox) {
        if self.process.is_some() && self.is_resting() {
            retire_idle_process(self, outbox);
        }
    }

    /// Weder der Agent noch etwas im Hintergrund arbeitet: ein Neustart des Prozesses unterbricht nichts.
    fn is_resting(&self) -> bool {
        !matches!(
            self.status,
            SessionStatus::Starting | SessionStatus::Running | SessionStatus::Waiting
        ) && !self.has_running_background()
    }

    /// Der Agent-Prozess endet oder wird ersetzt: was noch läuft, ist unterbrochen. Es kann trotzdem
    /// weiterlaufen (ein Dev-Server überlebt seinen Agenten womöglich) — deshalb nie „nicht ausgeführt“.
    fn interrupt_background(&mut self, outbox: &mut Outbox) {
        let now = now_ms();
        for index in 0..self.background.len() {
            if !self.background[index].is_running() {
                continue;
            }
            self.background[index].state = BackgroundState::Interrupted;
            self.background[index].ended_at = Some(now);
            self.touch_background(outbox, index);
        }
    }

    /// Unter der Sperre zulässig: liest je laufendem Prozess nur den Kopf seiner Ausgabedatei.
    fn detect_urls(&mut self, outbox: &mut Outbox) {
        for index in 0..self.background.len() {
            let item = &self.background[index];
            let needs_url =
                item.kind == BackgroundKind::Process && item.is_running() && item.url.is_none();
            let Some(file) = item.output_file.as_deref().filter(|_| needs_url) else {
                continue;
            };
            let Some(url) = read_head(Path::new(file), URL_SCAN_BYTES)
                .as_deref()
                .and_then(find_local_url)
            else {
                continue;
            };
            self.background[index].url = Some(url);
            self.touch_background(outbox, index);
        }
    }

    fn background_index(&self, matches: impl Fn(&BackgroundItem) -> bool) -> Option<usize> {
        self.background.iter().position(matches)
    }

    /// Arbeitet der Agent in `completed` oder `paused` von selbst weiter (nach dem Ende eines
    /// Subagenten oder Hintergrundprozesses), läuft die Session wieder. Eine angeforderte Pause
    /// oder ein Abbruch hat Vorrang.
    fn wake_if_idle(&mut self, outbox: &mut Outbox) {
        let is_idle = matches!(
            self.status,
            SessionStatus::Completed | SessionStatus::Paused
        );
        if is_idle && !self.pause_requested && !self.cancel_requested {
            self.set_status(outbox, SessionStatus::Running);
        }
    }

    fn push_log(&mut self, line: String) {
        let line: String = line.chars().take(MAX_LOG_LINE_CHARS).collect();
        if self.log.len() >= MAX_LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(line);
    }

    /// Merkt den Zeitpunkt, an dem der User gesendet oder der Agent abgegeben hat. Zeigt die
    /// Oberfläche die Session gerade, gilt das Neue sofort als gesehen.
    fn touch_activity(&mut self, outbox: &mut Outbox) {
        let now = now_ms();
        self.last_activity_at = now;
        if self.is_viewed {
            self.seen_at = now;
        }
        outbox.summary_dirty = true;
    }

    /// Das Denken ist vorbei (Gedankengang, Werkzeug, Text, Zugende); meldet nur, wenn es lief.
    fn stop_thinking(&mut self, outbox: &mut Outbox) {
        if self.thinking_since.take().is_some() {
            outbox.summary_dirty = true;
        }
    }

    fn set_status(&mut self, outbox: &mut Outbox, status: SessionStatus) {
        // Auch ohne Wechsel: Ein Zugende nach dem Hintergrund-Eintrag beendet das Weitermachen.
        self.continues_by_itself = false;
        if self.status == status {
            return;
        }
        let now = now_ms();
        if self.status == SessionStatus::Running
            && let Some(since) = self.running_since.take()
        {
            self.running_ms += now - since;
        }
        if status == SessionStatus::Running {
            self.running_since = Some(now);
        }
        self.idle_since =
            matches!(status, SessionStatus::Completed | SessionStatus::Paused).then_some(now);
        self.paused_since = (status == SessionStatus::Paused).then_some(now);
        self.status = status;
        if status != SessionStatus::Running {
            self.thinking_since = None;
        }
        if status != SessionStatus::Paused {
            self.pause_reason = None;
        }
        self.fresh_error = status == SessionStatus::Error;
        // Ein Fehler oder Abbruch beendet den Compact: Die Sperre geht weg (ADR 070, Nachtrag).
        if matches!(status, SessionStatus::Error | SessionStatus::Cancelled) {
            let prepared = self
                .compact_phase
                .take()
                .is_some_and(|phase: CompactPhase| phase != CompactPhase::Compacting);
            if prepared && status == SessionStatus::Error {
                self.push_compact_note(outbox, "Die Vorbereitung ist abgebrochen");
            }
        }
        if matches!(
            status,
            SessionStatus::Completed
                | SessionStatus::Paused
                | SessionStatus::Error
                | SessionStatus::Cancelled
        ) {
            outbox.station_idle = self.reporting_for();
        }
        outbox.summary_dirty = true;
        if matches!(
            status,
            SessionStatus::Waiting | SessionStatus::Completed | SessionStatus::Error
        ) {
            self.touch_activity(outbox);
        }
    }

    /// Hängt einen Eintrag an; `build` bekommt seine `seq`. Hier bekommt er seinen Zeitpunkt: Wer
    /// einen Eintrag baut, schreibt `at: None`.
    fn push_entry(&mut self, outbox: &mut Outbox, build: impl FnOnce(u32) -> ChatEntry) -> u32 {
        let seq = u32::try_from(self.entries.len()).unwrap_or(u32::MAX);
        let mut entry = build(seq);
        entry.stamp(now_ms());
        self.entries.push(entry.clone());
        outbox.entries.push(entry);
        seq
    }

    fn push_user(
        &mut self,
        outbox: &mut Outbox,
        text: &str,
        attachments: Vec<Attachment>,
        skill: Option<SkillRef>,
        comments: Vec<ReviewComment>,
        device: Option<&str>,
    ) {
        let sent_at = now_ms();
        self.push_entry(outbox, |seq: u32| ChatEntry::User {
            seq,
            text: text.to_owned(),
            sent_at,
            attachments,
            skill,
            comments,
            origin: device.map(str::to_owned),
            queued: false,
            discarded: false,
        });
        self.note_input(outbox);
        self.auto_chain = 0;
        // Wer sendet, hat die Session gesehen.
        self.seen_at = self.last_activity_at;
    }

    /// Die Eingabe eines Zugs: `push_user`, aber `/compact` ist keine Frage, die Antwort des
    /// Dashboards bleibt, wie sie war. `true`, wenn die Eingabe nur `/compact` ist.
    fn push_user_turn(
        &mut self,
        outbox: &mut Outbox,
        text: &str,
        attachments: Vec<Attachment>,
        skill: Option<SkillRef>,
        comments: Vec<ReviewComment>,
        device: Option<&str>,
    ) -> bool {
        let by_hand = text.trim() == compact::COMPACT_TEXT;
        let kept = (
            self.answer_at,
            self.answer_excerpt.clone(),
            self.answer_kind.clone(),
            self.answer_line.clone(),
        );
        self.push_user(outbox, text, attachments, skill, comments, device);
        if by_hand {
            (
                self.answer_at,
                self.answer_excerpt,
                self.answer_kind,
                self.answer_line,
            ) = kept;
        }
        by_hand
    }

    /// `push_user_turn` für eine eingereihte eigene Nachricht (Taiga-Story 190): Der Eintrag steht
    /// sofort im Chat und trägt `queued`.
    fn push_queued_user(
        &mut self,
        outbox: &mut Outbox,
        text: &str,
        attachments: Vec<Attachment>,
        skill: Option<SkillRef>,
        comments: Vec<ReviewComment>,
        device: Option<&str>,
    ) {
        self.push_user_turn(outbox, text, attachments, skill, comments, device);
        for entry in [self.entries.last_mut(), outbox.entries.last_mut()]
            .into_iter()
            .flatten()
        {
            if let ChatEntry::User { queued, .. } = entry {
                *queued = true;
            }
        }
    }

    /// Wartet der Eintrag `seq` als eigene Nachricht auf einen Platz (Taiga-Story 190).
    pub(super) fn is_queued(&self, seq: u32) -> bool {
        matches!(
            self.entries.get(seq as usize),
            Some(ChatEntry::User { queued: true, .. })
        )
    }

    /// Verwirft die wartende eigene Nachricht `seq` (Taiga-Story 218): kein `queued` mehr, dafür
    /// `discarded`. `false`, wenn der Eintrag nicht mehr wartet.
    pub(super) fn discard_queued(&mut self, outbox: &mut Outbox, seq: u32) -> bool {
        if !self.is_queued(seq) {
            return false;
        }
        self.set_queued(outbox, seq, false);
        if let Some(entry) = self.entries.get_mut(seq as usize) {
            if let ChatEntry::User { discarded, .. } = entry {
                *discarded = true;
            }
            if let Some(last) = outbox.entries.last_mut() {
                *last = entry.clone();
            }
        }
        true
    }

    fn set_queued(&mut self, outbox: &mut Outbox, seq: u32, value: bool) {
        let Some(entry) = self.entries.get_mut(seq as usize) else {
            return;
        };
        let ChatEntry::User { queued, .. } = entry else {
            return;
        };
        *queued = value;
        outbox.entries.push(entry.clone());
    }

    /// Ohne die Folgen für `seen_at` und `auto_chain`: Das Ziel bleibt ungelesen, die Kettenbremse
    /// zählt weiter.
    fn push_session_message(
        &mut self,
        outbox: &mut Outbox,
        text: &str,
        sender: &SessionRef,
        subject: Option<&str>,
    ) {
        let sent_at = now_ms();
        self.push_entry(outbox, |seq: u32| ChatEntry::SessionMessage {
            seq,
            text: text.to_owned(),
            sent_at,
            sender: sender.clone(),
            subject: subject.map(str::to_owned),
        });
        self.note_input(outbox);
    }

    /// Eine neue Eingabe ist da: Die Einstiegszeilen und die Antwort des Dashboards (Auszug und
    /// gemeldete Art) der letzten Antwort gelten nicht mehr, auch nicht nach Archivieren und Zurückholen.
    fn note_input(&mut self, outbox: &mut Outbox) {
        self.touch_activity(outbox);
        self.handoff_lines.clear();
        self.notified = None;
        self.answer_at = None;
        self.answer_excerpt = None;
        self.answer_kind = None;
        self.answer_line = None;
    }

    /// Eine Rückfrage ist beantwortet; ist sie die letzte, arbeitet der Agent weiter.
    fn resume_after_answer(&mut self, outbox: &mut Outbox) {
        if self.pending.is_empty() && self.status == SessionStatus::Waiting {
            self.set_status(outbox, SessionStatus::Running);
        }
    }

    /// Eine neue Antwort beginnt, nach allen Schritten, die scheitern können: Ein Fehlstart lässt
    /// den Namen stehen. Der Name kommt aus dem geschriebenen Text, nicht aus dem Stand des
    /// Vorhabens. `true`, wenn die Session damit ihren ersten Namen bekommt.
    fn begin_turn(
        &mut self,
        outbox: &mut Outbox,
        session: &Session,
        text: &str,
        agent_text: &str,
    ) -> bool {
        let titled =
            self.status == SessionStatus::New && self.name == format!("Session {}", session.number);
        if titled {
            self.name = name_from_task(text);
            self.name_auto = true;
            outbox.summary_dirty = true;
        }
        self.begin_sourcing(agent_text);
        titled
    }

    /// Ersetzt einen Eintrag und behält dabei seinen Zeitpunkt.
    fn replace_entry(&mut self, outbox: &mut Outbox, mut entry: ChatEntry) {
        let Some(slot) = self.entries.get_mut(entry.seq() as usize) else {
            return;
        };
        entry.keep_time_of(slot);
        *slot = entry.clone();
        outbox.entries.push(entry);
    }

    /// `device`: der Gast, der die Rückfrage beantwortet hat (ADR 059); sonst `None`.
    fn set_question_answer(
        &mut self,
        outbox: &mut Outbox,
        seq: u32,
        text: String,
        device: Option<&str>,
    ) {
        let Some(entry) = self.entries.get_mut(seq as usize) else {
            return;
        };
        let ChatEntry::Question { answer, origin, .. } = entry else {
            return;
        };
        *answer = Some(text);
        *origin = device.map(str::to_owned);
        outbox.entries.push(entry.clone());
    }

    /// Ein Fehlergebnis, das nach einer angeforderten Pause oder einem Abbruch eintrifft, ist der abgewürgte Aufruf selbst — deshalb „unterbrochen“, nicht „fehlgeschlagen“.
    fn finish_tool(&mut self, outbox: &mut Outbox, tool_use_id: &str, failed: bool) {
        // `TodoWrite` und `AskUserQuestion` liefern ein Ergebnis ohne vorheriges `ToolStarted`.
        let Some(&seq) = self.tool_seqs.get(tool_use_id) else {
            return;
        };
        let Some(entry) = self.entries.get_mut(seq as usize) else {
            return;
        };
        let ChatEntry::Tool { state, .. } = entry else {
            return;
        };
        if *state != ToolState::Running {
            return;
        }
        *state = if !failed {
            ToolState::Done
        } else if self.pause_requested || self.cancel_requested {
            ToolState::Interrupted
        } else {
            ToolState::Failed
        };
        outbox.entries.push(entry.clone());
    }

    /// Ein unterbrochener Aufruf kann trotzdem gelaufen sein — deshalb „unterbrochen“, nie „nicht ausgeführt“.
    fn interrupt_running_tools(&mut self, outbox: &mut Outbox) {
        for entry in &mut self.entries {
            let ChatEntry::Tool { state, .. } = entry else {
                continue;
            };
            if *state != ToolState::Running {
                continue;
            }
            *state = ToolState::Interrupted;
            outbox.entries.push(entry.clone());
        }
    }

    fn update_todos(&mut self, outbox: &mut Outbox, items: Vec<TodoItem>) {
        match self.todos_seq {
            Some(seq) => self.replace_entry(
                outbox,
                ChatEntry::Todos {
                    seq,
                    items,
                    at: None,
                },
            ),
            None => {
                let seq = self.push_entry(outbox, |seq: u32| ChatEntry::Todos {
                    seq,
                    items,
                    at: None,
                });
                self.todos_seq = Some(seq);
            }
        }
    }

    /// Antworten, die nie mehr kommen: die Fragen bleiben sichtbar, aber nicht mehr offen. Ein
    /// offener Aufruf eines Session-Werkzeugs endet mit seinem Kanal als Fehler.
    fn abandon_pending(&mut self, outbox: &mut Outbox, label: &str) {
        for (_, request) in std::mem::take(&mut self.pending) {
            self.set_question_answer(outbox, request.seq, label.to_owned(), None);
        }
    }

    fn next_request_id(&mut self) -> String {
        self.next_request += 1;
        format!("app-{}", self.next_request)
    }

    /// Es gibt einen Prozess, und er ist weder abgebrochen noch fehlgeschlagen.
    fn is_listening(&self) -> bool {
        self.process.is_some()
            && !matches!(self.status, SessionStatus::Cancelled | SessionStatus::Error)
    }

    /// Schickt eine Steueranfrage — an einen Prozess, der nicht mehr zuhört, nur nicht.
    fn send_control(&mut self, outbox: &mut Outbox, request: Value) -> Result<(), CommandError> {
        if !self.is_listening() {
            return Ok(());
        }
        let request_id = self.next_request_id();
        outbox.write(self, control_request(&request_id, request))
    }

    fn apply_event(&mut self, outbox: &mut Outbox, event: AgentEvent) {
        match event {
            AgentEvent::Ready { slash_commands, .. } => {
                if slash_commands.is_some() {
                    outbox.slash_commands = slash_commands;
                }
                if !self.has_agent_history {
                    self.has_agent_history = true;
                    outbox.summary_dirty = true;
                }
                if self.status == SessionStatus::Starting {
                    self.set_status(outbox, SessionStatus::Running);
                }
            }
            AgentEvent::ThinkingStarted => {
                self.wake_if_idle(outbox);
                if self.status == SessionStatus::Running && self.thinking_since.is_none() {
                    self.thinking_since = Some(now_ms());
                    outbox.summary_dirty = true;
                }
            }
            AgentEvent::Text(text) => {
                self.wake_if_idle(outbox);
                self.stop_thinking(outbox);
                note_links(outbox, &text);
                let lines: Vec<HandoffLine> = handoff::handoff_lines(&text);
                if self.handoff_lines != lines {
                    self.handoff_lines = lines;
                    outbox.summary_dirty = true;
                }
                let seq: u32 = self.push_entry(outbox, |seq: u32| ChatEntry::Text {
                    seq,
                    text,
                    unsourced: Vec::new(),
                    at: None,
                });
                self.turn_texts.push(seq);
            }
            AgentEvent::Thinking { text, seconds } => {
                self.wake_if_idle(outbox);
                self.stop_thinking(outbox);
                self.push_entry(outbox, |seq: u32| ChatEntry::Thinking {
                    seq,
                    text,
                    seconds,
                    at: None,
                });
            }
            AgentEvent::ToolStarted {
                tool_use_id,
                tool,
                target,
                description,
                used_paths,
                input,
                input_truncated,
            } => {
                self.wake_if_idle(outbox);
                self.stop_thinking(outbox);
                outbox
                    .tool_inputs
                    .push((tool_use_id.clone(), input, input_truncated));
                self.note_ticket_worktrees(outbox, &used_paths);
                self.note_touched_files(outbox, &tool, &used_paths);
                for path in &used_paths {
                    self.turn_sources.push_path(path);
                }
                if let Some(guard) = &mut self.plan_guard
                    && plan::is_plan_tool(&tool)
                {
                    guard.called = true;
                }
                let is_write: bool = tool == "Write";
                let entry_tool_use_id = tool_use_id.clone();
                let seq = self.push_entry(outbox, |seq: u32| ChatEntry::Tool {
                    seq,
                    tool_use_id: entry_tool_use_id,
                    tool,
                    target,
                    state: ToolState::Running,
                    at: None,
                    description,
                });
                self.tool_seqs.insert(tool_use_id, seq);
                if is_write {
                    self.push_artifact_entries(outbox, &used_paths);
                }
            }
            AgentEvent::ToolFinished {
                tool_use_id,
                failed,
            } => self.finish_tool(outbox, &tool_use_id, failed),
            AgentEvent::ToolOutput {
                tool_use_id,
                text,
                detail,
                truncated,
            } => {
                self.turn_sources.push_text(&text);
                outbox.tool_outputs.push((tool_use_id, detail, truncated));
            }
            AgentEvent::Todos(items) => {
                self.wake_if_idle(outbox);
                self.update_todos(outbox, items);
            }
            AgentEvent::QuestionAsked {
                request_id,
                question_kind,
                questions,
                input,
                ..
            } => self.ask(outbox, request_id, question_kind, questions, input, None),
            AgentEvent::SessionToolPermission { request_id, input } => {
                // Ohne Prozess gibt es niemanden, der auf die Antwort wartet.
                let _ = outbox.write(self, allow(&request_id, input));
            }
            AgentEvent::ContextUsed(used) => {
                if self.context_used != used {
                    self.context_used = used;
                    outbox.summary_dirty = true;
                }
            }
            AgentEvent::TurnEnded {
                end,
                context_window,
                denials,
                total_cost_usd,
            } => {
                self.stop_thinking(outbox);
                self.end_turn(outbox, end, context_window, denials, total_cost_usd);
            }
            AgentEvent::CacheUsed {
                message_id,
                tokens,
                written_5m,
                written_1h,
            } => self.note_prompt_cache(outbox, message_id, tokens, written_5m, written_1h),
            AgentEvent::TokensUsed {
                message_id,
                model,
                input,
                cache_write,
                cache_read,
                output,
            } => outbox.token_rows.push(token_usage::TokenRow {
                // Ohne `message.id` zählt jede Zeile für sich.
                message_id: message_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                at_ms: now_ms(),
                model: model.unwrap_or_default(),
                input: u64::from(input),
                cache_write: u64::from(cache_write),
                cache_read: u64::from(cache_read),
                output: u64::from(output),
            }),
            AgentEvent::Compacted {
                trigger,
                pre_tokens,
                post_tokens,
            } => self.note_compaction(outbox, trigger, pre_tokens, post_tokens),
            AgentEvent::CompactSummary(text) => self.note_compact_summary(outbox, text),
            // Ohne `wake_if_idle`: der Stand des Kontingents ist keine Arbeit des Agenten.
            AgentEvent::RateLimit(info) => {
                if self.is_claude_process() {
                    outbox.rate_limit = Some(info);
                }
            }
            AgentEvent::ModelFallback {
                original_model,
                fallback_model,
                direction,
                text,
            } => self.note_model_fallback(outbox, original_model, fallback_model, direction, text),
            AgentEvent::Info(text) => {
                self.push_entry(outbox, |seq: u32| ChatEntry::Notice {
                    seq,
                    notice: Notice::Info { text },
                    at: None,
                });
            }
            AgentEvent::PermissionMode(raw) => self.note_permission_mode(outbox, &raw),
            // Ohne `wake_if_idle`: die Antwort auf eine Abfrage ist keine Arbeit des Agenten.
            AgentEvent::ContextBreakdown(mut breakdown) => {
                breakdown.fetched_at = now_ms();
                self.context_breakdown = Some(breakdown);
                outbox.context_changed = true;
            }
            AgentEvent::McpServers(servers) => self.apply_mcp_servers(outbox, servers),
            AgentEvent::McpAuthStarted {
                request_id,
                auth_url,
                callback_expected,
            } => self.mcp_auth_started(outbox, &request_id, auth_url, callback_expected),
            AgentEvent::ControlSucceeded { request_id } => {
                self.mcp_answered(outbox, &request_id, None);
            }
            AgentEvent::ControlFailed { request_id, error } => {
                self.mcp_answered(outbox, &request_id, Some(error));
            }
            // Den Ordner gibt die App vor (`use_scratchpad`); meldet die Kommandozeile doch einen
            // eigenen, schreibt der Agent trotzdem in den vorgegebenen. Gebraucht wird der gemeldete
            // nur für den Ordner `tasks` daneben, in dem die Ausgabe laufender Befehle liegt.
            AgentEvent::ScratchpadDir(dir) => {
                self.cli_tasks_dir = Path::new(&dir)
                    .parent()
                    .map(|parent: &Path| parent.join(CLI_TASKS_DIR));
                if self.cli_scratchpad_dir.as_deref() != Some(dir.as_str()) {
                    self.cli_scratchpad_dir = Some(dir.clone());
                    outbox.cli_scratchpad_dir = Some(dir);
                }
            }
            AgentEvent::CommandStarted {
                tool_use_id,
                command,
                description,
            } => self.start_new_background(
                outbox,
                NewBackground {
                    id: tool_use_id.clone(),
                    tool_use_id,
                    kind: BackgroundKind::Command,
                    title: command,
                    subagent_type: None,
                    description,
                },
            ),
            AgentEvent::CommandFinished {
                tool_use_id,
                output,
                exit_code,
            } => self.finish_command(outbox, &tool_use_id, &output, exit_code),
            AgentEvent::CommandTask {
                tool_use_id,
                task_id,
            } => self.attach_command_task(outbox, &tool_use_id, task_id),
            AgentEvent::CommandBackgrounded {
                tool_use_id,
                task_id,
            } => self.background_command(outbox, &tool_use_id, task_id),
            AgentEvent::TaskStarted {
                task_id,
                tool_use_id,
                kind,
                title,
                subagent_type,
                description,
            } => {
                if self
                    .background_index(|item: &BackgroundItem| item.matches_task(&task_id))
                    .is_none()
                {
                    let kind = match kind {
                        TaskKind::Process => BackgroundKind::Process,
                        TaskKind::Subagent => BackgroundKind::Subagent,
                    };
                    self.start_new_background(
                        outbox,
                        NewBackground {
                            id: task_id,
                            tool_use_id,
                            kind,
                            title,
                            subagent_type,
                            description,
                        },
                    );
                }
            }
            AgentEvent::TaskOutputFile { tool_use_id, path } => {
                if let Some(index) = self.background_index(|item: &BackgroundItem| {
                    item.kind == BackgroundKind::Process && item.tool_use_id == tool_use_id
                }) {
                    self.background[index].output_file = Some(path);
                    self.touch_background(outbox, index);
                    self.watch_run(outbox, index);
                }
            }
            AgentEvent::TaskProgress { task_id, tool_uses } => {
                if let Some(index) =
                    self.background_index(|item: &BackgroundItem| item.matches_task(&task_id))
                {
                    self.background[index].tool_uses = tool_uses;
                    self.touch_background(outbox, index);
                }
            }
            AgentEvent::TaskEnded {
                task_id,
                end,
                summary,
                output_file,
            } => self.end_task(outbox, &task_id, end, summary, output_file),
            AgentEvent::GitCommandEnded {
                started_at,
                ended_at,
            } => outbox.commit_windows.push((started_at, ended_at)),
            AgentEvent::SubagentStep {
                parent_tool_use_id,
                tool,
                target,
                used_paths,
            } => {
                self.note_ticket_worktrees(outbox, &used_paths);
                self.note_touched_files(outbox, &tool, &used_paths);
                if let Some(index) = self.subagent_index(&parent_tool_use_id) {
                    let steps = &mut self.background[index].steps;
                    push_step(
                        steps,
                        SubagentStep {
                            tool,
                            target,
                            text: None,
                            at: Some(now_ms()),
                        },
                    );
                    self.touch_background(outbox, index);
                }
            }
            AgentEvent::SubagentText {
                parent_tool_use_id,
                text,
            } => {
                if let Some(index) = self.subagent_index(&parent_tool_use_id) {
                    let item = &mut self.background[index];
                    push_step(
                        &mut item.steps,
                        SubagentStep {
                            tool: String::new(),
                            target: String::new(),
                            text: Some(clip_step_text(&text)),
                            at: Some(now_ms()),
                        },
                    );
                    item.result = Some(text);
                    self.touch_background(outbox, index);
                }
            }
            AgentEvent::SubagentModel { tool_use_id, model } => {
                if let Some(index) =
                    self.background_index(|item: &BackgroundItem| item.tool_use_id == tool_use_id)
                {
                    self.background[index].model = Some(model);
                    self.touch_background(outbox, index);
                }
            }
            AgentEvent::Unknown(line) => self.push_log(line),
        }
    }

    /// Merkt sich die Ticket-Worktrees, die ein Werkzeug-Aufruf nennt. Liest nur Text — unter der
    /// Session-Sperre kein Git und kein Dateisystem.
    fn note_ticket_worktrees(&mut self, outbox: &mut Outbox, used_paths: &[String]) {
        if self.ticket_roots.is_empty() {
            return;
        }
        for text in used_paths {
            for (position, folder) in
                worktrees::mentioned_ticket_worktrees(&self.ticket_roots, text)
            {
                let is_known = self.ticket_worktrees.iter().any(
                    |(known_position, known_folder): &(u32, String)| {
                        *known_position == position && known_folder.eq_ignore_ascii_case(&folder)
                    },
                );
                if is_known {
                    continue;
                }
                self.ticket_worktrees.push((position, folder.clone()));
                outbox.ticket_worktrees.push((position, folder));
            }
        }
    }

    /// Je geschriebenem Artefakt eine Karte im Verlauf; ohne Artefakt-Ordner (Agent nie gestartet)
    /// passiert nichts.
    fn push_artifact_entries(&mut self, outbox: &mut Outbox, used_paths: &[String]) {
        let Some(dir) = self.artifacts_dir.clone() else {
            return;
        };
        for path in used_paths {
            let Some(file) = crate::artifacts::artifact_file_of(&dir, path) else {
                continue;
            };
            let artifact_kind = crate::artifacts::kind_of_entry(&dir.join(&file));
            self.push_entry(outbox, |seq: u32| ChatEntry::Artifact {
                seq,
                path: path.clone(),
                file,
                artifact_kind,
                at: None,
            });
        }
    }

    /// Merkt sich die Dateien, die ein schreibendes Werkzeug nennt. Liest nur Text — wie
    /// `note_ticket_worktrees`.
    fn note_touched_files(&mut self, outbox: &mut Outbox, tool: &str, used_paths: &[String]) {
        if !WRITING_TOOLS.contains(&tool) {
            return;
        }
        let touched_at = now_ms();
        for path in used_paths {
            outbox
                .touched_files
                .push((attribution::normalize_path(path), touched_at));
        }
    }

    fn subagent_index(&self, tool_use_id: &str) -> Option<usize> {
        self.background_index(|item: &BackgroundItem| {
            item.kind == BackgroundKind::Subagent && item.tool_use_id == tool_use_id
        })
    }

    /// Die Form ohne Beschreibung; nur die Tests legen Einträge so an.
    #[cfg(test)]
    fn start_background(
        &mut self,
        outbox: &mut Outbox,
        id: String,
        tool_use_id: String,
        kind: BackgroundKind,
        title: String,
        subagent_type: Option<String>,
    ) {
        self.start_new_background(
            outbox,
            NewBackground {
                id,
                tool_use_id,
                kind,
                title,
                subagent_type,
                description: None,
            },
        );
    }

    fn start_new_background(&mut self, outbox: &mut Outbox, new: NewBackground) {
        if matches!(new.kind, BackgroundKind::Command | BackgroundKind::Process) {
            outbox.run_starts.push(new.id.clone());
        }
        self.background.push(BackgroundItem {
            id: new.id,
            tool_use_id: new.tool_use_id,
            kind: new.kind,
            state: BackgroundState::Running,
            title: new.title,
            started_at: now_ms(),
            ended_at: None,
            exit_code: None,
            url: None,
            output_file: None,
            subagent_type: new.subagent_type,
            model: None,
            tool_uses: 0,
            steps: Vec::new(),
            result: None,
            task_id: None,
            description: new.description,
            expected_ms: None,
            progress: None,
            progress_at: None,
            last_line: None,
        });
        self.touch_background(outbox, self.background.len() - 1);
    }

    fn finish_command(
        &mut self,
        outbox: &mut Outbox,
        tool_use_id: &str,
        output: &str,
        exit_code: Option<i32>,
    ) {
        let Some(index) = self.background_index(|item: &BackgroundItem| {
            item.kind == BackgroundKind::Command && item.id == tool_use_id
        }) else {
            return;
        };
        let item = &mut self.background[index];
        item.state = if exit_code == Some(0) {
            BackgroundState::Completed
        } else {
            BackgroundState::Failed
        };
        item.exit_code = exit_code;
        let ended_at = now_ms();
        item.ended_at = Some(ended_at);
        if exit_code == Some(0) {
            outbox
                .run_records
                .push((item.title.clone(), ended_at - item.started_at, ended_at));
        }
        let (tail, truncated) = tail_text(output, MAX_COMMAND_OUTPUT_BYTES);
        outbox.outputs.push((item.id.clone(), tail, truncated));
        self.touch_background(outbox, index);
    }

    /// Der Befehl kennt ab hier seinen Vorgang und, falls der Ordner der Kommandozeile bekannt ist,
    /// die Datei mit seiner laufenden Ausgabe.
    fn attach_command_task(&mut self, outbox: &mut Outbox, tool_use_id: &str, task_id: String) {
        let Some(index) = self.background_index(|item: &BackgroundItem| {
            item.kind == BackgroundKind::Command && item.id == tool_use_id
        }) else {
            return;
        };
        let output_file = self.cli_tasks_dir.as_ref().map(|dir: &PathBuf| {
            dir.join(format!("{task_id}{CLI_TASK_OUTPUT_SUFFIX}"))
                .to_string_lossy()
                .into_owned()
        });
        let item = &mut self.background[index];
        item.task_id = Some(task_id);
        if output_file.is_some() {
            item.output_file = output_file;
        }
        self.touch_background(outbox, index);
        self.watch_run(outbox, index);
    }

    /// Die Anfrage an den Agenten, die den Eintrag `item_id` anhält; `None`, wenn er nicht anzuhalten ist.
    fn stop_request(&self, item_id: &str) -> Option<Value> {
        self.stop_target(item_id)
            .map(|task_ref: String| stop_task(&task_ref))
    }

    /// Der laufende Eintrag, den „Anhalten“ trifft, als Vorgang des Agenten; ein Befehl im
    /// Vordergrund hat keinen.
    fn stop_target(&self, item_id: &str) -> Option<String> {
        self.background
            .iter()
            .find(|item: &&BackgroundItem| {
                item.id == item_id && item.kind != BackgroundKind::Command && item.is_running()
            })
            .map(|item: &BackgroundItem| item.task_ref().to_owned())
    }

    /// Der Befehl läuft nach seinem Zeitlimit als Prozess weiter. Kam sein Werkzeug-Ergebnis vor
    /// diesem Wechsel und hat ihn nicht gemeldet, hat es ihn beendet — er wird deshalb wieder
    /// laufend (ein Ergebnis mit dem Wechsel des eigenen Vorgangs beendet ihn nicht). Ein
    /// unterbrochener bleibt unterbrochen.
    fn background_command(&mut self, outbox: &mut Outbox, tool_use_id: &str, task_id: String) {
        let Some(index) = self.background_index(|item: &BackgroundItem| {
            item.id == tool_use_id && item.state != BackgroundState::Interrupted
        }) else {
            return;
        };
        let item = &mut self.background[index];
        item.kind = BackgroundKind::Process;
        item.task_id = Some(task_id);
        item.state = BackgroundState::Running;
        item.ended_at = None;
        item.exit_code = None;
        self.touch_background(outbox, index);
        // Gleiche ID, gleiche Datei: ein laufender Wächter liest einfach weiter.
        self.watch_run(outbox, index);
    }

    /// Startet nach dem Freigeben der Sperre einen Wächter für die Ausgabedatei des Eintrags, wenn
    /// er läuft, die Datei kennt und noch keiner ihn beobachtet.
    fn watch_run(&mut self, outbox: &mut Outbox, index: usize) {
        let Some(item) = self.background.get(index) else {
            return;
        };
        let Some(file) = item
            .output_file
            .clone()
            .filter(|_: &String| item.is_running())
        else {
            return;
        };
        if self.watched_runs.insert(item.id.clone()) {
            outbox.run_watches.push((item.id.clone(), file));
        }
    }

    /// Übernimmt den Stand eines Wächters. `false`: der Eintrag läuft nicht mehr, der Wächter
    /// endet. Der Stand liegt nur im Speicher; gespeichert wird er mit der nächsten anderen
    /// Änderung des Eintrags, spätestens an seinem Ende.
    fn apply_live_run(
        &mut self,
        outbox: &mut Outbox,
        item_id: &str,
        reading: run_watch::LiveReading,
    ) -> bool {
        let Some(item) = self
            .background
            .iter_mut()
            .find(|item: &&mut BackgroundItem| item.id == item_id && item.is_running())
        else {
            self.watched_runs.remove(item_id);
            return false;
        };
        let Some((progress, last_line)) = reading else {
            return true;
        };
        if item.progress != progress || item.last_line != last_line {
            if item.progress != progress {
                item.progress_at = progress.is_some().then(now_ms);
            }
            item.progress = progress;
            item.last_line = last_line;
            outbox.live_changed = true;
            // Die Karten laden über das bestehende Ereignis nach; gespeichert wird später.
            outbox.background_changed = true;
        }
        true
    }

    /// Nur ein laufender Eintrag endet: ein unterbrochener bleibt unterbrochen, auch wenn der
    /// Agent danach noch sein Ende meldet.
    fn end_task(
        &mut self,
        outbox: &mut Outbox,
        task_id: &str,
        end: TaskEnd,
        summary: Option<String>,
        output_file: Option<String>,
    ) {
        let Some(index) = self.background_index(|item: &BackgroundItem| {
            item.matches_task(task_id) && item.is_running()
        }) else {
            return;
        };
        let awaited = self.awaits_background();
        let item = &mut self.background[index];
        item.state = match end {
            TaskEnd::Completed => BackgroundState::Completed,
            TaskEnd::Failed => BackgroundState::Failed,
            TaskEnd::Stopped => BackgroundState::Stopped,
        };
        let ended_at = now_ms();
        item.ended_at = Some(ended_at);
        if output_file.is_some() {
            item.output_file = output_file;
        }
        match item.kind {
            BackgroundKind::Process => {
                let exit_code = summary.as_deref().and_then(exit_code_from_summary);
                item.exit_code = match (exit_code, end) {
                    (None, TaskEnd::Completed) => Some(0),
                    (code, _) => code,
                };
                if end == TaskEnd::Completed && item.exit_code == Some(0) {
                    outbox.run_records.push((
                        item.title.clone(),
                        ended_at - item.started_at,
                        ended_at,
                    ));
                }
            }
            BackgroundKind::Subagent => {
                if item.result.is_none() && end == TaskEnd::Completed {
                    item.result = summary;
                }
            }
            BackgroundKind::Command => {}
        }
        // Sonst gäbe der Durchgang den Platz frei, bevor der Agent aufwacht (ADR 068).
        self.continues_by_itself |= awaited && !self.awaits_background() && self.process.is_some();
        self.touch_background(outbox, index);
    }

    fn ask(
        &mut self,
        outbox: &mut Outbox,
        request_id: String,
        question_kind: QuestionKind,
        questions: Vec<Question>,
        input: Value,
        tool: Option<session_tools::PendingTool>,
    ) {
        let entry_request_id = request_id.clone();
        let wake_request_id = request_id.clone();
        let entry_questions = questions.clone();
        let tool_request = tool
            .as_ref()
            .map(|tool: &session_tools::PendingTool| tool.request.clone())
            .filter(|request: &ToolRequest| !matches!(request, ToolRequest::AskUser));
        let chain_limited = tool
            .as_ref()
            .is_some_and(|tool: &session_tools::PendingTool| tool.chain_limited);
        let seq = self.push_entry(outbox, |seq: u32| ChatEntry::Question {
            seq,
            request_id: entry_request_id,
            question_kind,
            questions: entry_questions,
            answer: None,
            tool_request,
            chain_limited,
            origin: None,
            at: None,
        });
        self.pending.push((
            request_id,
            PendingRequest {
                question_kind,
                questions,
                input,
                seq,
                tool,
            },
        ));
        // Nur der Wechsel in „fragt“ ist ein Ereignis: Eine zweite Frage bei offener ersten wartet mit.
        let begins_asking = self.status != SessionStatus::Waiting;
        self.set_status(outbox, SessionStatus::Waiting);
        if question_kind == QuestionKind::AskUser {
            outbox.asked_user = Some(wake_request_id.clone());
        }
        if begins_asking && let Some(implementation_id) = &self.station_of {
            outbox.station_asks = Some((implementation_id.clone(), wake_request_id));
        }
    }

    fn end_turn(
        &mut self,
        outbox: &mut Outbox,
        end: TurnEnd,
        context_window: Option<u32>,
        denials: Vec<Denial>,
        total_cost_usd: Option<f64>,
    ) {
        if let Some(window) = context_window
            && window != self.context_window
        {
            self.context_window = window;
            outbox.summary_dirty = true;
        }
        self.todos_seq = None;
        let was_compact = std::mem::take(&mut self.compact_turn);
        // „Compact abbrechen“ galt diesem Zug: Sein Ende löst keine neue Bitte aus (nur dieses eine Mal).
        let compact_aborted = std::mem::take(&mut self.compact_abort_pending);
        let by_hand = std::mem::take(&mut self.compact_by_hand);
        // Nur ein abgeschlossenes Zugende macht daraus eine Karte; in jedem anderen Ausgang verfällt er.
        let notified: Option<Notification> = self.notified.take();
        if self.cancel_requested {
            self.end_sourcing();
            return;
        }
        if was_compact {
            let reason = match &end {
                TurnEnd::Completed => None,
                TurnEnd::Aborted => Some("abgebrochen".to_owned()),
                TurnEnd::Failed(text) | TurnEnd::QuotaExhausted { text, .. } => Some(text.clone()),
            };
            if let Some(reason) = reason {
                // Der Benutzer wollte pausieren: der gewöhnliche Pausenweg, er setzt den Merker zurück.
                if self.pause_requested {
                    self.pause_after_interrupt(outbox);
                } else if let (Some(_), TurnEnd::QuotaExhausted { text, resets_at }, true) =
                    (self.compact_phase, &end, self.is_claude_process())
                {
                    // Im Compact mit Vorbereitung hält das Kontingent die Session an, die Sperre bleibt;
                    // Fortsetzen nimmt den Compact wieder auf (ADR 070, Nachtrag).
                    self.pause_for_quota(outbox, text.clone(), *resets_at);
                } else {
                    self.end_failed_compact(outbox, &reason);
                }
                return;
            }
        }
        // Vor `note_unsourced`, das die Einträge der Antwort abgibt.
        let excerpt: Option<String> = self.turn_excerpt();
        let unsourced: Vec<u32> = self.note_unsourced(outbox);
        self.note_turn_summary(outbox, denials, total_cost_usd, unsourced);
        // Aufschlüsselung und MCP-Liste sind Beiwerk: ein Fehler beim Einreihen darf das Ende der Antwort nicht stören.
        let _ = self.send_control(outbox, get_context_usage());
        let _ = self.send_control(outbox, mcp_status());
        match end {
            TurnEnd::Aborted => self.pause_after_interrupt(outbox),
            TurnEnd::QuotaExhausted { text, resets_at } if self.is_claude_process() => {
                self.pause_for_quota(outbox, text, resets_at);
            }
            _ if self.pause_requested => self.pause_after_interrupt(outbox),
            // Das Kontingent gibt es nur im Claude-Prozess; anderswo ist die Meldung ein Fehler.
            TurnEnd::Failed(text) | TurnEnd::QuotaExhausted { text, .. } => {
                self.interrupt_running_tools(outbox);
                self.abandon_pending(outbox, "Nicht beantwortet");
                self.push_entry(outbox, |seq: u32| ChatEntry::Error {
                    seq,
                    title: "Fehler vom Agenten".to_owned(),
                    text,
                    at: None,
                });
                self.set_status(outbox, SessionStatus::Error);
            }
            // Der Zug des Verwalters ist keine Antwort: nichts einordnen, nichts ungelesen machen,
            // keine Prüfung des Wächters, kein weiterer Compact (ADR 070).
            TurnEnd::Completed if was_compact => {
                // Fertig: Die Sperre geht weg, ein Durchgang spielt die wartenden Nachrichten ein.
                self.compact_phase = None;
                let (last_activity_at, seen_at) = (self.last_activity_at, self.seen_at);
                self.set_status(outbox, SessionStatus::Completed);
                self.last_activity_at = last_activity_at;
                self.seen_at = seen_at;
                outbox.turn_completed = true;
            }
            TurnEnd::Completed => {
                self.set_status(outbox, SessionStatus::Completed);
                // Ein `/compact` von Hand ist keine Antwort.
                if !by_hand {
                    self.note_answer(outbox, excerpt, notified);
                }
                outbox.compact = !compact_aborted;
                outbox.turn_completed = true;
                self.check_plan(outbox);
            }
        }
    }

    /// Auszug der letzten Antwort dieses Zugs für das Dashboard; liest nur die Einträge des Zugs.
    fn turn_excerpt(&self) -> Option<String> {
        let text: &str = self.turn_texts.iter().rev().find_map(|seq: &u32| {
            match self.entries.get(*seq as usize) {
                Some(ChatEntry::Text { text, .. }) => Some(text.as_str()),
                _ => None,
            }
        })?;
        crate::dashboard::excerpt(text)
    }

    /// Ein abgegebener Zug einer Session ohne Station: Zeitpunkt und Auszug für das Dashboard, dazu Art
    /// und Zeile, wenn der Agent sie mit `verwalter_notify_user` gemeldet hat; sonst bleibt es bei der
    /// Karte „Antwort liegt vor“ (ADR 077). Pause, Kontingent, Fehler und Abbruch kommen hier nie an.
    fn note_answer(
        &mut self,
        outbox: &mut Outbox,
        excerpt: Option<String>,
        notified: Option<Notification>,
    ) {
        if self.station_of.is_some() {
            return;
        }
        self.answer_at = Some(self.last_activity_at);
        self.answer_excerpt = excerpt;
        self.answer_kind = notified
            .as_ref()
            .map(|notification: &Notification| notification.kind.text().to_owned());
        self.answer_line = notified.as_ref().map(notify::stored_line);
        outbox.summary_dirty = true;
    }

    /// Der Wächter am Ende eines abgeschlossenen Zugs (ADR 062). Arbeitet noch ein Subagent oder ein
    /// Skript, setzt der Agent von selbst fort: Dann ist der Zug noch nicht zu Ende.
    fn check_plan(&mut self, outbox: &mut Outbox) {
        if !self.rests() {
            return;
        }
        match advance_guard(&mut self.plan_guard) {
            (GuardStep::Remind, _) => outbox.plan_reminder = true,
            (GuardStep::Notice, Some(guard)) => {
                self.push_entry(outbox, |seq: u32| ChatEntry::Notice {
                    seq,
                    notice: Notice::PlanMissing {
                        task: guard.task,
                        settled: false,
                    },
                    at: None,
                });
            }
            _ => {}
        }
    }

    /// Eine neue Antwort beginnt: sie wird gegen die Nachricht des Users und alles, was die
    /// Werkzeuge danach liefern, abgeglichen (ADR 036).
    fn begin_sourcing(&mut self, user_text: &str) {
        self.end_sourcing();
        self.turn_sources.push_text(user_text);
    }

    fn end_sourcing(&mut self) {
        self.turn_sources = Sources::default();
        self.turn_texts.clear();
    }

    /// Gleicht die Text-Einträge der Antwort mit ihren Quellen ab und schreibt die Angaben ohne
    /// Fundstelle in die Einträge. Gibt die `seq` der Einträge mit Treffern zurück.
    fn note_unsourced(&mut self, outbox: &mut Outbox) -> Vec<u32> {
        let sources: Sources = std::mem::take(&mut self.turn_sources);
        let text_seqs: Vec<u32> = std::mem::take(&mut self.turn_texts);
        let mut marked: Vec<u32> = Vec::new();
        for seq in text_seqs {
            let Some(ChatEntry::Text { text, .. }) = self.entries.get(seq as usize) else {
                continue;
            };
            let unsourced: Vec<String> = sourcing::unsourced(text, &sources);
            if unsourced.is_empty() {
                continue;
            }
            let entry = ChatEntry::Text {
                seq,
                text: text.clone(),
                unsourced,
                at: None,
            };
            self.replace_entry(outbox, entry);
            marked.push(seq);
        }
        marked
    }

    /// Schließt eine Antwort mit ihren abgelehnten Aufrufen und ihren Kosten ab. `total_cost_usd`
    /// ist über den Prozess aufsummiert: die Kosten dieser Antwort sind der Zuwachs; ein kleinerer
    /// Wert als der letzte kann nur von einem neuen Zähler kommen und gilt selbst.
    fn note_turn_summary(
        &mut self,
        outbox: &mut Outbox,
        denials: Vec<Denial>,
        total_cost_usd: Option<f64>,
        unsourced: Vec<u32>,
    ) {
        let mut cost_usd: Option<f64> = None;
        if self.is_claude_process()
            && let Some(total) = total_cost_usd
        {
            let delta: f64 = if total >= self.last_total_cost {
                total - self.last_total_cost
            } else {
                total
            };
            self.last_total_cost = total;
            cost_usd = (delta > 0.0).then_some(delta);
        }
        if denials.is_empty() && cost_usd.is_none() && unsourced.is_empty() {
            return;
        }
        self.push_entry(outbox, |seq: u32| ChatEntry::Notice {
            seq,
            notice: Notice::TurnSummary {
                denials,
                cost_usd,
                unsourced,
            },
            at: None,
        });
    }

    fn pause_after_interrupt(&mut self, outbox: &mut Outbox) {
        self.interrupt_running_tools(outbox);
        self.set_status(outbox, SessionStatus::Paused);
        self.pause_requested = false;
    }

    /// Warnung im Verlauf statt Fehlerkarte, Session pausiert mit Begründung (ADR 051). Der Prozess
    /// bleibt offen; endet er, startet `send` ihn neu.
    ///
    /// Ist die Session schon am Kontingent pausiert, ist das eine Wiederholung: Ein Zug, den die
    /// Kommandozeile nach einem Hintergrund-Befehl selbst beginnt, lief erneut ins Kontingent. Der
    /// scharfe Zeitgeber bleibt dann scharf: bei gleicher oder unbekannter Rücksetzzeit mit seiner Marke,
    /// bei einer neuen Zeit mit neuer Marke und neuem Zeitgeber (`Outbox::restart_auto_resume`). Wer
    /// nicht scharf war, bleibt es (ADR 064, Nachtrag 2026-11-24).
    fn pause_for_quota(&mut self, outbox: &mut Outbox, text: String, resets_at: Option<i64>) {
        let now_secs = (now_ms() / MS_PER_SECOND) as i64;
        let resets_at: Option<f64> = reset_text::resolve(resets_at, &text, now_secs)
            .map(|seconds: i64| seconds as f64 * MS_PER_SECOND);
        let repeated: Option<(Option<f64>, bool)> = match (self.status, &self.pause_reason) {
            (
                SessionStatus::Paused,
                Some(PauseReason::Quota {
                    resets_at,
                    auto_resume,
                }),
            ) => Some((*resets_at, *auto_resume)),
            _ => None,
        };
        self.interrupt_running_tools(outbox);
        self.abandon_pending(outbox, "Nicht beantwortet");
        self.push_entry(outbox, |seq: u32| ChatEntry::Notice {
            seq,
            notice: Notice::QuotaExhausted { text, resets_at },
            at: None,
        });
        self.pause_after_interrupt(outbox);
        match repeated {
            Some((before, true)) => {
                if let Some(new) = resets_at
                    && before != Some(new)
                {
                    self.auto_resume_token += 1;
                    self.pause_reason = Some(PauseReason::Quota {
                        resets_at: Some(new),
                        auto_resume: true,
                    });
                    outbox.restart_auto_resume = Some(ArmedResume {
                        token: self.auto_resume_token,
                        resets_at: new,
                    });
                }
            }
            _ => {
                self.pause_reason = Some(PauseReason::Quota {
                    resets_at,
                    auto_resume: false,
                });
            }
        }
        // Wie beim Fehler: der Agent hat abgegeben, die Sidebar soll es zeigen.
        self.touch_activity(outbox);
    }

    /// `Some` nur, wenn der Zeitgeber neu starten muss: doppelt `true` lässt den laufenden stehen.
    fn set_auto_resume(
        &mut self,
        outbox: &mut Outbox,
        enabled: bool,
    ) -> Result<Option<ArmedResume>, CommandError> {
        let not_waiting = || {
            CommandError::AutoResumeUnavailable(
                "Die Session wartet nicht auf das Kontingent".to_owned(),
            )
        };
        if self.status != SessionStatus::Paused {
            return Err(not_waiting());
        }
        let Some(PauseReason::Quota {
            resets_at,
            auto_resume,
        }) = &mut self.pause_reason
        else {
            return Err(not_waiting());
        };
        let Some(resets_at) = *resets_at else {
            return Err(CommandError::AutoResumeUnavailable(
                "Die Rücksetzzeit des Kontingents ist unbekannt".to_owned(),
            ));
        };
        if enabled && *auto_resume {
            return Ok(None);
        }
        let was_armed = *auto_resume;
        *auto_resume = enabled;
        self.auto_resume_token += 1;
        outbox.summary_dirty = true;
        if was_armed {
            outbox.station_disarmed.clone_from(&self.station_of);
        }
        Ok(enabled.then_some(ArmedResume {
            token: self.auto_resume_token,
            resets_at,
        }))
    }

    fn auto_resume_is_current(&self, armed: ArmedResume) -> bool {
        self.auto_resume_token == armed.token
            && self.status == SessionStatus::Paused
            && self.pause_reason
                == Some(PauseReason::Quota {
                    resets_at: Some(armed.resets_at),
                    auto_resume: true,
                })
    }

    fn auto_resume_failed(&mut self, outbox: &mut Outbox, message: String) {
        self.auto_resume_token += 1;
        if let Some(PauseReason::Quota { auto_resume, .. }) = &mut self.pause_reason {
            if *auto_resume {
                outbox.station_disarmed.clone_from(&self.station_of);
            }
            *auto_resume = false;
            outbox.summary_dirty = true;
        }
        self.push_entry(outbox, |seq: u32| ChatEntry::Error {
            seq,
            title: "Automatisches Fortsetzen fehlgeschlagen".to_owned(),
            text: message,
            at: None,
        });
    }

    fn process_exited(&mut self, outbox: &mut Outbox, exit_code: Option<i32>) {
        self.process = None;
        self.continues_by_itself = false;
        self.forget_mcp(outbox);
        // Vor der frühen Rückkehr: auch nach einem Fehler vom Agenten stünden laufende Einträge
        // sonst bis zum nächsten App-Start auf „läuft“.
        self.interrupt_background(outbox);
        // Endet der Prozess nach einer Kontingent-Antwort (ungemessen), bleibt die Warnung stehen.
        if self.cancel_requested
            || self.status == SessionStatus::Error
            || self.pause_reason.is_some()
        {
            return;
        }
        self.interrupt_running_tools(outbox);
        self.abandon_pending(outbox, "Nicht beantwortet");
        let code = exit_code.map_or_else(|| "unbekannt".to_owned(), |value: i32| value.to_string());
        self.push_entry(outbox, |seq: u32| ChatEntry::Error {
            seq,
            title: "Agent beendet".to_owned(),
            text: format!("Claude wurde unerwartet beendet (Exit-Code {code})."),
            at: None,
        });
        self.set_status(outbox, SessionStatus::Error);
    }
}

impl Outbox {
    /// Reiht eine Zeile für den Prozess der Session ein; ohne Prozess gibt es niemanden, der sie liest.
    fn write(&mut self, state: &SessionState, line: String) -> Result<(), CommandError> {
        let Some(process) = &state.process else {
            return Err(CommandError::AgentStopped);
        };
        self.process = Some(Arc::clone(process));
        self.lines.push(line);
        Ok(())
    }

    /// Schließt den Prozess nach den eingereihten Zeilen (siehe `retire_process`).
    fn retire(&mut self, state: &SessionState) {
        if let Some(process) = &state.process {
            self.process = Some(Arc::clone(process));
            self.retire = true;
        }
    }

    fn emit(&self, app: &AppHandle, session: &Session) {
        for entry in &self.entries {
            let event = ChatEntryEvent {
                session_id: session.id.clone(),
                entry: entry.clone(),
            };
            if let Err(error) = app.emit(CHAT_ENTRY_EVENT, event) {
                session.log_line(format!("Chat-Ereignis nicht gesendet: {error}"));
            }
        }
        if let Some(summary) = &self.summary
            && let Err(error) = app.emit(SESSION_CHANGED_EVENT, summary)
        {
            session.log_line(format!("Session-Ereignis nicht gesendet: {error}"));
        }
        if self.background_changed {
            let event = BackgroundChangedEvent {
                session_id: session.id.clone(),
            };
            if let Err(error) = app.emit(BACKGROUND_CHANGED_EVENT, event) {
                session.log_line(format!("Hintergrund-Ereignis nicht gesendet: {error}"));
            }
        }
        if self.context_changed {
            let event = ContextChangedEvent {
                session_id: session.id.clone(),
            };
            if let Err(error) = app.emit(CONTEXT_CHANGED_EVENT, event) {
                session.log_line(format!("Kontext-Ereignis nicht gesendet: {error}"));
            }
        }
        if self.mcp_changed {
            let event = McpChangedEvent {
                session_id: session.id.clone(),
            };
            if let Err(error) = app.emit(mcp::MCP_CHANGED_EVENT, event) {
                session.log_line(format!("MCP-Ereignis nicht gesendet: {error}"));
            }
        }
        if let Some(info) = &self.rate_limit {
            app.state::<UsageService>().apply_rate_limit(app, info);
        }
        for url in &self.open_urls {
            if let Err(error) = app.opener().open_url(url, None::<&str>) {
                session.log_line(format!("Anmeldeseite nicht geöffnet: {error}"));
            }
        }
        // Erst freigegeben kann die Oberfläche Bilder aus dem Scratchpad über das Asset-Protokoll zeigen.
        if let Some(dir) = &self.scratchpad_dir
            && let Err(error) = app.asset_protocol_scope().allow_directory(dir, true)
        {
            session.log_line(format!("Scratchpad nicht freigegeben: {error}"));
        }
    }

    fn deliver(self, session: &Session) -> Result<(), CommandError> {
        let Some(process) = self.process else {
            return Ok(());
        };
        let mut delivered = Ok(());
        for line in &self.lines {
            if let Err(error) = process.write_line(line) {
                session.log_line(format!("Schreiben an den Agenten fehlgeschlagen: {error}"));
                delivered = Err(CommandError::AgentStopped);
                break;
            }
        }
        if self.retire {
            retire_process(process);
        }
        delivered
    }
}

/// Verändert den Zustand unter der Sperre und verschickt die Folgen danach.
fn update<R>(
    app: &AppHandle,
    session: &Arc<Session>,
    change: impl FnOnce(&mut SessionState, &mut Outbox) -> Result<R, CommandError>,
) -> Result<R, CommandError> {
    let mut outbox = Outbox::default();
    let result = {
        let mut state = session.lock_loaded()?;
        let held_slot = state.holds_slot();
        let held_phase = state.compact_phase;
        let result = change(&mut state, &mut outbox);
        // Der Wechsel in oder aus der Sperre ändert, worauf die Nachrichten warten; fällt die Sperre,
        // folgt ein Durchgang, der sie einspielt (ADR 070, Nachtrag).
        if held_phase != state.compact_phase {
            outbox.summary_dirty = true;
            outbox.inbox_changed = true;
            outbox.slots_changed |= state.compact_phase.is_none();
        }
        // Vorher und nachher, nicht je Statuswechsel: Auch ein endender Subagent oder ein
        // ausgeschalteter Zeitgeber gibt einen Platz frei (ADR 068).
        outbox.slots_changed |= held_slot != state.holds_slot();
        // Zugende ohne Statuswechsel: Ein wartendes Skript oder ein Subagent einer abgegebenen Station
        // endet mit dem Prozess, der Status bleibt `Completed`. Auch das weckt den Master (ADR 070).
        if outbox.station_idle.is_none()
            && crate::implementation::master::turn_just_ended(
                held_slot,
                state.reporting_for().is_some(),
                state.status,
                state.awaits_background() || state.continues_by_itself,
            )
        {
            outbox.station_idle = state.reporting_for();
        }
        // Auch bei einem Fehler: die Closure kann den Zustand schon verändert haben.
        persist(session, &mut state, &mut outbox);
        outbox.summary = changed_summary(session, &state, &outbox);
        result
    };
    outbox.emit(app, session);
    // Ein Kind-Master ist keine Station: Die Sprint-Station folgt ihm nur, wenn die Umsetzung des Sprints
    // neu gemeldet wird (B3). Ein Gast sieht keinen Sprint (ADR 084).
    if outbox.summary_dirty
        && let Some(registry) = app.try_state::<SessionRegistry>()
        && let Some(view) = registry.child_master_view(&session.id)
    {
        crate::implementation::announce(app, &view);
    }
    if outbox.inbox_changed
        && let Some(registry) = app.try_state::<SessionRegistry>()
    {
        registry.announce_inbox_if_changed(app);
    }
    if let Some(names) = outbox.slash_commands.take()
        && let Err(error) = skills::builtin::remember_claude_commands(&session.database, &names)
    {
        session.log_line(format!("Befehlsliste nicht gespeichert: {error}"));
    }
    if !outbox.token_rows.is_empty() {
        tempo::notify_changed(app, &session.id);
    }
    // Git gehört nicht unter die Session-Sperre.
    let windows = std::mem::take(&mut outbox.commit_windows);
    if !windows.is_empty() {
        commit_scan::schedule(Arc::clone(session), windows);
    }
    for (item_id, file) in std::mem::take(&mut outbox.run_watches) {
        run_watch::schedule(app.clone(), Arc::clone(session), item_id, file);
    }
    // Die Session-Sperre ist hier frei: Der Durchgang nimmt seine Sperren selbst. Die Haken einer
    // Station lassen ihn selbst laufen.
    if (outbox.turn_completed || outbox.slots_changed)
        && outbox.station_idle.is_none()
        && outbox.station_disarmed.is_none()
    {
        schedule_pass(app);
    }
    if let Some(armed) = outbox.restart_auto_resume.take() {
        auto_resume::spawn(app, &session.id, armed);
    }
    if let Some(implementation_id) = outbox.station_idle.take() {
        implementation::schedule_station_session_end(app, implementation_id, session.id.clone());
    }
    if let Some(implementation_id) = outbox.station_disarmed.take() {
        implementation::schedule_station_disarmed(app, implementation_id);
    }
    // Reicht die Frage im Sprint an einen Master hoch, weckt sie ihn mit der Frage selbst (ADR 084, F4),
    // nicht mit „fragt den Benutzer“.
    if let Some(request_id) = outbox.asked_user.take()
        && let Some(registry) = app.try_state::<SessionRegistry>()
        && registry.relay_question(app, session, &request_id)
    {
        outbox.station_asks = None;
    }
    if let Some((implementation_id, request_id)) = outbox.station_asks.take() {
        implementation::schedule_station_question(
            app,
            implementation_id,
            session.id.clone(),
            request_id,
        );
    }
    if outbox.plan_reminder {
        schedule_plan_reminder(app, session);
    }
    if outbox.compact {
        compact::schedule(app, session);
    }
    let value = result?;
    outbox.deliver(session)?;
    Ok(value)
}

/// Die Zusammenfassung für `session://changed`. Eine gelöschte Session sendet keine: das Frontend
/// nähme die unbekannte ID wieder auf und zeigte eine Geisterzeile bis zum Neuladen (Taiga 35).
fn changed_summary(
    session: &Session,
    state: &SessionState,
    outbox: &Outbox,
) -> Option<SessionSummary> {
    ((outbox.summary_dirty || outbox.live_changed) && !session.deleted.load(Ordering::SeqCst))
        .then(|| summarize(session, state))
}

/// Die Erinnerung des Wächters geht in einem eigenen Thread hinaus, wie die Warteschlange der
/// Session-Nachrichten: `update` läuft hier oft im Lesethread des Agenten.
fn schedule_plan_reminder(app: &AppHandle, session: &Arc<Session>) {
    let thread_app = app.clone();
    let thread_session = Arc::clone(session);
    let spawned = thread::Builder::new()
        .name("plan-reminder".to_owned())
        .spawn(move || {
            thread_app
                .state::<SessionRegistry>()
                .send_plan_reminder(&thread_app, &thread_session);
        });
    if let Err(error) = spawned {
        session.log_line(format!("Erinnerung des Wächters nicht gestartet: {error}"));
    }
}

/// Text, der leer ist oder nur aus Leerzeichen besteht, beginnt keinen Zug — es sei denn, ein Anhang
/// oder ein Kommentar kommt mit.
fn refuse_empty_message(
    text: &str,
    attachment_ids: &[String],
    comments: &[ReviewComment],
) -> Result<(), CommandError> {
    if text.trim().is_empty() && attachment_ids.is_empty() && comments.is_empty() {
        return Err(CommandError::Implementation(EMPTY_MESSAGE.to_owned()));
    }
    Ok(())
}

/// Ohne Anhänge bleibt die Nachricht ein String wie vor den Anhängen.
fn message_line(text: &str, attachments: &[Attachment]) -> Result<String, CommandError> {
    if attachments.is_empty() {
        return Ok(user_message(text));
    }
    Ok(user_message_content(attachments::message_content(
        text,
        attachments,
    )?))
}

fn row_of(session: &Session, state: &SessionState) -> SessionRow {
    SessionRow {
        id: session.id.clone(),
        name: state.name.clone(),
        name_auto: state.name_auto,
        status: state.status,
        model: state.model,
        codex_model: state.codex_model.clone(),
        prompt_cache: state.prompt_cache.clone(),
        effort: state.effort,
        mode: state.mode,
        created_at: state.created_at,
        last_activity_at: state.last_activity_at,
        seen_at: state.seen_at,
        handoff_line: handoff::join(&state.handoff_lines),
        chrome: state.chrome,
        running_ms: state.running_ms,
        context_used: state.context_used,
        context_window: state.context_window,
        has_agent_history: state.has_agent_history,
        workspace_dir: Some(session.workspace.to_string_lossy().into_owned()),
        scratchpad_dir: state.scratchpad_dir.clone(),
        project_id: session.project_id.clone(),
        sprint_id: session.sprint_id.clone(),
        number: session.number,
        // `upsert` schreibt die TL;DR-Spalten nicht; das tut `db::tldr`.
        tldr: None,
        tldr_at: None,
        tldr_seq: None,
        inquiry_of: state.inquiry_of.clone(),
        agent_prompt: state.agent_prompt.clone(),
        answer_at: state.answer_at,
        answer_excerpt: state.answer_excerpt.clone(),
        answer_kind: state.answer_kind.clone(),
        answer_line: state.answer_line.clone(),
        card_dismissed_at: state.card_dismissed_at,
        endpoint: state.endpoint.clone(),
    }
}

/// Schreibt, was der `Outbox` an Änderungen trägt, in die Datenbank — unter der Session-Sperre,
/// damit zwei Änderungen derselben Session nicht in vertauschter Reihenfolge ankommen.
/// Ein Fehler landet im Protokoll der Session; die Session läuft weiter.
fn persist(session: &Session, state: &mut SessionState, outbox: &mut Outbox) {
    if session.deleted.load(Ordering::SeqCst) {
        return;
    }
    // Geschätzt wird hier, weil nur `persist` den Zustand und die Datenbank zugleich hält — und
    // vor dem Schreiben, damit die gespeicherte Nutzlast die Schätzung schon trägt.
    estimate_run_starts(session, state, outbox);
    let saved = session.database.with(|connection| {
        // Erst die Session, dann ihre Einträge: die Einträge verweisen auf die Zeile.
        if outbox.summary_dirty {
            session_rows::upsert(connection, &row_of(session, state))?;
        }
        if !outbox.entries.is_empty() {
            chat_entries::upsert_all(connection, &session.id, &outbox.entries)?;
        }
        // Erst die Einträge, dann ihre Ausgaben: `set_output` aktualisiert nur bestehende Zeilen.
        if !outbox.background.is_empty() {
            background_rows::upsert_items(connection, &session.id, &outbox.background)?;
        }
        for (id, output, truncated) in &outbox.outputs {
            background_rows::set_output(connection, &session.id, id, output, *truncated)?;
        }
        for (tool_use_id, input, truncated) in &outbox.tool_inputs {
            tool_detail_rows::set_input(connection, &session.id, tool_use_id, input, *truncated)?;
        }
        for (tool_use_id, output, truncated) in &outbox.tool_outputs {
            tool_detail_rows::set_output(connection, &session.id, tool_use_id, output, *truncated)?;
        }
        if !outbox.ticket_worktrees.is_empty() {
            session_ticket_worktrees::insert_all(
                connection,
                &session.id,
                &outbox.ticket_worktrees,
            )?;
        }
        if !outbox.touched_files.is_empty() {
            session_files::upsert_all(connection, &session.id, &outbox.touched_files)?;
        }
        if let Some(dir) = &outbox.cli_scratchpad_dir {
            session_rows::set_cli_scratchpad(connection, &session.id, dir)?;
        }
        if !outbox.links.is_empty() {
            session_links::upsert_all(connection, &session.id, &outbox.links)?;
        }
        if !outbox.token_rows.is_empty() {
            token_usage::upsert_all(connection, &session.id, &outbox.token_rows)?;
        }
        Ok(())
    });
    if let Err(error) = saved {
        state.push_log(format!("Speichern fehlgeschlagen: {error}"));
    }
    record_runs(session, state, outbox);
}

/// Merkt die absoluten Pfade im Antworttext des Agenten (ADR 091, Nachtrag Stufe 2).
fn note_links(outbox: &mut Outbox, text: &str) {
    let seen_at = now_ms();
    for path in crate::session_listing::links::link_candidates(text) {
        outbox.links.push((path, seen_at));
    }
}

/// Trägt die Schätzung in neu gestartete Einträge ein — im Zustand und in den Kopien der `Outbox`.
/// Ein Fehler bricht das Speichern der übrigen Änderungen nicht ab.
fn estimate_run_starts(session: &Session, state: &mut SessionState, outbox: &mut Outbox) {
    // Eine Session ohne Vorhaben (Sprint-Master) hat kein Gedächtnis.
    let Some(project_id) = session.project_id.as_deref() else {
        return;
    };
    if outbox.run_starts.is_empty() {
        return;
    }
    let estimated = session.database.with(|connection| {
        let mut found: Vec<(String, f64)> = Vec::new();
        for id in &outbox.run_starts {
            let Some(item) = state
                .background
                .iter()
                .find(|item: &&BackgroundItem| item.id == *id)
            else {
                continue;
            };
            if let Some(expected_ms) = runs::estimate(connection, project_id, &item.title)? {
                found.push((id.clone(), expected_ms));
            }
        }
        Ok(found)
    });
    let found = match estimated {
        Ok(found) => found,
        Err(error) => {
            state.push_log(format!("Schätzung fehlgeschlagen: {error}"));
            return;
        }
    };
    for (id, expected_ms) in found {
        for item in state
            .background
            .iter_mut()
            .chain(outbox.background.iter_mut())
        {
            if item.id == id {
                item.expected_ms = Some(expected_ms);
            }
        }
    }
}

/// Merkt die erfolgreichen Läufe dieser Änderung; ein Fehler bleibt im Protokoll der Session.
fn record_runs(session: &Session, state: &mut SessionState, outbox: &Outbox) {
    let Some(project_id) = session.project_id.as_deref() else {
        return;
    };
    if outbox.run_records.is_empty() {
        return;
    }
    let recorded = session.database.with(|connection| {
        for (command, duration_ms, finished_at) in &outbox.run_records {
            runs::record(connection, project_id, command, *duration_ms, *finished_at)?;
        }
        Ok(())
    });
    if let Err(error) = recorded {
        state.push_log(format!("Lauf nicht gemerkt: {error}"));
    }
}

/// Hängt einen Schritt an; Text- und Werkzeugschritte teilen sich `MAX_SUBAGENT_STEPS`, die ältesten fallen weg.
fn push_step(steps: &mut Vec<SubagentStep>, step: SubagentStep) {
    steps.push(step);
    if steps.len() > MAX_SUBAGENT_STEPS {
        steps.remove(0);
    }
}

/// Kürzt einen Zwischentext an einer Zeichengrenze auf `MAX_STEP_TEXT_CHARS` und hängt „…“ an.
fn clip_step_text(text: &str) -> String {
    match text.char_indices().nth(MAX_STEP_TEXT_CHARS) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn summarize(session: &Session, state: &SessionState) -> SessionSummary {
    let awaiting_subagent = state.is_awaiting_subagent();
    SessionSummary {
        id: session.id.clone(),
        name: state.name.clone(),
        status: if awaiting_subagent {
            SessionStatus::Running
        } else {
            state.status
        },
        compact_phase: state.compact_phase,
        endpoint: state.endpoint.clone(),
        awaiting_subagent,
        model: state.model,
        codex_model: state.codex_model.clone(),
        effort: state.effort,
        mode: state.mode,
        chrome: state.chrome,
        created_at: state.created_at,
        running_ms: state.running_ms,
        running_since: state.running_since,
        context_used: state.context_used,
        context_window: state.context_window,
        prompt_cache: state.prompt_cache.clone(),
        fallback_model: state.fallback_model.clone(),
        fallback_model_id: state
            .fallback_model
            .as_deref()
            .and_then(ModelId::from_cli_id),
        repository_count: u32::try_from(session.repositories().len()).unwrap_or(u32::MAX),
        project_id: session.project_id.clone(),
        sprint_id: session.sprint_id.clone(),
        number: session.number,
        mcp_problems: state.mcp_problem_count(),
        last_activity_at: state.last_activity_at,
        unread: state.last_activity_at > state.seen_at,
        handoff_lines: state.handoff_lines.clone(),
        awaited_script: state.awaited_script(),
        pause_reason: state.pause_reason.clone(),
        running_command: state.running_command(),
        thinking_since: state.thinking_since,
        activity: state.activity(),
        station_of: state.station_of.clone(),
        inquiry_of: state.inquiry_of.clone(),
        question_relay: state.open_relay().cloned(),
    }
}

pub(crate) fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed: Duration| elapsed.as_secs_f64() * 1000.0)
}

/// Der gemeinsame Weg einer Eingabe, die eine Antwort auslöst, ob vom Nutzer oder von einer Session:
/// startet den Agenten bei Bedarf, trägt die Nachricht ein und schickt sie ab. `true`, wenn die
/// Session damit ihren ersten Namen bekommt (der Aufrufer startet dann `start_auto_title`).
fn start_turn(
    app: &AppHandle,
    session: &Arc<Session>,
    state: &mut SessionState,
    outbox: &mut Outbox,
    input: TurnInput,
    text: &str,
    origin: TurnOrigin<'_>,
) -> Result<bool, CommandError> {
    // Erst hier, nach dem Zweig für Rückfragen in `send`: eine offene Rückfrage lässt sich auch dann
    // beantworten, wenn der Endpunkt gerade nicht erreichbar ist.
    let (provider, backend) = input.backend.map_err(CommandError::Endpoint)?;
    // Ohne Prozess (wiederhergestellte oder neue Session) startet der Agent hier, mit dem
    // bisherigen Verlauf. Ein angehängtes Repository, ein Wechsel der Betriebsart oder
    // ein umgelegter Browser-Zugriff startet ihn nur neu, wenn er ruht — ein arbeitender
    // Agent wird nie unterbrochen.
    let has_new_repository = session.repositories().len() != state.process_repository_count;
    let has_new_backend = state.process_backend != backend || state.process_provider != provider;
    let has_new_chrome = state.chrome != state.process_chrome;
    // Eine geänderte Sperre (Committen, Pushen) gilt nur für einen neuen Prozess (ADR 092).
    let now_rules: Behavior = rules::rules_of(session).effective.value;
    let has_new_lock = state
        .process_behavior
        .is_some_and(|started: Behavior| behavior::locks_differ(&started, &now_rules));
    let restarts = rules::needs_restart(
        state.process.is_none(),
        state.effort != state.process_effort,
        has_new_repository
            || has_new_backend
            || has_new_chrome
            || state.stale_rules
            || has_new_lock,
        state.is_resting(),
    );
    if restarts {
        start_process(app, session, state, outbox, &provider, backend.as_ref())?;
    }
    // Der Hinweis sagt, was sich seit dem Start geändert hat. Er geht nur an den Agenten, der Chat zeigt
    // die Nachricht des Absenders. Der Compact trägt keinen und lässt ihn für die nächste Nachricht offen.
    let is_compact = matches!(origin, TurnOrigin::Compact);
    let hint: Option<String> = rules::turn_hint(
        restarts,
        is_compact,
        rules::pending_hint(session, &now_rules),
    );
    // Der Chat zeigt die Nachricht so, wie sie an den Agenten geht.
    let sent_text: &str = match &input.carried {
        Some(with_tldr) if state.status == SessionStatus::New && state.carries_project_tldr => {
            with_tldr
        }
        _ => text,
    };
    let plan_turn: PlanTurn = match origin {
        TurnOrigin::User { planning, .. } => planning,
        TurnOrigin::Queued { planning, .. } => planning,
        TurnOrigin::Session { .. } => PlanTurn::No,
        // Ein Wächter bleibt, wie er ist.
        TurnOrigin::Compact => PlanTurn::Reminder,
    };
    let mut by_hand = false;
    let (titled, line) = match origin {
        TurnOrigin::User {
            attachment_ids,
            comments,
            folders,
            skill,
            report_update,
            device,
            planning,
            station_subject,
        } => {
            // Unter der Session-Sperre zulässig: verschiebt nur lokale Dateien, schreibt nicht in die Pipe.
            let sent_attachments =
                attachments::take_for_workspace(app, attachment_ids, &session.workspace)?;
            let mut comments = comments.to_vec();
            let mut agent_attachments = sent_attachments.clone();
            agent_attachments.extend(attach_comment_images(
                session,
                &sent_attachments,
                &mut comments,
            )?);
            let for_agent: Cow<str> = if planning == PlanTurn::Start {
                Cow::Owned(plan_prompt(sent_text))
            } else {
                station_agent_text(session, sent_text, station_subject, provider.clone())?
            };
            let agent_text = behavior::with_hint(
                with_overlap_hint(
                    review::agent_text(&for_agent, &comments, folders),
                    state,
                    input.overlap.as_ref(),
                ),
                hint.as_deref(),
            );
            let line = message_line(&agent_text, &agent_attachments)?;
            let titled = state.begin_turn(outbox, session, text, &agent_text);
            by_hand =
                state.push_user_turn(outbox, sent_text, sent_attachments, skill, comments, device);
            if let Some(found) = report_update {
                state.last_report = Some(found.stripped.clone());
                state.push_entry(outbox, |seq: u32| ChatEntry::Notice {
                    seq,
                    notice: Notice::ReportUpdated {
                        at: found.at,
                        summary: found.summary.clone(),
                    },
                    at: None,
                });
            }
            (titled, line)
        }
        TurnOrigin::Session {
            sender,
            reference,
            chat_subject,
        } => {
            // Ohne die Werkzeuge einer Claude-Session geht der ganze Text wie bisher.
            let readable = readable(reference, provider.clone());
            let agent_text = behavior::with_hint(
                with_overlap_hint(
                    session_tools::agent_message(session, sender, sent_text, readable)?,
                    state,
                    input.overlap.as_ref(),
                ),
                hint.as_deref(),
            );
            let line = user_message(&agent_text);
            let titled = state.begin_turn(outbox, session, text, &agent_text);
            // Bei „Gemeldet“ steht der Betreff schon im Text.
            let subject = session_entry_subject(reference, chat_subject);
            state.push_session_message(outbox, sent_text, sender, subject);
            (titled, line)
        }
        TurnOrigin::Compact => (false, user_message(text)),
        TurnOrigin::Queued {
            seq,
            folders,
            planning,
        } => {
            let released = release_queued_with_hint(
                session,
                state,
                outbox,
                seq,
                folders,
                input.overlap.as_ref(),
                planning,
                hint.as_deref(),
            )?;
            by_hand = released.by_hand;
            (released.titled, released.line)
        }
    };
    state.last_overlap_key = input
        .overlap
        .as_ref()
        .map(|found: &SessionOverlap| found.key.clone());
    state.pause_reason = None;
    match plan_turn {
        PlanTurn::No => state.plan_guard = None,
        PlanTurn::Start => state.plan_guard = Some(PlanGuard::new(text)),
        PlanTurn::Reminder => {}
    }
    // Der Merker gehört zum Zug: Scheitert das Schreiben, setzt der nächste Zug ihn zurück.
    state.enter_running(outbox, is_compact, by_hand);
    outbox.write(state, line)?;
    if let Some(hint) = &hint {
        rules::record_hint(session, hint, &now_rules);
    }
    Ok(titled)
}

/// Was `release_queued` für `start_turn` liefert.
struct QueuedTurn {
    titled: bool,
    by_hand: bool,
    line: String,
}

/// Der Zug einer eingereihten eigenen Nachricht (Taiga-Story 190), ohne Prozess und Pipe: Text, Anhänge,
/// Kommentare und Skill kommen aus dem Eintrag `seq`, ein zweiter Eintrag entsteht nicht, und der Eintrag
/// verliert `queued`. Ein Eintrag, der nicht mehr wartet, ist ein Fehler.
#[cfg(test)]
fn release_queued(
    session: &Session,
    state: &mut SessionState,
    outbox: &mut Outbox,
    seq: u32,
    folders: &[Option<PathBuf>],
    overlap: Option<&SessionOverlap>,
) -> Result<QueuedTurn, CommandError> {
    release_queued_as(session, state, outbox, seq, folders, overlap, PlanTurn::No)
}

/// Wie `release_queued`; mit `PlanTurn::Start` geht der Text in `plan_prompt` an den Agenten, der Chat
/// zeigt ihn wie eingereiht (der erste Zug eines Sprint-Masters, ADR 084).
#[cfg(test)]
fn release_queued_as(
    session: &Session,
    state: &mut SessionState,
    outbox: &mut Outbox,
    seq: u32,
    folders: &[Option<PathBuf>],
    overlap: Option<&SessionOverlap>,
    planning: PlanTurn,
) -> Result<QueuedTurn, CommandError> {
    release_queued_with_hint(
        session, state, outbox, seq, folders, overlap, planning, None,
    )
}

/// Wie `release_queued_as`; `hint` ist der Hinweis auf geänderte Regeln, der der Nachricht vorangeht
/// (ADR 092).
#[allow(clippy::too_many_arguments)]
fn release_queued_with_hint(
    session: &Session,
    state: &mut SessionState,
    outbox: &mut Outbox,
    seq: u32,
    folders: &[Option<PathBuf>],
    overlap: Option<&SessionOverlap>,
    planning: PlanTurn,
    hint: Option<&str>,
) -> Result<QueuedTurn, CommandError> {
    let Some(ChatEntry::User {
        text,
        attachments: sent_attachments,
        mut comments,
        queued: true,
        ..
    }) = state.entries.get(seq as usize).cloned()
    else {
        return Err(CommandError::Internal(QUEUED_ENTRY_GONE.to_owned()));
    };
    let mut agent_attachments = sent_attachments.clone();
    agent_attachments.extend(attach_comment_images(
        session,
        &sent_attachments,
        &mut comments,
    )?);
    let for_agent: Cow<str> = if planning == PlanTurn::Start {
        Cow::Owned(plan_prompt(&text))
    } else {
        Cow::Borrowed(&text)
    };
    let agent_text = behavior::with_hint(
        with_overlap_hint(
            review::agent_text(&for_agent, &comments, folders),
            state,
            overlap,
        ),
        hint,
    );
    let line = message_line(&agent_text, &agent_attachments)?;
    let titled = state.begin_turn(outbox, session, &text, &agent_text);
    state.set_queued(outbox, seq, false);
    Ok(QueuedTurn {
        titled,
        by_hand: text.trim() == compact::COMPACT_TEXT,
        line,
    })
}

/// Die Bilder der Review-Kommentare: Ein Kommentar auf einem Anhang dieser Nachricht zeigt danach auf
/// dessen Pfad im Workspace; ein Bild einer älteren Nachricht geht noch einmal als Anhang an den Agenten.
/// Liefert diese zusätzlichen Anhänge. Wiederholbar: Die Freigabe einer eingereihten Nachricht rechnet
/// sie aus dem Eintrag nach (Taiga-Story 190).
fn attach_comment_images(
    session: &Session,
    sent_attachments: &[Attachment],
    comments: &mut [ReviewComment],
) -> Result<Vec<Attachment>, CommandError> {
    let mut extra_attachments: Vec<Attachment> = Vec::new();
    for comment in comments {
        let CommentTarget::Image {
            attachment_id,
            path,
            ..
        } = &mut comment.target
        else {
            continue;
        };
        if let Some(attachment) = sent_attachments
            .iter()
            .find(|attachment: &&Attachment| attachment.id == *attachment_id)
        {
            *path = attachment.path.clone();
            continue;
        }
        let attachment = attachments::reattach(Path::new(path), &session.workspace)?;
        *path = attachment.path.clone();
        if !sent_attachments
            .iter()
            .chain(extra_attachments.iter())
            .any(|existing: &Attachment| existing.path == attachment.path)
        {
            extra_attachments.push(attachment);
        }
    }
    Ok(extra_attachments)
}

/// Wohin eine Eingabe in `send_turn` unter der Session-Sperre geht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputRoute {
    /// Eine Rückfrage ist offen: Der Text beantwortet die älteste.
    Answer,
    /// Eine eigene Nachricht wartet auf einen Platz (Taiga-Story 190).
    Queue,
    Start,
}

/// Die Entscheidung von `send_turn` unter der Session-Sperre, danach erst die Datenbank. `claimed` gibt
/// nur `chat_send` mit (der Anspruch am Tor); die übrigen Wege reihen nie ein. Die offene Rückfrage geht
/// vor: Eine Antwort wartet nie.
fn route_input(
    session: &Session,
    state: &SessionState,
    claimed: Option<bool>,
) -> Result<InputRoute, CommandError> {
    if !state.pending.is_empty() {
        return Ok(InputRoute::Answer);
    }
    let Some(claimed) = claimed else {
        return Ok(InputRoute::Start);
    };
    // Im Compact mit Vorbereitung wartet jede neue Nachricht, bis er fertig ist (ADR 070, Nachtrag).
    if state.compact_locked() {
        return Ok(InputRoute::Queue);
    }
    let has_waiting = session
        .database
        .with(|connection| session_inbox::oldest_from_user(connection, &session.id))?
        .is_some();
    Ok(
        if queues_user_message(state.status, state.holds_slot(), claimed, has_waiting) {
            InputRoute::Queue
        } else {
            InputRoute::Start
        },
    )
}

/// Wartet eine eigene Nachricht auf einen Platz (Taiga-Story 190): Die Session ist nicht neu, belegt
/// keinen Platz, und keiner ist frei (`claimed` gescheitert) oder eigene Nachrichten warten schon vor
/// ihr, die sie nicht überholt. Offene Rückfragen beantwortet `send_turn` vorher.
pub(super) fn queues_user_message(
    status: SessionStatus,
    holds_slot: bool,
    claimed: bool,
    has_waiting: bool,
) -> bool {
    status != SessionStatus::New && !holds_slot && (!claimed || has_waiting)
}

/// Reiht eine eigene Nachricht ein (Taiga-Story 190), unter der Session-Sperre: Die Anhänge wandern
/// sofort in den Workspace (den Zwischenordner leert jeder App-Start), der Eintrag steht genau einmal im
/// Chat und trägt `queued`, und eine Zeile im Posteingang verweist auf ihn. Erst die Zeile, dann der
/// Eintrag: Scheitert die Datenbank, steht keine Nachricht im Chat, die nie hinausginge.
#[allow(clippy::too_many_arguments)]
fn queue_user_turn(
    staging: &Path,
    session: &Session,
    state: &mut SessionState,
    outbox: &mut Outbox,
    text: &str,
    attachment_ids: &[String],
    comments: &[ReviewComment],
    skill: Option<SkillRef>,
    report_update: Option<&ReportUpdate>,
    device: Option<&str>,
) -> Result<(), CommandError> {
    let sent_attachments = attachments::take_from(staging, attachment_ids, &session.workspace)?;
    let mut comments = comments.to_vec();
    attach_comment_images(session, &sent_attachments, &mut comments)?;
    let seq = u32::try_from(state.entries.len()).unwrap_or(u32::MAX);
    session.database.with(|connection| {
        session_inbox::insert_user(connection, &session.id, text, seq, now_ms())
    })?;
    state.push_queued_user(outbox, text, sent_attachments, skill, comments, device);
    if let Some(found) = report_update {
        state.last_report = Some(found.stripped.clone());
        state.push_entry(outbox, |seq: u32| ChatEntry::Notice {
            seq,
            notice: Notice::ReportUpdated {
                at: found.at,
                summary: found.summary.clone(),
            },
            at: None,
        });
    }
    Ok(())
}

/// Der Satz geht nur an den Agenten, nicht in den Chat, und nur bei neuer Lage.
fn with_overlap_hint(
    mut agent_text: String,
    state: &SessionState,
    overlap: Option<&SessionOverlap>,
) -> String {
    if let Some(found) = overlap.filter(|found: &&SessionOverlap| {
        state.last_overlap_key.as_deref() != Some(found.key.as_str())
    }) {
        agent_text.push_str("\n\n");
        agent_text.push_str(&overlaps::overlap_hint(found));
    }
    agent_text
}

/// Startet den Agenten neu und ersetzt einen noch laufenden Prozess. Kennt das zu startende Programm
/// die Session schon (`resumes`), setzt der Start sie mit ihrem Verlauf fort (`--resume`), sonst
/// legt er sie unter der Session-ID an (`--session-id`). Die Claude-Kommandozeile und der eigene
/// Agent führen getrennte Transkripte (ADR 017): nach einem Wechsel der Betriebsart beginnt der
/// Verlauf neu, und der Chat sagt das.
///
/// Vorher prüft `worktrees::ensure` die Arbeitsordner: fehlende App-Worktrees entstehen neu, ein
/// Repository ohne Haupt-Checkout bleibt draußen und bekommt einen Fehler-Eintrag im Chat. Ordner
/// ohne Git gehen wie Haupt-Checkouts per `--add-dir` an den Agenten.
fn start_process(
    app: &AppHandle,
    session: &Arc<Session>,
    state: &mut SessionState,
    outbox: &mut Outbox,
    provider: &Provider,
    backend: Option<&LocalBackend>,
) -> Result<(), CommandError> {
    let codex_exe: Option<PathBuf> = if *provider == Provider::Codex {
        Some(find_codex().ok_or(CommandError::CodexNotFound)?)
    } else {
        None
    };
    let (exe, leading_args, is_claude, transcript) = if codex_exe.is_some() {
        (
            codex::program()?,
            codex::leading_args(),
            false,
            Some(codex::has_thread(&session.id)),
        )
    } else if backend.is_some() {
        let has_transcript = crate::standalone::transcript_path(&session.id)
            .is_some_and(|path: PathBuf| path.exists());
        (
            standalone::program()?,
            standalone::leading_args(),
            false,
            Some(has_transcript),
        )
    } else {
        let exe = find_claude().ok_or(CommandError::ClaudeNotFound)?;
        let transcript = locate::transcript_in_project(&session.id, &session.workspace);
        (exe, Vec::new(), true, transcript)
    };
    let StartChoice {
        resume,
        history_lost,
    } = start_choice(is_claude, state.has_agent_history, transcript);
    if history_lost {
        state.push_entry(outbox, |seq: u32| ChatEntry::Error {
            seq,
            title: "Verlauf nicht übernommen".to_owned(),
            text: "Diese Session lief bisher auf einem anderen Anbieter. Der Agent kennt den 
                   bisherigen Verlauf nicht — schreib ihm kurz, worum es geht."
                .to_owned(),
            at: None,
        });
    }
    let repositories = session.repositories();
    // Ein inneres Repository, das seit dem letzten Start dazukam, wird so erkannt.
    state.ticket_roots = worktrees::ticket_roots(&repositories);
    let mut add_dirs: Vec<PathBuf> = Vec::with_capacity(repositories.len());
    for check in worktrees::ensure(&session.workspace, &repositories) {
        match check {
            WorktreeCheck::Ready(path) => add_dirs.push(path),
            WorktreeCheck::Missing { name, reason } => {
                state.push_entry(outbox, |seq: u32| ChatEntry::Error {
                    seq,
                    title: "Repository nicht gefunden".to_owned(),
                    text: format!(
                        "{name}: {reason} Der Agent arbeitet ohne dieses Repository weiter."
                    ),
                    at: None,
                });
            }
        }
    }
    if let Some(previous) = state.process.take() {
        retire_process(previous);
        state.interrupt_background(outbox);
    }
    state.forget_mcp(outbox);
    let scratchpad_dir = use_scratchpad(session, state, outbox);
    let artifacts_dir = use_artifacts(session, state);
    let session_tools = has_session_tools(provider);
    let project_worktrees = worktree_agents::project_worktree_dirs(session, &repositories);
    // Die Regeln dieses Starts: Teil „Verhalten“ im Systemprompt und die Sperren (ADR 092).
    let start_rules = rules::prepare_start(session);
    let verwalter_mcp = app.try_state::<Arc<McpAccess>>().and_then(|access| {
        if *provider == Provider::Codex {
            access.config_for_codex(&session.id)
        } else {
            access.config_for(&session.id, ProcessKind::Main, session_tools)
        }
    });
    state.generation += 1;
    let generation = state.generation;
    let callback_app = app.clone();
    let callback_session = Arc::clone(session);
    let options = SpawnOptions {
        exe,
        leading_args,
        cwd: session.workspace.clone(),
        session_id: session.id.clone(),
        resume,
        model: state.model,
        codex_model: state.codex_model.clone(),
        effort: state.effort,
        mode: state.mode,
        add_dirs,
        allowed_rules: behavior::with_denials(
            process_rules(
                session,
                rules_of(&repositories, &project_worktrees, &state.read_only_dirs),
            ),
            &start_rules.effective.value,
        ),
        rules_file: rules_file(app, &session.id, "main"),
        local: backend.cloned(),
        scratchpad: scratchpad_dir,
        artifacts: artifacts_dir,
        artifact_folders: app
            .try_state::<SessionRegistry>()
            .map(|registry| registry.artifact_folders())
            .unwrap_or_default(),
        chrome: state.chrome,
        codex_exe,
        verwalter_mcp,
        agent_prompt: state.agent_prompt.clone(),
    };
    let parts = prompt_parts(&options);
    let process = spawn(options, move |output: ProcessOutput| {
        handle_output(&callback_app, &callback_session, generation, output);
    })?;
    rules::record_start(session, parts, &start_rules.effective.value);
    state.process_behavior = Some(start_rules.effective.value);
    state.process = Some(Arc::new(process));
    state.process_effort = state.effort;
    state.process_chrome = state.chrome;
    // Im Claude-Betrieb bleibt der gespeicherte Wert stehen, bis die erste Antwort ihn bestätigt;
    // nur der Wechsel aus dem lokalen Betrieb setzt ihn zurück.
    if let Some(local) = backend {
        state.context_window = local.context_window;
        outbox.summary_dirty = true;
    } else if state.process_backend.is_some() {
        state.context_window = state.model.initial_context_window();
        outbox.summary_dirty = true;
    }
    state.process_backend = backend.cloned();
    state.process_provider = provider.clone();
    state.process_repository_count = repositories.len();
    state.stale_rules = false;
    state.translator = Translator::default();
    // Die erste Zeile des neuen Prozesses setzt den Anker neu, auch bei gleicher `message.id`.
    state.cache_message_id = None;
    // Ein neuer Prozess läuft mit dem Modell der Session und zählt seine Kosten von null an.
    if state.fallback_model.take().is_some() {
        outbox.summary_dirty = true;
    }
    if state.pause_reason.take().is_some() {
        outbox.summary_dirty = true;
    }
    state.last_total_cost = 0.0;
    Ok(())
}

/// Die Regeln einer Session aus ihren Repositories und den Worktrees ihres Vorhabens (`worktrees::session_rules`,
/// ADR 093) und den Ordnern, die sie nur lesen darf (S2, ADR 084).
fn rules_of(
    repositories: &[SessionRepository],
    project: &worktrees::ProjectWorktreeDirs,
    read_only_dirs: &[PathBuf],
) -> Vec<String> {
    let mut rules = worktrees::session_rules(repositories, project);
    rules.extend(worktrees::read_only_rules(read_only_dirs));
    rules
}

/// `rules_of` ohne Worktrees des Vorhabens, wie beim Sprint-Master.
#[cfg(test)]
fn allowed_rules(repositories: &[SessionRepository], read_only_dirs: &[PathBuf]) -> Vec<String> {
    rules_of(
        repositories,
        &worktrees::ProjectWorktreeDirs::default(),
        read_only_dirs,
    )
}

/// Die Regeln eines Starts (`allow` und `deny` der Regeldatei, bei Codex `--allowedTools`), gleich für Hauptprozess
/// und Nebenfrage (ADR 044): die Regeln, die Verbote im laufenden Sprint und für jede Session
/// `WORKTREE_DENIED_TOOLS` (ADR 093).
fn process_rules(session: &Session, rules: Vec<String>) -> Vec<String> {
    let mut rules = with_sprint_denials(session, rules);
    rules.extend(worktrees::deny_rules(&worktrees::WORKTREE_DENIED_TOOLS));
    rules
}

/// Dazu die Verbote einer Session in einem Vorhaben eines laufenden Sprints: `git push` und `gh pr merge`
/// (S4, ADR 084). Gilt ab dem nächsten Start des Agenten; ein laufender behält seine Argumente.
fn with_sprint_denials(session: &Session, mut rules: Vec<String>) -> Vec<String> {
    let in_sprint = session.project_id().is_some_and(|project_id: &str| {
        session
            .database
            .with(|connection| sprint_rows::project_in_running_sprint(connection, project_id))
            .unwrap_or(false)
    });
    if in_sprint {
        rules.extend(worktrees::deny_rules(&worktrees::SPRINT_DENIED_TOOLS));
    }
    rules
}

/// Wie ein Start die Session übernimmt (`start_choice`).
#[derive(Debug, PartialEq, Eq)]
struct StartChoice {
    /// `--resume` statt `--session-id`.
    resume: bool,
    /// Die Session hat Verlauf, der Agent übernimmt ihn nicht: Hinweis „Verlauf nicht übernommen“.
    history_lost: bool,
}

/// Ob der Start die Session fortsetzt (`--resume`) statt sie anzulegen (`--session-id`), ADR 074.
/// `transcript`: ob das Programm ein Transkript der Session findet, `None`, wenn das nicht lesbar
/// ist (dann gilt `has_agent_history`). Im Claude-Betrieb (`is_claude`) entscheidet allein das
/// Transkript im Ordner des Arbeitsverzeichnisses, denn dort lehnt die Kommandozeile `--session-id`
/// ab, auch wenn `system/init` nie ankam. Codex und der eigene Agent setzen nur fort, was sie selbst
/// begonnen haben (`has_agent_history` und Transkript).
fn start_choice(is_claude: bool, has_agent_history: bool, transcript: Option<bool>) -> StartChoice {
    let resume = match transcript {
        None => has_agent_history,
        Some(found) if is_claude => found,
        Some(found) => has_agent_history && found,
    };
    StartChoice {
        resume,
        history_lost: has_agent_history && !resume,
    }
}

/// Die Regeldatei von Claude für einen Prozess der Session, `kind` ist `main` oder `side`: unter
/// `<Datenordner>/regeln`, außerhalb jedes Arbeitsordners (ADR 093, Nachtrag Taiga 496).
pub(super) fn rules_file(app: &AppHandle, session_id: &str, kind: &str) -> PathBuf {
    // ponytail: ohne Benutzerordner (dann gäbe es auch keinen Arbeitsordner) der Temp-Ordner statt eines Fehlers.
    data_dir(app)
        .unwrap_or_else(|_| std::env::temp_dir().join("verwalter"))
        .join("regeln")
        .join(format!("{session_id}-{kind}.json"))
}

/// Legt den Scratchpad-Ordner der Session an und merkt ihn sich; ein Ordner, den eine ältere
/// Version aus `system/init` übernommen hat, wird dabei ersetzt. Scheitert das Anlegen, startet
/// der Agent ohne Vorgabe.
fn use_scratchpad(
    session: &Session,
    state: &mut SessionState,
    outbox: &mut Outbox,
) -> Option<PathBuf> {
    let dir = match scratchpad::prepare(&session.workspace, &session.id) {
        Ok(dir) => dir,
        Err(error) => {
            // Nicht `session.log_line`: die Sperre auf `state` hält der Aufrufer schon.
            state.push_log(format!("Scratchpad nicht angelegt: {error}"));
            return None;
        }
    };
    let path = dir.to_string_lossy().into_owned();
    if state.scratchpad_dir.as_deref() != Some(path.as_str()) {
        state.scratchpad_dir = Some(path.clone());
        outbox.summary_dirty = true;
        outbox.scratchpad_dir = Some(path);
    }
    Some(dir)
}

/// Legt den Ordner `.artefakte` des Vorhabens an und merkt ihn sich. Scheitert das Anlegen, startet
/// der Agent ohne Vorgabe.
fn use_artifacts(session: &Session, state: &mut SessionState) -> Option<PathBuf> {
    match crate::artifacts::prepare(&session.workspace) {
        Ok(dir) => {
            state.artifacts_dir = Some(dir.clone());
            Some(dir)
        }
        Err(error) => {
            state.push_log(format!("Artefakt-Ordner nicht angelegt: {error}"));
            None
        }
    }
}

/// Beendet den Prozess einer ruhenden Session; die nächste Nachricht startet ihn mit `--resume` neu.
fn retire_idle_process(state: &mut SessionState, outbox: &mut Outbox) {
    // Erhöht vor dem Beenden: das folgende `Exited` gilt dann als Ausgabe eines ersetzten
    // Prozesses, nicht als Absturz.
    state.generation += 1;
    outbox.retire(state);
    state.process = None;
    state.continues_by_itself = false;
    state.forget_mcp(outbox);
    state.interrupt_background(outbox);
    // Ein losgelöstes Skript kann noch einen Kasten offen haben; danach darf nichts mehr zugestellt werden.
    state.abandon_pending(outbox, "Nicht beantwortet");
    state.idle_since = None;
}

/// Ohne Standardeingabe beendet sich ein ruhender Agent selbst; nach der Frist fängt SIGTERM, nach
/// `TERM_GRACE` SIGKILL einen ab, der hängt. Beides trifft die ganze Prozessgruppe, auch wenn der
/// Agent sich selbst beendet hat: Seine Kinder (MCP-Server, Shells, Builds) können noch leben
/// (ADR 074).
fn retire_process(process: Arc<ClaudeProcess>) {
    retire_process_after(process, KILL_GRACE);
}

/// `retire_process` mit wählbarer Frist, für die Tests.
fn retire_process_after(process: Arc<ClaudeProcess>, grace: Duration) {
    process.close_stdin();
    let killer = Arc::clone(&process);
    let spawned = thread::Builder::new()
        .name("claude-retire".to_owned())
        .spawn(move || {
            thread::sleep(grace);
            killer.terminate(TERM_GRACE);
        });
    if spawned.is_err() {
        process.kill();
    }
}

/// Räumt die Worktrees erst auf, wenn der Agent sicher beendet ist (`retire_process`): Windows
/// verweigert das Löschen von Dateien, die ein laufender Prozess offen hält. Startet der Thread
/// nicht, bleiben die Worktrees liegen — für den Nutzer kein Fehler.
fn schedule_worktree_cleanup(workspace: PathBuf, repositories: Vec<SessionRepository>) {
    let _ = thread::Builder::new()
        .name("worktree-cleanup".to_owned())
        .spawn(move || {
            thread::sleep(KILL_GRACE + TERM_GRACE + CLEANUP_MARGIN);
            worktrees::remove_clean(&workspace, &repositories);
        });
}

fn handle_output(app: &AppHandle, session: &Arc<Session>, generation: u32, output: ProcessOutput) {
    // Die Ausgabeverarbeitung schreibt nie in den Prozess — es gibt keinen Fehler zu melden.
    let _ = update(
        app,
        session,
        |state: &mut SessionState, outbox: &mut Outbox| {
            if state.generation != generation {
                state.push_log(describe_stale(output));
                return Ok(());
            }
            match output {
                ProcessOutput::Stderr(line) => state.push_log(line),
                ProcessOutput::Line(line) => {
                    for event in state.translator.handle_line(&line) {
                        let event = worktree_agents::allow_write_now(session, state, event);
                        state.apply_event(outbox, event);
                    }
                }
                ProcessOutput::Exited(exit_code) => state.process_exited(outbox, exit_code),
            }
            Ok(())
        },
    );
}

fn describe_stale(output: ProcessOutput) -> String {
    match output {
        ProcessOutput::Line(line) | ProcessOutput::Stderr(line) => line,
        ProcessOutput::Exited(code) => format!("Ersetzter Agent-Prozess beendet ({code:?})"),
    }
}

/// Lehnt offene Rückfragen ab und unterbricht die laufende Antwort.
fn interrupt_agent(
    state: &mut SessionState,
    outbox: &mut Outbox,
    deny_message: &str,
    answer_label: &str,
) -> Result<(), CommandError> {
    for (request_id, request) in std::mem::take(&mut state.pending) {
        // Ein Session-Werkzeug wartet nicht auf eine Zeile, sondern auf seinen Kanal, der hier wegfällt.
        if request.tool.is_none() {
            outbox.write(state, deny(&request_id, deny_message))?;
        }
        state.set_question_answer(outbox, request.seq, answer_label.to_owned(), None);
    }
    if state.status == SessionStatus::Waiting {
        state.set_status(outbox, SessionStatus::Running);
    }
    state.send_control(outbox, json!({ "subtype": "interrupt" }))
}

/// Freier Text im Eingabefeld beantwortet die älteste offene Anfrage.
fn answer_oldest_with_text(
    state: &mut SessionState,
    outbox: &mut Outbox,
    text: &str,
    device: Option<&str>,
) -> Result<(), CommandError> {
    // Ein Vorschlag eines Agententyps kennt keine Ablehnung über `apply_answer` (ADR 063).
    if session_tools::reject_proposal_with_text(state, outbox, 0, text, device) {
        return Ok(());
    }
    let Some((request_id, request)) = state.pending.first() else {
        return Ok(());
    };
    let answer = match request.question_kind {
        QuestionKind::AskUser => QuestionAnswer::Options {
            answers: vec![text.to_owned(); request.questions.len()],
        },
        QuestionKind::Permission | QuestionKind::SessionTool => QuestionAnswer::Deny {
            message: text.to_owned(),
        },
    };
    let request_id = request_id.clone();
    apply_answer(state, outbox, &request_id, &answer, device)
}

fn apply_answer(
    state: &mut SessionState,
    outbox: &mut Outbox,
    request_id: &str,
    answer: &QuestionAnswer,
    device: Option<&str>,
) -> Result<(), CommandError> {
    let Some(position) = state
        .pending
        .iter()
        .position(|(pending_id, _)| pending_id == request_id)
    else {
        return Err(CommandError::Internal("Rückfrage nicht offen".to_owned()));
    };
    if state.pending[position].1.tool.is_some() {
        return session_tools::apply_tool_answer(state, outbox, position, answer, device);
    }
    let (line, label, seq) = {
        let (_, request) = &state.pending[position];
        let (line, label) = answer_line(request_id, request, answer)?;
        (line, label, request.seq)
    };
    outbox.write(state, line)?;
    state.pending.remove(position);
    state.set_question_answer(outbox, seq, label, device);
    state.resume_after_answer(outbox);
    Ok(())
}

/// Die Antwortzeile für den Agenten und der Text, den der Chat als Antwort anzeigt.
fn answer_line(
    request_id: &str,
    request: &PendingRequest,
    answer: &QuestionAnswer,
) -> Result<(String, String), CommandError> {
    match answer {
        QuestionAnswer::Options { answers } => {
            if request.question_kind != QuestionKind::AskUser
                || answers.len() != request.questions.len()
            {
                return Err(CommandError::Internal(
                    "Antwort passt nicht zur Rückfrage".to_owned(),
                ));
            }
            let answered: Map<String, Value> = request
                .questions
                .iter()
                .zip(answers)
                .map(|(question, choice)| {
                    (question.question.clone(), Value::String(choice.clone()))
                })
                .collect();
            let mut updated_input = request.input.clone();
            if let Value::Object(fields) = &mut updated_input {
                fields.insert("answers".to_owned(), Value::Object(answered));
            }
            Ok((
                allow(request_id, updated_input),
                answers.join(ANSWER_SEPARATOR),
            ))
        }
        QuestionAnswer::Allow => Ok((
            allow(request_id, request.input.clone()),
            "Erlaubt".to_owned(),
        )),
        QuestionAnswer::Deny { message } => {
            Ok((deny(request_id, message), format!("Abgelehnt: {message}")))
        }
        // `apply_answer` schickt Antworten auf einen Kasten vorher an `apply_tool_answer`.
        QuestionAnswer::Edit { .. } => Err(CommandError::Internal(
            "Antwort passt nicht zur Rückfrage".to_owned(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::event::tests::old_payloads;
    use crate::dashboard::model::AnswerKind;
    use crate::db::session_inbox;
    use crate::implementation::wake;

    mod master_queue;

    fn entries_without_time() -> Vec<ChatEntry> {
        old_payloads()
            .into_iter()
            .map(|json| serde_json::from_str(json).expect("alter Payload liest"))
            .collect()
    }

    fn state() -> SessionState {
        SessionState::new(
            "Test".to_owned(),
            ModelId::Sonnet,
            Effort::Medium,
            Mode::Manual,
        )
    }

    #[test]
    fn push_entry_stamps_every_kind() {
        let mut state = state();
        let mut outbox = Outbox::default();
        let before = now_ms();
        for entry in entries_without_time() {
            // Die Reihenfolge der Payloads ist die der `seq`.
            state.push_entry(&mut outbox, |_seq: u32| entry);
        }
        assert_eq!(state.entries.len(), 10);
        for entry in state.entries.iter().chain(outbox.entries.iter()) {
            let at = entry.at().expect("jede Art hat einen Zeitpunkt");
            // Die Nachrichten bringen ihr `sent_at` aus dem alten Payload mit, die acht anderen den Stempel.
            if !matches!(
                entry,
                ChatEntry::User { .. } | ChatEntry::SessionMessage { .. }
            ) {
                assert!(at >= before, "seq {}", entry.seq());
            }
        }
    }

    #[test]
    fn push_entry_keeps_a_time_the_builder_set() {
        let mut state = state();
        let mut outbox = Outbox::default();
        state.push_entry(&mut outbox, |seq: u32| ChatEntry::Error {
            seq,
            title: "t".to_owned(),
            text: "x".to_owned(),
            at: Some(5.0),
        });
        assert_eq!(state.entries[0].at(), Some(5.0));
    }

    #[test]
    fn replace_entry_keeps_the_time_of_the_old_entry() {
        let mut state = state();
        let mut outbox = Outbox::default();
        let seq = state.push_entry(&mut outbox, |seq: u32| ChatEntry::Todos {
            seq,
            items: Vec::new(),
            at: Some(5.0),
        });
        state.todos_seq = Some(seq);
        state.update_todos(&mut outbox, Vec::new());
        assert_eq!(state.entries[seq as usize].at(), Some(5.0));
        assert_eq!(outbox.entries.last().and_then(ChatEntry::at), Some(5.0));
    }

    #[test]
    fn replace_entry_does_not_invent_a_time_for_an_old_entry() {
        let mut state = state();
        let mut outbox = Outbox::default();
        state.entries.push(ChatEntry::Todos {
            seq: 0,
            items: Vec::new(),
            at: None,
        });
        state.todos_seq = Some(0);
        state.update_todos(&mut outbox, Vec::new());
        assert_eq!(state.entries[0].at(), None);
    }
    #[test]
    fn an_empty_message_without_attachments_or_comments_is_refused() {
        for text in ["", "   ", "\n\t \n"] {
            let refused = refuse_empty_message(text, &[], &[]);
            assert!(
                matches!(&refused, Err(CommandError::Implementation(message)) if message == EMPTY_MESSAGE),
                "{text:?}: {refused:?}"
            );
        }
        assert_eq!(
            EMPTY_MESSAGE,
            "Leere Nachricht: Text, Anhang oder Kommentar fehlt."
        );
        assert!(refuse_empty_message("Hallo", &[], &[]).is_ok());
        assert!(refuse_empty_message("  Hallo  ", &[], &[]).is_ok());
    }

    #[test]
    fn whitespace_only_text_with_an_attachment_or_comment_is_allowed() {
        let attachment = vec!["anhang".to_owned()];
        assert!(refuse_empty_message("", &attachment, &[]).is_ok());
        assert!(refuse_empty_message("  ", &attachment, &[]).is_ok());
        let comment = ReviewComment {
            target: crate::review::model::CommentTarget::Diff,
            repository_key: "0".to_owned(),
            repository_name: "repo".to_owned(),
            path: "a.rs".to_owned(),
            kind: crate::changes::model::DiffLineKind::Added,
            line: 1,
            code: "x".to_owned(),
            text: "Kommentar".to_owned(),
        };
        assert!(refuse_empty_message("", &[], std::slice::from_ref(&comment)).is_ok());
        assert!(refuse_empty_message(" \n", &[], &[comment]).is_ok());
    }

    fn say(state: &mut SessionState, outbox: &mut Outbox, text: &str) {
        let seq = state.push_entry(outbox, |seq: u32| ChatEntry::Text {
            seq,
            text: text.to_owned(),
            unsourced: Vec::new(),
            at: None,
        });
        state.turn_texts.push(seq);
    }

    #[test]
    fn a_completed_turn_keeps_its_time_and_the_excerpt_of_the_last_text() {
        let mut state = state();
        state.answer_kind = Some("done".to_owned());
        state.answer_line = Some("alt".to_owned());
        let mut outbox = Outbox::default();
        say(&mut state, &mut outbox, "Zwischenstand");
        say(
            &mut state,
            &mut outbox,
            "\n  Fertig und grün.  \nDetails folgen",
        );
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
        assert_eq!(state.status, SessionStatus::Completed);
        assert_eq!(state.answer_at, Some(state.last_activity_at));
        assert_eq!(state.answer_excerpt.as_deref(), Some("Fertig und grün."));
        assert_eq!(
            state.answer_kind, None,
            "die Einordnung des vorigen Zugs ist weg"
        );
        assert_eq!(state.answer_line, None);
        assert!(outbox.summary_dirty, "wird mit der Session gespeichert");
        assert_eq!(row_of_state(&state).answer_at, state.answer_at);
    }

    // ----- Anbieter je Session (ADR 083) -----

    #[test]
    fn provider_of_follows_the_session_endpoint_in_both_operating_modes() {
        use crate::settings::model::SettingsChange;
        let registry = registry_with_one_slot();
        registry.add_session_for_test("e", "p", SessionStatus::Completed);
        registry.get("e").expect("Session").lock().endpoint = Some(an_endpoint_choice());
        for (mode, plain) in [
            (OperatingMode::Claude, Provider::Claude),
            (OperatingMode::Codex, Provider::Codex),
        ] {
            settings::update(
                &registry.database,
                SettingsChange::OperatingMode { value: mode },
            )
            .expect("Betriebsart");
            let provider = |id: &str| {
                registry
                    .provider_of(&registry.get(id).expect("Session"))
                    .expect("Anbieter")
            };
            assert_eq!(provider("m"), plain, "{mode:?}");
            assert_eq!(
                provider("e"),
                Provider::Endpoint(an_endpoint_choice()),
                "{mode:?}"
            );
        }
    }

    fn stored_endpoint(registry: &SessionRegistry, name: &str, max_agents: Option<u32>) -> String {
        use crate::endpoints::model::{EndpointInput, EndpointKind};
        crate::endpoints::create(
            &registry.database,
            &EndpointInput {
                name: name.to_owned(),
                kind: EndpointKind::Vllm,
                base_url: "http://gpu:8000".to_owned(),
                key_variable: None,
                max_agents,
                models: Vec::new(),
            },
        )
        .expect("Endpunkt")
        .id
    }

    #[test]
    fn the_provider_gate_maps_each_session_to_its_provider_and_carries_every_limit() {
        use crate::settings::model::SettingsChange;
        let registry = registry_with_one_slot();
        let endpoint_id = stored_endpoint(&registry, "vLLM", Some(1));
        registry.add_session_for_test("e", "p", SessionStatus::Completed);
        registry.get("e").expect("Session").lock().endpoint = Some(EndpointChoice {
            endpoint_id: endpoint_id.clone(),
            model: "qwen3".to_owned(),
        });
        settings::update(
            &registry.database,
            SettingsChange::MaxAgentsClaude { value: Some(2) },
        )
        .expect("Grenze");
        let gate = registry.provider_gate(&[]);
        assert_eq!(gate.providers.get("m").map(String::as_str), Some("claude"));
        assert_eq!(gate.providers.get("e"), Some(&endpoint_id));
        assert_eq!(gate.limits.get("claude"), Some(&2));
        assert_eq!(gate.limits.get(&endpoint_id), Some(&1));
        assert_eq!(gate.limits.get("codex"), None);
        // Der Halt bei knappem Kontingent gilt dem Anbieter, dessen Kontingent es ist.
        assert_eq!(gate.scarce.as_deref(), Some("claude"));
    }

    #[test]
    fn a_waiting_station_on_an_endpoint_model_takes_a_slot_of_its_endpoint_and_is_not_held_by_the_quota()
     {
        use crate::implementation::model::{PhaseInput, StationInput};
        use crate::implementation::slots::{QueueEntry, QueueKind, Start, Waiter};
        let registry = registry_with_one_slot();
        let endpoint_id = stored_endpoint(&registry, "vLLM", Some(1));
        let phases = [PhaseInput {
            key: "1".to_owned(),
            title: "Lane".to_owned(),
            description: None,
            wave: None,
            stations: vec![
                StationInput {
                    stage: "Umsetzung".to_owned(),
                    ..StationInput::default()
                },
                StationInput {
                    stage: "Umsetzung".to_owned(),
                    ..StationInput::default()
                },
            ],
        }];
        let (mut row, phase_rows, mut station_rows) =
            crate::implementation::new_rows("p", "m", "Name", "", &phases, 1.0, false)
                .expect("angelegt");
        // Der Plan eines Sprints braucht kein Vorhaben in der Registry.
        row.project_id = None;
        row.sprint_id = Some("sprint".to_owned());
        station_rows[1].endpoint = Some(EndpointChoice {
            endpoint_id: endpoint_id.clone(),
            model: "qwen3".to_owned(),
        });
        let ids: Vec<String> = station_rows
            .iter()
            .map(|station| station.id.clone())
            .collect();
        registry
            .database
            .with(|connection| {
                connection.execute_batch("PRAGMA foreign_keys = OFF")?;
                crate::db::implementations::insert(connection, &row, &phase_rows, &station_rows)
            })
            .expect("Umsetzung");
        let waiter = |station_id: &str| Waiter {
            entry: QueueEntry {
                position: 1,
                kind: QueueKind::Station,
                project_id: None,
                sprint_id: Some("sprint".to_owned()),
                session_id: None,
                implementation_id: Some(row.id.clone()),
                station_id: Some(station_id.to_owned()),
                title: "Station".to_owned(),
                priority: crate::projects::model::ProjectPriority::Normal,
                station_priority: 0,
                since_ms: 0.0,
                from_user: false,
            },
            key: station_id.to_owned(),
            start: Start::Countdown,
            master: false,
        };
        let gate = registry.provider_gate(&[waiter(&ids[0]), waiter(&ids[1])]);
        assert_eq!(
            gate.providers.get(&ids[0]).map(String::as_str),
            Some("claude"),
            "ohne Endpunkt-Modell zählt die Betriebsart"
        );
        assert_eq!(
            gate.providers.get(&ids[1]),
            Some(&endpoint_id),
            "mit Endpunkt-Modell zählt der Endpunkt"
        );
        assert_eq!(gate.scarce.as_deref(), Some("claude"));
    }

    #[test]
    fn the_provider_rows_of_the_bar_exist_only_with_an_endpoint() {
        let registry = registry_with_one_slot();
        assert!(registry.provider_slots().is_empty());
        let endpoint_id = stored_endpoint(&registry, "vLLM", Some(3));
        let rows = registry.provider_slots();
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids, ["claude", endpoint_id.as_str()]);
        assert_eq!(rows[1].limit, Some(3));
        assert_eq!(rows[1].label, "vLLM");
    }

    #[test]
    fn a_deleted_endpoint_stops_the_start_before_any_process_or_workspace() {
        let registry = registry_with_one_slot();
        let refused = registry.agent_backend(Some(&an_endpoint_choice()));
        assert!(
            matches!(&refused, Err(CommandError::Endpoint(sentence)) if sentence.contains("gelöscht")),
            "{refused:?}"
        );
        let claude = registry.agent_backend(None).expect("ohne Endpunkt");
        assert_eq!(claude, (Provider::Claude, None));
    }

    #[test]
    fn a_started_session_switches_only_between_models_of_its_endpoint() {
        let first = an_endpoint_choice();
        let sibling = EndpointChoice {
            model: "qwen3-mini".to_owned(),
            ..an_endpoint_choice()
        };
        let other = EndpointChoice {
            endpoint_id: "e2".to_owned(),
            ..an_endpoint_choice()
        };
        assert!(endpoint_change_allowed(
            SessionStatus::New,
            None,
            Some(&other)
        ));
        assert!(endpoint_change_allowed(
            SessionStatus::New,
            Some(&first),
            None
        ));
        for status in [SessionStatus::Completed, SessionStatus::Paused] {
            assert!(endpoint_change_allowed(
                status,
                Some(&first),
                Some(&sibling)
            ));
            assert!(!endpoint_change_allowed(status, Some(&first), Some(&other)));
            assert!(
                !endpoint_change_allowed(status, None, Some(&first)),
                "Claude → Endpunkt"
            );
            assert!(
                !endpoint_change_allowed(status, Some(&first), None),
                "Endpunkt → Claude"
            );
        }
    }

    // ----- Compact der ruhenden Master-Session (ADR 070) -----

    fn an_endpoint_choice() -> EndpointChoice {
        EndpointChoice {
            endpoint_id: "e1".to_owned(),
            model: "qwen3".to_owned(),
        }
    }

    fn compact_facts() -> compact::Facts {
        compact::Facts {
            completed: true,
            after_compact: false,
            master_of_open_implementation: true,
            rests: true,
            inbox_empty: true,
            context_used: 150_001,
            limit: Some(150_000),
            mode: OperatingMode::Claude,
            endpoint: None,
        }
    }

    #[test]
    fn a_resting_master_over_the_limit_is_compacted_once() {
        assert!(compact::wanted(&compact_facts()));
        // Ein Zugende gibt genau einen Anstoß; der Compact-Zug selbst gibt keinen.
        let mut state = state();
        let mut outbox = Outbox::default();
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
        assert!(outbox.compact);
        let mut outbox = Outbox::default();
        state.begin_compact_turn(&mut outbox);
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
        assert!(!outbox.compact);
        assert!(!compact::wanted(&compact::Facts {
            after_compact: true,
            ..compact_facts()
        }));
    }

    #[test]
    fn no_compact_below_the_limit_or_when_off() {
        for used in [0, 149_999, 150_000] {
            assert!(!compact::wanted(&compact::Facts {
                context_used: used,
                ..compact_facts()
            }));
        }
        assert!(!compact::wanted(&compact::Facts {
            limit: None,
            context_used: u32::MAX,
            ..compact_facts()
        }));
        assert!(!compact::wanted(&compact::Facts {
            completed: false,
            ..compact_facts()
        }));
    }

    fn implementation_row(master: Option<&str>) -> crate::db::implementations::ImplementationRow {
        crate::db::implementations::ImplementationRow {
            id: "i".to_owned(),
            project_id: Some("p".to_owned()),
            sprint_id: None,
            name: "U".to_owned(),
            source: String::new(),
            created_by_session_id: None,
            master_session_id: master.map(str::to_owned),
            created_at: 0.0,
            finished_at: None,
            auto_start: true,
            stop_after_current: false,
            pending_change: None,
            auto_resume: false,
            cancelled_at: None,
            pending_cancel: None,
        }
    }

    #[test]
    fn no_compact_for_a_non_master_or_a_finished_or_cancelled_implementation() {
        let open = implementation_row(Some("m"));
        let finished = crate::db::implementations::ImplementationRow {
            finished_at: Some(1.0),
            ..implementation_row(Some("m"))
        };
        let cancelled = crate::db::implementations::ImplementationRow {
            finished_at: Some(1.0),
            cancelled_at: Some(1.0),
            ..implementation_row(Some("m"))
        };
        let foreign = implementation_row(Some("anderer"));
        let nobody = implementation_row(None);
        assert!(compact::leads_open_implementation([&open], "m"));
        assert!(compact::leads_open_implementation([&finished, &open], "m"));
        assert!(!compact::leads_open_implementation(
            [&foreign, &nobody],
            "m"
        ));
        assert!(!compact::leads_open_implementation([&finished], "m"));
        assert!(!compact::leads_open_implementation([&cancelled], "m"));
        assert!(!compact::wanted(&compact::Facts {
            master_of_open_implementation: false,
            ..compact_facts()
        }));
    }

    #[test]
    fn no_compact_with_a_waiting_message_or_an_open_request() {
        assert!(!compact::wanted(&compact::Facts {
            inbox_empty: false,
            ..compact_facts()
        }));
        // `rests` ist falsch bei offener Rückfrage, laufendem Subagent oder Skript.
        let mut state = state();
        state.status = SessionStatus::Completed;
        assert!(state.rests());
        state.status = SessionStatus::Waiting;
        assert!(!state.rests());
        assert!(!compact::wanted(&compact::Facts {
            rests: false,
            ..compact_facts()
        }));
    }

    #[test]
    fn no_compact_outside_the_claude_command_line() {
        assert!(!compact::wanted(&compact::Facts {
            mode: OperatingMode::Codex,
            ..compact_facts()
        }));
        // Der eigene Agent eines Endpunkts fasst selbst zusammen (ADR 083).
        assert!(!compact::wanted(&compact::Facts {
            endpoint: Some(an_endpoint_choice()),
            ..compact_facts()
        }));
    }

    fn registry_with_one_slot() -> SessionRegistry {
        use crate::settings::model::SettingsChange;
        let database =
            crate::db::Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        settings::update(&database, SettingsChange::MaxAgents { value: Some(1) }).expect("Platz");
        let registry = SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()));
        registry.add_session_for_test("m", "p", SessionStatus::Completed);
        registry
    }

    #[test]
    fn no_compact_without_a_free_slot() {
        let registry = registry_with_one_slot();
        let claim = |registry: &SessionRegistry| {
            registry.admit_compact("m", true, Some(1), OperatingMode::Claude, || ())
        };
        // Ein anderer Agent arbeitet und belegt den einzigen Platz: kein Zug.
        registry.add_session_for_test("anderer", "p", SessionStatus::Running);
        assert!(claim(&registry).is_none());
        // Der Platz wird frei: der Zug darf, und der Aufrufer gibt den Platz zurück.
        registry.get("anderer").expect("Session").lock().status = SessionStatus::Completed;
        assert!(claim(&registry).is_some());
        registry.release_session_slot("m");
    }

    #[test]
    fn no_compact_work_before_the_cheap_checks_pass() {
        let registry = registry_with_one_slot();
        let prepared = std::cell::Cell::new(0);
        let admit = |master, limit, provider: Provider| {
            registry.admit_compact("m", master, limit, provider, || {
                prepared.set(prepared.get() + 1)
            })
        };
        // Kein Master, Grenze „Aus“, Endpunkt und Codex: `prepare_turn` (Endpunkt, Datenbank) läuft nie.
        assert!(admit(false, Some(1), Provider::Claude).is_none());
        assert!(admit(true, None, Provider::Claude).is_none());
        assert!(admit(true, Some(1), Provider::Endpoint(an_endpoint_choice())).is_none());
        assert!(admit(true, Some(1), Provider::Codex).is_none());
        assert_eq!(prepared.get(), 0);
        assert!(admit(true, Some(1), Provider::Claude).is_some());
        assert_eq!(prepared.get(), 1);
        registry.release_session_slot("m");
    }

    #[test]
    fn a_declined_compact_lets_the_waiting_message_through() {
        let registry = registry_with_one_slot();
        let claim = || registry.admit_compact("m", true, Some(1), OperatingMode::Claude, || ());
        assert!(claim().is_some());
        // Unter der Sperre abgelehnt (etwa weil eine Nachricht wartet): kein Zug, also ein Durchgang.
        assert!(registry.give_back_slot("m", false, true));
        assert!(claim().is_some(), "der Platz ist frei");
        // Ein gestarteter Compact-Zug bewegt die Warteschlange mit seinem Ende.
        assert!(!registry.give_back_slot("m", true, true));
    }

    #[test]
    fn a_failed_compact_lets_the_queue_move_on() {
        let registry = registry_with_one_slot();
        assert!(
            registry
                .admit_compact("m", true, Some(1), OperatingMode::Claude, || ())
                .is_some()
        );
        // Gestartet, aber das Senden scheiterte: kein Zug läuft, also ein Durchgang.
        assert!(registry.give_back_slot("m", true, false));
    }

    #[test]
    fn no_compact_path_below_the_limit() {
        let registry = registry_with_one_slot();
        let prepared = std::cell::Cell::new(0);
        let admit = |context_used| {
            registry.admit_compact_over_limit(
                "m",
                context_used,
                true,
                Some(100),
                OperatingMode::Claude,
                || prepared.set(prepared.get() + 1),
            )
        };
        assert!(admit(100).is_none(), "genau auf der Grenze: nicht darüber");
        assert_eq!(prepared.get(), 0, "kein prepare_turn");
        // Kein Platz belegt: der einzige Platz ist frei.
        assert!(admit(101).is_some());
        assert_eq!(prepared.get(), 1);
        registry.release_session_slot("m");
    }

    #[test]
    fn the_compact_boundary_sets_the_new_context() {
        let mut state = state();
        state.context_used = 180_000;
        let mut outbox = Outbox::default();
        state.note_compaction(&mut outbox, None, Some(180_000), Some(12_000));
        assert_eq!(state.context_used, 12_000);
        assert!(outbox.summary_dirty, "wie jede Änderung gemeldet");
    }

    #[test]
    fn a_compact_without_metadata_keeps_the_context() {
        let mut state = state();
        state.context_used = 180_000;
        let mut outbox = Outbox::default();
        state.note_compaction(&mut outbox, None, None, None);
        assert_eq!(state.context_used, 180_000);
    }

    /// Wie `start_turn`: Eingabe, Zug beginnt, Merker gehört zum Zug.
    fn turn(state: &mut SessionState, text: &str) {
        let mut outbox = Outbox::default();
        let by_hand = state.push_user_turn(&mut outbox, text, Vec::new(), None, Vec::new(), None);
        state.enter_running(&mut outbox, false, by_hand);
    }

    fn end(state: &mut SessionState) {
        let mut outbox = Outbox::default();
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
    }

    #[test]
    fn a_compact_turn_by_hand_gives_no_answer_card() {
        let mut state = state();
        state.answer_at = Some(4.0);
        state.answer_excerpt = Some("Auszug".to_owned());
        turn(&mut state, "/compact");
        assert_eq!(state.answer_at, Some(4.0), "die bestehende Karte bleibt");
        assert_eq!(state.answer_excerpt.as_deref(), Some("Auszug"));
        end(&mut state);
        assert_eq!(state.answer_at, Some(4.0));
        assert_eq!(state.answer_excerpt.as_deref(), Some("Auszug"));
        // Ohne bestehende Karte entsteht keine.
        let mut fresh = self::state();
        turn(&mut fresh, "/compact");
        end(&mut fresh);
        assert_eq!(fresh.answer_at, None);
        // Eine gewöhnliche Eingabe setzt sie weiter.
        turn(&mut fresh, "weiter");
        end(&mut fresh);
        assert!(fresh.answer_at.is_some());
    }

    #[test]
    fn a_failed_write_of_compact_leaves_the_next_turn_its_answer_card() {
        let mut state = state();
        turn(&mut state, "/compact");
        // Das Schreiben scheiterte: `end_turn` lief nie. Der nächste Zug, etwa eine Session-Nachricht,
        // beginnt ohne `push_user` und setzt den Merker zurück.
        let mut outbox = Outbox::default();
        state.enter_running(&mut outbox, false, false);
        end(&mut state);
        assert!(state.answer_at.is_some());
    }

    #[test]
    fn the_reply_compact_to_a_question_keeps_the_answer_card_of_the_turn() {
        let mut state = state();
        turn(&mut state, "frag mich");
        // Die Antwort auf die Rückfrage geht über `push_user` im laufenden Zug, nicht über `start_turn`.
        let mut outbox = Outbox::default();
        state.push_user(&mut outbox, "/compact", Vec::new(), None, Vec::new(), None);
        end(&mut state);
        assert!(state.answer_at.is_some());
    }

    #[test]
    fn the_compact_check_under_the_lock_asks_again() {
        let registry = registry_with_one_slot();
        let session = registry.get("m").expect("Session");
        let decide = |registry: &SessionRegistry| {
            let session = registry.get("m").expect("Session");
            let state = session.lock();
            compact::decide_under_lock(&session, &state, true, Some(1), OperatingMode::Claude)
                .expect("Prüfung")
        };
        session.lock().context_used = 10;
        assert!(decide(&registry));
        // Zwischen Vorprüfung und Sperre hat die Session wieder angefangen zu arbeiten.
        session.lock().status = SessionStatus::Running;
        assert!(!decide(&registry), "läuft: kein Zug");
        session.lock().status = SessionStatus::Completed;
        // Oder es kam eine Nachricht.
        let sender = SessionRef {
            id: "x".to_owned(),
            number: 1,
            title: "Absender".to_owned(),
        };
        registry
            .database
            .with(|connection| {
                connection.execute_batch("PRAGMA foreign_keys = OFF")?;
                crate::db::session_inbox::insert(connection, "m", &sender, "los", 0, 1.0)
            })
            .expect("einreihen");
        assert!(!decide(&registry), "Nachricht wartet: kein Zug");
    }

    #[test]
    fn a_compact_turn_is_no_input() {
        let mut state = state();
        state.seen_at = 5.0;
        state.last_activity_at = 5.0;
        state.auto_chain = 3;
        state.answer_at = Some(4.0);
        state.answer_excerpt = Some("Auszug".to_owned());
        state.answer_kind = Some("done".to_owned());
        state.answer_line = Some("Fertig".to_owned());
        state.card_dismissed_at = Some(2.0);
        state.status = SessionStatus::Completed;
        let mut outbox = Outbox::default();
        // Der Weg von `start_turn(.., TurnOrigin::Compact)` in den Zustand.
        state.enter_running(&mut outbox, true, false);
        assert_eq!(state.status, SessionStatus::Running);
        assert!(state.entries.is_empty(), "kein Benutzereintrag");
        assert_eq!(state.seen_at, 5.0);
        assert_eq!(state.auto_chain, 3);
        assert_eq!(state.answer_at, Some(4.0));
        assert_eq!(state.answer_excerpt.as_deref(), Some("Auszug"));
        assert_eq!(state.answer_kind.as_deref(), Some("done"));
        assert_eq!(state.answer_line.as_deref(), Some("Fertig"));
        assert_eq!(state.card_dismissed_at, Some(2.0));
        assert!(state.compact_turn);
    }

    #[test]
    fn the_end_of_a_compact_turn_sets_no_answer_and_starts_no_compact() {
        let mut state = state();
        state.seen_at = 5.0;
        state.last_activity_at = 5.0;
        state.answer_at = Some(4.0);
        state.answer_excerpt = Some("Auszug".to_owned());
        state.answer_kind = Some("done".to_owned());
        state.status = SessionStatus::Completed;
        let mut outbox = Outbox::default();
        state.begin_compact_turn(&mut outbox);
        say(&mut state, &mut outbox, "Zusammengefasst");
        let mut outbox = Outbox::default();
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
        assert_eq!(state.status, SessionStatus::Completed);
        assert_eq!(state.answer_at, Some(4.0));
        assert_eq!(state.answer_excerpt.as_deref(), Some("Auszug"));
        assert_eq!(state.answer_kind.as_deref(), Some("done"));
        assert!(!outbox.compact, "kein weiterer Compact");
        assert!(!state.compact_turn);
        assert_eq!(state.last_activity_at, 5.0, "nicht ungelesen");
        assert_eq!(state.seen_at, 5.0);
        assert!(outbox.station_asks.is_none());
    }

    #[test]
    fn a_failed_compact_turn_leaves_the_session_as_before() {
        let ends = [
            TurnEnd::Failed("kaputt".to_owned()),
            TurnEnd::QuotaExhausted {
                text: "Kontingent".to_owned(),
                resets_at: None,
            },
            TurnEnd::Aborted,
        ];
        for end in ends {
            let mut state = state();
            state.seen_at = 5.0;
            state.last_activity_at = 5.0;
            state.answer_at = Some(4.0);
            state.status = SessionStatus::Completed;
            let mut outbox = Outbox::default();
            state.enter_running(&mut outbox, true, false);
            let mut outbox = Outbox::default();
            state.end_turn(&mut outbox, end, None, Vec::new(), None);
            assert_eq!(state.status, SessionStatus::Completed, "ruht wie vorher");
            assert!(state.rests());
            assert_eq!(state.last_activity_at, 5.0, "nicht ungelesen");
            assert_eq!(state.seen_at, 5.0);
            assert_eq!(state.answer_at, Some(4.0));
            assert!(!outbox.compact);
            assert!(outbox.turn_completed);
            assert!(!state.compact_turn);
            assert!(
                matches!(
                    state.entries.last(),
                    Some(ChatEntry::Notice { notice: Notice::Verwalter { text }, .. })
                        if text.starts_with("Zusammenfassen gescheitert: ")
                ),
                "der Chat nennt den Grund"
            );
        }
    }

    #[test]
    fn a_paused_compact_turn_ends_paused() {
        let mut state = state();
        state.status = SessionStatus::Completed;
        let mut outbox = Outbox::default();
        state.enter_running(&mut outbox, true, false);
        state.pause_requested = true;
        let mut outbox = Outbox::default();
        state.end_turn(&mut outbox, TurnEnd::Aborted, None, Vec::new(), None);
        assert_eq!(state.status, SessionStatus::Paused);
        assert!(!state.pause_requested);
        let mut outbox = Outbox::default();
        state.enter_running(&mut outbox, false, false);
        say(&mut state, &mut outbox, "Antwort");
        let mut outbox = Outbox::default();
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
        assert_eq!(state.status, SessionStatus::Completed);
        assert!(outbox.turn_completed);
        assert!(state.answer_at.is_some(), "mit Antwort");
    }

    #[test]
    fn a_failed_compact_turn_leaves_no_pause_request() {
        let mut state = state();
        state.status = SessionStatus::Completed;
        let mut outbox = Outbox::default();
        state.enter_running(&mut outbox, true, false);
        let mut outbox = Outbox::default();
        state.end_turn(&mut outbox, TurnEnd::Aborted, None, Vec::new(), None);
        assert_eq!(state.status, SessionStatus::Completed);
        assert!(!state.pause_requested);
        state.pause_requested = true;
        state.end_failed_compact(&mut outbox, "x");
        assert!(!state.pause_requested);
    }

    #[test]
    fn master_compact_tokens_defaults_to_150000_and_checks_the_range() {
        use crate::settings::model::SettingsChange;
        let database =
            crate::db::Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let tokens =
            |db: &crate::db::Database| settings::load(db).expect("laden").master_compact_tokens;
        assert_eq!(tokens(&database), Some(150_000));
        for bad in [0, 49_999, 2_000_001] {
            let refused = settings::update(
                &database,
                SettingsChange::MasterCompactTokens { value: Some(bad) },
            );
            assert!(refused.is_err(), "{bad}");
        }
        assert_eq!(
            tokens(&database),
            Some(150_000),
            "eine Ablehnung ändert nichts"
        );
        for good in [50_000, 2_000_000] {
            settings::update(
                &database,
                SettingsChange::MasterCompactTokens { value: Some(good) },
            )
            .expect("erlaubt");
            assert_eq!(tokens(&database), Some(good));
        }
        settings::update(
            &database,
            SettingsChange::MasterCompactTokens { value: None },
        )
        .expect("aus");
        assert_eq!(tokens(&database), None);
        let json = serde_json::to_value(SettingsChange::MasterCompactTokens { value: None })
            .expect("json");
        assert_eq!(
            json,
            serde_json::json!({"kind": "masterCompactTokens", "value": null})
        );
    }

    #[test]
    fn master_warm_hours_defaults_to_8_and_checks_the_range() {
        use crate::settings::model::SettingsChange;
        let database =
            crate::db::Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let hours = |db: &crate::db::Database| settings::load(db).expect("laden").master_warm_hours;
        assert_eq!(hours(&database), Some(8));
        for bad in [0, 25] {
            let refused = settings::update(
                &database,
                SettingsChange::MasterWarmHours { value: Some(bad) },
            );
            assert!(refused.is_err(), "{bad}");
        }
        assert_eq!(hours(&database), Some(8), "eine Ablehnung ändert nichts");
        for good in [1, 24] {
            settings::update(
                &database,
                SettingsChange::MasterWarmHours { value: Some(good) },
            )
            .expect("erlaubt");
            assert_eq!(hours(&database), Some(good));
        }
        settings::update(&database, SettingsChange::MasterWarmHours { value: None }).expect("aus");
        assert_eq!(hours(&database), None, "leer = Aus bleibt nach dem Laden");
        let json =
            serde_json::to_value(SettingsChange::MasterWarmHours { value: None }).expect("json");
        assert_eq!(
            json,
            serde_json::json!({"kind": "masterWarmHours", "value": null})
        );
    }

    #[test]
    fn an_old_compacted_notice_reads_without_origin() {
        let old = serde_json::json!({
            "kind": "compacted",
            "trigger": "manual",
            "preTokens": 64000,
            "postTokens": 4000,
            "summary": null
        });
        let notice: Notice = serde_json::from_value(old).expect("alter Hinweis");
        assert!(matches!(
            notice,
            Notice::Compacted {
                by_verwalter: false,
                ..
            }
        ));
    }

    fn row_of_state(current: &SessionState) -> SessionRow {
        let session = Session {
            id: "s".to_owned(),
            project_id: Some("p".to_owned()),
            sprint_id: None,
            number: 1,
            workspace: PathBuf::new(),
            repositories: RwLock::new(Vec::new()),
            database: Arc::new(
                crate::db::Database::open(Path::new(":memory:")).expect("Datenbank im Speicher"),
            ),
            state: Mutex::new(state()),
            deleted: AtomicBool::new(false),
        };
        row_of(&session, current)
    }

    #[test]
    fn a_new_input_clears_the_answer_of_the_last_turn() {
        let mut state = state();
        let mut outbox = Outbox::default();
        say(&mut state, &mut outbox, "Fertig.");
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
        state.answer_kind = Some("done".to_owned());
        state.answer_line = Some("Fertig".to_owned());
        assert!(state.answer_at.is_some());
        let mut outbox = Outbox::default();
        state.push_user(&mut outbox, "weiter", Vec::new(), None, Vec::new(), None);
        assert_eq!(state.answer_at, None);
        assert_eq!(state.answer_excerpt, None);
        assert_eq!(state.answer_kind, None);
        assert_eq!(state.answer_line, None);
        assert!(outbox.summary_dirty, "wird mit der Session gespeichert");
        assert_eq!(row_of_state(&state).answer_at, None);
    }

    #[test]
    fn a_new_project_without_task_attachment_is_refused_like_an_empty_message() {
        let new = |task: &'static str, attachments: &'static [String]| NewSession {
            task,
            attachment_ids: attachments,
            repository_ids: &[],
            model: ModelId::Sonnet,
            codex_model: None,
            effort: Effort::Medium,
            mode: Mode::Edit,
            group_id: None,
        };
        let attachment = [String::from("a")];
        for task in ["", "  \n\t"] {
            let refused = new(task, &[]).refuse_empty_task();
            assert!(
                matches!(&refused, Err(CommandError::Implementation(message)) if message == EMPTY_MESSAGE),
                "{refused:?}"
            );
        }
        assert!(
            new("  ", Box::leak(Box::new(attachment)))
                .refuse_empty_task()
                .is_ok()
        );
        assert!(new("Aufgabe", &[]).refuse_empty_task().is_ok());
    }

    #[test]
    fn a_completed_turn_of_a_station_keeps_no_answer() {
        let mut state = state();
        state.station_of = Some("umsetzung".to_owned());
        let mut outbox = Outbox::default();
        say(&mut state, &mut outbox, "Antwort der Station");
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
        assert_eq!(state.answer_at, None);
        assert_eq!(state.answer_excerpt, None);
    }

    #[test]
    fn failed_and_aborted_turns_keep_no_answer() {
        for end in [TurnEnd::Failed("kaputt".to_owned()), TurnEnd::Aborted] {
            let mut state = state();
            let mut outbox = Outbox::default();
            say(&mut state, &mut outbox, "Teilantwort");
            state.end_turn(&mut outbox, end, None, Vec::new(), None);
            assert_eq!(state.answer_at, None);
            assert_eq!(state.answer_excerpt, None);
        }
    }

    /// Eine Session mit einer Frage des Nutzers und einer Antwort, bereit für `end_turn`.
    fn answered() -> (SessionState, Outbox) {
        let mut state = state();
        let mut outbox = Outbox::default();
        state.push_entry(&mut outbox, |seq: u32| ChatEntry::User {
            seq,
            text: "Prüfe das".to_owned(),
            sent_at: 0.0,
            attachments: Vec::new(),
            skill: None,
            comments: Vec::new(),
            origin: None,
            queued: false,
            discarded: false,
        });
        say(&mut state, &mut outbox, "Geprüft.");
        (state, outbox)
    }

    fn notified(kind: AnswerKind, line: &str) -> Notification {
        Notification {
            kind,
            line: line.to_owned(),
            offer: None,
            link: None,
        }
    }

    #[test]
    fn a_completed_turn_turns_the_last_call_into_kind_and_line() {
        let (mut state, mut outbox) = answered();
        // Der letzte Aufruf im Zug gilt, auch wenn ein früherer eine andere Art meldete.
        state.notified = Some(notified(AnswerKind::Asks, "erste Meldung"));
        state.notified = Some(Notification {
            offer: Some("X tun".to_owned()),
            ..notified(AnswerKind::Done, "Fertig")
        });
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
        assert_eq!(state.answer_kind.as_deref(), Some("done"));
        let (line, offer, link) =
            notify::from_stored(state.answer_line.as_deref().expect("Zeile gespeichert"));
        assert_eq!(line, "Fertig");
        assert_eq!(offer.as_deref(), Some("X tun"));
        assert_eq!(link, None);
        assert_eq!(state.notified, None, "verbraucht");
        assert!(outbox.summary_dirty, "wird mit der Session gespeichert");
    }

    #[test]
    fn a_completed_turn_without_a_call_keeps_the_answer_card() {
        let (mut state, mut outbox) = answered();
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
        assert_eq!(state.answer_kind, None);
        assert_eq!(state.answer_line, None);
        assert_eq!(state.answer_excerpt.as_deref(), Some("Geprüft."));
    }

    #[test]
    fn a_call_of_a_turn_that_did_not_complete_is_discarded() {
        let ends = [
            TurnEnd::Failed("kaputt".to_owned()),
            TurnEnd::QuotaExhausted {
                text: "voll".to_owned(),
                resets_at: None,
            },
            TurnEnd::Aborted,
        ];
        for end in ends {
            let (mut state, mut outbox) = answered();
            state.notified = Some(notified(AnswerKind::Done, "Fertig"));
            state.end_turn(&mut outbox, end, None, Vec::new(), None);
            assert_eq!(state.notified, None);
            assert_eq!(state.answer_kind, None);
            assert_eq!(state.answer_line, None);
        }
        // Pause und Abbruch durch den Benutzer verwerfen ihn ebenso.
        let (mut state, mut outbox) = answered();
        state.notified = Some(notified(AnswerKind::Done, "Fertig"));
        state.pause_requested = true;
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
        assert_eq!(state.notified, None);
        assert_eq!(state.answer_kind, None, "Pause");
        let (mut state, mut outbox) = answered();
        state.notified = Some(notified(AnswerKind::Done, "Fertig"));
        state.cancel_requested = true;
        state.end_turn(&mut outbox, TurnEnd::Aborted, None, Vec::new(), None);
        assert_eq!(state.notified, None, "Abbruch");
    }

    #[test]
    fn a_compact_turn_discards_a_call_and_sets_no_card() {
        let (mut state, mut outbox) = answered();
        turn(&mut state, "/compact");
        state.notified = Some(notified(AnswerKind::Done, "Fertig"));
        say(&mut state, &mut outbox, "Zusammengefasst.");
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
        assert_eq!(state.notified, None);
        assert_eq!(state.answer_kind, None);
    }

    #[test]
    fn a_new_input_discards_a_call_of_the_turn_before() {
        let (mut state, mut outbox) = answered();
        state.notified = Some(notified(AnswerKind::Asks, "Frage"));
        state.push_user(&mut outbox, "weiter", Vec::new(), None, Vec::new(), None);
        assert_eq!(state.notified, None);
    }

    #[test]
    fn a_station_keeps_no_card_even_with_a_call() {
        let (mut state, mut outbox) = answered();
        state.station_of = Some("umsetzung".to_owned());
        state.notified = Some(notified(AnswerKind::Done, "Fertig"));
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
        assert_eq!(state.answer_kind, None);
        assert_eq!(state.answer_at, None);
    }

    #[test]
    fn the_end_of_a_turn_calls_no_model() {
        // `end_turn` ist eine Funktion des Zustands ohne `AppHandle`: Was am Zugende nach dem Freigeben der
        // Sperre läuft, steht in der `Outbox`, und dort gibt es keinen Auftrag an ein Modell mehr. Die
        // Karte entsteht allein aus dem Aufruf des Werkzeugs, ohne Aufruf bleibt es bei der Antwort.
        let (mut state, mut outbox) = answered();
        state.end_turn(&mut outbox, TurnEnd::Completed, None, Vec::new(), None);
        assert!(outbox.compact && outbox.turn_completed);
        assert_eq!(state.answer_kind, None);
        assert_eq!(state.answer_line, None);
    }

    /// Der Weg einer Nachricht an `state`: mit Platz, ohne wartende Nachricht, vom Master, bis ein
    /// Test es ändert.
    fn route_to(
        state: &SessionState,
        change: impl FnOnce(&mut session_tools::Delivery),
    ) -> session_tools::Route {
        let mut delivery = session_tools::Delivery {
            status: state.status,
            rests: state.rests(),
            has_waiting: false,
            claimed: true,
            timer_armed: state.waits_for_resume(),
            from_master: true,
        };
        change(&mut delivery);
        session_tools::route_message(&delivery)
    }

    fn state_with(status: SessionStatus) -> SessionState {
        let mut state = state();
        state.status = status;
        state
    }

    fn paused(auto_resume: bool) -> SessionState {
        let mut state = state_with(SessionStatus::Paused);
        state.pause_reason = Some(PauseReason::Quota {
            resets_at: Some(1.0),
            auto_resume,
        });
        state
    }

    #[test]
    fn a_message_of_the_master_resumes_its_paused_station() {
        assert_eq!(route_to(&paused(false), |_| {}), session_tools::Route::Now);
        // Auch ohne Grund der Pause (zum Beispiel nach einem Neustart der App).
        let mut restarted = state_with(SessionStatus::Paused);
        restarted.pause_reason = None;
        assert_eq!(route_to(&restarted, |_| {}), session_tools::Route::Now);
    }

    #[test]
    fn a_message_of_another_session_to_a_paused_station_waits() {
        assert_eq!(
            route_to(&paused(false), |d| d.from_master = false),
            session_tools::Route::Queue { nudge: false }
        );
    }

    #[test]
    fn a_paused_station_with_an_armed_timer_keeps_the_message_waiting() {
        assert_eq!(
            route_to(&paused(true), |_| {}),
            session_tools::Route::Queue { nudge: false }
        );
    }

    #[test]
    fn a_message_to_a_resting_session_is_delivered_as_before() {
        let resting = state_with(SessionStatus::Completed);
        assert_eq!(
            route_to(&resting, |d| d.from_master = false),
            session_tools::Route::Now
        );
        assert_eq!(route_to(&resting, |_| {}), session_tools::Route::Now);
    }

    #[test]
    fn a_message_to_a_running_session_waits_as_before() {
        let running = state_with(SessionStatus::Running);
        assert_eq!(
            route_to(&running, |_| {}),
            session_tools::Route::Queue { nudge: false }
        );
    }

    #[test]
    fn an_older_waiting_message_goes_first() {
        assert_eq!(
            route_to(&paused(false), |d| d.has_waiting = true),
            session_tools::Route::Queue { nudge: true }
        );
        let resting = state_with(SessionStatus::Completed);
        assert_eq!(
            route_to(&resting, |d| d.has_waiting = true),
            session_tools::Route::Queue { nudge: true }
        );
    }

    #[test]
    fn without_a_slot_the_message_waits() {
        assert_eq!(
            route_to(&paused(false), |d| d.claimed = false),
            session_tools::Route::Queue { nudge: true }
        );
    }

    /// `takes_oldest` für `state`, mit einer Nachricht des Masters im Posteingang, bis der Test es ändert.
    fn takes(state: &SessionState, master_waits: bool) -> bool {
        session_tools::takes_oldest(
            state.status,
            state.rests(),
            false,
            state.waits_for_resume(),
            master_waits,
        )
    }

    #[test]
    fn the_pass_takes_a_waiting_master_message_for_a_paused_station_once_a_slot_is_free() {
        assert!(takes(&paused(false), true));
        assert!(!takes(&paused(false), false));
    }

    #[test]
    fn the_pass_leaves_a_paused_station_with_an_armed_timer_and_a_running_session_alone() {
        assert!(!takes(&paused(true), true));
        assert!(!takes(&state_with(SessionStatus::Running), true));
        assert!(takes(&state_with(SessionStatus::Completed), false));
    }

    /// Eine Station, pausiert am Kontingent, Rücksetzzeit in `seconds` Sekunden nach der Epoche; die
    /// Marke des Zeitgebers steht auf 3.
    fn paused_station(seconds: i64, auto_resume: bool) -> SessionState {
        let mut state = state_with(SessionStatus::Paused);
        state.station_of = Some("i".to_owned());
        state.auto_resume_token = 3;
        state.pause_reason = Some(PauseReason::Quota {
            resets_at: Some(seconds as f64 * MS_PER_SECOND),
            auto_resume,
        });
        state
    }

    fn quota_end(seconds: Option<i64>) -> TurnEnd {
        TurnEnd::QuotaExhausted {
            text: "Kontingent aufgebraucht".to_owned(),
            resets_at: seconds,
        }
    }

    /// Eine Stunde nach jetzt, in Sekunden seit der Epoche.
    fn in_an_hour() -> i64 {
        (now_ms() / MS_PER_SECOND) as i64 + 3600
    }

    #[test]
    fn a_quota_pause_holds_no_slot() {
        let at = in_an_hour();
        // Ein scharfer Zeitgeber, ein nicht scharfer, eine Station und eine Session ohne Station:
        // keine pausierte Session belegt einen Platz (Taiga #227).
        assert!(!paused_station(at, true).holds_slot(), "scharf");
        assert!(!paused_station(at, false).holds_slot(), "nicht scharf");
        let mut without_station = paused_station(at, true);
        without_station.station_of = None;
        assert!(!without_station.holds_slot(), "ohne Station");
    }

    #[test]
    fn a_quota_pause_with_a_reset_time_names_its_due_time_armed_or_not_with_a_station_or_without() {
        let at = in_an_hour();
        let due = auto_resume::due_at(at as f64 * MS_PER_SECOND);
        assert_eq!(paused_station(at, true).quota_pause_due_at(), Some(due));
        assert_eq!(paused_station(at, false).quota_pause_due_at(), Some(due));
        let mut without_station = paused_station(at, false);
        without_station.station_of = None;
        assert_eq!(without_station.quota_pause_due_at(), Some(due));
        let mut unknown = paused_station(at, true);
        unknown.pause_reason = Some(PauseReason::Quota {
            resets_at: None,
            auto_resume: true,
        });
        assert_eq!(unknown.quota_pause_due_at(), None, "ohne Rücksetzzeit");
        let mut running = paused_station(at, true);
        running.status = SessionStatus::Running;
        assert_eq!(running.quota_pause_due_at(), None, "nicht pausiert");
    }

    #[test]
    fn a_second_quota_end_keeps_the_armed_timer() {
        let at = in_an_hour();
        let mut state = paused_station(at, true);
        let held = state.holds_slot();
        let mut outbox = Outbox::default();
        state.end_turn(&mut outbox, quota_end(Some(at)), None, Vec::new(), None);
        let armed = ArmedResume {
            token: 3,
            resets_at: at as f64 * MS_PER_SECOND,
        };
        assert!(state.auto_resume_is_current(armed), "der Zeitgeber gilt");
        assert_eq!(state.auto_resume_token, 3);
        assert!(outbox.restart_auto_resume.is_none(), "kein neuer Zeitgeber");
        assert!(outbox.station_disarmed.is_none());
        assert_eq!(state.holds_slot(), held, "der Platz bleibt");
        assert!(
            matches!(
                state.entries.last(),
                Some(ChatEntry::Notice {
                    notice: Notice::QuotaExhausted { .. },
                    ..
                })
            ),
            "die Karte kommt bei jeder Meldung"
        );
    }

    #[test]
    fn a_second_quota_end_with_a_new_time_restarts_the_timer_for_it() {
        let (at, later) = (in_an_hour(), in_an_hour() + 600);
        let mut state = paused_station(at, true);
        let held = state.holds_slot();
        let mut outbox = Outbox::default();
        state.end_turn(&mut outbox, quota_end(Some(later)), None, Vec::new(), None);
        let old = ArmedResume {
            token: 3,
            resets_at: at as f64 * MS_PER_SECOND,
        };
        let new = ArmedResume {
            token: 4,
            resets_at: later as f64 * MS_PER_SECOND,
        };
        assert_eq!(outbox.restart_auto_resume, Some(new));
        assert!(state.auto_resume_is_current(new));
        assert!(!state.auto_resume_is_current(old), "der alte endet");
        assert_eq!(state.holds_slot(), held, "der Platz bleibt");
    }

    #[test]
    fn a_second_quota_end_without_a_time_keeps_the_armed_timer_and_its_time() {
        let at = in_an_hour();
        let mut state = paused_station(at, true);
        let mut outbox = Outbox::default();
        state.end_turn(&mut outbox, quota_end(None), None, Vec::new(), None);
        let armed = ArmedResume {
            token: 3,
            resets_at: at as f64 * MS_PER_SECOND,
        };
        assert!(state.auto_resume_is_current(armed));
        assert!(outbox.restart_auto_resume.is_none());
    }

    #[test]
    fn a_second_quota_end_without_an_armed_timer_takes_the_new_time_and_stays_disarmed() {
        let (at, later) = (in_an_hour(), in_an_hour() + 600);
        let mut state = paused_station(at, false);
        let mut outbox = Outbox::default();
        state.end_turn(&mut outbox, quota_end(Some(later)), None, Vec::new(), None);
        assert_eq!(
            state.pause_reason,
            Some(PauseReason::Quota {
                resets_at: Some(later as f64 * MS_PER_SECOND),
                auto_resume: false,
            })
        );
        assert_eq!(state.auto_resume_token, 3);
        assert!(outbox.restart_auto_resume.is_none());
    }

    #[test]
    fn a_second_quota_end_holds_no_slot_and_asks_the_hook_no_more() {
        let at = in_an_hour();
        let mut state = paused_station(at, false);
        assert!(!state.holds_slot(), "auch vor dem Haken kein Platz");
        let mut outbox = Outbox::default();
        state.end_turn(&mut outbox, quota_end(Some(at)), None, Vec::new(), None);
        assert!(!state.holds_slot());
        assert!(
            outbox.station_idle.is_none(),
            "der Haken läuft nicht noch einmal"
        );
    }

    #[test]
    fn a_first_quota_end_pauses_disarmed_and_asks_the_hook() {
        let at = in_an_hour();
        let mut state = state_with(SessionStatus::Running);
        state.station_of = Some("i".to_owned());
        let mut outbox = Outbox::default();
        state.end_turn(&mut outbox, quota_end(Some(at)), None, Vec::new(), None);
        assert_eq!(state.status, SessionStatus::Paused);
        assert_eq!(
            state.pause_reason,
            Some(PauseReason::Quota {
                resets_at: Some(at as f64 * MS_PER_SECOND),
                auto_resume: false,
            })
        );
        assert!(!state.holds_slot(), "auch vor dem Haken kein Platz");
        assert_eq!(outbox.station_idle.as_deref(), Some("i"));
        assert!(outbox.restart_auto_resume.is_none());
    }

    #[test]
    fn only_a_master_message_since_the_pause_counts_for_the_pass() {
        use crate::db::{Database, session_inbox};
        let database = Database::open(std::path::Path::new(":memory:")).expect("Datenbank");
        let master = SessionRef {
            id: "m".to_owned(),
            number: 1,
            title: "Master".to_owned(),
        };
        database
            .with(|connection| {
                // Nur die Posteingangs-Abfrage ist von Belang, keine Session-Zeile.
                connection.execute_batch("PRAGMA foreign_keys = OFF")?;
                session_inbox::insert(connection, "s", &master, "alt", 0, 100.0)
            })
            .expect("einreihen");
        let counts = |sender: &str, since: f64| {
            database
                .with(|connection| session_inbox::has_from_since(connection, "s", sender, since))
                .expect("lesen")
        };
        // Eingereiht vor der Pause (Pausenbeginn 200): zählt nicht, die Pause des Benutzers bleibt.
        assert!(!counts("m", 200.0));
        assert!(counts("m", 100.0));
        assert!(!counts("x", 0.0));
    }

    /// Eine Registry mit pausierter Station `s` und ihrem Master `m` (echte Datenbank im Speicher);
    /// `paused_since` ist der Pausenbeginn der Station.
    fn registry_with_master(paused_since: Option<f64>) -> SessionRegistry {
        use crate::db::{Database, implementations};
        let database = Database::open(std::path::Path::new(":memory:")).expect("Datenbank");
        database
            .with(|connection| {
                connection.execute_batch("PRAGMA foreign_keys = OFF")?;
                let row = implementations::ImplementationRow {
                    id: "i".to_owned(),
                    project_id: Some("p".to_owned()),
                    sprint_id: None,
                    name: "Umsetzung".to_owned(),
                    source: String::new(),
                    created_by_session_id: None,
                    master_session_id: Some("m".to_owned()),
                    created_at: 1.0,
                    finished_at: None,
                    auto_start: false,
                    stop_after_current: false,
                    pending_change: None,
                    auto_resume: false,
                    cancelled_at: None,
                    pending_cancel: None,
                };
                implementations::insert(connection, &row, &[], &[])
            })
            .expect("Umsetzung");
        let registry = SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()));
        registry.add_station_session_for_test("s", "p", "i", SessionStatus::Paused);
        registry.add_session_for_test("m", "p", SessionStatus::Running);
        registry.get("s").expect("Station").lock().paused_since = paused_since;
        registry
    }

    fn master_writes(registry: &SessionRegistry, created_at: f64) {
        writes_from(registry, "m", created_at);
    }

    fn writes_from(registry: &SessionRegistry, sender_id: &str, created_at: f64) {
        let master = SessionRef {
            id: sender_id.to_owned(),
            number: 1,
            title: "Absender".to_owned(),
        };
        registry
            .database
            .with(|connection| {
                crate::db::session_inbox::insert(connection, "s", &master, "los", 0, created_at)
            })
            .expect("einreihen");
    }

    fn passes_message_of(registry: &SessionRegistry) -> bool {
        registry
            .waiters(1e12)
            .iter()
            .any(|waiter| waiter.entry.session_id.as_deref() == Some("s"))
    }

    #[test]
    fn the_pass_takes_a_master_message_queued_after_the_pause() {
        let registry = registry_with_master(Some(100.0));
        master_writes(&registry, 150.0);
        assert!(registry.master_message_waits(&registry.get("s").expect("Station")));
        assert!(passes_message_of(&registry));
    }

    #[test]
    fn a_master_message_queued_before_the_pause_leaves_the_users_pause_in_force() {
        let registry = registry_with_master(Some(200.0));
        master_writes(&registry, 150.0);
        assert!(!passes_message_of(&registry));
    }

    #[test]
    fn a_pause_without_a_start_takes_no_master_message() {
        let registry = registry_with_master(None);
        master_writes(&registry, 150.0);
        assert!(!passes_message_of(&registry));
    }

    /// Eine Registry mit der Umsetzung `i` im Vorhaben `p` (Master `m`, Session im Vorhaben
    /// `master_project`; `finished_at` und `cancelled_at` wie in der Datenbank, ein Abbruch setzt
    /// beide) und einer zweiten ruhenden Session `x` in `p`; beide haben eine Nachricht im Posteingang
    /// (echte Datenbank im Speicher).
    fn registry_with_message_to_master(
        master_project: &str,
        finished_at: Option<f64>,
        cancelled_at: Option<f64>,
    ) -> SessionRegistry {
        use crate::db::{Database, implementations, session_inbox};
        let database = Database::open(std::path::Path::new(":memory:")).expect("Datenbank");
        database
            .with(|connection| {
                connection.execute_batch("PRAGMA foreign_keys = OFF")?;
                let row = implementations::ImplementationRow {
                    id: "i".to_owned(),
                    project_id: Some("p".to_owned()),
                    sprint_id: None,
                    name: "Umsetzung".to_owned(),
                    source: String::new(),
                    created_by_session_id: None,
                    master_session_id: Some("m".to_owned()),
                    created_at: 1.0,
                    finished_at,
                    auto_start: false,
                    stop_after_current: false,
                    pending_change: None,
                    auto_resume: false,
                    cancelled_at,
                    pending_cancel: None,
                };
                implementations::insert(connection, &row, &[], &[])?;
                let sender = SessionRef {
                    id: "absender".to_owned(),
                    number: 9,
                    title: "Absender".to_owned(),
                };
                session_inbox::insert(connection, "m", &sender, "los", 0, 150.0)?;
                session_inbox::insert(connection, "x", &sender, "los", 0, 160.0)
            })
            .expect("Umsetzung und Nachrichten");
        let registry = SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()));
        registry.add_project_for_test("p", "Vorhaben");
        registry.add_project_for_test("q", "Anderes Vorhaben");
        registry.add_session_for_test("m", master_project, SessionStatus::Completed);
        registry.add_session_for_test("x", "p", SessionStatus::Completed);
        registry
    }

    /// Ob der Wartende dieser Session eine Nachricht an einen Master ist; `None`, wenn sie nicht wartet.
    fn master_message_of(registry: &SessionRegistry, session_id: &str) -> Option<bool> {
        registry
            .waiters(1e12)
            .iter()
            .find(|waiter| waiter.entry.session_id.as_deref() == Some(session_id))
            .map(|waiter| waiter.master)
    }

    #[test]
    fn a_message_to_the_master_of_an_open_implementation_in_its_project_counts_as_a_master_message()
    {
        let registry = registry_with_message_to_master("p", None, None);
        assert_eq!(master_message_of(&registry, "m"), Some(true));
        assert_eq!(
            master_message_of(&registry, "x"),
            Some(false),
            "eine Session, die kein Master ist"
        );
    }

    #[test]
    fn a_message_to_the_master_of_a_cancelled_implementation_does_not_count() {
        let registry = registry_with_message_to_master("p", Some(2.0), Some(2.0));
        assert_eq!(master_message_of(&registry, "m"), Some(false));
    }

    #[test]
    fn a_message_to_the_master_of_a_finished_implementation_does_not_count() {
        // Fertig, nicht abgebrochen: Der frühere Master behält keinen Vorrang.
        let registry = registry_with_message_to_master("p", Some(2.0), None);
        assert_eq!(master_message_of(&registry, "m"), Some(false));
    }

    #[test]
    fn a_message_to_a_master_outside_the_project_of_its_implementation_counts() {
        // Master ist eine Session-ID (`master_sessions`); das Vorhaben der Session spielt keine Rolle.
        let registry = registry_with_message_to_master("q", None, None);
        assert_eq!(master_message_of(&registry, "m"), Some(true));
    }

    #[test]
    fn a_due_resume_is_collected_without_any_further_event_and_is_a_master_waiter() {
        // V155: Der Zeitgeber löst nur einen Durchgang aus; der sammelt das fällige Fortsetzen selbst.
        let registry = registry_with_message_to_master("p", None, None);
        {
            let master = registry.get("m").expect("Master");
            let mut state = master.lock();
            state.status = SessionStatus::Paused;
            state.pause_reason = Some(PauseReason::Quota {
                resets_at: Some(1.0),
                auto_resume: true,
            });
        }
        let waiters = registry.waiters(1e12);
        let resume = waiters
            .iter()
            .find(|waiter| waiter.entry.session_id.as_deref() == Some("m"))
            .expect("fälliges Fortsetzen gesammelt");
        assert_eq!(resume.entry.kind, slots::QueueKind::Resume);
        assert!(resume.master, "ein Fortsetzen des Masters rückt vor");
        // Noch nicht fällig: kein Wartender.
        assert!(
            !registry
                .waiters(0.0)
                .iter()
                .any(|waiter| waiter.entry.session_id.as_deref() == Some("m"))
        );
    }

    #[test]
    fn the_pause_start_is_set_on_pausing_and_survives_the_reaper() {
        let mut state = state();
        let mut outbox = Outbox::default();
        state.set_status(&mut outbox, SessionStatus::Paused);
        let since = state.paused_since.expect("Pausenbeginn beim Wechsel");
        retire_idle_process(&mut state, &mut outbox);
        assert_eq!(state.idle_since, None);
        assert_eq!(
            state.paused_since,
            Some(since),
            "der Reaper löscht ihn nicht"
        );
        state.set_status(&mut outbox, SessionStatus::Running);
        assert_eq!(state.paused_since, None);
    }

    #[test]
    fn a_restored_paused_session_starts_its_pause_at_load_time() {
        let mut current = state();
        let mut outbox = Outbox::default();
        current.set_status(&mut outbox, SessionStatus::Running);
        let before = now_ms();
        // Aktiv beendet: kommt pausiert zurück, Pausenbeginn = Ladezeitpunkt, `idle_since` leer.
        let restored = SessionState::restored(&row_of_state(&current));
        assert_eq!(restored.status, SessionStatus::Paused);
        assert!(restored.paused_since.is_some_and(|since| since >= before));
        assert_eq!(restored.idle_since, None);
        // Nicht pausiert zurück: kein Pausenbeginn.
        current.set_status(&mut outbox, SessionStatus::Completed);
        assert_eq!(
            SessionState::restored(&row_of_state(&current)).paused_since,
            None
        );
    }

    #[test]
    fn a_message_of_another_session_since_the_pause_does_not_resume_the_station() {
        let registry = registry_with_master(Some(100.0));
        writes_from(&registry, "x", 150.0);
        assert!(!passes_message_of(&registry));
    }
    // Nachrichten über Referenzen (ADR 072).

    fn sender() -> SessionRef {
        SessionRef {
            id: "m".to_owned(),
            number: 3,
            title: "Master".to_owned(),
        }
    }

    /// Eine Session mit eigener Datenbank im Speicher samt Zeile in `sessions` (Fremdschlüssel).
    fn recipient(id: &str) -> Session {
        let database =
            Arc::new(crate::db::Database::open(Path::new(":memory:")).expect("Datenbank"));
        database
            .with(|connection| {
                connection.execute(
                    "INSERT INTO projects (id, name, created_at) VALUES ('p', 'V', 1.0)",
                    [],
                )?;
                for session in [id, "other"] {
                    connection.execute(
                        "INSERT INTO sessions (id, project_id, name, status, model, effort, mode, \
                             created_at, running_ms, context_used, context_window, has_agent_history) \
                         VALUES (?1, 'p', 'S', 'completed', 'opus', 'high', 'auto', 1.0, 0, 0, 0, 0)",
                        [session],
                    )?;
                }
                Ok(())
            })
            .expect("schreibbar");
        Session {
            id: id.to_owned(),
            project_id: Some("p".to_owned()),
            sprint_id: None,
            number: 1,
            workspace: PathBuf::new(),
            repositories: RwLock::new(Vec::new()),
            database,
            state: Mutex::new(state()),
            deleted: AtomicBool::new(false),
        }
    }

    fn read(session: &Session, as_session: &str, reference: &str) -> Result<Value, String> {
        session
            .database
            .with(|connection| {
                Ok(session_tools::read_reference(
                    connection, as_session, reference,
                ))
            })
            .expect("lesbar")
    }

    const THREE_LINES: &str = "[Nachricht von Session 3 „Master“, ID m]\nBetreff: Prüfe den Plan\nInhalt: msg-1 — lies ihn mit verwalter_read_message, bevor du handelst.";

    #[test]
    fn a_message_to_a_claude_session_goes_by_reference() {
        let session = recipient("s");
        let reference = Reference {
            subject: "Prüfe den Plan",
            note: None,
        };
        let by_claude = readable(Some(reference), OperatingMode::Claude);
        let text = session_tools::agent_message(&session, &sender(), "Der lange Inhalt", by_claude)
            .expect("zugestellt");
        assert_eq!(text, THREE_LINES);
        assert!(!text.contains("Der lange Inhalt"));
        let read = read(&session, "s", "msg-1").expect("Empfänger liest");
        assert_eq!(read["text"], "Der lange Inhalt");
        assert_eq!(read["subject"], "Prüfe den Plan");
        assert_eq!(read["from"]["id"], "m");
        assert_eq!(read["from"]["number"], 3);
        assert_eq!(read["reference"], "msg-1");
    }

    #[test]
    fn a_message_to_another_operating_mode_keeps_the_full_text() {
        let reference = Reference {
            subject: "Prüfe den Plan",
            note: None,
        };
        assert_eq!(readable(Some(reference), Provider::Codex), None);
        let session = recipient("s");
        let text = session_tools::agent_message(&session, &sender(), "Der lange Inhalt", None)
            .expect("zugestellt");
        assert_eq!(
            text,
            "[Nachricht von Session 3 „Master“, ID m]\n\nDer lange Inhalt"
        );
        assert_eq!(
            read(&session, "s", "msg-1"),
            Err("Unbekannte Referenz.".to_owned()),
            "ohne Referenz entsteht keine Zeile"
        );
    }

    #[test]
    fn the_first_message_of_a_station_keeps_the_skill_line_first() {
        let session = recipient("s");
        let text = session_tools::station_message(
            &session,
            &wake::sender(),
            "/role-rust-developer\nStation: Phase 1\nAuftrag: Brief",
            "Auftrag: Lane 1 · Umsetzung in „U“",
        )
        .expect("gebaut");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "/role-rust-developer");
        assert_eq!(
            lines[1],
            "[Nachricht von Session 0 „Verwalter“, ID verwalter]"
        );
        assert_eq!(lines[2], "Betreff: Auftrag: Lane 1 · Umsetzung in „U“");
        assert!(lines[3].starts_with("Inhalt: msg-1 — lies ihn mit verwalter_read_message"));
        assert_eq!(lines.len(), 4);
        let read = read(&session, "s", "msg-1").expect("liest");
        assert_eq!(read["text"], "Station: Phase 1\nAuftrag: Brief");
        // Ohne Skill: nur die drei Zeilen.
        let plain = session_tools::station_message(
            &session,
            &wake::sender(),
            "Station: Phase 2",
            "Auftrag: x",
        )
        .expect("ok");
        assert!(plain.starts_with("[Nachricht von Session 0"), "{plain}");
        assert_eq!(plain.lines().count(), 3);
    }

    #[test]
    fn the_first_message_of_a_station_keeps_the_full_text_in_another_operating_mode() {
        let session = recipient("s");
        let sender = wake::sender();
        let text = "/role-rust-developer\nStation: Phase 1";
        let sent = station_agent_text(&session, text, Some(("Auftrag", &sender)), Provider::Codex)
            .expect("gebaut");
        assert_eq!(sent, text);
        assert_eq!(
            read(&session, "s", "msg-1"),
            Err("Unbekannte Referenz.".to_owned()),
            "ohne Referenz entsteht keine Zeile"
        );
        let by_claude = station_agent_text(
            &session,
            text,
            Some(("Auftrag", &sender)),
            OperatingMode::Claude,
        )
        .expect("gebaut");
        assert!(by_claude.starts_with("/role-rust-developer\n[Nachricht von Session 0"));
    }

    #[test]
    fn claude_and_endpoint_sessions_get_the_session_tools_and_codex_does_not() {
        assert!(has_session_tools(&Provider::Claude));
        assert!(has_session_tools(&Provider::Endpoint(an_endpoint_choice())));
        assert!(!has_session_tools(&Provider::Codex));
    }

    #[test]
    fn a_message_to_an_endpoint_session_goes_by_reference_like_one_to_claude() {
        let session = recipient("s");
        let reference = Reference {
            subject: "Prüfe den Plan",
            note: None,
        };
        let by_endpoint = readable(Some(reference), Provider::Endpoint(an_endpoint_choice()));
        assert!(by_endpoint.is_some());
        let text =
            session_tools::agent_message(&session, &sender(), "Der lange Inhalt", by_endpoint)
                .expect("zugestellt");
        assert_eq!(text, THREE_LINES);
        let read = read(&session, "s", "msg-1").expect("Empfänger liest");
        assert_eq!(read["text"], "Der lange Inhalt");
    }

    #[test]
    fn the_first_message_of_a_station_on_an_endpoint_goes_by_reference_like_on_claude() {
        let session = recipient("s");
        let sender = wake::sender();
        let text = "/role-rust-developer\nStation: Phase 1";
        let by_endpoint = station_agent_text(
            &session,
            text,
            Some(("Auftrag", &sender)),
            Provider::Endpoint(an_endpoint_choice()),
        )
        .expect("gebaut");
        assert!(by_endpoint.starts_with("/role-rust-developer\n[Nachricht von Session 0"));
    }

    #[test]
    fn a_return_with_a_subject_becomes_a_reference_and_without_one_stays_direct() {
        assert_eq!(
            implementation::return_reference(Some("Randfall fehlt")),
            Some(Reference {
                subject: "Randfall fehlt",
                note: None
            })
        );
        assert_eq!(implementation::return_reference(None), None);
        let master =
            implementation::return_sender(Some(crate::implementation::master::MasterRef {
                id: "m".to_owned(),
                number: 3,
                title: "Master".to_owned(),
            }));
        assert_eq!((master.id.as_str(), master.number), ("m", 3));
        assert_eq!(implementation::return_sender(None).id, "verwalter");
    }

    #[test]
    fn a_queued_message_keeps_its_subject_until_delivery() {
        let session = recipient("s");
        session
            .database
            .with(|connection| {
                session_inbox::insert_referenced(
                    connection,
                    "s",
                    &sender(),
                    "Der lange Inhalt",
                    0,
                    10.0,
                    Some(Reference {
                        subject: "Prüfe den Plan",
                        note: None,
                    }),
                )?;
                session_inbox::insert(connection, "s", &sender(), "direkt", 0, 11.0)
            })
            .expect("einreihen");
        let row = session
            .database
            .with(|connection| session_inbox::oldest(connection, "s"))
            .expect("lesen")
            .expect("wartet");
        assert_eq!(row.subject.as_deref(), Some("Prüfe den Plan"));
        assert_eq!(row.note, None);
        let reference = row.subject.as_deref().map(|subject: &str| Reference {
            subject,
            note: row.note.as_deref(),
        });
        let text = session_tools::agent_message(&session, &row.sender, &row.text, reference)
            .expect("zugestellt");
        assert_eq!(
            text, THREE_LINES,
            "dieselbe Form wie beim direkten Zustellen"
        );
        // Eine Nachricht ohne Betreff bleibt direkt.
        let next = session
            .database
            .with(|connection| {
                session_inbox::delete(connection, row.id)?;
                session_inbox::oldest(connection, "s")
            })
            .expect("lesen")
            .expect("wartet");
        assert_eq!(next.subject, None);
    }

    #[test]
    fn open_session_sends_its_first_message_by_reference() {
        // Die erste Nachricht samt TL;DR des Vorhabens ist der Inhalt; der Agent bekommt nur die Zeilen.
        let session = recipient("s");
        let with_tldr = "Kurzfassung des Vorhabens: …\n\nErste Nachricht";
        let text = session_tools::agent_message(
            &session,
            &sender(),
            with_tldr,
            Some(Reference {
                subject: "Prüfe den Plan",
                note: None,
            }),
        )
        .expect("zugestellt");
        assert_eq!(text, THREE_LINES);
        assert_eq!(
            read(&session, "s", "msg-1").expect("liest")["text"],
            with_tldr
        );
    }

    #[test]
    fn a_return_of_the_master_goes_by_reference() {
        let session = recipient("s");
        let returned =
            "Dein Master gibt deine Meldung zurück: Teste auch den Randfall. Arbeite weiter.";
        let text = session_tools::agent_message(
            &session,
            &sender(),
            returned,
            Some(Reference {
                subject: "Randfall fehlt",
                note: None,
            }),
        )
        .expect("zugestellt");
        assert!(
            text.starts_with("[Nachricht von Session 3 „Master“, ID m]\nBetreff: Randfall fehlt\n")
        );
        assert!(!text.contains("Randfall."));
        assert_eq!(
            read(&session, "s", "msg-1").expect("liest")["text"],
            returned
        );
    }

    fn facts() -> wake::WakeFacts {
        wake::WakeFacts {
            implementation: "U".to_owned(),
            lane: "147.1".to_owned(),
            stage: "Umsetzung".to_owned(),
            text: "Fertig und grün".to_owned(),
            note: "Alles getan.\nZweite Zeile der Notiz.".to_owned(),
        }
    }

    fn event_reported(fix_needed: bool) -> wake::WakeEvent {
        wake::WakeEvent::Reported {
            station_id: "st".to_owned(),
            returns: 0,
            turn: 1,
            fix_needed,
        }
    }

    #[test]
    fn the_reported_wake_text_references_only_the_note() {
        for fix_needed in [false, true] {
            let session = recipient("s");
            let facts = facts();
            let event = event_reported(fix_needed);
            let full = wake::decide(&event, &facts, true, &mut Default::default()).expect("Text");
            let (subject, note) = wake::note_reference(&event, &facts).expect("Referenz");
            assert_eq!(subject, "Fertig und grün");
            let text = session_tools::agent_message(
                &session,
                &wake::sender(),
                &full,
                Some(Reference {
                    subject: &subject,
                    note: Some(note),
                }),
            )
            .expect("zugestellt");
            assert!(
                text.contains("Notiz: msg-1 (lies sie mit verwalter_read_message)"),
                "{text}"
            );
            assert!(!text.contains("Alles getan"), "{text}");
            assert!(!text.contains("Notiz: „"), "{text}");
            // Der übrige Text bleibt, bis auf die Notiz Wort für Wort.
            let rest = full.replace(&wake::note_fragment(note), "");
            for part in rest.split("  ").flat_map(|chunk: &str| chunk.split(" · ")) {
                assert!(
                    text.contains(part.trim()) || part.trim().is_empty(),
                    "{part}"
                );
            }
            assert!(text.contains("Betreff: „Fertig und grün“"), "{text}");
            let read = read(&session, "s", "msg-1").expect("liest");
            assert_eq!(read["text"], "Alles getan.\nZweite Zeile der Notiz.");
            assert_eq!(read["subject"], "Fertig und grün");
            assert_eq!(read["from"]["id"], "verwalter");
        }
    }

    #[test]
    fn fixed_texts_stay_direct() {
        let facts = facts();
        let events = [
            wake::WakeEvent::Finished {
                station_id: "st".to_owned(),
            },
            wake::WakeEvent::Unreported {
                station_id: "st".to_owned(),
                returns: 0,
                turn: 1,
            },
            wake::WakeEvent::Failed {
                station_id: "st".to_owned(),
                returns: 0,
                turn: 1,
                stopped: false,
                reason: None,
            },
            wake::WakeEvent::Failed {
                station_id: "st".to_owned(),
                returns: 0,
                turn: 1,
                stopped: true,
                reason: None,
            },
            wake::WakeEvent::Interrupted {
                station_id: "st".to_owned(),
                returns: 0,
                session: "Session #2, ID x".to_owned(),
            },
            wake::WakeEvent::Asking {
                station_id: "st".to_owned(),
                request_id: "r".to_owned(),
            },
        ];
        for event in &events {
            assert!(
                wake::note_reference(event, &facts).is_none(),
                "{event:?} bleibt direkt"
            );
        }
        // Nur „Gemeldet“ mit einer Notiz; ohne Notiz bleibt auch das direkt.
        let mut empty = facts.clone();
        empty.note = "  ".to_owned();
        assert!(wake::note_reference(&event_reported(false), &empty).is_none());
        // Ohne Betreff geht keine Referenz hinaus: der neue Master, „Mach weiter.“ und der Neustart
        // sind feste Texte des Verwalters ohne `subject`.
        assert_eq!(
            session_tools::agent_message(&recipient("s"), &wake::sender(), "Mach weiter.", None)
                .expect("ok"),
            "[Nachricht von Session 0 „Verwalter“, ID verwalter]\n\nMach weiter."
        );
    }

    #[test]
    fn only_the_recipient_reads_a_reference() {
        let session = recipient("s");
        session_tools::agent_message(
            &session,
            &sender(),
            "Geheim",
            Some(Reference {
                subject: "B",
                note: None,
            }),
        )
        .expect("zugestellt");
        assert_eq!(
            read(&session, "s", "msg-1").expect("Empfänger")["text"],
            "Geheim"
        );
        assert_eq!(
            read(&session, "other", "msg-1"),
            Err("Unbekannte Referenz.".to_owned())
        );
    }

    #[test]
    fn an_unknown_or_deleted_reference_is_refused() {
        let session = recipient("s");
        session_tools::agent_message(
            &session,
            &sender(),
            "Inhalt",
            Some(Reference {
                subject: "B",
                note: None,
            }),
        )
        .expect("zugestellt");
        for wrong in [
            "msg-99",
            "msg-",
            "msg-x",
            "msg--1",
            "1",
            "",
            "MSG-1",
            "msg-1 oder 2",
        ] {
            assert_eq!(
                read(&session, "s", wrong),
                Err("Unbekannte Referenz.".to_owned()),
                "{wrong:?}"
            );
        }
        session
            .database
            .with(|connection| {
                connection.execute("DELETE FROM sessions WHERE id = 's'", [])?;
                Ok(())
            })
            .expect("löschen");
        assert_eq!(
            read(&session, "s", "msg-1"),
            Err("Unbekannte Referenz.".to_owned())
        );
    }

    #[test]
    fn messages_are_deleted_with_the_recipient_session() {
        let session = recipient("s");
        for id in ["s", "other"] {
            let target = Session {
                id: id.to_owned(),
                ..recipient_like(&session)
            };
            session_tools::agent_message(
                &target,
                &sender(),
                "Inhalt",
                Some(Reference {
                    subject: "B",
                    note: None,
                }),
            )
            .expect("zugestellt");
        }
        let count = |session: &Session| -> i64 {
            session
                .database
                .with(|connection| {
                    Ok(connection.query_row(
                        "SELECT COUNT(*) FROM session_messages",
                        [],
                        |row| row.get(0),
                    )?)
                })
                .expect("zählen")
        };
        assert_eq!(count(&session), 2);
        session
            .database
            .with(|connection| {
                connection.execute("DELETE FROM sessions WHERE id = 's'", [])?;
                Ok(())
            })
            .expect("löschen");
        assert_eq!(
            count(&session),
            1,
            "nur die Zeile des anderen Empfängers bleibt"
        );
    }

    /// Dieselbe Datenbank, anderer Empfänger.
    fn recipient_like(session: &Session) -> Session {
        Session {
            id: String::new(),
            project_id: Some("p".to_owned()),
            sprint_id: None,
            number: 1,
            workspace: PathBuf::new(),
            repositories: RwLock::new(Vec::new()),
            database: Arc::clone(&session.database),
            state: Mutex::new(state()),
            deleted: AtomicBool::new(false),
        }
    }

    #[test]
    fn subject_is_required_single_line_and_at_most_120_characters() {
        use crate::mcp_access::tools::ToolSet;
        use crate::session_tools::tools::{
            MAX_SUBJECT_CHARS, SEND_MESSAGE, SessionTools, check_subject,
        };
        assert_eq!(
            check_subject("  Plan prüfen  "),
            Ok("Plan prüfen".to_owned())
        );
        assert_eq!(check_subject(""), Err("Der Betreff ist leer.".to_owned()));
        assert_eq!(
            check_subject("  \t"),
            Err("Der Betreff ist leer.".to_owned())
        );
        assert_eq!(
            check_subject("Zwei\nZeilen"),
            Err("Der Betreff darf nur eine Zeile haben.".to_owned())
        );
        assert_eq!(
            check_subject(&"ä".repeat(MAX_SUBJECT_CHARS)),
            Ok("ä".repeat(MAX_SUBJECT_CHARS))
        );
        assert_eq!(
            check_subject(&"ä".repeat(MAX_SUBJECT_CHARS + 1)),
            Err("Der Betreff ist zu lang: höchstens 120 Zeichen.".to_owned())
        );
        // Pflicht im Schema der Nachricht (`verwalter_open_session` gibt es seit ADR 076 nicht mehr).
        for spec in SessionTools.tools() {
            if spec.name == SEND_MESSAGE {
                let required = spec.input_schema["required"].to_string();
                assert!(
                    required.contains("\"subject\""),
                    "{}: {required}",
                    spec.name
                );
                assert_eq!(spec.input_schema["properties"]["subject"]["maxLength"], 120);
            }
        }
        // Das Werkzeug des Masters nennt ihn für `return`.
        let review = crate::implementation::tools::ImplementationTools
            .tools()
            .into_iter()
            .find(|spec| spec.name == "implementation_review_station")
            .expect("Werkzeug");
        assert_eq!(
            review.input_schema["properties"]["subject"]["maxLength"],
            120
        );
    }

    #[test]
    fn read_message_is_allowed_in_side_questions() {
        use crate::session_tools::tools::{
            GET_SESSIONS, GET_TLDR, READ_MESSAGE, SEND_MESSAGE, is_read_only,
        };
        assert!(is_read_only(READ_MESSAGE));
        assert!(is_read_only(GET_SESSIONS));
        for name in [SEND_MESSAGE, GET_TLDR] {
            assert!(!is_read_only(name), "{name}");
        }
    }

    #[test]
    fn the_chat_keeps_the_full_text_and_shows_the_subject() {
        let mut state = state();
        let mut outbox = Outbox::default();
        state.push_session_message(
            &mut outbox,
            "Der ganze lange Text",
            &sender(),
            Some("Betreff"),
        );
        state.push_session_message(&mut outbox, "Ohne", &sender(), None);
        let ChatEntry::SessionMessage { text, subject, .. } = &state.entries[0] else {
            panic!("keine Nachricht");
        };
        assert_eq!(text, "Der ganze lange Text");
        assert_eq!(subject.as_deref(), Some("Betreff"));
        let ChatEntry::SessionMessage { subject, .. } = &state.entries[1] else {
            panic!("keine Nachricht");
        };
        assert_eq!(*subject, None);
    }

    #[test]
    fn a_database_of_version_31_migrates_to_the_messages_table() {
        let mut connection = rusqlite::Connection::open_in_memory().expect("Datenbank");
        for script in crate::db::migrations::first(31) {
            connection.execute_batch(script).expect("alte Migration");
        }
        connection
            .execute_batch(
                "PRAGMA user_version = 31; \
                 INSERT INTO projects (id, name, created_at) VALUES ('p', 'V', 1.0); \
                 INSERT INTO sessions (id, project_id, name, status, model, effort, mode, created_at, \
                     running_ms, context_used, context_window, has_agent_history) \
                 VALUES ('s', 'p', 'S', 'completed', 'opus', 'high', 'auto', 1.0, 0, 0, 0, 0); \
                 INSERT INTO session_inbox (session_id, sender_id, sender_number, sender_title, text, \
                     chain, created_at) VALUES ('s', 'm', 1, 'M', 'wartet', 0, 1.0);",
            )
            .expect("Bestand");
        crate::db::migrations::run(&mut connection).expect("wandert");
        let version: u32 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("Version");
        assert_eq!(version, crate::db::migrations::LATEST);
        let (text, subject): (String, Option<String>) = connection
            .query_row("SELECT text, subject FROM session_inbox", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .expect("Zeile bleibt");
        assert_eq!((text.as_str(), subject), ("wartet", None));
        connection
            .execute(
                "INSERT INTO session_messages (recipient_id, sender_id, sender_number, sender_title, \
                     subject, text, created_at) VALUES ('s', 'm', 1, 'M', 'B', 'T', 1.0)",
                [],
            )
            .expect("neue Tabelle");
    }

    // Neue Sessions nehmen die Einstellungen (Taiga 47).

    fn defaults_of(
        model: ModelId,
        effort: Effort,
        codex: Option<&str>,
    ) -> settings::model::Settings {
        let mut settings = settings::load(
            &crate::db::Database::open(Path::new(":memory:")).expect("Datenbank im Speicher"),
        )
        .expect("Standardwerte");
        settings.default_model = model;
        settings.default_effort = effort;
        settings.default_codex_model = codex.map(str::to_owned);
        settings
    }

    #[test]
    fn rule_1_a_new_session_takes_model_and_effort_from_the_settings() {
        let settings = defaults_of(ModelId::Opus, Effort::Xhigh, None);
        let (model, _, effort) = new_session_defaults(&settings, None);
        assert_eq!((model, effort), (ModelId::Opus, Effort::Xhigh));
    }

    #[test]
    fn rule_2_an_explicit_model_wins() {
        let settings = defaults_of(ModelId::Opus, Effort::Xhigh, None);
        let (model, _, _) = new_session_defaults(&settings, Some(ModelId::Haiku));
        assert_eq!(model, ModelId::Haiku);
    }

    #[test]
    fn rule_3_the_effort_comes_from_the_settings_even_with_an_explicit_model() {
        let settings = defaults_of(ModelId::Opus, Effort::Xhigh, None);
        let (_, _, effort) = new_session_defaults(&settings, Some(ModelId::Sonnet));
        assert_eq!(effort, Effort::Xhigh);
    }

    #[test]
    fn rule_5_the_codex_model_comes_from_the_settings_and_none_stays_the_codex_default() {
        let set = defaults_of(ModelId::Opus, Effort::High, Some("gpt-5-codex"));
        assert_eq!(
            new_session_defaults(&set, None).1.as_deref(),
            Some("gpt-5-codex")
        );
        let unset = defaults_of(ModelId::Opus, Effort::High, None);
        assert_eq!(new_session_defaults(&unset, None).1, None);
    }

    /// Ein Vorhaben `p` mit einer Session `#1` auf `haiku`, `low`, `manual`, `codex-alt`, in der
    /// Datenbank und in der Registry; die Einstellungen stehen auf `opus`, `xhigh`, `gpt-neu`.
    fn registry_with_old_session(status: SessionStatus) -> SessionRegistry {
        use crate::settings::model::SettingsChange;
        let database = crate::db::Database::open(Path::new(":memory:")).expect("Datenbank");
        database
            .with(|connection| {
                connection.execute(
                    "INSERT INTO projects (id, name, created_at) VALUES ('p', 'Vorhaben', 1.0)",
                    [],
                )?;
                Ok(())
            })
            .expect("Vorhaben");
        settings::update(
            &database,
            SettingsChange::DefaultModel {
                value: ModelId::Opus,
            },
        )
        .expect("Modell");
        settings::update(
            &database,
            SettingsChange::DefaultMode {
                mode: Mode::Auto,
                effort: Effort::Xhigh,
            },
        )
        .expect("Modus");
        settings::update(
            &database,
            SettingsChange::DefaultCodexModel {
                value: Some("gpt-neu".to_owned()),
            },
        )
        .expect("Codex-Modell");
        let registry = SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()));
        registry.add_session_for_test("old", "p", status);
        {
            let old = registry.get("old").expect("Session");
            let mut state = old.lock();
            state.model = ModelId::Haiku;
            state.effort = Effort::Low;
            state.mode = Mode::Manual;
            state.codex_model = Some("codex-alt".to_owned());
        }
        registry
    }

    #[test]
    fn rules_1_4_and_5_a_fresh_session_takes_the_settings_and_inherits_only_the_mode() {
        let registry = registry_with_old_session(SessionStatus::Completed);
        let created = registry.create_fresh_in_project("p").expect("angelegt");
        let state = registry.get(&created.id).expect("Session");
        let state = state.lock();
        assert_eq!(state.model, ModelId::Opus, "Regel 1: Modell");
        assert_eq!(state.effort, Effort::Xhigh, "Regel 1: Denkaufwand");
        assert_eq!(state.mode, Mode::Manual, "Regel 4: Modus geerbt");
        assert_eq!(state.codex_model.as_deref(), Some("gpt-neu"), "Regel 5");
    }

    #[test]
    fn rule_6_existing_sessions_stay_untouched() {
        let registry = registry_with_old_session(SessionStatus::Completed);
        registry.create_fresh_in_project("p").expect("angelegt");
        let old = registry.get("old").expect("Session");
        let old = old.lock();
        assert_eq!(
            (old.model, old.effort, old.mode),
            (ModelId::Haiku, Effort::Low, Mode::Manual)
        );
        assert_eq!(old.codex_model.as_deref(), Some("codex-alt"));
    }

    #[test]
    fn rule_6_a_waiting_empty_session_is_returned_unchanged() {
        let registry = registry_with_old_session(SessionStatus::New);
        let summary = registry.create_in_project("p").expect("zurück");
        assert_eq!(summary.id, "old");
        assert_eq!(
            (summary.model, summary.effort),
            (ModelId::Haiku, Effort::Low)
        );
        assert_eq!(registry.project_members("p").len(), 1, "keine neue Session");
    }

    #[test]
    fn a_deleted_session_sends_no_changed_summary() {
        let session = Session {
            id: "s".to_owned(),
            project_id: Some("p".to_owned()),
            sprint_id: None,
            number: 1,
            workspace: PathBuf::new(),
            repositories: RwLock::new(Vec::new()),
            database: Arc::new(
                crate::db::Database::open(Path::new(":memory:")).expect("Datenbank im Speicher"),
            ),
            state: Mutex::new(state()),
            deleted: AtomicBool::new(false),
        };
        let dirty = Outbox {
            summary_dirty: true,
            ..Outbox::default()
        };
        let state = session.lock();
        assert!(changed_summary(&session, &state, &dirty).is_some());
        assert!(changed_summary(&session, &state, &Outbox::default()).is_none());
        session.deleted.store(true, Ordering::SeqCst);
        assert!(
            changed_summary(&session, &state, &dirty).is_none(),
            "gelöscht: kein Ereignis, auch nicht über eine geänderte Zusammenfassung"
        );
    }

    /// V98 (ADR 074): Im Claude-Betrieb entscheidet allein das Transkript im Ordner des
    /// Arbeitsverzeichnisses; nicht lesbar heißt `has_agent_history`.
    #[test]
    fn start_choice_resumes_a_claude_session_exactly_when_its_folder_has_the_transcript() {
        let resume = StartChoice {
            resume: true,
            history_lost: false,
        };
        let fresh = StartChoice {
            resume: false,
            history_lost: false,
        };
        let fresh_with_notice = StartChoice {
            resume: false,
            history_lost: true,
        };
        // Transkript da, `system/init` kam nie an: sonst „Session ID … is already in use“.
        assert_eq!(start_choice(true, false, Some(true)), resume);
        assert_eq!(start_choice(true, true, Some(true)), resume);
        // Verlauf, aber kein Transkript in diesem Ordner (auch: nur in einem anderen Ordner).
        assert_eq!(start_choice(true, true, Some(false)), fresh_with_notice);
        assert_eq!(start_choice(true, false, Some(false)), fresh);
        // `projects` nicht lesbar: `has_agent_history` wie bisher.
        assert_eq!(start_choice(true, true, None), resume);
        assert_eq!(start_choice(true, false, None), fresh);
        // Codex und der eigene Agent bleiben bei Verlauf und Transkript.
        assert_eq!(start_choice(false, false, Some(true)), fresh);
        assert_eq!(start_choice(false, true, Some(true)), resume);
        assert_eq!(start_choice(false, true, Some(false)), fresh_with_notice);
    }

    #[test]
    fn project_folder_matches_the_cli_also_for_long_paths() {
        assert_eq!(
            locate::project_folder(Path::new(
                "/home/srechenberger/.verwalter/workspaces/82166188"
            )),
            "-home-srechenberger--verwalter-workspaces-82166188"
        );
        // Je UTF-16-Einheit ein Zeichen: „Ä“ ein `-`, der Krebs (Ersatzpaar) zwei.
        assert_eq!(
            locate::project_folder(Path::new("/a/Ärger 🦀")),
            "-a--rger---"
        );
        // Über 200 Zeichen: Kürzung und Hash, Wert aus den Funktionen der Kommandozeile 2.1.296.
        let long = format!(
            "/home/srechenberger/.verwalter/workspaces/{}/Vorhaben-Ärger 🦀/{}",
            "x".repeat(120),
            "y".repeat(60)
        );
        assert_eq!(
            locate::project_folder(Path::new(&long)),
            format!(
                "-home-srechenberger--verwalter-workspaces-{}-Vorhaben--rger----{}-w95gpt",
                "x".repeat(120),
                "y".repeat(19)
            )
        );
    }

    #[test]
    fn transcript_in_counts_only_the_folder_of_the_working_directory() {
        let base = std::env::temp_dir().join(format!("verwalter-v98-{}", uuid::Uuid::new_v4()));
        let cwd = std::env::temp_dir();
        let id = "11111111-2222-3333-4444-555555555555";
        // Ohne `projects`: nicht lesbar.
        assert_eq!(locate::transcript_in(&base, id, &cwd), None);
        let other = base.join("projects").join("-anderer-Ordner");
        fs::create_dir_all(&other).expect("Ordner anlegbar");
        fs::write(other.join(format!("{id}.jsonl")), "{}").expect("Transkript schreibbar");
        assert_eq!(locate::transcript_in(&base, id, &cwd), Some(false));
        // Wie `locate::real_dir`: unter Unix ohne symbolische Links, unter Windows unverändert.
        let real_cwd = if cfg!(unix) {
            fs::canonicalize(&cwd).unwrap_or(cwd.clone())
        } else {
            cwd.clone()
        };
        let own = base
            .join("projects")
            .join(locate::project_folder(&real_cwd));
        fs::create_dir_all(&own).expect("Ordner anlegbar");
        fs::write(own.join(format!("{id}.jsonl")), "{}").expect("Transkript schreibbar");
        assert_eq!(locate::transcript_in(&base, id, &cwd), Some(true));
        let _ = fs::remove_dir_all(&base);
    }

    /// Prozessgruppen (ADR 074): nur eigene Wegwerf-Prozesse.
    #[cfg(unix)]
    mod groups {
        use std::process::Stdio;
        use std::sync::mpsc;

        use super::*;
        use crate::agents::claude::process::{self, ProcessOutput};
        use crate::processes::tests::groups::{clean_up, gone};

        /// Startet `script` als Agentenprozess; die erste Zeile seiner Ausgabe ist die PID seines
        /// Kindes `sleep 300`, das stdout erbt und den Anführer damit uneingesammelt hält.
        fn agent(script: &str) -> (Arc<ClaudeProcess>, u32) {
            let mut command = crate::processes::command("sh");
            command
                .args(["-c", script])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let (sender, receiver) = mpsc::channel::<String>();
            let sender = Mutex::new(sender);
            let process = process::start(command, move |output: ProcessOutput| {
                if let ProcessOutput::Line(line) = output {
                    let _ = lock_sender(&sender).send(line);
                }
            })
            .expect("Wegwerf-Agent startet");
            let line = receiver
                .recv_timeout(Duration::from_secs(5))
                .expect("PID des Kindes kommt");
            (
                Arc::new(process),
                line.trim().parse().expect("PID ist eine Zahl"),
            )
        }

        fn lock_sender(
            sender: &Mutex<mpsc::Sender<String>>,
        ) -> MutexGuard<'_, mpsc::Sender<String>> {
            sender.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// Die Frist im Test.
        const GRACE: Duration = Duration::from_millis(100);

        /// Wartet die Frist ab und gibt dem Abschuss Zeit; `process` bleibt gehalten.
        fn after_grace() {
            thread::sleep(GRACE + Duration::from_millis(200));
        }

        #[test]
        fn retire_process_ends_the_group_of_an_agent_that_ignores_stdin() {
            let (agent, child) = agent("sleep 300 & echo $!; exec sleep 300");
            let leader = agent.pid();
            retire_process_after(Arc::clone(&agent), GRACE);
            after_grace();
            let child_gone = gone(child);
            let leader_gone = gone(leader);
            if !child_gone {
                clean_up(child);
            }
            if !leader_gone {
                clean_up(leader);
            }
            assert!(child_gone, "das Kind lebt noch");
            assert!(leader_gone, "der Agent lebt noch");
        }

        #[test]
        fn retire_process_ends_the_group_even_if_the_agent_exits_by_itself() {
            // Ohne stdin endet `read` und mit ihm der Agent in der Frist; sein Kind läuft weiter.
            let (agent, child) = agent("sleep 300 & echo $!; read line");
            retire_process_after(Arc::clone(&agent), GRACE);
            after_grace();
            let child_gone = gone(child);
            if !child_gone {
                clean_up(child);
            }
            assert!(child_gone, "das Kind lebt nach dem Ende des Agenten noch");
        }

        /// V195: Nach der Frist kommt erst SIGTERM, dann SIGKILL; Übersetzer und eigener Agent
        /// räumen in der Zeit ihre verschachtelten Gruppen ab.
        #[test]
        fn retire_process_sends_sigterm_before_sigkill() {
            let marker =
                std::env::temp_dir().join(format!("verwalter-v195-{}", uuid::Uuid::new_v4()));
            let script = format!(
                "trap 'echo term > \"{}\"; exit 0' TERM; sleep 300 & echo $!; while :; do sleep 1; done",
                marker.display()
            );
            let (agent, child) = agent(&script);
            let leader = agent.pid();
            retire_process_after(Arc::clone(&agent), GRACE);
            let deadline = std::time::Instant::now() + GRACE + Duration::from_secs(3);
            while !marker.exists() && std::time::Instant::now() < deadline {
                thread::sleep(Duration::from_millis(20));
            }
            let terminated = marker.exists();
            let child_gone = gone(child);
            let leader_gone = gone(leader);
            if !child_gone {
                clean_up(child);
            }
            if !leader_gone {
                clean_up(leader);
            }
            let _ = fs::remove_file(&marker);
            assert!(terminated, "der Agent bekam kein SIGTERM vor dem SIGKILL");
            assert!(child_gone, "das Kind lebt noch");
            assert!(leader_gone, "der Agent lebt noch");
        }

        #[test]
        fn stop_terminates_then_kills_agents_that_ignore_sigterm() {
            let (polite, polite_child) = agent("sleep 300 & echo $!; exec sleep 300");
            let (stubborn, stubborn_child) =
                agent("trap '' TERM; sleep 300 & echo $!; while :; do sleep 1; done");
            let started = std::time::Instant::now();
            process::stop(&[&polite, &stubborn], Duration::from_millis(300));
            let waited = started.elapsed();
            let mut all_gone = true;
            for pid in [polite_child, polite.pid(), stubborn_child, stubborn.pid()] {
                if !gone(pid) {
                    all_gone = false;
                    clean_up(pid);
                }
            }
            assert!(all_gone, "ein Prozess lebt noch");
            assert!(waited < Duration::from_secs(1), "gewartet: {waited:?}");
        }

        /// App-Ende: Das Beenden über `stop` ist kein Absturz der Session; der Handler erfährt
        /// nichts mehr, weder `Exited` noch die Zeilen, die der Agent beim SIGTERM noch schreibt.
        #[test]
        fn stop_reports_neither_exit_nor_lines_to_the_handler() {
            let mut command = crate::processes::command("sh");
            command
                .args([
                    "-c",
                    "trap 'echo bye; echo bye >&2; exit 3' TERM; sleep 300 & echo $!; wait",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let (sender, receiver) = mpsc::channel::<ProcessOutput>();
            let sender = Mutex::new(sender);
            let agent = process::start(command, move |output: ProcessOutput| {
                let _ = sender
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .send(output);
            })
            .expect("Wegwerf-Agent startet");
            let child: u32 = match receiver.recv_timeout(Duration::from_secs(5)) {
                Ok(ProcessOutput::Line(line)) => line.trim().parse().expect("PID ist eine Zahl"),
                other => panic!("erwartet die PID des Kindes, kam: {other:?}"),
            };
            process::stop(&[&agent], Duration::from_secs(2));
            let after_stop = receiver.recv_timeout(Duration::from_secs(1));
            let leader = agent.pid();
            if !gone(child) {
                clean_up(child);
            }
            if !gone(leader) {
                clean_up(leader);
            }
            assert!(after_stop.is_err(), "nach `stop` kam noch: {after_stop:?}");
        }

        /// V72: Die Annahme einer ruhenden Station gibt ihren Agenten frei.
        #[test]
        fn release_agent_retires_a_resting_station_like_the_reaper() {
            let (agent, child) = agent("sleep 300 & echo $!; exec sleep 300");
            let leader = agent.pid();
            let mut state = state();
            let mut outbox = Outbox::default();
            state.process = Some(Arc::clone(&agent));
            state.status = SessionStatus::Completed;
            state.release_agent(&mut outbox);
            let released = state.process.is_none() && outbox.retire;
            if let Some(retired) = outbox.process.take().filter(|_| released) {
                retire_process_after(retired, GRACE);
                after_grace();
            }
            let leader_gone = released && gone(leader);
            // Ein roter Lauf räumt seine eigenen Prozesse ab, bevor er scheitert.
            agent.kill();
            for pid in [child, leader] {
                if !gone(pid) {
                    clean_up(pid);
                }
            }
            assert!(
                released,
                "die Session gibt den Prozess nicht an `retire_process`"
            );
            assert!(leader_gone, "der Agent lebt noch");
        }

        /// V72, Gegenfall: Mit laufender Hintergrundarbeit behält die Station ihren Agenten.
        #[test]
        fn release_agent_keeps_the_agent_while_background_work_runs() {
            let (agent, child) = agent("sleep 300 & echo $!; exec sleep 300");
            let leader = agent.pid();
            let mut state = state();
            let mut outbox = Outbox::default();
            state.process = Some(Arc::clone(&agent));
            state.status = SessionStatus::Completed;
            state.start_background(
                &mut outbox,
                "b1".to_owned(),
                "t1".to_owned(),
                BackgroundKind::Process,
                "Dev-Server".to_owned(),
                None,
            );
            state.release_agent(&mut outbox);
            let kept = state.process.is_some() && !outbox.retire;
            agent.kill();
            for pid in [child, leader] {
                if !gone(pid) {
                    clean_up(pid);
                }
            }
            assert!(kept, "der Agent wurde trotz Hintergrundarbeit beendet");
        }
    }

    // Ab hier Taiga-Story 190: eigene Nachrichten warten auf einen Platz.

    /// Eine Registry mit einem Platz, den `anderer` belegt, und der ruhenden Session `q` mit eigenem
    /// Workspace und Zwischenordner unter `base`.
    fn registry_with_full_limit(base: &Path) -> (SessionRegistry, Arc<Session>) {
        let registry = registry_with_one_slot();
        registry.add_session_for_test("anderer", "p", SessionStatus::Running);
        let workspace = base.join("workspace");
        fs::create_dir_all(&workspace).expect("Workspace");
        let mut state = SessionState::new(
            "Session 2".to_owned(),
            ModelId::Sonnet,
            Effort::High,
            Mode::Auto,
        );
        state.status = SessionStatus::Completed;
        let session = Arc::new(Session {
            id: "q".to_owned(),
            project_id: Some("p".to_owned()),
            sprint_id: None,
            number: 2,
            workspace,
            repositories: RwLock::new(Vec::new()),
            database: Arc::clone(&registry.database),
            state: Mutex::new(state),
            deleted: AtomicBool::new(false),
        });
        registry
            .database
            .with(|connection| {
                connection.execute_batch("PRAGMA foreign_keys = OFF")?;
                Ok(())
            })
            .expect("ohne Fremdschlüssel");
        registry
            .lock_sessions()
            .insert("q".to_owned(), Arc::clone(&session));
        (registry, session)
    }

    /// Legt einen Anhang in den Zwischenordner, wie der Upload der Oberfläche; liefert seine ID.
    fn staged(staging: &Path, name: &str) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        fs::create_dir_all(staging.join(&id)).expect("Ordner");
        fs::write(staging.join(&id).join(name), "Inhalt").expect("Datei");
        id
    }

    fn temp_base(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("verwalter-190-{name}-{}", uuid::Uuid::new_v4()))
    }

    fn queue_text(session: &Session, staging: &Path, text: &str, attachment_ids: &[String]) {
        let mut state = session.lock();
        let mut outbox = Outbox::default();
        queue_user_turn(
            staging,
            session,
            &mut state,
            &mut outbox,
            text,
            attachment_ids,
            &[],
            None,
            None,
            None,
        )
        .expect("eingereiht");
    }

    fn user_rows(session: &Session) -> Vec<(u32, String)> {
        let mut rows = Vec::new();
        session
            .database
            .with(|connection| {
                let mut statement = connection.prepare(
                    "SELECT entry_seq, text FROM session_inbox \
                     WHERE session_id = ?1 AND entry_seq IS NOT NULL ORDER BY id",
                )?;
                let found = statement
                    .query_map([&session.id], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<(u32, String)>>>()?;
                rows = found;
                Ok(())
            })
            .expect("lesen");
        rows
    }

    #[test]
    fn a_message_to_a_resting_session_at_a_full_limit_waits_once_with_its_attachments_moved() {
        let base = temp_base("queue");
        let (registry, session) = registry_with_full_limit(&base);
        let staging = base.join("staging");
        let id = staged(&staging, "fehler.log");
        let claimed = registry.claim_session_slot("q");
        assert!(!claimed, "der einzige Platz ist belegt");
        let route = route_input(&session, &session.lock(), Some(claimed)).expect("Weg");
        assert_eq!(route, InputRoute::Queue);
        let mut outbox = Outbox::default();
        {
            let mut state = session.lock();
            queue_user_turn(
                &staging,
                &session,
                &mut state,
                &mut outbox,
                "Hier ist das Protokoll",
                std::slice::from_ref(&id),
                &[],
                None,
                None,
                None,
            )
            .expect("eingereiht");
        }
        let state = session.lock();
        assert_eq!(state.entries.len(), 1, "genau ein Eintrag im Chat");
        assert_eq!(
            outbox.entries.len(),
            1,
            "genau ein Ereignis an die Oberfläche"
        );
        let Some(ChatEntry::User {
            queued: true,
            attachments,
            text,
            ..
        }) = state.entries.first()
        else {
            panic!("kein wartender Eintrag");
        };
        assert_eq!(text, "Hier ist das Protokoll");
        assert!(matches!(
            outbox.entries.first(),
            Some(ChatEntry::User { queued: true, .. })
        ));
        let moved = Path::new(&attachments[0].path);
        assert!(
            moved.starts_with(&session.workspace),
            "im Workspace: {moved:?}"
        );
        assert!(moved.is_file());
        assert!(!staging.join(&id).exists(), "der Zwischenordner ist leer");
        assert_eq!(
            user_rows(&session),
            [(0, "Hier ist das Protokoll".to_owned())]
        );
        assert_eq!(state.status, SessionStatus::Completed, "kein Start");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_message_goes_now_with_a_free_slot_to_a_running_or_new_session_and_as_an_answer() {
        let base = temp_base("now");
        let (registry, session) = registry_with_full_limit(&base);
        // Freier Platz, nichts wartet: sofort.
        assert_eq!(
            route_input(&session, &session.lock(), Some(true)).expect("Weg"),
            InputRoute::Start
        );
        // Eine laufende Session belegt schon einen Platz.
        session.lock().status = SessionStatus::Running;
        assert_eq!(
            route_input(&session, &session.lock(), Some(false)).expect("Weg"),
            InputRoute::Start
        );
        // Die erste Nachricht einer neuen Session.
        session.lock().status = SessionStatus::New;
        assert_eq!(
            route_input(&session, &session.lock(), Some(false)).expect("Weg"),
            InputRoute::Start
        );
        // Freitext zu einer offenen Rückfrage beantwortet sie, auch ohne Platz.
        {
            let mut state = session.lock();
            state.status = SessionStatus::Completed;
            state.ask(
                &mut Outbox::default(),
                "r".to_owned(),
                QuestionKind::AskUser,
                Vec::new(),
                Value::Null,
                None,
            );
        }
        assert_eq!(
            route_input(&session, &session.lock(), Some(false)).expect("Weg"),
            InputRoute::Answer
        );
        // Die automatischen Wege über `send` reihen nie ein.
        session.lock().pending.clear();
        session.lock().status = SessionStatus::Completed;
        assert_eq!(
            route_input(&session, &session.lock(), None).expect("Weg"),
            InputRoute::Start
        );
        drop(registry);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_new_message_queues_behind_own_waiting_messages_even_with_a_free_slot() {
        let base = temp_base("behind");
        let (_registry, session) = registry_with_full_limit(&base);
        queue_text(&session, &base.join("staging"), "erste", &[]);
        assert_eq!(
            route_input(&session, &session.lock(), Some(true)).expect("Weg"),
            InputRoute::Queue
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn discarding_a_queued_message_deletes_its_row_and_marks_the_entry_discarded() {
        let base = temp_base("discard");
        let (_registry, session) = registry_with_full_limit(&base);
        queue_text(&session, &base.join("staging"), "Nie senden", &[]);
        let mut outbox = Outbox::default();
        assert!(session.lock().discard_queued(&mut outbox, 0));
        session
            .database
            .with(|connection| session_inbox::delete_user_entry(connection, &session.id, 0))
            .expect("Zeile gelöscht");
        assert!(user_rows(&session).is_empty(), "die Zeile ist weg");
        let state = session.lock();
        assert!(!state.is_queued(0), "kein queued mehr");
        assert!(matches!(
            state.entries.first(),
            Some(ChatEntry::User {
                queued: false,
                discarded: true,
                ..
            })
        ));
        assert!(matches!(
            outbox.entries.as_slice(),
            [ChatEntry::User {
                discarded: true,
                ..
            }]
        ));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_discarded_message_never_goes_out_because_the_release_finds_it_stale() {
        let base = temp_base("never");
        let (_registry, session) = registry_with_full_limit(&base);
        queue_text(&session, &base.join("staging"), "Nie senden", &[]);
        let mut state = session.lock();
        let mut outbox = Outbox::default();
        assert!(state.discard_queued(&mut outbox, 0));
        // Wer danach freigeben will (`deliver_user_messages`), sieht `Stale`, löscht nur die Zeile und sendet nichts.
        assert_eq!(
            session_tools::user_release(&state, 0),
            session_tools::UserRelease::Stale
        );
        assert!(release_queued(&session, &mut state, &mut outbox, 0, &[], None).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn discarding_a_message_that_was_already_sent_reports_already_sent() {
        let base = temp_base("race");
        let (_registry, session) = registry_with_full_limit(&base);
        queue_text(&session, &base.join("staging"), "Schon draußen", &[]);
        let mut state = session.lock();
        let mut outbox = Outbox::default();
        // „Jetzt senden“ hat gewonnen: Die Freigabe hat `queued` zurückgesetzt.
        release_queued(&session, &mut state, &mut outbox, 0, &[], None).expect("freigegeben");
        let mut discard = Outbox::default();
        assert!(!state.discard_queued(&mut discard, 0), "alreadySent");
        assert!(discard.entries.is_empty(), "nichts verändert");
        assert!(matches!(
            state.entries.first(),
            Some(ChatEntry::User {
                discarded: false,
                ..
            })
        ));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn inbox_list_names_sender_recipient_subject_and_reason_even_for_a_running_session() {
        use crate::agents::event::SessionRef;
        use crate::sessions::model::WaitsFor;
        let base = temp_base("inbox-list");
        let (registry, session) = registry_with_full_limit(&base);
        let sender = SessionRef {
            id: "m".to_owned(),
            number: 1,
            title: "Master".to_owned(),
        };
        let insert = |subject: Option<&str>| {
            session
                .database
                .with(|connection| {
                    session_inbox::insert_referenced(
                        connection,
                        "q",
                        &sender,
                        "Text",
                        0,
                        1.0,
                        subject.map(|subject| Reference {
                            subject,
                            note: None,
                        }),
                    )
                })
                .expect("eingefügt");
        };
        insert(Some("Betreff"));
        let reason = |registry: &SessionRegistry| {
            let list = registry.inbox_list().expect("Liste");
            assert_eq!(list.len(), 1);
            list.into_iter().next().expect("eine")
        };
        // Läuft: bis der Zug endet.
        session.lock().status = SessionStatus::Running;
        let message = reason(&registry);
        assert_eq!(message.waits_for, WaitsFor::TurnEnd);
        assert_eq!(
            (message.sender_number, message.sender_title.as_str()),
            (1, "Master")
        );
        assert_eq!(
            (message.recipient_number, message.recipient_title.as_str()),
            (2, "Session 2")
        );
        assert_eq!(message.subject.as_deref(), Some("Betreff"));
        assert!(!message.from_user);
        // Pausiert, ruhend, neu.
        session.lock().status = SessionStatus::Paused;
        assert_eq!(reason(&registry).waits_for, WaitsFor::Paused);
        session.lock().status = SessionStatus::Completed;
        assert_eq!(reason(&registry).waits_for, WaitsFor::Slot);
        session.lock().status = SessionStatus::New;
        assert_eq!(reason(&registry).waits_for, WaitsFor::Start);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn inbox_list_carries_the_text_of_the_waiting_message() {
        use crate::agents::event::SessionRef;
        let base = temp_base("inbox-text");
        let (registry, session) = registry_with_full_limit(&base);
        let sender = SessionRef {
            id: "m".to_owned(),
            number: 1,
            title: "Master".to_owned(),
        };
        session
            .database
            .with(|connection| {
                session_inbox::insert(connection, "q", &sender, "Bitte prüfen", 0, 1.0)
            })
            .expect("eingefügt");
        assert_eq!(
            registry.inbox_list().expect("Liste")[0].text,
            "Bitte prüfen"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn inbox_changed_reports_an_insert_and_a_delete_once_each() {
        use crate::agents::event::SessionRef;
        let base = temp_base("inbox-changed");
        let (registry, session) = registry_with_full_limit(&base);
        assert!(!registry.inbox_changed(), "leer wie beim Start");
        let sender = SessionRef {
            id: "m".to_owned(),
            number: 1,
            title: "Master".to_owned(),
        };
        session
            .database
            .with(|connection| session_inbox::insert(connection, "q", &sender, "Text", 0, 1.0))
            .expect("eingefügt");
        assert!(registry.inbox_changed(), "Einfügen");
        assert!(
            !registry.inbox_changed(),
            "unverändert: keine zweite Meldung"
        );
        let id = registry.inbox_list().expect("Liste")[0].id;
        session
            .database
            .with(|connection| session_inbox::delete(connection, id))
            .expect("gelöscht");
        assert!(registry.inbox_changed(), "Löschen");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_message_queued_for_a_running_session_starts_no_pass_but_changes_the_inbox() {
        use crate::agents::event::SessionRef;
        use session_tools::{Delivery, Route, route_message};
        let base = temp_base("inbox-running");
        let (registry, session) = registry_with_full_limit(&base);
        session.lock().status = SessionStatus::Running;
        assert!(!registry.inbox_changed(), "leer wie beim Start");
        // Der Weg von `deliver`: erst `route_message` (ohne Anstoß, also ohne Durchgang), dann die Zeile.
        let state = session.lock();
        let route = route_message(&Delivery {
            status: state.status,
            rests: state.rests(),
            has_waiting: false,
            claimed: true,
            timer_armed: false,
            from_master: false,
        });
        drop(state);
        assert!(matches!(route, Route::Queue { nudge: false }));
        let sender = SessionRef {
            id: "m".to_owned(),
            number: 1,
            title: "Master".to_owned(),
        };
        session
            .database
            .with(|connection| session_inbox::insert(connection, "q", &sender, "Hallo", 0, 1.0))
            .expect("eingereiht");
        // `deliver` meldet danach über `announce_inbox_if_changed`: Diese Bedingung muss wahr sein.
        assert!(registry.inbox_changed());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_release_after_the_message_went_out_finds_it_stale_and_sends_nothing() {
        let base = temp_base("stale-after-send");
        let (_registry, session) = registry_with_full_limit(&base);
        queue_text(&session, &base.join("staging"), "Schon draußen", &[]);
        let mut state = session.lock();
        release_queued(&session, &mut state, &mut Outbox::default(), 0, &[], None)
            .expect("freigegeben");
        // `deliver_user_messages` entscheidet über `user_release`: Wer verliert, löscht nur die Zeile.
        assert_eq!(
            session_tools::user_release(&state, 0),
            session_tools::UserRelease::Stale
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn inbox_waits_for_answer_while_a_question_is_open_and_names_own_messages() {
        use super::inbox::waits_for;
        use crate::sessions::model::WaitsFor;
        assert_eq!(
            waits_for(SessionStatus::Waiting, true, false, None),
            (WaitsFor::Answer, None)
        );
        assert_eq!(
            waits_for(SessionStatus::Completed, false, true, Some(3)),
            (WaitsFor::Slot, Some(3)),
            "wer in der Warteschlange steht, wartet auf den Platz"
        );
    }

    #[test]
    fn the_release_sends_the_stored_entry_without_a_second_one() {
        let base = temp_base("release");
        let (_registry, session) = registry_with_full_limit(&base);
        let staging = base.join("staging");
        let id = staged(&staging, "notiz.txt");
        queue_text(&session, &staging, "Bitte prüfen", &[id]);
        let mut state = session.lock();
        assert_eq!(
            session_tools::user_release(&state, 0),
            session_tools::UserRelease::Sent
        );
        let mut outbox = Outbox::default();
        let released =
            release_queued(&session, &mut state, &mut outbox, 0, &[], None).expect("freigegeben");
        assert_eq!(state.entries.len(), 1, "kein zweiter Eintrag");
        assert!(!state.is_queued(0), "die Marke ist weg");
        assert!(matches!(
            outbox.entries.as_slice(),
            [ChatEntry::User { queued: false, .. }]
        ));
        assert!(released.line.contains("Bitte prüfen"));
        assert!(released.line.contains("notiz.txt"), "der Anhang geht mit");
        assert!(!released.by_hand);
        // Ein zweiter Versuch findet den Eintrag gesendet: nur die Zeile geht, nichts doppelt.
        assert_eq!(
            session_tools::user_release(&state, 0),
            session_tools::UserRelease::Stale
        );
        assert!(release_queued(&session, &mut state, &mut outbox, 0, &[], None).is_err());
        drop(state);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_queued_compact_is_released_as_compact() {
        let base = temp_base("compact");
        let (_registry, session) = registry_with_full_limit(&base);
        queue_text(&session, &base.join("staging"), compact::COMPACT_TEXT, &[]);
        let mut state = session.lock();
        let released = release_queued(&session, &mut state, &mut Outbox::default(), 0, &[], None)
            .expect("freigegeben");
        assert!(released.by_hand);
        drop(state);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn two_queued_messages_go_out_in_their_order_and_none_is_left() {
        let base = temp_base("order");
        let (_registry, session) = registry_with_full_limit(&base);
        let staging = base.join("staging");
        queue_text(&session, &staging, "erste", &[]);
        // Eine Session-Nachricht dazwischen hält die eigenen nicht auf.
        session
            .database
            .with(|connection| {
                let sender = SessionRef {
                    id: "x".to_owned(),
                    number: 3,
                    title: "X".to_owned(),
                };
                session_inbox::insert(connection, "q", &sender, "fremd", 0, now_ms())
            })
            .expect("Session-Nachricht");
        queue_text(&session, &staging, "zweite", &[]);
        let mut sent: Vec<String> = Vec::new();
        while let Some(row) = session
            .database
            .with(|connection| session_inbox::oldest_from_user(connection, "q"))
            .expect("lesen")
        {
            let seq = row.entry_seq.expect("eigene Nachricht");
            let mut state = session.lock();
            assert_eq!(
                session_tools::user_release(&state, seq),
                session_tools::UserRelease::Sent
            );
            release_queued(&session, &mut state, &mut Outbox::default(), seq, &[], None)
                .expect("freigegeben");
            // Hat die erste ihren Platz, folgen die übrigen wie an eine laufende Session.
            state.status = SessionStatus::Running;
            drop(state);
            sent.push(row.text);
            session
                .database
                .with(|connection| session_inbox::delete(connection, row.id))
                .expect("löschen");
        }
        assert_eq!(sent, ["erste", "zweite"]);
        assert!(user_rows(&session).is_empty(), "keine bleibt liegen");
        let state = session.lock();
        assert!(!state.is_queued(0) && !state.is_queued(1));
        drop(state);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_session_that_cannot_take_its_message_keeps_it_waiting() {
        let base = temp_base("later");
        let (_registry, session) = registry_with_full_limit(&base);
        queue_text(&session, &base.join("staging"), "später", &[]);
        for status in [SessionStatus::Cancelled, SessionStatus::Error] {
            session.lock().status = status;
            assert_eq!(
                session_tools::user_release(&session.lock(), 0),
                session_tools::UserRelease::Later
            );
        }
        session.lock().status = SessionStatus::Completed;
        session.lock().ask(
            &mut Outbox::default(),
            "r".to_owned(),
            QuestionKind::AskUser,
            Vec::new(),
            Value::Null,
            None,
        );
        assert_eq!(
            session_tools::user_release(&session.lock(), 0),
            session_tools::UserRelease::Later
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn send_now_releases_over_the_limit() {
        // „Jetzt senden“ fragt das Tor nicht: Die Freigabe entscheidet allein am Eintrag und am Status.
        let base = temp_base("now-over");
        let (registry, session) = registry_with_full_limit(&base);
        queue_text(&session, &base.join("staging"), "jetzt", &[]);
        assert!(!registry.claim_session_slot("q"), "die Grenze ist erreicht");
        assert_eq!(
            session_tools::user_release(&session.lock(), 0),
            session_tools::UserRelease::Sent
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn the_release_reads_the_comments_of_a_queued_message_after_a_restart() {
        // Nach einem Neustart steht der Eintrag nur in der Datenbank; `lock` sähe ihn nicht.
        let base = temp_base("restart-comments");
        let (_registry, session) = registry_with_full_limit(&base);
        let comment = ReviewComment {
            target: crate::review::model::CommentTarget::Diff,
            repository_key: "0".to_owned(),
            repository_name: "repo".to_owned(),
            path: "a.rs".to_owned(),
            kind: crate::changes::model::DiffLineKind::Added,
            line: 1,
            code: "x".to_owned(),
            text: "Kommentar".to_owned(),
        };
        let mut outbox = Outbox::default();
        {
            let mut state = session.lock();
            queue_user_turn(
                &base.join("staging"),
                &session,
                &mut state,
                &mut outbox,
                "mit Kommentar",
                &[],
                std::slice::from_ref(&comment),
                None,
                None,
                None,
            )
            .expect("eingereiht");
        }
        session
            .database
            .with(|connection| chat_entries::upsert_all(connection, "q", &outbox.entries))
            .expect("gespeichert");
        {
            let mut state = session.lock();
            state.entries.clear();
            state.entries_loaded = false;
        }
        let comments = session_tools::queued_comments(&session, 0).expect("gelesen");
        assert_eq!(comments.len(), 1);
        assert_eq!(comments[0].text, "Kommentar");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn send_now_reports_why_a_session_does_not_take_its_message() {
        assert!(matches!(
            session_tools::refuses_now(SessionStatus::Cancelled, true),
            CommandError::SessionClosed
        ));
        assert!(matches!(
            session_tools::refuses_now(SessionStatus::Error, true),
            CommandError::AgentStopped
        ));
        assert!(matches!(
            session_tools::refuses_now(SessionStatus::Completed, true),
            CommandError::Implementation(text) if text == QUEUED_ANSWER_FIRST
        ));
    }

    #[test]
    fn the_pass_collects_own_messages_of_a_resting_session_as_one_entry() {
        let base = temp_base("pass");
        let (registry, session) = registry_with_full_limit(&base);
        let staging = base.join("staging");
        queue_text(&session, &staging, "erste", &[]);
        queue_text(&session, &staging, "zweite", &[]);
        let own: Vec<slots::Waiter> = registry
            .waiters(now_ms())
            .into_iter()
            .filter(|waiter: &slots::Waiter| waiter.key == "q")
            .collect();
        assert_eq!(own.len(), 1, "ein Eintrag je Session");
        assert!(own[0].entry.from_user);
        assert_eq!(own[0].entry.kind, slots::QueueKind::Message);
        // Arbeitet die Session, holt sie der Durchgang erst nach ihrem Zug ab.
        session.lock().status = SessionStatus::Running;
        assert!(
            registry
                .waiters(now_ms())
                .iter()
                .all(|waiter: &slots::Waiter| waiter.key != "q")
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn after_a_restart_a_station_with_an_own_message_waits_for_a_slot_and_one_without_does_not() {
        let base = temp_base("restart");
        let (registry, session) = registry_with_full_limit(&base);
        // Nach dem Neustart: Station ohne Markierung der Umsetzung (Critical Rule 4).
        session.lock().station_of = Some("i".to_owned());
        registry.add_station_session_for_test("ohne", "p", "i", SessionStatus::Completed);
        queue_text(&session, &base.join("staging"), "weiter", &[]);
        let waiters = registry.waiters(now_ms());
        assert!(
            waiters
                .iter()
                .any(|waiter: &slots::Waiter| waiter.key == "q" && waiter.entry.from_user),
            "die eigene Nachricht wartet auf ihren Platz"
        );
        assert!(
            waiters
                .iter()
                .all(|waiter: &slots::Waiter| waiter.key != "ohne"),
            "eine Station ohne Nachricht startet nicht"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn migration_34_adds_entry_seq_to_a_database_with_rows_from_33() {
        let mut connection = rusqlite::Connection::open_in_memory().expect("Datenbank");
        for script in crate::db::migrations::first(33) {
            connection.execute_batch(script).expect("alte Migration");
        }
        connection
            .execute_batch(
                "PRAGMA user_version = 33; \
                 INSERT INTO projects (id, name, created_at) VALUES ('p', 'V', 1.0); \
                 INSERT INTO sessions (id, project_id, name, status, model, effort, mode, created_at, \
                     running_ms, context_used, context_window, has_agent_history) \
                 VALUES ('s', 'p', 'S', 'completed', 'opus', 'high', 'auto', 1.0, 0, 0, 0, 0); \
                 INSERT INTO session_inbox (session_id, sender_id, sender_number, sender_title, text, \
                     chain, created_at, subject) VALUES ('s', 'm', 1, 'M', 'wartet', 0, 1.0, 'B');",
            )
            .expect("Bestand");
        crate::db::migrations::run(&mut connection).expect("wandert");
        let version: u32 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("Version");
        assert_eq!(version, crate::db::migrations::LATEST);
        let row = session_inbox::oldest(&connection, "s")
            .expect("lesen")
            .expect("Zeile bleibt");
        assert_eq!((row.text.as_str(), row.entry_seq), ("wartet", None));
        assert!(
            session_inbox::oldest_from_user(&connection, "s")
                .expect("lesen")
                .is_none(),
            "eine Session-Nachricht ist keine eigene"
        );
    }

    #[test]
    fn a_project_named_by_the_name_template_counts_as_set_by_hand_and_keeps_its_name_against_haiku()
    {
        let (name, name_auto) =
            project_name("Behebe den Fehler. Mehr dazu.", Some("  Bugfix: Leiste "));
        assert_eq!((name.as_str(), name_auto), ("Bugfix: Leiste", false));
        let mut project = ProjectState::new(name, 1.0);
        project.name_auto = name_auto;
        assert!(!project.takes_title("Titel von Haiku"));
    }

    #[test]
    fn a_project_without_or_with_an_empty_name_takes_the_first_sentence_that_haiku_may_replace() {
        for name in [None, Some(""), Some(" \t ")] {
            let (got, name_auto) = project_name("Behebe den Fehler. Mehr dazu.", name);
            assert_eq!(
                (got.as_str(), name_auto),
                ("Behebe den Fehler", true),
                "{name:?}"
            );
            let mut project = ProjectState::new(got, 1.0);
            project.name_auto = name_auto;
            assert!(project.takes_title("Titel von Haiku"), "{name:?}");
        }
    }

    #[test]
    fn a_name_from_the_name_template_is_cut_to_60_chars_like_a_rename() {
        let long = "n".repeat(70);
        let (name, _) = project_name("Auftrag", Some(&long));
        assert_eq!(name, trimmed_name(&long).expect("nicht leer"));
        assert_eq!(name.chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn dismissing_a_card_takes_it_from_the_list_and_undismissing_brings_it_back() {
        use crate::dashboard::model::{ProjectFacts, SessionFacts, Snapshot};
        let mut state = state();
        let cards = |state: &SessionState| {
            let snapshot = Snapshot {
                projects: vec![ProjectFacts {
                    id: "p".to_owned(),
                    name: "V".to_owned(),
                    group_name: None,
                }],
                sessions: vec![SessionFacts {
                    id: "s".to_owned(),
                    number: 1,
                    title: "S".to_owned(),
                    project_id: "p".to_owned(),
                    station_of: None,
                    status: SessionStatus::Error,
                    awaits_script: false,
                    awaits_subagent: false,
                    last_activity_at: 100.0,
                    idle_since: 100.0,
                    pause_reason: None,
                    resets_text: None,
                    answer_at: None,
                    answer_excerpt: None,
                    answer_kind: None,
                    answer_line: None,
                    dismissed_at: state.card_dismissed_at,
                    requests: Vec::new(),
                }],
                ..Snapshot::default()
            };
            crate::dashboard::build(&snapshot, 1000.0).tasks.len()
        };
        assert_eq!(cards(&state), 1);
        state.dismiss_card_at(500.0);
        assert_eq!(cards(&state), 0, "nach „Gelesen“ ist die Karte weg");
        state.undismiss_card();
        assert_eq!(cards(&state), 1, "nach „Rückgängig“ wieder da");
    }

    #[test]
    fn undismissing_restores_the_value_before_the_last_dismiss() {
        let mut state = state();
        state.card_dismissed_at = Some(40.0);
        state.dismiss_card_at(50.0);
        assert_eq!(state.card_dismissed_at, Some(50.0));
        state.undismiss_card();
        assert_eq!(
            state.card_dismissed_at,
            Some(40.0),
            "mit Vorwert Some(x): x"
        );
    }

    #[test]
    fn undismissing_without_a_previous_value_gives_none() {
        let mut state = state();
        state.dismiss_card_at(50.0);
        state.undismiss_card();
        assert_eq!(state.card_dismissed_at, None, "Vorwert war None");
    }

    #[test]
    fn undismissing_without_a_remembered_value_gives_none() {
        // Nach einem Neustart steht `card_dismissed_at` aus der Datenbank, der Vorwert fehlt.
        let mut state = state();
        state.card_dismissed_at = Some(50.0);
        state.undismiss_card();
        assert_eq!(state.card_dismissed_at, None);
    }

    #[test]
    fn dismissing_twice_and_undismissing_once_restores_the_value_before_the_second() {
        let mut state = state();
        state.dismiss_card_at(50.0);
        state.dismiss_card_at(80.0);
        state.undismiss_card();
        assert_eq!(state.card_dismissed_at, Some(50.0));
        state.undismiss_card();
        assert_eq!(state.card_dismissed_at, None, "kein Vorwert mehr gemerkt");
    }

    // ----- Compact mit Vorbereitung (ADR 070, Nachtrag; Taiga-Story 215) -----

    fn in_phase(phase: CompactPhase) -> SessionState {
        let mut state = state();
        state.status = SessionStatus::Completed;
        state.compact_phase = Some(phase);
        state
    }

    fn last_note(state: &SessionState) -> Option<&str> {
        match state.entries.last() {
            Some(ChatEntry::Notice {
                notice: Notice::Verwalter { text },
                ..
            }) => Some(text.as_str()),
            _ => None,
        }
    }

    /// Ein Zug der Session in der Phase: Er läuft und endet wie `end_turn`.
    fn end_with(state: &mut SessionState, end: TurnEnd) -> Outbox {
        let mut outbox = Outbox::default();
        state.end_turn(&mut outbox, end, None, Vec::new(), None);
        outbox
    }

    #[test]
    fn the_request_names_the_limit_in_groups_and_the_full_tool_name() {
        assert_eq!(
            compact::request_text(150_000),
            "Du bist über dem Limit von 150 000 Tokens Kontext. Bereite dich auf /compact vor und melde dich mit einem Aufruf von mcp__verwalter__verwalter_compact_ready beim Verwalter zurück."
        );
        assert!(compact::request_text(50_000).contains("Limit von 50 000 Tokens"));
        assert!(compact::request_text(2_000_000).contains("Limit von 2 000 000 Tokens"));
        assert!(compact::request_text(999).contains("Limit von 999 Tokens"));
        assert!(compact::REMINDER_TEXT.contains("mcp__verwalter__verwalter_compact_ready"));
    }

    #[test]
    fn normal_to_preparation_when_a_resting_master_is_over_the_limit_and_the_request_is_out() {
        assert!(compact::wanted(&compact_facts()));
        let mut state = state();
        state.status = SessionStatus::Completed;
        assert!(!state.compact_locked(), "vor der Bitte ist nichts gesperrt");
        state.begin_preparation();
        assert_eq!(state.compact_phase, Some(CompactPhase::Preparing));
        assert!(state.compact_locked());
    }

    #[test]
    fn no_second_preparation_while_the_session_is_in_the_compact() {
        let registry = registry_with_one_slot();
        let session = registry.get("m").expect("Session");
        session.lock().context_used = 10;
        let decide = || {
            let state = session.lock();
            compact::decide_under_lock(&session, &state, true, Some(1), OperatingMode::Claude)
                .expect("Prüfung")
        };
        assert!(decide());
        for phase in [
            CompactPhase::Preparing,
            CompactPhase::Reminded,
            CompactPhase::Ready,
            CompactPhase::Compacting,
        ] {
            session.lock().compact_phase = Some(phase);
            assert!(!decide(), "{phase:?}: keine zweite Bitte");
        }
    }

    #[test]
    fn preparation_to_ready_when_the_agent_calls_compact_ready() {
        let mut state = in_phase(CompactPhase::Preparing);
        let mut outbox = Outbox::default();
        assert_eq!(state.call_compact_ready(&mut outbox), compact::READY_REPLY);
        assert_eq!(state.compact_phase, Some(CompactPhase::Ready));
        assert!(outbox.summary_dirty);
    }

    #[test]
    fn reminded_to_ready_when_the_agent_calls_compact_ready() {
        let mut state = in_phase(CompactPhase::Reminded);
        assert_eq!(
            state.call_compact_ready(&mut Outbox::default()),
            compact::READY_REPLY
        );
        assert_eq!(state.compact_phase, Some(CompactPhase::Ready));
    }

    #[test]
    fn compact_ready_outside_the_preparation_says_no_compact_is_due() {
        let mut outbox = Outbox::default();
        assert_eq!(
            state().call_compact_ready(&mut outbox),
            "Gerade steht kein Compact an."
        );
        let mut compacting = in_phase(CompactPhase::Compacting);
        assert_eq!(
            compacting.call_compact_ready(&mut outbox),
            "Gerade steht kein Compact an."
        );
        assert_eq!(compacting.compact_phase, Some(CompactPhase::Compacting));
    }

    #[test]
    fn preparation_to_reminded_when_the_turn_ends_without_a_report() {
        use compact::{Step, step_after_turn};
        assert_eq!(
            step_after_turn(CompactPhase::Preparing, true, false),
            Step::Remind
        );
        let mut state = in_phase(CompactPhase::Preparing);
        state.begin_reminder(&mut Outbox::default());
        assert_eq!(state.compact_phase, Some(CompactPhase::Reminded));
        assert_eq!(last_note(&state), Some("Zug beendet ohne Meldung"));
    }

    #[test]
    fn reminded_to_compact_when_the_second_turn_ends_without_a_report() {
        use compact::{Step, step_after_turn};
        assert_eq!(
            step_after_turn(CompactPhase::Reminded, true, false),
            Step::Compact
        );
        let mut state = in_phase(CompactPhase::Reminded);
        state.begin_compacting(&mut Outbox::default());
        assert_eq!(state.compact_phase, Some(CompactPhase::Compacting));
        assert_eq!(
            last_note(&state),
            Some("Wieder keine Meldung – der Verwalter fasst trotzdem zusammen")
        );
    }

    #[test]
    fn ready_to_compact_when_the_turn_ends_and_a_slot_is_free() {
        use compact::{Step, step_after_turn};
        assert_eq!(
            step_after_turn(CompactPhase::Ready, true, false),
            Step::Compact
        );
        let mut state = in_phase(CompactPhase::Ready);
        state.begin_compacting(&mut Outbox::default());
        assert_eq!(state.compact_phase, Some(CompactPhase::Compacting));
        assert!(state.entries.is_empty(), "nach einer Meldung kein Hinweis");
    }

    #[test]
    fn no_step_while_the_session_does_not_rest_or_the_compact_runs() {
        use compact::{Step, step_after_turn};
        for phase in [
            CompactPhase::Preparing,
            CompactPhase::Reminded,
            CompactPhase::Ready,
            CompactPhase::Compacting,
        ] {
            assert_eq!(
                step_after_turn(phase, false, false),
                Step::Nothing,
                "{phase:?}"
            );
        }
        assert_eq!(
            step_after_turn(CompactPhase::Compacting, true, false),
            Step::Nothing
        );
    }

    #[test]
    fn compact_to_replay_when_the_compact_turn_ends() {
        let mut state = in_phase(CompactPhase::Compacting);
        state.begin_compact_turn(&mut Outbox::default());
        let outbox = end_with(&mut state, TurnEnd::Completed);
        assert_eq!(state.compact_phase, None, "die Sperre ist weg");
        assert!(
            outbox.turn_completed,
            "ein Durchgang spielt die Nachrichten ein"
        );
        assert!(!outbox.compact, "kein weiterer Compact");
    }

    #[test]
    fn compact_to_replay_when_the_compact_fails_with_the_note_of_today() {
        let mut state = in_phase(CompactPhase::Compacting);
        state.begin_compact_turn(&mut Outbox::default());
        end_with(&mut state, TurnEnd::Failed("kaputt".to_owned()));
        assert_eq!(state.compact_phase, None);
        assert_eq!(state.status, SessionStatus::Completed);
        assert_eq!(
            last_note(&state),
            Some("Zusammenfassen gescheitert: kaputt")
        );
    }

    #[test]
    fn preparation_to_replay_when_the_user_aborts() {
        for phase in [
            CompactPhase::Preparing,
            CompactPhase::Reminded,
            CompactPhase::Ready,
        ] {
            let mut state = in_phase(phase);
            state
                .abort_compact(&mut Outbox::default())
                .expect("abbrechen");
            assert_eq!(state.compact_phase, None, "{phase:?}");
            assert_eq!(last_note(&state), Some("Compact abgebrochen (von dir)"));
        }
        let mut idle = state();
        assert!(
            idle.abort_compact(&mut Outbox::default()).is_ok(),
            "ohne Compact: nichts"
        );
    }

    #[test]
    fn a_running_compact_cannot_be_aborted() {
        let mut state = in_phase(CompactPhase::Compacting);
        state.status = SessionStatus::Running;
        assert!(state.abort_compact(&mut Outbox::default()).is_err());
        assert_eq!(state.compact_phase, Some(CompactPhase::Compacting));
    }

    #[test]
    fn paused_to_replay_when_the_user_aborts() {
        for phase in [
            CompactPhase::Preparing,
            CompactPhase::Reminded,
            CompactPhase::Ready,
            CompactPhase::Compacting,
        ] {
            let mut state = in_phase(phase);
            state.status = SessionStatus::Paused;
            state
                .abort_compact(&mut Outbox::default())
                .expect("abbrechen");
            assert_eq!(state.compact_phase, None, "{phase:?}");
        }
    }

    #[test]
    fn preparation_to_compact_when_the_user_says_now() {
        for phase in [CompactPhase::Preparing, CompactPhase::Reminded] {
            let mut state = in_phase(phase);
            assert!(state.compact_now(&mut Outbox::default()), "{phase:?}");
            assert_eq!(state.compact_phase, Some(CompactPhase::Ready));
            assert_eq!(last_note(&state), Some("Jetzt zusammenfassen (von dir)"));
        }
        for phase in [CompactPhase::Ready, CompactPhase::Compacting] {
            let mut state = in_phase(phase);
            assert!(
                !state.compact_now(&mut Outbox::default()),
                "{phase:?}: schon frei"
            );
            assert_eq!(state.compact_phase, Some(phase));
        }
    }

    #[test]
    fn preparation_to_replay_when_an_error_ends_the_turn() {
        for phase in [CompactPhase::Preparing, CompactPhase::Reminded] {
            let mut state = in_phase(phase);
            state.status = SessionStatus::Running;
            end_with(&mut state, TurnEnd::Failed("Prozess beendet".to_owned()));
            assert_eq!(state.status, SessionStatus::Error);
            assert_eq!(state.compact_phase, None, "{phase:?}: die Sperre geht weg");
        }
    }

    #[test]
    fn a_cancelled_session_leaves_the_compact() {
        let mut state = in_phase(CompactPhase::Ready);
        state.set_status(&mut Outbox::default(), SessionStatus::Cancelled);
        assert_eq!(state.compact_phase, None);
    }

    #[test]
    fn preparation_to_replay_when_the_implementation_ends_but_a_running_compact_ends_first() {
        for phase in [
            CompactPhase::Preparing,
            CompactPhase::Reminded,
            CompactPhase::Ready,
        ] {
            let mut state = in_phase(phase);
            state.end_compact_unless_running(&mut Outbox::default(), "Fertig");
            assert_eq!(state.compact_phase, None, "{phase:?}");
            assert_eq!(last_note(&state), Some("Fertig"));
        }
        let mut compacting = in_phase(CompactPhase::Compacting);
        compacting.end_compact_unless_running(&mut Outbox::default(), "Fertig");
        assert_eq!(compacting.compact_phase, Some(CompactPhase::Compacting));
    }

    #[test]
    fn preparation_to_paused_when_the_quota_or_the_user_pauses_and_the_lock_stays() {
        let quota = || TurnEnd::QuotaExhausted {
            text: "Kontingent".to_owned(),
            resets_at: None,
        };
        for phase in [
            CompactPhase::Preparing,
            CompactPhase::Reminded,
            CompactPhase::Ready,
        ] {
            // Kontingent
            let mut state = in_phase(phase);
            state.status = SessionStatus::Running;
            end_with(&mut state, quota());
            assert_eq!(state.status, SessionStatus::Paused, "{phase:?}");
            assert_eq!(state.compact_phase, Some(phase), "{phase:?}: Sperre bleibt");
            // Pause des Nutzers
            let mut state = in_phase(phase);
            state.status = SessionStatus::Running;
            state.pause_requested = true;
            end_with(&mut state, TurnEnd::Aborted);
            assert_eq!(state.status, SessionStatus::Paused, "{phase:?}");
            assert_eq!(state.compact_phase, Some(phase), "{phase:?}: Sperre bleibt");
        }
    }

    #[test]
    fn compact_to_paused_when_the_quota_or_the_user_pauses_and_the_lock_stays() {
        let mut state = in_phase(CompactPhase::Compacting);
        state.begin_compact_turn(&mut Outbox::default());
        end_with(
            &mut state,
            TurnEnd::QuotaExhausted {
                text: "Kontingent".to_owned(),
                resets_at: None,
            },
        );
        assert_eq!(state.status, SessionStatus::Paused);
        assert_eq!(state.compact_phase, Some(CompactPhase::Compacting));
        let mut state = in_phase(CompactPhase::Compacting);
        state.begin_compact_turn(&mut Outbox::default());
        state.pause_requested = true;
        end_with(&mut state, TurnEnd::Aborted);
        assert_eq!(state.status, SessionStatus::Paused);
        assert_eq!(state.compact_phase, Some(CompactPhase::Compacting));
    }

    #[test]
    fn paused_to_preparation_when_resumed_before_the_report() {
        use compact::{Step, refuses_start, step_after_turn};
        // Vor der Meldung setzt das Fortsetzen den Zug fort: kein Schritt, der Fortsetz-Text darf hinein.
        // Der Compact folgt erst am Zugende im Ruhen.
        for phase in [CompactPhase::Preparing, CompactPhase::Reminded] {
            assert_eq!(
                step_after_turn(phase, false, true),
                Step::Nothing,
                "{phase:?}"
            );
        }
        assert_eq!(
            step_after_turn(CompactPhase::Reminded, true, false),
            Step::Compact
        );
        assert!(!refuses_start(true, SessionStatus::Paused, true));
        assert!(!CompactPhase::Preparing.is_after_report());
        assert!(!CompactPhase::Reminded.is_after_report());
    }

    #[test]
    fn paused_to_compact_when_resumed_after_the_report() {
        use compact::{Step, step_after_turn};
        assert!(CompactPhase::Ready.is_after_report());
        assert!(CompactPhase::Compacting.is_after_report());
        for phase in [CompactPhase::Ready, CompactPhase::Compacting] {
            assert_eq!(
                step_after_turn(phase, false, true),
                Step::Compact,
                "{phase:?}"
            );
        }
    }

    // ----- Die Sperre: keine Nachricht geht hinein (je Sperrstelle) -----

    #[test]
    fn no_message_of_the_user_goes_in_during_the_compact_it_waits() {
        let base = temp_base("compact-user");
        let (registry, session) = registry_with_full_limit(&base);
        // Ein Platz ist frei, die Session ruht, keine Nachricht wartet: sonst ginge sie sofort hinein.
        registry.get("anderer").expect("Session").lock().status = SessionStatus::Completed;
        assert_eq!(
            route_input(&session, &session.lock(), Some(true)).expect("Weg"),
            InputRoute::Start
        );
        for phase in [
            CompactPhase::Preparing,
            CompactPhase::Reminded,
            CompactPhase::Ready,
            CompactPhase::Compacting,
        ] {
            session.lock().compact_phase = Some(phase);
            for status in [
                SessionStatus::Running,
                SessionStatus::Completed,
                SessionStatus::Paused,
            ] {
                session.lock().status = status;
                assert_eq!(
                    route_input(&session, &session.lock(), Some(true)).expect("Weg"),
                    InputRoute::Queue,
                    "{phase:?} {status:?}"
                );
            }
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn an_answer_to_an_open_question_still_goes_in_during_the_compact() {
        let base = temp_base("compact-answer");
        let (_registry, session) = registry_with_full_limit(&base);
        session.lock().compact_phase = Some(CompactPhase::Preparing);
        session.lock().ask(
            &mut Outbox::default(),
            "r".to_owned(),
            QuestionKind::AskUser,
            Vec::new(),
            Value::Null,
            None,
        );
        assert_eq!(
            route_input(&session, &session.lock(), Some(true)).expect("Weg"),
            InputRoute::Answer
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn no_automatic_send_goes_in_during_the_compact_but_a_resume_of_a_paused_session_does() {
        use compact::refuses_start;
        for status in [
            SessionStatus::Completed,
            SessionStatus::Running,
            SessionStatus::Paused,
        ] {
            assert!(
                refuses_start(true, status, false),
                "{status:?}: Plan, Station, Erinnerung"
            );
        }
        assert!(
            refuses_start(true, SessionStatus::Completed, true),
            "nur pausiert setzt fort"
        );
        assert!(!refuses_start(true, SessionStatus::Paused, true));
        assert!(
            !refuses_start(false, SessionStatus::Completed, false),
            "ohne Compact: frei"
        );
    }

    #[test]
    fn a_turn_with_the_resume_text_is_locked_during_compact() {
        use compact::refuses_start;
        // Das Fortsetzen erkennt die Sperre am Weg (`send_resume` setzt das Kennzeichen), nicht am Text:
        // Ein Zug mit „Mach weiter.“ oder dem Text des Zeitgebers über `send` oder `plan_vorhaben` trägt
        // das Kennzeichen nicht und bleibt draußen, auch bei einer pausierten Session.
        for text in [RESUME_MESSAGE, auto_resume::RESUME_TEXT] {
            assert!(!text.is_empty());
            assert!(
                refuses_start(true, SessionStatus::Paused, false),
                "{text}: ohne Kennzeichen gesperrt"
            );
        }
        assert!(!refuses_start(true, SessionStatus::Paused, true));
    }

    #[test]
    fn a_message_of_another_session_or_the_verwalter_waits_during_the_compact() {
        use session_tools::{Route, route_message};
        let open = || session_tools::Delivery {
            status: SessionStatus::Completed,
            rests: true,
            has_waiting: false,
            claimed: true,
            timer_armed: false,
            from_master: false,
        };
        assert_eq!(route_message(&open()), Route::Now);
        assert_eq!(
            compact::locked_route(route_message(&open()), true),
            Route::Queue { nudge: false },
            "kein Anstoß: Der Durchgang holt sie nicht ab"
        );
        assert_eq!(
            compact::locked_route(Route::Queue { nudge: true }, true),
            Route::Queue { nudge: false }
        );
        assert_eq!(
            compact::locked_route(route_message(&open()), false),
            Route::Now
        );
        assert_eq!(
            compact::locked_route(Route::Undeliverable("weg"), true),
            Route::Undeliverable("weg")
        );
    }

    #[test]
    fn the_pass_collects_no_waiting_message_of_a_session_in_the_compact() {
        use crate::agents::event::SessionRef;
        let base = temp_base("compact-pass");
        let (registry, session) = registry_with_full_limit(&base);
        registry.get("anderer").expect("Session").lock().status = SessionStatus::Completed;
        let sender = SessionRef {
            id: "m".to_owned(),
            number: 1,
            title: "Master".to_owned(),
        };
        session
            .database
            .with(|connection| session_inbox::insert(connection, "q", &sender, "Fremd", 0, 1.0))
            .expect("eingefügt");
        let waiting = |registry: &SessionRegistry| {
            registry
                .waiters(now_ms())
                .iter()
                .filter(|waiter| waiter.entry.session_id.as_deref() == Some("q"))
                .count()
        };
        assert_eq!(
            waiting(&registry),
            1,
            "ohne Compact holt der Durchgang sie ab"
        );
        for phase in [
            CompactPhase::Preparing,
            CompactPhase::Reminded,
            CompactPhase::Ready,
            CompactPhase::Compacting,
        ] {
            session.lock().compact_phase = Some(phase);
            session.lock().status = SessionStatus::Completed;
            let own = registry
                .waiters(now_ms())
                .into_iter()
                .filter(|waiter| waiter.entry.session_id.as_deref() == Some("q"))
                .count();
            // In `Preparing`, `Reminded` und `Ready` steht die Session selbst als Wartende für den nächsten Schritt in der Schlange, im laufenden Compact nicht.
            assert_eq!(
                own,
                usize::from(phase != CompactPhase::Compacting),
                "{phase:?}"
            );
            assert!(
                registry
                    .waiters(now_ms())
                    .iter()
                    .filter(|waiter| waiter.entry.session_id.as_deref() == Some("q"))
                    .all(|waiter| waiter.entry.kind
                        == crate::implementation::slots::QueueKind::Resume),
                "{phase:?}: nie als Nachricht"
            );
        }
        session.lock().status = SessionStatus::Paused;
        assert_eq!(
            waiting(&registry),
            0,
            "pausiert im Compact holt der Durchgang nichts"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_waiting_message_of_the_user_is_not_released_during_the_compact_nor_by_send_now() {
        let base = temp_base("compact-release");
        let (_registry, session) = registry_with_full_limit(&base);
        queue_text(&session, &base.join("staging"), "Warte", &[]);
        session.lock().status = SessionStatus::Completed;
        assert_eq!(
            session_tools::user_release(&session.lock(), 0),
            session_tools::UserRelease::Sent
        );
        session.lock().compact_phase = Some(CompactPhase::Preparing);
        assert_eq!(
            session_tools::user_release(&session.lock(), 0),
            session_tools::UserRelease::Later
        );
        // „Jetzt senden“ gibt es nicht.
        assert!(compact::refuse_send_now(true).is_err());
        assert!(compact::refuse_send_now(false).is_ok());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn the_messages_in_the_inbox_name_the_compact_as_their_reason() {
        use crate::agents::event::SessionRef;
        use crate::sessions::model::WaitsFor;
        let base = temp_base("compact-reason");
        let (registry, session) = registry_with_full_limit(&base);
        let sender = SessionRef {
            id: "m".to_owned(),
            number: 1,
            title: "Master".to_owned(),
        };
        session
            .database
            .with(|connection| session_inbox::insert(connection, "q", &sender, "Fremd", 0, 1.0))
            .expect("eingefügt");
        let reasons = |registry: &SessionRegistry| -> Vec<WaitsFor> {
            registry
                .inbox_list()
                .expect("Liste")
                .iter()
                .map(|message| message.waits_for)
                .collect()
        };
        assert_eq!(reasons(&registry), vec![WaitsFor::Slot]);
        for status in [
            SessionStatus::Running,
            SessionStatus::Completed,
            SessionStatus::Paused,
        ] {
            session.lock().status = status;
            session.lock().compact_phase = Some(CompactPhase::Preparing);
            assert_eq!(reasons(&registry), vec![WaitsFor::Compact], "{status:?}");
        }
        assert_eq!(
            summarize(&session, &session.lock()).compact_phase,
            Some(CompactPhase::Preparing),
            "die Zusammenfassung trägt die Phase"
        );
        let _ = fs::remove_dir_all(&base);
    }

    // ----- Nach dem Ende: Reihenfolge, Platz, Neustart -----

    #[test]
    fn after_the_compact_the_own_messages_go_together_before_the_foreign_ones() {
        use crate::agents::event::SessionRef;
        let base = temp_base("compact-order");
        let (registry, session) = registry_with_full_limit(&base);
        registry.get("anderer").expect("Session").lock().status = SessionStatus::Completed;
        let sender = SessionRef {
            id: "m".to_owned(),
            number: 1,
            title: "Master".to_owned(),
        };
        session.lock().compact_phase = Some(CompactPhase::Preparing);
        // Im Compact: erst eine fremde, dann zwei eigene Nachrichten.
        session
            .database
            .with(|connection| session_inbox::insert(connection, "q", &sender, "Fremd", 0, 1.0))
            .expect("eingefügt");
        queue_text(&session, &base.join("staging"), "Eins", &[]);
        queue_text(&session, &base.join("staging"), "Zwei", &[]);
        let own_of = |registry: &SessionRegistry| -> Vec<bool> {
            registry
                .waiters(now_ms())
                .iter()
                .filter(|waiter| {
                    waiter.entry.session_id.as_deref() == Some("q")
                        && waiter.entry.kind == crate::implementation::slots::QueueKind::Message
                })
                .map(|waiter| waiter.entry.from_user)
                .collect()
        };
        assert!(own_of(&registry).is_empty(), "gesperrt: nichts holt sie ab");
        // Das Ende: Die Sperre fällt, ein Durchgang sieht einen Eintrag für die Session.
        let mut outbox = Outbox::default();
        session.lock().release_compact(&mut outbox, "Fertig");
        assert_eq!(
            own_of(&registry),
            vec![true],
            "die eigenen zuerst, zusammen in einem Eintrag"
        );
        // Die Freigabe nimmt zuerst die älteste eigene; die fremde Nachricht (älter!) bleibt bis zum nächsten Zugende.
        let oldest = session
            .database
            .with(|connection| session_inbox::oldest_from_user(connection, "q"))
            .expect("lesen")
            .expect("eine eigene");
        assert_eq!(oldest.text, "Eins");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn the_compact_after_the_report_waits_for_a_slot_like_a_resume() {
        use crate::implementation::slots::QueueKind;
        let base = temp_base("compact-slot");
        let (registry, session) = registry_with_full_limit(&base);
        session.lock().compact_phase = Some(CompactPhase::Ready);
        assert!(session.lock().compact_waits_for_slot());
        // Kein Platz: Der Tor-Anspruch scheitert, die Session steht als Fortsetzen in der Warteschlange.
        assert!(!registry.claim_session_slot("q"));
        let entries: Vec<_> = registry
            .waiters(now_ms())
            .into_iter()
            .filter(|waiter| waiter.entry.session_id.as_deref() == Some("q"))
            .collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].entry.kind, QueueKind::Resume);
        assert!(!entries[0].entry.from_user);
        // Der Platz wird frei: Der Anspruch gelingt.
        registry.get("anderer").expect("Session").lock().status = SessionStatus::Completed;
        assert!(registry.claim_session_slot("q"));
        registry.release_session_slot("q");
        // Läuft die Session oder pausiert sie, braucht sie keinen Platz aus der Warteschlange.
        session.lock().status = SessionStatus::Running;
        assert!(!session.lock().compact_waits_for_slot());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_restart_lifts_the_lock_because_the_phase_lives_only_in_memory() {
        // Die Phase gehört weder zur gespeicherten Zeile noch wird sie beim Anlegen einer
        // wiederhergestellten Session gesetzt: Nach dem Neustart gibt es keine Sperre.
        let fresh = SessionState::new(
            "Master".to_owned(),
            ModelId::Sonnet,
            Effort::Medium,
            Mode::Manual,
        );
        assert_eq!(fresh.compact_phase, None);
        assert!(!fresh.compact_locked());
        // Der Zusammenfassung sieht man sie an, der gespeicherten Zeile nicht: Sie hat kein Feld dafür.
        let locked = in_phase(CompactPhase::Preparing);
        let row = row_of_state(&locked);
        assert_eq!(row.status, SessionStatus::Completed);
    }

    #[test]
    fn reminded_to_replay_when_the_user_aborts_or_an_error_or_the_implementation_ends() {
        let mut aborted = in_phase(CompactPhase::Reminded);
        aborted
            .abort_compact(&mut Outbox::default())
            .expect("abbrechen");
        assert_eq!(aborted.compact_phase, None);
        let mut failed = in_phase(CompactPhase::Reminded);
        failed.status = SessionStatus::Running;
        end_with(&mut failed, TurnEnd::Failed("Prozess beendet".to_owned()));
        assert_eq!(failed.compact_phase, None);
        assert_eq!(
            last_note(&failed),
            Some("Die Vorbereitung ist abgebrochen"),
            "ein Fehler in der Vorbereitung nennt, dass sie abgebrochen ist"
        );
        let mut ended = in_phase(CompactPhase::Reminded);
        ended.end_compact_unless_running(&mut Outbox::default(), "Fertig");
        assert_eq!(ended.compact_phase, None);
    }

    #[test]
    fn reminded_to_paused_when_the_quota_or_the_user_pauses_and_the_lock_stays() {
        let mut quota = in_phase(CompactPhase::Reminded);
        quota.status = SessionStatus::Running;
        end_with(
            &mut quota,
            TurnEnd::QuotaExhausted {
                text: "Kontingent".to_owned(),
                resets_at: None,
            },
        );
        assert_eq!(quota.status, SessionStatus::Paused);
        assert_eq!(quota.compact_phase, Some(CompactPhase::Reminded));
        let mut by_hand = in_phase(CompactPhase::Reminded);
        by_hand.status = SessionStatus::Running;
        by_hand.pause_requested = true;
        end_with(&mut by_hand, TurnEnd::Aborted);
        assert_eq!(by_hand.status, SessionStatus::Paused);
        assert_eq!(by_hand.compact_phase, Some(CompactPhase::Reminded));
    }

    #[test]
    fn reminded_to_compact_when_the_user_says_now() {
        use compact::{Step, step_after_turn};
        let mut state = in_phase(CompactPhase::Reminded);
        assert!(state.compact_now(&mut Outbox::default()));
        assert_eq!(state.compact_phase, Some(CompactPhase::Ready));
        assert_eq!(
            step_after_turn(CompactPhase::Ready, true, false),
            Step::Compact,
            "am Zugende folgt der Compact"
        );
    }

    #[test]
    fn replay_to_normal_when_the_queue_has_let_the_waiting_messages_through() {
        let mut state = in_phase(CompactPhase::Compacting);
        state.begin_compact_turn(&mut Outbox::default());
        end_with(&mut state, TurnEnd::Completed);
        assert_eq!(state.compact_phase, None);
        assert!(!state.compact_locked(), "nichts ist mehr gesperrt");
        assert!(matches!(
            compact::locked_route(
                crate::sessions::registry::session_tools::Route::Queue { nudge: true },
                state.compact_locked()
            ),
            crate::sessions::registry::session_tools::Route::Queue { nudge: true }
        ));
        // Wie im Diagramm: Beim nächsten Ruhen über der Grenze gilt die Regel wieder.
        assert!(compact::wanted(&compact_facts()));
    }

    #[test]
    fn the_waiting_compact_keeps_its_due_time_and_goes_before_a_later_message() {
        use crate::implementation::slots::{QueueKind, rank};
        let base = temp_base("compact-due");
        let (registry, session) = registry_with_full_limit(&base);
        session.lock().compact_phase = Some(CompactPhase::Ready);
        let first = registry.waiters(1_000.0);
        let compact = first
            .into_iter()
            .find(|waiter| waiter.entry.session_id.as_deref() == Some("q"))
            .expect("Wartender");
        assert_eq!(compact.entry.since_ms, 1_000.0);
        // Spätere Durchgänge setzen den Beginn nicht neu.
        let later = registry
            .waiters(5_000.0)
            .into_iter()
            .find(|waiter| waiter.entry.session_id.as_deref() == Some("q"))
            .expect("Wartender");
        assert_eq!(later.entry.since_ms, 1_000.0, "fester Beginn des Wartens");
        // Eine Nachricht, die nach der Fälligkeit, aber vor dem Durchgang einging, rückt nicht davor.
        let mut message = later.clone();
        message.entry.kind = QueueKind::Message;
        message.entry.since_ms = 3_000.0;
        message.key = "andere".to_owned();
        let mut waiters = vec![message, later];
        rank(&mut waiters);
        assert_eq!(waiters[0].entry.kind, QueueKind::Resume);
        assert_eq!(waiters[1].entry.kind, QueueKind::Message);
        // Ohne Phase fällt der Beginn weg; ein neuer Compact beginnt neu.
        session.lock().compact_phase = None;
        assert!(session.lock().compact_waiting_since(9_000.0).is_none());
        session.lock().begin_preparation();
        session.lock().compact_phase = Some(CompactPhase::Ready);
        assert_eq!(session.lock().compact_waiting_since(9_000.0), Some(9_000.0));
        let _ = fs::remove_dir_all(&base);
    }

    /// Taiga 288, A1: Das Tor hält jeden Wartenden eines pausierten Vorhabens, nur den wartenden
    /// Compact nicht. `waiters` gibt ihm die Stufe `Low`, ein fälliges Fortsetzen behält `Paused`.
    #[test]
    fn a_waiting_compact_passes_in_a_paused_project_but_a_due_resume_there_does_not() {
        use crate::implementation::slots::QueueKind;
        let base = temp_base("compact-paused");
        let (registry, session) = registry_with_full_limit(&base);
        registry.add_project_for_test("p", "Vorhaben");
        registry
            .lock_projects()
            .get_mut("p")
            .expect("Vorhaben")
            .priority = ProjectPriority::Paused;
        session.lock().compact_phase = Some(CompactPhase::Ready);
        // Gegenfall im selben Vorhaben: am Kontingent pausiert, das Fortsetzen ist fällig.
        registry.add_session_for_test("r", "p", SessionStatus::Paused);
        registry.get("r").expect("Session").lock().pause_reason = Some(PauseReason::Quota {
            resets_at: Some(1.0),
            auto_resume: true,
        });
        let now = crate::sessions::auto_resume::due_at(1.0);
        let waiters = slots::without_held_resumes(registry.waiters(now), &[]);
        let stage = |key: &str| {
            waiters
                .iter()
                .find(|waiter: &&slots::Waiter| waiter.key == key)
                .map(|waiter: &slots::Waiter| (waiter.entry.kind, waiter.entry.priority))
        };
        assert_eq!(
            stage("q"),
            Some((QueueKind::Resume, ProjectPriority::Low)),
            "der Compact geht mit der Stufe niedrig"
        );
        assert_eq!(
            stage("r"),
            Some((QueueKind::Resume, ProjectPriority::Paused)),
            "das Fortsetzen trägt die Stufe des Vorhabens"
        );
        let mut countdowns = Countdowns::default();
        let seen = countdowns.releases();
        let claimed: Vec<String> = countdowns
            .pass(seen, Some(5), &[], waiters, now, now + 1.0)
            .expect("frische Zählung")
            .into_iter()
            .map(|(waiter, _): slots::Claimed| waiter.key)
            .collect();
        assert_eq!(claimed, ["q"], "Platz frei: nur der Compact bekommt ihn");
        let held: Vec<(Option<&str>, u32)> = countdowns
            .queue()
            .entries
            .iter()
            .map(|entry: &slots::QueueEntry| (entry.session_id.as_deref(), entry.position))
            .collect();
        assert_eq!(held, [(Some("r"), 0)], "das Fortsetzen wartet ohne Platz");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn an_aborted_preparation_turn_ends_without_a_new_request_once() {
        for phase in [CompactPhase::Preparing, CompactPhase::Reminded] {
            let mut state = in_phase(phase);
            state.status = SessionStatus::Running;
            state
                .abort_compact(&mut Outbox::default())
                .expect("abbrechen");
            let outbox = end_with(&mut state, TurnEnd::Completed);
            assert!(
                !outbox.compact,
                "{phase:?}: dieses Zugende bittet nicht neu"
            );
            assert!(
                outbox.turn_completed,
                "die Nachrichten gehen trotzdem hinaus"
            );
            let outbox = end_with(&mut state, TurnEnd::Completed);
            assert!(outbox.compact, "{phase:?}: das nächste Ruhen gilt wieder");
        }
        // Ruht die Session schon (kein Zug läuft), gibt es nichts zu verbrauchen.
        let mut resting = in_phase(CompactPhase::Preparing);
        resting
            .abort_compact(&mut Outbox::default())
            .expect("abbrechen");
        assert!(end_with(&mut resting, TurnEnd::Completed).compact);
        // Ein Zug, der nicht fertig endet, verbraucht den Merker auch.
        let mut failed = in_phase(CompactPhase::Preparing);
        failed.status = SessionStatus::Running;
        failed
            .abort_compact(&mut Outbox::default())
            .expect("abbrechen");
        end_with(&mut failed, TurnEnd::Failed("kaputt".to_owned()));
        assert!(!failed.compact_abort_pending);
    }

    #[test]
    fn the_chat_subject_of_the_request_and_the_reminder_shows_without_a_reference() {
        assert_eq!(
            session_entry_subject(None, Some(compact::REQUEST_SUBJECT)),
            Some("Compact vorbereiten")
        );
        assert_eq!(
            session_entry_subject(None, Some(compact::REMINDER_SUBJECT)),
            Some("Erinnerung: Compact")
        );
        assert_eq!(session_entry_subject(None, None), None);
    }

    #[test]
    fn the_compact_tool_and_the_prompt_name_each_other() {
        // `verwalter_compact_ready` steht im Werkzeug-Satz und im ersten Satz des Prompts (V1).
        use crate::mcp_access::tools::ToolSet;
        assert!(
            crate::session_tools::tools::SessionTools
                .tools()
                .iter()
                .any(|spec| spec.name == "verwalter_compact_ready")
        );
    }

    // Ab hier Taiga-Story 254: Changes je Umsetzung.

    fn git_in(dir: &Path, args: &[&str]) {
        let status = crate::processes::command("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(dir)
            .status()
            .expect("git");
        assert!(status.success(), "git {args:?}");
    }

    #[test]
    fn the_implementation_reach_shows_only_the_files_of_its_own_sessions() {
        let base = std::env::temp_dir().join(format!("verwalter-254-{}", uuid::Uuid::new_v4()));
        let repo = base.join("repo");
        fs::create_dir_all(&repo).expect("Repository");
        git_in(&repo, &["init", "-q", "-b", "main"]);
        fs::write(repo.join("start.txt"), "a\n").expect("Datei");
        git_in(&repo, &["add", "."]);
        git_in(&repo, &["commit", "-q", "-m", "start"]);
        let head = crate::processes::command("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&repo)
            .output()
            .expect("rev-parse");
        let head = String::from_utf8_lossy(&head.stdout).trim().to_owned();
        let registry = registry_with_one_slot();
        // Zwei Umsetzungen im Vorhaben `p`: `a1` ist Station von `i1`, `a2` Rückfrage zu `i1`,
        // `b1` Station von `i2`, `x` gehört zu keiner.
        registry.add_station_session_for_test("a1", "p", "i1", SessionStatus::Completed);
        registry.add_station_session_for_test("b1", "p", "i2", SessionStatus::Completed);
        registry.add_session_for_test("a2", "p", SessionStatus::Completed);
        registry.set_inquiry_for_test("a2", "i1");
        registry.add_session_for_test("x", "p", SessionStatus::Completed);
        registry
            .database
            .with(|connection| {
                connection.execute_batch("PRAGMA foreign_keys = OFF")?;
                Ok(())
            })
            .expect("Schlüssel");
        for (id, file) in [
            ("a1", "eins.txt"),
            ("a2", "zwei.txt"),
            ("b1", "drei.txt"),
            ("x", "vier.txt"),
        ] {
            fs::write(repo.join(file), "neu\n").expect("Datei");
            let path = attribution::normalize_path(&repo.join(file).to_string_lossy());
            registry
                .database
                .with(|connection| session_files::upsert_all(connection, id, &[(path, 1.0)]))
                .expect("geschrieben");
            *registry
                .get(id)
                .expect("Session")
                .repositories
                .write()
                .expect("Sperre") = vec![SessionRepository {
                name: "repo".to_owned(),
                repository_path: repo.clone(),
                base_ref: "main".to_owned(),
                base_commit: head.clone(),
                checkout: crate::worktrees::RepositoryCheckout::Main,
            }];
        }
        let shown = |anchor: &str| -> Vec<String> {
            let input = registry
                .changes_input(anchor, ChangesReach::Implementation)
                .expect("Eingabe");
            let mut paths: Vec<String> = crate::changes::load(&input)
                .repositories
                .into_iter()
                .flat_map(|repository| repository.files.into_iter().map(|file| file.path))
                .collect();
            paths.sort();
            paths
        };
        assert_eq!(shown("a1"), ["eins.txt", "zwei.txt"]);
        assert_eq!(shown("a2"), ["eins.txt", "zwei.txt"]);
        assert_eq!(shown("b1"), ["drei.txt"]);
        assert!(
            registry
                .changes_input("x", ChangesReach::Implementation)
                .is_err()
        );
        fs::remove_dir_all(&base).ok();
    }

    // Ab hier Taiga-Story 291: Ansicht „Dateien“.

    /// Ein Repository mit einem Commit und eine Registry mit den Sessions `(Kennung, Station von)` im
    /// Vorhaben `p` (dazu `m` aus `registry_with_one_slot`); jede Session hat das Repository.
    fn project_with_repo(sessions: &[(&str, Option<&str>)]) -> (SessionRegistry, PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("verwalter-291-{}", uuid::Uuid::new_v4()));
        let repo = base.join("repo");
        fs::create_dir_all(&repo).expect("Repository");
        git_in(&repo, &["init", "-q", "-b", "main"]);
        fs::write(repo.join("start.txt"), "a\n").expect("Datei");
        git_in(&repo, &["add", "."]);
        git_in(&repo, &["commit", "-q", "-m", "start"]);
        let head = crate::processes::command("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&repo)
            .output()
            .expect("rev-parse");
        let head = String::from_utf8_lossy(&head.stdout).trim().to_owned();
        let registry = registry_with_one_slot();
        registry
            .database
            .with(|connection| {
                connection.execute_batch("PRAGMA foreign_keys = OFF")?;
                Ok(())
            })
            .expect("Schlüssel");
        for (id, implementation) in sessions {
            match implementation {
                Some(implementation) => registry.add_station_session_for_test(
                    id,
                    "p",
                    implementation,
                    SessionStatus::Completed,
                ),
                None => registry.add_session_for_test(id, "p", SessionStatus::Completed),
            }
            *registry
                .get(id)
                .expect("Session")
                .repositories
                .write()
                .expect("Sperre") = vec![SessionRepository {
                name: "repo".to_owned(),
                repository_path: repo.clone(),
                base_ref: "main".to_owned(),
                base_commit: head.clone(),
                checkout: crate::worktrees::RepositoryCheckout::Main,
            }];
        }
        (registry, repo, base)
    }

    fn history_ids(registry: &SessionRegistry, anchor: &str, reach: ChangesReach) -> Vec<String> {
        let (_, sessions, _) = registry.history_input(anchor, reach).expect("Verlauf");
        let mut ids: Vec<String> = sessions.into_iter().map(|session| session.id).collect();
        ids.sort();
        ids
    }

    #[test]
    fn files_history_in_the_session_reach_lists_only_that_session() {
        let (registry, _, base) = project_with_repo(&[("a1", Some("i1")), ("b1", Some("i2"))]);
        assert_eq!(history_ids(&registry, "a1", ChangesReach::Session), ["a1"]);
        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn files_history_in_the_implementation_reach_lists_only_its_station_sessions() {
        let (registry, _, base) = project_with_repo(&[
            ("a1", Some("i1")),
            ("a2", None),
            ("b1", Some("i2")),
            ("x", None),
        ]);
        registry.set_inquiry_for_test("a2", "i1");
        // Stationen und Rückfragen derselben Umsetzung, von jeder ihrer Sessions aus.
        assert_eq!(
            history_ids(&registry, "a1", ChangesReach::Implementation),
            ["a1", "a2"]
        );
        assert_eq!(
            history_ids(&registry, "a2", ChangesReach::Implementation),
            ["a1", "a2"]
        );
        assert_eq!(
            history_ids(&registry, "b1", ChangesReach::Implementation),
            ["b1"]
        );
        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn files_history_in_the_project_reach_lists_every_session_of_the_project() {
        let (registry, _, base) =
            project_with_repo(&[("a1", Some("i1")), ("b1", Some("i2")), ("x", None)]);
        assert_eq!(
            history_ids(&registry, "a1", ChangesReach::Project),
            ["a1", "b1", "m", "x"]
        );
        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn files_history_without_an_implementation_fails_like_changes_input() {
        let (registry, _, base) = project_with_repo(&[("x", None)]);
        let from_history = registry
            .history_input("x", ChangesReach::Implementation)
            .err()
            .expect("Fehler");
        let from_changes = registry
            .changes_input("x", ChangesReach::Implementation)
            .err()
            .expect("Fehler");
        assert_eq!(format!("{from_history:?}"), format!("{from_changes:?}"));
        fs::remove_dir_all(&base).ok();
    }

    fn diff_comment(key: &str) -> ReviewComment {
        ReviewComment {
            target: CommentTarget::Diff,
            repository_key: key.to_owned(),
            repository_name: "repo".to_owned(),
            path: "start.txt".to_owned(),
            kind: crate::changes::model::DiffLineKind::Added,
            line: 1,
            code: "a".to_owned(),
            text: "Anmerkung".to_owned(),
        }
    }

    #[test]
    fn a_comment_folder_that_resolved_in_the_session_reach_still_resolves() {
        let (registry, repo, base) = project_with_repo(&[("a1", Some("i1"))]);
        let input = registry
            .changes_input("a1", ChangesReach::Session)
            .expect("Eingabe");
        let key = sources::sources(&input).remove(0).key;
        let folders = registry.comment_folders("a1", &[diff_comment(&key)]);
        assert_eq!(folders, vec![Some(repo)]);
        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn a_comment_on_a_file_of_another_session_of_the_project_resolves() {
        let (registry, repo, base) = project_with_repo(&[("a1", Some("i1")), ("b1", Some("i2"))]);
        // `b1` schreibt in einem verknüpften Arbeitsbaum, den `a1` nie angefasst hat.
        let linked = base.join("linked");
        git_in(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "ticket",
                &linked.to_string_lossy(),
            ],
        );
        fs::write(linked.join("neu.txt"), "neu\n").expect("Datei");
        let path = attribution::normalize_path(&linked.join("neu.txt").to_string_lossy());
        registry
            .database
            .with(|connection| session_files::upsert_all(connection, "b1", &[(path, 1.0)]))
            .expect("geschrieben");
        let project = registry
            .changes_input("a1", ChangesReach::Project)
            .expect("Eingabe");
        let canonical = fs::canonicalize(&linked).expect("Ordner");
        let entry = sources::sources(&project)
            .into_iter()
            .find(|entry| fs::canonicalize(&entry.dir).ok() == Some(canonical.clone()))
            .expect("Eintrag im Vorhaben");
        // In der Reichweite Session kennt `a1` ihn nicht: dort wäre der Kommentar unauflösbar gewesen.
        let own = registry
            .changes_input("a1", ChangesReach::Session)
            .expect("Eingabe");
        assert!(
            sources::sources(&own)
                .iter()
                .all(|source| source.key != entry.key)
        );
        let folders = registry.comment_folders("a1", &[diff_comment(&entry.key)]);
        assert_eq!(folders, vec![Some(entry.dir)]);
        fs::remove_dir_all(&base).ok();
    }

    #[cfg(not(windows))]
    #[test]
    fn the_key_migration_restores_case_and_slashes_from_the_file_system() {
        let (registry, repo, base) = project_with_repo(&[("x", None)]);
        fs::create_dir_all(repo.join("Src")).expect("Ordner");
        fs::write(repo.join("Src/Main.RS"), "neu\n").expect("Datei");
        let old_key = repo
            .join("Src/Main.RS")
            .to_string_lossy()
            .to_lowercase()
            .replace('/', "\\");
        let shown = |registry: &SessionRegistry| -> Vec<String> {
            let input = registry
                .changes_input("x", ChangesReach::Session)
                .expect("Eingabe");
            crate::changes::load(&input)
                .repositories
                .into_iter()
                .flat_map(|repository| repository.files.into_iter().map(|file| file.path))
                .collect()
        };
        registry
            .database
            .with(|connection| {
                connection.execute(
                    "INSERT INTO session_files (session_id, path, touched_at, first_touched_at) \
                     VALUES ('x', ?1, 1.0, 1.0)",
                    [&old_key],
                )?;
                Ok(())
            })
            .expect("alte Zeile");
        assert!(shown(&registry).is_empty());
        registry
            .database
            .with(|connection| session_files::rekey_to_file_system(connection))
            .expect("Migration");
        let keys: Vec<String> = registry
            .database
            .with(|connection| session_files::load_for(connection, &["x".to_owned()]))
            .expect("Zeilen")
            .into_keys()
            .collect();
        assert_eq!(
            keys,
            [repo.join("Src/Main.RS").to_string_lossy().into_owned()]
        );
        assert_eq!(shown(&registry), ["Src/Main.RS"]);
        fs::remove_dir_all(&base).ok();
    }
}

#[cfg(test)]
mod command_tests {
    use super::*;
    use crate::agents::claude::translate::Translator;
    use crate::runs::model::{ProgressUnit, RunProgress};

    const FOREGROUND: &str = include_str!("../agents/claude/testdata/vordergrund.jsonl");
    const TIMEOUT: &str = include_str!("../agents/claude/testdata/zeitlimit.jsonl");

    fn state() -> SessionState {
        SessionState::new(
            "Test".to_owned(),
            ModelId::Sonnet,
            Effort::Medium,
            Mode::Manual,
        )
    }

    /// Spielt die Zeilen einer Aufzeichnung durch den Übersetzer in den Zustand einer Session.
    fn replay(lines: &[&str]) -> SessionState {
        let mut translator = Translator::default();
        let mut state = state();
        let mut outbox = Outbox::default();
        for line in lines {
            for event in translator.handle_line(line) {
                state.apply_event(&mut outbox, event);
            }
        }
        state
    }

    fn index_of(recording: &str, needle: &str) -> usize {
        recording
            .lines()
            .position(|line: &str| line.contains(needle))
            .expect("Zeile der Aufzeichnung")
    }

    #[test]
    fn a_foreground_command_shows_up_once_with_its_task() {
        let lines: Vec<&str> = FOREGROUND.lines().collect();
        let state = replay(&lines);
        assert_eq!(state.background.len(), 1);
        let item = &state.background[0];
        assert_eq!(item.kind, BackgroundKind::Command);
        assert_eq!(item.state, BackgroundState::Completed);
        assert_eq!(item.task_id.as_deref(), Some("bfkgtw9z1"));
    }

    #[test]
    fn a_command_past_its_time_limit_becomes_the_same_process() {
        let lines: Vec<&str> = TIMEOUT.lines().collect();
        let state = replay(&lines);
        assert_eq!(state.background.len(), 1);
        let item = &state.background[0];
        assert_eq!(item.kind, BackgroundKind::Process);
        assert_eq!(item.task_id.as_deref(), Some("benonhjwg"));
        // Das Ende kommt erst mit `task_notification` am Schluss der Aufzeichnung.
        assert_eq!(item.state, BackgroundState::Completed);
    }

    #[test]
    fn a_command_moved_to_the_background_stays_running_in_both_orders() {
        let lines: Vec<&str> = TIMEOUT.lines().collect();
        let updated = index_of(TIMEOUT, "\"is_backgrounded\":true");
        let result = index_of(TIMEOUT, "\"type\":\"tool_result\"");
        let end = index_of(TIMEOUT, "\"subtype\":\"task_notification\"");
        for swap in [false, true] {
            let mut order: Vec<&str> = lines[..end].to_vec();
            if swap {
                order.swap(updated, result);
            }
            let state = replay(&order);
            assert_eq!(state.background.len(), 1, "swap {swap}");
            let item = &state.background[0];
            assert_eq!(item.kind, BackgroundKind::Process, "swap {swap}");
            assert!(item.is_running(), "swap {swap}: {:?}", item.state);
        }
    }

    #[test]
    fn a_command_moved_to_the_background_leaves_no_run_record_in_either_order() {
        let lines: Vec<&str> = TIMEOUT.lines().collect();
        let end = index_of(TIMEOUT, "\"subtype\":\"task_notification\"");
        for swap in [false, true] {
            let mut order: Vec<&str> = lines[..end].to_vec();
            if swap {
                order.swap(
                    index_of(TIMEOUT, "\"is_backgrounded\":true"),
                    index_of(TIMEOUT, "\"type\":\"tool_result\""),
                );
            }
            let mut translator = Translator::default();
            let mut state = state();
            let mut outbox = Outbox::default();
            for line in order {
                for event in translator.handle_line(line) {
                    state.apply_event(&mut outbox, event);
                }
            }
            assert!(outbox.run_records.is_empty(), "swap {swap}");
            assert_eq!(state.background.len(), 1, "swap {swap}");
            assert_eq!(state.background[0].kind, BackgroundKind::Process);
            assert!(state.background[0].is_running(), "swap {swap}");
        }
    }

    #[test]
    fn a_command_moved_to_the_background_is_stopped_by_its_task() {
        let mut state = state();
        let mut outbox = Outbox::default();
        for id in ["t1", "t2"] {
            state.apply_event(
                &mut outbox,
                AgentEvent::CommandStarted {
                    tool_use_id: id.to_owned(),
                    command: "make".to_owned(),
                    description: None,
                },
            );
        }
        state.apply_event(
            &mut outbox,
            AgentEvent::CommandBackgrounded {
                tool_use_id: "t1".to_owned(),
                task_id: "task9".to_owned(),
            },
        );
        assert_eq!(
            state.stop_target("t1").as_deref(),
            Some("task9"),
            "angehalten wird der Vorgang"
        );
        assert_eq!(state.stop_target("t2"), None, "ein Befehl im Vordergrund");
    }

    #[test]
    fn the_stop_request_names_the_task_of_the_entry_not_its_own_id() {
        let mut state = state();
        let mut outbox = Outbox::default();
        state.apply_event(
            &mut outbox,
            AgentEvent::CommandStarted {
                tool_use_id: "t1".to_owned(),
                command: "make".to_owned(),
                description: None,
            },
        );
        state.apply_event(
            &mut outbox,
            AgentEvent::CommandBackgrounded {
                tool_use_id: "t1".to_owned(),
                task_id: "task9".to_owned(),
            },
        );
        let request = state.stop_request("t1").expect("läuft");
        assert_eq!(request["subtype"], "stop_task");
        assert_eq!(request["task_id"], "task9");
        assert_eq!(state.stop_request("gibt-es-nicht"), None);
    }

    #[test]
    fn an_ended_process_has_nothing_to_stop() {
        let mut state = state();
        let mut outbox = Outbox::default();
        running_process(&mut state, &mut outbox);
        assert_eq!(state.stop_target("b1").as_deref(), Some("b1"));
        state.background[0].state = BackgroundState::Completed;
        assert_eq!(state.stop_target("b1"), None);
        assert_eq!(state.stop_request("b1"), None);
    }

    #[test]
    fn the_moment_of_a_progress_change_is_kept_and_stays_while_only_the_line_changes() {
        let mut state = state();
        let mut outbox = Outbox::default();
        running_process(&mut state, &mut outbox);
        let reading = |done: u32, line: &str| {
            Some((
                Some(RunProgress {
                    done,
                    total: 4,
                    unit: ProgressUnit::Count,
                }),
                Some(line.to_owned()),
            ))
        };
        assert_eq!(state.background[0].progress_at, None);
        assert!(state.apply_live_run(&mut outbox, "b1", reading(1, "[1/4]")));
        let first = state.background[0].progress_at.expect("gesetzt");
        state.background[0].progress_at = Some(first - 5000.0);
        assert!(state.apply_live_run(&mut outbox, "b1", reading(1, "[1/4] weiter")));
        assert_eq!(
            state.background[0].progress_at,
            Some(first - 5000.0),
            "nur die Zeile wechselte"
        );
        assert!(state.apply_live_run(&mut outbox, "b1", reading(2, "[2/4]")));
        assert!(
            state.background[0].progress_at > Some(first - 5000.0),
            "done wechselte"
        );
    }

    #[test]
    fn the_description_of_a_command_arrives_at_its_background_item() {
        let mut state = state();
        let mut outbox = Outbox::default();
        state.apply_event(
            &mut outbox,
            AgentEvent::CommandStarted {
                tool_use_id: "t1".to_owned(),
                command: "cargo test".to_owned(),
                description: Some("Tests laufen lassen".to_owned()),
            },
        );
        assert_eq!(state.background[0].title, "cargo test");
        assert_eq!(
            state.background[0].description.as_deref(),
            Some("Tests laufen lassen")
        );
    }

    #[test]
    fn an_old_item_without_the_new_fields_still_loads() {
        let json = r#"{"id":"a","toolUseId":"t","kind":"command","state":"completed","title":"ls","startedAt":1.0,"endedAt":null,"exitCode":0,"url":null,"outputFile":null,"subagentType":null,"model":null,"toolUses":0,"steps":[],"result":null}"#;
        let item: BackgroundItem = serde_json::from_str(json).expect("alter Eintrag liest");
        assert_eq!(item.task_id, None);
        assert_eq!(item.description, None);
        let entry =
            r#"{"kind":"tool","seq":0,"toolUseId":"t","tool":"Bash","target":"ls","state":"done"}"#;
        let entry: ChatEntry = serde_json::from_str(entry).expect("alter Eintrag liest");
        assert!(matches!(
            entry,
            ChatEntry::Tool {
                description: None,
                ..
            }
        ));
    }

    #[test]
    fn the_running_command_is_the_oldest_foreground_command_that_still_runs() {
        let mut state = state();
        let mut outbox = Outbox::default();
        assert!(state.running_command().is_none());
        for id in ["t1", "t2"] {
            state.apply_event(
                &mut outbox,
                AgentEvent::CommandStarted {
                    tool_use_id: id.to_owned(),
                    command: format!("cmd {id}"),
                    description: None,
                },
            );
        }
        state.background[0].started_at = 1.0;
        state.background[1].started_at = 2.0;
        assert_eq!(
            state.running_command().map(|run| run.command),
            Some("cmd t1".to_owned())
        );
        state.apply_event(
            &mut outbox,
            AgentEvent::CommandFinished {
                tool_use_id: "t1".to_owned(),
                output: String::new(),
                exit_code: Some(0),
            },
        );
        assert_eq!(
            state.running_command().map(|run| run.command),
            Some("cmd t2".to_owned())
        );
        assert_eq!(outbox.run_records.len(), 1);
        assert!(outbox.summary_dirty);
    }

    fn running_process(state: &mut SessionState, outbox: &mut Outbox) {
        state.apply_event(
            outbox,
            AgentEvent::TaskStarted {
                task_id: "b1".to_owned(),
                tool_use_id: "t1".to_owned(),
                kind: TaskKind::Process,
                title: "make".to_owned(),
                subagent_type: None,
                description: None,
            },
        );
        state.apply_event(
            outbox,
            AgentEvent::TaskOutputFile {
                tool_use_id: "t1".to_owned(),
                path: "out.output".to_owned(),
            },
        );
    }

    #[test]
    fn a_process_with_an_output_file_gets_exactly_one_watcher() {
        let mut state = state();
        let mut outbox = Outbox::default();
        running_process(&mut state, &mut outbox);
        assert_eq!(
            outbox.run_watches,
            vec![("b1".to_owned(), "out.output".to_owned())]
        );
        // Derselbe Eintrag ein zweites Mal (etwa nach dem Wechsel in den Hintergrund): kein zweiter.
        state.watch_run(&mut outbox, 0);
        assert_eq!(outbox.run_watches.len(), 1);
    }

    #[test]
    fn a_live_reading_marks_the_summary_only_when_it_changed() {
        let mut state = state();
        let mut outbox = Outbox::default();
        running_process(&mut state, &mut outbox);
        let reading = || {
            Some((
                Some(RunProgress {
                    done: 1,
                    total: 4,
                    unit: ProgressUnit::Count,
                }),
                Some("[1/4]".to_owned()),
            ))
        };
        outbox.background_changed = false;
        outbox.background.clear();
        assert!(state.apply_live_run(&mut outbox, "b1", reading()));
        assert!(outbox.live_changed);
        assert!(outbox.background_changed, "die Karten laden nach");
        assert!(outbox.background.is_empty(), "gespeichert wird später");
        outbox.live_changed = false;
        outbox.background_changed = false;
        assert!(state.apply_live_run(&mut outbox, "b1", reading()));
        assert!(!outbox.live_changed, "gleicher Stand meldet nichts");
        assert!(!outbox.background_changed, "gleicher Stand meldet nichts");
        // Eine fehlende Datei lässt den Stand stehen.
        assert!(state.apply_live_run(&mut outbox, "b1", None));
        assert!(!outbox.live_changed);
        assert_eq!(state.background[0].last_line.as_deref(), Some("[1/4]"));
    }

    #[test]
    fn the_watcher_of_an_ended_entry_stops_and_clears_its_mark() {
        let mut state = state();
        let mut outbox = Outbox::default();
        running_process(&mut state, &mut outbox);
        state.background[0].state = BackgroundState::Completed;
        assert!(!state.apply_live_run(&mut outbox, "b1", None));
        assert!(!state.watched_runs.contains("b1"));
    }
}

#[cfg(test)]
mod summary_tests {
    use super::*;
    use crate::runs::normalize::command_key;

    fn state() -> SessionState {
        SessionState::new(
            "Test".to_owned(),
            ModelId::Sonnet,
            Effort::Medium,
            Mode::Manual,
        )
    }

    fn session(project_id: Option<&str>, state: SessionState) -> Session {
        Session {
            id: "s".to_owned(),
            project_id: project_id.map(str::to_owned),
            sprint_id: project_id.is_none().then(|| "sp".to_owned()),
            number: 1,
            workspace: PathBuf::new(),
            repositories: RwLock::new(Vec::new()),
            database: Arc::new(Database::open(Path::new(":memory:")).expect("Datenbank")),
            state: Mutex::new(state),
            deleted: AtomicBool::new(false),
        }
    }

    fn start_command(state: &mut SessionState, outbox: &mut Outbox) {
        state.apply_event(
            outbox,
            AgentEvent::CommandStarted {
                tool_use_id: "t1".to_owned(),
                command: "make".to_owned(),
                description: None,
            },
        );
    }

    #[test]
    fn the_summary_carries_the_activity_the_thinking_and_the_running_command() {
        let mut state = state();
        let mut outbox = Outbox::default();
        state.set_status(&mut outbox, SessionStatus::Running);
        state.apply_event(&mut outbox, AgentEvent::ThinkingStarted);
        start_command(&mut state, &mut outbox);
        let session = session(Some("p"), state);
        let summary = summarize(&session, &session.lock());
        assert!(summary.thinking_since.is_some());
        assert_eq!(
            summary.running_command.map(|run| run.command).as_deref(),
            Some("make")
        );
        assert_eq!(summary.activity.map(|count| count.scripts), Some(1));
    }

    #[test]
    fn unset_optional_activity_fields_are_left_out_of_the_json_not_sent_as_null() {
        let session = session(Some("p"), state());
        let summary = serde_json::to_value(summarize(&session, &session.lock())).expect("json");
        for key in ["activity", "runningCommand", "thinkingSince"] {
            assert!(summary.get(key).is_none(), "{key} fehlt statt null");
        }
        let item = BackgroundItem {
            id: "a".to_owned(),
            tool_use_id: "t".to_owned(),
            kind: BackgroundKind::Subagent,
            state: BackgroundState::Running,
            title: "x".to_owned(),
            started_at: 0.0,
            ended_at: None,
            exit_code: None,
            url: None,
            output_file: None,
            subagent_type: None,
            model: None,
            tool_uses: 0,
            steps: vec![SubagentStep {
                tool: String::new(),
                target: String::new(),
                text: None,
                at: None,
            }],
            result: None,
            task_id: None,
            description: None,
            expected_ms: None,
            progress: None,
            progress_at: None,
            last_line: None,
        };
        let json = serde_json::to_value(&item).expect("json");
        for key in [
            "taskId",
            "description",
            "expectedMs",
            "progress",
            "lastLine",
        ] {
            assert!(json.get(key).is_none(), "{key} fehlt statt null");
        }
        assert!(json["steps"][0].get("text").is_none());
    }

    #[test]
    fn unset_serde_default_fields_of_the_summary_are_left_out_of_the_json() {
        let session = session(Some("p"), state());
        let summary = serde_json::to_value(summarize(&session, &session.lock())).expect("json");
        for key in ["compactPhase", "questionRelay"] {
            assert!(summary.get(key).is_none(), "{key} fehlt statt null");
        }
    }

    #[test]
    fn a_live_reading_alone_yields_a_changed_summary() {
        let session = session(Some("p"), state());
        let state = session.lock();
        let mut outbox = Outbox::default();
        assert!(changed_summary(&session, &state, &outbox).is_none());
        outbox.live_changed = true;
        assert!(changed_summary(&session, &state, &outbox).is_some());
        session.deleted.store(true, Ordering::SeqCst);
        assert!(
            changed_summary(&session, &state, &outbox).is_none(),
            "eine gelöschte Session sendet keine"
        );
    }

    #[test]
    fn the_start_of_a_command_dirties_the_summary() {
        let mut state = state();
        let mut outbox = Outbox::default();
        start_command(&mut state, &mut outbox);
        assert!(outbox.summary_dirty);
        assert!(state.running_command().is_some());
    }

    #[test]
    fn interrupting_a_running_command_reports_the_summary_and_clears_the_activity() {
        let mut state = state();
        let mut outbox = Outbox::default();
        start_command(&mut state, &mut outbox);
        outbox.summary_dirty = false;
        state.interrupt_background(&mut outbox);
        assert!(outbox.summary_dirty);
        assert!(state.activity().is_none());
        assert!(state.running_command().is_none());
    }

    #[test]
    fn a_session_without_a_project_neither_estimates_nor_remembers_runs() {
        let mut state = state();
        let mut outbox = Outbox::default();
        start_command(&mut state, &mut outbox);
        let session = session(None, state);
        // Ein anderes Vorhaben hat „make“ schon gemerkt; ohne Vorhaben darf es nicht hineinreden.
        session
            .database
            .with(|connection| runs::record(connection, "other", "make", 8000.0, 1.0))
            .expect("Lauf eines anderen Vorhabens");
        let mut state = session.lock();
        estimate_run_starts(&session, &mut state, &mut outbox);
        assert_eq!(state.background[0].expected_ms, None);
        state.apply_event(
            &mut outbox,
            AgentEvent::CommandFinished {
                tool_use_id: "t1".to_owned(),
                output: String::new(),
                exit_code: Some(0),
            },
        );
        state.background[0].started_at = state.background[0].ended_at.unwrap_or(0.0) - 5000.0;
        outbox.run_records[0].1 = 5000.0;
        record_runs(&session, &mut state, &outbox);
        let stored = session
            .database
            .with(|connection| {
                Ok(
                    crate::db::runs::recent_durations(connection, &command_key("make"), None, 10)?
                        .len(),
                )
            })
            .expect("lesen");
        assert_eq!(stored, 1, "nur der Lauf des anderen Vorhabens");
    }
}

#[cfg(test)]
mod activity_tests {
    use super::*;

    fn state() -> SessionState {
        SessionState::new(
            "Test".to_owned(),
            ModelId::Sonnet,
            Effort::Medium,
            Mode::Manual,
        )
    }

    fn running() -> (SessionState, Outbox) {
        let mut state = state();
        let mut outbox = Outbox::default();
        state.set_status(&mut outbox, SessionStatus::Running);
        (state, Outbox::default())
    }

    fn subagent(state: &mut SessionState, outbox: &mut Outbox, id: &str) {
        state.start_background(
            outbox,
            id.to_owned(),
            format!("use-{id}"),
            BackgroundKind::Subagent,
            "Aufgabe".to_owned(),
            None,
        );
    }

    fn step_text(state: &mut SessionState, outbox: &mut Outbox, text: &str) {
        state.apply_event(
            outbox,
            AgentEvent::SubagentText {
                parent_tool_use_id: "use-a".to_owned(),
                text: text.to_owned(),
            },
        );
    }

    #[test]
    fn a_text_step_comes_in_addition_to_the_result() {
        let (mut state, mut outbox) = running();
        subagent(&mut state, &mut outbox, "a");
        step_text(&mut state, &mut outbox, "Ich prüfe zuerst die Tests.");
        let item = &state.background[0];
        assert_eq!(item.result.as_deref(), Some("Ich prüfe zuerst die Tests."));
        assert_eq!(item.steps.len(), 1);
        assert_eq!(
            item.steps[0].text.as_deref(),
            Some("Ich prüfe zuerst die Tests.")
        );
        assert!(item.steps[0].tool.is_empty() && item.steps[0].target.is_empty());
    }

    #[test]
    fn a_text_step_is_cut_at_a_character_boundary() {
        let (mut state, mut outbox) = running();
        subagent(&mut state, &mut outbox, "a");
        // Ein Mehrbyte-Zeichen steht genau an Position 2000 und dahinter.
        let long = format!("{}ä{}", "a".repeat(MAX_STEP_TEXT_CHARS - 1), "ö".repeat(10));
        step_text(&mut state, &mut outbox, &long);
        let shown = state.background[0].steps[0].text.clone().expect("Text");
        assert_eq!(shown.chars().count(), MAX_STEP_TEXT_CHARS + 1);
        assert!(shown.ends_with("ä…"), "{shown}");
        assert_eq!(state.background[0].result.as_deref(), Some(long.as_str()));
        step_text(&mut state, &mut outbox, &"b".repeat(MAX_STEP_TEXT_CHARS));
        assert_eq!(
            state.background[0].steps[1].text.as_deref().map(str::len),
            Some(MAX_STEP_TEXT_CHARS),
            "genau 2000 Zeichen bleiben ungekürzt"
        );
    }

    #[test]
    fn text_and_tool_steps_share_the_limit_of_200() {
        let (mut state, mut outbox) = running();
        subagent(&mut state, &mut outbox, "a");
        for number in 0..MAX_SUBAGENT_STEPS {
            state.apply_event(
                &mut outbox,
                AgentEvent::SubagentStep {
                    parent_tool_use_id: "use-a".to_owned(),
                    tool: "Read".to_owned(),
                    target: number.to_string(),
                    used_paths: Vec::new(),
                },
            );
        }
        step_text(&mut state, &mut outbox, "neu");
        let steps = &state.background[0].steps;
        assert_eq!(steps.len(), MAX_SUBAGENT_STEPS);
        assert_eq!(steps[0].target, "1", "der älteste fällt weg");
        assert_eq!(steps[MAX_SUBAGENT_STEPS - 1].text.as_deref(), Some("neu"));
    }

    #[test]
    fn a_new_step_carries_the_time_it_arrived_and_an_old_one_has_none() {
        let (mut state, mut outbox) = running();
        subagent(&mut state, &mut outbox, "a");
        state.apply_event(
            &mut outbox,
            AgentEvent::SubagentStep {
                parent_tool_use_id: "use-a".to_owned(),
                tool: "Read".to_owned(),
                target: "a.rs".to_owned(),
                used_paths: Vec::new(),
            },
        );
        step_text(&mut state, &mut outbox, "Fertig.");
        let item = &state.background[0];
        for step in &item.steps {
            assert!(step.at.is_some_and(|at: f64| at >= item.started_at));
        }
        let old: SubagentStep =
            serde_json::from_str(r#"{"tool":"Read","target":"a.rs"}"#).expect("alter Schritt");
        assert_eq!(old.at, None);
        let json = serde_json::to_value(&old).expect("json");
        assert!(json.get("at").is_none(), "at fehlt statt null");
    }

    #[test]
    fn an_old_step_without_text_still_loads() {
        let step: SubagentStep =
            serde_json::from_str(r#"{"tool":"Read","target":"a.rs"}"#).expect("alter Schritt");
        assert_eq!(step.text, None);
    }

    fn thinking(state: &mut SessionState, outbox: &mut Outbox) {
        state.apply_event(outbox, AgentEvent::ThinkingStarted);
    }

    #[test]
    fn thinking_since_is_set_once_while_running() {
        let (mut state, mut outbox) = running();
        thinking(&mut state, &mut outbox);
        let first = state.thinking_since.expect("gesetzt");
        assert!(outbox.summary_dirty);
        thinking(&mut state, &mut outbox);
        assert_eq!(state.thinking_since, Some(first), "der Beginn bleibt");
    }

    #[test]
    fn thinking_since_is_cleared_by_anything_else() {
        let events: Vec<(&str, AgentEvent)> = vec![
            ("Text", AgentEvent::Text("hallo".to_owned())),
            (
                "Thinking",
                AgentEvent::Thinking {
                    text: "x".to_owned(),
                    seconds: 1,
                },
            ),
            (
                "ToolStarted",
                AgentEvent::ToolStarted {
                    tool_use_id: "t".to_owned(),
                    tool: "Read".to_owned(),
                    target: "a".to_owned(),
                    description: None,
                    used_paths: Vec::new(),
                    input: String::new(),
                    input_truncated: false,
                },
            ),
            (
                "TurnEnded",
                AgentEvent::TurnEnded {
                    end: TurnEnd::Completed,
                    context_window: None,
                    denials: Vec::new(),
                    total_cost_usd: None,
                },
            ),
        ];
        for (name, event) in events {
            let (mut state, mut outbox) = running();
            thinking(&mut state, &mut outbox);
            assert!(state.thinking_since.is_some(), "{name}: gesetzt");
            outbox.summary_dirty = false;
            state.apply_event(&mut outbox, event);
            assert_eq!(state.thinking_since, None, "{name}: gelöscht");
            assert!(outbox.summary_dirty, "{name}: gemeldet");
        }
    }

    #[test]
    fn thinking_since_is_cleared_by_every_status_but_running() {
        for status in [
            SessionStatus::Waiting,
            SessionStatus::Completed,
            SessionStatus::Paused,
            SessionStatus::Error,
            SessionStatus::Cancelled,
        ] {
            let (mut state, mut outbox) = running();
            thinking(&mut state, &mut outbox);
            state.set_status(&mut outbox, status);
            assert_eq!(state.thinking_since, None, "{status:?}");
        }
    }

    #[test]
    fn thinking_since_is_not_set_without_running() {
        let mut state = state();
        let mut outbox = Outbox::default();
        assert_ne!(state.status, SessionStatus::Running);
        thinking(&mut state, &mut outbox);
        assert_eq!(state.thinking_since, None);
    }

    #[test]
    fn the_activity_counts_agents_and_scripts_without_an_address() {
        let (mut state, mut outbox) = running();
        assert!(state.activity().is_none(), "ohne Einträge keine Zählung");
        subagent(&mut state, &mut outbox, "a");
        for (id, kind) in [
            ("c", BackgroundKind::Command),
            ("p", BackgroundKind::Process),
            ("s", BackgroundKind::Process),
        ] {
            state.start_background(
                &mut outbox,
                id.to_owned(),
                format!("use-{id}"),
                kind,
                "sleep 9".to_owned(),
                None,
            );
        }
        let server = state.background_index(|item: &BackgroundItem| item.id == "s");
        state.background[server.expect("Server")].url = Some("http://localhost:5173".to_owned());
        let count = state.activity().expect("Zählung");
        assert_eq!((count.agents, count.scripts), (1, 2));
        let oldest = state
            .background
            .iter()
            .map(|item| item.started_at)
            .fold(f64::INFINITY, f64::min);
        assert!(
            (count.since - oldest).abs() < f64::EPSILON,
            "ältester Start"
        );
    }

    #[test]
    fn the_activity_changes_when_an_entry_starts_or_ends() {
        let (mut state, mut outbox) = running();
        subagent(&mut state, &mut outbox, "a");
        assert!(outbox.summary_dirty, "ein Start ändert die Zählung");
        outbox.summary_dirty = false;
        state.end_task(&mut outbox, "a", TaskEnd::Completed, None, None);
        assert!(outbox.summary_dirty, "ein Ende ändert die Zählung");
        assert!(state.activity().is_none(), "beendet zählt nicht");
    }
}
