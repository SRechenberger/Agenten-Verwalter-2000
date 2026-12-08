//! Typen der zugewiesenen Ordner einer Session (ADR 094), die über die Tauri-Grenze gehen.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

// Woher ein Ordner kommt: vom Nutzer, vom Werkzeug `verwalter_session_folders`, aus dem Plan der Station oder
// abgeleitet aus den Worktrees (E10). Entfernbar sind nur `user`, `tool` und `plan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum FolderOrigin {
    User,
    Tool,
    Plan,
    StationWorktree,
    ProjectWorktree,
}

impl FolderOrigin {
    /// Gespeichert (entfernbar) und nicht aus einem Worktree abgeleitet.
    pub fn is_stored(self) -> bool {
        matches!(self, Self::User | Self::Tool | Self::Plan)
    }
}

// Ein Ordner, dessen Änderungen die Session zusätzlich zu ihren eigenen zeigt; `path` in der Form von
// `filesystem::display_path`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionFolder {
    pub path: String,
    pub origin: FolderOrigin,
}

// Nutzlast von `session-folders://changed`: nach jeder Änderung der gespeicherten Ordner einer Session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SessionFoldersChangedEvent {
    pub session_id: String,
}
