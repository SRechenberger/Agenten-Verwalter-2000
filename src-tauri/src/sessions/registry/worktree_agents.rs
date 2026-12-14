//! Worktrees für Agenten (ADR 093, Lane agenten): die Worktrees des Vorhabens in den Regeln eines Starts, die
//! Werkzeuge `worktree_request`, `worktree_release` und `worktree_list`, das Feld `worktree` im Plan (ein
//! Schreiber je Worktree) und der Worktree einer Station beim Start.
//!
//! Wie in `worktree.rs` sendet hier nichts `worktrees://changed` ohne `app`: Wer mit `app` ändert, ruft
//! `emit_worktrees_changed` und `refresh_worktree_rules`.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, PoisonError};

use serde_json::Value;
use tauri::AppHandle;

use super::worktree::{WorktreeRepository, emit_worktrees_changed, find_repository};
use super::worktree_cards::as_u64;
use super::{Home, Outbox, Session, SessionRegistry, SessionState, retire_idle_process, update};
use crate::agents::event::{AgentEvent, Mode, QuestionKind};
use crate::db::implementations::{
    self as implementation_rows, SessionStationWorktree, StationRow, WorkingStation,
};
use crate::db::worktrees::{self as worktree_rows, WorktreeRow};
use crate::endpoints::Provider;
use crate::error::CommandError;
use crate::implementation::model::{
    ImplementationView, PhaseView, StationInput, StationPatch, StationView, StationWorktree,
    station_label,
};
use crate::implementation::worktree::check_single_writers;
use crate::settings::model::WorktreeLocation;
use crate::worktrees::managed::{self, BranchSource, Setup};
use crate::worktrees::model::{
    ProjectWorktrees, ReleaseOutcome, WorktreeAccess, WorktreeError, WorktreeOrigin, WorktreeView,
};
use crate::worktrees::space::{self, SpaceReading, gb_text};
use crate::worktrees::{
    self, ProjectWorktreeDirs, RepositoryCheckout, SessionRepository, WorktreeScope,
};

/// Nur Sessions eines Vorhabens, die dort keine Station sind, fordern Worktrees an (E4).
pub const ONLY_NON_STATIONS: &str = "Worktrees fordern nur Sessions eines Vorhabens an, die keine \
     Station sind. Eine Station bekommt ihren Worktree aus dem Feld worktree im Plan; frag deinen Master.";
const NO_SPACE_HINT: &str = "Der Nutzer hat einen Aufräumvorschlag im Postfach. Versuche es erneut, \
     wenn er aufgeräumt hat, oder gib einen eigenen Worktree frei (worktree_list).";
/// E3 gilt für jeden Agenten: Ein Worktree, den eine Session in ihrem Zug anfordert, ist erst ab dem nächsten Zug
/// schreibbar; bis zum Neubilden der Regeln sperren ihn die Verbote (neben dem Repository `wt_complement`).
const WRITE_RIGHT: &str = "Schreibrecht: ab deinem nächsten Zug, wenn die Regeln neu gebildet sind, auch mit \
     Claude; bis dahin ist der Ordner gesperrt. Eine Station nur, wenn der Plan ihn im Feld worktree nennt.";
/// Dasselbe mit dem Ort `.worktrees/`.
const WRITE_RIGHT_IN_REPOSITORY: &str = "Schreibrecht: unter .worktrees/ ab deinem nächsten Zug, wenn die Regeln \
     neu gebildet sind, auch mit Claude; bis dahin ist der Ordner gesperrt. Eine Station nur, wenn der Plan ihn im \
     Feld worktree nennt.";
const WAITS_FOR_USER: &str =
    "Der Nutzer entscheidet im Postfach; du bekommst seine Antwort als Nachricht.";
const NOT_SAFE_PREFIX: &str = "Nicht sicher: ";
const IN_SPRINT: &str =
    "worktree: Ein Sprint hat keine Repositories; Worktrees gibt es nur in einem Vorhaben.";

/// Worauf der Start einer Station wartet (ADR 093). Jeder Durchgang der Warteschlange prüft neu
/// (`recheck_station_waits`); bis dahin plant er keinen Countdown für sie.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum StationWait {
    /// Zu wenig Platz für einen neuen Worktree: `parent` ist der Elternordner, auf dessen Dateisystem er entstünde.
    Space {
        project_id: String,
        label: String,
        parent: PathBuf,
        need_bytes: u64,
        free_bytes: u64,
    },
    /// Eine andere Station schreibt gerade im selben Worktree oder startet dort als Schreiber. `folder` ist der
    /// Ordner, auch wenn der Worktree noch nicht angelegt ist.
    Writer {
        project_id: String,
        writer: String,
        folder: String,
    },
}

impl StationWait {
    /// `waitsFor` der Station.
    pub(super) fn text(&self) -> String {
        match self {
            StationWait::Space {
                need_bytes,
                free_bytes,
                ..
            } => format!(
                "wartet auf Platz: Bedarf ≈ {} GB, frei {} GB",
                gb_text(*need_bytes),
                gb_text(*free_bytes)
            ),
            StationWait::Writer { writer, folder, .. } => {
                format!("wartet: {writer} schreibt in {folder}")
            }
        }
    }
}

/// Wie der Start einer Station mit ihrem Worktree weitergeht.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorktreeStart {
    /// Die Station nennt keinen Worktree: Sie schreibt in kein Repository.
    None,
    /// `worktree_id` steht fest; `created`: ein neuer Worktree entstand.
    Ready { created: bool },
    /// Die Station wartet ohne Fehler (`waitsFor`).
    Waits,
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Die Worktrees des Vorhabens der Session für ihre Regeln (`worktrees::session_rules`): die aktiven, der
/// Bestand (Worktree-Ordner, die Git kennt und kein aktiver Worktree dieses Vorhabens ist) und ob die Session
/// eine Station ist. Liest Datenbank und `git worktree list`. Ohne Vorhaben oder bei einem Lesefehler leer:
/// Dann darf die Session keinen Worktree schreiben.
pub(super) fn project_worktree_dirs(
    session: &Session,
    repositories: &[SessionRepository],
) -> ProjectWorktreeDirs {
    let Some(project_id) = session.project_id() else {
        return ProjectWorktreeDirs::default();
    };
    let read = session.database.with(|connection| {
        Ok((
            worktree_rows::active_of_project(connection, project_id)?,
            implementation_rows::station_worktree_of_session(connection, &session.id)?,
        ))
    });
    let Ok((rows, station)) = read else {
        return ProjectWorktreeDirs {
            scope: WorktreeScope::Station(None),
            ..ProjectWorktreeDirs::default()
        };
    };
    let active: Vec<PathBuf> = rows
        .iter()
        .map(|row: &WorktreeRow| PathBuf::from(&row.path))
        .collect();
    let mut unmanaged: Vec<PathBuf> = Vec::new();
    for repository in repositories {
        let folder = &repository.repository_path;
        let mut with_git: Vec<PathBuf> = match repository.checkout {
            RepositoryCheckout::AppWorktree { .. } => continue,
            RepositoryCheckout::Main => vec![folder.clone()],
            RepositoryCheckout::Folder => Vec::new(),
        };
        with_git.extend(
            worktrees::inner_repositories(folder)
                .iter()
                .map(|name: &String| folder.join(name)),
        );
        for repository_path in with_git {
            for entry in managed::wt_folders(&repository_path) {
                let is_active = active
                    .iter()
                    .any(|path: &PathBuf| worktrees::same_repository(path, &entry.path));
                if !is_active {
                    unmanaged.push(entry.path);
                }
            }
        }
    }
    let scope = match station {
        None => WorktreeScope::Free,
        Some(SessionStationWorktree { spec, path }) => WorktreeScope::Station(
            spec.zip(path)
                .map(|(spec, path): (StationWorktree, String)| {
                    (PathBuf::from(path), spec.access())
                }),
        ),
    };
    ProjectWorktreeDirs {
        active,
        unmanaged,
        scope,
    }
}

/// Die Zeilen der Antwort von `worktree_request` nach dem Vertrag. Die letzte richtet sich nach dem Ort des
/// Worktrees (`repository` ist sein Repository), nicht nach der Einstellung: Ein schon angelegter kann in der
/// anderen Ablage liegen.
fn request_answer(
    view: &WorktreeView,
    details: Option<&super::CreateDetails>,
    repository: &Path,
) -> String {
    let mut lines: Vec<String> = vec![format!("Pfad: {}", view.path)];
    match details {
        None => lines.push("Branch: schon angelegt".to_owned()),
        Some(details) => {
            lines.push(match details.source {
                BranchSource::NewFromBase => format!(
                    "Branch: neu von origin/{}",
                    view.base.as_deref().unwrap_or_default()
                ),
                BranchSource::ExistingLocal | BranchSource::FromOrigin => {
                    "Branch: vorhanden, ausgecheckt".to_owned()
                }
            });
            lines.push(match &details.setup {
                Setup::Ran { command, seconds } => format!("Einrichten: {command} · {seconds} s"),
                Setup::NoCommand | Setup::Failed { .. } => {
                    "Einrichten: kein Befehl eingestellt".to_owned()
                }
            });
            lines.push(format!(
                "Platz: {} GB frei, Bedarf ≈ {} GB",
                gb_text(details.free_bytes),
                gb_text(details.need_bytes)
            ));
        }
    }
    let is_inside = Path::new(&view.path).parent().is_some_and(|parent: &Path| {
        worktrees::same_dir(parent, &repository.join(worktrees::IN_REPOSITORY_DIR))
    });
    let write_right = if is_inside {
        WRITE_RIGHT_IN_REPOSITORY
    } else {
        WRITE_RIGHT
    };
    lines.push(write_right.to_owned());
    lines.join("\n")
}

/// Die Rechte-Abfrage einer Nicht-Station für ein Schreibwerkzeug in einem aktiven Worktree ihres Vorhabens
/// beantwortet der Verwalter sofort (`worktrees::may_write_now`, Schreibrecht sofort): Das Ereignis wird zu
/// `SessionToolPermission`, das ohne Kasten mit `allow` antwortet. Alles andere bleibt, wie es ist. Die Ordner
/// kommen frisch aus der Datenbank; ein Lesefehler lässt die Abfrage bei dem Nutzer. Eine Station, der
/// Modus Plan, jeder andere Anbieter als Claude (Codex, Autark und Endpunkt fragen mit eigenen Regeln und
/// Namen) und jeder andere Grund als `workingDir` fragen weiter: `safetyCheck` (sensibler Pfad wie `.git`,
/// `.envrc`, `.cargo`) und `rule` (`ask`-Regel) fragt die Kommandozeile auch mit der Regel des nächsten Starts.
pub(super) fn allow_write_now(
    session: &Session,
    state: &SessionState,
    event: AgentEvent,
) -> AgentEvent {
    let AgentEvent::QuestionAsked {
        request_id,
        question_kind: QuestionKind::Permission,
        tool,
        reason_type,
        input,
        questions,
    } = event
    else {
        return event;
    };
    // Im Modus Plan fragt die Kommandozeile bewusst, auch für erlaubte Pfade: Dort bleibt es dabei.
    let may_write = state.station_of.is_none()
        && state.process_provider == Provider::Claude
        && reason_type.as_deref() == Some("workingDir")
        && state.mode != Mode::Plan
        && session.project_id().is_some_and(|project_id: &str| {
            session
                .database
                .with(|connection| worktree_rows::active_of_project(connection, project_id))
                .is_ok_and(|rows: Vec<WorktreeRow>| {
                    let dirs = ProjectWorktreeDirs {
                        active: rows
                            .iter()
                            .map(|row: &WorktreeRow| PathBuf::from(&row.path))
                            .collect(),
                        ..ProjectWorktreeDirs::default()
                    };
                    worktrees::may_write_now(&dirs, &tool, &input)
                })
        });
    if may_write {
        AgentEvent::SessionToolPermission { request_id, input }
    } else {
        AgentEvent::QuestionAsked {
            request_id,
            question_kind: QuestionKind::Permission,
            questions,
            tool,
            reason_type,
            input,
        }
    }
}

/// Die Antwort von `worktree_release` nach dem Vertrag.
fn release_answer(path: &str, branch: &str, outcome: &ReleaseOutcome) -> String {
    match outcome {
        ReleaseOutcome::Deleted { branch_deleted, .. } => {
            if *branch_deleted {
                format!("Gelöscht: {path}; Branch {branch} gelöscht (gemergt)")
            } else {
                format!("Gelöscht: {path}; Branch {branch} bleibt (nur gepusht)")
            }
        }
        ReleaseOutcome::NotSafe { reason, .. } | ReleaseOutcome::WaitsForUser { reason } => {
            let reason = reason
                .strip_prefix(NOT_SAFE_PREFIX)
                .unwrap_or(reason)
                .trim_end_matches('.');
            format!("Nicht gelöscht: {reason}. {WAITS_FOR_USER}")
        }
    }
}

/// `worktree_list` als Text: je aktiver Worktree eine Zeile, danach Bestand und Platz.
fn list_answer(list: &ProjectWorktrees) -> String {
    let mut lines: Vec<String> = Vec::new();
    if list.worktrees.is_empty() {
        lines.push("Keine Worktrees in diesem Vorhaben.".to_owned());
    }
    for view in &list.worktrees {
        let state = &view.state;
        let mut parts: Vec<String> = vec![format!("Branch {}", view.branch)];
        if let Some(base) = &view.base {
            parts.push(format!("Basis {base}"));
        }
        if state.missing {
            parts.push("Ordner fehlt".to_owned());
        } else {
            parts.push(format!(
                "{} geändert",
                worktrees::counted(state.dirty_files, "Datei", "Dateien")
            ));
            parts.push(format!(
                "{} nicht gepusht",
                worktrees::counted(state.unpushed_commits, "Commit", "Commits")
            ));
            if state.merged {
                parts.push("gemergt".to_owned());
            } else if state.pushed {
                parts.push("gepusht".to_owned());
            }
        }
        if let Some(station) = &view.station {
            parts.push(format!("Station {}", station.label));
        }
        if view.release_requested.is_some() {
            parts.push("Freigabe beim Nutzer".to_owned());
        }
        lines.push(format!(
            "{} ({}): {}",
            view.path,
            view.repository,
            parts.join(", ")
        ));
    }
    for entry in &list.unmanaged {
        lines.push(format!(
            "Bestand, nur lesbar: {} ({})",
            entry.path, entry.repository
        ));
    }
    for disk in &list.disks {
        lines.push(format!(
            "Platz {}: {} GB frei auf {}, Bedarf ≈ {} GB",
            disk.repository,
            gb_text(as_u64(disk.free_bytes)),
            disk.parent,
            gb_text(as_u64(disk.need_bytes))
        ));
    }
    lines.join("\n")
}

/// `folder` liegt in `<repository>/.worktrees/`, dem Ablageordner des Repositorys des Worktrees (`folder` ist
/// `normalized_dir`): Das ist kein Haupt-Checkout, sondern sein Worktree, auch wenn ein äußeres Repository ihn
/// enthält (inneres Repository, E1).
fn is_own_worktrees_folder(repository: &Path, folder: &str) -> bool {
    let own = worktrees::normalized_dir(&repository.join(worktrees::IN_REPOSITORY_DIR));
    folder
        .strip_prefix(&format!("{own}\\"))
        .is_some_and(|name: &str| !name.is_empty() && !name.contains('\\'))
}

/// Der Ablehnungssatz, wenn `folder` in einem Haupt-Checkout läge (Worktree eines inneren Repositorys): Dort
/// darf kein Agent schreiben (ADR 093, „Grenzen“). Der Haupt-Checkout ist das äußerste Repository mit Git, das
/// den Ordner enthält.
fn inside_main_checkout(
    repositories: &[WorktreeRepository],
    repository: &Path,
    name: &str,
    folder: &Path,
) -> Option<String> {
    let folder = worktrees::normalized_dir(folder);
    repositories
        .iter()
        .filter(|candidate: &&WorktreeRepository| {
            candidate.has_git
                && folder.starts_with(&format!("{}\\", worktrees::normalized_dir(&candidate.path)))
                && !is_own_worktrees_folder(repository, &folder)
        })
        .min_by_key(|candidate: &&WorktreeRepository| candidate.path.components().count())
        .map(|main: &WorktreeRepository| {
            format!(
                "Ein Worktree von {name} läge im Haupt-Checkout {}, den kein Agent schreiben darf. Leg ihn \
                 dort von Hand an oder hänge das Repository als eigenes an.",
                main.path.display()
            )
        })
}

impl SessionRegistry {
    pub(super) fn lock_station_waits(&self) -> MutexGuard<'_, HashMap<String, StationWait>> {
        self.station_waits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Das Vorhaben einer Session, der die Worktree-Werkzeuge gehören: Sie gehört zu einem Vorhaben und ist
    /// dort keine Station (E4). Ein Kind-Master im Sprint ist keine Station seines Vorhabens.
    pub fn worktree_tool_project(&self, session_id: &str) -> Option<String> {
        let session = self.get(session_id).ok()?;
        let project_id = session.project_id()?.to_owned();
        if session.lock().station_of.is_some() {
            return None;
        }
        Some(project_id)
    }

    /// `worktree_request` ohne `app`: die Antwort und ob ein Worktree entstand (auch wenn nur das Einrichten
    /// scheiterte). Danach ruft der Aufrufer `emit_worktrees_changed` und `refresh_worktree_rules`.
    pub fn request_worktree_by_tool(
        &self,
        project_id: &str,
        session_id: &str,
        repository: &str,
        branch: &str,
        base: Option<&str>,
        free_space: &dyn Fn(&Path) -> std::io::Result<SpaceReading>,
    ) -> (Result<String, String>, bool) {
        let repositories = self.worktree_repositories(project_id);
        let target = find_repository(&repositories, repository).ok();
        if let Some(target) = target
            && let Ok(folder) = managed::folder_for(&target.path, branch, self.worktree_location())
            && let Some(refusal) =
                inside_main_checkout(&repositories, &target.path, &target.name, &folder)
        {
            return (Err(refusal), false);
        }
        match self.create_worktree_with(
            project_id,
            repository,
            branch,
            base,
            WorktreeOrigin::Tool,
            Some(session_id),
            free_space,
        ) {
            Ok(created) => (
                Ok(request_answer(
                    &created.view,
                    created.details.as_ref(),
                    target.map_or(Path::new(""), |target: &WorktreeRepository| {
                        target.path.as_path()
                    }),
                )),
                created.details.is_some(),
            ),
            Err(error @ WorktreeError::NoSpace { .. }) => {
                (Err(format!("{} {NO_SPACE_HINT}", error.message())), false)
            }
            Err(error @ WorktreeError::SetupFailed { .. }) => (Err(error.message()), true),
            Err(error @ WorktreeError::Other(_)) => (Err(error.message()), false),
        }
    }

    /// `worktree_release` ohne `app`: die Antwort und ob sich etwas änderte (gelöscht oder eine Bitte an den
    /// Nutzer).
    pub fn release_worktree_by_tool(
        &self,
        project_id: &str,
        session_id: &str,
        path: &str,
    ) -> (Result<String, String>, bool) {
        let branch = self
            .database
            .with(|connection| worktree_rows::active_of_project(connection, project_id))
            .ok()
            .and_then(|rows: Vec<WorktreeRow>| {
                rows.into_iter().find(|row: &WorktreeRow| {
                    worktrees::same_repository(Path::new(&row.path), Path::new(path))
                })
            })
            .map(|row: WorktreeRow| row.branch)
            .unwrap_or_default();
        match self.release_worktree(project_id, path, Some(session_id)) {
            Ok(outcome) => (Ok(release_answer(path, &branch, &outcome)), true),
            Err(error) => (Err(error.to_string()), false),
        }
    }

    /// `worktree_list` als Text und als `structuredContent`.
    pub fn list_worktrees_by_tool(&self, project_id: &str) -> Result<(String, Value), String> {
        let list = self
            .worktree_list(project_id)
            .map_err(|error: CommandError| error.to_string())?;
        let structured = serde_json::to_value(&list).unwrap_or(Value::Null);
        Ok((list_answer(&list), structured))
    }

    /// Ein neuer Worktree im Vorhaben (D10): Die Nicht-Stationen schreiben ihn für jeden Agenten ab ihrem nächsten
    /// Zug, neben dem Repository wie unter `.worktrees/`: Die Verbote sperren ihn, bis die Regeln im nächsten Zug
    /// neu gebildet sind. Ruhende Prozesse enden
    /// gleich wie bei `add_repository`, ein laufender am Ende seines Zugs (`stale_rules`).
    pub fn refresh_worktree_rules(&self, app: &AppHandle, project_id: &str) {
        for session in self.project_members(project_id) {
            // Ein Fehler betrifft nur diese Session: Ihr nächster Start bekommt die Regeln trotzdem.
            let _ = update(
                app,
                &session,
                |state: &mut SessionState, outbox: &mut Outbox| {
                    if state.station_of.is_some() || state.process.is_none() {
                        return Ok(());
                    }
                    if state.is_resting() {
                        retire_idle_process(state, outbox);
                    } else {
                        state.stale_rules = true;
                    }
                    Ok(())
                },
            );
        }
    }

    /// Die Felder `worktree` neuer und geänderter Stationen gegen das Vorhaben (ADR 093): `path` ein aktiver
    /// Worktree des Vorhabens, `repository` ein Repository des Vorhabens mit Git und ein gültiger Branch. Ein
    /// Sprint hat keine Repositories (E11). Der Satz nennt das Feld.
    pub fn check_station_worktrees(
        &self,
        home: Home<'_>,
        stations: &[(String, &StationInput)],
        patches: &[StationPatch],
    ) -> Result<(), String> {
        let named: Vec<(String, StationWorktree)> = stations
            .iter()
            .filter_map(|(field, station): &(String, &StationInput)| {
                station
                    .worktree_spec()
                    .map(|spec: StationWorktree| (field.clone(), spec))
            })
            .chain(patches.iter().enumerate().filter_map(
                |(index, patch): (usize, &StationPatch)| {
                    patch
                        .worktree
                        .as_ref()
                        .map(|spec: &StationWorktree| (format!("change[{index}]"), spec.trimmed()))
                },
            ))
            .collect();
        if named.is_empty() {
            return Ok(());
        }
        let Home::Project(project_id) = home else {
            return Err(IN_SPRINT.to_owned());
        };
        let active = self
            .database
            .with(|connection| worktree_rows::active_of_project(connection, project_id))
            .map_err(|error: CommandError| error.to_string())?;
        let repositories = self.worktree_repositories(project_id);
        for (field, spec) in &named {
            if let Some(path) = &spec.path {
                let Some(row) = active.iter().find(|row: &&WorktreeRow| {
                    worktrees::same_repository(Path::new(&row.path), Path::new(path))
                }) else {
                    return Err(format!(
                        "{field}.worktree.path: {path} ist kein aktiver Worktree dieses Vorhabens \
                         (worktree_list)."
                    ));
                };
                let name = repositories
                    .iter()
                    .find(|candidate: &&WorktreeRepository| {
                        worktrees::same_repository(&candidate.path, Path::new(&row.repository_path))
                    })
                    .map_or(
                        row.repository_path.as_str(),
                        |found: &WorktreeRepository| found.name.as_str(),
                    );
                if let Some(refusal) = inside_main_checkout(
                    &repositories,
                    Path::new(&row.repository_path),
                    name,
                    Path::new(path),
                ) {
                    return Err(format!("{field}.worktree.path: {refusal}"));
                }
            }
            if let (Some(repository), Some(branch)) = (&spec.repository, &spec.branch) {
                let target = find_repository(&repositories, repository)
                    .map_err(|error| format!("{field}.worktree.repository: {error}"))?;
                if !target.has_git {
                    return Err(format!(
                        "{field}.worktree.repository: {} hat kein Git; Ordner ohne Git sind ohne \
                         Worktree schreibbar.",
                        target.name
                    ));
                }
                let folder = managed::folder_for(&target.path, branch, self.worktree_location())
                    .map_err(|error| format!("{field}.worktree.branch: {error}"))?;
                if let Some(refusal) =
                    inside_main_checkout(&repositories, &target.path, &target.name, &folder)
                {
                    return Err(format!("{field}.worktree.repository: {refusal}"));
                }
            }
        }
        Ok(())
    }

    /// Ein Schreiber je Worktree über den ganzen Plan (`check_single_writers`), mit den Ordnern aus dem
    /// Vorhaben. Ohne Vorhaben hat keine Station einen Worktree.
    pub fn check_worktree_writers(
        &self,
        home: Home<'_>,
        plan: &[StationRow],
    ) -> Result<(), String> {
        let Home::Project(project_id) = home else {
            return Ok(());
        };
        if plan.iter().all(|row: &StationRow| row.worktree.is_none()) {
            return Ok(());
        }
        let folders = self.folder_lookup(project_id);
        check_single_writers(plan, &|row: &StationRow| folders.folder_of(row))
    }

    fn folder_lookup(&self, project_id: &str) -> FolderLookup {
        FolderLookup {
            active: self
                .database
                .with(|connection| worktree_rows::active_of_project(connection, project_id))
                .unwrap_or_default(),
            repositories: self.worktree_repositories(project_id),
            location: self.worktree_location(),
        }
    }

    /// Die Ablage neuer Worktrees aus der Einstellung; unlesbar gilt der Standard.
    fn worktree_location(&self) -> WorktreeLocation {
        crate::settings::load(&self.database)
            .map(|settings| settings.worktree_location)
            .unwrap_or_default()
    }

    /// Ordner und Warten jeder Station mit Worktree in der Ansicht (`StationView.worktreePath`, `waitsFor`).
    pub(super) fn apply_station_worktrees(
        &self,
        view: &mut ImplementationView,
        rows: &[StationRow],
    ) {
        let waits = self.lock_station_waits().clone();
        let Some(project_id) = view.project_id.clone() else {
            return;
        };
        if rows.iter().all(|row: &StationRow| row.worktree.is_none()) {
            return;
        }
        let folders = self.folder_lookup(&project_id);
        for station in view
            .phases
            .iter_mut()
            .flat_map(|phase: &mut PhaseView| phase.stations.iter_mut())
        {
            let Some(row) = rows.iter().find(|row: &&StationRow| row.id == station.id) else {
                continue;
            };
            station.worktree_path = folders
                .folder_of(row)
                .map(|folder: PathBuf| path_text(&folder));
            if !matches!(
                station.state,
                crate::implementation::model::StationState::Done
                    | crate::implementation::model::StationState::Discarded
            ) {
                station.waits_for = waits.get(&station.id).map(StationWait::text);
            }
        }
    }

    /// Die Stationen eines Vorhabens, die auf Platz warten, als Anzeige („kern-1 · Umsetzung“), für die Karte
    /// „Plattenplatz knapp“ (Lane karten).
    pub fn stations_waiting_for_space(&self, project_id: &str) -> Vec<String> {
        self.lock_station_waits()
            .values()
            .filter_map(|wait: &StationWait| match wait {
                StationWait::Space {
                    project_id: of,
                    label,
                    ..
                } if of == project_id => Some(label.clone()),
                StationWait::Space { .. } | StationWait::Writer { .. } => None,
            })
            .collect()
    }

    /// Prüft jedes Warten neu, vor dem Sammeln eines Durchgangs: Ist Platz frei geworden oder schreibt die
    /// andere Station nicht mehr, endet das Warten, und die Station bekommt wieder einen Countdown. Eine
    /// entfernte Station oder eine aus einer abgebrochenen Umsetzung wartet nicht mehr.
    pub(super) fn recheck_station_waits(&self) {
        self.recheck_station_waits_with(&space::free_space);
    }

    /// `recheck_station_waits` mit dem freien Platz als Parameter (wie `check_disks_with`).
    pub(crate) fn recheck_station_waits_with(
        &self,
        free_space: &dyn Fn(&Path) -> std::io::Result<SpaceReading>,
    ) {
        let waits: Vec<(String, StationWait)> = self
            .lock_station_waits()
            .iter()
            .map(|(id, wait): (&String, &StationWait)| (id.clone(), wait.clone()))
            .collect();
        for (station_id, wait) in waits {
            let may_start = self
                .database
                .with(|connection| implementation_rows::station_may_start(connection, &station_id))
                // Ein Lesefehler lässt das Warten stehen; der nächste Durchgang sieht wieder nach.
                .unwrap_or(true);
            let mut renewed: Option<StationWait> = None;
            let is_over = !may_start
                || match &wait {
                    StationWait::Space {
                        project_id,
                        parent,
                        need_bytes,
                        free_bytes,
                        label,
                    } => free_space(parent).is_ok_and(|(free, _, _): SpaceReading| {
                        // Der Bedarf von jetzt, nicht der beim Warten gemerkte: Der Nutzer kann den
                        // Mindestbedarf inzwischen gesenkt haben.
                        let need = self
                            .current_need(project_id, &station_id)
                            .unwrap_or(*need_bytes);
                        if free >= need {
                            return true;
                        }
                        if need != *need_bytes || free != *free_bytes {
                            renewed = Some(StationWait::Space {
                                project_id: project_id.clone(),
                                label: label.clone(),
                                parent: parent.clone(),
                                need_bytes: need,
                                free_bytes: free,
                            });
                        }
                        false
                    }),
                    StationWait::Writer {
                        project_id, folder, ..
                    } => self
                        .writer_in(project_id, Path::new(folder), &station_id)
                        .is_ok_and(|writer: Option<String>| writer.is_none()),
                };
            if is_over || renewed.is_some() {
                let mut waits = self.lock_station_waits();
                // Nur wenn das Warten seit dem Lesen unverändert ist.
                if waits.get(&station_id) == Some(&wait) {
                    match renewed {
                        Some(renewed) if !is_over => waits.insert(station_id, renewed),
                        _ => waits.remove(&station_id),
                    };
                }
            }
        }
    }

    /// Der Bedarf eines neuen Worktrees für das Repository im Plan der Station, nach den aktuellen Einstellungen
    /// und den jüngsten Größen (D1). `None`, wenn der Plan kein Repository nennt oder etwas nicht zu lesen ist.
    fn current_need(&self, project_id: &str, station_id: &str) -> Option<u64> {
        let spec = self
            .database
            .with(|connection| implementation_rows::station_worktree_spec(connection, station_id))
            .ok()
            .flatten()?;
        let name = spec.repository?;
        let repositories = self.worktree_repositories(project_id);
        let target = find_repository(&repositories, &name).ok()?;
        let settings = crate::settings::load(&self.database).ok()?;
        self.need_bytes(target, &settings).ok()
    }

    /// Vor dem Start einer Station (ADR 093): löst `worktree` auf oder legt ihn an (`origin = plan`,
    /// `created_by` = Master), setzt `worktree_id` und meldet Warten ohne Fehler. `Err` ist ein Startfehler
    /// mit Grund. Nach jedem Anlegen, auch wenn nur das Einrichten scheiterte, folgen `worktrees://changed`
    /// und neue Regeln.
    pub fn prepare_station_worktree(
        &self,
        app: &AppHandle,
        view: &ImplementationView,
        station: &StationView,
    ) -> Result<WorktreeStart, String> {
        let (start, changed) =
            self.prepare_station_worktree_with(view, station, &space::free_space);
        if changed && let Some(project_id) = view.project_id.as_deref() {
            emit_worktrees_changed(app, project_id);
            self.refresh_worktree_rules(app, project_id);
        }
        start
    }

    /// `prepare_station_worktree` ohne `app`: der Start und ob `create_worktree` lief (angelegt, schon da oder
    /// nur das Einrichten gescheitert). Dann ruft der Aufrufer `emit_worktrees_changed` und
    /// `refresh_worktree_rules`.
    pub(crate) fn prepare_station_worktree_with(
        &self,
        view: &ImplementationView,
        station: &StationView,
        free_space: &dyn Fn(&Path) -> std::io::Result<SpaceReading>,
    ) -> (Result<WorktreeStart, String>, bool) {
        let mut changed = false;
        let start = self.prepare_station_worktree_inner(view, station, free_space, &mut changed);
        // Wer wartet oder scheitert, hält keinen Ordner; ein bereiter Start hält ihn bis `release_start`.
        if !matches!(start, Ok(WorktreeStart::Ready { .. })) {
            self.release_worktree_claim(&station.id);
        }
        (start, changed)
    }

    fn prepare_station_worktree_inner(
        &self,
        view: &ImplementationView,
        station: &StationView,
        free_space: &dyn Fn(&Path) -> std::io::Result<SpaceReading>,
        changed: &mut bool,
    ) -> Result<WorktreeStart, String> {
        self.lock_station_waits().remove(&station.id);
        let Some(spec) = station.worktree.as_ref().map(StationWorktree::trimmed) else {
            return Ok(WorktreeStart::None);
        };
        let Some(project_id) = view.project_id.as_deref() else {
            return Err(IN_SPRINT.to_owned());
        };
        let label = station_label(&station.plan_id, &station.stage);
        let lookup = self.folder_lookup(project_id);
        let (existing, folder): (Option<&WorktreeRow>, PathBuf) =
            match (&spec.path, &spec.repository, &spec.branch) {
                (Some(path), _, _) => {
                    let row = lookup
                        .active
                        .iter()
                        .find(|row: &&WorktreeRow| {
                            worktrees::same_repository(Path::new(&row.path), Path::new(path))
                        })
                        .ok_or_else(|| {
                            format!(
                                "worktree.path: {path} ist kein aktiver Worktree dieses Vorhabens."
                            )
                        })?;
                    (Some(row), PathBuf::from(&row.path))
                }
                (None, Some(repository), Some(branch)) => {
                    let target = find_repository(&lookup.repositories, repository)
                        .map_err(|error: CommandError| error.to_string())?;
                    let (row, folder) = lookup
                        .folder_for(&target.path, branch)
                        .map_err(|error: CommandError| error.to_string())?;
                    (row, folder)
                }
                _ => {
                    return Err(
                        "worktree: genau eines von path oder repository mit branch".to_owned()
                    );
                }
            };
        if spec.access() == WorktreeAccess::Write
            && let Some(writer) = self.claim_worktree(project_id, &folder, &station.id, &label)?
        {
            self.lock_station_waits().insert(
                station.id.clone(),
                StationWait::Writer {
                    project_id: project_id.to_owned(),
                    writer,
                    folder: path_text(&folder),
                },
            );
            return Ok(WorktreeStart::Waits);
        }
        let (worktree_id, created) = match (existing, &spec.repository, &spec.branch) {
            (Some(row), _, _) => (row.id, false),
            (None, Some(repository), Some(branch)) => {
                let outcome = self.create_worktree_with(
                    project_id,
                    repository,
                    branch,
                    spec.base.as_deref(),
                    WorktreeOrigin::Plan,
                    view.master_session_id.as_deref(),
                    free_space,
                );
                *changed = matches!(outcome, Ok(_) | Err(WorktreeError::SetupFailed { .. }));
                match outcome {
                    Ok(created) => (created.view.id, created.details.is_some()),
                    Err(WorktreeError::NoSpace {
                        need_bytes,
                        free_bytes,
                        parent,
                    }) => {
                        self.lock_station_waits().insert(
                            station.id.clone(),
                            StationWait::Space {
                                project_id: project_id.to_owned(),
                                label,
                                parent: PathBuf::from(parent),
                                need_bytes,
                                free_bytes,
                            },
                        );
                        return Ok(WorktreeStart::Waits);
                    }
                    Err(error) => return Err(error.message()),
                }
            }
            (None, _, _) => return Err("worktree: kein Ordner".to_owned()),
        };
        self.database
            .with(|connection| {
                implementation_rows::set_station_worktree_id(connection, &station.id, worktree_id)
            })
            .map_err(|error: CommandError| error.to_string())?;
        Ok(WorktreeStart::Ready { created })
    }

    fn lock_worktree_claims(&self) -> MutexGuard<'_, HashMap<String, (String, String)>> {
        self.worktree_claims
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Prüft und beansprucht `folder` für den Start einer Station mit `write` in einem Schritt (ADR 093): `Some`
    /// nennt den Halter, dann wartet die Station. Zwei gleichzeitige Prüfungen sehen so nie beide einen freien
    /// Ordner, und keine wartet auf die andere: Die erste beansprucht, die zweite wartet auf sie.
    fn claim_worktree(
        &self,
        project_id: &str,
        folder: &Path,
        station_id: &str,
        label: &str,
    ) -> Result<Option<String>, String> {
        let mut claims = self.lock_worktree_claims();
        if let Some(writer) = self.holder_in(&claims, project_id, folder, station_id)? {
            return Ok(Some(writer));
        }
        claims.insert(
            worktrees::normalized_dir(folder),
            (station_id.to_owned(), label.to_owned()),
        );
        Ok(None)
    }

    /// Der Anspruch der Station endet: mit `release_start` oder wenn ihr Start wartet oder scheitert.
    pub(super) fn release_worktree_claim(&self, station_id: &str) {
        self.lock_worktree_claims()
            .retain(|_, (holder, _): &mut (String, String)| holder != station_id);
    }

    /// Wer außer `station_id` gerade in `folder` schreibt: eine startende Station mit Anspruch oder eine
    /// gestartete, nicht fertige mit `write`.
    fn writer_in(
        &self,
        project_id: &str,
        folder: &Path,
        station_id: &str,
    ) -> Result<Option<String>, String> {
        let claims = self.lock_worktree_claims();
        self.holder_in(&claims, project_id, folder, station_id)
    }

    /// Ein Anspruch zählt nur, solange seine Station startet (`is_starting`): Ein vergessenes Freigeben
    /// blockiert so nie auf Dauer.
    fn holder_in(
        &self,
        claims: &HashMap<String, (String, String)>,
        project_id: &str,
        folder: &Path,
        station_id: &str,
    ) -> Result<Option<String>, String> {
        if let Some((holder, label)) = claims.get(&worktrees::normalized_dir(folder))
            && holder != station_id
            && self.is_starting(holder)
        {
            return Ok(Some(label.clone()));
        }
        let active = self
            .database
            .with(|connection| worktree_rows::active_of_project(connection, project_id))
            .map_err(|error: CommandError| error.to_string())?;
        match active
            .iter()
            .find(|row: &&WorktreeRow| worktrees::same_repository(Path::new(&row.path), folder))
        {
            Some(row) => self.other_writer(row.id, station_id),
            None => Ok(None),
        }
    }

    /// Die Anzeige einer anderen Station, die gerade mit `write` in diesem Worktree arbeitet.
    fn other_writer(&self, worktree_id: i64, station_id: &str) -> Result<Option<String>, String> {
        let working = self
            .database
            .with(|connection| implementation_rows::working_in_worktree(connection, worktree_id))
            .map_err(|error: CommandError| error.to_string())?;
        Ok(working
            .into_iter()
            .find(|working: &WorkingStation| working.id != station_id && working.writes())
            .map(|working: WorkingStation| station_label(&working.plan_id, &working.stage)))
    }
}

/// Die aktiven Worktrees und Repositories eines Vorhabens, um den Ordner einer Station zu finden.
struct FolderLookup {
    active: Vec<WorktreeRow>,
    repositories: Vec<WorktreeRepository>,
    /// Die Ablage aus der Einstellung: danach richtet sich der geplante Ordner einer Station.
    location: WorktreeLocation,
}

impl FolderLookup {
    /// Der Ordner einer Station: ihr Worktree, sobald sie ihn hat, sonst der aus dem Plan (`path`, oder bei
    /// `repository` mit `branch` der Ordner nach der Namensregel). `None` ohne Worktree.
    fn folder_of(&self, row: &StationRow) -> Option<PathBuf> {
        if let Some(found) = row.worktree_id.and_then(|id: i64| {
            self.active
                .iter()
                .find(|active: &&WorktreeRow| active.id == id)
        }) {
            return Some(PathBuf::from(&found.path));
        }
        let spec = row.worktree.as_ref()?;
        if let Some(path) = &spec.path {
            return Some(PathBuf::from(path));
        }
        let target = find_repository(&self.repositories, spec.repository.as_deref()?).ok()?;
        self.folder_for(&target.path, spec.branch.as_deref()?)
            .ok()
            .map(|(_, folder)| folder)
    }

    /// Der aktive Worktree dieses Branches, an welchem der beiden Ordner der Ablagen er auch liegt, und
    /// sein Ordner; ohne ihn der Ordner der aktuellen Ablage, an dem der Worktree entstünde.
    fn folder_for(
        &self,
        repository: &Path,
        branch: &str,
    ) -> Result<(Option<&WorktreeRow>, PathBuf), CommandError> {
        let folders = managed::folders_for(repository, branch, self.location)?;
        let row = folders.iter().find_map(|folder: &PathBuf| {
            self.active
                .iter()
                .find(|row: &&WorktreeRow| worktrees::same_repository(Path::new(&row.path), folder))
        });
        let folder = row.map_or_else(
            || folders[0].clone(),
            |row: &WorktreeRow| PathBuf::from(&row.path),
        );
        Ok((row, folder))
    }
}

#[cfg(test)]
mod tests;
