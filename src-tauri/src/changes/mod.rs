//! Was in den Repositories einer Session und in ihren Ticket-Worktrees gegenüber der Basis geändert
//! ist, soweit es der Session oder dem Vorhaben gehört (ADR 014) — in drei Blickwinkeln, gelesen
//! nur mit Plumbing-Befehlen, die im Worktree keine Sperre nehmen (ADR 006).
pub mod attribution;
#[cfg(test)]
mod folder_tests;
pub mod history;
pub mod model;
pub mod parse;
pub mod scan;
pub mod sources;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::{self, ScopedJoinHandle};

use crate::changes::attribution::{OwnFile, Ownership};
use crate::changes::history::CommitInfo;
use crate::changes::model::{
    ChangeKind, ChangeScope, DiffLine, DiffLineKind, FileChange, FileDiff, FileLines, LineStat,
    RepositoryChanges, SessionChanges,
};
use crate::changes::sources::Source;
use crate::error::CommandError;
use crate::filesystem::{canonical_path, native_path};
use crate::git;
use crate::worktrees::{
    self, DiscoveredWorktree, RepositoryCheckout, SessionRepository, TicketRoot, TicketWorktree,
};

/// Größere untracked Dateien gelten als binär: ihre Zeilen zu zählen hieße, sie ganz zu lesen.
pub(crate) const MAX_UNTRACKED_BYTES: u64 = 8 * 1024 * 1024;
/// So viele Bytes prüft auch Git auf ein NUL-Byte, bevor es eine Datei binär nennt.
pub(crate) const BINARY_PROBE_BYTES: usize = 8000;
const WORKTREE_MISSING: &str =
    "Worktree fehlt — die nächste Nachricht an den Agenten legt ihn neu an.";
const THREAD_FAILED: &str = "interner Fehler beim Lesen der Changes";
const HEAD: &str = "HEAD";
const NO_OWN_COMMITS: &str = "Die Datei hat keine eigenen Commits in dieser Ansicht";
const NO_TEXT: &str = "Kein Text: Binärdatei, größer als 8 MB oder nicht mehr vorhanden.";
const SHORT_COMMIT_CHARS: usize = 7;
const MS_PER_SECOND: f64 = 1000.0;
/// Basis eines Ticket-Worktrees, wenn sie sich nicht bestimmen ließ; der Eintrag trägt dann den Fehler.
const UNKNOWN_BASE: &str = "unbekannt";

/// Alles, was die Changes einer Reichweite brauchen; gebaut von `SessionRegistry::changes_input`.
pub struct ChangesInput {
    pub workspace: PathBuf,
    pub repositories: Vec<SessionRepository>,
    /// Woran die Ticket-Worktrees zu erkennen sind; aus `SessionState.ticket_roots`.
    pub ticket_roots: Vec<TicketRoot>,
    /// Die Ticket-Worktrees der Reichweite als `(Position, Ordner)`, aus `scope_ticket_folders`.
    pub ticket_folders: Vec<(u32, String)>,
    /// Die Arbeitsbäume, die die geschriebenen Dateien verraten — gleich welcher Name, welche Lage.
    pub discovered: Vec<DiscoveredWorktree>,
    /// Beginn der Reichweite in ms; Basis der inneren Repositories.
    pub since_ms: f64,
    /// Der Branch, von dem ein Ticket-Worktree abgezweigt wurde (`worktrees.base`), je Ordner des Worktrees
    /// (roh; die Zuordnung macht `worktrees::same_dir`). Ohne Eintrag gilt der ausgecheckte Branch des Haupt-Checkouts (O1).
    pub worktree_bases: Vec<(String, String)>,
    pub own: Ownership,
}

/// Liest alle Einträge der Reichweite (`sources::sources`) nebeneinander, je einen in einem eigenen
/// Thread. Scheitert einer, trägt nur sein Eintrag den Fehler. Ordner ohne Git haben keinen Eintrag,
/// nur ihr Name steht in `plain_folders` (ADR 018). Innere Repositories, die nichts zeigen, entfallen.
pub fn load(input: &ChangesInput) -> SessionChanges {
    let own = &input.own;
    let plain_folders: Vec<String> = input
        .repositories
        .iter()
        .filter(|repository: &&SessionRepository| is_plain_folder(repository))
        .map(|repository: &SessionRepository| repository.name.clone())
        .collect();
    let sources = sources::sources(input);
    let repositories = thread::scope(|scope| {
        let handles: Vec<(&Source, ScopedJoinHandle<'_, RepositoryChanges>)> = sources
            .iter()
            .map(|source: &Source| (source, scope.spawn(move || read_source(source, own))))
            .collect();
        handles
            .into_iter()
            .filter_map(|(source, handle)| {
                // Ein panischer Thread trifft nur seinen Eintrag, nicht die ganze Ansicht.
                let changes = handle.join().unwrap_or_else(|_| {
                    failed(
                        source,
                        branch_label(&source.repository),
                        source.repository.base_ref.clone(),
                        THREAD_FAILED.to_owned(),
                    )
                });
                let shows_nothing = changes.files.is_empty()
                    && changes.commit_count == 0
                    && !has_touched_under(&source.dir, own);
                (!(source.optional && shows_nothing)).then_some(changes)
            })
            .collect()
    });
    SessionChanges {
        repositories,
        plain_folders,
        untracked_before: own.untracked_before,
    }
}

fn is_plain_folder(repository: &SessionRepository) -> bool {
    matches!(repository.checkout, RepositoryCheckout::Folder)
}

/// Geschriebene Dateien der Reichweite unter `dir`; ein zugewiesener Ordner, der `dir` enthält oder darin
/// liegt, zählt wie eine geschriebene Datei (ADR 094). Die Ordner sind kanonisch, `dir` wird es dafür.
pub(crate) fn has_touched_under(dir: &Path, own: &Ownership) -> bool {
    let key = attribution::normalize_path(&dir.to_string_lossy());
    let prefix = format!("{key}{}", attribution::NORMALIZED_SEPARATOR);
    if own
        .touched
        .keys()
        .any(|path: &String| path.starts_with(&prefix))
    {
        return true;
    }
    if own.folders.is_empty() {
        return false;
    }
    let canonical = attribution::normalize_path(&canonical_path(dir).to_string_lossy());
    own.folders.iter().any(|folder: &String| {
        attribution::is_within(folder, &canonical) || attribution::is_within(&canonical, folder)
    })
}

/// Ob die Datei `path` (relativ zum Repository mit `/`) in einem zugewiesenen Ordner liegt. `anchor` ist der
/// kanonische Pfad des Eintrags (`canonical_path`), einmal je Eintrag berechnet, denn die Ordner sind kanonisch.
fn in_folder(anchor: &Path, own: &Ownership, path: &str) -> bool {
    own.in_folder(&anchor.join(native_path(path)).to_string_lossy())
}

fn read_source(source: &Source, own: &Ownership) -> RepositoryChanges {
    // Gemessen 2026-10-02: schon ein Git-Aufruf über die acht inneren Repositories von facepass kostet
    // zusammen gut 1 s; für unberührte daher nur die Commit-Liste, die volle Lesung (fünf Aufrufe je
    // Repository) nur für berührte. Kann Git nicht lesen, zählt das wie „keine eigenen Commits“.
    if source.optional && !has_touched_under(&source.dir, own) {
        let has_own_commits = git::commits_since(&source.dir, &source.repository.base_commit)
            .is_ok_and(|text: String| {
                scan::parse_rev_list(&text)
                    .iter()
                    .any(|entry: &scan::RevListEntry| own.commits.contains(&entry.id))
            });
        if !has_own_commits {
            return empty_entry(source, String::new(), source.repository.base_ref.clone());
        }
    }
    if let Some(error) = &source.error {
        return failed_source(source, error.clone());
    }
    match &source.ticket {
        Some(ticket) => load_ticket(source, ticket, own),
        None => load_repository(source, own),
    }
}

/// Der Commit, gegen den ein Eintrag gemessen wird: `base_commit` der Session, bei einem
/// Ticket-Worktree seine Abzweigung vom Standard-Branch.
pub(crate) fn source_base(source: &Source) -> Result<String, CommandError> {
    base_of(source).map(|(commit, _): (String, String)| commit)
}

/// Basis als `(Commit, Anzeigename)`. Nur lesen: ein fehlender Worktree wird gemeldet, nicht
/// angelegt — das bleibt bei `worktrees::ensure` vor dem Agent-Start.
fn base_of(source: &Source) -> Result<(String, String), CommandError> {
    if let Some(error) = &source.error {
        return Err(CommandError::Io(error.clone()));
    }
    let repository = &source.repository;
    if let Some(ticket) = &source.ticket {
        return worktrees::ticket_base_from(repository, ticket, source.base_branch.as_deref());
    }
    if !repository.repository_path.join(".git").exists() {
        return Err(CommandError::RepositoryMissing(
            repository.repository_path.display().to_string(),
        ));
    }
    if is_app_worktree_missing(repository, &source.dir) {
        return Err(CommandError::Io(WORKTREE_MISSING.to_owned()));
    }
    Ok((repository.base_commit.clone(), repository.base_ref.clone()))
}

/// Der Satz, den ein Eintrag zu einem Fehler zeigt: eigene Sätze ohne Präfix, Fehler von Git und
/// Co. mit.
pub(crate) fn entry_error(error: CommandError) -> String {
    match error {
        CommandError::Io(text) => text,
        other => other.to_string(),
    }
}

/// Uncommittetes im Ordner eines Eintrags, das nicht zu den eigenen Changes der Reichweite gehört.
pub(crate) fn foreign_uncommitted(
    dir: &Path,
    base: &str,
    own: &Ownership,
) -> Result<BTreeMap<String, LineStat>, CommandError> {
    let commits = history::read(dir, base)?;
    let mut dirty = dirty_stats(dir)?;
    let own_uncommitted = open_uncommitted(dir, &canonical_path(dir), &dirty, &commits, own);
    dirty.retain(|path: &String, _: &mut LineStat| !own_uncommitted.contains_key(path));
    Ok(dirty)
}

/// Die eigenen Commits der Reichweite seit `base`, neueste zuerst.
pub(crate) fn own_commits(
    dir: &Path,
    base: &str,
    own: &Ownership,
) -> Result<Vec<CommitInfo>, CommandError> {
    let mut commits: Vec<CommitInfo> = history::read(dir, base)?
        .into_iter()
        .filter(|commit: &CommitInfo| own.commits.contains(&commit.id))
        .collect();
    commits.reverse();
    Ok(commits)
}

fn load_repository(source: &Source, own: &Ownership) -> RepositoryChanges {
    let repository = &source.repository;
    let base = match source_base(source) {
        Ok(base) => base,
        Err(error) => return failed_source(source, entry_error(error)),
    };
    match read_changes(&source.dir, &base, own) {
        Ok((files, commit_count)) => RepositoryChanges {
            commit_count,
            files,
            ..empty_entry(
                source,
                branch_label(repository),
                repository.base_ref.clone(),
            )
        },
        Err(error) => failed_source(source, error.to_string()),
    }
}

/// Ein Ticket-Worktree gegen seine Abzweigung vom Standard-Branch, mit den Änderungen der
/// Reichweite auf dem Branch.
fn load_ticket(source: &Source, worktree: &TicketWorktree, own: &Ownership) -> RepositoryChanges {
    let branch = ticket_branch_label(worktree);
    let (base_commit, base_ref) = match base_of(source) {
        Ok(base) => base,
        Err(error) => {
            return failed(source, branch, UNKNOWN_BASE.to_owned(), error.to_string());
        }
    };
    match read_changes(&worktree.path, &base_commit, own) {
        Ok((files, commit_count)) => RepositoryChanges {
            commit_count,
            files,
            ..empty_entry(source, branch, base_ref)
        },
        Err(error) => failed(source, branch, base_ref, error.to_string()),
    }
}

fn ticket_branch_label(worktree: &TicketWorktree) -> String {
    match &worktree.branch {
        Some(branch) => branch.clone(),
        None => worktree.head.chars().take(SHORT_COMMIT_CHARS).collect(),
    }
}

/// Nur was der Reichweite gehört (ADR 014): eigene Commits je Datei von ihrem ersten bis zum
/// letzten, eigene geschriebene Dateien, solange sie seit dem letzten Schreiben nicht committet sind.
fn read_changes(
    worktree: &Path,
    base: &str,
    own: &Ownership,
) -> Result<(Vec<FileChange>, u32), CommandError> {
    let commits = history::read(worktree, base)?;
    let anchor = canonical_path(worktree);
    let is_folder_file = |path: &str| in_folder(&anchor, own, path);
    let own_files = attribution::own_files(&commits, &own.commits, &is_folder_file);
    let dirty = dirty_stats(worktree)?;
    let uncommitted = open_uncommitted(worktree, &anchor, &dirty, &commits, own);
    let committed = committed_stats(worktree, &own_files)?;
    let all = all_stats(worktree, &own_files, &dirty, &uncommitted)?;
    let commit_count = attribution::own_commit_count(&commits, &own.commits, &is_folder_file);
    let commit_times: HashMap<&str, i64> = commits
        .iter()
        .map(|commit: &CommitInfo| (commit.id.as_str(), commit.time))
        .collect();

    let mut files: BTreeMap<String, FileChange> = BTreeMap::new();
    for path in all.keys().chain(committed.keys()).chain(uncommitted.keys()) {
        if files.contains_key(path) {
            continue;
        }
        let last_commit = own_files.get(path).map(|file: &OwnFile| file.to.clone());
        let changed_at = changed_at(
            worktree,
            &anchor,
            path,
            last_commit.as_deref(),
            &commit_times,
            own,
        );
        files.insert(
            path.clone(),
            FileChange {
                path: path.clone(),
                all: all.get(path).cloned(),
                committed: committed.get(path).cloned(),
                uncommitted: uncommitted.get(path).cloned(),
                last_commit,
                changed_at,
            },
        );
    }
    Ok((files.into_values().collect(), commit_count))
}

/// Wann die Reichweite die Datei zuletzt geändert hat, in ms: das Spätere aus der Committer-Zeit des
/// letzten eigenen Commits und dem letzten Schreiben des Agenten; ohne beides 0.
fn changed_at(
    worktree: &Path,
    anchor: &Path,
    path: &str,
    last_commit: Option<&str>,
    commit_times: &HashMap<&str, i64>,
    own: &Ownership,
) -> f64 {
    let committed_at = last_commit
        .and_then(|commit: &str| commit_times.get(commit))
        .map_or(0.0, |seconds: &i64| *seconds as f64 * MS_PER_SECOND);
    let absolute = worktree.join(native_path(path));
    let written_at = own
        .touched
        .get(&attribution::normalize_path(&absolute.to_string_lossy()))
        .copied()
        .or_else(|| {
            // Eine Datei in einem zugewiesenen Ordner hat kein Schreiben des Agenten: es gilt ihre Änderungszeit.
            in_folder(anchor, own, path)
                .then(|| {
                    fs::metadata(&absolute)
                        .and_then(|metadata| metadata.modified())
                        .ok()
                })
                .flatten()
                .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|elapsed| elapsed.as_secs_f64() * MS_PER_SECOND)
        })
        .unwrap_or(0.0);
    committed_at.max(written_at)
}

/// Alles Uncommittete im Arbeitsordner, egal von wem: `HEAD` → Arbeitsverzeichnis und die untracked
/// Dateien.
fn dirty_stats(worktree: &Path) -> Result<BTreeMap<String, LineStat>, CommandError> {
    let mut dirty = parse::scope_stats(
        &git::diff_index_name_status(worktree, HEAD)?,
        &git::diff_index_numstat(worktree, HEAD)?,
    );
    for path in parse::paths(&git::untracked_files(worktree)?) {
        let stat = untracked_stat(&worktree.join(native_path(&path)));
        dirty.insert(path, stat);
    }
    Ok(dirty)
}

/// Der Teil von `dirty`, den die Reichweite geschrieben und seitdem nicht committet hat.
fn open_uncommitted(
    worktree: &Path,
    anchor: &Path,
    dirty: &BTreeMap<String, LineStat>,
    commits: &[CommitInfo],
    own: &Ownership,
) -> BTreeMap<String, LineStat> {
    dirty
        .iter()
        .filter(|(path, _): &(&String, &LineStat)| {
            let absolute = worktree.join(native_path(path));
            let key = attribution::normalize_path(&absolute.to_string_lossy());
            // Im zugewiesenen Ordner zählt jede Änderung, auch Untracked, ohne auf ein Schreiben zu sehen.
            in_folder(anchor, own, path)
                || own.touched.get(&key).is_some_and(|touched_at: &f64| {
                    attribution::is_open(*touched_at, path, commits, &own.commits)
                })
        })
        .map(|(path, stat): (&String, &LineStat)| (path.clone(), stat.clone()))
        .collect()
}

/// Je Datei mit eigenen Commits vom ersten bis zum letzten; Dateien mit gleichem `from → to` teilen
/// sich einen Git-Aufruf. Netto unveränderte Dateien entfallen.
fn committed_stats(
    worktree: &Path,
    own_files: &BTreeMap<String, OwnFile>,
) -> Result<BTreeMap<String, LineStat>, CommandError> {
    let mut groups: BTreeMap<(&str, &str), Vec<(&String, &OwnFile)>> = BTreeMap::new();
    for (path, file) in own_files {
        groups
            .entry((file.from.as_str(), file.to.as_str()))
            .or_default()
            .push((path, file));
    }
    let mut committed: BTreeMap<String, LineStat> = BTreeMap::new();
    for ((from, to), files) in groups {
        let stats = history::range_stats(worktree, from, to)?;
        for (path, file) in files {
            let Some(stat) = stats.get(path) else {
                continue;
            };
            let mut stat = stat.clone();
            stat.foreign = file.foreign_between;
            committed.insert(path.clone(), stat);
        }
    }
    Ok(committed)
}

/// Dateien mit eigenen Commits vom ersten Elternteil bis zum Arbeitsverzeichnis, dazu die offenen
/// eigenen Dateien ohne Commit. Dateien mit gleichem `from` teilen sich einen Git-Aufruf; ist keine
/// davon uncommittet, ist das Arbeitsverzeichnis für sie `HEAD`, und `from → HEAD` kommt aus dem
/// Zwischenspeicher — sonst liefe jeder Takt der Ansicht zwei Git-Aufrufe je Gruppe.
fn all_stats(
    worktree: &Path,
    own_files: &BTreeMap<String, OwnFile>,
    dirty: &BTreeMap<String, LineStat>,
    uncommitted: &BTreeMap<String, LineStat>,
) -> Result<BTreeMap<String, LineStat>, CommandError> {
    let mut groups: BTreeMap<&str, Vec<(&String, &OwnFile)>> = BTreeMap::new();
    for (path, file) in own_files {
        groups
            .entry(file.from.as_str())
            .or_default()
            .push((path, file));
    }
    let mut all: BTreeMap<String, LineStat> = BTreeMap::new();
    let mut head: Option<String> = None;
    for (from, files) in groups {
        let is_clean = files
            .iter()
            .all(|(path, _): &(&String, &OwnFile)| !dirty.contains_key(*path));
        let stats = if is_clean {
            let head = match &head {
                Some(head) => head,
                None => head.insert(git::head_commit(worktree)?),
            };
            history::range_stats(worktree, from, head)?
        } else {
            parse::scope_stats(
                &git::diff_index_name_status(worktree, from)?,
                &git::diff_index_numstat(worktree, from)?,
            )
        };
        for (path, file) in files {
            let Some(stat) = stats.get(path) else {
                continue;
            };
            let has_foreign_dirt = dirty.contains_key(path) && !uncommitted.contains_key(path);
            let mut stat = stat.clone();
            stat.foreign = file.foreign_after || has_foreign_dirt;
            all.insert(path.clone(), stat);
        }
    }
    for (path, stat) in uncommitted {
        if !own_files.contains_key(path) {
            all.insert(path.clone(), stat.clone());
        }
    }
    Ok(all)
}

/// Der Diff einer Datei im gewählten Blickwinkel, im Ordner des Eintrags (`sources::find`). Prüft
/// den Pfad, bevor er an Git oder ins Dateisystem geht; legt nichts an.
pub fn file_diff(
    source: &Source,
    path: &str,
    scope: ChangeScope,
    own: &Ownership,
) -> Result<FileDiff, CommandError> {
    validate_path(path)?;
    let (worktree, base) = checked_dir(source)?;
    let base = base.as_str();
    // Im Blickwinkel „Committet“ ist die neue Fassung die des letzten eigenen Commits, sonst die im
    // Arbeitsverzeichnis.
    let (raw, last_own_commit) = match scope {
        ChangeScope::Committed => {
            let Some(file) = own_file(&worktree, base, own, path)? else {
                return Err(CommandError::Internal(NO_OWN_COMMITS.to_owned()));
            };
            let raw = git::diff_tree_patch(&worktree, &file.from, &file.to, path)?;
            (raw, Some(file.to))
        }
        ChangeScope::All => match own_file(&worktree, base, own, path)? {
            Some(file) => (git::diff_index_patch(&worktree, &file.from, path)?, None),
            None => (git::diff_index_patch(&worktree, HEAD, path)?, None),
        },
        ChangeScope::Uncommitted => (git::diff_index_patch(&worktree, HEAD, path)?, None),
    };
    // Untracked Dateien kennt kein Diff-Befehl; ihr Inhalt ist der ganze Diff.
    if scope != ChangeScope::Committed
        && raw.trim().is_empty()
        && git::is_untracked(&worktree, path)?
    {
        return Ok(untracked_diff(&worktree.join(native_path(path))));
    }
    let mut diff = parse::unified(&raw);
    // Binäres hat keine Zeilen; ist die neue Fassung nicht lesbar, fehlt nur die Zahl, nicht der Diff.
    if !diff.binary {
        let content = new_text(&worktree, path, last_own_commit.as_deref());
        diff.new_line_count = content.as_deref().map(line_count);
    }
    Ok(diff)
}

/// Bereich für `file_lines`: 1-basiert, `to` nicht vor `from`. Der Befehl prüft ihn zuerst, damit
/// ein ungültiger Bereich weder Git noch das Dateisystem berührt.
pub fn check_line_range(from: u32, to: u32) -> Result<(), CommandError> {
    if from == 0 || to < from {
        return Err(CommandError::Internal(format!(
            "Ungültiger Zeilenbereich: {from}–{to}"
        )));
    }
    Ok(())
}

/// Die Zeilen `from..=to` der neuen Fassung einer Datei (die, die `file_diff` im selben Blickwinkel als
/// neue Seite zeigt). Prüft Bereich, Pfad und Eintrag, bevor Git oder das Dateisystem berührt werden.
pub fn file_lines(
    source: &Source,
    path: &str,
    scope: ChangeScope,
    own: &Ownership,
    from: u32,
    to: u32,
) -> Result<FileLines, CommandError> {
    check_line_range(from, to)?;
    validate_path(path)?;
    let (worktree, base) = checked_dir(source)?;
    let Some(content) = new_side(&worktree, &base, path, scope, own)? else {
        return Err(CommandError::Internal(NO_TEXT.to_owned()));
    };
    let first = usize::try_from(from - 1).unwrap_or(usize::MAX);
    let count = usize::try_from(to - from)
        .unwrap_or(usize::MAX)
        .saturating_add(1)
        .min(parse::MAX_DIFF_LINES);
    let lines: Vec<String> = text_lines(&content)
        .into_iter()
        .skip(first)
        .take(count)
        .map(str::to_owned)
        .collect();
    Ok(FileLines { lines })
}

/// Ordner des Eintrags und seine Basis; prüft, dass beides da ist, bevor etwas daraus gelesen wird.
fn checked_dir(source: &Source) -> Result<(PathBuf, String), CommandError> {
    if let Some(error) = &source.error {
        return Err(CommandError::Io(error.clone()));
    }
    let repository = &source.repository;
    if !repository.repository_path.join(".git").exists() {
        return Err(CommandError::RepositoryMissing(
            repository.repository_path.display().to_string(),
        ));
    }
    let worktree: PathBuf = source.dir.clone();
    let base: String = match &source.ticket {
        Some(ticket) => {
            worktrees::ticket_base_from(repository, ticket, source.base_branch.as_deref())?.0
        }
        None => {
            if is_app_worktree_missing(repository, &worktree) {
                return Err(CommandError::Io(WORKTREE_MISSING.to_owned()));
            }
            repository.base_commit.clone()
        }
    };
    Ok((worktree, base))
}

/// Die neue Fassung der Datei als Text: im Blickwinkel „Committet“ die des letzten eigenen Commits,
/// sonst die im Arbeitsverzeichnis. `None` heißt binär, über 8 MB, gelöscht oder nicht lesbar.
fn new_side(
    worktree: &Path,
    base: &str,
    path: &str,
    scope: ChangeScope,
    own: &Ownership,
) -> Result<Option<String>, CommandError> {
    if scope != ChangeScope::Committed {
        return Ok(new_text(worktree, path, None));
    }
    let Some(file) = own_file(worktree, base, own, path)? else {
        return Err(CommandError::Internal(NO_OWN_COMMITS.to_owned()));
    };
    Ok(new_text(worktree, path, Some(&file.to)))
}

/// Die Datei im Stand `commit`, ohne ihn die im Arbeitsverzeichnis; `None` heißt binär, über 8 MB,
/// gelöscht oder nicht lesbar.
fn new_text(worktree: &Path, path: &str, commit: Option<&str>) -> Option<String> {
    match commit {
        Some(commit) => git::show_file(worktree, commit, path, MAX_UNTRACKED_BYTES)
            .filter(|content: &String| !is_binary(content.as_bytes())),
        None => read_text(&worktree.join(native_path(path))),
    }
}

/// Erster und letzter eigener Commit an `path`; `None`, wenn die Reichweite ihn nicht committet hat.
fn own_file(
    worktree: &Path,
    base: &str,
    own: &Ownership,
    path: &str,
) -> Result<Option<OwnFile>, CommandError> {
    let commits = history::read(worktree, base)?;
    let anchor = canonical_path(worktree);
    let is_folder_file = |file: &str| in_folder(&anchor, own, file);
    Ok(attribution::own_files(&commits, &own.commits, &is_folder_file).remove(path))
}

/// Der Pfad kommt aus der Oberfläche und landet bei untracked Dateien im Dateisystem: nichts
/// zulassen, was aus dem Worktree hinausführt.
pub(crate) fn validate_path(path: &str) -> Result<(), CommandError> {
    let leaves_worktree = path.is_empty()
        || path.starts_with(['/', '\\'])
        || path.contains(':')
        || path.split(['/', '\\']).any(|part: &str| part == "..");
    if leaves_worktree {
        return Err(CommandError::Internal(format!("Ungültiger Pfad: {path}")));
    }
    Ok(())
}

/// Alle Zeilen einer neuen Datei als Hinzufügungen unter einem Abschnittskopf.
fn untracked_diff(path: &Path) -> FileDiff {
    let mut diff = FileDiff {
        lines: Vec::new(),
        binary: false,
        truncated: false,
        new_line_count: None,
    };
    let Some(content) = read_text(path) else {
        diff.binary = true;
        return diff;
    };
    let texts: Vec<&str> = text_lines(&content);
    diff.new_line_count = Some(u32::try_from(texts.len()).unwrap_or(u32::MAX));
    if texts.is_empty() {
        return diff;
    }
    let header = DiffLine {
        kind: DiffLineKind::Hunk,
        old_line: None,
        new_line: None,
        text: format!("@@ -0,0 +1,{} @@", texts.len()),
    };
    parse::push_line(&mut diff, header);
    for (index, text) in texts.into_iter().enumerate() {
        let line = DiffLine {
            kind: DiffLineKind::Added,
            old_line: None,
            new_line: Some(u32::try_from(index + 1).unwrap_or(u32::MAX)),
            text: text.to_owned(),
        };
        if !parse::push_line(&mut diff, line) {
            break;
        }
    }
    diff
}

/// Die Zeilen eines Textes ohne Zeilenende; ein abschließender Zeilenumbruch ist keine Zeile.
fn text_lines(content: &str) -> Vec<&str> {
    let mut texts: Vec<&str> = content
        .split('\n')
        .map(|line: &str| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    if content.ends_with('\n') || content.is_empty() {
        texts.pop();
    }
    texts
}

pub(crate) fn line_count(content: &str) -> u32 {
    u32::try_from(text_lines(content).len()).unwrap_or(u32::MAX)
}

/// Git hält eine Datei für binär, wenn in den ersten Bytes ein NUL steht.
pub(crate) fn is_binary(content: &[u8]) -> bool {
    content[..content.len().min(BINARY_PROBE_BYTES)].contains(&0)
}

/// Inhalt einer Datei im Arbeitsverzeichnis; `None` heißt binär, zu groß oder nicht lesbar.
fn read_text(path: &Path) -> Option<String> {
    let is_small = fs::metadata(path)
        .is_ok_and(|metadata: fs::Metadata| metadata.len() <= MAX_UNTRACKED_BYTES);
    if !is_small {
        return None;
    }
    // Die Datei kann zwischen Auflisten und Lesen verschwunden sein; der nächste Durchlauf korrigiert.
    let content = fs::read(path).ok()?;
    if is_binary(&content) {
        return None;
    }
    Some(String::from_utf8_lossy(&content).into_owned())
}

/// Zeilenzahl einer untracked Datei, die Git nicht zählt, weil es sie nicht kennt.
fn untracked_stat(path: &Path) -> LineStat {
    let Some(content) = read_text(path) else {
        return LineStat {
            kind: ChangeKind::Added,
            added: 0,
            deleted: 0,
            binary: true,
            foreign: false,
        };
    };
    let newlines = content.matches('\n').count();
    let has_open_last_line = !content.is_empty() && !content.ends_with('\n');
    let lines = newlines + usize::from(has_open_last_line);
    LineStat {
        kind: ChangeKind::Added,
        added: u32::try_from(lines).unwrap_or(u32::MAX),
        deleted: 0,
        binary: false,
        foreign: false,
    }
}

/// Nur ein App-Worktree kann fehlen, während sein Haupt-Checkout noch da ist.
fn is_app_worktree_missing(repository: &SessionRepository, worktree: &Path) -> bool {
    matches!(repository.checkout, RepositoryCheckout::AppWorktree { .. }) && !worktree.exists()
}

/// Der Branch, den die Changes über dem Repository nennen. Im Haupt-Checkout ist das, was gerade
/// ausgecheckt ist — nicht zwingend der Standard-Branch; bei losgelöstem HEAD die kurze Commit-ID.
fn branch_label(repository: &SessionRepository) -> String {
    if let RepositoryCheckout::AppWorktree { branch, .. } = &repository.checkout {
        return branch.clone();
    }
    let path = &repository.repository_path;
    if let Ok(Some(branch)) = git::head_branch(path) {
        return branch;
    }
    match git::head_commit(path) {
        Ok(commit) => commit.chars().take(SHORT_COMMIT_CHARS).collect(),
        Err(_) => HEAD.to_owned(),
    }
}

fn failed_source(source: &Source, error: String) -> RepositoryChanges {
    failed(
        source,
        branch_label(&source.repository),
        source.repository.base_ref.clone(),
        error,
    )
}

fn failed(source: &Source, branch: String, base_ref: String, error: String) -> RepositoryChanges {
    RepositoryChanges {
        error: Some(error),
        ..empty_entry(source, branch, base_ref)
    }
}

/// Ein Eintrag ohne Dateien und Commits, mit Schlüssel, Namen und Gruppe aus dem `Source`.
fn empty_entry(source: &Source, branch: String, base_ref: String) -> RepositoryChanges {
    RepositoryChanges {
        key: source.key.clone(),
        name: source.name.clone(),
        group: source.group.clone(),
        group_name: source.group_name.clone(),
        is_main: source.is_main,
        branch,
        base_ref,
        commit_count: 0,
        files: Vec::new(),
        error: None,
    }
}
