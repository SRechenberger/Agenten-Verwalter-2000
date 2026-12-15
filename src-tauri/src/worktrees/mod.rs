//! Arbeitsordner der Session-Repositories: Haupt-Checkouts, Freigaben für Ticket-Worktrees, die
//! App-Worktrees von Sessions vor ADR 010 und Ordner ohne Git.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use serde_json::Value;

use crate::changes::attribution::{NORMALIZED_SEPARATOR, normalize_path};
use crate::db::repositories::RepositoryRow;
use crate::error::CommandError;
use crate::filesystem::native_path;
use crate::git;
use model::WorktreeAccess;

pub mod cleanup;
pub mod managed;
pub mod model;
#[cfg(test)]
mod rights_tests;
pub mod space;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;
pub mod tools;
pub mod watch;

/// „1 Datei“, „2 Dateien“: `one` bei genau 1, sonst `many`.
pub fn counted(count: u32, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// Namensregel eines Ticket-Worktrees: Nachbarordner `<Ordner des Repositorys>-wt-<Name>`.
pub const TICKET_WORKTREE_INFIX: &str = "-wt-";

/// Ordner im Repository, in dem die Worktrees des Vorhabens liegen: `<Repository>/.worktrees/<Name>`.
pub const IN_REPOSITORY_DIR: &str = ".worktrees";

/// Beginn der Zeile in der `.git`-Datei eines verknüpften Arbeitsbaums.
const GITDIR_PREFIX: &str = "gitdir:";
/// Im `gitdir` eines verknüpften Arbeitsbaums zwischen Haupt-Repository und Arbeitsbaum-Name.
const LINKED_WORKTREE_MARKER: &str = "/.git/worktrees/";

/// Zeichen, hinter denen im Text ein Ordnername beginnen kann (außer Leerraum).
const NAME_BOUNDARIES: [char; 6] = ['\\', '/', '"', '\'', '=', ':'];
const HEAD: &str = "HEAD";

// Darüber wird der Speicher geleert statt einzeln verdrängt: ein Neuaufbau kostet nur Git-Aufrufe.
const MAX_CACHED_BASES: usize = 1_000;

/// Basis je inneres Repository und Beginn der Reichweite (`<Ordner>|<Sekunde>`). Hält die Basis
/// fest, solange die App läuft: ohne Commit vor dem Beginn wäre sie sonst der jeweils ausgecheckte
/// Stand und eigene Commits fielen aus den Changes, sobald sie da sind.
static INNER_BASES: OnceLock<Mutex<HashMap<String, (String, String)>>> = OnceLock::new();

/// Ein Ticket-Worktree, den der Agent der Session benutzt hat und den es laut Git noch gibt.
#[derive(Debug, Clone)]
pub struct TicketWorktree {
    /// Position des Repositorys in der Session.
    pub position: u32,
    /// Ordnername in der Schreibweise, in der die Session ihn sich gemerkt hat.
    pub folder: String,
    pub path: PathBuf,
    pub head: String,
    /// `None` bei losgelöstem HEAD.
    pub branch: Option<String>,
}

/// Woran ein Ticket-Worktree eines Session-Repositorys im Text zu erkennen ist.
#[derive(Debug, Clone)]
pub struct TicketRoot {
    /// Position des Repositorys in der Session.
    pub position: u32,
    /// `<Ordner>-wt-` oder `<Ordner>/.worktrees/` in ASCII-Kleinbuchstaben.
    pub prefix: String,
    /// `None`: Ticket-Worktrees des angehängten Repositorys, neben ihm. `Some(<Ordnername>)`:
    /// Ticket-Worktrees dieses inneren Repositorys, im angehängten Ordner.
    pub inner: Option<String>,
}

/// Wo der Agent ein Repository der Session vorfindet.
#[derive(Debug, Clone)]
pub enum RepositoryCheckout {
    /// Von der App angelegter Worktree (Sessions vor ADR 010).
    AppWorktree { folder: String, branch: String },
    /// Der Agent arbeitet im Haupt-Checkout (`repository_path`).
    Main,
    /// Ordner ohne Git: der Agent arbeitet direkt in `repository_path`; keine Basis, keine Changes (ADR 018).
    Folder,
}

/// Ein Repository einer Session, als Kopie: die Session bleibt gültig, auch wenn das
/// Repository aus der Liste der bekannten Repositories verschwindet.
#[derive(Debug, Clone)]
pub struct SessionRepository {
    pub name: String,
    /// Wurzelordner des Haupt-Checkouts.
    pub repository_path: PathBuf,
    pub base_ref: String,
    pub base_commit: String,
    pub checkout: RepositoryCheckout,
}

impl SessionRepository {
    /// Der Ordner, in dem der Agent dieses Repository vorfindet.
    pub fn working_dir(&self, workspace: &Path) -> PathBuf {
        match &self.checkout {
            RepositoryCheckout::AppWorktree { folder, .. } => workspace.join(folder),
            RepositoryCheckout::Main | RepositoryCheckout::Folder => self.repository_path.clone(),
        }
    }
}

/// Ergebnis von `ensure` für ein Repository der Session.
pub enum WorktreeCheck {
    /// Der Arbeitsordner ist da (ein App-Worktree gegebenenfalls gerade neu angelegt).
    Ready(PathBuf),
    /// Der Agent startet ohne dieses Repository; `reason` ist ein ganzer Satz.
    Missing { name: String, reason: String },
}

/// Die Repositories einer neuen Session mit ihren Haupt-Checkouts. Legt nichts an, liest nur die
/// Basis: den ausgecheckten Branch und seinen Commit.
pub fn main_checkouts(
    repositories: &[RepositoryRow],
) -> Result<Vec<SessionRepository>, CommandError> {
    repositories
        .iter()
        .map(|row: &RepositoryRow| {
            let repository_path = PathBuf::from(&row.path);
            if !repository_path.is_dir() {
                return Err(CommandError::RepositoryMissing(row.path.clone()));
            }
            if !repository_path.join(".git").exists() {
                return Ok(folder_checkout(row));
            }
            let (base_ref, base_commit) =
                read_base(&repository_path).map_err(|error| prefixed(&row.name, error))?;
            Ok(SessionRepository {
                name: row.name.clone(),
                repository_path,
                base_ref,
                base_commit,
                checkout: RepositoryCheckout::Main,
            })
        })
        .collect()
}

/// Ein Repository, das nachträglich an ein Vorhaben kommt, mit seinem Haupt-Checkout. Die Basis ist
/// der letzte Commit vor `since_ms` (Anlegen des Vorhabens, ms seit 1970), damit die Changes alles
/// seit Beginn des Vorhabens zeigen; gibt es davor keinen, der ausgecheckte Stand.
pub fn main_checkout_since(
    row: &RepositoryRow,
    since_ms: f64,
) -> Result<SessionRepository, CommandError> {
    let repository_path = PathBuf::from(&row.path);
    if !repository_path.is_dir() {
        return Err(CommandError::RepositoryMissing(row.path.clone()));
    }
    if !repository_path.join(".git").exists() {
        return Ok(folder_checkout(row));
    }
    let (base_ref, base_commit) = base_since(&repository_path, since_ms)
        .map_err(|error: CommandError| prefixed(&row.name, error))?;
    Ok(SessionRepository {
        name: row.name.clone(),
        repository_path,
        base_ref,
        base_commit,
        checkout: RepositoryCheckout::Main,
    })
}

/// Ein inneres Repository des angehängten `outer` als Repository im Haupt-Checkout, gemessen ab dem
/// letzten Commit vor `since_ms` (ms seit 1970); gibt es davor keinen, ab dem ausgecheckten Stand.
pub fn inner_checkout(
    outer: &SessionRepository,
    folder: &str,
    since_ms: f64,
) -> Result<SessionRepository, CommandError> {
    let repository_path = outer.repository_path.join(folder);
    let since_seconds = (since_ms / 1000.0) as i64;
    let key = format!("{}|{since_seconds}", normalized_dir(&repository_path));
    let cached = inner_bases_cache().get(&key).cloned();
    let (base_ref, base_commit) = match cached {
        Some(base) => base,
        None => {
            // Die Sperre ist hier frei: Git läuft nie unter ihr.
            let base = base_since(&repository_path, since_ms)
                .map_err(|error: CommandError| prefixed(folder, error))?;
            let mut cache = inner_bases_cache();
            if cache.len() >= MAX_CACHED_BASES {
                cache.clear();
            }
            cache.insert(key, base.clone());
            base
        }
    };
    Ok(SessionRepository {
        name: folder.to_owned(),
        repository_path,
        base_ref,
        base_commit,
        checkout: RepositoryCheckout::Main,
    })
}

/// `(base_ref, base_commit)`: der letzte Commit vor `since_ms` auf dem First-Parent-Pfad von `HEAD`
/// mit dem ausgecheckten Branch; gibt es davor keinen, der ausgecheckte Stand.
fn base_since(repository_path: &Path, since_ms: f64) -> Result<(String, String), CommandError> {
    let since_seconds = (since_ms / 1000.0) as i64;
    let Some(commit) = git::commit_before(repository_path, since_seconds)? else {
        return read_base(repository_path);
    };
    let reference = git::head_branch(repository_path)?.unwrap_or_else(|| commit.clone());
    Ok((reference, commit))
}

fn inner_bases_cache() -> MutexGuard<'static, HashMap<String, (String, String)>> {
    INNER_BASES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Ein Ordner ohne Git als Repository der Session: leere Basis, denn es gibt nichts zu vergleichen.
fn folder_checkout(row: &RepositoryRow) -> SessionRepository {
    SessionRepository {
        name: row.name.clone(),
        repository_path: PathBuf::from(&row.path),
        base_ref: String::new(),
        base_commit: String::new(),
        checkout: RepositoryCheckout::Folder,
    }
}

/// Derselbe Ordner, ohne Rücksicht auf Groß/Klein, Schrägstrich-Richtung und abschließenden Trenner.
pub fn same_repository(first: &Path, second: &Path) -> bool {
    same_dir(first, second)
}

/// Prüft vor einem Agent-Start die Arbeitsordner einer Session. Ein fehlender App-Worktree entsteht
/// aus dem Session-Branch neu; ein vorhandener wird nie angefasst. Fehlt der Haupt-Checkout, ist
/// das Repository `Missing` — auch wenn der Worktree-Ordner noch liegt, denn ohne Haupt-Checkout
/// ist er kein funktionierender Worktree mehr.
///
/// Läuft unter der Session-Sperre: im Normalfall nur Dateisystem-Prüfungen, Git erst beim Reparieren.
pub fn ensure(workspace: &Path, repositories: &[SessionRepository]) -> Vec<WorktreeCheck> {
    repositories
        .iter()
        .map(|repository: &SessionRepository| ensure_one(workspace, repository))
        .collect()
}

fn ensure_one(workspace: &Path, repository: &SessionRepository) -> WorktreeCheck {
    let main_checkout = &repository.repository_path;
    // Ein Ordner ohne Git hat kein `.git`, das fehlen könnte: für ihn zählt nur, dass er da ist.
    let is_main_checkout_there = match repository.checkout {
        RepositoryCheckout::Folder => main_checkout.is_dir(),
        RepositoryCheckout::Main | RepositoryCheckout::AppWorktree { .. } => {
            main_checkout.join(".git").exists()
        }
    };
    if !is_main_checkout_there {
        return WorktreeCheck::Missing {
            name: repository.name.clone(),
            reason: format!("{} gibt es nicht mehr.", main_checkout.display()),
        };
    }
    let (folder, branch) = match &repository.checkout {
        RepositoryCheckout::Main | RepositoryCheckout::Folder => {
            return WorktreeCheck::Ready(main_checkout.clone());
        }
        RepositoryCheckout::AppWorktree { folder, branch } => (folder, branch),
    };
    let path = workspace.join(folder);
    if path.exists() {
        return WorktreeCheck::Ready(path);
    }
    // Ohne `prune` hielte Git den gelöschten Ordner noch für den Worktree des Branches und
    // verweigerte ihn einem neuen.
    let _ = git::worktree_prune(main_checkout);
    let added = match git::branch_exists(main_checkout, branch) {
        Ok(true) => git::worktree_add_existing(main_checkout, &path, branch),
        Ok(false) => git::worktree_add_new(main_checkout, &path, branch, &repository.base_commit),
        Err(error) => Err(error),
    };
    match added {
        Ok(()) => WorktreeCheck::Ready(path),
        Err(error) => WorktreeCheck::Missing {
            name: repository.name.clone(),
            reason: format!("Worktree konnte nicht neu angelegt werden ({error})."),
        },
    }
}

/// Räumt die App-Worktrees einer archivierten Session weg und danach den Workspace-Ordner, wenn er
/// leer ist. Ohne `--force`: Git verweigert das Entfernen bei geänderten oder neuen, nicht
/// ignorierten Dateien — solche Worktrees bleiben mit ihren Änderungen liegen. Branches bleiben
/// immer. Haupt-Checkouts und Ticket-Worktrees fasst sie nicht an — deren Lebenszyklus gehört den
/// Anweisungen des Agenten (ADR 010).
///
/// Arbeitet nur mit den übergebenen Pfaden: die Session ist zu diesem Zeitpunkt schon aus der
/// Registry entfernt.
pub fn remove_clean(workspace: &Path, repositories: &[SessionRepository]) {
    for repository in repositories {
        let RepositoryCheckout::AppWorktree { folder, .. } = &repository.checkout else {
            continue;
        };
        let path = workspace.join(folder);
        if !path.exists() {
            continue;
        }
        let _ = git::worktree_remove(&repository.repository_path, &path);
        let _ = git::worktree_prune(&repository.repository_path);
    }
    let _ = fs::remove_dir(workspace);
}

/// Leseregeln für Ordner, die der Agent nur lesen darf (S2, ADR 084): je Ordner `Read(<Ordner>/**)` in der
/// Schreibweise von `session_rules`. Ohne `Edit`-Regel mit demselben Muster gilt der Ordner überall als
/// nur lesbar: `write_denials` (Claude), `Roots` (eigener Agent), nicht in `writableRoots` (Codex).
pub fn read_only_rules(dirs: &[PathBuf]) -> Vec<String> {
    dirs.iter()
        .map(|dir: &PathBuf| format!("Read({}/**)", rule_path(dir)))
        .collect()
}

/// Werkzeuge, die eine Session in einem Vorhaben eines laufenden Sprints nicht aufrufen darf (S4, ADR 084):
/// Push und Merge laufen dort als Befehls-Station mit ▶ des Nutzers. `git -C <Ordner> push` braucht eigene
/// Regeln: In Claude Code ist eine Regel, die auf `:*` endet, ein Präfix, und ein `*` davor gilt darin
/// wörtlich. Ohne `:*` am Ende trifft jeder `*` beliebigen Text samt Leerzeichen, darum `push` nackt und
/// `push *` mit Argumenten.
pub const SPRINT_DENIED_TOOLS: [&str; 4] = [
    "Bash(git push:*)",
    "Bash(gh pr merge:*)",
    "Bash(git -C * push)",
    "Bash(git -C * push *)",
];
/// Kennzeichen eines Verbots unter den Regeln einer Session: `!<Regel>` geht nicht nach `--allowedTools`,
/// sondern nach `--disallowedTools` (`tool_denials`). Codex und der eigene Agent lesen nur `Read`- und
/// `Edit`-Regeln und übergehen es.
const DENY_MARK: &str = "!";

/// Die Verbote als Regeln mit Kennzeichen, zum Anhängen an die Regeln einer Session.
pub fn deny_rules(tools: &[&str]) -> Vec<String> {
    tools
        .iter()
        .map(|tool: &&str| format!("{DENY_MARK}{tool}"))
        .collect()
}

/// Ist die Regel ein Verbot (`deny_rules`)?
pub fn is_denial(rule: &str) -> bool {
    rule.starts_with(DENY_MARK)
}

/// Die Verbote unter den Regeln, ohne Kennzeichen, für `--disallowedTools`.
pub fn tool_denials(rules: &[String]) -> Vec<String> {
    rules
        .iter()
        .filter_map(|rule: &String| rule.strip_prefix(DENY_MARK).map(str::to_owned))
        .collect()
}

/// Werkzeuge, die keine Session des Verwalters aufrufen darf, auch nicht die Nebenfrage (ADR 093): Worktrees
/// legt der Verwalter an und gibt sie frei. Schreibweise wie `SPRINT_DENIED_TOOLS`; der Mittel-`*` trifft auch
/// eine Commit-Nachricht, die „worktree add“ enthält.
pub const WORKTREE_DENIED_TOOLS: [&str; 4] = [
    "Bash(git worktree add:*)",
    "Bash(git worktree remove:*)",
    "Bash(git -C * worktree add *)",
    "Bash(git -C * worktree remove *)",
];

/// Was eine Session an den aktiven Worktrees ihres Vorhabens darf (ADR 093).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum WorktreeScope {
    /// Keine Station: jeden schreiben.
    #[default]
    Free,
    /// Eine Station: nur ihren eigenen aus dem Plan, sobald er feststeht, und bei `read` nur lesen.
    Station(Option<(PathBuf, WorktreeAccess)>),
}

/// Die Worktrees des Vorhabens einer Session beim Start: aktive, nicht übernommene `-wt-`-Ordner (Bestand)
/// und was die Session darf. Leer ohne Vorhaben (Sprint-Master).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectWorktreeDirs {
    pub active: Vec<PathBuf>,
    pub unmanaged: Vec<PathBuf>,
    pub scope: WorktreeScope,
}

/// Die Regeln einer Session für `--allowedTools` (ADR 093). Schreibweise belegt am 2026-09-30 mit Claude Code
/// 2.1.284: ein absoluter Pfad beginnt mit `//`, das Laufwerk klein und ohne Doppelpunkt; `Edit`-Regeln decken
/// alle Schreibwerkzeuge ab, `Write(…)` ignoriert Claude (`rule_path`):
/// - je aktiver Worktree des Vorhabens `Edit` und `Read`; eine Station bekommt `Edit` nur für ihren eigenen
///   bei `write`, die übrigen nur mit `Read`
/// - je Haupt-Checkout und inneres Repository `Read` ohne `Edit`, daraus macht `write_denials` die Verbote,
///   dazu ein Lese-Glob auf ihre `-wt-`-Ordner; verboten wird nicht der Glob, sondern jeder fremde Name
///   darin (`wt_complement`)
/// - Bestand (`unmanaged`) bekommt keine Regel: Der Lese-Glob auf die `-wt-`-Ordner und die Verbote der fremden
///   Namen decken ihn ab, und ein eigener Agent wertet den Glob als nur lesbar aus (Story 503)
/// - Ordner ohne Git bekommen keine Regel und bleiben über `--add-dir` schreibbar; App-Worktrees ebenso
///
/// Die Verbote `WORKTREE_DENIED_TOOLS` hängt der Start jeder Session an (`deny_rules`).
pub fn session_rules(
    repositories: &[SessionRepository],
    project: &ProjectWorktreeDirs,
) -> Vec<String> {
    let mut rules: Vec<String> = Vec::new();
    for worktree in &project.active {
        let pattern = format!("{}/**", rule_path(worktree));
        let writes = match &project.scope {
            WorktreeScope::Free => true,
            WorktreeScope::Station(own) => {
                own.as_ref()
                    .is_some_and(|(path, access): &(PathBuf, WorktreeAccess)| {
                        *access == WorktreeAccess::Write && same_dir(path, worktree)
                    })
            }
        };
        if writes {
            rules.push(format!("Edit({pattern})"));
        }
        rules.push(format!("Read({pattern})"));
    }
    for repository in repositories {
        let folder = &repository.repository_path;
        let mut read_only: Vec<PathBuf> = match repository.checkout {
            RepositoryCheckout::AppWorktree { .. } => continue,
            RepositoryCheckout::Main => vec![folder.clone()],
            RepositoryCheckout::Folder => Vec::new(),
        };
        read_only.extend(
            inner_repositories(folder)
                .iter()
                .map(|name: &String| folder.join(name)),
        );
        for dir in read_only {
            rules.push(format!("Read({}/**)", rule_path(&dir)));
            if let (Some(parent), Some(name)) = (dir.parent(), dir.file_name()) {
                rules.push(format!(
                    "Read({}/{}{TICKET_WORKTREE_INFIX}*/**)",
                    rule_path(parent),
                    name.to_string_lossy()
                ));
            }
        }
    }
    rules
}

/// Die Schreibwerkzeuge, deren Rechte-Abfrage `may_write_now` beantworten darf.
const WRITE_TOOLS: [&str; 4] = ["Edit", "Write", "MultiEdit", "NotebookEdit"];

/// Darf der Verwalter die Rechte-Abfrage eines Schreibwerkzeugs sofort mit `allow` beantworten (Schreibrecht
/// sofort, ADR 093)? Nur für eine Nicht-Station (`WorktreeScope::Free`), nur für `WRITE_TOOLS` und nur, wenn
/// der Pfad nach dem Auflösen der Links in einem aktiven Worktree des Vorhabens liegt und in keinem Bestand.
/// Das ist höchstens, was `session_rules` beim nächsten Start erlaubte. Im Zweifel `false`: Dann fragt der
/// Verwalter wie bisher den Nutzer.
///
/// Seit AK9 (E3 auch neben dem Repository) erreicht die Abfrage den Verwalter für einen neu angeforderten
/// Worktree eines Repositorys der Session nicht mehr: Die Verbote von `write_denials` sperren `<Repository>/…`
/// und `<Repository>-wt-…` bis zum Neubilden der Regeln, und in Claude Code geht ein Verbot der Rückfrage vor.
/// Übrig bleibt ein aktiver Worktree, zu dem die Session kein Repository kennt.
///
/// ponytail: Prüfen und Schreiben sind zwei Schritte; ein Link, den der Agent dazwischen setzt, fiele
/// durch, die Regeln der Kommandozeile haben dieselbe Lücke. Ausweg: kein.
pub fn may_write_now(dirs: &ProjectWorktreeDirs, tool: &str, input: &Value) -> bool {
    if dirs.scope != WorktreeScope::Free || !WRITE_TOOLS.contains(&tool) {
        return false;
    }
    let key = if tool == "NotebookEdit" {
        "notebook_path"
    } else {
        "file_path"
    };
    let Some(path) = input.get(key).and_then(Value::as_str).map(Path::new) else {
        return false;
    };
    if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
        return false;
    }
    let Some(target) = resolved(path) else {
        return false;
    };
    let target = normalize_path(&target.to_string_lossy());
    let is_inside = |dir: &PathBuf| -> bool {
        resolved(dir).is_some_and(|dir: PathBuf| {
            let dir = normalize_path(&dir.to_string_lossy());
            target.starts_with(&format!("{dir}{NORMALIZED_SEPARATOR}"))
        })
    };
    dirs.active.iter().any(is_inside) && !dirs.unmanaged.iter().any(is_inside)
}

/// Der Pfad mit aufgelösten Links, soweit er existiert: Der tiefste vorhandene Vorfahr wird aufgelöst, eine
/// neue Datei hängt dahinter. `None` bei einem Link, der sich nicht auflösen lässt (hängend, Schleife).
fn resolved(path: &Path) -> Option<PathBuf> {
    let mut rest: Vec<&std::ffi::OsStr> = Vec::new();
    let mut current = path;
    loop {
        // `symlink_metadata` sieht auch einen hängenden Link: Er darf nicht als „fehlt“ gelten, sonst
        // schriebe die Datei hinter ihm außerhalb.
        if fs::symlink_metadata(current).is_ok() {
            let mut base = fs::canonicalize(current).ok()?;
            base.extend(rest.iter().rev());
            return Some(base);
        }
        rest.push(current.file_name()?);
        current = current.parent()?;
    }
}

/// Die Schreibverbote für `--disallowedTools`: je `Read`-Regel ohne `Edit`-Regel mit demselben Muster
/// `Edit(…)` und `Write(…)`. Ein schreibender Bash-Befehl fällt nicht darunter (ADR 084).
///
/// Liegen `Edit`-Ordner im nur lesbaren Ordner (eigene Worktrees unter `.worktrees/`), verbieten die Muster
/// von `complement` alles darin außer ihnen, nur als `Edit(…)`: Claude Code prüft auch das Werkzeug Write nur
/// gegen `Edit`-Verbote (Gegenprobe der Lane rechte, Fix-Runde 1, Claude Code 2.1.296, 2026-12-12: neue und
/// vorhandene Dateien per Write gesperrt, in `auto` und `acceptEdits`). Sonst bleibt es bei `<Ordner>/**`.
///
/// Der Lese-Glob `<Eltern>/<Name>-wt-*/**` aus `session_rules` gibt nur zum Lesen frei und wird nicht selbst
/// verboten: In Claude Code schlägt ein Verbot jede Freigabe, ein Verbots-Glob sperrte also auch die eigenen
/// Worktrees. Statt seiner sperrt `wt_complement` im Ordner `<Eltern>` jeden Namen `<Name>-wt-…` außer dem Weg
/// zu den `Edit`-Ordnern darin, direkt oder tiefer (AK9: ein Worktree eines anderen Vorhabens neben dem Repository).
///
/// Passen die Verbote nicht ins Budget (`DENIAL_BUDGET`), ist das ein Fehler mit dem Grund: Der Start der
/// Session scheitert sichtbar, es gibt keinen Rückfall auf weniger Verbote.
pub fn write_denials(allowed_rules: &[String]) -> Result<Vec<String>, String> {
    write_denials_within(allowed_rules, DENIAL_BUDGET)
}

/// Höchstlänge der Verbote in UTF-16-Einheiten, je Regel 3 mehr für Trenner und Anführungszeichen. Unter
/// Windows begrenzt `CreateProcessW` die ganze Befehlszeile auf 32 767 Einheiten; die Hälfte bleibt für die
/// übrigen Argumente. Unter Unix gibt es keine solche Grenze.
// ponytail: ein fester Anteil statt der Länge der ganzen Befehlszeile; über dem Budget scheitert der Start der
// Session mit einer Meldung, die den Grund nennt. Ausweg: die Verbote über `--settings` aus einer Datei
// übergeben, Story Taiga 496 (0.84.0).
const DENIAL_BUDGET: Option<usize> = if cfg!(windows) {
    Some(WINDOWS_DENIAL_BUDGET)
} else {
    None
};
const WINDOWS_DENIAL_BUDGET: usize = 16_000;

/// Die Kosten von `rules` im Budget: UTF-16-Einheiten, je Regel 3 mehr.
fn denial_cost(rules: &[String]) -> usize {
    rules
        .iter()
        .map(|rule: &String| rule.encode_utf16().count() + 3)
        .sum()
}

/// `write_denials` mit `budget`: Kosten über dem Budget sind ein Fehler, auch wenn schon `<Ordner>/**` allein
/// es sprengt.
fn write_denials_within(
    allowed_rules: &[String],
    budget: Option<usize>,
) -> Result<Vec<String>, String> {
    let inner = |prefix: &str, rule: &str| -> Option<String> {
        rule.strip_prefix(prefix)?
            .strip_suffix(')')
            .map(str::to_owned)
    };
    let written: Vec<String> = allowed_rules
        .iter()
        .filter_map(|rule: &String| inner("Edit(", rule))
        .collect();
    let written_dirs: Vec<&str> = written
        .iter()
        .filter_map(|pattern: &String| pattern.strip_suffix("/**"))
        .filter(|dir: &&str| !dir.contains(['*', '?', '[', '{']))
        .collect();
    let mut denials: Vec<String> = Vec::new();
    // Der Ordner mit den meisten Einheiten, für die Meldung.
    let mut biggest: (String, usize) = (String::new(), 0);
    for pattern in allowed_rules
        .iter()
        .filter_map(|rule: &String| inner("Read(", rule))
        .filter(|pattern: &String| !written.contains(pattern))
    {
        let folder = pattern.trim_end_matches("/**");
        let first = denials.len();
        if folder.contains('*') {
            // Der Lese-Glob `<Eltern>/<Name>-wt-*/**`; jeder andere Glob gibt nur zum Lesen frei.
            if let Some(prefix) = folder.strip_suffix('*')
                && prefix.ends_with(TICKET_WORKTREE_INFIX)
                && !prefix.contains('*')
            {
                denials.extend(wt_complement(prefix, &written_dirs)?);
                note_biggest(&mut biggest, folder, &denials[first..]);
            }
            continue;
        }
        let complement = complement_patterns(&pattern, &written_dirs);
        match complement {
            // Je nur lesbarem Ordner das Komplement, falls `Edit`-Ordner darin liegen, sonst der ganze Ordner.
            Some(patterns) => {
                denials.extend(patterns.iter().map(|p: &String| format!("Edit({p})")))
            }
            None => denials.extend([format!("Edit({pattern})"), format!("Write({pattern})")]),
        }
        note_biggest(&mut biggest, folder, &denials[first..]);
    }
    let cost = denial_cost(&denials);
    match budget {
        Some(budget) if cost > budget => Err(format!(
            "Claude-Start abgebrochen: Die Schreibverbote wären unter Windows zu lang ({cost} Einheiten, Budget \
             {budget}; {} Verbote, die meisten für {}: {} Einheiten). Die Befehlszeile ist auf 32767 Einheiten \
             begrenzt, die Hälfte bleibt für die übrigen Argumente. Weniger Repositorys oder kürzere \
             Worktree-Namen im Vorhaben lassen sie passen.",
            denials.len(),
            biggest.0,
            biggest.1
        )),
        _ => Ok(denials),
    }
}

/// Merkt sich den Ordner, dessen `denials` die meisten Einheiten kosten.
fn note_biggest(biggest: &mut (String, usize), folder: &str, denials: &[String]) {
    let cost = denial_cost(denials);
    if cost > biggest.1 {
        *biggest = (folder.to_owned(), cost);
    }
}

/// Die Verbote für den Lese-Glob `<Eltern>/<Name>-wt-*/**`, `prefix` ist `<Eltern>/<Name>-wt-`: jeder Name
/// mit diesem Anfang, auch der mit leerem Rest, außer den `Edit`-Ordnern darin (die eigenen); ein tieferer
/// `Edit`-Ordner (`<Name>-wt-<x>/.worktrees/y`) lässt nur seinen Weg frei, ob `<Name>-wt-<x>` ein Repository
/// ist oder nicht.
/// Das Komplement hat dieselbe Form wie das unter `complement_patterns`, der Baum beginnt am Knoten `prefix`.
/// Ein Name auf einem Weg mit Zeichen außer `is_folder_character` ist ein Fehler: Ein Rückfall auf den ganzen
/// Glob sperrte den eigenen Worktree.
fn wt_complement(prefix: &str, written_dirs: &[&str]) -> Result<Vec<String>, String> {
    // Claude vergleicht ohne Groß/Klein (D3 der Messung).
    let written_paths: Vec<(&str, Vec<&str>)> = written_dirs
        .iter()
        .filter_map(|written: &&str| {
            let head = written.get(..prefix.len())?;
            // Auch ein tieferer `Edit`-Ordner (`<Name>-wt-tools/.worktrees/x`) steigt ab wie unter
            // `complement_patterns`: Neben dem Weg zu ihm ist alles gesperrt, ob `<Name>-wt-tools` eine eigene
            // Lese-Regel hat oder nicht.
            let path: Vec<&str> = written[prefix.len()..].split('/').collect();
            (head.eq_ignore_ascii_case(prefix) && !path[0].is_empty()).then_some((*written, path))
        })
        .collect();
    if let Some((written, _)) = written_paths.iter().find(|(_, path): &&(&str, Vec<&str>)| {
        !path
            .iter()
            .all(|name: &&str| name.chars().all(is_folder_character))
    }) {
        return Err(format!(
            "Claude-Start abgebrochen: Der Weg zum Worktree {written} hat Zeichen, die die Schreibverbote nicht \
             ausnehmen können. Erlaubt sind Buchstaben und Ziffern in ASCII, `-`, `_` und `.`. Gib den Worktree \
             frei (worktree_release oder in der Karte „Worktrees“), dann startet Claude wieder."
        ));
    }
    let names: Vec<Vec<&str>> = written_paths.into_iter().map(|(_, path)| path).collect();
    if names.is_empty() {
        // Ohne eigene Worktrees genügt das Muster, das jeden solchen Namen trifft.
        return Ok(vec![format!("Edit({prefix})"), format!("Edit({prefix}?*)")]);
    }
    let mut patterns: Vec<String> = Vec::new();
    complement(prefix, "", &names, &mut patterns);
    Ok(patterns
        .iter()
        .map(|pattern: &String| format!("Edit({pattern})"))
        .collect())
}

/// Erstes und letztes Zeichen der Klassen in `complement`. Bis U+FFFF reicht die Messung (Fix-Runde 1 der Lane
/// messung, Claude Code 2.1.296, 2026-12-12), wörtlich im Argument. Ab U+0001 belegt es die Gegenprobe der Lane
/// rechte (2026-12-12): Ein Name mit Tabulator vorn ist gesperrt. Darunter liegt nur NUL, das kein Name enthält.
const CLASS_FIRST: char = '\u{1}';
const CLASS_LAST: char = '\u{FFFF}';

/// Die Muster, die `<Ordner>/**` ohne die `Edit`-Ordner darin verbieten. Liegt keiner darin oder hat ein Name
/// auf dem Weg zu einem ein Zeichen außer `is_folder_character`, `None`: Es bleibt bei `<Ordner>/**`, im
/// Zweifel zu.
fn complement_patterns(pattern: &str, written_dirs: &[&str]) -> Option<Vec<String>> {
    let dir = pattern.strip_suffix("/**")?;
    // Claude vergleicht ohne Groß/Klein (D3 der Messung); ein `Edit`-Ordner gleich `dir` liegt nicht darin.
    let paths: Vec<Vec<&str>> = written_dirs
        .iter()
        .filter_map(|written: &&str| {
            let head = written.get(..dir.len())?;
            let rest = written[dir.len()..].strip_prefix('/')?;
            (head.eq_ignore_ascii_case(dir) && !rest.is_empty()).then(|| rest.split('/').collect())
        })
        .collect();
    let is_plain = |name: &&str| !name.is_empty() && name.chars().all(is_folder_character);
    if paths.is_empty() || !paths.iter().flatten().all(is_plain) {
        return None;
    }
    let mut patterns: Vec<String> = Vec::new();
    complement(dir, "/", &paths, &mut patterns);
    Some(patterns)
}

/// Verbietet unter `base` jeden Namen außer den ersten Namen der `paths` und steigt in diese ab; ein leerer
/// Pfad ist der `Edit`-Ordner selbst, unter ihm bleibt alles frei. Form K6a der Messung (Claude Code 2.1.296,
/// 2026-12-12): Verneinte Klassen und Extglob gibt es dort nicht, Bereiche schon, verglichen wird ohne
/// Groß/Klein, und ein Treffer auf einen Ordner sperrt alles darunter, darum nur nackte Muster. Je Anfang `p`
/// der freien Namen einer Ebene `p<Klasse ohne die nächsten Zeichen>*`, ein echter Anfang außer `.` und `..`
/// zusätzlich nackt,
/// ein freier Name ohne Fortsetzung `<Name>?*`. Die Muster hängen nur von den Namen ab: Was später entsteht,
/// bleibt gesperrt (E3).
/// `first` trennt `base` von den Namen der ersten Ebene: `/`, oder leer, wenn `base` schon der Anfang der Namen
/// ist (`wt_complement`); dann sperrt auch das nackte `base` den Namen mit leerem Rest.
fn complement(base: &str, first: &str, paths: &[Vec<&str>], patterns: &mut Vec<String>) {
    if paths.iter().any(Vec::is_empty) {
        return;
    }
    // Je Name in Kleinbuchstaben die Schreibweise des ersten Pfads und die Reste aller Pfade darunter.
    let mut names: BTreeMap<String, (&str, Vec<Vec<&str>>)> = BTreeMap::new();
    for path in paths {
        names
            .entry(path[0].to_ascii_lowercase())
            .or_insert((path[0], Vec::new()))
            .1
            .push(path[1..].to_vec());
    }
    // Je Anfang (klein) die Schreibweise, die nächsten Zeichen (klein) und ob er selbst ein freier Name ist.
    let mut prefixes: BTreeMap<String, (&str, BTreeSet<char>, bool)> = BTreeMap::new();
    for (key, (name, _)) in &names {
        for end in 0..=key.len() {
            let entry = prefixes.entry(key[..end].to_owned()).or_insert((
                &name[..end],
                BTreeSet::new(),
                false,
            ));
            match key[end..].chars().next() {
                Some(next) => {
                    entry.1.insert(next);
                }
                None => entry.2 = true,
            }
        }
    }
    for (prefix, nexts, is_free) in prefixes.values() {
        if nexts.is_empty() {
            patterns.push(format!("{base}{first}{prefix}?*"));
            continue;
        }
        // `.` und `..` sind keine Namen, sondern der Ordner selbst und sein Elternordner.
        if (first.is_empty() || !matches!(*prefix, "" | "." | "..")) && !is_free {
            patterns.push(format!("{base}{first}{prefix}"));
        }
        patterns.push(format!("{base}{first}{prefix}{}*", class_without(nexts)));
    }
    for (name, rests) in names.values() {
        complement(&format!("{base}{first}{name}"), "/", rests, patterns);
    }
}

/// Die Klasse aller Zeichen von `CLASS_FIRST` bis `CLASS_LAST` ohne `/` und ohne `excluded` (ASCII, klein) in
/// beiden Schreibweisen, als Bereiche `a-b`, zwei Nachbarn als `ab`. Bei Zeichen nach `is_folder_character`
/// beginnt und endet kein Bereich mit `]`, `/` oder `\`.
fn class_without(excluded: &BTreeSet<char>) -> String {
    let is_out = |code: u32| -> bool {
        char::from_u32(code).is_some_and(|character: char| {
            character == '/' || excluded.contains(&character.to_ascii_lowercase())
        })
    };
    // Über Codepunkte statt `char`: Der Bereich bis U+FFFF schließt die Ersatzzeichen U+D800–U+DFFF ein, mit
    // denen eine JS-Regex Zeichen ab U+10000 liest. Sie sind nie Endpunkt, denn nur ASCII fällt heraus.
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for code in CLASS_FIRST as u32..=CLASS_LAST as u32 {
        if is_out(code) {
            continue;
        }
        match runs.last_mut() {
            Some((_, last)) if *last + 1 == code => *last = code,
            _ => runs.push((code, code)),
        }
    }
    let endpoint = |code: u32| char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER);
    let mut class = String::from("[");
    for (first, last) in runs {
        class.push(endpoint(first));
        match last - first {
            0 => {}
            1 => class.push(endpoint(last)),
            _ => {
                class.push('-');
                class.push(endpoint(last));
            }
        }
    }
    class.push(']');
    class
}

/// Die inneren Repositories von `folder`: direkte Unterordner, in denen `.git` ein Ordner ist —
/// Unterordner mit `.git`-Datei sind Worktrees, Namen mit führendem `.` zählen nicht. Aufsteigend
/// ohne Rücksicht auf Groß/Klein; ist `folder` nicht lesbar, keine.
pub fn inner_repositories(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry: std::io::Result<fs::DirEntry>| {
            let entry = entry.ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !entry.path().join(".git").is_dir() {
                return None;
            }
            Some(name)
        })
        .collect();
    names.sort_by_key(|name: &String| name.to_ascii_lowercase());
    names
}

/// Woran die Ticket-Worktrees zu erkennen sind: je Repository im Haupt-Checkout die Wurzel
/// `inner: None` plus je inneres Repository eine; je Ordner ohne Git nur die der inneren;
/// App-Worktrees keine, dort legt der Agent keine Ticket-Worktrees an. Liest je Repository einmal
/// das Verzeichnis.
pub fn ticket_roots(repositories: &[SessionRepository]) -> Vec<TicketRoot> {
    let mut roots: Vec<TicketRoot> = Vec::new();
    for (index, repository) in repositories.iter().enumerate() {
        let Ok(position) = u32::try_from(index) else {
            continue;
        };
        match repository.checkout {
            RepositoryCheckout::AppWorktree { .. } => continue,
            RepositoryCheckout::Main => {
                let Some(folder_name) = repository.repository_path.file_name() else {
                    continue;
                };
                for prefix in ticket_prefixes(&folder_name.to_string_lossy()) {
                    roots.push(TicketRoot {
                        position,
                        prefix,
                        inner: None,
                    });
                }
            }
            RepositoryCheckout::Folder => {}
        }
        for name in inner_repositories(&repository.repository_path) {
            for prefix in ticket_prefixes(&name) {
                roots.push(TicketRoot {
                    position,
                    prefix,
                    inner: Some(name.clone()),
                });
            }
        }
    }
    roots
}

/// Die Wurzel an `position`, deren Präfix am Anfang von `folder` steht (ASCII ohne Groß/Klein); bei
/// mehreren die mit dem längsten Präfix — `admin-app-wt-x` gehört zu `admin-app`, nicht zu `app`.
pub fn ticket_root_of<'a>(
    roots: &'a [TicketRoot],
    position: u32,
    folder: &str,
) -> Option<&'a TicketRoot> {
    let lower = folder.to_ascii_lowercase();
    roots
        .iter()
        .filter(|root: &&TicketRoot| root.position == position && lower.starts_with(&root.prefix))
        .max_by_key(|root: &&TicketRoot| root.prefix.len())
}

/// Die Präfixe, an denen ein Worktree des Repositorys im Pfad zu erkennen ist, in ASCII-Kleinbuchstaben
/// und mit `/` als Trenner: daneben `<Ordner>-wt-`, darin `<Ordner>/.worktrees/`.
fn ticket_prefixes(folder_name: &str) -> [String; 2] {
    [
        format!("{folder_name}{TICKET_WORKTREE_INFIX}").to_ascii_lowercase(),
        format!("{folder_name}/{IN_REPOSITORY_DIR}/").to_ascii_lowercase(),
    ]
}

/// Der Name des Worktrees, wenn `folder` ein Worktree von `repository` ist: daneben
/// `<Elternordner von repository>/<Ordnername von repository>-wt-<Name>`, darin
/// `<repository>/.worktrees/<Name>`. `<Name>` ist nicht leer und besteht nur aus Ordnerzeichen; Groß und
/// Klein gelten nicht als verschieden. Rein lexikalisch, der Ordner muss nicht da sein.
pub fn worktree_name_of(repository: &Path, folder: &Path) -> Option<String> {
    let name = folder.file_name()?.to_string_lossy().into_owned();
    let parent = folder.parent()?;
    let is_name = |name: &str| !name.is_empty() && name.chars().all(is_folder_character);
    if same_dir(parent, &repository.join(IN_REPOSITORY_DIR)) {
        return is_name(&name).then_some(name);
    }
    let (repository_parent, repository_name) = (repository.parent()?, repository.file_name()?);
    if !same_dir(parent, repository_parent) {
        return None;
    }
    let prefix = format!(
        "{}{TICKET_WORKTREE_INFIX}",
        repository_name.to_string_lossy()
    );
    // `to_ascii_lowercase` ändert keine Byte-Länge, der Schnitt liegt auf einer Zeichengrenze.
    if !name
        .to_ascii_lowercase()
        .starts_with(&prefix.to_ascii_lowercase())
    {
        return None;
    }
    let rest = &name[prefix.len()..];
    is_name(rest).then(|| rest.to_owned())
}

/// Der Schlüssel eines Worktrees `path` des Repositorys `repository_path`, wie `mentioned_ticket_worktrees`
/// ihn liefert: der Ordnername, im Repository `<Ordnername des Repositorys>/.worktrees/<Name>`.
fn ticket_folder_key(repository_path: &Path, path: &Path) -> Option<String> {
    let folder = path.file_name()?.to_string_lossy().into_owned();
    let is_inside = same_dir(path.parent()?, &repository_path.join(IN_REPOSITORY_DIR));
    match (is_inside, repository_path.file_name()) {
        (true, Some(name)) => Some(format!(
            "{}/{IN_REPOSITORY_DIR}/{folder}",
            name.to_string_lossy()
        )),
        _ => Some(folder),
    }
}

/// Die Ticket-Worktrees, die `text` nennt — als absoluten Pfad, `../<Ordner>` oder nackten
/// Ordnernamen —, als `(Position, Ordnername)` in der Schreibweise aus `text`, ohne Doppelte.
/// Liest nur Text, kein Dateisystem, kein Git: ob der Ordner ein Worktree ist, prüft der Aufrufer.
pub fn mentioned_ticket_worktrees(roots: &[TicketRoot], text: &str) -> Vec<(u32, String)> {
    // Nur ASCII-Kleinschreibung und `\` → `/`: beides ändert keine Byte-Länge, jede Position in `lower`
    // gilt auch in `text`.
    let lower = text.to_ascii_lowercase().replace('\\', "/");
    let mut found: Vec<(u32, String)> = Vec::new();
    for root in roots {
        for (start, _) in lower.match_indices(root.prefix.as_str()) {
            let is_name_start = lower[..start]
                .chars()
                .next_back()
                .is_none_or(|previous: char| {
                    previous.is_whitespace() || NAME_BOUNDARIES.contains(&previous)
                });
            if !is_name_start {
                continue;
            }
            let name_start = start + root.prefix.len();
            let rest = &text[name_start..];
            let name_length = rest
                .find(|character: char| !is_folder_character(character))
                .unwrap_or(rest.len());
            // Ein Punkt am Ende ist das Satzende, nicht Teil des Namens.
            let name = rest[..name_length].trim_end_matches('.');
            if name.is_empty() {
                continue;
            }
            let folder = text[start..name_start + name.len()].replace('\\', "/");
            let is_known = found.iter().any(|(position, known): &(u32, String)| {
                *position == root.position && known.eq_ignore_ascii_case(&folder)
            });
            if !is_known {
                found.push((root.position, folder));
            }
        }
    }
    found
}

/// Die zugeordneten Ticket-Worktrees eines Repositorys, die Git noch als Worktree des Haupt-Checkouts
/// führt, nach Ordner sortiert. Was nicht (mehr) dazugehört, fällt still weg — auch alles, wenn
/// `git worktree list` scheitert: der Eintrag des Repositorys selbst soll davon nicht abhängen.
pub fn ticket_worktrees(
    repository: &SessionRepository,
    position: u32,
    folders: &[String],
) -> Vec<TicketWorktree> {
    let Some(parent) = repository.repository_path.parent() else {
        return Vec::new();
    };
    ticket_worktrees_in(repository, position, folders, parent)
}

/// Wie `ticket_worktrees`, aber die Worktree-Ordner liegen in `parent` statt neben dem
/// Haupt-Checkout — bei einem inneren Repository im angehängten Ordner.
pub fn ticket_worktrees_in(
    repository: &SessionRepository,
    position: u32,
    folders: &[String],
    parent: &Path,
) -> Vec<TicketWorktree> {
    let candidates: Vec<(String, PathBuf)> = folders
        .iter()
        .map(|folder: &String| (folder.clone(), parent.join(folder)))
        .collect();
    listed_worktrees(repository, position, candidates)
}

/// Wie `ticket_worktrees`, aber die Worktrees stehen mit ihrem Pfad fest — gefunden über die Dateien
/// der Session (`discover`), nicht über Name und Lage. `folder` ist der letzte Pfadbestandteil.
pub fn ticket_worktrees_at(
    repository: &SessionRepository,
    position: u32,
    paths: &[PathBuf],
) -> Vec<TicketWorktree> {
    let candidates: Vec<(String, PathBuf)> = paths
        .iter()
        .filter_map(|path: &PathBuf| {
            let folder = ticket_folder_key(&repository.repository_path, path)?;
            Some((folder, path.clone()))
        })
        .collect();
    listed_worktrees(repository, position, candidates)
}

/// Die Kandidaten `(Ordnername, Pfad)`, die Git als Worktree des Haupt-Checkouts führt, nach Ordner sortiert.
fn listed_worktrees(
    repository: &SessionRepository,
    position: u32,
    candidates: Vec<(String, PathBuf)>,
) -> Vec<TicketWorktree> {
    let has_ticket_worktrees = matches!(repository.checkout, RepositoryCheckout::Main);
    if !has_ticket_worktrees || candidates.is_empty() {
        return Vec::new();
    }
    let Ok(entries) = git::worktree_list(&repository.repository_path) else {
        return Vec::new();
    };
    let mut worktrees: Vec<TicketWorktree> = candidates
        .into_iter()
        .filter_map(|(folder, expected): (String, PathBuf)| {
            let entry = entries
                .iter()
                .find(|entry: &&git::WorktreeEntry| same_dir(&entry.path, &expected))?;
            // Ein von Hand gelöschter Ordner steht bis zum nächsten `prune` noch in der Liste.
            if !entry.path.exists() {
                return None;
            }
            Some(TicketWorktree {
                position,
                folder,
                path: entry.path.clone(),
                head: entry.head.clone(),
                branch: entry.branch.clone(),
            })
        })
        .collect();
    worktrees.sort_by(|first: &TicketWorktree, second: &TicketWorktree| {
        first.folder.cmp(&second.folder)
    });
    worktrees
}

/// Wurzel und Haupt-Repository des verknüpften Arbeitsbaums, in dem `file` liegt; `None` bei einem
/// normalen Repository, ohne Git, bei einem Submodul oder wenn die `.git`-Datei nicht lesbar ist.
/// Nur Dateisystem: ein verknüpfter Arbeitsbaum hat in seiner Wurzel eine **Datei** `.git` mit der
/// Zeile `gitdir: <Haupt-Repository>/.git/worktrees/<Name>`, ein normales Repository einen Ordner.
/// Ein relativer `gitdir`-Pfad zählt nicht (Git schreibt ihn nur auf ausdrücklichen Wunsch).
pub fn linked_worktree_of(file: &Path) -> Option<(PathBuf, PathBuf)> {
    for dir in file.ancestors().skip(1) {
        let dot_git = dir.join(".git");
        let Ok(metadata) = fs::metadata(&dot_git) else {
            continue;
        };
        if metadata.is_dir() {
            return None;
        }
        let text = fs::read_to_string(&dot_git).ok()?;
        let target = text
            .lines()
            .find_map(|line: &str| line.trim().strip_prefix(GITDIR_PREFIX))?
            .trim();
        let slashed = target.replace('\\', "/");
        let marker_at = slashed.rfind(LINKED_WORKTREE_MARKER)?;
        let main = native_path(&slashed[..marker_at]);
        if !main.is_absolute() {
            return None;
        }
        return Some((dir.to_path_buf(), main));
    }
    None
}

/// Ein Arbeitsbaum, den die Dateien der Session verraten.
#[derive(Debug, Clone)]
pub struct DiscoveredWorktree {
    /// Position des Session-Repositorys, zu dem sein Haupt-Repository gehört.
    pub position: u32,
    /// `Some(<Ordnername>)`, wenn das Haupt-Repository ein inneres Repository des angehängten Ordners ist.
    pub inner: Option<String>,
    pub path: PathBuf,
}

/// Die Arbeitsbäume, in denen die Session Dateien geschrieben hat (`touched`: normalisierter
/// Dateipfad → ms) und die zu einem ihrer Repositories gehören — unabhängig von Name und Lage. Ob Git
/// sie noch führt, prüft der Aufrufer. Nur Dateisystem; je Ordner wird einmal aufgestiegen.
pub fn discover(
    repositories: &[SessionRepository],
    touched: &HashMap<String, f64>,
) -> Vec<DiscoveredWorktree> {
    let mut by_dir: HashMap<PathBuf, Option<(PathBuf, PathBuf)>> = HashMap::new();
    // Nach Wurzel entdoppelt und sortiert, damit die Reihenfolge nicht von der Hash-Tabelle abhängt.
    let mut roots: BTreeMap<String, (PathBuf, PathBuf)> = BTreeMap::new();
    for key in touched.keys() {
        let file = native_path(key);
        let Some(dir) = file.parent() else {
            continue;
        };
        let found = by_dir
            .entry(dir.to_path_buf())
            .or_insert_with(|| linked_worktree_of(&file))
            .clone();
        if let Some((root, main)) = found {
            roots.entry(normalized_dir(&root)).or_insert((root, main));
        }
    }
    let mut owners: HashMap<String, Option<(u32, Option<String>)>> = HashMap::new();
    let mut discovered: Vec<DiscoveredWorktree> = Vec::new();
    for (root, main) in roots.into_values() {
        let owner = owners
            .entry(normalized_dir(&main))
            .or_insert_with(|| owner_of(repositories, &main))
            .clone();
        if let Some((position, inner)) = owner {
            discovered.push(DiscoveredWorktree {
                position,
                inner,
                path: root,
            });
        }
    }
    discovered
}

/// Das Repository der Session (oder sein inneres), dessen Haupt-Checkout `main` ist. App-Worktrees
/// zählen nicht: sie sind verknüpfte Arbeitsbäume ihres Repositorys, aber keine Ticket-Worktrees.
fn owner_of(repositories: &[SessionRepository], main: &Path) -> Option<(u32, Option<String>)> {
    for (index, repository) in repositories.iter().enumerate() {
        let Ok(position) = u32::try_from(index) else {
            continue;
        };
        match repository.checkout {
            RepositoryCheckout::AppWorktree { .. } => continue,
            RepositoryCheckout::Main => {
                if same_dir(main, &repository.repository_path) {
                    return Some((position, None));
                }
            }
            RepositoryCheckout::Folder => {}
        }
        for name in inner_repositories(&repository.repository_path) {
            if same_dir(main, &repository.repository_path.join(&name)) {
                return Some((position, Some(name)));
            }
        }
    }
    None
}

/// `(base_commit, base_ref)` eines Ticket-Worktrees: die Abzweigung vom Standard-Branch, damit die
/// Changes den ganzen Branch zeigen, egal welche Session daran gearbeitet hat. Ohne Standard-Branch
/// gilt ersatzweise der ausgecheckte Stand des Haupt-Checkouts.
pub fn ticket_base(
    repository: &SessionRepository,
    worktree: &TicketWorktree,
) -> Result<(String, String), CommandError> {
    if let Some(branch) = git::default_branch(&repository.repository_path)? {
        let reference = format!("refs/heads/{branch}");
        let commit = git::merge_base(&worktree.path, HEAD, &reference)?;
        return Ok((commit, branch));
    }
    let (reference, main_commit) = read_base(&repository.repository_path)?;
    let commit = git::merge_base(&worktree.path, HEAD, &main_commit)?;
    Ok((commit, reference))
}

/// Wie `ticket_base`, aber gemessen am Branch, von dem der Worktree abgezweigt wurde (ADR 094, O1): `branch`,
/// sonst der ausgecheckte des Haupt-Checkouts. Gibt es `refs/remotes/origin/<Branch>`, ist die Basis die
/// Abzweigung davon; sonst, auch bei losgelöstem HEAD, gilt `ticket_base`.
pub fn ticket_base_from(
    repository: &SessionRepository,
    worktree: &TicketWorktree,
    branch: Option<&str>,
) -> Result<(String, String), CommandError> {
    let branch = match branch {
        Some(branch) => Some(branch.to_owned()),
        None => git::head_branch(&repository.repository_path)?,
    };
    if let Some(branch) = branch
        && git::origin_branch_exists(&repository.repository_path, &branch)?
    {
        let reference = format!("refs/remotes/origin/{branch}");
        let commit = git::merge_base(&worktree.path, HEAD, &reference)?;
        return Ok((commit, branch));
    }
    ticket_base(repository, worktree)
}

/// Gleicher Ordner ohne Rücksicht auf Groß/Klein, Schrägstrich-Richtung und abschließenden Trenner:
/// Git nennt unter Windows `C:/Users/...`, die Session kennt `C:\Users\...`. Stimmen die Schreibweisen
/// nicht überein, entscheidet das Dateisystem: ein Kurzname (`RUNNER~1`) oder ein Link meint denselben Ordner
/// wie der Pfad, den Git schreibt.
pub(crate) fn same_dir(first: &Path, second: &Path) -> bool {
    normalized_dir(first) == normalized_dir(second)
        || matches!(
            (fs::canonicalize(first), fs::canonicalize(second)),
            (Ok(first), Ok(second)) if first == second
        )
}

pub fn normalized_dir(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

pub fn is_folder_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
}

/// `C:\Users\x\develop` → `//c/Users/x/develop` und `/home/x/develop` → `//home/x/develop`, die
/// Pfadschreibweise der Claude-Freigaben: ein einzelnes `/` am Anfang gilt dort als relativ.
fn rule_path(dir: &Path) -> String {
    let slashed = dir.to_string_lossy().replace('\\', "/");
    let mut characters = slashed.chars();
    match (characters.next(), characters.next()) {
        (Some(drive), Some(':')) if drive.is_ascii_alphabetic() => {
            // Ohne das Kürzen hätte der Laufwerksstamm `C:\` einen doppelten Schrägstrich im Muster.
            let rest = characters.as_str().trim_end_matches('/');
            format!("//{}{rest}", drive.to_ascii_lowercase())
        }
        _ if slashed.starts_with('/') && !slashed.starts_with("//") => format!("/{slashed}"),
        _ => slashed,
    }
}

/// `(base_ref, base_commit)`: der ausgecheckte Branch — bei losgelöstem HEAD die Commit-ID — und
/// dessen Commit-ID.
fn read_base(repository: &Path) -> Result<(String, String), CommandError> {
    let commit = git::head_commit(repository)?;
    let reference = git::head_branch(repository)?.unwrap_or_else(|| commit.clone());
    Ok((reference, commit))
}

/// Stellt einem Git-Fehler den Namen des Repositorys voran; andere Fehler bleiben, wie sie sind.
fn prefixed(repository_name: &str, error: CommandError) -> CommandError {
    match error {
        CommandError::Git(message) => CommandError::Git(format!("{repository_name}: {message}")),
        other => other,
    }
}

#[cfg(all(test, unix))]
mod same_dir_tests {
    use super::*;

    #[test]
    fn a_linked_worktree_belongs_to_a_repository_known_by_another_spelling_of_its_path() {
        let base =
            std::env::temp_dir().join(format!("verwalter-same-dir-{}", uuid::Uuid::new_v4()));
        let real = base.join("real");
        let repository = real.join("repo");
        let worktree = base.join("wt");
        fs::create_dir_all(&repository).expect("Repository");
        fs::create_dir_all(&worktree).expect("Arbeitsbaum");
        // Wie ein Kurzname unter Windows: die Session kennt den Ordner über einen Link, Git schreibt den echten Pfad.
        std::os::unix::fs::symlink(&real, base.join("link")).expect("Link");
        fs::write(
            worktree.join(".git"),
            format!("gitdir: {}/.git/worktrees/wt\n", repository.display()),
        )
        .expect("gitdir");
        let file = worktree.join("neu.txt");
        let repositories = vec![SessionRepository {
            name: "repo".to_owned(),
            repository_path: base.join("link").join("repo"),
            base_ref: "main".to_owned(),
            base_commit: String::new(),
            checkout: RepositoryCheckout::Main,
        }];
        let touched = HashMap::from([(file.to_string_lossy().into_owned(), 1.0)]);
        let found = discover(&repositories, &touched);
        fs::remove_dir_all(&base).ok();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].position, 0);
    }
}
