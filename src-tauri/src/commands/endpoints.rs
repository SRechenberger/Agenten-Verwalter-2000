use std::sync::Arc;

use tauri::Emitter;

use crate::db::Database;
use crate::endpoints::{
    self, ENDPOINTS_CHANGED_EVENT,
    model::{Endpoint, EndpointInput, EndpointKind, ModelQuery},
};
use crate::error::CommandError;
use crate::sessions::registry::{AGENT_QUEUE_CHANGED_EVENT, schedule_pass};

// `async`, damit die Datenbank und das Netz nicht auf dem Haupt-Thread laufen. Eine Verletzung der
// Regeln kommt als `CommandError::Endpoint` mit einem Satz; gespeichert ist dann nichts.

#[tauri::command]
pub async fn endpoint_list(
    database: tauri::State<'_, Arc<Database>>,
) -> Result<Vec<Endpoint>, CommandError> {
    endpoints::list(&database)
}

#[tauri::command]
pub async fn endpoint_create(
    app: tauri::AppHandle,
    database: tauri::State<'_, Arc<Database>>,
    input: EndpointInput,
) -> Result<Endpoint, CommandError> {
    let created = endpoints::create(&database, &input)?;
    emit_changed(&app, &database)?;
    Ok(created)
}

#[tauri::command]
pub async fn endpoint_update(
    app: tauri::AppHandle,
    database: tauri::State<'_, Arc<Database>>,
    id: String,
    input: EndpointInput,
) -> Result<Endpoint, CommandError> {
    let updated = endpoints::update(&database, &id, &input)?;
    emit_changed(&app, &database)?;
    Ok(updated)
}

#[tauri::command]
pub async fn endpoint_delete(
    app: tauri::AppHandle,
    database: tauri::State<'_, Arc<Database>>,
    id: String,
) -> Result<(), CommandError> {
    endpoints::delete(&database, &id)?;
    emit_changed(&app, &database)
}

/// Fragt den Server, ohne zu speichern (Zeitlimit 5 s). Ein Fehler steht in `ModelQuery.error`.
/// Der Wert der Variable bleibt im Core; er geht nur in den `Authorization`-Kopf der Anfrage.
#[tauri::command]
pub async fn endpoint_query_models(
    kind: EndpointKind,
    base_url: String,
    key_variable: Option<String>,
) -> Result<ModelQuery, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        endpoints::query_models(kind, &base_url, key_variable.as_deref())
    })
    .await
    .map_err(|error| CommandError::Internal(error.to_string()))
}

/// Immer die ganze Liste: Die Oberfläche ersetzt ihre Endpunkte, statt Änderungen einzuarbeiten. Die
/// Grenze des Endpunkts zählt in der Warteschlange: Eine höhere lässt sofort nachrücken, die Leiste liest
/// die Belegung je Anbieter neu.
fn emit_changed(app: &tauri::AppHandle, database: &Database) -> Result<(), CommandError> {
    let _ = app.emit(ENDPOINTS_CHANGED_EVENT, endpoints::list(database)?);
    let _ = app.emit(AGENT_QUEUE_CHANGED_EVENT, ());
    schedule_pass(app);
    Ok(())
}
