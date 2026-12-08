//! Was zu einer Session gehört: eigene Commits, geschriebene Dateien (ADR 014).
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::changes::history::CommitInfo;

const VERBATIM_PREFIX: &str = "\\\\?\\";
const MS_PER_SECOND: f64 = 1000.0;

/// Was einer Reichweite gehört.
#[derive(Debug, Clone, Default)]
pub struct Ownership {
    /// Eigene Commit-IDs der Reichweite.
    pub commits: HashSet<String>,
    /// Geschriebene Dateien als normalisierter absoluter Pfad → letzte Uhrzeit in ms.
    pub touched: HashMap<String, f64>,
    /// Wie `SessionChanges.untracked_before`.
    pub untracked_before: Option<f64>,
    /// Zugewiesene Ordner der Reichweite (ADR 094), normalisiert und ohne Trenner am Ende. Alles darin zählt
    /// als eigen: Commits an Dateien darin, jede Änderung im Arbeitsverzeichnis.
    pub folders: Vec<String>,
}

impl Ownership {
    /// Ob der absolute Pfad (nicht normalisiert) gleich oder unter einem zugewiesenen Ordner liegt.
    pub fn in_folder(&self, absolute: &str) -> bool {
        if self.folders.is_empty() {
            return false;
        }
        let key = normalize_path(absolute);
        self.folders
            .iter()
            .any(|folder: &String| is_within(&key, folder))
    }
}

/// `key` ist gleich `folder` oder liegt darunter; beide normalisiert.
pub fn is_within(key: &str, folder: &str) -> bool {
    key.strip_prefix(folder).is_some_and(|rest: &str| {
        rest.is_empty()
            || rest.starts_with(NORMALIZED_SEPARATOR)
            || folder.ends_with(NORMALIZED_SEPARATOR)
    })
}

/// Eine Datei mit eigenen Commits.
#[derive(Debug, Clone)]
pub struct OwnFile {
    /// Erster Elternteil des ersten eigenen Commits an der Datei.
    pub from: String,
    /// Letzter eigener Commit an der Datei.
    pub to: String,
    /// Ein fremder Commit ändert die Datei zwischen `from` und `to`.
    pub foreign_between: bool,
    /// Ein fremder Commit ändert die Datei nach dem ersten eigenen.
    pub foreign_after: bool,
}

/// `OwnFile` mit den Positionen in der Commit-Liste, die nur die Rechnung braucht.
struct Tracked {
    file: OwnFile,
    first_index: usize,
    last_index: usize,
}

/// Trenner in einem Ergebnis von `normalize_path`; wer darin Ordner abgrenzt, nimmt diesen.
pub const NORMALIZED_SEPARATOR: char = if cfg!(windows) { '\\' } else { '/' };

/// Vergleichsschlüssel eines absoluten Pfads, damit die App vergleichen kann, was der Agent schrieb,
/// mit dem, was Git meldet. Windows-Pfade unterscheiden keine Groß-/Kleinschreibung und kennen beide
/// Trenner; unter Linux und macOS ist `Readme.md` nicht `README.md` und `\` ein Zeichen im Namen.
#[cfg(windows)]
pub fn normalize_path(path: &str) -> String {
    let without_prefix = path.strip_prefix(VERBATIM_PREFIX).unwrap_or(path);
    without_prefix
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

/// Vergleichsschlüssel eines absoluten Pfads; siehe die Windows-Fassung.
#[cfg(not(windows))]
pub fn normalize_path(path: &str) -> String {
    let without_prefix = path.strip_prefix(VERBATIM_PREFIX).unwrap_or(path);
    let trimmed = without_prefix.trim_end_matches('/');
    // Die Wurzel selbst bleibt `/`, sonst wäre sie der leere Schlüssel.
    if trimmed.is_empty() && !without_prefix.is_empty() {
        return "/".to_owned();
    }
    trimmed.to_owned()
}

/// Je Datei aus eigenen Commits: vom ersten bis zum letzten eigenen Commit, mit fremden Anteilen.
/// `commits` in der Reihenfolge von `history::read` (älteste zuerst). Ein Commit an einer Datei, für die
/// `in_folder` (Pfad relativ zum Repository mit `/`) gilt, ist für diese Datei eigen, gleich von wem er ist
/// (ADR 094).
pub fn own_files(
    commits: &[CommitInfo],
    own: &HashSet<String>,
    in_folder: &dyn Fn(&str) -> bool,
) -> BTreeMap<String, OwnFile> {
    let mut tracked: BTreeMap<String, Tracked> = BTreeMap::new();
    for (index, commit) in commits.iter().enumerate() {
        let Some(parent) = &commit.first_parent else {
            continue;
        };
        for path in &commit.files {
            if !own.contains(&commit.id) && !in_folder(path) {
                continue;
            }
            let entry = tracked.entry(path.clone()).or_insert_with(|| Tracked {
                file: OwnFile {
                    from: parent.clone(),
                    to: commit.id.clone(),
                    foreign_between: false,
                    foreign_after: false,
                },
                first_index: index,
                last_index: index,
            });
            entry.file.to.clone_from(&commit.id);
            entry.last_index = index;
        }
    }
    for (index, commit) in commits.iter().enumerate() {
        for path in &commit.files {
            if own.contains(&commit.id) || in_folder(path) {
                continue;
            }
            let Some(entry) = tracked.get_mut(path) else {
                continue;
            };
            entry.file.foreign_between |= entry.first_index < index && index < entry.last_index;
            entry.file.foreign_after |= index > entry.first_index;
        }
    }
    tracked
        .into_iter()
        .map(|(path, entry): (String, Tracked)| (path, entry.file))
        .collect()
}

/// Die Commits, die eigen sind oder eine Datei ändern, für die `in_folder` gilt.
pub fn own_commit_count(
    commits: &[CommitInfo],
    own: &HashSet<String>,
    in_folder: &dyn Fn(&str) -> bool,
) -> u32 {
    let count = commits
        .iter()
        .filter(|commit: &&CommitInfo| {
            own.contains(&commit.id) || commit.files.iter().any(|file: &String| in_folder(file))
        })
        .count();
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// Nach dem letzten Schreiben committet: neuer Schmutz stammt nicht mehr von der Reichweite.
/// Dieselbe Sekunde zählt als committet. `path` relativ zum Repository mit `/`.
pub fn is_open(touched_at: f64, path: &str, commits: &[CommitInfo], own: &HashSet<String>) -> bool {
    let touched_second = (touched_at / MS_PER_SECOND).floor() as i64;
    !commits.iter().any(|commit: &CommitInfo| {
        commit.time >= touched_second
            && own.contains(&commit.id)
            && commit.files.iter().any(|file: &String| file == path)
    })
}
