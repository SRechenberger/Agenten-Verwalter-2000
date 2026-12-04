//! Befehle der Themes (ADR 086). Dünn: die Fachlogik und die Prüfung liegen in `crate::skins`, das
//! kein Tauri kennt. Hier kommen der Wurzelordner, das Ereignis `skins://changed` und das
//! Fenster-Symbol dazu. `async`, damit Datenbank und Paketordner nicht auf dem Haupt-Thread gelesen
//! werden.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::{AppHandle, Emitter};

use crate::db::Database;
use crate::error::CommandError;
use crate::filesystem::workspace::data_dir;
use crate::skins::kinds::{PackFile, SkinData, SkinKind};
use crate::skins::model::SkinPack;
use crate::skins::{self, CHANGED_EVENT, icon};

fn root(app: &AppHandle) -> Result<PathBuf, CommandError> {
    Ok(skins::skins_root(&data_dir(app)?))
}

fn notify(app: &AppHandle) {
    if let Err(error) = app.emit(CHANGED_EVENT, ()) {
        eprintln!("Ereignis {CHANGED_EVENT} nicht gesendet: {error}");
    }
}

/// Nach einer Änderung an einem Paket: Symbol neu setzen, wenn es das aktive Theme ist, und melden.
fn changed(app: &AppHandle, database: &Database, pack: SkinPack) -> SkinPack {
    icon::apply_if_active(app, database, &pack.id);
    notify(app);
    pack
}

/// Alle Pakete der angenommenen Arten nach Name.
#[tauri::command]
pub async fn skins_list(
    app: AppHandle,
    database: tauri::State<'_, Arc<Database>>,
) -> Result<Vec<SkinPack>, CommandError> {
    skins::list(&database, &root(&app)?)
}

#[tauri::command]
pub async fn skins_get(
    app: AppHandle,
    database: tauri::State<'_, Arc<Database>>,
    id: String,
) -> Result<SkinPack, CommandError> {
    skins::get(&database, &root(&app)?, &id)
}

/// Legt ein Paket mit Standardwerten an; mit `copy_of` eine Kopie samt Dateien.
#[tauri::command]
pub async fn skins_create(
    app: AppHandle,
    database: tauri::State<'_, Arc<Database>>,
    kind: SkinKind,
    name: String,
    copy_of: Option<String>,
) -> Result<SkinPack, CommandError> {
    let pack = skins::create(&database, &root(&app)?, kind, &name, copy_of.as_deref())?;
    notify(&app);
    Ok(pack)
}

#[tauri::command]
pub async fn skins_rename(
    app: AppHandle,
    database: tauri::State<'_, Arc<Database>>,
    id: String,
    name: String,
) -> Result<SkinPack, CommandError> {
    let pack = skins::rename(&database, &root(&app)?, &id, &name)?;
    notify(&app);
    Ok(pack)
}

/// Speichert die Daten, wenn sie die Prüfung bestehen; sonst ein Fehlersatz und nichts ändert sich.
#[tauri::command]
pub async fn skins_save(
    app: AppHandle,
    database: tauri::State<'_, Arc<Database>>,
    id: String,
    data: SkinData,
) -> Result<SkinPack, CommandError> {
    let pack = skins::save(&database, &root(&app)?, &id, data)?;
    Ok(changed(&app, &database, pack))
}

/// Legt die Datei unter `path` in der Rolle `target` im Paket ab; gelesen werden höchstens so
/// viele Bytes, wie die Art erlaubt, plus eines.
#[tauri::command]
pub async fn skins_set_file(
    app: AppHandle,
    database: tauri::State<'_, Arc<Database>>,
    id: String,
    target: PackFile,
    path: String,
) -> Result<SkinPack, CommandError> {
    let pack = skins::set_file(&database, &root(&app)?, &id, &target, Path::new(&path))?;
    Ok(changed(&app, &database, pack))
}

#[tauri::command]
pub async fn skins_remove_file(
    app: AppHandle,
    database: tauri::State<'_, Arc<Database>>,
    id: String,
    target: PackFile,
) -> Result<SkinPack, CommandError> {
    let pack = skins::remove_file(&database, &root(&app)?, &id, &target)?;
    Ok(changed(&app, &database, pack))
}

/// Löscht Zeile und Ordner endgültig; war das Paket aktiv, gilt das Symbol der App.
#[tauri::command]
pub async fn skins_delete(
    app: AppHandle,
    database: tauri::State<'_, Arc<Database>>,
    id: String,
) -> Result<(), CommandError> {
    skins::delete(&database, &root(&app)?, &id)?;
    // Die Einstellung bleibt stehen und gilt beim Laden als `None` (E9); deshalb ohne Vorprüfung.
    icon::apply_with(&app, &database);
    notify(&app);
    Ok(())
}

/// Schreibt das Paket als ZIP nach `dest` (endet der Name nicht auf `.zip`, wird es angehängt); liefert den Pfad.
#[tauri::command]
pub async fn skins_export(
    app: AppHandle,
    database: tauri::State<'_, Arc<Database>>,
    id: String,
    dest: String,
) -> Result<String, CommandError> {
    let written = skins::export(&database, &root(&app)?, &id, Path::new(&dest))?;
    Ok(written.to_string_lossy().into_owned())
}

/// Legt aus einer ZIP-Datei ein neues Paket an; ein Archiv, das die Prüfung nicht besteht, wird
/// mit einem Satz abgewiesen und hinterlässt nichts.
#[tauri::command]
pub async fn skins_import(
    app: AppHandle,
    database: tauri::State<'_, Arc<Database>>,
    path: String,
) -> Result<SkinPack, CommandError> {
    let pack = skins::import(&database, &root(&app)?, Path::new(&path))?;
    notify(&app);
    Ok(pack)
}
