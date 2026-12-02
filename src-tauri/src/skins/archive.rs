//! Pakete als ZIP (ADR 086, „ZIP-Format 1“): das Manifest der Art und ihr Dateiordner. Ein fremdes
//! Archiv ist Angriffsfläche; deshalb wird beim Lesen jeder Eintrag einzeln und mit Größenbremse
//! gelesen, nie nach der Angabe im Archiv, kein Eintrag wird unter seinem Namen ausgepackt, und erst
//! ein bestandenes Paket kommt aus dem Zwischenordner an seinen Platz.
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::kinds::{self, FileFormat, KindSpec, SkinData, SkinKind};
use super::model::SkinPack;
use super::{insert_new, pack_dir, reload, skin_error, validate};
use crate::db::Database;
use crate::db::skins::SkinRow;
use crate::error::CommandError;

pub const MAX_ENTRIES: usize = 64;
pub const MAX_TOTAL_BYTES: u64 = 20 * 1024 * 1024;
const FORMAT_VERSION: u64 = 1;
const IMPORT_DIR_PREFIX: &str = ".import-";
const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
const MIB: u64 = 1024 * 1024;

#[derive(Serialize)]
struct Manifest<'a> {
    format: u64,
    kind: SkinKind,
    name: &'a str,
    data: serde_json::Value,
}

/// Was ein Archiv-Eintrag sein darf.
#[derive(Debug, PartialEq, Eq)]
enum EntryRole {
    Manifest,
    /// Das Verzeichnis der Dateien selbst, wie es manche Packprogramme mit anlegen.
    FilesDir,
    File(String),
}

// ---------------------------------------------------------------- Export

/// Schreibt das Paket als ZIP nach `dest` (endet der Name nicht auf `.zip`, egal in welcher
/// Schreibweise, wird `.zip` angehängt) und liefert den Pfad.
pub fn export(pack: &SkinPack, dest: &Path) -> Result<PathBuf, CommandError> {
    let is_zip: bool = dest
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("zip"));
    let target: PathBuf = if is_zip {
        dest.to_path_buf()
    } else {
        let mut name = dest.as_os_str().to_owned();
        name.push(".zip");
        PathBuf::from(name)
    };
    let written = write_archive(pack, &target);
    if written.is_err() {
        // Ein halbes Archiv bleibt nicht liegen.
        let _ = fs::remove_file(&target);
    }
    written?;
    Ok(target)
}

fn write_archive(pack: &SkinPack, target: &Path) -> Result<(), CommandError> {
    let spec: &KindSpec = kinds::spec(pack.data.kind());
    let manifest = manifest_json(pack)?;
    let file: File = File::create(target).map_err(|error| {
        skin_error(format!(
            "Die Datei {} ist nicht schreibbar: {error}",
            target.display()
        ))
    })?;
    let mut writer: ZipWriter<File> = ZipWriter::new(file);
    let options: SimpleFileOptions =
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let write_failed = |error: &dyn std::fmt::Display| {
        skin_error(format!("Das Archiv ist nicht schreibbar: {error}"))
    };
    writer
        .start_file(spec.manifest, options)
        .map_err(|error| write_failed(&error))?;
    writer
        .write_all(manifest.as_bytes())
        .map_err(|error| write_failed(&error))?;
    let mut names: Vec<String> = kinds::referenced_files(&pack.data).into_iter().collect();
    names.sort();
    for name in names {
        if !validate::is_plain_file_name(&name) {
            return Err(skin_error(format!("Der Dateiname „{name}“ ist ungültig.")));
        }
        let bytes: Vec<u8> = fs::read(Path::new(&pack.dir).join(&name)).map_err(|_| {
            skin_error(format!(
                "Die Datei „{name}“ fehlt im Ordner des Pakets „{}“.",
                pack.name
            ))
        })?;
        writer
            .start_file(format!("{}/{name}", spec.files_dir), options)
            .map_err(|error| write_failed(&error))?;
        writer
            .write_all(&bytes)
            .map_err(|error| write_failed(&error))?;
    }
    writer.finish().map_err(|error| write_failed(&error))?;
    Ok(())
}

fn manifest_json(pack: &SkinPack) -> Result<String, CommandError> {
    let manifest = Manifest {
        format: FORMAT_VERSION,
        kind: pack.data.kind(),
        name: &pack.name,
        data: pack.data.data_value().map_err(skin_error)?,
    };
    serde_json::to_string_pretty(&manifest)
        .map_err(|error| skin_error(format!("Das Paket ist nicht lesbar: {error}")))
}

// ---------------------------------------------------------------- Import

/// Ein gelesenes, noch ungeprüftes Archiv: das Manifest und die Dateien mit ihrem Format nach
/// Dateikopf.
struct ReadArchive {
    kind: SkinKind,
    manifest: Vec<u8>,
    files: HashMap<String, (Vec<u8>, FileFormat)>,
}

/// Liest das Archiv, prüft es und legt ein neues Paket an. Bei jedem Fehler bleibt nichts zurück.
pub fn import(database: &Database, root: &Path, zip_path: &Path) -> Result<SkinPack, CommandError> {
    let archive: ReadArchive = read_archive(zip_path).map_err(skin_error)?;
    let (name, mut data): (String, SkinData) =
        parse_manifest(&archive.manifest).map_err(skin_error)?;
    if data.kind() != archive.kind {
        return Err(skin_error(
            "Die Art im Manifest passt nicht zum Namen des Manifests.",
        ));
    }
    let name = validate::clean_name(&name, "Der Name des Pakets").map_err(skin_error)?;
    let name = unique_name(&name, &taken_names(database)?);

    let import_dir: PathBuf = root.join(format!(
        "{IMPORT_DIR_PREFIX}{}",
        uuid::Uuid::new_v4().simple()
    ));
    fs::create_dir_all(&import_dir)?;
    if let Err(message) = prepare_dir(&archive, &mut data, &import_dir) {
        let _ = fs::remove_dir_all(&import_dir);
        return Err(skin_error(message));
    }

    let id: String = uuid::Uuid::new_v4().simple().to_string();
    let final_dir: PathBuf = pack_dir(root, &id);
    if let Err(error) = fs::rename(&import_dir, &final_dir) {
        let _ = fs::remove_dir_all(&import_dir);
        return Err(skin_error(format!("Das Paket ist nicht ablegbar: {error}")));
    }
    if let Err(error) = insert_new(database, &id, name, &data) {
        let _ = fs::remove_dir_all(&final_dir);
        return Err(error);
    }
    reload(database, root, &id)
}

/// Beim App-Start: Zwischenordner, die ein Absturz mitten im Einlesen liegen ließ.
pub fn remove_leftover_import_dirs(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let is_leftover: bool = entry
            .file_name()
            .to_string_lossy()
            .starts_with(IMPORT_DIR_PREFIX);
        if is_leftover {
            // Ein Ordner, der sich nicht löschen lässt, räumt der nächste Start wieder an.
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Die Namen aller Pakete, aller Arten, klein geschrieben.
fn taken_names(database: &Database) -> Result<HashSet<String>, CommandError> {
    let rows: Vec<SkinRow> = database.with(|connection| crate::db::skins::list(connection))?;
    Ok(rows
        .into_iter()
        .map(|row: SkinRow| row.name.to_lowercase())
        .collect())
}

/// Hängt „ (2)“, „ (3)“ … an, bis der Name frei ist; der Stamm wird so gekürzt, dass er passt.
fn unique_name(name: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(&name.to_lowercase()) {
        return name.to_owned();
    }
    for number in 2_u32.. {
        let suffix: String = format!(" ({number})");
        let keep: usize = super::model::MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
        let base: String = name.chars().take(keep).collect();
        let candidate: String = format!("{base}{suffix}");
        if !taken.contains(&candidate.to_lowercase()) {
            return candidate;
        }
    }
    unreachable!("die Zählung endet erst mit u32::MAX")
}

fn classify_entry(name: &str, is_dir: bool, spec: &KindSpec) -> Result<EntryRole, String> {
    let is_unsafe: bool = name.contains("..")
        || name.contains(':')
        || name.starts_with('/')
        || name.starts_with('\\');
    if is_unsafe {
        return Err(format!(
            "Das Archiv enthält den unzulässigen Eintrag „{name}“."
        ));
    }
    if is_dir && name.trim_end_matches('/') == spec.files_dir {
        return Ok(EntryRole::FilesDir);
    }
    if name == spec.manifest && !is_dir {
        return Ok(EntryRole::Manifest);
    }
    let file_name: Option<&str> = name
        .strip_prefix(spec.files_dir)
        .and_then(|rest: &str| rest.strip_prefix('/'))
        .filter(|rest: &&str| validate::is_plain_file_name(rest));
    match file_name {
        Some(found) if !is_dir => Ok(EntryRole::File(found.to_owned())),
        _ => Err(format!(
            "Das Archiv enthält den unerwarteten Eintrag „{name}“: erlaubt sind nur {} und {}/<Datei>.",
            spec.manifest, spec.files_dir
        )),
    }
}

fn read_archive(zip_path: &Path) -> Result<ReadArchive, String> {
    let file: File = File::open(zip_path)
        .map_err(|error| format!("Die Datei {} ist nicht lesbar: {error}", zip_path.display()))?;
    let mut archive: ZipArchive<File> =
        ZipArchive::new(file).map_err(|_| "Das ist keine lesbare ZIP-Datei.".to_owned())?;
    // Die Einträge liegen nach Namen in einer Tabelle: ein doppelter Name würde dort still einen
    // Eintrag verdecken und die Zählung verfälschen.
    if archive.has_duplicate_names() {
        return Err("Das Archiv enthält einen Namen doppelt.".to_owned());
    }
    if archive.len() > MAX_ENTRIES {
        return Err(format!("Das Archiv hat mehr als {MAX_ENTRIES} Einträge."));
    }
    // Erst die Namen: das Manifest, das im Archiv liegt, nennt die Art und damit die Regeln.
    let mut names: Vec<(String, bool)> = Vec::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index(index)
            .map_err(|_| "Das Archiv ist beschädigt oder verschlüsselt.".to_owned())?;
        let name: String = entry
            .name()
            .map_err(|_| "Das Archiv enthält einen Eintrag mit unlesbarem Namen.".to_owned())?
            .into_owned();
        names.push((name, entry.is_dir()));
    }
    let spec: &KindSpec = SkinKind::ALL
        .into_iter()
        .map(kinds::spec)
        .find(|spec: &&KindSpec| {
            names
                .iter()
                .any(|(name, is_dir)| name == spec.manifest && !is_dir)
        })
        .ok_or_else(|| {
            let manifests: Vec<&str> = SkinKind::ALL
                .into_iter()
                .map(|kind: SkinKind| kinds::spec(kind).manifest)
                .collect();
            format!("Im Archiv fehlt {}.", manifests.join(" oder "))
        })?;
    let mut manifest: Option<Vec<u8>> = None;
    let mut files: HashMap<String, (Vec<u8>, FileFormat)> = HashMap::new();
    let mut total_bytes: u64 = 0;
    for (index, (name, is_dir)) in names.iter().enumerate() {
        let role: EntryRole = classify_entry(name, *is_dir, spec)?;
        if role == EntryRole::FilesDir {
            continue;
        }
        let mut entry = archive
            .by_index(index)
            .map_err(|_| "Das Archiv ist beschädigt oder verschlüsselt.".to_owned())?;
        let bytes: Vec<u8> = read_entry(&mut entry, name, spec.max_file_bytes)?;
        total_bytes += bytes.len() as u64;
        if total_bytes > MAX_TOTAL_BYTES {
            return Err(format!(
                "Das Archiv ist entpackt größer als {} MiB.",
                MAX_TOTAL_BYTES / MIB
            ));
        }
        match role {
            EntryRole::Manifest => manifest = Some(bytes),
            EntryRole::File(file_name) => {
                let format: FileFormat = FileFormat::sniff(&bytes)
                    .filter(|format: &FileFormat| kinds::formats(spec.kind).contains(format))
                    .ok_or_else(|| {
                        format!("Die Datei „{name}“ hat kein Format, das ein Paket enthalten darf.")
                    })?;
                files.insert(file_name, (bytes, format));
            }
            EntryRole::FilesDir => {}
        }
    }
    let manifest: Vec<u8> =
        manifest.ok_or_else(|| format!("Im Archiv fehlt {}.", spec.manifest))?;
    Ok(ReadArchive {
        kind: spec.kind,
        manifest,
        files,
    })
}

/// Liest einen Eintrag höchstens bis `max` Bytes; die im Archiv angegebene Größe zählt nicht.
fn read_entry(entry: &mut impl Read, name: &str, max: u64) -> Result<Vec<u8>, String> {
    let mut bytes: Vec<u8> = Vec::new();
    entry
        .take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| format!("Der Eintrag „{name}“ ist nicht lesbar."))?;
    if bytes.len() as u64 > max {
        return Err(format!(
            "Der Eintrag „{name}“ ist größer als {} MiB.",
            max / MIB
        ));
    }
    Ok(bytes)
}

fn parse_manifest(bytes: &[u8]) -> Result<(String, SkinData), String> {
    let json: &[u8] = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    let value: serde_json::Value = serde_json::from_slice(json)
        .map_err(|_| "Das Manifest ist kein gültiges JSON.".to_owned())?;
    match value.get("format").and_then(serde_json::Value::as_u64) {
        Some(FORMAT_VERSION) => {}
        _ => {
            return Err(format!(
                "Das Manifest hat ein unbekanntes Format: der Verwalter liest nur Format {FORMAT_VERSION}."
            ));
        }
    }
    let kind: &str = value
        .get("kind")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "Das Manifest nennt keine Art.".to_owned())?;
    let name: String = value
        .get("name")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "Das Manifest nennt keinen Namen.".to_owned())?
        .to_owned();
    let data: serde_json::Value = value
        .get("data")
        .cloned()
        .ok_or_else(|| "Das Manifest enthält keine Daten.".to_owned())?;
    Ok((name, SkinData::from_parts(kind, data)?))
}

/// Legt die Dateien, auf die `data` verweist, unter dem Namensschema des Kerns in `dir` ab, trägt
/// die neuen Namen in `data` ein und prüft zuletzt die Daten.
fn prepare_dir(archive: &ReadArchive, data: &mut SkinData, dir: &Path) -> Result<(), String> {
    for file in kinds::pack_files(data) {
        let Some(old_name) = kinds::file_ref(data, &file)?.take() else {
            continue;
        };
        let (bytes, format) = archive.files.get(&old_name).ok_or_else(|| {
            format!("Das Paket verweist auf die Datei „{old_name}“, die im Archiv fehlt.")
        })?;
        if !kinds::allowed(&file).contains(format) {
            return Err(format!(
                "Die Datei „{old_name}“ hat das Format {}, das hier nicht erlaubt ist.",
                format.ext().to_uppercase()
            ));
        }
        let new_name: String = format!("{}.{}", file.stem(), format.ext());
        fs::write(dir.join(&new_name), bytes)
            .map_err(|error| format!("Die Datei ist nicht speicherbar: {error}"))?;
        *kinds::file_ref(data, &file)? = Some(new_name);
    }
    kinds::validate_data(data, dir)
}
