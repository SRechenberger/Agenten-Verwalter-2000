//! Artefakte: Dateien und Ordner, die der Agent im Ordner `.artefakte` des Vorhabens ablegt
//! (ADR 026, 047). Hier liegen Ordner, Liste, Typ-Erkennung und die Pfadprüfung; ausgeliefert wird
//! über einen eigenen Server auf `127.0.0.1` (`server`), alles außer HTML in einer Betrachter-Seite
//! (`viewers`).
pub mod extern_files;
pub mod folder;
pub mod model;
pub mod range;
pub mod server;
pub mod state;
pub mod tools;
pub mod viewers;

use std::cmp::Ordering;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use model::{Artifact, ArtifactKind, ArtifactOwner};

use crate::changes::attribution::{NORMALIZED_SEPARATOR, normalize_path};
use crate::error::CommandError;

pub const DIR_NAME: &str = ".artefakte";

const MAX_TITLE_BYTES: u64 = 65_536;
const MAX_TITLE_CHARS: usize = 200;
/// Höchstens so viele Einträge eines Ordners werden für Größe und Anzahl gezählt.
const MAX_FOLDER_ENTRIES: u32 = 1000;
pub const INDEX_PAGE: &str = "index.html";
/// Endungen, die „Mit Standardprogramm öffnen“ startet: Dokumente und Medien. Nie etwas, dessen
/// Standardprogramm es ausführen könnte, auch keine Skripte (`sh`, `py`, `bat` …): Code zeigt der
/// Betrachter der App.
const OPENABLE_EXTENSIONS: &[&str] = &[
    "html", "htm", "md", "markdown", "json", "jsonl", "ndjson", "yaml", "yml", "toml", "ini",
    "env", "xml", "csv", "tsv", "txt", "log", "diff", "patch", "mmd", "mermaid", "png", "jpg",
    "jpeg", "gif", "webp", "avif", "svg", "ico", "mp4", "webm", "mp3", "wav", "ogg", "m4a", "pdf",
    "docx", "xlsx", "pptx", "odt", "ods", "odp",
];
const HTML_ENTITIES: [(&str, &str); 6] = [
    ("&lt;", "<"),
    ("&gt;", ">"),
    ("&quot;", "\""),
    ("&#39;", "'"),
    ("&nbsp;", " "),
    // Zuletzt: sonst würde aus `&amp;lt;` erst `&lt;` und dann `<`.
    ("&amp;", "&"),
];

/// Der Ordner `.artefakte` im Workspace des Vorhabens — alle Sessions teilen ihn.
pub fn dir(workspace: &Path) -> PathBuf {
    workspace.join(DIR_NAME)
}

/// Legt den Ordner `.artefakte` an, falls er fehlt, und gibt ihn zurück.
pub fn prepare(workspace: &Path) -> io::Result<PathBuf> {
    let target = dir(workspace);
    fs::create_dir_all(&target)?;
    Ok(target)
}

/// Typ einer Datei aus Endung bzw. Name. Einzige Zuordnungstabelle der App; Ordner bestimmt
/// `list` (`Site` oder `Folder`).
pub fn kind_of(path: &Path) -> ArtifactKind {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if is_env_name(&name) {
        return ArtifactKind::Config;
    }
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "html" | "htm" => ArtifactKind::Html,
        "md" | "markdown" => ArtifactKind::Markdown,
        "json" => ArtifactKind::Json,
        "jsonl" | "ndjson" => ArtifactKind::JsonLines,
        "yaml" | "yml" => ArtifactKind::Yaml,
        "toml" | "ini" | "env" => ArtifactKind::Config,
        "xml" => ArtifactKind::Xml,
        "csv" | "tsv" => ArtifactKind::Csv,
        "txt" => ArtifactKind::Text,
        "log" => ArtifactKind::Log,
        "diff" | "patch" => ArtifactKind::Diff,
        "mmd" | "mermaid" => ArtifactKind::Mermaid,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "svg" | "ico" => ArtifactKind::Image,
        "mp4" | "webm" => ArtifactKind::Video,
        "mp3" | "wav" | "ogg" | "m4a" => ArtifactKind::Audio,
        "pdf" => ArtifactKind::Pdf,
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "py" | "rs" | "go" | "kt" | "java" | "cs" | "sql"
        | "sh" | "ps1" | "bat" | "cmd" | "css" | "scss" | "c" | "cpp" | "h" | "rb" | "php"
        | "swift" => ArtifactKind::Code,
        _ => ArtifactKind::Other,
    }
}

/// Typ einer Datei oder eines Ordners im Ordner `.artefakte`.
pub fn kind_of_entry(path: &Path) -> ArtifactKind {
    if !path.is_dir() {
        return kind_of(path);
    }
    if path.join(INDEX_PAGE).is_file() {
        ArtifactKind::Site
    } else {
        ArtifactKind::Folder
    }
}

/// Html und Site zeigt der Rahmen direkt, die übrigen Typen nur mit einem Betrachter.
pub fn is_viewable(kind: ArtifactKind) -> bool {
    matches!(kind, ArtifactKind::Html | ArtifactKind::Site) || viewers::page(kind).is_some()
}

/// Der Name des Artefakts, wenn `used_path` darin liegt: eine Datei direkt in `dir` oder irgendetwas
/// in einem Ordner, der kein Zubehör ist (dann der Ordnername). Relative Pfade gelten ab dem
/// Workspace, dem Elternordner von `dir`.
pub fn artifact_file_of(dir: &Path, used_path: &str) -> Option<String> {
    let absolute = if Path::new(used_path).is_absolute() {
        used_path.to_owned()
    } else {
        dir.parent()?.join(used_path).to_string_lossy().into_owned()
    };
    let normalized_dir = normalize_path(&dir.to_string_lossy());
    let prefix = format!("{normalized_dir}{NORMALIZED_SEPARATOR}");
    let rest = normalize_path(&absolute).strip_prefix(&prefix)?.to_owned();
    // Der normalisierte Pfad ist klein geschrieben; der Name soll die Schreibweise des Agenten
    // tragen. Er steht im Original an derselben Stelle wie im normalisierten Pfad.
    let depth = normalized_dir.split(NORMALIZED_SEPARATOR).count();
    let original = normalize_separators(&absolute);
    let name = original.split(NORMALIZED_SEPARATOR).nth(depth)?.to_owned();
    match rest.split_once(NORMALIZED_SEPARATOR) {
        None if is_hidden(&name) => None,
        None => Some(name),
        Some(_) if name.starts_with('.') => None,
        Some(_) if is_accessory_dir(&name, &page_stems_in(dir)) => None,
        Some(_) => Some(name),
    }
}

/// Ein Name direkt im Ordner (kein Trenner, kein `..`), wie ihn die Liste führt.
pub fn is_plain_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.contains(['/', '\\']) && name != "." && name != ".."
}

/// Die Artefakte im Ordner, neueste zuerst. Fehlt er oder ist er nicht lesbar, ist die Liste leer.
pub fn list(dir: &Path, owners: &[ArtifactOwner]) -> Vec<Artifact> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let entries: Vec<fs::DirEntry> = read.flatten().collect();
    let stems = page_stems_of(&entries);
    let mut items: Vec<Artifact> = Vec::new();
    for entry in &entries {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let file = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let item = if file_type.is_file() && !is_hidden(&file) {
            file_item(&path, file, entry.metadata().ok())
        } else if file_type.is_dir() && !file.starts_with('.') && !is_accessory_dir(&file, &stems) {
            folder_item(&path, file)
        } else {
            continue;
        };
        let mut item = with_owners(item, &path, file_type.is_dir(), owners);
        item.state_modified_at = state::modified_at(dir, &item.file);
        items.push(item);
    }
    sort_newest_first(&mut items);
    items
}

/// Neueste Änderung zuerst, bei gleicher Zeit nach dem Namen.
pub(crate) fn sort_newest_first(items: &mut [Artifact]) {
    items.sort_by(|left: &Artifact, right: &Artifact| {
        right
            .modified_at
            .partial_cmp(&left.modified_at)
            .unwrap_or(Ordering::Equal)
            .then_with(|| left.file.cmp(&right.file))
    });
}

/// Die Datei `relative` im Ordner `dir`. Der Pfad kommt aus einer Seite oder der Oberfläche: `..`,
/// Wurzel und Laufwerk sind verboten, und das kanonische Ziel muss unter dem kanonischen Ordner
/// liegen — sonst führte ein Symlink im Ordner nach draußen.
pub fn resolve(dir: &Path, relative: &str) -> Result<PathBuf, CommandError> {
    let target = resolve_entry(dir, relative)?;
    // `.extern.json` nennt Pfade außerhalb des Vorhabens (Taiga 139): weder eine Seite noch ein Gast
    // über `remote_artifact` bekommt sie, auch nicht über einen Symlink im Ordner. Über `remote_file`
    // liest ein Gast sie wie jede Datei des Workspace (ADR 026 X3, Taiga 331).
    if target.is_dir() || extern_files::is_store(dir, &target) {
        return Err(CommandError::FileNotFound(relative.to_owned()));
    }
    Ok(target)
}

/// Wie `resolve`, lässt aber auch einen Ordner zu (Öffnen und Zeigen im Explorer).
pub fn resolve_entry(dir: &Path, relative: &str) -> Result<PathBuf, CommandError> {
    let has_escape = Path::new(relative)
        .components()
        .any(|component: Component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        });
    if relative.trim().is_empty() || has_escape {
        return Err(not_allowed(relative));
    }
    let joined = dir.join(relative);
    if !joined.exists() {
        return Err(CommandError::FileNotFound(relative.to_owned()));
    }
    let root = fs::canonicalize(dir)?;
    let target =
        fs::canonicalize(&joined).map_err(|_| CommandError::FileNotFound(relative.to_owned()))?;
    if !target.starts_with(&root) || target == root {
        return Err(not_allowed(relative));
    }
    Ok(target)
}

/// Was „Mit Standardprogramm öffnen“ für den Eintrag `relative` ansteuert: eine Website über ihre
/// `index.html`, einen Ordner, sonst die Datei; kanonisch, denn der Name eines Symlinks sagt nichts
/// darüber, was am Ende startet.
fn open_entry(dir: &Path, relative: &str) -> Result<PathBuf, CommandError> {
    let entry = resolve_entry(dir, relative)?;
    let index_page = format!("{relative}/{INDEX_PAGE}");
    if entry.is_dir() && dir.join(&index_page).is_file() {
        resolve(dir, &index_page)
    } else {
        Ok(entry)
    }
}

/// Was „Mit Standardprogramm öffnen“ für den Eintrag `relative` startet. Grenze und Sperre
/// (`is_program_locked`) gelten für das kanonische Ziel.
pub fn open_target(dir: &Path, relative: &str) -> Result<PathBuf, CommandError> {
    let target = open_entry(dir, relative)?;
    if is_program_locked(&target) {
        return Err(CommandError::FileNotAllowed(format!(
            "{relative} könnte ein Programm starten und wird nicht geöffnet; „Im Explorer zeigen“ findet es"
        )));
    }
    Ok(target)
}

/// Ob das Standardprogramm `target` (kanonisch) nicht öffnen darf, weil es etwas starten könnte
/// (ADR 091): Ein Ordner öffnet im Explorer, nur ein Programm-Bündel von macOS (`.app`) startete
/// etwas; eine Datei ist gesperrt, wenn ihre Endung fehlt oder nicht auf der Positivliste steht.
pub fn is_program_locked(target: &Path) -> bool {
    let extension = target.extension().map_or_else(String::new, |extension| {
        extension.to_string_lossy().to_ascii_lowercase()
    });
    if target.is_dir() {
        extension == "app"
    } else {
        !OPENABLE_EXTENSIONS.contains(&extension.as_str())
    }
}

/// Ob „Mit Standardprogramm öffnen“ für den Eintrag `path` gesperrt ist; ein Symlink zählt mit
/// seinem Ziel, eine Website mit ihrer `index.html`.
fn is_entry_locked(path: &Path) -> bool {
    let index = path.join(INDEX_PAGE);
    let at = if path.is_dir() && index.is_file() {
        index.as_path()
    } else {
        path
    };
    is_program_locked(&fs::canonicalize(at).unwrap_or_else(|_| at.to_path_buf()))
}

fn not_allowed(relative: &str) -> CommandError {
    CommandError::FileNotAllowed(format!("Nicht im Ordner {DIR_NAME}: {relative}"))
}

/// Versteckt sind Namen mit `.` vorn — außer `.env*`, das ist eine Konfiguration zum Ansehen.
fn is_hidden(name: &str) -> bool {
    name.starts_with('.') && !is_env_name(&name.to_ascii_lowercase())
}

fn is_env_name(lower_name: &str) -> bool {
    lower_name.starts_with(".env")
}

/// Wie `normalize_path`, aber in der Schreibweise des Originals.
fn normalize_separators(path: &str) -> String {
    let without_prefix = path.strip_prefix(r"\\?\").unwrap_or(path);
    if cfg!(windows) {
        without_prefix.replace('/', "\\")
    } else {
        without_prefix.to_owned()
    }
}

/// Die Namen der HTML-Dateien direkt im Ordner ohne Endung, klein geschrieben. Aus den
/// Verzeichniseinträgen, ohne eine Datei zu öffnen.
fn page_stems_of(entries: &[fs::DirEntry]) -> Vec<String> {
    entries.iter().filter_map(page_stem).collect()
}

/// Der Name einer HTML-Datei ohne Endung, klein geschrieben; `None` für jeden anderen Eintrag.
fn page_stem(entry: &fs::DirEntry) -> Option<String> {
    let is_page = entry
        .file_type()
        .is_ok_and(|file_type: fs::FileType| file_type.is_file())
        && kind_of(&entry.path()) == ArtifactKind::Html;
    if !is_page {
        return None;
    }
    entry
        .path()
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_lowercase())
}

/// Die Namen der HTML-Dateien direkt in `dir`, wie sie im Ordner stehen.
pub fn page_names_in(dir: &Path) -> Vec<String> {
    fs::read_dir(dir).map_or_else(
        |_| Vec::new(),
        |read| {
            read.flatten()
                .filter(|entry: &fs::DirEntry| page_stem(entry).is_some())
                .map(|entry: fs::DirEntry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        },
    )
}

fn page_stems_in(dir: &Path) -> Vec<String> {
    fs::read_dir(dir).map_or_else(
        |_| Vec::new(),
        |read| page_stems_of(&read.flatten().collect::<Vec<fs::DirEntry>>()),
    )
}

/// Zubehör ist ein Ordner, der nur einer Seite dient: Name mit `_` vorn oder so benannt wie eine
/// HTML-Datei daneben ohne Endung. Der Inhalt der Seiten zählt nicht: Ein Link oder ein Beispiel
/// im Text macht einen Ordner nicht zum Zubehör.
fn is_accessory_dir(name: &str, page_stems: &[String]) -> bool {
    name.starts_with('_') || page_stems.contains(&name.to_lowercase())
}

fn file_item(path: &Path, file: String, metadata: Option<fs::Metadata>) -> Artifact {
    let kind = kind_of(path);
    let title = match kind {
        ArtifactKind::Html => html_title(path),
        ArtifactKind::Markdown => markdown_title(path),
        _ => None,
    }
    .unwrap_or_else(|| file_stem(&file));
    Artifact {
        title,
        kind,
        size: metadata
            .as_ref()
            .map_or(0.0, |metadata: &fs::Metadata| metadata.len() as f64),
        entries: None,
        viewable: is_viewable(kind),
        executable: is_entry_locked(path),
        modified_at: metadata.as_ref().map_or(0.0, modified_ms),
        file,
        session_id: None,
        session_number: None,
        session_name: None,
        last_session_number: None,
        last_session_name: None,
        state_modified_at: None,
        external_dir: None,
        external_path: None,
    }
}

fn folder_item(path: &Path, file: String) -> Artifact {
    let index = path.join(INDEX_PAGE);
    let kind = kind_of_entry(path);
    let stats = folder_stats(path);
    let title = if kind == ArtifactKind::Site {
        html_title(&index)
    } else {
        None
    }
    .unwrap_or_else(|| file.clone());
    Artifact {
        title,
        kind,
        size: stats.size,
        entries: Some(stats.entries),
        viewable: is_viewable(kind),
        executable: is_entry_locked(path),
        modified_at: stats.modified_at,
        file,
        session_id: None,
        session_number: None,
        session_name: None,
        last_session_number: None,
        last_session_name: None,
        state_modified_at: None,
        external_dir: None,
        external_path: None,
    }
}

struct FolderStats {
    size: f64,
    entries: u32,
    modified_at: f64,
}

/// Größe, Dateien und neueste Änderung bis zwei Ebenen tief, höchstens `MAX_FOLDER_ENTRIES`
/// Einträge — ein `node_modules` im Ordner soll die Liste nicht aufhalten.
fn folder_stats(path: &Path) -> FolderStats {
    let mut stats = FolderStats {
        size: 0.0,
        entries: 0,
        modified_at: fs::metadata(path).map_or(0.0, |metadata| modified_ms(&metadata)),
    };
    let mut seen: u32 = 0;
    let mut pending: Vec<(PathBuf, u8)> = vec![(path.to_path_buf(), 1)];
    while let Some((folder, level)) = pending.pop() {
        let Ok(read) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in read.flatten() {
            if seen >= MAX_FOLDER_ENTRIES {
                return stats;
            }
            seen += 1;
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() && level < 2 {
                pending.push((entry.path(), level + 1));
            } else if file_type.is_file() {
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                stats.entries += 1;
                stats.size += metadata.len() as f64;
                stats.modified_at = stats.modified_at.max(modified_ms(&metadata));
            }
        }
    }
    stats
}

fn modified_ms(metadata: &fs::Metadata) -> f64 {
    metadata.modified().map_or(0.0, |modified: SystemTime| {
        modified
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |elapsed| elapsed.as_secs_f64() * 1000.0)
    })
}

/// Was eine Session an einem Artefakt geschrieben hat: letzte und erste Uhrzeit.
struct Touch<'a> {
    owner: &'a ArtifactOwner,
    last: f64,
    first: Option<f64>,
}

/// Setzt anlegende und zuletzt schreibende Session. Anlegend ist die mit der kleinsten ersten
/// Uhrzeit (Einträge vor Migration 17 tragen dort ihre damals letzte); hat keine eine, gilt die
/// zuletzt schreibende. Bei Ordnern zählt jede Datei darin.
fn with_owners(
    mut item: Artifact,
    path: &Path,
    is_dir: bool,
    owners: &[ArtifactOwner],
) -> Artifact {
    let touches = touches_of(&normalize_path(&path.to_string_lossy()), is_dir, owners);
    let latest = touches.iter().max_by(|left: &&Touch, right: &&Touch| {
        left.last
            .partial_cmp(&right.last)
            .unwrap_or(Ordering::Equal)
    });
    let creator = touches
        .iter()
        .filter_map(|touch: &Touch| touch.first.map(|first: f64| (touch, first)))
        .min_by(|left: &(&Touch, f64), right: &(&Touch, f64)| {
            left.1.partial_cmp(&right.1).unwrap_or(Ordering::Equal)
        })
        .map(|(touch, _): (&Touch, f64)| touch)
        .or(latest);
    if let Some(creator) = creator {
        item.session_id = Some(creator.owner.session_id.clone());
        item.session_number = Some(creator.owner.number);
        item.session_name = Some(creator.owner.name.clone());
    }
    if let (Some(creator), Some(latest)) = (creator, latest)
        && latest.owner.session_id != creator.owner.session_id
    {
        item.last_session_number = Some(latest.owner.number);
        item.last_session_name = Some(latest.owner.name.clone());
    }
    item
}

fn touches_of<'a>(key: &str, is_dir: bool, owners: &'a [ArtifactOwner]) -> Vec<Touch<'a>> {
    let inside = format!("{key}{NORMALIZED_SEPARATOR}");
    owners
        .iter()
        .filter_map(|owner: &ArtifactOwner| {
            if !is_dir {
                return owner
                    .touched
                    .get(key)
                    .map(|&(last, first): &(f64, Option<f64>)| Touch { owner, last, first });
            }
            let mut found: Option<Touch> = None;
            for (path, &(last, first)) in &owner.touched {
                if !path.starts_with(&inside) {
                    continue;
                }
                let touch = found.get_or_insert(Touch { owner, last, first });
                touch.last = touch.last.max(last);
                touch.first = match (touch.first, first) {
                    (Some(known), Some(new)) => Some(known.min(new)),
                    (known, new) => known.or(new),
                };
            }
            found
        })
        .collect()
}

fn file_stem(file: &str) -> String {
    Path::new(file).file_stem().map_or_else(
        || file.to_owned(),
        |stem| stem.to_string_lossy().into_owned(),
    )
}

fn read_start(path: &Path) -> Option<String> {
    let mut bytes: Vec<u8> = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_TITLE_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn collapse_title(title: &str) -> Option<String> {
    let collapsed: String = title
        .split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ")
        .chars()
        .take(MAX_TITLE_CHARS)
        .collect();
    if collapsed.is_empty() {
        return None;
    }
    Some(collapsed)
}

/// Der Text von `<title>` aus den ersten 64 KiB. Gesucht wird in einer Kopie in Kleinbuchstaben;
/// `to_ascii_lowercase` lässt die Byte-Positionen unverändert, also passen sie aufs Original.
fn html_title(path: &Path) -> Option<String> {
    let text = read_start(path)?;
    let lower = text.to_ascii_lowercase();
    let tag_start = lower.find("<title")?;
    let content_start = tag_start + lower[tag_start..].find('>')? + 1;
    let content_end = content_start + lower[content_start..].find("</title")?;
    let mut title = text[content_start..content_end].to_owned();
    for (entity, replacement) in HTML_ENTITIES {
        title = title.replace(entity, replacement);
    }
    collapse_title(&title)
}

/// Die erste Überschrift `# …` aus den ersten 64 KiB, wenn sie vor jedem anderen Text steht.
fn markdown_title(path: &Path) -> Option<String> {
    let text = read_start(path)?;
    let first = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .find(|line: &&str| !line.is_empty())?;
    collapse_title(first.strip_prefix("# ")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ein Wegwerf-Ordner unter dem Temp-Ordner; er wird beim Verlassen entfernt.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "verwalter-artifacts-{name}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |elapsed| elapsed.as_nanos())
            ));
            fs::create_dir_all(&dir).expect("create scratch dir");
            Self(dir)
        }

        fn write(&self, relative: &str, text: &str) {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
            fs::write(path, text).expect("write file");
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = list(&self.0, &[])
                .into_iter()
                .map(|item: Artifact| item.file)
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_folder_a_page_links_to_stays_an_artifact() {
        let scratch = Scratch::new("link");
        scratch.write("report.html", "<a href=\"daten/x.csv\">Daten</a>");
        scratch.write("daten/x.csv", "a,b\n");
        assert_eq!(scratch.names(), ["daten", "report.html"]);
    }

    #[test]
    fn a_folder_named_in_page_text_stays_an_artifact() {
        let scratch = Scratch::new("text");
        scratch.write("notes.html", "<pre>\"src/main.rs\"</pre>");
        scratch.write("src/main.rs", "fn main() {}\n");
        assert_eq!(scratch.names(), ["notes.html", "src"]);
    }

    #[test]
    fn a_folder_with_an_underscore_is_an_accessory() {
        let scratch = Scratch::new("underscore");
        scratch.write("page.html", "<img src=\"_bilder/a.png\">");
        scratch.write("_bilder/a.png", "x");
        assert_eq!(scratch.names(), ["page.html"]);
    }

    #[test]
    fn a_folder_named_like_a_page_is_an_accessory() {
        let scratch = Scratch::new("stem");
        scratch.write("bericht.html", "<p>x</p>");
        scratch.write("bericht/a.png", "x");
        scratch.write("Seite.HTML", "<p>x</p>");
        scratch.write("seite/a.png", "x");
        assert_eq!(scratch.names(), ["Seite.HTML", "bericht.html"]);
    }

    #[test]
    fn a_folder_named_like_a_page_in_other_case_is_an_accessory() {
        let scratch = Scratch::new("folder-case");
        scratch.write("anhang.html", "<p>x</p>");
        scratch.write("Anhang/a.png", "x");
        assert_eq!(scratch.names(), ["anhang.html"]);
    }

    #[test]
    fn artifact_file_of_names_the_folder_for_a_file_in_it_and_nothing_for_an_accessory() {
        let scratch = Scratch::new("file-of");
        scratch.write("report.html", "<a href=\"daten/x.csv\">Daten</a>");
        scratch.write("daten/x.csv", "a,b\n");
        scratch.write("_bilder/a.png", "x");
        let dir = &scratch.0;
        let of = |relative: &str| artifact_file_of(dir, &dir.join(relative).to_string_lossy());
        assert_eq!(of("daten/x.csv"), Some("daten".to_owned()));
        assert_eq!(of("_bilder/a.png"), None);
    }

    #[test]
    fn the_state_folder_is_not_listed_but_the_time_of_a_state_is() {
        let scratch = Scratch::new("state-list");
        scratch.write("plan.html", "<p>x</p>");
        scratch.write("seite/index.html", "<p>y</p>");
        scratch.write("ohne.html", "<p>z</p>");
        state::save(&scratch.0, "plan.html", "{}").expect("save");
        state::save(&scratch.0, "seite", "{}").expect("save");
        assert_eq!(scratch.names(), ["ohne.html", "plan.html", "seite"]);
        let items = list(&scratch.0, &[]);
        let time_of = |file: &str| {
            items
                .iter()
                .find(|item: &&Artifact| item.file == file)
                .and_then(|item: &Artifact| item.state_modified_at)
        };
        assert!(time_of("plan.html").is_some());
        assert!(time_of("seite").is_some());
        assert_eq!(time_of("ohne.html"), None);
    }

    #[test]
    fn the_program_lock_covers_scripts_archives_and_files_without_an_extension() {
        for name in [
            "a.sh", "a.exe", "a.ps1", "a.bat", "a.cmd", "a.lnk", "a.js", "a.py", "a.zip", "ohne",
            "A.SH",
        ] {
            assert!(is_program_locked(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn the_program_lock_lets_documents_and_media_through() {
        for name in [
            "a.pdf", "a.mp4", "a.webm", "a.png", "a.md", "a.html", "A.PDF",
        ] {
            assert!(!is_program_locked(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn the_program_lock_covers_an_app_bundle_but_not_a_plain_folder() {
        let scratch = Scratch::new("lock-folder");
        let app = scratch.0.join("tool.app");
        let plain = scratch.0.join("daten");
        fs::create_dir_all(&app).expect("app");
        fs::create_dir_all(&plain).expect("daten");
        assert!(is_program_locked(&app));
        assert!(!is_program_locked(&plain));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_named_pdf_to_a_script_is_locked_at_its_target() {
        let scratch = Scratch::new("lock-symlink");
        scratch.write("y.sh", "#!/bin/sh\n");
        std::os::unix::fs::symlink(scratch.0.join("y.sh"), scratch.0.join("x.pdf"))
            .expect("Symlink");
        assert!(matches!(
            open_target(&scratch.0, "x.pdf"),
            Err(CommandError::FileNotAllowed(text)) if text.contains("könnte ein Programm starten")
        ));
        assert!(is_entry_locked(&scratch.0.join("x.pdf")));
    }

    #[test]
    fn the_list_marks_each_artifact_whose_default_program_is_locked() {
        let scratch = Scratch::new("lock-list");
        scratch.write("probe.sh", "#!/bin/sh\n");
        scratch.write("probe.zip", "PK");
        scratch.write("bericht.pdf", "%PDF");
        scratch.write("seite/index.html", "<p>x</p>");
        scratch.write("seite/skript.sh", "x");
        fs::create_dir_all(scratch.0.join("tool.app")).expect("app");
        fs::create_dir_all(scratch.0.join("daten")).expect("daten");
        let locked: Vec<(String, bool)> = list(&scratch.0, &[])
            .into_iter()
            .map(|item: Artifact| (item.file, item.executable))
            .collect();
        let is_locked = |name: &str| {
            locked
                .iter()
                .find(|(file, _)| file == name)
                .map(|(_, executable)| *executable)
        };
        assert_eq!(is_locked("probe.sh"), Some(true));
        assert_eq!(is_locked("probe.zip"), Some(true));
        assert_eq!(is_locked("bericht.pdf"), Some(false));
        assert_eq!(
            is_locked("seite"),
            Some(false),
            "eine Website öffnet über ihre index.html"
        );
        assert_eq!(is_locked("tool.app"), Some(true));
        assert_eq!(is_locked("daten"), Some(false));
    }

    #[test]
    fn open_target_keeps_its_sentence_for_a_locked_file() {
        let scratch = Scratch::new("lock-sentence");
        scratch.write("probe.sh", "#!/bin/sh\n");
        scratch.write("bericht.pdf", "%PDF");
        assert!(matches!(
            open_target(&scratch.0, "probe.sh"),
            Err(CommandError::FileNotAllowed(text))
                if text == "probe.sh könnte ein Programm starten und wird nicht geöffnet; „Im Explorer zeigen“ findet es"
        ));
        assert!(open_target(&scratch.0, "bericht.pdf").is_ok());
    }
}
