//! Worktrees je Vorhaben (ADR 093): die Befehle der Oberfläche. Jeder ändernde meldet danach
//! `worktrees://changed`.
use crate::error::CommandError;
use crate::sessions::registry::{SessionNotice, schedule_pass};
use crate::sessions::registry::{SessionRegistry, emit_worktrees_changed};
use crate::worktrees::model::{
    DiskAnswer, DiskCleanup, ProjectWorktrees, ReleaseAnswer, ReleaseOutcome, WorktreeBases,
    WorktreeView,
};

// Die Commands sind `async`, damit Git und Dateisystem nicht auf dem Haupt-Thread laufen.

#[tauri::command]
pub async fn worktree_list(
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
) -> Result<ProjectWorktrees, CommandError> {
    registry.worktree_list(&project_id)
}

#[tauri::command]
pub async fn worktree_bases(
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
    repository: String,
) -> Result<WorktreeBases, CommandError> {
    registry.worktree_bases(&project_id, &repository)
}

#[tauri::command]
pub async fn worktree_create(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
    repository: String,
    branch: String,
    base: Option<String>,
) -> Result<WorktreeView, CommandError> {
    let created = registry.worktree_create(&project_id, &repository, &branch, base.as_deref());
    // Auch ein gescheitertes Einrichten hat den Worktree angelegt.
    emit_worktrees_changed(&app, &project_id);
    // D10: Die Nicht-Stationen schreiben ihn ab ihrem nächsten Zug.
    registry.refresh_worktree_rules(&app, &project_id);
    created
}

#[tauri::command]
pub async fn worktree_release(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
    worktree_id: i64,
    force: bool,
) -> Result<ReleaseOutcome, CommandError> {
    let outcome = registry.worktree_release(&project_id, worktree_id, force, None);
    emit_worktrees_changed(&app, &project_id);
    outcome
}

#[tauri::command]
pub async fn worktree_adopt(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
    paths: Vec<String>,
) -> Result<ProjectWorktrees, CommandError> {
    let adopted = registry.worktree_adopt(&project_id, &paths);
    emit_worktrees_changed(&app, &project_id);
    // D10: Übernommener Bestand ist ab dem nächsten Zug nicht mehr verboten.
    registry.refresh_worktree_rules(&app, &project_id);
    adopted
}

#[tauri::command]
pub async fn worktree_forget(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
    worktree_id: i64,
) -> Result<ProjectWorktrees, CommandError> {
    let forgotten = registry.worktree_forget(&project_id, worktree_id);
    emit_worktrees_changed(&app, &project_id);
    forgotten
}

/// Stellt die Nachrichten des Verwalters zu; eine Session, die es nicht mehr gibt, ändert nichts an der
/// Antwort des Nutzers.
fn deliver(
    app: &tauri::AppHandle,
    registry: &tauri::State<'_, SessionRegistry>,
    notices: Vec<SessionNotice>,
) {
    for notice in notices {
        if let Err(reason) = registry.send_station_message(app, &notice.session_id, &notice.text) {
            eprintln!(
                "Nachricht an die Session {} nicht zugestellt: {reason}",
                notice.session_id
            );
        }
    }
}

/// Antwort auf die Karte „Worktree freigeben?“ (ADR 093): `keep`, `back` oder `delete`; die anfordernde
/// Session bekommt die Nachricht.
#[tauri::command]
pub async fn worktree_answer(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
    worktree_id: i64,
    answer: ReleaseAnswer,
) -> Result<(), CommandError> {
    let answered = registry.answer_release(&project_id, worktree_id, answer);
    emit_worktrees_changed(&app, &project_id);
    deliver(&app, &registry, answered?);
    Ok(())
}

/// Antwort auf die Karte „Plattenplatz knapp“ (ADR 093): `cleanup` löscht die gewählten Einträge des
/// Aufräumvorschlags, `later` blendet die Karte aus. Nach `cleanup` bekommen abgelehnte Sessions die
/// Nachricht, und ein Durchgang der Warteschlange versucht wartende Stationen erneut.
#[tauri::command]
pub async fn disk_answer(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
    answer: DiskAnswer,
) -> Result<DiskCleanup, CommandError> {
    let answered = registry.answer_disk(&project_id, &answer);
    emit_worktrees_changed(&app, &project_id);
    let (cleaned, notices) = answered?;
    deliver(&app, &registry, notices);
    if matches!(answer, DiskAnswer::Cleanup { .. }) {
        schedule_pass(&app);
    }
    Ok(cleaned)
}
