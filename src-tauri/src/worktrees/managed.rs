//! Worktrees des Vorhabens (ADR 093): Anlegen von `origin/<Basis>` ohne Upstream, Zustand, Freigeben
//! nach E3 und Bestand. Git und Dateisystem, kein Tauri und keine Datenbank.
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::model::WorktreeState;
use super::space::{SpaceReading, dir_size};
use super::{IN_REPOSITORY_DIR, TICKET_WORKTREE_INFIX, is_folder_character, worktree_name_of};
use crate::error::CommandError;
use crate::git::model::GitBranch;
use crate::git::{self, WorktreeEntry};
use crate::implementation::command::{self as command_run, Ended, split_words};
use crate::settings::model::WorktreeLocation;

/// Der Remote, von dem Worktrees ausgehen und gegen den sie geprüft werden.
const ORIGIN: &str = "origin";
/// Zeitlimit des Einrichtungsbefehls (D6).
const SETUP_LIMIT: Duration = Duration::from_secs(15 * 60);
/// So viele letzte Zeilen nennt der Fehler eines gescheiterten Einrichtens.
const SETUP_TAIL_LINES: usize = 20;
/// So viele Dateien und Commits nennt `NotSafe` (je höchstens).
pub const LISTED_LINES: usize = 20;
/// So viele Commits der Basis geht die Squash-Erkennung durch.
// ponytail: eine Basis, die seit dem Abzweig mehr als 1000 Commits bekam, erkennt ein Squash nicht
// mehr; der Worktree gilt dann als nicht gemergt, nie fälschlich als gemergt.
const SQUASH_SEARCH_COMMITS: usize = 1000;

/// Woher der Branch eines neuen Worktrees kommt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchSource {
    /// Neu von `origin/<Basis>`, ohne Upstream.
    NewFromBase,
    /// Der Branch bestand lokal und ist nun ausgecheckt.
    ExistingLocal,
    /// Nur `origin/<Branch>` bestand; der lokale Branch folgt ihm.
    FromOrigin,
}

/// Was der Einrichtungsbefehl tat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setup {
    NoCommand,
    Ran {
        command: String,
        seconds: u64,
    },
    /// Der Worktree steht trotzdem; `message` nennt Ordner, Exit und die letzten Zeilen.
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone)]
pub struct CreateSpec<'a> {
    /// Haupt-Checkout oder inneres Repository, in dem Git läuft.
    pub repository: &'a Path,
    pub branch: &'a str,
    /// Basis-Branch ohne `origin/`; ohne Angabe der ausgecheckte Branch des Haupt-Checkouts.
    pub base: Option<&'a str>,
    pub need_bytes: u64,
    /// Der Einrichtungsbefehl des Repositorys.
    pub setup: Option<&'a str>,
    /// Wo der Ordner liegt (Einstellung „Ablage der Worktrees“).
    pub location: WorktreeLocation,
}

#[derive(Debug, Clone)]
pub struct Created {
    pub path: PathBuf,
    pub source: BranchSource,
    /// Die Basis, von der der Branch ausging; `None` bei einem vorhandenen Branch.
    pub base: Option<String>,
    pub free_bytes: u64,
    pub need_bytes: u64,
    pub setup: Setup,
}

/// Warum das Anlegen nichts anlegte.
#[derive(Debug)]
pub enum CreateFailure {
    NoSpace {
        need_bytes: u64,
        free_bytes: u64,
        volume: String,
        parent: PathBuf,
    },
    Other(CommandError),
}

impl From<CommandError> for CreateFailure {
    fn from(error: CommandError) -> Self {
        CreateFailure::Other(error)
    }
}

/// Im Repository `<Repository>/.worktrees/<Branch, „/“ durch „-“>`, neben ihm
/// `<Elternordner>/<Ordnername des Repositorys>-wt-<…>`. Erlaubt sind nur Zeichen nach
/// `is_folder_character`, an denen der Agent den Ordner im Text wiedererkennt.
pub fn folder_for(
    repository: &Path,
    branch: &str,
    location: WorktreeLocation,
) -> Result<PathBuf, CommandError> {
    git::check_branch_name(repository, branch)?;
    let suffix = branch.replace('/', "-");
    if suffix.is_empty() || !suffix.chars().all(is_folder_character) {
        return Err(CommandError::Worktree(format!(
            "„{branch}“ geht nicht als Ordnername — nur Buchstaben, Ziffern, - _ . und /."
        )));
    }
    if location == WorktreeLocation::InRepository {
        return Ok(repository.join(IN_REPOSITORY_DIR).join(suffix));
    }
    let (Some(parent), Some(name)) = (repository.parent(), repository.file_name()) else {
        return Err(CommandError::Worktree(format!(
            "Ungültiger Ordner {}",
            repository.display()
        )));
    };
    Ok(parent.join(format!(
        "{}{TICKET_WORKTREE_INFIX}{suffix}",
        name.to_string_lossy()
    )))
}

/// Die Ordner, an denen ein Worktree dieses Branches liegen kann: der nach `folder_for` der aktuellen
/// Ablage zuerst, dann der der anderen. Die Ablage gilt nur für neue Worktrees; ein schon angelegter
/// bleibt, wo er ist.
pub fn folders_for(
    repository: &Path,
    branch: &str,
    location: WorktreeLocation,
) -> Result<Vec<PathBuf>, CommandError> {
    let other = match location {
        WorktreeLocation::InRepository => WorktreeLocation::BesideRepository,
        WorktreeLocation::BesideRepository => WorktreeLocation::InRepository,
    };
    Ok(vec![
        folder_for(repository, branch, location)?,
        folder_for(repository, branch, other)?,
    ])
}

/// Die Basis: die genannte, sonst der ausgecheckte Branch des Haupt-Checkouts, bei losgelöstem HEAD
/// der Standard-Branch (D5).
pub fn resolve_base(repository: &Path, base: Option<&str>) -> Result<String, CommandError> {
    if let Some(base) = base.map(str::trim).filter(|base: &&str| !base.is_empty()) {
        return Ok(base.strip_prefix("origin/").unwrap_or(base).to_owned());
    }
    if let Some(branch) = git::head_branch(repository)? {
        return Ok(branch);
    }
    git::default_branch(repository)?.ok_or_else(|| {
        CommandError::Worktree("Es gibt keinen Basis-Branch: nenne ihn mit base.".to_owned())
    })
}

/// Die `origin/*`-Branches aus der Liste der Branches, sortiert und ohne Doppelte; `origin/HEAD` kennt
/// `git::status::branches` schon nicht mehr. Lokale Branches und andere Remotes fehlen.
pub fn origin_bases(branches: &[GitBranch]) -> Vec<String> {
    let prefix = format!("{ORIGIN}/");
    let mut bases: Vec<String> = branches
        .iter()
        .filter(|branch: &&GitBranch| branch.remote && branch.name.starts_with(&prefix))
        .map(|branch: &GitBranch| branch.name.clone())
        .collect();
    bases.sort();
    bases.dedup();
    bases
}

fn origin_ref(branch: &str) -> String {
    format!("refs/remotes/{ORIGIN}/{branch}")
}

/// Legt den Worktree an (Schritte 1 bis 7 des Vertrags, ohne Datenbank). Bei zu wenig Platz oder einem
/// Fehler vor dem Anlegen entsteht nichts. Scheitert nur das Einrichten, steht der Worktree, und
/// `Created::setup` sagt es.
///
/// `free_space` liefert `(frei, gesamt, Kennung)` des Dateisystems zu einem Ordner; Tests speisen es ein.
pub fn create(
    spec: &CreateSpec<'_>,
    free_space: &dyn Fn(&Path) -> io::Result<SpaceReading>,
) -> Result<Created, CreateFailure> {
    let path = folder_for(spec.repository, spec.branch, spec.location)?;
    if path.exists() {
        return Err(
            CommandError::Worktree(format!("Der Ordner {} ist belegt.", path.display())).into(),
        );
    }
    if !git::remotes(spec.repository)?
        .iter()
        .any(|remote: &String| remote == ORIGIN)
    {
        return Err(CommandError::Worktree(format!(
            "{} hat keinen Remote „{ORIGIN}“: Ein Worktree geht von origin/<Basis> aus.",
            spec.repository.display()
        ))
        .into());
    }
    git::fetch_origin(spec.repository)?;
    // `space::` misst am nächsten vorhandenen Elternordner: vor dem ersten Worktree ist das das Repository.
    let parent = path.parent().unwrap_or(spec.repository).to_path_buf();
    let (free_bytes, _, volume) = free_space(&parent).map_err(CommandError::from)?;
    if free_bytes < spec.need_bytes {
        return Err(CreateFailure::NoSpace {
            need_bytes: spec.need_bytes,
            free_bytes,
            volume,
            parent,
        });
    }
    if spec.location == WorktreeLocation::InRepository {
        exclude_in_repository(spec.repository)?;
    }
    let (source, base) = add(spec, &path)?;
    let setup = setup(spec.setup, &path);
    Ok(Created {
        path,
        source,
        base,
        free_bytes,
        need_bytes: spec.need_bytes,
        setup,
    })
}

/// Trägt `/.worktrees/` in `<git-common-dir>/info/exclude` ein, wenn es dort fehlt: Der Haupt-Checkout
/// bleibt sauber, und die `.gitignore` eines fremden Repositorys bleibt unberührt.
fn exclude_in_repository(repository: &Path) -> Result<(), CommandError> {
    let file = git::common_dir(repository)?.join("info").join("exclude");
    let line = format!("/{IN_REPOSITORY_DIR}/");
    // Als Bytes: Die Datei gehört dem Nutzer und muss nicht UTF-8 sein. Nur eine fehlende Datei gilt als leer.
    let text = match std::fs::read(&file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error.into()),
    };
    if text
        .split(|byte: &u8| *byte == b'\n')
        .any(|existing: &[u8]| existing.trim_ascii() == line.as_bytes())
    {
        return Ok(());
    }
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    // Anhängen, nie neu schreiben: Der Inhalt des Nutzers bleibt Byte für Byte erhalten.
    let mut append = Vec::new();
    if text.last().is_some_and(|byte: &u8| *byte != b'\n') {
        append.push(b'\n');
    }
    append.extend_from_slice(line.as_bytes());
    append.push(b'\n');
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)?
        .write_all(&append)?;
    Ok(())
}

/// Schritt 5: `git worktree add` in einer der drei Formen.
fn add(spec: &CreateSpec<'_>, path: &Path) -> Result<(BranchSource, Option<String>), CommandError> {
    let (repository, branch) = (spec.repository, spec.branch);
    if git::branch_exists(repository, branch)? {
        git::worktree_add_existing(repository, path, branch)?;
        return Ok((BranchSource::ExistingLocal, None));
    }
    if git::ref_exists(repository, &origin_ref(branch))? {
        git::worktree_add_new(repository, path, branch, &format!("{ORIGIN}/{branch}"))?;
        return Ok((BranchSource::FromOrigin, None));
    }
    let base = resolve_base(repository, spec.base)?;
    if !git::ref_exists(repository, &origin_ref(&base))? {
        return Err(CommandError::Worktree(format!(
            "Die Basis {ORIGIN}/{base} gibt es nicht."
        )));
    }
    git::worktree_add_no_track(repository, path, branch, &format!("{ORIGIN}/{base}"))?;
    Ok((BranchSource::NewFromBase, Some(base)))
}

/// Schritt 7, wenn für das Repository ein Befehl eingestellt ist.
pub fn setup(command: Option<&str>, path: &Path) -> Setup {
    match command
        .map(str::trim)
        .filter(|text: &&str| !text.is_empty())
    {
        None => Setup::NoCommand,
        Some(command) => run_setup(command, path),
    }
}

/// Schritt 7: der Befehl im neuen Ordner, ohne Shell, mit Zeitlimit.
fn run_setup(command: &str, path: &Path) -> Setup {
    let started = Instant::now();
    let stop = AtomicBool::new(false);
    let mut tail: Vec<String> = Vec::new();
    let ended = command_run::run(
        &[split_words(command)],
        path,
        SETUP_LIMIT,
        &stop,
        &mut |_, lines: &[String]| tail = lines.to_vec(),
    );
    match ended {
        Ended::Success { .. } => Setup::Ran {
            command: command.to_owned(),
            seconds: started.elapsed().as_secs(),
        },
        Ended::Failed { reason } => {
            let start = tail.len().saturating_sub(SETUP_TAIL_LINES);
            Setup::Failed {
                message: format!(
                    "Einrichten gescheitert in {}: {reason}. Der Worktree steht. Letzte Zeilen:\n{}",
                    path.display(),
                    tail[start..].join("\n")
                ),
            }
        }
    }
}

/// Der Zustand eines Worktrees (Vertrag, „Zustand“). Mit `fetch` holt Git vorher `origin`; scheitert das,
/// sind `pushed` und `merged` falsch. Ein Git-Fehler macht den Zustand ungünstiger, nie günstiger: eine
/// unlesbare Statusliste zählt als eine geänderte Datei, ein unlesbarer Zählstand als ein Commit.
///
/// `base` ist die Basis ohne `origin/`; ohne sie gilt der ausgecheckte Branch des Haupt-Checkouts
/// `repository`.
pub fn state(
    repository: &Path,
    path: &Path,
    branch: &str,
    base: Option<&str>,
    fetch: bool,
) -> WorktreeState {
    if !path.exists() {
        return WorktreeState {
            missing: true,
            ..WorktreeState::default()
        };
    }
    let fetched = !fetch || git::fetch_origin(repository).is_ok();
    let dirty_files = git::status_porcelain(path).map_or(1, |lines: Vec<String>| {
        u32::try_from(lines.len()).unwrap_or(u32::MAX)
    });
    let base = resolve_base(repository, base).ok();
    let base_ref = base.as_deref().map(|base: &str| format!("{ORIGIN}/{base}"));
    let has_base = base
        .as_deref()
        .is_some_and(|base: &str| git::ref_exists(path, &origin_ref(base)).unwrap_or(false));
    let on_origin = git::ref_exists(path, &origin_ref(branch)).unwrap_or(false);
    let unpushed_commits = if on_origin {
        git::count_commits(path, &format!("{ORIGIN}/{branch}..HEAD"))
    } else if let (true, Some(base_ref)) = (has_base, &base_ref) {
        git::count_commits(path, &format!("{base_ref}..HEAD"))
    } else {
        git::count_commits_on_no_remote(path)
    }
    .unwrap_or(1);
    let merged = fetched
        && has_base
        && base_ref
            .as_deref()
            .is_some_and(|base_ref: &str| is_merged(path, base_ref));
    // Was `origin/<Basis>` schon enthält, ist nicht in Gefahr: ein gesquashter Branch, dessen
    // Remote-Branch der Merge gelöscht hat, zählt sonst alle seine Commits als nicht gepusht.
    let unpushed_commits = if merged { 0 } else { unpushed_commits };
    let pushed = fetched && on_origin && unpushed_commits == 0;
    WorktreeState {
        missing: false,
        dirty_files,
        unpushed_commits,
        pushed,
        merged,
    }
}

/// HEAD steckt in `base_ref`, oder der Gesamtdiff seit dem Abzweig gleicht (Patch-ID) einem Commit
/// dort: ein Squash-Merge.
fn is_merged(path: &Path, base_ref: &str) -> bool {
    if git::is_ancestor(path, "HEAD", base_ref).unwrap_or(false) {
        return true;
    }
    let Ok(fork) = git::merge_base(path, "HEAD", base_ref) else {
        return false;
    };
    let Ok(Some(mine)) = git::range_patch_id(path, &fork, "HEAD") else {
        return false;
    };
    git::commit_patch_ids(path, &format!("{fork}..{base_ref}"), SQUASH_SEARCH_COMMITS)
        .is_ok_and(|theirs| theirs.contains(&mine))
}

/// Was das Freigeben tat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Released {
    Deleted {
        branch_deleted: bool,
        /// Die Größe des Ordners vor dem Löschen; `None`, wenn er fehlte.
        freed_bytes: Option<u64>,
    },
    NotSafe {
        reason: String,
        files: Vec<String>,
        commits: Vec<String>,
    },
}

/// Gibt den Worktree frei (Vertrag, „Freigeben“): Vor der Prüfung holt Git `origin`. Ist er nicht sicher
/// und `force` falsch, geschieht nichts und `NotSafe` nennt Dateien und nicht gepushte Commits. Sonst
/// wird gelöscht (`git worktree remove`, nötigenfalls `--force` für Ignoriertes, danach `prune`), den
/// lokalen Branch nimmt nur ein gemergter Worktree ohne `force` mit (`branch -D`). Ohne `force` prüft
/// `remove_folder` den Ordner neu, bevor es nach einem gescheiterten `remove` zu `--force` greift.
pub fn release(
    repository: &Path,
    path: &Path,
    branch: &str,
    base: Option<&str>,
    force: bool,
) -> Result<Released, CommandError> {
    let current = state(repository, path, branch, base, true);
    delete_checked(repository, path, branch, base, force, &current)
}

/// Der Teil von `release` nach der Prüfung: `current` ist der Zustand, den `state` gemessen hat.
fn delete_checked(
    repository: &Path,
    path: &Path,
    branch: &str,
    base: Option<&str>,
    force: bool,
    current: &WorktreeState,
) -> Result<Released, CommandError> {
    if current.missing {
        let _ = git::worktree_prune(repository);
        return Ok(Released::Deleted {
            branch_deleted: false,
            freed_bytes: None,
        });
    }
    if !force && !current.is_safe() {
        return Ok(not_safe(path, branch, base, repository, current));
    }
    // Die Messung kann Minuten dauern; was in der Zeit hineingeschrieben wird, fängt `remove_folder` ab.
    let freed = dir_size(path);
    if !remove_folder(repository, path, force)? {
        let now = state(repository, path, branch, base, false);
        return Ok(not_safe(path, branch, base, repository, &now));
    }
    let branch_deleted =
        !force && current.merged && git::delete_branch(repository, branch, true).is_ok();
    Ok(Released::Deleted {
        branch_deleted,
        freed_bytes: Some(freed),
    })
}

/// `git worktree remove`, bei einem Rest `--force`, bei einem Rest auch dann (Windows, zu langer Pfad)
/// der Ordner selbst; danach `prune`. Ohne `force` gilt der Rückfall nur für einen sauberen Ordner:
/// Ist er nach dem gescheiterten `remove` schmutzig (jemand schrieb nach der Prüfung hinein),
/// bleibt er stehen und das Ergebnis ist `false`. `true` heißt gelöscht.
fn remove_folder(repository: &Path, path: &Path, force: bool) -> Result<bool, CommandError> {
    let removed = if force {
        git::worktree_remove_force(repository, path)
    } else {
        git::worktree_remove(repository, path)
    };
    if removed.is_err() && path.exists() {
        if !force
            && git::status_porcelain(path).map_or(true, |lines: Vec<String>| !lines.is_empty())
        {
            return Ok(false);
        }
        if !force && git::worktree_remove_force(repository, path).is_ok() {
            git::worktree_prune(repository)?;
            return Ok(true);
        }
        if path.exists() {
            std::fs::remove_dir_all(path)?;
        }
    }
    git::worktree_prune(repository)?;
    if path.exists() {
        return Err(CommandError::Worktree(format!(
            "Der Ordner {} ließ sich nicht löschen.",
            path.display()
        )));
    }
    Ok(true)
}

fn not_safe(
    path: &Path,
    branch: &str,
    base: Option<&str>,
    repository: &Path,
    state: &WorktreeState,
) -> Released {
    let mut files = git::status_porcelain(path).unwrap_or_default();
    files.truncate(LISTED_LINES);
    let base = resolve_base(repository, base).ok();
    let range = if git::ref_exists(path, &origin_ref(branch)).unwrap_or(false) {
        Some(format!("{ORIGIN}/{branch}..HEAD"))
    } else {
        base.map(|base: String| format!("{ORIGIN}/{base}..HEAD"))
    };
    let commits = range
        .and_then(|range: String| git::log_oneline(path, &range, LISTED_LINES).ok())
        .unwrap_or_default();
    let mut parts: Vec<String> = Vec::new();
    if state.dirty_files > 0 {
        parts.push(super::counted(
            state.dirty_files,
            "ungesicherte Datei",
            "ungesicherte Dateien",
        ));
    }
    if state.unpushed_commits > 0 {
        parts.push(format!(
            "{} nicht gepusht",
            super::counted(state.unpushed_commits, "Commit", "Commits")
        ));
    }
    if parts.is_empty() {
        parts.push("der Branch ist weder gepusht noch gemergt".to_owned());
    }
    Released::NotSafe {
        reason: format!("Nicht sicher: {}.", parts.join(", ")),
        files,
        commits,
    }
}

/// Dateien und nicht gepushte Commits für die Karte „Worktree freigeben?“, je höchstens `LISTED_LINES`
/// Zeilen (wie `NotSafe`).
pub fn unsafe_lists(
    repository: &Path,
    path: &Path,
    branch: &str,
    base: Option<&str>,
    state: &WorktreeState,
) -> (Vec<String>, Vec<String>) {
    match not_safe(path, branch, base, repository, state) {
        Released::NotSafe { files, commits, .. } => (files, commits),
        Released::Deleted { .. } => (Vec::new(), Vec::new()),
    }
}

/// Die Ordner des Repositorys, die Git als Worktree führt und die dem Namen nach dazugehören
/// (`worktree_name_of`: `-wt-` daneben oder `.worktrees/` darin): der Bestand, bevor der Verwalter ihn
/// kennt (ohne den Haupt-Checkout selbst). Scheitert Git, keine.
pub fn wt_folders(repository: &Path) -> Vec<WorktreeEntry> {
    let Ok(entries) = git::worktree_list(repository) else {
        return Vec::new();
    };
    entries
        .into_iter()
        .filter(|entry: &WorktreeEntry| {
            !super::same_repository(&entry.path, repository)
                && worktree_name_of(repository, &entry.path).is_some()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{Fixture, commit_file, fixture, git, git_succeeds, plenty};
    use super::*;

    fn branch(name: &str, remote: bool) -> GitBranch {
        GitBranch {
            name: name.to_owned(),
            remote,
            current: false,
            worktree: None,
        }
    }

    #[test]
    fn the_bases_are_the_sorted_origin_branches_only() {
        let branches = [
            branch("dev", false),
            branch("origin/main", true),
            branch("upstream/dev", true),
            branch("origin/dev", true),
            branch("origin/dev", true),
            branch("origin/feat/x", true),
        ];
        assert_eq!(
            origin_bases(&branches),
            ["origin/dev", "origin/feat/x", "origin/main"]
        );
        assert!(origin_bases(&[branch("dev", false)]).is_empty());
    }

    fn spec<'a>(fixture: &'a Fixture, branch: &'a str) -> CreateSpec<'a> {
        CreateSpec {
            repository: &fixture.repo,
            branch,
            base: None,
            need_bytes: 0,
            setup: None,
            location: WorktreeLocation::BesideRepository,
        }
    }

    fn created(fixture: &Fixture, branch: &str) -> Created {
        create(&spec(fixture, branch), &plenty).expect("angelegt")
    }

    fn released(fixture: &Fixture, made: &Created, branch: &str, force: bool) -> Released {
        release(
            &fixture.repo,
            &made.path,
            branch,
            made.base.as_deref(),
            force,
        )
        .expect("freigegeben")
    }

    #[test]
    fn a_new_worktree_starts_at_origin_base_without_upstream() {
        let fixture = fixture();
        // Lokal liegt `dev` vor `origin/dev`: der Worktree beginnt trotzdem bei origin/dev.
        let remote_head = git(&fixture.repo, &["rev-parse", "origin/dev"]);
        commit_file(&fixture.repo, "lokal.txt", "x\n");
        let made = created(&fixture, "feat/x");
        assert_eq!(made.source, BranchSource::NewFromBase);
        assert_eq!(made.base.as_deref(), Some("dev"));
        assert_eq!(git(&made.path, &["rev-parse", "HEAD"]), remote_head);
        assert!(!git_succeeds(
            &fixture.repo,
            &["config", "--get", "branch.feat/x.merge"]
        ));
        assert!(made.path.ends_with("repo-wt-feat-x"));
    }

    #[test]
    fn an_existing_branch_is_checked_out_instead_of_created() {
        let fixture = fixture();
        git(&fixture.repo, &["branch", "vorhanden"]);
        let made = created(&fixture, "vorhanden");
        assert_eq!(made.source, BranchSource::ExistingLocal);
        assert_eq!(made.base, None);
        assert_eq!(
            git(&made.path, &["rev-parse", "--abbrev-ref", "HEAD"]),
            "vorhanden"
        );
    }

    #[test]
    fn a_branch_only_on_origin_is_created_from_it() {
        let fixture = fixture();
        git(&fixture.repo, &["push", "-q", "origin", "dev:nur-remote"]);
        let made = created(&fixture, "nur-remote");
        assert_eq!(made.source, BranchSource::FromOrigin);
        assert_eq!(made.base, None);
        assert!(git_succeeds(&made.path, &["rev-parse", "--verify", "HEAD"]));
    }

    #[test]
    fn too_little_space_creates_nothing_and_names_need_and_free() {
        let fixture = fixture();
        let scarce = |_: &Path| {
            Ok((
                3 * super::super::space::GB,
                9 * super::super::space::GB,
                "v".to_owned(),
            ))
        };
        let wanted = CreateSpec {
            need_bytes: 10 * super::super::space::GB,
            ..spec(&fixture, "feat/y")
        };
        let Err(CreateFailure::NoSpace {
            need_bytes,
            free_bytes,
            parent,
            ..
        }) = create(&wanted, &scarce)
        else {
            panic!("Platz reicht nicht erwartet");
        };
        assert_eq!(need_bytes, 10 * super::super::space::GB);
        assert_eq!(free_bytes, 3 * super::super::space::GB);
        assert_eq!(parent, fixture.repo.parent().expect("Eltern"));
        assert!(!parent.join("repo-wt-feat-y").exists());
        assert!(!git_succeeds(
            &fixture.repo,
            &["show-ref", "--verify", "--quiet", "refs/heads/feat/y"]
        ));
        assert_eq!(git(&fixture.repo, &["worktree", "list"]).lines().count(), 1);
    }

    #[test]
    fn a_branch_name_that_is_no_folder_name_is_refused_before_anything_is_created() {
        let fixture = fixture();
        assert!(create(&spec(&fixture, "a?b"), &plenty).is_err());
        assert!(
            folder_for(
                &fixture.repo,
                "feat/ok_1.2",
                WorktreeLocation::BesideRepository
            )
            .is_ok()
        );
    }

    #[test]
    fn a_clean_merged_worktree_is_deleted_with_its_branch() {
        let fixture = fixture();
        let made = created(&fixture, "feat/a");
        commit_file(&made.path, "a.txt", "a\n");
        git(&fixture.repo, &["merge", "-q", "--ff-only", "feat/a"]);
        git(&fixture.repo, &["push", "-q", "origin", "dev"]);
        let outcome = released(&fixture, &made, "feat/a", false);
        assert!(matches!(
            outcome,
            Released::Deleted {
                branch_deleted: true,
                freed_bytes: Some(_)
            }
        ));
        assert!(!made.path.exists());
        assert!(!git::branch_exists(&fixture.repo, "feat/a").expect("Branch"));
    }

    #[test]
    fn a_clean_pushed_worktree_is_deleted_and_its_branch_kept() {
        let fixture = fixture();
        let made = created(&fixture, "feat/b");
        commit_file(&made.path, "b.txt", "b\n");
        git(&made.path, &["push", "-q", "origin", "feat/b"]);
        let outcome = released(&fixture, &made, "feat/b", false);
        assert!(matches!(
            outcome,
            Released::Deleted {
                branch_deleted: false,
                ..
            }
        ));
        assert!(!made.path.exists());
        assert!(git::branch_exists(&fixture.repo, "feat/b").expect("Branch"));
    }

    #[test]
    fn an_unpushed_worktree_is_not_deleted() {
        let fixture = fixture();
        let made = created(&fixture, "feat/c");
        commit_file(&made.path, "c.txt", "c\n");
        let outcome = released(&fixture, &made, "feat/c", false);
        let Released::NotSafe { commits, files, .. } = outcome else {
            panic!("nicht sicher erwartet");
        };
        assert_eq!(commits.len(), 1);
        assert!(files.is_empty());
        assert!(made.path.exists());
    }

    #[test]
    fn unpushed_commits_are_counted_in_the_singular_and_the_plural() {
        let fixture = fixture();
        let made = created(&fixture, "feat/e");
        commit_file(&made.path, "e1.txt", "e\n");
        let Released::NotSafe { reason, .. } = released(&fixture, &made, "feat/e", false) else {
            panic!("nicht sicher erwartet");
        };
        assert!(reason.contains("1 Commit nicht gepusht"), "{reason}");
        commit_file(&made.path, "e2.txt", "e\n");
        let Released::NotSafe { reason, .. } = released(&fixture, &made, "feat/e", false) else {
            panic!("nicht sicher erwartet");
        };
        assert!(reason.contains("2 Commits nicht gepusht"), "{reason}");
    }

    #[test]
    fn a_dirty_worktree_is_not_deleted() {
        let fixture = fixture();
        let made = created(&fixture, "feat/d");
        std::fs::write(made.path.join("neu.txt"), "n\n").expect("Datei");
        let outcome = released(&fixture, &made, "feat/d", false);
        let Released::NotSafe { files, reason, .. } = outcome else {
            panic!("nicht sicher erwartet");
        };
        assert_eq!(files, ["?? neu.txt"]);
        assert!(reason.contains("1 ungesicherte Datei"));
        assert!(!reason.contains("ungesicherte Dateien"));
        assert!(made.path.exists());
    }

    #[test]
    fn a_file_written_after_the_check_keeps_the_worktree_and_the_branch() {
        let fixture = fixture();
        let made = created(&fixture, "feat/late");
        commit_file(&made.path, "l.txt", "l\n");
        git(&made.path, &["push", "-q", "origin", "feat/late"]);
        let checked = state(&fixture.repo, &made.path, "feat/late", Some("dev"), true);
        assert!(checked.is_safe());
        std::fs::write(made.path.join("spaet.txt"), "s\n").expect("Datei");
        let outcome = delete_checked(
            &fixture.repo,
            &made.path,
            "feat/late",
            Some("dev"),
            false,
            &checked,
        )
        .expect("Freigeben");
        let Released::NotSafe { files, .. } = outcome else {
            panic!("nicht sicher erwartet");
        };
        assert_eq!(files, ["?? spaet.txt"]);
        assert!(made.path.join("spaet.txt").exists());
        assert!(git_succeeds(
            &fixture.repo,
            &["rev-parse", "--verify", "-q", "feat/late"]
        ));
    }

    #[test]
    fn a_new_file_counts_although_git_is_configured_to_hide_untracked_files() {
        let fixture = fixture();
        let made = created(&fixture, "feat/hide");
        git(
            &fixture.repo,
            &["config", "status.showUntrackedFiles", "no"],
        );
        std::fs::write(made.path.join("neu.txt"), "n\n").expect("Datei");
        let current = state(&fixture.repo, &made.path, "feat/hide", Some("dev"), true);
        assert_eq!(current.dirty_files, 1);
        assert!(matches!(
            released(&fixture, &made, "feat/hide", false),
            Released::NotSafe { .. }
        ));
        assert!(made.path.join("neu.txt").exists());
    }

    #[test]
    fn a_squash_merged_branch_counts_as_merged() {
        let fixture = fixture();
        let made = created(&fixture, "feat/s");
        commit_file(&made.path, "s1.txt", "eins\n");
        commit_file(&made.path, "s2.txt", "zwei\n");
        git(&fixture.repo, &["merge", "-q", "--squash", "feat/s"]);
        git(&fixture.repo, &["commit", "-q", "-m", "squash"]);
        git(&fixture.repo, &["push", "-q", "origin", "dev"]);
        let before = state(&fixture.repo, &made.path, "feat/s", Some("dev"), true);
        assert!(before.merged);
        assert!(before.is_safe());
        assert!(matches!(
            released(&fixture, &made, "feat/s", false),
            Released::Deleted {
                branch_deleted: true,
                ..
            }
        ));
    }

    #[test]
    fn a_branch_with_other_changes_than_the_squash_does_not_count_as_merged() {
        let fixture = fixture();
        let made = created(&fixture, "feat/t");
        commit_file(&made.path, "t1.txt", "eins\n");
        git(&fixture.repo, &["merge", "-q", "--squash", "feat/t"]);
        git(&fixture.repo, &["commit", "-q", "-m", "squash"]);
        git(&fixture.repo, &["push", "-q", "origin", "dev"]);
        commit_file(&made.path, "t2.txt", "mehr\n");
        let after = state(&fixture.repo, &made.path, "feat/t", Some("dev"), true);
        assert!(!after.merged);
        assert!(!after.is_safe());
    }

    #[test]
    fn force_deletes_and_keeps_the_branch() {
        let fixture = fixture();
        let made = created(&fixture, "feat/f");
        commit_file(&made.path, "f.txt", "f\n");
        std::fs::write(made.path.join("lose.txt"), "l\n").expect("Datei");
        let outcome = released(&fixture, &made, "feat/f", true);
        assert!(matches!(
            outcome,
            Released::Deleted {
                branch_deleted: false,
                ..
            }
        ));
        assert!(!made.path.exists());
        assert!(git::branch_exists(&fixture.repo, "feat/f").expect("Branch"));
    }

    #[test]
    fn an_unreachable_origin_makes_pushed_and_merged_false() {
        let fixture = fixture();
        let made = created(&fixture, "feat/g");
        git(
            &fixture.repo,
            &["remote", "set-url", "origin", "/gibt/es/nicht"],
        );
        let seen = state(&fixture.repo, &made.path, "feat/g", Some("dev"), true);
        // Ohne Fetch gilt der Zustand nicht: ein frischer Worktree wäre sonst „gemergt“.
        assert!(!seen.merged);
        assert!(!seen.pushed);
    }

    #[test]
    fn a_missing_folder_is_reported_as_missing() {
        let fixture = fixture();
        let made = created(&fixture, "feat/h");
        std::fs::remove_dir_all(&made.path).expect("löschen");
        let seen = state(&fixture.repo, &made.path, "feat/h", Some("dev"), false);
        assert!(seen.missing);
        assert!(matches!(
            released(&fixture, &made, "feat/h", false),
            Released::Deleted {
                freed_bytes: None,
                ..
            }
        ));
    }

    #[test]
    fn a_failing_setup_keeps_the_worktree_and_reports_the_output() {
        let fixture = fixture();
        let made = create(
            &CreateSpec {
                setup: Some("git no-such-command"),
                ..spec(&fixture, "feat/i")
            },
            &plenty,
        )
        .expect("angelegt");
        assert!(made.path.exists());
        let Setup::Failed { message } = made.setup else {
            panic!("Einrichten sollte scheitern");
        };
        assert!(message.contains(&made.path.display().to_string()));
        assert!(message.contains("Exit 1"), "{message}");
        assert!(message.contains("no-such-command"), "{message}");
    }

    #[test]
    fn a_working_setup_runs_in_the_new_folder() {
        let fixture = fixture();
        let made = create(
            &CreateSpec {
                setup: Some("git status"),
                ..spec(&fixture, "feat/j")
            },
            &plenty,
        )
        .expect("angelegt");
        assert!(matches!(made.setup, Setup::Ran { .. }));
    }

    #[test]
    fn unmanaged_worktree_folders_are_the_wt_folders_git_lists() {
        let fixture = fixture();
        let made = created(&fixture, "feat/k");
        git(
            &fixture.repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "fremd",
                &fixture
                    .repo
                    .with_file_name("anderer-ordner")
                    .to_string_lossy(),
            ],
        );
        let found = wt_folders(&fixture.repo);
        assert_eq!(found.len(), 1);
        assert!(
            super::super::same_repository(&found[0].path, &made.path),
            "{:?} / {:?}",
            found[0].path,
            made.path
        );
    }
    fn in_repository<'a>(fixture: &'a Fixture, branch: &'a str) -> CreateSpec<'a> {
        CreateSpec {
            location: WorktreeLocation::InRepository,
            ..spec(fixture, branch)
        }
    }

    #[test]
    fn a_new_worktree_lies_in_the_repository_by_default() {
        assert_eq!(WorktreeLocation::default(), WorktreeLocation::InRepository);
        let fixture = fixture();
        let made = create(&in_repository(&fixture, "feat/x"), &plenty).expect("angelegt");
        assert_eq!(
            made.path,
            fixture.repo.join(IN_REPOSITORY_DIR).join("feat-x")
        );
        assert!(git_succeeds(&made.path, &["rev-parse", "--verify", "HEAD"]));
        assert_eq!(
            worktree_name_of(&fixture.repo, &made.path).as_deref(),
            Some("feat-x")
        );
    }

    #[test]
    fn beside_the_repository_keeps_the_wt_folder() {
        let fixture = fixture();
        let made = created(&fixture, "feat/x");
        assert_eq!(
            made.path,
            fixture.repo.with_file_name("repo-wt-feat-x"),
            "spec() legt neben dem Repository an"
        );
        assert!(!fixture.repo.join(IN_REPOSITORY_DIR).exists());
    }

    #[test]
    fn an_inner_repository_gets_its_own_worktrees_folder() {
        let fixture = fixture();
        let inner = fixture.repo.join("inner");
        std::fs::create_dir_all(&inner).expect("Ordner");
        git(&inner, &["init", "-q", "-b", "dev"]);
        assert_eq!(
            folder_for(&inner, "feat/y", WorktreeLocation::InRepository).expect("Ordner"),
            inner.join(IN_REPOSITORY_DIR).join("feat-y")
        );
        assert_eq!(
            folder_for(&inner, "feat/y", WorktreeLocation::BesideRepository).expect("Ordner"),
            fixture.repo.join("inner-wt-feat-y")
        );
    }

    #[test]
    fn creating_in_the_repository_keeps_the_main_checkout_clean() {
        let fixture = fixture();
        created_in_repository(&fixture, "feat/a");
        assert_eq!(git(&fixture.repo, &["status", "--porcelain"]), "");
        assert!(
            !fixture.repo.join(".gitignore").exists(),
            "die .gitignore des Repositorys bleibt unberührt"
        );
    }

    fn created_in_repository(fixture: &Fixture, branch: &str) -> Created {
        create(&in_repository(fixture, branch), &plenty).expect("angelegt")
    }

    fn exclude_text(fixture: &Fixture) -> String {
        std::fs::read_to_string(fixture.repo.join(".git").join("info").join("exclude"))
            .expect("exclude")
    }

    #[test]
    fn the_exclude_line_is_added_once() {
        let fixture = fixture();
        let exclude = fixture.repo.join(".git").join("info").join("exclude");
        std::fs::create_dir_all(exclude.parent().expect("Ordner")).expect("Ordner");
        std::fs::write(&exclude, "*.log").expect("Datei ohne Zeilenende am Ende");
        created_in_repository(&fixture, "feat/a");
        created_in_repository(&fixture, "feat/b");
        let lines: Vec<String> = exclude_text(&fixture).lines().map(str::to_owned).collect();
        assert_eq!(lines, ["*.log", "/.worktrees/"]);
    }

    #[test]
    fn exclude_keeps_lines_that_are_not_utf8() {
        let fixture = fixture();
        let exclude = fixture.repo.join(".git").join("info").join("exclude");
        std::fs::create_dir_all(exclude.parent().expect("Ordner")).expect("Ordner");
        let before: &[u8] = b"caf\xe9-*.log";
        std::fs::write(&exclude, before).expect("Latin-1-Zeile ohne Zeilenende");
        created_in_repository(&fixture, "feat/a");
        let after = std::fs::read(&exclude).expect("gelesen");
        assert_eq!(after, b"caf\xe9-*.log\n/.worktrees/\n");
    }

    /// Eine nur beschreibbare Datei lässt sich nicht lesen, aber überschreiben: Der alte Code hielt sie für leer.
    #[cfg(unix)]
    #[test]
    fn exclude_reports_a_read_error_instead_of_overwriting() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = fixture();
        let exclude = fixture.repo.join(".git").join("info").join("exclude");
        std::fs::create_dir_all(exclude.parent().expect("Ordner")).expect("Ordner");
        std::fs::write(&exclude, "*.log\n").expect("Muster des Nutzers");
        std::fs::set_permissions(&exclude, std::fs::Permissions::from_mode(0o200)).expect("Rechte");
        if std::fs::read(&exclude).is_ok() {
            return; // als root ist die Datei trotzdem lesbar
        }
        assert!(exclude_in_repository(&fixture.repo).is_err());
        std::fs::set_permissions(&exclude, std::fs::Permissions::from_mode(0o600)).expect("Rechte");
        assert_eq!(std::fs::read(&exclude).expect("gelesen"), b"*.log\n");
    }

    #[test]
    fn the_common_dir_of_a_linked_worktree_is_the_git_dir_of_the_main_checkout() {
        let fixture = fixture();
        let made = created_in_repository(&fixture, "feat/a");
        let common = git::common_dir(&made.path).expect("common dir");
        assert!(
            super::super::same_repository(&common, &fixture.repo.join(".git")),
            "{common:?}"
        );
    }

    #[test]
    fn a_worktree_in_the_repository_is_released_when_safe_and_asked_when_not() {
        let fixture = fixture();
        let clean = created_in_repository(&fixture, "feat/a");
        commit_file(&clean.path, "a.txt", "a\n");
        git(&clean.path, &["push", "-q", "origin", "feat/a"]);
        let outcome = released(&fixture, &clean, "feat/a", false);
        assert!(matches!(outcome, Released::Deleted { .. }), "{outcome:?}");
        assert!(!clean.path.exists());

        let dirty = created_in_repository(&fixture, "feat/b");
        commit_file(&dirty.path, "b.txt", "b\n");
        let outcome = released(&fixture, &dirty, "feat/b", false);
        assert!(matches!(outcome, Released::NotSafe { .. }), "{outcome:?}");
        assert!(dirty.path.exists());
        let outcome = released(&fixture, &dirty, "feat/b", true);
        assert!(matches!(outcome, Released::Deleted { .. }), "{outcome:?}");
        assert!(!dirty.path.exists());
    }

    #[test]
    fn the_space_of_a_worktree_in_the_repository_is_measured_on_its_filesystem() {
        let fixture = fixture();
        let path =
            folder_for(&fixture.repo, "feat/a", WorktreeLocation::InRepository).expect("Ordner");
        assert!(!path.exists() && !path.parent().expect("Eltern").exists());
        let measured = |at: &Path| -> io::Result<SpaceReading> {
            assert_eq!(at, fixture.repo.join(IN_REPOSITORY_DIR));
            super::super::space::free_space(at)
        };
        let made = create(&in_repository(&fixture, "feat/a"), &measured).expect("angelegt");
        let on_repository = super::super::space::free_space(&fixture.repo).expect("Platz");
        assert!(
            made.free_bytes.abs_diff(on_repository.0) < super::super::space::GB,
            "der nächste vorhandene Elternordner von .worktrees ist das Repository"
        );
    }

    #[test]
    fn a_hand_made_worktree_in_the_repository_is_unmanaged() {
        let fixture = fixture();
        let hand = fixture.repo.join(IN_REPOSITORY_DIR).join("hand");
        git(
            &fixture.repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "hand",
                &hand.to_string_lossy(),
            ],
        );
        let found = wt_folders(&fixture.repo);
        assert_eq!(found.len(), 1);
        assert!(super::super::same_repository(&found[0].path, &hand));
        assert_eq!(found[0].branch.as_deref(), Some("hand"));
    }

    #[test]
    fn a_deep_worktree_in_the_repository_is_released() {
        let fixture = fixture();
        let made = created_in_repository(&fixture, "feat/deep");
        // Ignoriert, damit der Worktree sauber bleibt; tiefer als MAX_PATH (260) von Windows.
        let exclude = fixture.repo.join(".git").join("info").join("exclude");
        let mut text = exclude_text(&fixture);
        text.push_str("/deep-tree/\n");
        std::fs::write(exclude, text).expect("exclude");
        let mut deep = made.path.join("deep-tree");
        while deep.to_string_lossy().len() < 300 {
            deep.push("a-folder-name-of-some-length");
        }
        std::fs::create_dir_all(&deep).expect("tiefer Baum");
        std::fs::write(deep.join("file.txt"), "x\n").expect("Datei");
        git(&made.path, &["push", "-q", "origin", "feat/deep"]);
        let outcome = released(&fixture, &made, "feat/deep", false);
        assert!(matches!(outcome, Released::Deleted { .. }), "{outcome:?}");
        assert!(!made.path.exists(), "der Ordner ist weg");
    }
}
