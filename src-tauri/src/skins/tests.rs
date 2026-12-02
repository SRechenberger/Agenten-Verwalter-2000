//! Tests des Paket-Kerns (ADR 086). Nur reine Funktionen: kein Tauri, ein Datenordner unter dem
//! Temp-Ordner mit eigenem Namen je Test und eine Datenbank im Speicher.
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use super::archive::{MAX_ENTRIES, MAX_TOTAL_BYTES};
use super::icon::active_icon_bytes;
use super::kinds::{
    FileFormat, PackFile, SkinData, SkinKind, allowed, formats, pack_files, standard_data,
};
use super::model::{SkinPack, StyleData};
use super::{
    cleanup_on_start, create, delete, export, get, import, list, remove_file, rename, save,
    set_file,
};
use crate::db::Database;
use crate::db::settings as setting_rows;
use crate::db::skins::{self as skin_rows, SkinRow};
use crate::settings::{self, model::SettingsChange};

const MIB: usize = 1024 * 1024;
const PNG_HEAD: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const ICO_HEAD: &[u8] = &[0x00, 0x00, 0x01, 0x00];

struct Fixture {
    dir: PathBuf,
    root: PathBuf,
    database: Database,
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        let dir =
            std::env::temp_dir().join(format!("verwalter-skins-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("Ordner");
        // Im Speicher: Der Ordner bleibt auch unter Windows nicht liegen, weil keine Datei offen ist.
        let database = Database::open(Path::new(":memory:")).expect("Datenbank");
        let root = dir.join("data").join("skins");
        Fixture {
            dir,
            root,
            database,
        }
    }

    fn style(&self, name: &str) -> SkinPack {
        create(&self.database, &self.root, SkinKind::Style, name, None).expect("Theme")
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.dir.join(name);
        fs::write(&path, bytes).expect("Datei");
        path
    }

    fn put(&self, id: &str, target: &PackFile, name: &str, bytes: &[u8]) -> SkinPack {
        let path = self.file(name, bytes);
        set_file(&self.database, &self.root, id, target, &path).expect("Datei im Paket")
    }

    fn zip(&self, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
        let path = self.dir.join(name);
        write_zip(&path, entries);
        path
    }

    /// Alles, was unter dem Wurzelordner der Pakete liegt, als relative Pfade.
    fn tree(&self) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        collect(&self.root, &self.root, &mut found);
        found
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Die Stildaten eines Pakets; kommt eine zweite Art dazu, bricht kein Test an dieser Stelle.
fn style_of(data: &SkinData) -> &StyleData {
    #[allow(unreachable_patterns)]
    match data {
        SkinData::Style(style) => style,
        _ => panic!("kein Stilpaket"),
    }
}

fn collect(root: &Path, dir: &Path, found: &mut BTreeSet<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let relative = entry
            .path()
            .strip_prefix(root)
            .expect("unter der Wurzel")
            .to_string_lossy()
            .into_owned();
        found.insert(relative);
        collect(root, &entry.path(), found);
    }
}

fn png(length: usize) -> Vec<u8> {
    let mut bytes = PNG_HEAD.to_vec();
    bytes.resize(length, 0);
    bytes
}

fn gif() -> Vec<u8> {
    b"GIF89a\x01\x00\x01\x00".to_vec()
}

fn webp() -> Vec<u8> {
    b"RIFF\x04\x00\x00\x00WEBPVP8 ".to_vec()
}

fn ico() -> Vec<u8> {
    let mut bytes = ICO_HEAD.to_vec();
    bytes.extend_from_slice(&[1, 0, 0, 0]);
    bytes
}

fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let mut writer = ZipWriter::new(File::create(path).expect("ZIP-Datei"));
    let options = SimpleFileOptions::default();
    for (name, bytes) in entries {
        if name.ends_with('/') {
            writer.add_directory(*name, options).expect("Verzeichnis");
        } else {
            writer.start_file(*name, options).expect("Eintrag");
            writer.write_all(bytes).expect("Bytes");
        }
    }
    writer.finish().expect("ZIP fertig");
}

fn manifest_with(format: u64, kind: &str, name: &str, data: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({ "format": format, "kind": kind, "name": name, "data": data }))
        .expect("JSON")
}

fn style_value() -> Value {
    serde_json::to_value(StyleData::standard()).expect("Wert")
}

fn style_manifest() -> Vec<u8> {
    manifest_with(1, "style", "Fremd", &style_value())
}

fn style_with(key: &str, value: Value) -> Value {
    let mut data = style_value();
    data[key] = value;
    data
}

/// Das Ergebnis eines Imports, der scheitern soll: der Satz des Fehlers, und unter `skins/` liegt
/// danach nichts Neues.
fn rejection(fixture: &Fixture, archive: &Path) -> String {
    let before = fixture.tree();
    let error = import(&fixture.database, &fixture.root, archive).expect_err("abgelehnt");
    assert_eq!(fixture.tree(), before, "der Import hat etwas liegen lassen");
    let packs = list(&fixture.database, &fixture.root).expect("Liste");
    assert!(packs.is_empty(), "der Import hat ein Paket angelegt");
    error.to_string()
}

fn rejects(name: &str, entries: &[(&str, &[u8])]) -> String {
    let fixture = Fixture::new(name);
    let archive = fixture.zip("in.zip", entries);
    rejection(&fixture, &archive)
}

// ------------------------------------------------------------------ Import: Ablehnungsgründe

#[test]
fn an_import_with_too_many_entries_leaves_nothing_on_disk() {
    let manifest = style_manifest();
    let names: Vec<String> = (0..MAX_ENTRIES)
        .map(|index| format!("bilder/f{index}.png"))
        .collect();
    let mut entries: Vec<(&str, &[u8])> = vec![("skin.json", manifest.as_slice())];
    entries.extend(names.iter().map(|name| (name.as_str(), PNG_HEAD)));
    let message = rejects("too-many", &entries);
    assert!(message.contains("mehr als 64 Einträge"), "{message}");
}

#[test]
fn an_import_unpacking_to_more_than_the_total_limit_leaves_nothing_on_disk() {
    let manifest = style_manifest();
    let big = png(2 * MIB);
    let names: Vec<String> = (0..11)
        .map(|index| format!("bilder/g{index}.png"))
        .collect();
    assert!(11 * big.len() as u64 > MAX_TOTAL_BYTES);
    let mut entries: Vec<(&str, &[u8])> = vec![("skin.json", manifest.as_slice())];
    entries.extend(names.iter().map(|name| (name.as_str(), big.as_slice())));
    let message = rejects("too-big-total", &entries);
    assert!(message.contains("entpackt größer"), "{message}");
}

#[test]
fn an_import_with_a_file_over_the_file_limit_leaves_nothing_on_disk() {
    let manifest = style_manifest();
    let big = png(2 * MIB + 1);
    let message = rejects(
        "big-file",
        &[("skin.json", &manifest), ("bilder/a.png", &big)],
    );
    assert!(message.contains("größer als 2 MiB"), "{message}");
}

#[test]
fn an_import_with_a_parent_dir_entry_leaves_nothing_on_disk() {
    let manifest = style_manifest();
    let message = rejects(
        "parent-dir",
        &[("skin.json", &manifest), ("bilder/../evil.png", PNG_HEAD)],
    );
    assert!(message.contains("unzulässigen Eintrag"), "{message}");
}

#[test]
fn an_import_with_a_colon_in_an_entry_name_leaves_nothing_on_disk() {
    let manifest = style_manifest();
    let message = rejects(
        "colon",
        &[("skin.json", &manifest), ("bilder/C:evil.png", PNG_HEAD)],
    );
    assert!(message.contains("unzulässigen Eintrag"), "{message}");
}

#[test]
fn an_import_with_a_leading_slash_entry_leaves_nothing_on_disk() {
    let manifest = style_manifest();
    let message = rejects(
        "slash",
        &[("skin.json", &manifest), ("/evil.png", PNG_HEAD)],
    );
    assert!(message.contains("unzulässigen Eintrag"), "{message}");
}

#[test]
fn an_import_with_a_leading_backslash_entry_leaves_nothing_on_disk() {
    let manifest = style_manifest();
    let message = rejects(
        "backslash",
        &[("skin.json", &manifest), ("\\evil.png", PNG_HEAD)],
    );
    assert!(message.contains("unzulässigen Eintrag"), "{message}");
}

#[test]
fn an_import_with_an_entry_besides_manifest_and_files_leaves_nothing_on_disk() {
    let manifest = style_manifest();
    let message = rejects(
        "foreign-entry",
        &[("skin.json", &manifest), ("readme.txt", b"hallo")],
    );
    assert!(message.contains("unerwarteten Eintrag"), "{message}");
}

#[test]
fn an_import_with_a_file_in_a_subfolder_of_the_files_folder_leaves_nothing_on_disk() {
    let manifest = style_manifest();
    let message = rejects(
        "subfolder",
        &[("skin.json", &manifest), ("bilder/sub/a.png", PNG_HEAD)],
    );
    assert!(message.contains("unerwarteten Eintrag"), "{message}");
}

#[test]
fn an_import_with_a_duplicate_entry_leaves_nothing_on_disk() {
    // Das Schreiben verbietet gleiche Namen; zwei gleich lange Namen und ein Austausch im Archiv
    // (lokaler Kopf und Verzeichnis) ergeben sie.
    let fixture = Fixture::new("duplicate");
    let manifest = style_manifest();
    let archive = fixture.zip(
        "in.zip",
        &[
            ("skin.json", &manifest),
            ("bilder/a.png", PNG_HEAD),
            ("bilder/b.png", PNG_HEAD),
        ],
    );
    let bytes = fs::read(&archive).expect("Archiv");
    let swapped: Vec<u8> = replace_all(&bytes, b"bilder/b.png", b"bilder/a.png");
    fs::write(&archive, swapped).expect("Archiv geändert");
    let message = rejection(&fixture, &archive);
    assert!(message.contains("doppelt"), "{message}");
}

fn replace_all(bytes: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index..].starts_with(from) {
            out.extend_from_slice(to);
            index += from.len();
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    out
}

#[test]
fn an_import_with_a_file_that_is_not_an_image_leaves_nothing_on_disk() {
    let manifest = style_manifest();
    let message = rejects(
        "no-image",
        &[("skin.json", &manifest), ("bilder/a.png", b"kein Bild")],
    );
    assert!(message.contains("kein Format"), "{message}");
}

#[test]
fn an_import_with_an_icon_that_is_a_gif_leaves_nothing_on_disk() {
    let manifest = manifest_with(1, "style", "Fremd", &style_with("icon", json!("i.gif")));
    let message = rejects(
        "icon-gif",
        &[("skin.json", &manifest), ("bilder/i.gif", &gif())],
    );
    assert!(message.contains("nicht erlaubt"), "{message}");
}

#[test]
fn an_import_with_an_icon_that_is_a_webp_leaves_nothing_on_disk() {
    let manifest = manifest_with(1, "style", "Fremd", &style_with("icon", json!("i.webp")));
    let message = rejects(
        "icon-webp",
        &[("skin.json", &manifest), ("bilder/i.webp", &webp())],
    );
    assert!(message.contains("nicht erlaubt"), "{message}");
}

#[test]
fn an_import_with_an_ico_as_background_image_leaves_nothing_on_disk() {
    let manifest = manifest_with(
        1,
        "style",
        "Fremd",
        &style_with("sidebarImage", json!("s.ico")),
    );
    let message = rejects(
        "background-ico",
        &[("skin.json", &manifest), ("bilder/s.ico", &ico())],
    );
    assert!(message.contains("nicht erlaubt"), "{message}");
}

#[test]
fn an_import_without_a_manifest_leaves_nothing_on_disk() {
    let message = rejects("no-manifest", &[("bilder/a.png", PNG_HEAD)]);
    assert!(message.contains("fehlt skin.json"), "{message}");
}

#[test]
fn an_import_with_a_manifest_that_is_not_json_leaves_nothing_on_disk() {
    let message = rejects("no-json", &[("skin.json", b"{ nicht json")]);
    assert!(message.contains("kein gültiges JSON"), "{message}");
}

#[test]
fn an_import_with_format_two_leaves_nothing_on_disk() {
    let manifest = manifest_with(2, "style", "Fremd", &style_value());
    let message = rejects("format-two", &[("skin.json", &manifest)]);
    assert!(message.contains("unbekanntes Format"), "{message}");
}

#[test]
fn an_import_of_the_kind_figures_leaves_nothing_on_disk() {
    let manifest = manifest_with(
        1,
        "figures",
        "Fremd",
        &json!({ "custom": [], "builtin": [] }),
    );
    let message = rejects("kind-figures", &[("skin.json", &manifest)]);
    assert!(
        message.contains("kennt dieser Verwalter nicht"),
        "{message}"
    );
}

#[test]
fn an_import_of_the_kind_sound_leaves_nothing_on_disk() {
    let manifest = manifest_with(1, "sound", "Fremd", &json!({}));
    let message = rejects("kind-sound", &[("skin.json", &manifest)]);
    assert!(
        message.contains("kennt dieser Verwalter nicht"),
        "{message}"
    );
}

#[test]
fn an_import_with_an_invalid_color_leaves_nothing_on_disk() {
    let mut data = style_value();
    data["dark"]["accent"] = json!("rot");
    let manifest = manifest_with(1, "style", "Fremd", &data);
    let message = rejects("bad-color", &[("skin.json", &manifest)]);
    assert!(message.contains("ungültig"), "{message}");
}

#[test]
fn an_import_with_an_opacity_of_61_leaves_nothing_on_disk() {
    let manifest = manifest_with(
        1,
        "style",
        "Fremd",
        &style_with("sidebarOpacity", json!(61)),
    );
    let message = rejects("opacity", &[("skin.json", &manifest)]);
    assert!(message.contains("Deckkraft"), "{message}");
}

#[test]
fn an_import_referencing_a_missing_file_leaves_nothing_on_disk() {
    let manifest = manifest_with(
        1,
        "style",
        "Fremd",
        &style_with("contentImage", json!("fehlt.png")),
    );
    let message = rejects("missing-file", &[("skin.json", &manifest)]);
    assert!(message.contains("im Archiv fehlt"), "{message}");
}

#[test]
fn an_import_of_a_file_that_is_no_zip_leaves_nothing_on_disk() {
    let fixture = Fixture::new("no-zip");
    let archive = fixture.file("in.zip", b"das ist kein Archiv");
    let message = rejection(&fixture, &archive);
    assert!(message.contains("keine lesbare ZIP-Datei"), "{message}");
}

#[test]
fn a_manifest_with_a_byte_order_mark_and_a_folder_entry_is_accepted() {
    let fixture = Fixture::new("bom");
    let mut manifest = vec![0xEF, 0xBB, 0xBF];
    manifest.extend(style_manifest());
    let archive = fixture.zip("in.zip", &[("bilder/", b""), ("skin.json", &manifest)]);
    let pack = import(&fixture.database, &fixture.root, &archive).expect("angenommen");
    assert_eq!(pack.name, "Fremd");
}

// ------------------------------------------------------------------ Import: Randfälle

#[test]
fn an_import_with_a_file_entry_named_like_the_files_folder_leaves_nothing_on_disk() {
    let manifest = style_manifest();
    let message = rejects(
        "files-dir-as-file",
        &[("skin.json", &manifest), ("bilder", PNG_HEAD)],
    );
    assert!(message.contains("unerwarteten Eintrag"), "{message}");
}

#[test]
fn an_import_with_an_entry_that_only_starts_like_the_files_folder_leaves_nothing_on_disk() {
    let manifest = style_manifest();
    let message = rejects(
        "files-dir-prefix",
        &[("skin.json", &manifest), ("bilderx.png", PNG_HEAD)],
    );
    assert!(message.contains("unerwarteten Eintrag"), "{message}");
}

#[test]
fn an_import_with_exactly_the_maximum_number_of_entries_is_accepted() {
    let fixture = Fixture::new("entries-at-limit");
    let manifest = style_manifest();
    let names: Vec<String> = (1..MAX_ENTRIES)
        .map(|index| format!("bilder/f{index}.png"))
        .collect();
    let mut entries: Vec<(&str, &[u8])> = vec![("skin.json", manifest.as_slice())];
    entries.extend(names.iter().map(|name| (name.as_str(), PNG_HEAD)));
    assert_eq!(entries.len(), MAX_ENTRIES);
    let archive = fixture.zip("in.zip", &entries);
    import(&fixture.database, &fixture.root, &archive).expect("angenommen");
}

/// Ein Archiv aus dem Manifest und Dateien, die zusammen mit ihm `total` Bytes entpackt ergeben.
fn archive_unpacking_to(fixture: &Fixture, total: usize) -> PathBuf {
    let manifest = style_manifest();
    let mut rest = total - manifest.len();
    let mut files: Vec<Vec<u8>> = Vec::new();
    while rest > 0 {
        let size = rest.min(2 * MIB);
        files.push(png(size));
        rest -= size;
    }
    let names: Vec<String> = (0..files.len())
        .map(|index| format!("bilder/g{index}.png"))
        .collect();
    let mut entries: Vec<(&str, &[u8])> = vec![("skin.json", manifest.as_slice())];
    entries.extend(
        names
            .iter()
            .zip(&files)
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice())),
    );
    fixture.zip("in.zip", &entries)
}

#[test]
fn an_import_unpacking_to_exactly_the_total_limit_is_accepted() {
    let fixture = Fixture::new("total-at-limit");
    let archive = archive_unpacking_to(&fixture, MAX_TOTAL_BYTES as usize);
    import(&fixture.database, &fixture.root, &archive).expect("angenommen");
}

#[test]
fn an_import_unpacking_to_one_byte_over_the_total_limit_leaves_nothing_on_disk() {
    let fixture = Fixture::new("total-over-limit");
    let archive = archive_unpacking_to(&fixture, MAX_TOTAL_BYTES as usize + 1);
    let message = rejection(&fixture, &archive);
    assert!(message.contains("entpackt größer"), "{message}");
}

#[test]
fn the_formats_of_a_kind_are_the_union_of_what_its_roles_allow() {
    for kind in SkinKind::ALL {
        let roles = pack_files(&standard_data(kind));
        let from_roles: Vec<FileFormat> = roles
            .iter()
            .flat_map(|role| allowed(role).iter().copied())
            .collect();
        let formats = formats(kind);
        assert!(
            from_roles.iter().all(|format| formats.contains(format)),
            "{kind:?}"
        );
        assert!(
            formats.iter().all(|format| from_roles.contains(format)),
            "{kind:?}"
        );
    }
}

// ------------------------------------------------------------------ Rundweg

#[test]
fn export_then_import_gives_a_second_package_with_the_same_data_and_only_referenced_files() {
    let fixture = Fixture::new("roundtrip");
    let pack = fixture.style("Mein Theme");
    fixture.put(&pack.id, &PackFile::SidebarImage, "a.bin", &png(64));
    fixture.put(&pack.id, &PackFile::ContentImage, "b.bin", &gif());
    let pack = fixture.put(&pack.id, &PackFile::Icon, "c.bin", &ico());
    // Eine Datei, auf die nichts verweist, kommt nicht ins Archiv.
    fs::write(Path::new(&pack.dir).join("stray.png"), png(16)).expect("Streu");

    let dest = fixture.dir.join("out");
    let written = export(&fixture.database, &fixture.root, &pack.id, &dest).expect("Export");
    assert_eq!(written, dest.with_extension("zip"), "die Endung fehlte");
    let mut archive = ZipArchive::new(File::open(&written).expect("ZIP")).expect("lesbar");
    let mut names: Vec<String> = (0..archive.len())
        .map(|index| {
            archive
                .by_index(index)
                .expect("Eintrag")
                .name()
                .expect("Name")
                .into_owned()
        })
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "bilder/content.gif",
            "bilder/icon.ico",
            "bilder/sidebar.png",
            "skin.json"
        ]
    );

    let copy = import(&fixture.database, &fixture.root, &written).expect("Import");
    assert_eq!(copy.name, "Mein Theme (2)");
    assert_ne!(copy.id, pack.id);
    assert_eq!(copy.data, pack.data);
    let copied: BTreeSet<String> = fs::read_dir(&copy.dir)
        .expect("Ordner")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    let expected: BTreeSet<String> = ["sidebar.png", "content.gif", "icon.ico"]
        .map(str::to_owned)
        .into();
    assert_eq!(copied, expected);
    let again = import(&fixture.database, &fixture.root, &written).expect("Import");
    assert_eq!(again.name, "Mein Theme (3)");
    assert_eq!(
        fixture
            .tree()
            .iter()
            .filter(|path| path.starts_with(".import"))
            .count(),
        0
    );
}

#[test]
fn export_ends_on_zip_in_any_case_and_appends_it_otherwise() {
    let fixture = Fixture::new("export-ext");
    let pack = fixture.style("A");
    for (given, expected) in [
        ("Nord 2.0", "Nord 2.0.zip"),
        ("out.theme", "out.theme.zip"),
        ("a.ZIP", "a.ZIP"),
        ("b.zip", "b.zip"),
        ("c", "c.zip"),
    ] {
        let dest = fixture.dir.join(given);
        let written = export(&fixture.database, &fixture.root, &pack.id, &dest).expect("Export");
        assert_eq!(written, fixture.dir.join(expected), "{given}");
        assert!(written.is_file(), "{given}");
    }
}

// ------------------------------------------------------------------ Ablage

#[test]
fn a_png_named_gif_is_stored_as_sidebar_png() {
    let fixture = Fixture::new("sniff");
    let pack = fixture.style("A");
    let pack = fixture.put(&pack.id, &PackFile::SidebarImage, "bild.gif", &png(32));
    let style = style_of(&pack.data);
    assert_eq!(style.sidebar_image.as_deref(), Some("sidebar.png"));
    assert!(Path::new(&pack.dir).join("sidebar.png").is_file());
}

#[test]
fn a_new_image_with_another_extension_replaces_the_old_file_of_the_same_target() {
    let fixture = Fixture::new("replace");
    let pack = fixture.style("A");
    fixture.put(&pack.id, &PackFile::SidebarImage, "a.png", &png(32));
    let pack = fixture.put(&pack.id, &PackFile::SidebarImage, "b.gif", &gif());
    let style = style_of(&pack.data);
    assert_eq!(style.sidebar_image.as_deref(), Some("sidebar.gif"));
    assert!(!Path::new(&pack.dir).join("sidebar.png").exists());
}

#[test]
fn a_gif_or_webp_as_icon_is_rejected_and_png_and_ico_are_accepted() {
    let fixture = Fixture::new("icon-formats");
    let pack = fixture.style("A");
    for (name, bytes) in [("i.gif", gif()), ("i.webp", webp())] {
        let path = fixture.file(name, &bytes);
        let error = set_file(
            &fixture.database,
            &fixture.root,
            &pack.id,
            &PackFile::Icon,
            &path,
        )
        .expect_err("abgelehnt");
        assert!(
            error.to_string().contains("erwartet wird PNG oder ICO"),
            "{error}"
        );
    }
    assert!(!Path::new(&pack.dir).join("icon.gif").exists());
    fixture.put(&pack.id, &PackFile::Icon, "i.png", &png(32));
    let pack = fixture.put(&pack.id, &PackFile::Icon, "i.ico", &ico());
    let style = style_of(&pack.data);
    assert_eq!(style.icon.as_deref(), Some("icon.ico"));
    assert!(!Path::new(&pack.dir).join("icon.png").exists());
}

#[test]
fn a_file_over_two_mib_is_rejected_and_nothing_is_stored() {
    let fixture = Fixture::new("big-image");
    let pack = fixture.style("A");
    let path = fixture.file("big.png", &png(2 * MIB + 1));
    let error = set_file(
        &fixture.database,
        &fixture.root,
        &pack.id,
        &PackFile::SidebarImage,
        &path,
    )
    .expect_err("abgelehnt");
    assert!(error.to_string().contains("größer als 2 MiB"), "{error}");
    assert_eq!(fs::read_dir(&pack.dir).expect("Ordner").count(), 0);
    fixture.put(&pack.id, &PackFile::SidebarImage, "ok.png", &png(2 * MIB));
}

#[test]
fn removing_a_file_deletes_it_and_clears_the_reference() {
    let fixture = Fixture::new("remove");
    let pack = fixture.style("A");
    fixture.put(&pack.id, &PackFile::ContentImage, "a.png", &png(32));
    let pack = remove_file(
        &fixture.database,
        &fixture.root,
        &pack.id,
        &PackFile::ContentImage,
    )
    .expect("weg");
    let style = style_of(&pack.data);
    assert_eq!(style.content_image, None);
    assert_eq!(fs::read_dir(&pack.dir).expect("Ordner").count(), 0);
}

#[test]
fn saving_invalid_data_changes_nothing() {
    let fixture = Fixture::new("save-invalid");
    let pack = fixture.style("A");
    let mut broken = StyleData::standard();
    broken.light.base = "weiß".to_owned();
    let error = save(
        &fixture.database,
        &fixture.root,
        &pack.id,
        SkinData::Style(Box::new(broken)),
    )
    .expect_err("abgelehnt");
    assert!(error.to_string().contains("ungültig"), "{error}");
    assert_eq!(
        get(&fixture.database, &fixture.root, &pack.id).expect("Paket"),
        pack
    );
}

#[test]
fn saving_lowercases_colors_and_a_missing_file_reference_is_rejected() {
    let fixture = Fixture::new("save-colors");
    let pack = fixture.style("A");
    let mut data = StyleData::standard();
    data.dark.accent = "#ABCDEF".to_owned();
    let saved = save(
        &fixture.database,
        &fixture.root,
        &pack.id,
        SkinData::Style(Box::new(data.clone())),
    )
    .expect("gespeichert");
    let style = style_of(&saved.data);
    assert_eq!(style.dark.accent, "#abcdef");
    data.icon = Some("fehlt.png".to_owned());
    save(
        &fixture.database,
        &fixture.root,
        &pack.id,
        SkinData::Style(Box::new(data)),
    )
    .expect_err("Verweis ohne Datei");
}

#[test]
fn a_new_theme_has_the_default_values_and_a_copy_takes_the_files() {
    let fixture = Fixture::new("create");
    let pack = fixture.style("A");
    assert_eq!(pack.data, SkinData::Style(Box::new(StyleData::standard())));
    let standard = style_of(&pack.data);
    assert_eq!(standard.light.border, "#cecece");
    assert_eq!(standard.dark.accent, "#e0825c");
    assert_eq!(
        (standard.sidebar_opacity, standard.content_opacity),
        (20, 10)
    );
    let source = fixture.put(&pack.id, &PackFile::Icon, "i.png", &png(32));
    let copy = create(
        &fixture.database,
        &fixture.root,
        SkinKind::Style,
        "B",
        Some(&source.id),
    )
    .expect("Kopie");
    assert_eq!(copy.data, source.data);
    assert!(Path::new(&copy.dir).join("icon.png").is_file());
    let renamed = rename(&fixture.database, &fixture.root, &copy.id, "  C  ").expect("umbenannt");
    assert_eq!(renamed.name, "C");
    create(
        &fixture.database,
        &fixture.root,
        SkinKind::Style,
        "  ",
        None,
    )
    .expect_err("Name leer");
}

#[test]
fn deleting_a_package_removes_the_row_and_the_folder() {
    let fixture = Fixture::new("delete");
    let pack = fixture.style("A");
    fixture.put(&pack.id, &PackFile::Icon, "i.png", &png(32));
    delete(&fixture.database, &fixture.root, &pack.id).expect("gelöscht");
    assert!(get(&fixture.database, &fixture.root, &pack.id).is_err());
    assert!(!Path::new(&pack.dir).exists());
    assert!(
        list(&fixture.database, &fixture.root)
            .expect("Liste")
            .is_empty()
    );
}

// ------------------------------------------------------------------ Aufräumen beim Start

#[test]
fn cleanup_on_start_removes_import_folders_and_unreferenced_files_but_keeps_referenced_ones() {
    let fixture = Fixture::new("cleanup");
    let pack = fixture.style("A");
    fixture.put(&pack.id, &PackFile::Icon, "i.png", &png(32));
    fs::write(Path::new(&pack.dir).join("stray.gif"), gif()).expect("Streu");
    let leftover = fixture.root.join(".import-abc");
    fs::create_dir_all(&leftover).expect("Rest");
    fs::write(leftover.join("x.png"), png(8)).expect("Rest");
    cleanup_on_start(&fixture.database, &fixture.root);
    assert!(!leftover.exists());
    assert!(!Path::new(&pack.dir).join("stray.gif").exists());
    assert!(Path::new(&pack.dir).join("icon.png").is_file());
}

#[test]
fn cleanup_on_start_keeps_every_file_of_a_package_it_cannot_read() {
    let fixture = Fixture::new("cleanup-unknown");
    let dir = fixture.root.join("fremd");
    fs::create_dir_all(&dir).expect("Ordner");
    fs::write(dir.join("klang.wav"), b"RIFF").expect("Datei");
    insert_row(&fixture, "fremd", "unbekannt", "Klang", "{}");
    cleanup_on_start(&fixture.database, &fixture.root);
    assert!(dir.join("klang.wav").is_file());
}

// ------------------------------------------------------------------ Einstellung

fn insert_row(fixture: &Fixture, id: &str, kind: &str, name: &str, data: &str) {
    let row = SkinRow {
        id: id.to_owned(),
        kind: kind.to_owned(),
        name: name.to_owned(),
        data: data.to_owned(),
        changed_at: "2026-12-02T00:00:00Z".to_owned(),
    };
    fixture
        .database
        .with(|connection| skin_rows::insert(connection, &row))
        .expect("Zeile");
}

fn store_choice(fixture: &Fixture, id: &str) {
    fixture
        .database
        .with(|connection| setting_rows::write(connection, "skin_style", id))
        .expect("Einstellung");
}

#[test]
fn skin_style_naming_a_missing_package_loads_as_none_and_keeps_the_stored_text() {
    let fixture = Fixture::new("setting-missing");
    store_choice(&fixture, "gibt-es-nicht");
    assert_eq!(
        settings::load(&fixture.database).expect("laden").skin_style,
        None
    );
    let stored = fixture
        .database
        .with(|connection| setting_rows::read_all(connection))
        .expect("alles");
    assert_eq!(
        stored.get("skin_style").map(String::as_str),
        Some("gibt-es-nicht")
    );
}

#[test]
fn skin_style_naming_a_row_of_another_kind_loads_as_none() {
    let fixture = Fixture::new("setting-kind");
    insert_row(&fixture, "klang-1", "unbekannt", "Klang", "{}");
    store_choice(&fixture, "klang-1");
    assert_eq!(
        settings::load(&fixture.database).expect("laden").skin_style,
        None
    );
    // Die Zeile mit unbekannter Art fehlt in der Liste und wird von `get` mit einem Satz abgelehnt.
    assert!(
        list(&fixture.database, &fixture.root)
            .expect("Liste")
            .is_empty()
    );
    let error = get(&fixture.database, &fixture.root, "klang-1").expect_err("unbekannte Art");
    assert!(
        error.to_string().contains("kennt dieser Verwalter nicht"),
        "{error}"
    );
}

#[test]
fn writing_skin_style_checks_the_package_and_none_clears_the_choice() {
    let fixture = Fixture::new("setting-write");
    let pack = fixture.style("A");
    insert_row(&fixture, "klang-1", "unbekannt", "Klang", "{}");
    for bad in ["gibt-es-nicht", "klang-1"] {
        let error = settings::update(
            &fixture.database,
            SettingsChange::SkinStyle {
                value: Some(bad.to_owned()),
            },
        )
        .expect_err("abgelehnt");
        assert!(error.to_string().ends_with('.'), "ein Satz: {error}");
    }
    let chosen = settings::update(
        &fixture.database,
        SettingsChange::SkinStyle {
            value: Some(pack.id.clone()),
        },
    )
    .expect("gewählt");
    assert_eq!(chosen.skin_style.as_deref(), Some(pack.id.as_str()));
    let cleared = settings::update(&fixture.database, SettingsChange::SkinStyle { value: None })
        .expect("abgewählt");
    assert_eq!(cleared.skin_style, None);
    // Ein gelöschtes Paket bleibt in der Einstellung, gilt aber als `None`.
    settings::update(
        &fixture.database,
        SettingsChange::SkinStyle {
            value: Some(pack.id.clone()),
        },
    )
    .expect("gewählt");
    delete(&fixture.database, &fixture.root, &pack.id).expect("gelöscht");
    assert_eq!(
        settings::load(&fixture.database).expect("laden").skin_style,
        None
    );
}

// ------------------------------------------------------------------ Symbol

#[test]
fn the_icon_decision_returns_the_bytes_of_the_active_theme_and_none_otherwise() {
    let fixture = Fixture::new("icon");
    // Ohne Theme.
    assert_eq!(active_icon_bytes(&fixture.database, &fixture.root), None);
    let pack = fixture.style("A");
    let choose = |id: &str| {
        settings::update(
            &fixture.database,
            SettingsChange::SkinStyle {
                value: Some(id.to_owned()),
            },
        )
        .expect("gewählt");
    };
    choose(&pack.id);
    // Ohne Symbol im Theme.
    assert_eq!(active_icon_bytes(&fixture.database, &fixture.root), None);
    let bytes = png(40);
    fixture.put(&pack.id, &PackFile::Icon, "i.png", &bytes);
    assert_eq!(
        active_icon_bytes(&fixture.database, &fixture.root),
        Some(bytes)
    );
    // Datei fehlt.
    let file = Path::new(&pack.dir).join("icon.png");
    fs::remove_file(&file).expect("weg");
    assert_eq!(active_icon_bytes(&fixture.database, &fixture.root), None);
    // Datei nicht lesbar: an ihrer Stelle liegt ein Ordner.
    fs::create_dir(&file).expect("Ordner");
    assert_eq!(active_icon_bytes(&fixture.database, &fixture.root), None);
}
