//! Worktrees je Vorhaben (ADR 093): Buchführung in `worktrees`, Anlegen, Freigeben, Bestand und
//! verwaiste. Git und Dateisystem liegen in `worktrees::managed`, die Platzmessung in
//! `worktrees::space`; hier stehen Vorhaben, Datenbank und Einstellungen zusammen.
//!
//! Keine Methode sendet `worktrees://changed`: Wer ändert, ruft danach `emit_worktrees_changed`
//! (`app` fehlt hier bewusst, damit Tests ohne `AppHandle` laufen).
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::thread;

use tauri::{AppHandle, Emitter};

use super::{CLEANUP_MARGIN, KILL_GRACE, SessionRegistry, TERM_GRACE, now_ms};
use crate::db::Database;
use crate::db::implementations as implementation_rows;
use crate::db::worktrees::{self as worktree_rows, NewWorktree, WorktreeRow};
use crate::error::CommandError;
use crate::git;
use crate::implementation::model::{StationWorktree, station_label};
use crate::settings::{self, model::Settings};
use crate::worktrees::managed::{self, BranchSource, CreateFailure, CreateSpec, Released, Setup};
use crate::worktrees::model::{
    DiskSpace, ProjectWorktrees, ReleaseOutcome, ReleaseRequest, SpaceRefusal, UnmanagedWorktree,
    WorktreeAccess, WorktreeBases, WorktreeError, WorktreeOrigin, WorktreeState, WorktreeStation,
    WorktreeView, WorktreesChangedEvent,
};
use crate::worktrees::space::{self, GB, SpaceReading};
use crate::worktrees::{self};

/// Ereignis nach jeder Änderung der Worktrees eines Vorhabens.
pub const WORKTREES_CHANGED_EVENT: &str = "worktrees://changed";

/// Meldet `worktrees://changed`; ein Sendefehler ändert nichts an den Worktrees.
pub fn emit_worktrees_changed(app: &AppHandle, project_id: &str) {
    let _ = app.emit(
        WORKTREES_CHANGED_EVENT,
        WorktreesChangedEvent {
            project_id: project_id.to_owned(),
        },
    );
}

/// Ein Repository des Vorhabens, in dem Worktrees entstehen können.
#[derive(Debug, Clone)]
pub struct WorktreeRepository {
    /// Wie die Übersicht es nennt; bei einem inneren Repository `<Ordner>/<Name>`.
    pub name: String,
    /// Haupt-Checkout, inneres Repository oder Ordner ohne Git.
    pub path: PathBuf,
    pub has_git: bool,
}

/// Was das Anlegen im Einzelnen tat; die Antwort des Werkzeugs nennt es (Lane `agenten`).
#[derive(Debug, Clone)]
pub struct CreateDetails {
    pub source: BranchSource,
    pub setup: Setup,
    pub free_bytes: u64,
    pub need_bytes: u64,
}

/// Ein angelegter oder schon vorhandener Worktree. `details` fehlt, wenn der Ordner schon ein aktiver
/// Worktree dieses Vorhabens war („schon angelegt“).
#[derive(Debug, Clone)]
pub struct CreatedWorktree {
    pub view: WorktreeView,
    pub details: Option<CreateDetails>,
}

/// Wer freigibt und was daraus für unsichere Worktrees folgt.
#[derive(Debug, Clone, Copy)]
enum Releaser<'a> {
    /// Der Nutzer: ohne `force` meldet ein unsicherer `NotSafe`, mit `force` wird gelöscht.
    User { force: bool },
    /// Ein Agent: ein unsicherer bekommt eine Bitte an den Nutzer.
    Agent(&'a str),
    /// Das Archivieren: wie ein Agent, ohne Session und ohne Prüfung auf laufende Stationen.
    Archive,
}

fn no_worktree(id: i64) -> CommandError {
    CommandError::Worktree(format!("Den Worktree {id} gibt es nicht."))
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn as_f64(bytes: i64) -> f64 {
    #[allow(
        clippy::cast_precision_loss,
        reason = "Größen in Byte, die ein f64 über die Tauri-Grenze trägt"
    )]
    let value = bytes as f64;
    value
}

fn bytes_f64(bytes: u64) -> f64 {
    #[allow(
        clippy::cast_precision_loss,
        reason = "Größen in Byte, die ein f64 über die Tauri-Grenze trägt"
    )]
    let value = bytes as f64;
    value
}

impl SessionRegistry {
    /// Die Repositories des Vorhabens: je Haupt-Checkout, je Ordner ohne Git und je inneres Repository
    /// (`<Ordner>/<Name>`), in der Reihenfolge des Vorhabens. Ohne Session ist die Liste leer.
    pub fn worktree_repositories(&self, project_id: &str) -> Vec<WorktreeRepository> {
        let members = self.project_members(project_id);
        let Some(latest) = members.last() else {
            return Vec::new();
        };
        let mut found: Vec<WorktreeRepository> = Vec::new();
        for repository in latest.repositories() {
            let has_git = match repository.checkout {
                worktrees::RepositoryCheckout::AppWorktree { .. } => continue,
                worktrees::RepositoryCheckout::Main => true,
                worktrees::RepositoryCheckout::Folder => false,
            };
            found.push(WorktreeRepository {
                name: repository.name.clone(),
                path: repository.repository_path.clone(),
                has_git,
            });
            for inner in worktrees::inner_repositories(&repository.repository_path) {
                found.push(WorktreeRepository {
                    name: format!("{}/{inner}", repository.name),
                    path: repository.repository_path.join(&inner),
                    has_git: true,
                });
            }
        }
        found
    }

    /// Die aktiven Worktrees des Vorhabens mit ihrem Zustand (ohne Abruf von `origin`) und ohne neue
    /// Messung der Größe.
    pub fn active_worktrees(&self, project_id: &str) -> Result<Vec<WorktreeView>, CommandError> {
        let rows = self
            .database
            .with(|connection| worktree_rows::active_of_project(connection, project_id))?;
        let repositories = self.worktree_repositories(project_id);
        Ok(rows
            .iter()
            .map(|row: &WorktreeRow| {
                let mut view = view_of(row, &repositories);
                view.station = self.station_of_worktree(row.id);
                view
            })
            .collect())
    }

    /// Die Station, die der Karte „Worktrees“ für diesen Worktree zugeordnet wird: eine laufende vor einer
    /// fertigen, sonst die jüngste. `None` ohne Station oder bei einem Lesefehler.
    fn station_of_worktree(&self, worktree_id: i64) -> Option<WorktreeStation> {
        let mut stations = self
            .database
            .with(|connection| implementation_rows::stations_of_worktree(connection, worktree_id))
            .ok()?;
        stations.sort_by(|left, right| {
            right
                .running
                .cmp(&left.running)
                .then(right.started_at.total_cmp(&left.started_at))
        });
        let station = stations.into_iter().next()?;
        Some(WorktreeStation {
            implementation_id: station.implementation_id,
            label: station_label(&station.plan_id, &station.stage),
            station_id: station.id,
            access: station
                .spec
                .as_ref()
                .map_or(WorktreeAccess::Write, StationWorktree::access),
            done: station.done,
        })
    }

    /// `worktree_list`: Worktrees, Bestand und Platz je Repository. Misst nichts: `size_bytes` kommt aus der
    /// Tabelle, das Nachmessen macht der Takt.
    pub fn worktree_list(&self, project_id: &str) -> Result<ProjectWorktrees, CommandError> {
        let settings = settings::load(&self.database)?;
        let repositories = self.worktree_repositories(project_id);
        let worktrees = self.active_worktrees(project_id)?;
        let active: Vec<WorktreeRow> = self
            .database
            .with(|connection| worktree_rows::all_active(connection))?;
        let mut unmanaged: Vec<UnmanagedWorktree> = Vec::new();
        let mut disks: Vec<DiskSpace> = Vec::new();
        for repository in repositories.iter().filter(|repository| repository.has_git) {
            for entry in managed::wt_folders(&repository.path) {
                let is_known = active.iter().any(|row: &WorktreeRow| {
                    worktrees::same_repository(Path::new(&row.path), &entry.path)
                });
                if is_known {
                    continue;
                }
                let state = managed::state(
                    &repository.path,
                    &entry.path,
                    entry.branch.as_deref().unwrap_or(""),
                    None,
                    false,
                );
                unmanaged.push(UnmanagedWorktree {
                    repository: repository.name.clone(),
                    path: path_text(&entry.path),
                    branch: entry.branch.clone(),
                    state,
                    size_bytes: None,
                });
            }
            if let Some(disk) = self.disk_of(repository, &settings)? {
                disks.push(disk);
            }
        }
        Ok(ProjectWorktrees {
            worktrees,
            unmanaged,
            disks,
        })
    }

    /// Freier Platz auf dem Dateisystem der Worktrees dieses Repositorys; `None`, wenn er sich nicht
    /// messen lässt.
    fn disk_of(
        &self,
        repository: &WorktreeRepository,
        settings: &Settings,
    ) -> Result<Option<DiskSpace>, CommandError> {
        self.disk_of_with(repository, settings, &space::free_space)
    }

    /// Wie `disk_of`, mit vorgegebener Platzmessung (Tests, Takt).
    pub(super) fn disk_of_with(
        &self,
        repository: &WorktreeRepository,
        settings: &Settings,
        free_space: &dyn Fn(&Path) -> std::io::Result<SpaceReading>,
    ) -> Result<Option<DiskSpace>, CommandError> {
        let Some(parent) = repository.path.parent() else {
            return Ok(None);
        };
        let Ok((free, total, volume)) = free_space(parent) else {
            return Ok(None);
        };
        let need = self.need_bytes(repository, settings)?;
        Ok(Some(DiskSpace {
            repository: repository.name.clone(),
            parent: path_text(parent),
            volume,
            free_bytes: bytes_f64(free),
            total_bytes: bytes_f64(total),
            warn_below_bytes: bytes_f64(u64::from(settings.worktree_warn_below_gb) * GB),
            need_bytes: bytes_f64(need),
        }))
    }

    /// Der Bedarf eines neuen Worktrees dieses Repositorys (D1).
    pub fn need_bytes(
        &self,
        repository: &WorktreeRepository,
        settings: &Settings,
    ) -> Result<u64, CommandError> {
        let sizes = self.database.with(|connection| {
            worktree_rows::recent_sizes(
                connection,
                &path_text(&repository.path),
                space::RECENT_SIZES,
            )
        })?;
        Ok(space::need_bytes(settings.worktree_min_need_gb, &sizes))
    }

    /// Die Ablehnungen wegen Platz, die dieses Vorhaben seit dem Start oder der letzten Aufräumaktion
    /// bekam, die jüngste zuletzt (Karte „Plattenplatz knapp“).
    pub fn space_refusals(&self, project_id: &str) -> Vec<SpaceRefusal> {
        self.lock_worktree_refusals()
            .get(project_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Vergisst die Ablehnungen des Vorhabens (nach dem Aufräumen, oder wenn der Nutzer sie zurückstellt).
    pub fn clear_space_refusals(&self, project_id: &str) {
        self.lock_worktree_refusals().remove(project_id);
    }

    /// Vergisst die Ablehnungen wegen Platz für diesen Branch des Vorhabens.
    fn forget_space_refusals_of(&self, project_id: &str, branch: &str) {
        let mut refusals = self.lock_worktree_refusals();
        if let Some(list) = refusals.get_mut(project_id) {
            list.retain(|refusal: &SpaceRefusal| refusal.branch != branch);
            if list.is_empty() {
                refusals.remove(project_id);
            }
        }
    }

    pub(super) fn lock_worktree_refusals(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<String, Vec<SpaceRefusal>>> {
        self.worktree_refusals
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Legt den Worktree an oder gibt den vorhandenen zurück (eine Funktion für Werkzeug, Plan und
    /// Dialog; Vertrag, „Anlegen“). `created_by` ist die Session; beim Nutzer `None`. Zwei gleichzeitige
    /// Aufrufe für denselben Ordner bekommen denselben Worktree (`create_worktree_with`).
    pub fn create_worktree(
        &self,
        project_id: &str,
        repository: &str,
        branch: &str,
        base: Option<&str>,
        origin: WorktreeOrigin,
        created_by: Option<&str>,
    ) -> Result<WorktreeView, WorktreeError> {
        self.create_worktree_detailed(project_id, repository, branch, base, origin, created_by)
            .map(|created: CreatedWorktree| created.view)
    }

    /// Wie `create_worktree`, mit den Einzelheiten fürs Werkzeug: woher der Branch kam, was das Einrichten
    /// tat, wie viel Platz frei war und der Bedarf.
    pub fn create_worktree_detailed(
        &self,
        project_id: &str,
        repository: &str,
        branch: &str,
        base: Option<&str>,
        origin: WorktreeOrigin,
        created_by: Option<&str>,
    ) -> Result<CreatedWorktree, WorktreeError> {
        self.create_worktree_with(
            project_id,
            repository,
            branch,
            base,
            origin,
            created_by,
            &space::free_space,
        )
    }

    /// Wie `create_worktree`, mit der Platzmessung als Parameter, damit Tests den freien Platz vorgeben.
    ///
    /// Prüfen, `git worktree add` und die Zeile laufen unter `worktree_creation`: Ein zweiter Aufruf für
    /// denselben Ordner (zwei Stationen mit derselben Angabe, zwei Sessions mit demselben Branch) findet
    /// danach die Zeile und bekommt denselben Worktree. Das Einrichten (bis 15 Minuten) läuft außerhalb.
    ///
    /// ponytail: eine Sperre für alle Ordner; eine je Ordner, wenn Anlegen in verschiedenen Repositories
    /// aufeinander warten.
    #[allow(
        clippy::too_many_arguments,
        reason = "create_worktree reicht die Eingaben samt Platzmessung weiter"
    )]
    pub(crate) fn create_worktree_with(
        &self,
        project_id: &str,
        repository: &str,
        branch: &str,
        base: Option<&str>,
        origin: WorktreeOrigin,
        created_by: Option<&str>,
        free_space: &dyn Fn(&Path) -> std::io::Result<SpaceReading>,
    ) -> Result<CreatedWorktree, WorktreeError> {
        let repositories = self.worktree_repositories(project_id);
        let target = find_repository(&repositories, repository)?;
        let creation = self
            .worktree_creation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !target.has_git {
            return Err(CommandError::Worktree(format!(
                "{} hat kein Git; Ordner ohne Git sind ohne Worktree schreibbar.",
                target.name
            ))
            .into());
        }
        let settings = settings::load(&self.database)?;
        let folders = managed::folders_for(&target.path, branch, settings.worktree_location)?;
        let path = folders[0].clone();
        // Ein schon angelegter Worktree bleibt, wo er ist, auch wenn die Ablage inzwischen wechselte.
        let mut existing = None;
        for folder in &folders {
            existing = self
                .database
                .with(|connection| worktree_rows::active_at_path(connection, &path_text(folder)))?;
            if existing.is_some() {
                break;
            }
        }
        if let Some(row) = existing {
            return self
                .existing_worktree(project_id, &row, branch, &repositories)
                .map(|view: WorktreeView| CreatedWorktree {
                    view,
                    details: None,
                });
        }
        if path.exists() {
            let is_unmanaged = managed::wt_folders(&target.path)
                .iter()
                .any(|entry| worktrees::same_repository(&entry.path, &path));
            return Err(CommandError::Worktree(if is_unmanaged {
                format!(
                    "Der Ordner {} ist Bestand, den der Verwalter noch nicht führt: übernimm ihn zuerst.",
                    path.display()
                )
            } else {
                format!("Der Ordner {} ist belegt.", path.display())
            })
            .into());
        }
        let need_bytes = self.need_bytes(target, &settings)?;
        let setup = settings
            .worktree_setup
            .iter()
            .find(|(key, _)| worktrees::same_repository(Path::new(key.as_str()), &target.path))
            .map(|(_, command): (&String, &String)| command.clone());
        // Das Einrichten folgt nach der Sperre.
        let spec = CreateSpec {
            repository: &target.path,
            branch,
            base,
            need_bytes,
            setup: None,
            location: settings.worktree_location,
        };
        let created = match managed::create(&spec, free_space) {
            Ok(created) => created,
            Err(CreateFailure::Other(error)) => return Err(error.into()),
            Err(CreateFailure::NoSpace {
                need_bytes,
                free_bytes,
                volume,
                parent,
            }) => {
                self.lock_worktree_refusals()
                    .entry(project_id.to_owned())
                    .or_default()
                    .push(SpaceRefusal {
                        session_id: created_by.map(str::to_owned),
                        repository: path_text(&target.path),
                        branch: branch.to_owned(),
                        need_bytes,
                        free_bytes,
                        volume,
                        parent: path_text(&parent),
                        at: now_ms(),
                    });
                return Err(WorktreeError::NoSpace {
                    need_bytes,
                    free_bytes,
                    parent: path_text(&parent),
                });
            }
        };
        let id = self.database.with(|connection| {
            worktree_rows::insert(
                connection,
                &NewWorktree {
                    project_id,
                    repository_path: &path_text(&target.path),
                    path: &path_text(&created.path),
                    branch,
                    base: created.base.as_deref(),
                    origin: origin.text(),
                    created_by,
                    created_at: now_ms(),
                },
            )
        })?;
        drop(creation);
        // Gelungen, auf welchem Weg auch immer: Frühere Ablehnungen dieses Branches sind erledigt.
        self.forget_space_refusals_of(project_id, branch);
        let setup = managed::setup(setup.as_deref(), &created.path);
        // Die erste Messung nach dem Einrichten; das Nachmessen macht der Takt.
        if let Ok(size) = i64::try_from(space::dir_size(&created.path)) {
            self.database
                .with(|connection| worktree_rows::set_size(connection, id, size, now_ms()))?;
        }
        let row = self
            .database
            .with(|connection| worktree_rows::get(connection, id))?
            .ok_or_else(|| no_worktree(id))?;
        let view = view_of(&row, &repositories);
        match setup {
            Setup::Failed { message } => Err(WorktreeError::SetupFailed {
                view: Box::new(view),
                message,
            }),
            setup @ (Setup::NoCommand | Setup::Ran { .. }) => Ok(CreatedWorktree {
                view,
                details: Some(CreateDetails {
                    source: created.source,
                    setup,
                    free_bytes: created.free_bytes,
                    need_bytes: created.need_bytes,
                }),
            }),
        }
    }

    /// Schritt 6 des Anlegens: Derselbe Ordner als aktiver Worktree dieses Vorhabens kommt unverändert
    /// zurück, einer eines anderen Vorhabens oder mit anderem Branch ist ein Fehler.
    fn existing_worktree(
        &self,
        project_id: &str,
        row: &WorktreeRow,
        branch: &str,
        repositories: &[WorktreeRepository],
    ) -> Result<WorktreeView, WorktreeError> {
        if row.project_id != project_id {
            return Err(CommandError::Worktree(format!(
                "Der Ordner {} gehört zu einem anderen Vorhaben.",
                row.path
            ))
            .into());
        }
        if row.branch != branch {
            return Err(CommandError::Worktree(format!(
                "Der Ordner {} gehört schon dem Branch {}.",
                row.path, row.branch
            ))
            .into());
        }
        Ok(view_of(row, repositories))
    }

    /// Die Basen für „Neuer Worktree“ (ADR 093): die `origin/*`-Branches des Repositorys und die Vorwahl nach D5,
    /// ohne Abruf von `origin`.
    pub fn worktree_bases(
        &self,
        project_id: &str,
        repository: &str,
    ) -> Result<WorktreeBases, CommandError> {
        let repositories = self.worktree_repositories(project_id);
        let found = find_repository(&repositories, repository)?;
        if !found.has_git {
            return Err(CommandError::Worktree(format!(
                "{} hat kein Git; Ordner ohne Git sind ohne Worktree schreibbar.",
                found.name
            )));
        }
        let branches = git::status::branches(&found.path)?;
        Ok(WorktreeBases {
            bases: managed::origin_bases(&branches),
            default_base: managed::resolve_base(&found.path, None)
                .ok()
                .map(|branch: String| format!("origin/{branch}")),
        })
    }

    /// `worktree_create`: der Nutzer legt an, ohne Session. Dazu, ob sich etwas änderte: ein neuer Worktree
    /// oder ein Anlegen, bei dem nur das Einrichten scheiterte (wie bei `request_worktree_by_tool`).
    pub fn worktree_create(
        &self,
        project_id: &str,
        repository: &str,
        branch: &str,
        base: Option<&str>,
    ) -> (Result<WorktreeView, CommandError>, bool) {
        self.worktree_create_with(project_id, repository, branch, base, &space::free_space)
    }

    /// `worktree_create` mit der Platzmessung als Parameter, damit Tests den freien Platz vorgeben.
    pub(crate) fn worktree_create_with(
        &self,
        project_id: &str,
        repository: &str,
        branch: &str,
        base: Option<&str>,
        free_space: &dyn Fn(&Path) -> std::io::Result<SpaceReading>,
    ) -> (Result<WorktreeView, CommandError>, bool) {
        match self.create_worktree_with(
            project_id,
            repository,
            branch,
            base,
            WorktreeOrigin::User,
            None,
            free_space,
        ) {
            Ok(created) => (Ok(created.view), created.details.is_some()),
            Err(error) => {
                let changed = matches!(error, WorktreeError::SetupFailed { .. });
                (Err(CommandError::from(error)), changed)
            }
        }
    }

    /// Gibt den aktiven Worktree des Vorhabens an `path` frei, für ein Werkzeug (`requested_by` ist die
    /// Session) oder den Nutzer (`None`, ohne `force`). Ist er nicht sicher, löscht ein Agent nichts: er
    /// bekommt `WaitsForUser`, und die Bitte steht in `release_requested_*`.
    pub fn release_worktree(
        &self,
        project_id: &str,
        path: &str,
        requested_by: Option<&str>,
    ) -> Result<ReleaseOutcome, CommandError> {
        let rows = self
            .database
            .with(|connection| worktree_rows::active_of_project(connection, project_id))?;
        let Some(row) = rows.iter().find(|row: &&WorktreeRow| {
            worktrees::same_repository(Path::new(&row.path), Path::new(path))
        }) else {
            return Err(CommandError::Worktree(format!(
                "{path} ist kein Worktree dieses Vorhabens."
            )));
        };
        self.worktree_release(project_id, row.id, false, requested_by)
    }

    /// `worktree_release`: mit `requested_by` ein Agent (`force` gilt nicht), ohne der Nutzer.
    pub fn worktree_release(
        &self,
        project_id: &str,
        worktree_id: i64,
        force: bool,
        requested_by: Option<&str>,
    ) -> Result<ReleaseOutcome, CommandError> {
        let who = match requested_by {
            Some(session_id) => Releaser::Agent(session_id),
            None => Releaser::User { force },
        };
        let row = self.active_row(project_id, worktree_id)?;
        release_row(&self.database, &row, who)
    }

    pub(super) fn active_row(
        &self,
        project_id: &str,
        worktree_id: i64,
    ) -> Result<WorktreeRow, CommandError> {
        self.database
            .with(|connection| worktree_rows::get(connection, worktree_id))?
            .filter(|row: &WorktreeRow| row.project_id == project_id && row.released_at.is_none())
            .ok_or_else(|| no_worktree(worktree_id))
    }

    /// Setzt eine Bitte um Freigabe zurück („Der Nutzer behält den Ordner“).
    pub fn clear_release_request(
        &self,
        project_id: &str,
        worktree_id: i64,
    ) -> Result<(), CommandError> {
        self.active_row(project_id, worktree_id)?;
        self.database
            .with(|connection| worktree_rows::clear_release_request(connection, worktree_id))
    }

    /// `worktree_adopt`: übernimmt Bestand dieses Vorhabens mit `origin = adopted` und ohne Basis.
    pub fn worktree_adopt(
        &self,
        project_id: &str,
        paths: &[String],
    ) -> Result<ProjectWorktrees, CommandError> {
        let repositories = self.worktree_repositories(project_id);
        // Ganz oder gar nicht: erst jeden Pfad prüfen, dann alle eintragen.
        let mut found = Vec::with_capacity(paths.len());
        for path in paths {
            let owner = repositories
                .iter()
                .filter(|repository| repository.has_git)
                .find_map(|repository| {
                    managed::wt_folders(&repository.path)
                        .into_iter()
                        .find(|entry| worktrees::same_repository(&entry.path, Path::new(path)))
                        .map(|entry| (repository.clone(), entry))
                });
            let Some((repository, entry)) = owner else {
                return Err(CommandError::Worktree(format!(
                    "{path} ist kein Bestand dieses Vorhabens."
                )));
            };
            let Some(branch) = entry.branch.clone() else {
                return Err(CommandError::Worktree(format!(
                    "{path} hat einen losgelösten HEAD und lässt sich nicht übernehmen."
                )));
            };
            found.push((repository, entry, branch));
        }
        // Eine Transaktion: scheitert ein Eintrag, bleibt keiner stehen.
        self.database.with(|connection| {
            let transaction = connection.unchecked_transaction()?;
            for (repository, entry, branch) in &found {
                if worktree_rows::active_at_path(&transaction, &path_text(&entry.path))?.is_some() {
                    continue;
                }
                worktree_rows::insert(
                    &transaction,
                    &NewWorktree {
                        project_id,
                        repository_path: &path_text(&repository.path),
                        path: &path_text(&entry.path),
                        branch,
                        base: None,
                        origin: WorktreeOrigin::Adopted.text(),
                        created_by: None,
                        created_at: now_ms(),
                    },
                )?;
            }
            transaction.commit()?;
            Ok(())
        })?;
        self.worktree_list(project_id)
    }

    /// `worktree_forget`: trägt einen verwaisten Worktree aus, dessen Ordner fehlt.
    pub fn worktree_forget(
        &self,
        project_id: &str,
        worktree_id: i64,
    ) -> Result<ProjectWorktrees, CommandError> {
        let row = self.active_row(project_id, worktree_id)?;
        if Path::new(&row.path).exists() {
            return Err(CommandError::Worktree(format!(
                "Der Ordner {} gibt es noch: gib den Worktree frei, statt ihn auszutragen.",
                row.path
            )));
        }
        let _ = crate::git::worktree_prune(Path::new(&row.repository_path));
        self.database
            .with(|connection| worktree_rows::release(connection, row.id, now_ms()))?;
        self.worktree_list(project_id)
    }
}

fn release_row(
    database: &Database,
    row: &WorktreeRow,
    who: Releaser<'_>,
) -> Result<ReleaseOutcome, CommandError> {
    if !matches!(who, Releaser::Archive)
        && let Some((plan_id, stage)) =
            database.with(|connection| worktree_rows::working_station(connection, row.id))?
    {
        return Err(CommandError::Worktree(format!(
            "{} arbeitet noch darin. Freigeben geht erst nach ihrem Ende.",
            station_label(&plan_id, &stage)
        )));
    }
    let force = matches!(who, Releaser::User { force: true });
    let released = managed::release(
        Path::new(&row.repository_path),
        Path::new(&row.path),
        &row.branch,
        row.base.as_deref(),
        force,
    )?;
    match released {
        Released::Deleted {
            branch_deleted,
            freed_bytes,
        } => {
            let now = now_ms();
            database.with(|connection| {
                if let Some(size) = freed_bytes.and_then(|bytes| i64::try_from(bytes).ok()) {
                    worktree_rows::set_size(connection, row.id, size, now)?;
                }
                worktree_rows::release(connection, row.id, now)?;
                Ok(())
            })?;
            Ok(ReleaseOutcome::Deleted {
                branch_deleted,
                freed_bytes: freed_bytes.map(bytes_f64),
            })
        }
        Released::NotSafe {
            reason,
            files,
            commits,
        } => match who {
            Releaser::User { .. } => Ok(ReleaseOutcome::NotSafe {
                reason,
                files,
                commits,
            }),
            Releaser::Agent(session_id) => {
                request_release(database, row.id, Some(session_id), &reason)?;
                Ok(ReleaseOutcome::WaitsForUser { reason })
            }
            Releaser::Archive => {
                request_release(database, row.id, None, &reason)?;
                Ok(ReleaseOutcome::WaitsForUser { reason })
            }
        },
    }
}

fn request_release(
    database: &Database,
    worktree_id: i64,
    by: Option<&str>,
    reason: &str,
) -> Result<(), CommandError> {
    database.with(|connection| {
        worktree_rows::set_release_request(connection, worktree_id, now_ms(), by, reason)
    })
}

/// Archivieren (Vertrag, „Freigeben“): jeder aktive Worktree des Vorhabens wird freigegeben wie von
/// einem Agenten, sichere gelöscht, unsichere bekommen die Bitte ohne Session. Ticket-Worktrees ohne
/// Zeile bleiben unberührt. Ein Fehler bei einem Worktree hält die übrigen nicht auf.
pub(super) fn release_all_of_archived(database: &Database, project_id: &str) {
    let Ok(rows) =
        database.with(|connection| worktree_rows::active_of_project(connection, project_id))
    else {
        return;
    };
    for row in &rows {
        // Ein Fehler (Git fehlt, Ordner gesperrt) lässt den Worktree stehen: ohne Bitte, aber auch ohne
        // Verlust.
        let _ = release_row(database, row, Releaser::Archive);
    }
}

/// Gibt die Worktrees eines archivierten Vorhabens erst frei, wenn seine Agenten sicher beendet sind
/// (wie `schedule_worktree_cleanup`: Windows verweigert das Löschen offener Dateien). Startet der
/// Thread nicht, bleiben die Worktrees stehen.
pub(super) fn schedule_release(app: &AppHandle, database: Arc<Database>, project_id: &str) {
    let app = app.clone();
    let project_id = project_id.to_owned();
    let _ = thread::Builder::new()
        .name("worktree-release".to_owned())
        .spawn(move || {
            thread::sleep(KILL_GRACE + TERM_GRACE + CLEANUP_MARGIN);
            release_all_of_archived(&database, &project_id);
            emit_worktrees_changed(&app, &project_id);
        });
}

/// Das Repository des Vorhabens, das `wanted` meint: sein Name (ohne Rücksicht auf Groß/Klein) oder sein Ordner.
pub(super) fn find_repository<'a>(
    repositories: &'a [WorktreeRepository],
    wanted: &str,
) -> Result<&'a WorktreeRepository, CommandError> {
    repositories
        .iter()
        .find(|repository: &&WorktreeRepository| {
            repository.name.eq_ignore_ascii_case(wanted)
                || worktrees::same_repository(&repository.path, Path::new(wanted))
        })
        .ok_or_else(|| {
            CommandError::Worktree(format!("„{wanted}“ gehört nicht zu diesem Vorhaben."))
        })
}

/// Die Ansicht einer Zeile mit dem Zustand aus Git (ohne Abruf von `origin`).
pub(super) fn view_of(row: &WorktreeRow, repositories: &[WorktreeRepository]) -> WorktreeView {
    let repository_path = Path::new(&row.repository_path);
    let repository = repositories
        .iter()
        .find(|candidate: &&WorktreeRepository| {
            worktrees::same_repository(&candidate.path, repository_path)
        })
        .map_or_else(
            || {
                repository_path
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
            },
            |candidate: &WorktreeRepository| candidate.name.clone(),
        );
    let state: WorktreeState = managed::state(
        repository_path,
        Path::new(&row.path),
        &row.branch,
        row.base.as_deref(),
        false,
    );
    WorktreeView {
        id: row.id,
        repository,
        path: row.path.clone(),
        branch: row.branch.clone(),
        base: row.base.clone(),
        origin: WorktreeOrigin::from_text(&row.origin),
        state,
        size_bytes: row.size_bytes.map(as_f64),
        measured_at: row.measured_at,
        station: None,
        release_requested: row.release_requested_at.map(|at: f64| ReleaseRequest {
            at,
            by_session_id: row.release_requested_by.clone(),
            reason: row.release_reason.clone().unwrap_or_default(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::remote::RemoteControl;
    use crate::sessions::model::SessionStatus;
    use crate::settings::model::WorktreeLocation;
    use crate::worktrees::SessionRepository;
    use crate::worktrees::test_support::{
        Fixture, commit_file, fixture, git, plenty, set_location,
    };

    fn registry_for(fixture: &Fixture) -> SessionRegistry {
        let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
        let registry = SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()));
        registry
            .database
            .with(|connection| {
                connection.execute_batch("PRAGMA foreign_keys = OFF")?;
                Ok(())
            })
            .expect("Schlüssel");
        registry.add_session_for_test("m", "p", SessionStatus::Completed);
        *registry
            .get("m")
            .expect("Session")
            .repositories
            .write()
            .expect("Sperre") = vec![SessionRepository {
            name: "repo".to_owned(),
            repository_path: fixture.repo.clone(),
            base_ref: "dev".to_owned(),
            base_commit: git(&fixture.repo, &["rev-parse", "HEAD"]),
            checkout: worktrees::RepositoryCheckout::Main,
        }];
        registry
    }

    fn create(registry: &SessionRegistry, branch: &str) -> WorktreeView {
        // Die Platzmessung ist vorgegeben: der Temp-Ordner hat oft weniger als den Mindestbedarf frei.
        registry
            .create_worktree_with(
                "p",
                "repo",
                branch,
                None,
                WorktreeOrigin::Tool,
                Some("m"),
                &plenty,
            )
            .expect("angelegt")
            .view
    }

    #[test]
    fn requesting_the_same_branch_twice_returns_the_same_worktree() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let first = create(&registry, "feat/x");
        let second = create(&registry, "feat/x");
        assert_eq!(first.id, second.id);
        assert_eq!(first.path, second.path);
        assert_eq!(registry.active_worktrees("p").expect("aktive").len(), 1);
        assert_eq!(git(&fixture.repo, &["worktree", "list"]).lines().count(), 2);
    }

    #[test]
    fn the_details_name_the_branch_source_the_setup_and_the_space_only_for_a_new_worktree() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let again = |branch: &str| {
            registry
                .create_worktree_with(
                    "p",
                    "repo",
                    branch,
                    None,
                    WorktreeOrigin::Plan,
                    Some("m"),
                    &plenty,
                )
                .expect("angelegt")
        };
        let first = again("feat/d");
        let details = first.details.expect("neu");
        assert_eq!(details.source, BranchSource::NewFromBase);
        assert_eq!(details.setup, Setup::NoCommand);
        assert_eq!(details.free_bytes, 1000 * GB);
        assert_eq!(details.need_bytes, 10 * GB);
        assert_eq!(first.view.origin, WorktreeOrigin::Plan);
        assert!(again("feat/d").details.is_none(), "schon angelegt");
    }

    #[test]
    fn a_new_worktree_is_listed_with_its_origin_creator_and_base() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let view = create(&registry, "feat/y");
        assert_eq!(view.repository, "repo");
        assert_eq!(view.origin, WorktreeOrigin::Tool);
        assert_eq!(view.base.as_deref(), Some("dev"));
        assert!(view.size_bytes.is_some());
        let listed = registry.worktree_list("p").expect("Liste");
        assert_eq!(listed.worktrees.len(), 1);
        assert!(listed.unmanaged.is_empty());
        assert_eq!(listed.disks.len(), 1);
        assert_eq!(
            listed.disks[0].warn_below_bytes,
            30.0 * 1_000_000_000.0,
            "Warnschwelle aus den Einstellungen"
        );
    }

    #[test]
    fn a_branch_from_another_project_folder_is_refused_and_a_folder_without_git_has_no_worktree() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let unknown = registry
            .create_worktree("p", "anderes", "x", None, WorktreeOrigin::Tool, None)
            .expect_err("unbekanntes Repository");
        assert!(
            unknown
                .message()
                .contains("gehört nicht zu diesem Vorhaben")
        );
        let elsewhere = fixture.base.path().join("work").join("plain");
        fs::create_dir_all(&elsewhere).expect("Ordner");
        registry
            .get("m")
            .expect("Session")
            .repositories
            .write()
            .expect("Sperre")
            .push(SessionRepository {
                name: "plain".to_owned(),
                repository_path: elsewhere,
                base_ref: String::new(),
                base_commit: String::new(),
                checkout: worktrees::RepositoryCheckout::Folder,
            });
        let error = registry
            .create_worktree("p", "plain", "x", None, WorktreeOrigin::Tool, None)
            .expect_err("kein Git");
        assert_eq!(
            error.message(),
            "plain hat kein Git; Ordner ohne Git sind ohne Worktree schreibbar."
        );
    }

    #[test]
    fn too_little_space_creates_nothing_and_is_remembered_for_the_project() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let scarce = |_: &Path| Ok((3 * GB, 9 * GB, "v".to_owned()));
        let error = registry
            .create_worktree_with(
                "p",
                "repo",
                "feat/z",
                None,
                WorktreeOrigin::Tool,
                Some("m"),
                &scarce,
            )
            .expect_err("kein Platz");
        let WorktreeError::NoSpace {
            need_bytes,
            free_bytes,
            ..
        } = &error
        else {
            panic!("NoSpace erwartet: {}", error.message());
        };
        assert_eq!((*need_bytes, *free_bytes), (10 * GB, 3 * GB));
        assert!(
            error
                .message()
                .starts_with("Abgelehnt: Platz reicht nicht. Frei 3,0 GB auf "),
            "{}",
            error.message()
        );
        assert!(error.message().ends_with("Bedarf ≈ 10,0 GB."));
        assert!(registry.active_worktrees("p").expect("aktive").is_empty());
        let refused = registry.space_refusals("p");
        assert_eq!(refused.len(), 1);
        assert_eq!(refused[0].branch, "feat/z");
        assert_eq!(refused[0].session_id.as_deref(), Some("m"));
        registry.clear_space_refusals("p");
        assert!(registry.space_refusals("p").is_empty());
    }

    #[test]
    fn the_need_follows_the_mean_of_the_last_sizes_of_the_repository() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let view = create(&registry, "feat/m");
        registry
            .database
            .with(|connection| {
                worktree_rows::set_size(connection, view.id, 50 * 1_000_000_000, 9.0e12)
            })
            .expect("Größe");
        let settings = settings::load(&registry.database).expect("Einstellungen");
        let repository = registry.worktree_repositories("p").remove(0);
        assert_eq!(
            registry.need_bytes(&repository, &settings).expect("Bedarf"),
            50 * GB
        );
    }

    #[test]
    fn an_agent_releasing_a_dirty_worktree_waits_for_the_user_and_leaves_a_request() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let view = create(&registry, "feat/a");
        fs::write(Path::new(&view.path).join("neu.txt"), "n\n").expect("Datei");
        let outcome = registry
            .release_worktree("p", &view.path, Some("m"))
            .expect("Antwort");
        assert!(matches!(outcome, ReleaseOutcome::WaitsForUser { .. }));
        assert!(Path::new(&view.path).exists());
        let listed = registry.active_worktrees("p").expect("aktive");
        let request = listed[0].release_requested.clone().expect("Bitte");
        assert_eq!(request.by_session_id.as_deref(), Some("m"));
        assert!(request.reason.contains("1 ungesicherte Datei"));
        assert!(!request.reason.contains("ungesicherte Dateien"));
        registry
            .clear_release_request("p", view.id)
            .expect("zurücksetzen");
        assert!(
            registry.active_worktrees("p").expect("aktive")[0]
                .release_requested
                .is_none()
        );
    }

    #[test]
    fn the_user_gets_not_safe_without_force_and_a_deletion_with_it_and_the_branch_stays() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let view = create(&registry, "feat/b");
        commit_file(Path::new(&view.path), "b.txt", "b\n");
        let outcome = registry
            .worktree_release("p", view.id, false, None)
            .expect("Antwort");
        let ReleaseOutcome::NotSafe { commits, .. } = outcome else {
            panic!("nicht sicher erwartet");
        };
        assert_eq!(commits.len(), 1);
        assert!(
            registry.active_worktrees("p").expect("aktive")[0]
                .release_requested
                .is_none()
        );
        let outcome = registry
            .worktree_release("p", view.id, true, None)
            .expect("Antwort");
        assert!(matches!(
            outcome,
            ReleaseOutcome::Deleted {
                branch_deleted: false,
                ..
            }
        ));
        assert!(registry.active_worktrees("p").expect("aktive").is_empty());
        assert!(crate::git::branch_exists(&fixture.repo, "feat/b").expect("Branch"));
    }

    #[test]
    fn a_station_working_in_the_worktree_blocks_its_release() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let view = create(&registry, "feat/c");
        registry
            .database
            .with(|connection| {
                connection.execute_batch(&format!(
                    "INSERT INTO projects (id, name, created_at) VALUES ('p', 'V', 1.0); \
                     INSERT INTO implementations (id, project_id, name, created_at) VALUES ('i', 'p', 'U', 1.0); \
                     INSERT INTO implementation_phases (id, implementation_id, position, key, title) VALUES ('ph', 'i', 0, 'k', 'T'); \
                     INSERT INTO implementation_stations (id, phase_id, position, stage, plan_id, started_at, worktree_id) \
                     VALUES ('s', 'ph', 0, 'Umsetzung', 'kern-1', 5.0, {})",
                    view.id
                ))?;
                Ok(())
            })
            .expect("Station");
        let error = registry
            .worktree_release("p", view.id, true, None)
            .expect_err("arbeitet noch");
        assert_eq!(
            error.to_string(),
            "kern-1 · Umsetzung arbeitet noch darin. Freigeben geht erst nach ihrem Ende."
        );
        registry
            .database
            .with(|connection| {
                connection.execute_batch("UPDATE implementation_stations SET reported_at = 6.0")?;
                Ok(())
            })
            .expect("gemeldet");
        registry
            .worktree_release("p", view.id, true, None)
            .expect("nach dem Ende");
    }

    #[test]
    fn archiving_a_project_deletes_its_safe_worktrees_and_requests_the_rest() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let safe = create(&registry, "feat/safe");
        let unsafe_one = create(&registry, "feat/unsafe");
        commit_file(Path::new(&unsafe_one.path), "u.txt", "u\n");
        // Ein Ticket-Worktree ohne Zeile bleibt unberührt.
        let ticket = fixture.base.path().join("work").join("repo-wt-ticket");
        git(
            &fixture.repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "ticket",
                &ticket.to_string_lossy(),
            ],
        );
        release_all_of_archived(&registry.database, "p");
        assert!(!Path::new(&safe.path).exists());
        assert!(Path::new(&unsafe_one.path).exists());
        assert!(ticket.exists());
        let left = registry
            .database
            .with(|connection| worktree_rows::active_of_project(connection, "p"))
            .expect("aktive");
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].branch, "feat/unsafe");
        assert!(left[0].release_requested_at.is_some());
        assert_eq!(left[0].release_requested_by, None);
    }

    #[test]
    fn unmanaged_worktree_folders_are_listed_and_adopted_without_a_base() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let old = fixture.base.path().join("work").join("repo-wt-alt");
        git(
            &fixture.repo,
            &["worktree", "add", "-q", "-b", "alt", &old.to_string_lossy()],
        );
        let listed = registry.worktree_list("p").expect("Liste");
        assert_eq!(listed.unmanaged.len(), 1);
        assert_eq!(listed.unmanaged[0].branch.as_deref(), Some("alt"));
        let adopted = registry
            .worktree_adopt("p", &[old.to_string_lossy().into_owned()])
            .expect("übernommen");
        assert!(adopted.unmanaged.is_empty());
        assert_eq!(adopted.worktrees.len(), 1);
        assert_eq!(adopted.worktrees[0].origin, WorktreeOrigin::Adopted);
        assert_eq!(adopted.worktrees[0].base, None);
        assert!(
            registry
                .worktree_adopt("p", &["/gibt/es/nicht".to_owned()])
                .is_err()
        );
    }

    #[test]
    fn adopting_a_valid_and_an_invalid_path_adopts_nothing() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let old = fixture.base.path().join("work").join("repo-wt-alt");
        git(
            &fixture.repo,
            &["worktree", "add", "-q", "-b", "alt", &old.to_string_lossy()],
        );
        let result = registry.worktree_adopt(
            "p",
            &[
                old.to_string_lossy().into_owned(),
                "/gibt/es/nicht".to_owned(),
            ],
        );
        assert!(result.is_err());
        let listed = registry.worktree_list("p").expect("Liste");
        assert!(listed.worktrees.is_empty(), "nichts übernommen");
        assert_eq!(listed.unmanaged.len(), 1, "der gültige bleibt Bestand");
    }

    #[test]
    fn a_database_error_while_adopting_leaves_no_worktree_adopted() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let work = fixture.base.path().join("work");
        let paths: Vec<String> = ["repo-wt-a", "repo-wt-b"]
            .iter()
            .map(|name| {
                let folder = work.join(name);
                git(
                    &fixture.repo,
                    &[
                        "worktree",
                        "add",
                        "-q",
                        "-b",
                        name,
                        &folder.to_string_lossy(),
                    ],
                );
                folder.to_string_lossy().into_owned()
            })
            .collect();
        // Der zweite Eintrag scheitert in der Datenbank.
        registry
            .database
            .with(|connection| {
                connection.execute_batch(
                    "CREATE TRIGGER fail_second BEFORE INSERT ON worktrees WHEN NEW.path LIKE '%repo-wt-b' \
                     BEGIN SELECT RAISE(ABORT, 'Probe'); END",
                )?;
                Ok(())
            })
            .expect("Auslöser");
        assert!(registry.worktree_adopt("p", &paths).is_err());
        assert!(
            registry.active_worktrees("p").expect("aktive").is_empty(),
            "der erste Eintrag bleibt nicht stehen"
        );
    }

    #[test]
    fn a_user_create_reports_a_change_only_when_a_worktree_arose() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let scarce = |_: &Path| Ok((GB, 9 * GB, "v".to_owned()));
        let (created, changed) =
            registry.worktree_create_with("p", "repo", "feat/neu", None, &scarce);
        created.expect_err("kein Platz");
        assert!(!changed, "kein Platz: nichts geändert");
        let (created, changed) =
            registry.worktree_create_with("p", "repo", "feat/neu", None, &plenty);
        created.expect("angelegt");
        assert!(changed);
        let (created, changed) =
            registry.worktree_create_with("p", "repo", "feat/neu", None, &plenty);
        created.expect("schon angelegt");
        assert!(!changed, "schon angelegt ändert nichts");
    }

    #[test]
    fn a_worktree_whose_folder_is_gone_is_missing_and_can_be_forgotten() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let view = create(&registry, "feat/gone");
        assert!(registry.worktree_forget("p", view.id).is_err());
        fs::remove_dir_all(&view.path).expect("löschen");
        let listed = registry.worktree_list("p").expect("Liste");
        assert!(listed.worktrees[0].state.missing);
        let after = registry.worktree_forget("p", view.id).expect("ausgetragen");
        assert!(after.worktrees.is_empty());
    }

    #[test]
    fn a_hand_made_worktree_in_the_repository_is_unmanaged_and_adoptable() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let old = fixture.repo.join(".worktrees").join("alt");
        git(
            &fixture.repo,
            &["worktree", "add", "-q", "-b", "alt", &old.to_string_lossy()],
        );
        let listed = registry.worktree_list("p").expect("Liste");
        assert_eq!(listed.unmanaged.len(), 1);
        assert_eq!(listed.unmanaged[0].branch.as_deref(), Some("alt"));
        let adopted = registry
            .worktree_adopt("p", &[old.to_string_lossy().into_owned()])
            .expect("übernommen");
        assert!(adopted.unmanaged.is_empty());
        assert_eq!(adopted.worktrees.len(), 1);
        assert_eq!(adopted.worktrees[0].origin, WorktreeOrigin::Adopted);
    }

    #[test]
    fn an_unmanaged_folder_in_the_repository_blocks_a_new_worktree_with_a_hint_to_adopt_it() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let old = fixture.repo.join(".worktrees").join("alt");
        git(
            &fixture.repo,
            &["worktree", "add", "-q", "-b", "alt", &old.to_string_lossy()],
        );
        let error = registry
            .create_worktree("p", "repo", "alt", None, WorktreeOrigin::Tool, None)
            .expect_err("Bestand");
        assert!(error.message().contains("Bestand"), "{}", error.message());
    }

    #[test]
    fn an_existing_worktree_comes_back_after_the_location_changed() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        for (first, second) in [
            (
                WorktreeLocation::BesideRepository,
                WorktreeLocation::InRepository,
            ),
            (
                WorktreeLocation::InRepository,
                WorktreeLocation::BesideRepository,
            ),
        ] {
            let branch = format!("feat/{first:?}");
            set_location(&registry.database, first);
            let made = registry
                .create_worktree_with(
                    "p",
                    "repo",
                    &branch,
                    None,
                    WorktreeOrigin::Tool,
                    None,
                    &plenty,
                )
                .map(|created| created.view)
                .expect("angelegt");
            set_location(&registry.database, second);
            let again = registry
                .create_worktree_with(
                    "p",
                    "repo",
                    &branch,
                    None,
                    WorktreeOrigin::Tool,
                    None,
                    &plenty,
                )
                .map(|created| created.view)
                .expect("derselbe Worktree kommt zurück");
            assert_eq!(again.id, made.id);
            assert_eq!(again.path, made.path);
        }
    }

    #[test]
    fn an_unmanaged_folder_blocks_a_new_worktree_with_a_hint_to_adopt_it() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        set_location(&registry.database, WorktreeLocation::BesideRepository);
        let old = fixture.base.path().join("work").join("repo-wt-alt");
        git(
            &fixture.repo,
            &["worktree", "add", "-q", "-b", "alt", &old.to_string_lossy()],
        );
        let error = registry
            .create_worktree("p", "repo", "alt", None, WorktreeOrigin::Tool, None)
            .expect_err("Bestand");
        assert!(error.message().contains("Bestand"), "{}", error.message());
    }

    #[test]
    fn a_successful_create_drops_the_earlier_refusals_of_that_branch_only() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let scarce = |_: &Path| Ok((3 * GB, 9 * GB, "v".to_owned()));
        for branch in ["feat/x", "feat/y"] {
            registry
                .create_worktree_with(
                    "p",
                    "repo",
                    branch,
                    None,
                    WorktreeOrigin::Tool,
                    Some("m"),
                    &scarce,
                )
                .expect_err("kein Platz");
        }
        assert_eq!(registry.space_refusals("p").len(), 2);
        registry
            .create_worktree_with(
                "p",
                "repo",
                "feat/x",
                None,
                WorktreeOrigin::Tool,
                Some("m"),
                &plenty,
            )
            .expect("angelegt");
        let left: Vec<String> = registry
            .space_refusals("p")
            .into_iter()
            .map(|refusal| refusal.branch)
            .collect();
        assert_eq!(left, ["feat/y"]);
    }

    #[test]
    fn the_list_names_the_station_of_a_worktree_running_before_done() {
        let fixture = fixture();
        let registry = registry_for(&fixture);
        let view = registry
            .create_worktree_with(
                "p",
                "repo",
                "feat/s",
                None,
                WorktreeOrigin::Plan,
                Some("m"),
                &plenty,
            )
            .expect("angelegt")
            .view;
        assert_eq!(view.station, None);
        registry
            .database
            .with(|connection| {
                connection.execute_batch(&format!(
                    "INSERT INTO projects (id, name, created_at) VALUES ('p', 'V', 1.0); \
                     INSERT INTO implementations (id, project_id, name, created_at, master_session_id) \
                     VALUES ('i', 'p', 'U', 1.0, 'm'); \
                     INSERT INTO implementation_phases (id, implementation_id, position, key, title) \
                     VALUES ('ph', 'i', 0, 'a', 'A'); \
                     INSERT INTO implementation_stations (id, phase_id, position, stage, plan_id, worktree, \
                         started_at, worktree_id) \
                     VALUES ('old', 'ph', 0, 'Review', 'a-0', '{{\"path\":\"x\",\"access\":\"read\"}}', 1.0, {id}); \
                     INSERT INTO implementation_stations (id, phase_id, position, stage, plan_id, worktree, \
                         started_at, worktree_id) \
                     VALUES ('s', 'ph', 1, 'Umsetzung', 'a-1', '{{\"path\":\"x\"}}', 2.0, {id})",
                    id = view.id
                ))?;
                Ok(())
            })
            .expect("Stationen");
        let station_of = |registry: &SessionRegistry| {
            registry.worktree_list("p").expect("Liste").worktrees[0]
                .station
                .clone()
                .expect("Station")
        };
        let running = station_of(&registry);
        assert_eq!(
            (
                running.station_id.as_str(),
                running.label.as_str(),
                running.access,
                running.done
            ),
            ("s", "a-1 · Umsetzung", WorktreeAccess::Write, false),
            "die laufende vor der älteren"
        );
        registry
            .database
            .with(|connection| {
                connection.execute_batch(
                    "UPDATE implementation_stations SET reported_at = 3.0 WHERE id IN ('s', 'old')",
                )?;
                Ok(())
            })
            .expect("gemeldet");
        let reported = station_of(&registry);
        assert_eq!(
            (reported.station_id.as_str(), reported.done),
            ("s", true),
            "keine läuft mehr: die jüngste, fertig"
        );
    }
}
