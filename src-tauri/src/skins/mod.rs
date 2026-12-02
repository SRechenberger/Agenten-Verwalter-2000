//! Themes und Paket-Kern (ADR 086): Pakete des Benutzers als Zeilen in `skin_packs`, ihre Dateien
//! unter `<Datenordner>/skins/<Paket-ID>/`. Heute gibt es die Art `style` (Theme); weitere Arten
//! ergänzen nur `kinds.rs`. Dieses Modul kennt kein Tauri: Datenbank und Wurzelordner kommen als
//! Argumente, damit die Tests ohne Laufzeit laufen. Das Ereignis `skins://changed` und das Symbol
//! des Fensters setzen die Befehle (`commands/skins.rs`).
pub mod archive;
pub mod icon;
pub mod kinds;
pub mod model;
pub mod validate;

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use chrono::{SecondsFormat, Utc};

use crate::db::Database;
use crate::db::skins::{self as skin_rows, SkinRow};
use crate::error::CommandError;
use kinds::{FileFormat, PackFile, SkinData, SkinKind};
use model::SkinPack;

pub const CHANGED_EVENT: &str = "skins://changed";
const SKINS_DIR: &str = "skins";
const MIB: u64 = 1024 * 1024;

fn skin_error(message: impl Into<String>) -> CommandError {
    CommandError::Skin(message.into())
}

/// RFC 3339 in UTC mit Sekunden.
fn now_text() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// `<Datenordner>/skins`.
pub fn skins_root(data_dir: &Path) -> PathBuf {
    data_dir.join(SKINS_DIR)
}

/// Der Ordner eines Pakets. `id` muss aus der Datenbank stammen, nie vom Aufrufer ungeprüft.
fn pack_dir(root: &Path, id: &str) -> PathBuf {
    root.join(id)
}

fn find(database: &Database, id: &str) -> Result<SkinRow, CommandError> {
    let row: Option<SkinRow> = database.with(|connection| skin_rows::get(connection, id))?;
    row.ok_or_else(|| skin_error("Dieses Paket gibt es nicht (mehr)."))
}

/// Die Daten einer Zeile; eine Zeile mit unbekannter Art oder beschädigten Daten ist ein Satz.
fn parse_data(row: &SkinRow) -> Result<SkinData, CommandError> {
    let value: serde_json::Value = serde_json::from_str(&row.data)
        .map_err(|error| skin_error(format!("Das Paket „{}“ ist beschädigt: {error}", row.name)))?;
    SkinData::from_parts(&row.kind, value)
        .map_err(|message| skin_error(format!("Das Paket „{}“: {message}", row.name)))
}

fn data_json(data: &SkinData) -> Result<String, CommandError> {
    let value = data.data_value().map_err(skin_error)?;
    serde_json::to_string(&value).map_err(|error| skin_error(format!("Nicht speicherbar: {error}")))
}

fn to_pack(root: &Path, row: &SkinRow) -> Result<SkinPack, CommandError> {
    Ok(SkinPack {
        id: row.id.clone(),
        name: row.name.clone(),
        data: parse_data(row)?,
        changed_at: row.changed_at.clone(),
        dir: pack_dir(root, &row.id).to_string_lossy().into_owned(),
    })
}

fn reload(database: &Database, root: &Path, id: &str) -> Result<SkinPack, CommandError> {
    to_pack(root, &find(database, id)?)
}

/// Legt die Zeile eines neuen Pakets an; die Art steht in den Daten.
fn insert_new(
    database: &Database,
    id: &str,
    name: String,
    data: &SkinData,
) -> Result<(), CommandError> {
    let row = SkinRow {
        id: id.to_owned(),
        kind: data.kind().text().to_owned(),
        name,
        data: data_json(data)?,
        changed_at: now_text(),
    };
    database.with(|connection| skin_rows::insert(connection, &row))
}

/// Schreibt die (schon geprüften) Daten und liefert das Paket neu.
fn store(
    database: &Database,
    root: &Path,
    id: &str,
    data: &SkinData,
) -> Result<SkinPack, CommandError> {
    let json = data_json(data)?;
    database.with(|connection| skin_rows::update_data(connection, id, &json, &now_text()))?;
    reload(database, root, id)
}

fn validate_data(data: &mut SkinData, dir: &Path) -> Result<(), CommandError> {
    kinds::validate_data(data, dir).map_err(skin_error)
}

/// Alle Pakete der angenommenen Arten nach Name; eine Zeile mit unbekannter Art oder beschädigten
/// Daten fehlt in der Liste, statt sie ganz zu verhindern.
pub fn list(database: &Database, root: &Path) -> Result<Vec<SkinPack>, CommandError> {
    let rows: Vec<SkinRow> = database.with(|connection| skin_rows::list(connection))?;
    let mut packs: Vec<SkinPack> = Vec::new();
    for row in rows {
        match to_pack(root, &row) {
            Ok(pack) => packs.push(pack),
            Err(error) => eprintln!("Skin-Paket {} übersprungen: {error}", row.id),
        }
    }
    Ok(packs)
}

pub fn get(database: &Database, root: &Path, id: &str) -> Result<SkinPack, CommandError> {
    reload(database, root, id)
}

/// Legt ein Paket an: mit Standardwerten (E17) oder als Kopie von `copy_of` samt Dateien.
pub fn create(
    database: &Database,
    root: &Path,
    kind: SkinKind,
    name: &str,
    copy_of: Option<&str>,
) -> Result<SkinPack, CommandError> {
    let name = validate::clean_name(name, "Der Name des Pakets").map_err(skin_error)?;
    let source: Option<(SkinRow, SkinData)> = match copy_of {
        Some(source_id) => {
            let row = find(database, source_id)?;
            let data = parse_data(&row)?;
            if data.kind() != kind {
                return Err(skin_error(format!(
                    "Die Vorlage „{}“ hat eine andere Art.",
                    row.name
                )));
            }
            Some((row, data))
        }
        None => None,
    };
    let id = uuid::Uuid::new_v4().simple().to_string();
    let dir = pack_dir(root, &id);
    fs::create_dir_all(&dir)?;
    let created = match &source {
        Some((row, data)) => copy_files(&pack_dir(root, &row.id), &dir, data)
            .and_then(|()| insert_new(database, &id, name, data)),
        None => insert_new(database, &id, name, &kinds::standard_data(kind)),
    };
    if let Err(error) = created {
        // Ein halb angelegtes Paket bleibt nicht liegen.
        let _ = fs::remove_dir_all(&dir);
        return Err(error);
    }
    reload(database, root, &id)
}

/// Kopiert die Dateien, auf die `data` verweist; eine fehlende Quelldatei ist ein Fehler.
fn copy_files(from: &Path, to: &Path, data: &SkinData) -> Result<(), CommandError> {
    for name in kinds::referenced_files(data) {
        if !validate::is_plain_file_name(&name) {
            return Err(skin_error(format!("Der Dateiname „{name}“ ist ungültig.")));
        }
        fs::copy(from.join(&name), to.join(&name))?;
    }
    Ok(())
}

pub fn rename(
    database: &Database,
    root: &Path,
    id: &str,
    name: &str,
) -> Result<SkinPack, CommandError> {
    let row = find(database, id)?;
    let name = validate::clean_name(name, "Der Name des Pakets").map_err(skin_error)?;
    database.with(|connection| skin_rows::rename(connection, &row.id, &name, &now_text()))?;
    reload(database, root, id)
}

/// Prüft die Daten und speichert sie; besteht die Prüfung nicht, bleibt das Paket unverändert.
pub fn save(
    database: &Database,
    root: &Path,
    id: &str,
    mut data: SkinData,
) -> Result<SkinPack, CommandError> {
    let row = find(database, id)?;
    if data.kind().text() != row.kind {
        return Err(skin_error(format!(
            "Die Daten passen nicht zum Paket „{}“: es hat eine andere Art.",
            row.name
        )));
    }
    validate_data(&mut data, &pack_dir(root, &row.id))?;
    store(database, root, &row.id, &data)
}

/// Liest höchstens `max + 1` Bytes: ein Byte über der Grenze genügt, um abzulehnen.
fn read_limited(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let unreadable =
        |error: std::io::Error| format!("Die Datei {} ist nicht lesbar: {error}", path.display());
    let mut bytes: Vec<u8> = Vec::new();
    File::open(path)
        .map_err(unreadable)?
        .take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() as u64 > max {
        return Err(format!("Die Datei ist größer als {} MiB.", max / MIB));
    }
    Ok(bytes)
}

/// „PNG, GIF oder WebP“ für die Sätze über erlaubte Formate.
fn format_list(formats: &[FileFormat]) -> String {
    let names: Vec<String> = formats
        .iter()
        .map(|format: &FileFormat| format.ext().to_uppercase())
        .collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} oder {last}", rest.join(", ")),
        _ => names.join(""),
    }
}

/// Löscht die Dateien `<stem>.<Endung>` in `dir`, außer `keep`.
fn remove_stem_files(dir: &Path, stem: &str, keep: Option<&str>) {
    for format in FileFormat::ALL {
        let name = format!("{stem}.{}", format.ext());
        if keep != Some(name.as_str()) {
            // Eine Datei, die es nicht gibt oder nicht gelöscht werden kann, ändert am Paket nichts.
            let _ = fs::remove_file(dir.join(name));
        }
    }
}

/// Legt die Datei `path` in der Rolle `target` im Paket ab (E8: nur ein Pfad) und trägt sie ein.
/// Das Format gilt nach dem Dateikopf; eine ältere Datei derselben Rolle mit anderer Endung entfällt.
pub fn set_file(
    database: &Database,
    root: &Path,
    id: &str,
    target: &PackFile,
    path: &Path,
) -> Result<SkinPack, CommandError> {
    let row = find(database, id)?;
    let dir = pack_dir(root, &row.id);
    let mut data = parse_data(&row)?;
    // Zuerst prüfen, ob die Rolle zur Art gehört, damit keine Datei ohne Platz im Paket landet.
    kinds::file_ref(&mut data, target).map_err(skin_error)?;
    let max = kinds::spec(data.kind()).max_file_bytes;
    let bytes = read_limited(path, max).map_err(skin_error)?;
    let allowed = kinds::allowed(target);
    let format = FileFormat::sniff(&bytes)
        .filter(|format: &FileFormat| allowed.contains(format))
        .ok_or_else(|| {
            skin_error(format!(
                "Diese Datei geht hier nicht: erwartet wird {}.",
                format_list(allowed)
            ))
        })?;
    fs::create_dir_all(&dir)?;
    let file_name = format!("{}.{}", target.stem(), format.ext());
    // Erst schreiben, dann das Alte entfernen: scheitert das Schreiben, bleibt die alte Datei.
    fs::write(dir.join(&file_name), &bytes)
        .map_err(|error| skin_error(format!("Die Datei ist nicht speicherbar: {error}")))?;
    remove_stem_files(&dir, target.stem(), Some(&file_name));
    *kinds::file_ref(&mut data, target).map_err(skin_error)? = Some(file_name);
    validate_data(&mut data, &dir)?;
    store(database, root, &row.id, &data)
}

/// Entfernt die Datei der Rolle `target` samt Eintrag.
pub fn remove_file(
    database: &Database,
    root: &Path,
    id: &str,
    target: &PackFile,
) -> Result<SkinPack, CommandError> {
    let row = find(database, id)?;
    let dir = pack_dir(root, &row.id);
    let mut data = parse_data(&row)?;
    let old_name: Option<String> = kinds::file_ref(&mut data, target)
        .map_err(skin_error)?
        .take();
    if let Some(name) = old_name.filter(|name: &String| validate::is_plain_file_name(name)) {
        // Eine Datei, die schon fehlt, ist kein Fehler: die Rolle soll ohnehin leer sein.
        let _ = fs::remove_file(dir.join(name));
    }
    remove_stem_files(&dir, target.stem(), None);
    validate_data(&mut data, &dir)?;
    store(database, root, &row.id, &data)
}

/// Löscht Zeile und Ordner endgültig (E9). Ob das Paket aktiv war, entscheidet der Aufrufer danach.
pub fn delete(database: &Database, root: &Path, id: &str) -> Result<(), CommandError> {
    let row = find(database, id)?;
    database.with(|connection| skin_rows::delete(connection, &row.id))?;
    if let Err(error) = fs::remove_dir_all(pack_dir(root, &row.id)) {
        // Die Zeile ist weg; ein Ordner, der sich nicht löschen lässt, bleibt liegen.
        eprintln!("Ordner des Pakets {} nicht gelöscht: {error}", row.id);
    }
    Ok(())
}

/// Schreibt das Paket als ZIP nach `dest` und liefert den Pfad der Datei.
pub fn export(
    database: &Database,
    root: &Path,
    id: &str,
    dest: &Path,
) -> Result<PathBuf, CommandError> {
    archive::export(&reload(database, root, id)?, dest)
}

/// Legt aus einer ZIP-Datei ein neues Paket an; ein fehlerhaftes Archiv hinterlässt nichts.
pub fn import(database: &Database, root: &Path, zip_path: &Path) -> Result<SkinPack, CommandError> {
    archive::import(database, root, zip_path)
}

/// Beim App-Start: liegengebliebene `.import-*`-Ordner entfernen und in jedem Paketordner die
/// Dateien, die kein Paketdatum mehr nennt. Fehler werden protokolliert und halten nichts auf.
pub fn cleanup_on_start(database: &Database, root: &Path) {
    archive::remove_leftover_import_dirs(root);
    let rows: Vec<SkinRow> = match database.with(|connection| skin_rows::list(connection)) {
        Ok(rows) => rows,
        Err(error) => {
            eprintln!("Skin-Pakete nicht aufgeräumt: {error}");
            return;
        }
    };
    for row in rows {
        match parse_data(&row) {
            Ok(data) => remove_unreferenced_files(&pack_dir(root, &row.id), &data),
            // Ein Paket, das niemand lesen kann, behält alle seine Dateien.
            Err(error) => eprintln!("Skin-Paket {} nicht aufgeräumt: {error}", row.id),
        }
    }
}

fn remove_unreferenced_files(dir: &Path, data: &SkinData) {
    let keep = kinds::referenced_files(data);
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let is_file: bool = entry
            .file_type()
            .is_ok_and(|kind: fs::FileType| kind.is_file());
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_file && !keep.contains(&name) {
            // Eine Datei, die sich nicht löschen lässt, räumt der nächste Start wieder an.
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests;
