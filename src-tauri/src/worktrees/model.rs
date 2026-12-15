//! Typen der Worktrees je Vorhaben (ADR 093) über die Tauri-Grenze. `//` statt `///`, damit nichts in
//! die Bindings gerät.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::CommandError;

// Wer den Worktree angelegt hat: das Werkzeug eines Agenten, der Plan, der Nutzer oder die Übernahme
// von Bestand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum WorktreeOrigin {
    Tool,
    Plan,
    User,
    Adopted,
}

impl WorktreeOrigin {
    /// Der Text in der Spalte `worktrees.origin`.
    pub fn text(self) -> &'static str {
        match self {
            WorktreeOrigin::Tool => "tool",
            WorktreeOrigin::Plan => "plan",
            WorktreeOrigin::User => "user",
            WorktreeOrigin::Adopted => "adopted",
        }
    }

    pub fn from_text(text: &str) -> WorktreeOrigin {
        match text {
            "plan" => WorktreeOrigin::Plan,
            "user" => WorktreeOrigin::User,
            "adopted" => WorktreeOrigin::Adopted,
            _ => WorktreeOrigin::Tool,
        }
    }
}

// Ob eine Station in einem Worktree schreiben darf.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum WorktreeAccess {
    Write,
    Read,
}

// Was Git über den Worktree sagt: `missing` der Ordner fehlt (verwaist), `dirtyFiles` die Zeilen von
// `git status --porcelain`, `pushed` `origin/<Branch>` steht und `unpushedCommits` ist 0, `merged` HEAD
// steckt in `origin/<Basis>` oder ist dort gesquasht.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeState {
    pub missing: bool,
    pub dirty_files: u32,
    pub unpushed_commits: u32,
    pub pushed: bool,
    pub merged: bool,
}

impl WorktreeState {
    // Sicher heißt: nichts geht verloren, wenn der Ordner verschwindet.
    pub fn is_safe(&self) -> bool {
        self.dirty_files == 0 && self.unpushed_commits == 0 && (self.pushed || self.merged)
    }
}

// Die Station, der der Plan den Worktree zuweist (Lane agenten).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeStation {
    pub implementation_id: String,
    pub station_id: String,
    pub label: String,
    pub access: WorktreeAccess,
    pub done: bool,
}

// Die Bitte, den Worktree freizugeben; `bySessionId` fehlt beim Archivieren.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseRequest {
    pub at: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub by_session_id: Option<String>,
    pub reason: String,
}

// Ein aktiver Worktree des Vorhabens. `repository` ist der Name wie in der Übersicht, bei einem
// inneren Repository `<Ordner>/<Name>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeView {
    #[ts(type = "number")]
    pub id: i64,
    pub repository: String,
    pub path: String,
    pub branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub base: Option<String>,
    pub origin: WorktreeOrigin,
    pub state: WorktreeState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size_bytes: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub measured_at: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub station: Option<WorktreeStation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub release_requested: Option<ReleaseRequest>,
}

// Ein Worktree-Ordner (`.worktrees/` oder `-wt-`) der Repositories des Vorhabens, den Git kennt und der
// Verwalter nicht führt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct UnmanagedWorktree {
    pub repository: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub branch: Option<String>,
    pub state: WorktreeState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size_bytes: Option<f64>,
}

// Der Bestand für „Bestand aufräumen“ (Story 503): der frische Bestand nach `git worktree prune` und
// `git fetch origin` je Repository mit Git. `fetched` zählt die Repositories, deren Abruf gelang,
// `fetch_failed` die, deren Abruf scheiterte (deren Zustand ist dann der vom letzten Abruf); `pruned` nennt
// die Ordner der Einträge, die Git ohne Ordner ausgetragen hat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StockCleanup {
    pub items: Vec<UnmanagedWorktree>,
    pub fetched: u32,
    pub fetch_failed: u32,
    pub pruned: Vec<String>,
}

// Freier Platz auf dem Dateisystem, auf dem die Worktrees eines Repositorys liegen. `volume` ist die
// Kennung des Dateisystems (Unix `st_dev`, Windows Laufwerkswurzel).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DiskSpace {
    pub repository: String,
    pub parent: String,
    pub volume: String,
    pub free_bytes: f64,
    pub total_bytes: f64,
    pub warn_below_bytes: f64,
    pub need_bytes: f64,
}

// Die Basen für „Neuer Worktree“: die `origin/*`-Branches des Repositorys, sortiert, ohne `origin/HEAD`, und die
// Vorwahl (D5): `origin/<ausgecheckter Branch des Haupt-Checkouts>`. Ohne Vorwahl, wenn der Haupt-Checkout keinen
// Branch hat und es keinen Standard-Branch gibt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeBases {
    pub bases: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub default_base: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectWorktrees {
    pub worktrees: Vec<WorktreeView>,
    pub unmanaged: Vec<UnmanagedWorktree>,
    pub disks: Vec<DiskSpace>,
}

// Was das Freigeben ergab: gelöscht, nicht sicher (mit Dateien und Commits, je höchstens 20 Zeilen) oder
// die Bitte an den Nutzer, weil ein Agent es verlangte.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ReleaseOutcome {
    Deleted {
        branch_deleted: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        freed_bytes: Option<f64>,
    },
    NotSafe {
        reason: String,
        files: Vec<String>,
        commits: Vec<String>,
    },
    WaitsForUser {
        reason: String,
    },
}

// Eine abgelehnte Anforderung wegen Platz, nur im Speicher je Vorhaben (Karte „Plattenplatz knapp“).
#[derive(Debug, Clone, PartialEq)]
pub struct SpaceRefusal {
    pub session_id: Option<String>,
    /// Das Repository (Pfad), für das die Anforderung galt: Der Bedarf wird daraus neu gerechnet.
    pub repository: String,
    pub branch: String,
    pub need_bytes: u64,
    pub free_bytes: u64,
    pub volume: String,
    pub parent: String,
    pub at: f64,
}

// Warum `create_worktree` keinen Worktree liefert. `SetupFailed` lässt den Worktree stehen (D6): die
// Zeile gibt es, `view` zeigt ihn.
#[derive(Debug)]
pub enum WorktreeError {
    NoSpace {
        need_bytes: u64,
        free_bytes: u64,
        parent: String,
    },
    SetupFailed {
        view: Box<WorktreeView>,
        message: String,
    },
    Other(CommandError),
}

impl WorktreeError {
    // Der Satz, den Agent und Oberfläche lesen.
    pub fn message(&self) -> String {
        match self {
            WorktreeError::NoSpace {
                need_bytes,
                free_bytes,
                parent,
            } => format!(
                "Abgelehnt: Platz reicht nicht. Frei {} GB auf {parent}, Bedarf ≈ {} GB.",
                super::space::gb_text(*free_bytes),
                super::space::gb_text(*need_bytes)
            ),
            WorktreeError::SetupFailed { message, .. } => message.clone(),
            WorktreeError::Other(error) => error.to_string(),
        }
    }
}

impl From<CommandError> for WorktreeError {
    fn from(error: CommandError) -> Self {
        WorktreeError::Other(error)
    }
}

impl From<WorktreeError> for CommandError {
    fn from(error: WorktreeError) -> Self {
        match error {
            WorktreeError::Other(error) => error,
            other => CommandError::Worktree(other.message()),
        }
    }
}

// Nutzlast von `worktrees://changed`: nach jedem Anlegen, Freigeben, Übernehmen, Austragen und jeder
// neuen Messung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct WorktreesChangedEvent {
    pub project_id: String,
}

// Die Antwort des Nutzers auf die Karte „Worktree freigeben?“: `keep` behält den Ordner, `back` bittet den
// Agenten zu sichern, `delete` löscht wie `force`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ReleaseAnswer {
    Keep,
    Back,
    Delete,
}

// Die Antwort auf die Karte „Plattenplatz knapp“: `cleanup` löscht die genannten Einträge des
// Aufräumvorschlags, `later` blendet die Karte aus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DiskAnswer {
    Cleanup { items: Vec<String> },
    Later,
}

// Was `cleanup` tat: wie viel Platz frei wurde und welche Einträge sich nicht löschen ließen (oder nicht
// mehr im Vorschlag standen).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DiskCleanup {
    pub freed_bytes: f64,
    pub failed: Vec<String>,
}

// Eine abgelehnte Anforderung auf der Karte „Plattenplatz knapp“.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RefusedRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub session_id: Option<String>,
    pub branch: String,
    pub need_bytes: f64,
    pub free_bytes: f64,
    pub at: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum CleanupKind {
    Worktree,
    Unmanaged,
    Build,
}

// Ein Eintrag des Aufräumvorschlags. `id` ist `worktree:<id>`, `unmanaged:<Pfad>` oder `build:<Pfad>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CleanupItem {
    pub id: String,
    pub kind: CleanupKind,
    pub path: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size_bytes: Option<f64>,
    pub preselected: bool,
}

// Der Inhalt der Karte `worktree` im Postfach: `release` fragt, ob ein ungesicherter Worktree weg darf,
// `disk` zeigt den knappen Platz mit Aufräumvorschlag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "case",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WorktreeCard {
    Release {
        worktree: WorktreeView,
        files: Vec<String>,
        commits: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        requested_by_session_id: Option<String>,
    },
    Disk {
        disk: DiskSpace,
        refused: Vec<RefusedRequest>,
        waiting: Vec<String>,
        proposal: Vec<CleanupItem>,
    },
}
