//! Worktrees je Vorhaben (ADR 093): die Befehle der Oberfläche. Jeder ändernde meldet danach
//! `worktrees://changed`.
use crate::error::CommandError;
use crate::sessions::registry::schedule_pass;
use crate::sessions::registry::{SessionRegistry, emit_worktrees_changed};
use crate::worktrees::model::{
    DiskAnswer, DiskCleanup, ProjectWorktrees, ReleaseAnswer, ReleaseOutcome, StockCleanup,
    WorktreeBases, WorktreeView,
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
    let (created, changed) =
        registry.worktree_create(&project_id, &repository, &branch, base.as_deref());
    emit_worktrees_changed(&app, &project_id);
    // D10: Die Nicht-Stationen schreiben ihn für jeden Agenten ab ihrem nächsten Zug (E3), auch neben dem Repository.
    // Neu gelesen wird nur nach einer Änderung, auch wenn nur das Einrichten scheiterte.
    if changed {
        registry.refresh_worktree_rules(&app, &project_id);
    }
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
    // D10: Übernommener Bestand ist nicht mehr verboten; neu gelesen wird nur bei Erfolg.
    if adopted.is_ok() {
        registry.refresh_worktree_rules(&app, &project_id);
    }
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
    registry.deliver_notices(&app, answered?);
    Ok(())
}

/// „Bestand aufräumen“ öffnen (Story 503): `git worktree prune` und `git fetch origin` je Repository mit Git, dann
/// der frische Bestand mit Zustand und Größe.
#[tauri::command]
pub async fn worktree_stock_prepare(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
) -> Result<StockCleanup, CommandError> {
    let prepared = registry.stock_prepare(&project_id);
    // `prune` hat Einträge ausgetragen und `fetch` den Stand von `origin` geändert: Die Karte liest neu.
    emit_worktrees_changed(&app, &project_id);
    prepared
}

/// „Bestand aufräumen“ löschen (Story 503): die gewählten Ordner des Bestands mit `git worktree remove` ohne
/// `--force`; der Branch bleibt. Was nicht mehr im Vorschlag steht oder sich nicht löschen lässt, steht in `failed`.
#[tauri::command]
pub async fn worktree_stock_delete(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    project_id: String,
    paths: Vec<String>,
) -> Result<DiskCleanup, CommandError> {
    let cleaned = registry.stock_delete(&project_id, &paths);
    emit_worktrees_changed(&app, &project_id);
    cleaned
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
    registry.deliver_notices(&app, notices);
    if matches!(answer, DiskAnswer::Cleanup { .. }) {
        schedule_pass(&app);
    }
    Ok(cleaned)
}
