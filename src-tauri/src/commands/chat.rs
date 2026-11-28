use crate::agents::event::QuestionAnswer;
use crate::error::CommandError;
use crate::review::model::ReviewComment;
use crate::sessions::model::{ChatPage, DiscardOutcome, SendOutcome, WaitingMessage};
use crate::sessions::registry::SessionRegistry;

#[tauri::command]
pub async fn chat_history(
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
    before: Option<u32>,
    limit: u32,
) -> Result<ChatPage, CommandError> {
    registry.history(&session_id, before, limit)
}

/// `origin` trägt nur der Server des Hosts ein (Name des Geräts eines Gastes); die eigene Oberfläche
/// sendet es nicht (ADR 059). Ohne freien Platz wartet eine Nachricht an eine ruhende Session
/// (`queued`, Taiga-Story 190); das Ergebnis geht auch an den Gast.
#[tauri::command]
pub async fn chat_send(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
    text: String,
    attachment_ids: Vec<String>,
    comments: Vec<ReviewComment>,
    origin: Option<String>,
) -> Result<SendOutcome, CommandError> {
    registry.send_from_user(
        &app,
        &session_id,
        &text,
        &attachment_ids,
        &comments,
        origin.as_deref(),
    )
}

/// „Jetzt senden“ (Taiga-Story 190): schickt die wartenden eigenen Nachrichten der Session sofort ab,
/// auch über der Grenze.
#[tauri::command]
pub async fn chat_send_now(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
) -> Result<(), CommandError> {
    registry.send_queued_now(&app, &session_id)
}

/// „Jetzt einspielen“ (Taiga 288): spielt die wartenden Nachrichten der Session ein, sonst ihr fälliges
/// Fortsetzen, ohne Tor und ohne die übrigen Wartenden des Vorhabens.
#[tauri::command]
pub async fn queue_force_session(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
) -> Result<(), CommandError> {
    registry.force_session(&app, &session_id)
}

/// „Jetzt zusammenfassen“ (ADR 070, Nachtrag „Compact mit Vorbereitung“): gibt den Compact frei, ohne die
/// Meldung der Session abzuwarten.
#[tauri::command]
pub async fn chat_compact_now(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
) -> Result<(), CommandError> {
    registry.compact_now(&app, &session_id)
}

/// „Compact abbrechen“ (ADR 070, Nachtrag): Die Sperre geht weg, die wartenden Nachrichten gehen
/// hinaus.
#[tauri::command]
pub async fn chat_compact_abort(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
) -> Result<(), CommandError> {
    registry.compact_abort(&app, &session_id)
}

/// Verwirft die wartende eigene Nachricht im Eintrag `entry_seq` (Taiga-Story 218): Sie geht nie an den
/// Agenten. `alreadySent`, wenn sie schon gesendet ist.
#[tauri::command]
pub async fn chat_discard_queued(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
    entry_seq: u32,
) -> Result<DiscardOutcome, CommandError> {
    registry.discard_queued(&app, &session_id, entry_seq)
}

/// Alle wartenden Nachrichten, auch die an laufende Sessions (Taiga-Story 218); Änderungen meldet
/// `inbox://changed`. Am Gast filtert der Host auf die übernommenen Vorhaben.
#[tauri::command]
pub async fn inbox_list(
    registry: tauri::State<'_, SessionRegistry>,
) -> Result<Vec<WaitingMessage>, CommandError> {
    registry.inbox_list()
}

/// `origin`: wie bei `chat_send`.
#[tauri::command]
pub async fn chat_answer(
    app: tauri::AppHandle,
    registry: tauri::State<'_, SessionRegistry>,
    session_id: String,
    request_id: String,
    answer: QuestionAnswer,
    origin: Option<String>,
) -> Result<(), CommandError> {
    registry.answer(&app, &session_id, &request_id, &answer, origin.as_deref())
}
