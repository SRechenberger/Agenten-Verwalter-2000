//! Überwachung des Platzes und die Karten der Worktrees (ADR 093): der Takt `disk_tick`, der Aufräumvorschlag,
//! die Antworten auf „Worktree freigeben?“ und „Plattenplatz knapp“.
//!
//! Sperren: Gemessen wird nie unter einer Sperre der Registry. Der Takt misst in einem eigenen Thread,
//! höchstens einer zugleich; `disk_watch` ist nur kurz gesperrt, um eine fertige Messung einzutragen oder
//! die Karten zu lesen. Keine Methode hier sendet ein Ereignis oder eine Nachricht: Wer sie ruft
//! (`disk_tick`, die Befehle), meldet `worktrees://changed` und stellt die `SessionNotice`s zu.
use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use tauri::{AppHandle, Manager};

use super::worktree::{WorktreeRepository, emit_worktrees_changed, view_of};
use super::{SessionRegistry, now_ms};
use crate::dashboard::model::{ProjectFacts, WorktreeCardFacts};
use crate::db::implementations as implementation_rows;
use crate::db::projects as project_rows;
use crate::db::worktrees::{self as worktree_rows, WorktreeRow};
use crate::error::CommandError;
use crate::settings;
use crate::worktrees::cleanup::{self, Candidate, UnmanagedFact, WorktreeFact};
use crate::worktrees::managed;
use crate::worktrees::model::{
    CleanupItem, DiskAnswer, DiskCleanup, DiskSpace, RefusedRequest, ReleaseAnswer, ReleaseOutcome,
    SpaceRefusal, StockCleanup, UnmanagedWorktree, WorktreeCard,
};
use crate::worktrees::space::{self, GB, SpaceReading};
use crate::worktrees::watch::{DiskWatch, VolumeReading};
use crate::worktrees::{self};

const RELEASE_TITLE: &str = "Worktree freigeben?";
const DISK_TITLE: &str = "Plattenplatz knapp";

/// Eine Nachricht des Verwalters an eine Session, die der Aufrufer zustellt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionNotice {
    pub session_id: String,
    pub text: String,
}

/// Eine Station, die auf Platz für ihren Worktree wartet: Anzeige, geplanter Branch und der Ordner, auf
/// dessen Dateisystem er entstünde.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpaceWait {
    pub label: String,
    pub branch: Option<String>,
    pub parent: PathBuf,
}

/// Hält den Anspruch auf die Messung und gibt ihn zurück, auch wenn die Messung abbricht.
struct MeasuringGuard<'a>(&'a AtomicBool);

impl Drop for MeasuringGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[allow(
    clippy::cast_precision_loss,
    reason = "Größen in Byte, die ein f64 über die Tauri-Grenze trägt"
)]
fn as_f64(bytes: u64) -> f64 {
    bytes as f64
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Aus einer Größe in Byte, die als u64 begann"
)]
pub(super) fn as_u64(bytes: f64) -> u64 {
    bytes as u64
}

impl SessionRegistry {
    /// Die Stationen eines Vorhabens, die auf Platz warten, mit dem Branch, den ihr Plan nennt.
    pub fn space_waits(&self, project_id: &str) -> Vec<SpaceWait> {
        let waits: Vec<(String, String, PathBuf)> = self
            .lock_station_waits()
            .iter()
            .filter_map(|(station_id, wait)| match wait {
                super::StationWait::Space {
                    project_id: of,
                    label,
                    parent,
                    ..
                } if of == project_id => Some((station_id.clone(), label.clone(), parent.clone())),
                _ => None,
            })
            .collect();
        let mut found: Vec<SpaceWait> = waits
            .into_iter()
            .map(|(station_id, label, parent)| SpaceWait {
                branch: self
                    .database
                    .with(|connection| {
                        implementation_rows::station_worktree_spec(connection, &station_id)
                    })
                    .ok()
                    .flatten()
                    .and_then(|spec| spec.branch),
                label,
                parent,
            })
            .collect();
        found.sort_by(|left, right| left.label.cmp(&right.label));
        found
    }

    /// Die Vorhaben, die der Takt prüft: die mit Sessions in der Registry (nicht archivierte).
    fn disk_projects(&self) -> Vec<String> {
        let mut ids: HashSet<String> = self.lock_projects().keys().cloned().collect();
        ids.extend(
            self.lock_sessions()
                .values()
                .filter_map(|session| session.project_id().map(str::to_owned)),
        );
        let mut ids: Vec<String> = ids.into_iter().collect();
        ids.sort();
        ids
    }

    /// Wie viele Ablehnungen und wartende Stationen es gibt: Ändert sich die Zahl, ist die nächste Messung
    /// sofort fällig.
    fn pressure_now(&self) -> (usize, usize) {
        let refusals: usize = self.lock_worktree_refusals().values().map(Vec::len).sum();
        let waits: usize = self
            .lock_station_waits()
            .values()
            .filter(|wait| matches!(wait, super::StationWait::Space { .. }))
            .count();
        (refusals, waits)
    }

    /// Ob die nächste Messung fällig ist: seit der letzten sind `interval_ms` vergangen, oder es gibt neue
    /// Ablehnungen oder wartende Stationen.
    pub(crate) fn disk_check_due(&self, now: f64, interval_ms: f64) -> bool {
        let pressure = self.pressure_now();
        let watch = self.lock_disk_watch();
        watch
            .last_check
            .is_none_or(|last: f64| now - last >= interval_ms)
            || watch.pressure != pressure
    }

    /// Beansprucht die Messung; `false`, wenn schon eine läuft. Der Anspruch endet mit `MeasuringGuard`.
    pub(crate) fn claim_measuring(&self) -> bool {
        self.worktree_disk_measuring
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    /// Stellt die Nachrichten des Verwalters zu; eine Session, die es nicht mehr gibt, ändert nichts an der
    /// Antwort des Nutzers.
    pub fn deliver_notices(&self, app: &AppHandle, notices: Vec<SessionNotice>) {
        for notice in notices {
            if let Err(reason) = self.send_station_message(app, &notice.session_id, &notice.text) {
                eprintln!(
                    "Nachricht an die Session {} nicht zugestellt: {reason}",
                    notice.session_id
                );
            }
        }
    }

    /// Prüft den Platz sofort statt erst im nächsten Takt: Der Zeitpunkt der letzten Messung gilt als
    /// verstrichen, dann läuft `disk_tick`. Nach einer Änderung von Mindestbedarf, Warngrenze oder Takt.
    pub fn check_disks_now(&self, app: &AppHandle) {
        self.lock_disk_watch().last_check = None;
        self.disk_tick(app);
    }

    /// Vom Reaper bei jedem Tick (alle 15 s): Ist die nächste Messung fällig (alle `worktree_check_minutes`
    /// oder sofort, wenn eine Anforderung abgelehnt wurde oder eine Station wartet), misst ein eigener Thread
    /// den freien Platz je Dateisystem und die Größe der aktiven Worktrees und meldet danach
    /// `worktrees://changed`. Nie zwei Messungen zugleich; Laufendes läuft weiter.
    pub(crate) fn disk_tick(&self, app: &AppHandle) {
        let Ok(settings) = settings::load(&self.database) else {
            return;
        };
        let interval = f64::from(settings.worktree_check_minutes) * 60_000.0;
        if !self.disk_check_due(now_ms(), interval) || !self.claim_measuring() {
            return;
        }
        let thread_app = app.clone();
        let spawned = thread::Builder::new()
            .name("worktree-disk".to_owned())
            .spawn(move || {
                let registry = thread_app.state::<SessionRegistry>();
                let _guard = MeasuringGuard(&registry.worktree_disk_measuring);
                let (projects, notices) =
                    registry.check_disks_noticing(None, true, &space::free_space);
                registry.deliver_notices(&thread_app, notices);
                for project_id in projects {
                    emit_worktrees_changed(&thread_app, &project_id);
                }
            });
        if let Err(error) = spawned {
            self.worktree_disk_measuring.store(false, Ordering::Release);
            eprintln!("Messung des Plattenplatzes nicht gestartet: {error}");
        }
    }

    /// Misst den freien Platz je Vorhaben und Dateisystem (`only`: nur dieses Vorhaben) und trägt das Ergebnis
    /// in den Merker ein. Mit `measure` zählt es auch die Größe der aktiven Worktrees nach (`size_bytes`,
    /// `measured_at`) und die von Bestand und Build-Ordnern im Aufräumvorschlag. Gibt die geprüften
    /// Vorhaben zurück. Hält dabei keine Sperre der Registry.
    pub(crate) fn check_disks_with(
        &self,
        only: Option<&str>,
        measure: bool,
        free_space: &dyn Fn(&Path) -> io::Result<SpaceReading>,
    ) -> Vec<String> {
        self.check_disks_noticing(only, measure, free_space).0
    }

    /// `check_disks_with` und die Nachrichten „Platz ist frei“: Eine volle Messung (`only == None`) erledigt
    /// jede Ablehnung, deren Bedarf nach den aktuellen Einstellungen jetzt passt (wie nach dem Aufräumen).
    /// Der Aufrufer stellt die Nachrichten zu.
    pub(crate) fn check_disks_noticing(
        &self,
        only: Option<&str>,
        measure: bool,
        free_space: &dyn Fn(&Path) -> io::Result<SpaceReading>,
    ) -> (Vec<String>, Vec<SessionNotice>) {
        let Ok(settings) = settings::load(&self.database) else {
            return (Vec::new(), Vec::new());
        };
        let mut notices: Vec<SessionNotice> = Vec::new();
        let now = now_ms();
        let projects: Vec<String> = match only {
            Some(id) => vec![id.to_owned()],
            None => self.disk_projects(),
        };
        let mut checked: Vec<String> = Vec::new();
        for project_id in projects {
            let repositories: Vec<_> = self
                .worktree_repositories(&project_id)
                .into_iter()
                .filter(|repository| repository.has_git)
                .collect();
            if repositories.is_empty() {
                self.lock_disk_watch().forget_project(&project_id);
                continue;
            }
            if measure {
                self.measure_worktree_sizes(&project_id, now);
            }
            let mut volumes: BTreeMap<String, DiskSpace> = BTreeMap::new();
            for repository in &repositories {
                if let Ok(Some(disk)) = self.disk_of_with(repository, &settings, free_space) {
                    volumes
                        .entry(disk.volume.clone())
                        .and_modify(|known: &mut DiskSpace| {
                            known.need_bytes = known.need_bytes.max(disk.need_bytes);
                        })
                        .or_insert(disk);
                }
            }
            if only.is_none() {
                notices.extend(self.notices_after_cleanup(&project_id, free_space));
            }
            let waits = self.space_waits(&project_id);
            let refusals = visible_refusals(&self.space_refusals(&project_id), &waits);
            let mut proposal: Option<Vec<Candidate>> = None;
            let min_need = as_f64(u64::from(settings.worktree_min_need_gb) * GB);
            let seen: HashSet<String> = volumes.keys().cloned().collect();
            for (volume, disk) in volumes {
                let refused: Vec<RefusedRequest> = refusals
                    .iter()
                    .filter(|refusal| refusal.volume == volume)
                    .map(refused_of)
                    .collect();
                let waiting: Vec<String> = waits
                    .iter()
                    .filter(|wait| {
                        free_space(&wait.parent).is_ok_and(|(_, _, of): SpaceReading| of == volume)
                    })
                    .map(|wait| wait.label.clone())
                    .collect();
                let applies = disk.free_bytes < disk.warn_below_bytes
                    || !refused.is_empty()
                    || !waiting.is_empty();
                let items: Vec<CleanupItem> = if applies {
                    let all = proposal.get_or_insert_with(|| {
                        self.cleanup_candidates(&project_id, measure)
                            .unwrap_or_default()
                    });
                    all.iter()
                        .filter(|candidate| {
                            free_space(Path::new(&candidate.item.path))
                                .is_ok_and(|(_, _, of): SpaceReading| of == volume)
                        })
                        .map(|candidate| candidate.item.clone())
                        .collect()
                } else {
                    Vec::new()
                };
                self.lock_disk_watch().observe(
                    &project_id,
                    VolumeReading {
                        disk,
                        refused,
                        waiting,
                        proposal: items,
                    },
                    now,
                    min_need,
                );
            }
            self.lock_disk_watch().retain_volumes(&project_id, &seen);
            checked.push(project_id);
        }
        // Nur der Durchgang über alle Vorhaben setzt den Takt: Die Antwort in einem Vorhaben darf die Karte eines
        // anderen nicht verzögern.
        if only.is_none() {
            let pressure = self.pressure_now();
            let mut watch = self.lock_disk_watch();
            watch.last_check = Some(now);
            watch.pressure = pressure;
        }
        (checked, notices)
    }

    /// Misst die Größe der aktiven Worktrees des Vorhabens nach (ohne Sperre, ein Ordner nach dem anderen).
    fn measure_worktree_sizes(&self, project_id: &str, now: f64) {
        let Ok(rows) = self
            .database
            .with(|connection| worktree_rows::active_of_project(connection, project_id))
        else {
            return;
        };
        for row in rows {
            let path = Path::new(&row.path);
            if !path.exists() {
                continue;
            }
            let size = i64::try_from(space::dir_size(path)).unwrap_or(i64::MAX);
            // Ein Fehler beim Eintragen lässt die alte Größe stehen; der nächste Takt misst neu.
            let _ = self
                .database
                .with(|connection| worktree_rows::set_size(connection, row.id, size, now));
        }
    }

    /// Der Aufräumvorschlag des Vorhabens aus den aktiven Worktrees und dem Bestand. Misst den Zustand mit Git
    /// (ohne `origin` abzurufen) und mit `measure` die Größen.
    pub(crate) fn cleanup_candidates(
        &self,
        project_id: &str,
        measure: bool,
    ) -> Result<Vec<Candidate>, CommandError> {
        let rows = self
            .database
            .with(|connection| worktree_rows::active_of_project(connection, project_id))?;
        let repositories: Vec<_> = self
            .worktree_repositories(project_id)
            .into_iter()
            .filter(|repository| repository.has_git)
            .collect();
        let mut facts: Vec<WorktreeFact> = Vec::new();
        for row in &rows {
            let repository = PathBuf::from(&row.repository_path);
            let path = PathBuf::from(&row.path);
            let state = managed::state(&repository, &path, &row.branch, row.base.as_deref(), false);
            let working = self
                .database
                .with(|connection| worktree_rows::working_station(connection, row.id))?
                .is_some();
            let finished = self.database.with(|connection| {
                implementation_rows::worktree_has_finished_station(connection, row.id)
            })?;
            facts.push(WorktreeFact {
                id: row.id,
                repository,
                path,
                branch: row.branch.clone(),
                size_bytes: row.size_bytes.and_then(|size| u64::try_from(size).ok()),
                state,
                working,
                finished,
            });
        }
        let unmanaged = self.unmanaged_facts(&repositories)?;
        Ok(cleanup::proposal(&facts, &unmanaged, measure))
    }

    /// Der Bestand der Repositories mit Git: Worktrees, die Git kennt, der Verwalter in keinem Vorhaben führt.
    /// Mit dem Zustand aus Git (ohne `origin` abzurufen).
    fn unmanaged_facts(
        &self,
        repositories: &[WorktreeRepository],
    ) -> Result<Vec<UnmanagedFact>, CommandError> {
        let active: Vec<WorktreeRow> = self
            .database
            .with(|connection| worktree_rows::all_active(connection))?;
        let mut unmanaged: Vec<UnmanagedFact> = Vec::new();
        for repository in repositories {
            for entry in managed::wt_folders(&repository.path) {
                if active
                    .iter()
                    .any(|row| worktrees::same_repository(Path::new(&row.path), &entry.path))
                {
                    continue;
                }
                let state = managed::state(
                    &repository.path,
                    &entry.path,
                    entry.branch.as_deref().unwrap_or(""),
                    None,
                    false,
                );
                unmanaged.push(UnmanagedFact {
                    repository: repository.path.clone(),
                    path: entry.path,
                    branch: entry.branch,
                    state,
                });
            }
        }
        Ok(unmanaged)
    }

    /// „Bestand aufräumen“ öffnen (Story 503): je Repository mit Git `git worktree prune` und `git fetch origin`,
    /// danach der frische Bestand mit Zustand und Größe. Misst keinen Worktree des Verwalters.
    pub fn stock_prepare(&self, project_id: &str) -> Result<StockCleanup, CommandError> {
        let repositories: Vec<WorktreeRepository> = self
            .worktree_repositories(project_id)
            .into_iter()
            .filter(|repository| repository.has_git)
            .collect();
        let paths: Vec<PathBuf> = repositories
            .iter()
            .map(|repository| repository.path.clone())
            .collect();
        let prepared = cleanup::prepare_stock(&paths);
        let items = self
            .unmanaged_facts(&repositories)?
            .into_iter()
            .filter(|fact| !fact.state.missing)
            .map(|fact| UnmanagedWorktree {
                repository: repositories
                    .iter()
                    .find(|repository| {
                        worktrees::same_repository(&repository.path, &fact.repository)
                    })
                    .map(|repository| repository.name.clone())
                    .unwrap_or_default(),
                path: fact.path.to_string_lossy().into_owned(),
                branch: fact.branch,
                state: fact.state,
                size_bytes: Some(as_f64(space::dir_size(&fact.path))),
            })
            .collect();
        Ok(StockCleanup {
            items,
            fetched: prepared.fetched,
            fetch_failed: prepared.fetch_failed,
            pruned: prepared.pruned,
        })
    }

    /// „Bestand aufräumen“ löschen: nur, was jetzt im Vorschlag als Bestand steht (nie ein Worktree des
    /// Verwalters, nie mit `--force`); der Branch bleibt. Was sich nicht löschen lässt, steht in `failed`.
    pub fn stock_delete(
        &self,
        project_id: &str,
        paths: &[String],
    ) -> Result<DiskCleanup, CommandError> {
        let proposed = cleanup::stock_only(self.cleanup_candidates(project_id, false)?);
        let wanted: Vec<String> = paths
            .iter()
            .map(|path| format!("unmanaged:{path}"))
            .collect();
        Ok(cleanup::run(&wanted, &proposed, &mut |_: i64| {
            Err("Kein Bestand".to_owned())
        }))
    }

    fn lock_disk_watch(&self) -> std::sync::MutexGuard<'_, DiskWatch> {
        self.worktree_disk_watch
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Die Karten der Worktrees für die Momentaufnahme des Dashboards: je angeforderter Freigabe eine
    /// Karte „Worktree freigeben?“ (auch für archivierte Vorhaben), je knappem Dateisystem eine Karte
    /// „Plattenplatz knapp“. Liest nur den Merker des Takts und Git für die angeforderten Worktrees.
    pub(super) fn worktree_card_facts(
        &self,
        projects: &[ProjectFacts],
    ) -> Result<Vec<WorktreeCardFacts>, CommandError> {
        let mut cards: Vec<WorktreeCardFacts> = Vec::new();
        let requested: Vec<WorktreeRow> = self
            .database
            .with(|connection| worktree_rows::all_active(connection))?
            .into_iter()
            .filter(|row: &WorktreeRow| row.release_requested_at.is_some())
            .collect();
        if !requested.is_empty() {
            let archived = self
                .database
                .with(|connection| project_rows::load_archived(connection))?;
            for row in requested {
                let Some(project) = projects
                    .iter()
                    .find(|project: &&ProjectFacts| project.id == row.project_id)
                    .cloned()
                    .or_else(|| {
                        archived
                            .iter()
                            .find(|project| project.id == row.project_id)
                            .map(|project| ProjectFacts {
                                id: project.id.clone(),
                                name: project.name.clone(),
                                group_name: None,
                            })
                    })
                else {
                    continue;
                };
                let repositories = self.worktree_repositories(&row.project_id);
                let view = view_of(&row, &repositories);
                let (files, commits) = managed::unsafe_lists(
                    Path::new(&row.repository_path),
                    Path::new(&row.path),
                    &row.branch,
                    row.base.as_deref(),
                    &view.state,
                );
                cards.push(WorktreeCardFacts {
                    id: format!("worktree:{}:release:{}", row.project_id, row.id),
                    since: row.release_requested_at.unwrap_or_default(),
                    title: RELEASE_TITLE.to_owned(),
                    detail: row.release_reason.clone(),
                    project,
                    card: WorktreeCard::Release {
                        worktree: view,
                        files,
                        commits,
                        requested_by_session_id: row.release_requested_by.clone(),
                    },
                });
            }
        }
        for (project_id, card) in self.lock_disk_watch().visible() {
            let Some(project) = projects
                .iter()
                .find(|project: &&ProjectFacts| project.id == project_id)
            else {
                continue;
            };
            let disk = &card.reading.disk;
            cards.push(WorktreeCardFacts {
                id: format!("worktree:{project_id}:disk:{}", disk.volume),
                since: card.since,
                title: DISK_TITLE.to_owned(),
                detail: Some(format!(
                    "Frei {} GB auf {}, Warnschwelle {} GB, Bedarf ≈ {} GB.",
                    space::gb_text(as_u64(disk.free_bytes)),
                    disk.parent,
                    space::gb_text(as_u64(disk.warn_below_bytes)),
                    space::gb_text(as_u64(disk.need_bytes)),
                )),
                project: project.clone(),
                card: WorktreeCard::Disk {
                    disk: disk.clone(),
                    refused: card.reading.refused.clone(),
                    waiting: card.reading.waiting.clone(),
                    proposal: card.reading.proposal.clone(),
                },
            });
        }
        Ok(cards)
    }

    /// `worktree_answer`: beantwortet die Karte „Worktree freigeben?“. Gibt die Nachricht an die anfordernde
    /// Session zurück (ohne Session, beim Archivieren, gibt es keine). `back` gibt es nur mit anfordernder
    /// Session.
    pub fn answer_release(
        &self,
        project_id: &str,
        worktree_id: i64,
        answer: ReleaseAnswer,
    ) -> Result<Vec<SessionNotice>, CommandError> {
        let row = self.active_row(project_id, worktree_id)?;
        let session = row.release_requested_by.clone();
        let folder = row.path.clone();
        let text = match answer {
            ReleaseAnswer::Keep => {
                self.clear_release_request(project_id, worktree_id)?;
                format!("Der Nutzer behält {folder}.")
            }
            ReleaseAnswer::Back => {
                if session.is_none() {
                    return Err(CommandError::Worktree(
                        "Niemand hat diesen Worktree angefordert: Es gibt keine Session, die sichern könnte."
                            .to_owned(),
                    ));
                }
                self.clear_release_request(project_id, worktree_id)?;
                format!(
                    "Der Nutzer bittet: committe in {folder}; darfst du pushen, pushe. Gib ihn dann erneut frei \
                     (worktree_release): gepusht geht es ohne Rückfrage, sonst entscheidet der Nutzer im Postfach \
                     (Behalten oder Löschen)."
                )
            }
            ReleaseAnswer::Delete => {
                match self.worktree_release(project_id, worktree_id, true, None)? {
                    ReleaseOutcome::Deleted { .. } => {}
                    ReleaseOutcome::NotSafe { reason, .. }
                    | ReleaseOutcome::WaitsForUser { reason } => {
                        return Err(CommandError::Worktree(reason));
                    }
                }
                format!(
                    "Der Nutzer hat {folder} gelöscht; Branch {} bleibt.",
                    row.branch
                )
            }
        };
        Ok(session
            .map(|session_id: String| SessionNotice { session_id, text })
            .into_iter()
            .collect())
    }

    /// `disk_answer`: beantwortet die Karte „Plattenplatz knapp“ (`later` blendet alle Karten des Vorhabens
    /// aus). Nach `cleanup` bekommt jede abgelehnte Session, deren Bedarf jetzt passt, die Nachricht; wer
    /// weiter nicht passt, bleibt abgelehnt. Der Aufrufer stellt zu und stößt einen Durchgang der Warteschlange
    /// für wartende Stationen an.
    pub fn answer_disk(
        &self,
        project_id: &str,
        answer: &DiskAnswer,
    ) -> Result<(DiskCleanup, Vec<SessionNotice>), CommandError> {
        self.answer_disk_with(project_id, answer, &space::free_space)
    }

    pub(crate) fn answer_disk_with(
        &self,
        project_id: &str,
        answer: &DiskAnswer,
        free_space: &dyn Fn(&Path) -> io::Result<SpaceReading>,
    ) -> Result<(DiskCleanup, Vec<SessionNotice>), CommandError> {
        let items = match answer {
            DiskAnswer::Later => {
                self.lock_disk_watch().later(project_id);
                return Ok((
                    DiskCleanup {
                        freed_bytes: 0.0,
                        failed: Vec::new(),
                    },
                    Vec::new(),
                ));
            }
            DiskAnswer::Cleanup { items } => items,
        };
        // Der Vorschlag von jetzt, nicht der auf der Karte: Was inzwischen nicht mehr vorgeschlagen würde,
        // wird nicht gelöscht.
        let proposed = self.cleanup_candidates(project_id, false)?;
        let cleaned = cleanup::run(items, &proposed, &mut |worktree_id: i64| match self
            .worktree_release(project_id, worktree_id, false, None)
        {
            Ok(ReleaseOutcome::Deleted { freed_bytes, .. }) => Ok(freed_bytes.map_or(0, as_u64)),
            Ok(
                ReleaseOutcome::NotSafe { reason, .. } | ReleaseOutcome::WaitsForUser { reason },
            ) => Err(reason),
            Err(error) => Err(error.to_string()),
        });
        let notices = self.notices_after_cleanup(project_id, free_space);
        self.check_disks_with(Some(project_id), false, free_space);
        Ok((cleaned, notices))
    }

    /// Die Nachricht „Platz ist frei“ an jede abgelehnte Session, deren Bedarf jetzt passt; deren Ablehnung
    /// ist damit erledigt.
    fn notices_after_cleanup(
        &self,
        project_id: &str,
        free_space: &dyn Fn(&Path) -> io::Result<SpaceReading>,
    ) -> Vec<SessionNotice> {
        let mut notices: Vec<SessionNotice> = Vec::new();
        let mut done: Vec<SpaceRefusal> = Vec::new();
        let settings = settings::load(&self.database).ok();
        let repositories = self.worktree_repositories(project_id);
        let waits = self.space_waits(project_id);
        let waiting = waiting_branches(&waits);
        for refusal in self.space_refusals(project_id) {
            let free = free_space(Path::new(&refusal.parent)).map(|(free, _, _)| free);
            let Ok(free) = free else { continue };
            // Der Bedarf von jetzt: Der Nutzer kann den Mindestbedarf gesenkt haben.
            let need = settings
                .as_ref()
                .and_then(|settings| {
                    let target = repositories.iter().find(|candidate| {
                        worktrees::same_repository(&candidate.path, Path::new(&refusal.repository))
                    })?;
                    self.need_bytes(target, settings).ok()
                })
                .unwrap_or(refusal.need_bytes);
            if free < need {
                continue;
            }
            // Eine wartende Station startet der Durchgang der Warteschlange selbst: Der Master hört nichts.
            if let Some(session_id) = &refusal.session_id
                && !waiting.contains(refusal.branch.as_str())
                && !notices
                    .iter()
                    .any(|notice| notice.session_id == *session_id)
            {
                notices.push(SessionNotice {
                    session_id: session_id.clone(),
                    text: format!(
                        "Platz ist frei ({} GB). Fordere den Worktree erneut an.",
                        space::gb_text(free)
                    ),
                });
            }
            done.push(refusal);
        }
        // Nur die erledigten Einträge gehen: Was während der Messung dazukam, bleibt.
        let mut refusals = self.lock_worktree_refusals();
        if let Some(list) = refusals.get_mut(project_id) {
            list.retain(|refusal| !done.contains(refusal));
            if list.is_empty() {
                refusals.remove(project_id);
            }
        }
        notices
    }
}

/// Die Branches, auf die eine wartende Station schon wartet.
fn waiting_branches(waits: &[SpaceWait]) -> HashSet<&str> {
    waits
        .iter()
        .filter_map(|wait| wait.branch.as_deref())
        .collect()
}

/// Die Ablehnungen, die die Karte nennt: jeder Branch einmal (die jüngste), und keiner, auf den eine wartende
/// Station des Vorhabens schon wartet.
fn visible_refusals(refusals: &[SpaceRefusal], waits: &[SpaceWait]) -> Vec<SpaceRefusal> {
    let waiting = waiting_branches(waits);
    let mut kept: Vec<SpaceRefusal> = Vec::new();
    for refusal in refusals
        .iter()
        .rev()
        .filter(|refusal| !waiting.contains(refusal.branch.as_str()))
    {
        if !kept.iter().any(|known| known.branch == refusal.branch) {
            kept.push(refusal.clone());
        }
    }
    kept.reverse();
    kept
}

fn refused_of(refusal: &SpaceRefusal) -> RefusedRequest {
    RefusedRequest {
        session_id: refusal.session_id.clone(),
        branch: refusal.branch.clone(),
        need_bytes: as_f64(refusal.need_bytes),
        free_bytes: as_f64(refusal.free_bytes),
        at: refusal.at,
    }
}

#[cfg(test)]
mod tests;
