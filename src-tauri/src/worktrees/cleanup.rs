//! Aufräumvorschlag der Karte „Plattenplatz knapp“ (ADR 093): was der Nutzer löschen kann, um Platz zu
//! schaffen, und das Löschen. Kein Tauri, keine Datenbank: Worktrees und Stationen kommen als Fakten herein,
//! das Löschen eines Worktrees als Funktion (die Registry gibt ihn frei).
//!
//! Gelöscht wird nur, was ausdrücklich gewählt ist **und** im aktuellen Vorschlag steht: Wer einen Eintrag
//! aus einem älteren Vorschlag wählt, der heute nicht mehr vorgeschlagen würde (der Worktree wurde
//! beschrieben, die Station läuft wieder), bekommt ihn in `failed` und nichts wird angefasst.
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::managed;
use super::model::{CleanupItem, CleanupKind, DiskCleanup, WorktreeState};
use super::space::dir_size;
use crate::git;

/// Name und Marke eines Build-Ordners: `target` mit `CACHEDIR.TAG` (Cargo legt sie an).
const BUILD_FOLDER: &str = "target";
const CACHE_TAG: &str = "CACHEDIR.TAG";
/// So tief unter dem Worktree sucht der Vorschlag Build-Ordner: `<wt>/target` und `<wt>/<x>/target`.
const BUILD_DEPTH: usize = 2;

/// Ein aktiver Worktree des Vorhabens, wie der Vorschlag ihn sieht.
#[derive(Debug, Clone)]
pub struct WorktreeFact {
    pub id: i64,
    /// Haupt-Checkout oder inneres Repository, zu dem er gehört.
    pub repository: PathBuf,
    pub path: PathBuf,
    pub branch: String,
    /// Die zuletzt gemessene Größe.
    pub size_bytes: Option<u64>,
    pub state: WorktreeState,
    /// Eine Station arbeitet gerade darin: nichts davon wird vorgeschlagen.
    pub working: bool,
    /// Eine Station hat ihn bekommen und fertig gemeldet: ihr Build-Ordner wird angeboten.
    pub finished: bool,
}

/// Bestand: ein Worktree-Ordner (`.worktrees/` oder `-wt-`), den Git kennt und der Verwalter nicht führt.
#[derive(Debug, Clone)]
pub struct UnmanagedFact {
    pub repository: PathBuf,
    pub path: PathBuf,
    pub branch: Option<String>,
    pub state: WorktreeState,
}

/// Ein Eintrag des Vorschlags mit dem, was zum Löschen gehört und nicht über die Tauri-Grenze geht.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub item: CleanupItem,
    /// Das Repository, aus dem Git den Bestand entfernt.
    pub repository: PathBuf,
    pub worktree_id: Option<i64>,
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[allow(
    clippy::cast_precision_loss,
    reason = "Größen in Byte, die ein f64 über die Tauri-Grenze trägt"
)]
fn as_f64(bytes: u64) -> f64 {
    bytes as f64
}

/// `target`-Ordner mit `CACHEDIR.TAG` bis `BUILD_DEPTH` unter `root`. Verweise und `.git` werden nicht
/// betreten; ein `target` ohne Marke gehört dem Nutzer und wird nicht angeboten.
pub fn build_folders(root: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    let mut level: Vec<PathBuf> = vec![root.to_path_buf()];
    for _ in 0..BUILD_DEPTH {
        let mut next: Vec<PathBuf> = Vec::new();
        for dir in &level {
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            let mut children: Vec<PathBuf> = entries
                .flatten()
                .filter(|entry| {
                    fs::symlink_metadata(entry.path()).is_ok_and(|metadata| metadata.is_dir())
                })
                .map(|entry| entry.path())
                .collect();
            children.sort();
            for child in children {
                let name = child.file_name().map(|name| name.to_string_lossy());
                if name.as_deref() == Some(BUILD_FOLDER) {
                    if is_build_folder(&child) {
                        found.push(child);
                    }
                } else if name.as_deref() != Some(".git") {
                    next.push(child);
                }
            }
        }
        level = next;
    }
    found
}

/// Ein Build-Ordner im Sinn des Vorschlags: heißt `target` und trägt die Marke.
fn is_build_folder(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name == BUILD_FOLDER)
        && path.join(CACHE_TAG).is_file()
        && fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
}

/// Der Aufräumvorschlag in der Reihenfolge der Karte: Worktrees, Bestand, Build-Ordner.
///
/// - Ein Worktree ohne laufende Station, der sicher ist (nichts geht beim Löschen verloren), ist
///   vorgewählt. Ein unsicherer oder verwaister steht nicht darin: Der Nutzer gibt ihn auf seiner Karte
///   oder in der Liste frei.
/// - Bestand, der sauber und gemergt ist, ist vorgewählt; anderer Bestand steht darin, ohne Vorwahl.
/// - Build-Ordner in Worktrees, deren Station fertig gemeldet hat, sind nie vorgewählt (E15): Die nächste
///   Station baut sonst von vorn.
///
/// Mit `measure` steht die Größe von Bestand und Build-Ordnern dabei (das kostet Zeit); die der Worktrees
/// kommt aus der letzten Messung.
pub fn proposal(
    worktrees: &[WorktreeFact],
    unmanaged: &[UnmanagedFact],
    measure: bool,
) -> Vec<Candidate> {
    let size_of = |path: &Path| measure.then(|| dir_size(path));
    let mut items: Vec<Candidate> = Vec::new();
    for fact in worktrees
        .iter()
        .filter(|fact| !fact.working && !fact.state.missing && fact.state.is_safe())
    {
        let how = if fact.state.merged {
            "gemergt"
        } else {
            "gepusht"
        };
        items.push(Candidate {
            item: CleanupItem {
                id: format!("worktree:{}", fact.id),
                kind: CleanupKind::Worktree,
                path: path_text(&fact.path),
                description: format!("Worktree {}: sauber und {how}", fact.branch),
                size_bytes: fact.size_bytes.map(as_f64),
                preselected: true,
            },
            repository: fact.repository.clone(),
            worktree_id: Some(fact.id),
        });
    }
    for fact in unmanaged.iter().filter(|fact| !fact.state.missing) {
        let clean = fact.state.dirty_files == 0;
        let preselected = clean && fact.state.merged;
        let branch = fact.branch.as_deref().unwrap_or("losgelöst");
        let note = match (clean, fact.state.merged) {
            (true, true) => "sauber und gemergt".to_owned(),
            (true, false) => "sauber, nicht gemergt".to_owned(),
            (false, _) if fact.state.dirty_files == 1 => "1 ungesicherte Datei".to_owned(),
            (false, _) => format!("{} ungesicherte Dateien", fact.state.dirty_files),
        };
        items.push(Candidate {
            item: CleanupItem {
                id: format!("unmanaged:{}", path_text(&fact.path)),
                kind: CleanupKind::Unmanaged,
                path: path_text(&fact.path),
                description: format!("Bestand {branch}: {note}"),
                size_bytes: size_of(&fact.path).map(as_f64),
                preselected,
            },
            repository: fact.repository.clone(),
            worktree_id: None,
        });
    }
    for fact in worktrees
        .iter()
        .filter(|fact| fact.finished && !fact.working && !fact.state.missing)
    {
        for folder in build_folders(&fact.path) {
            let size = size_of(&folder);
            items.push(Candidate {
                item: CleanupItem {
                    id: format!("build:{}", path_text(&folder)),
                    kind: CleanupKind::Build,
                    path: path_text(&folder),
                    description: format!(
                        "Build-Ordner im Worktree {}, die Station ist fertig",
                        fact.branch
                    ),
                    size_bytes: size.map(as_f64),
                    preselected: false,
                },
                repository: fact.repository.clone(),
                worktree_id: None,
            });
        }
    }
    items
}

/// Was `prepare_stock` getan hat: Abrufe, die gelangen und scheiterten, und die Ordner der Einträge ohne
/// Ordner, die `git worktree prune` ausgetragen hat.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StockPrepared {
    pub fetched: u32,
    pub fetch_failed: u32,
    pub pruned: Vec<String>,
}

/// Bereitet „Bestand aufräumen“ vor: je Repository `git worktree prune` und `git fetch origin`, damit „gemergt“
/// dem Stand von `origin` entspricht. Als bereinigt gilt ein Eintrag, der vorher keinen Ordner hatte und nachher
/// nicht mehr gelistet ist (ein gesperrter oder ein gescheiterter `prune` zählt nicht). Scheitert der Abruf,
/// zählt er nur als gescheitert: Der Zustand ist dann der vom letzten Abruf.
pub fn prepare_stock(repositories: &[PathBuf]) -> StockPrepared {
    let mut prepared = StockPrepared::default();
    for repository in repositories {
        let without_folder: Vec<PathBuf> = managed::wt_folders(repository)
            .into_iter()
            .map(|entry| entry.path)
            .filter(|path| !path.exists())
            .collect();
        let _ = git::worktree_prune(repository);
        let after: Vec<PathBuf> = managed::wt_folders(repository)
            .into_iter()
            .map(|entry| entry.path)
            .collect();
        prepared.pruned.extend(
            without_folder
                .iter()
                .filter(|path| !after.contains(path))
                .map(|path| path_text(path)),
        );
        if git::fetch_origin(repository).is_ok() {
            prepared.fetched += 1;
        } else {
            prepared.fetch_failed += 1;
        }
    }
    prepared
}

/// Nur der Bestand aus einem Vorschlag: „Bestand aufräumen“ bietet nie einen Worktree des Verwalters an.
pub fn stock_only(proposal: Vec<Candidate>) -> Vec<Candidate> {
    proposal
        .into_iter()
        .filter(|candidate| candidate.item.kind == CleanupKind::Unmanaged)
        .collect()
}

/// Wie wichtig die Reihenfolge ist: erst Build-Ordner, dann Bestand, zuletzt Worktrees. Ein Build-Ordner
/// im Worktree, der mit gewählt ist, ist dann schon weg (und gilt als erledigt), nicht als Fehler.
fn rank(kind: CleanupKind) -> u8 {
    match kind {
        CleanupKind::Build => 0,
        CleanupKind::Unmanaged => 1,
        CleanupKind::Worktree => 2,
    }
}

/// Löscht die gewählten Einträge, soweit sie im Vorschlag `proposed` stehen. `delete_worktree` gibt den
/// Worktree mit der Nummer frei (wie „Freigeben“ des Nutzers, ohne `force`) und liefert die freigewordenen
/// Bytes oder den Grund. Was nicht im Vorschlag steht oder sich nicht löschen lässt, steht in `failed`.
pub fn run(
    wanted: &[String],
    proposed: &[Candidate],
    delete_worktree: &mut dyn FnMut(i64) -> Result<u64, String>,
) -> DiskCleanup {
    let mut failed: Vec<String> = Vec::new();
    let mut chosen: Vec<&Candidate> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for id in wanted {
        if !seen.insert(id.as_str()) {
            continue;
        }
        match proposed
            .iter()
            .find(|candidate: &&Candidate| candidate.item.id == *id)
        {
            Some(candidate) => chosen.push(candidate),
            None => failed.push(id.clone()),
        }
    }
    chosen.sort_by_key(|candidate: &&Candidate| rank(candidate.item.kind));
    let mut freed: u64 = 0;
    for candidate in chosen {
        let path = Path::new(&candidate.item.path);
        let outcome: Result<u64, ()> = match candidate.item.kind {
            CleanupKind::Build => delete_build_folder(path),
            CleanupKind::Unmanaged => remove_unmanaged(&candidate.repository, path),
            CleanupKind::Worktree => candidate
                .worktree_id
                .ok_or(())
                .and_then(|id: i64| delete_worktree(id).map_err(|_: String| ())),
        };
        match outcome {
            Ok(bytes) => freed = freed.saturating_add(bytes),
            Err(()) => failed.push(candidate.item.id.clone()),
        }
    }
    DiskCleanup {
        freed_bytes: as_f64(freed),
        failed,
    }
}

/// Löscht einen Build-Ordner. Ein Ordner, der nicht mehr da ist (der Worktree wurde mit gelöscht), ist
/// erledigt; einer, der kein Build-Ordner mehr ist, wird nicht angefasst.
fn delete_build_folder(path: &Path) -> Result<u64, ()> {
    if !path.exists() {
        return Ok(0);
    }
    if !is_build_folder(path) {
        return Err(());
    }
    let size = dir_size(path);
    fs::remove_dir_all(path).map_err(|_| ())?;
    Ok(size)
}

/// Entfernt Bestand mit `git worktree remove` ohne `--force`: Git verweigert bei Änderungen.
fn remove_unmanaged(repository: &Path, path: &Path) -> Result<u64, ()> {
    let size = dir_size(path);
    git::worktree_remove(repository, path).map_err(|_| ())?;
    let _ = git::worktree_prune(repository);
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worktrees::test_support::TempDir;

    fn safe() -> WorktreeState {
        WorktreeState {
            missing: false,
            dirty_files: 0,
            unpushed_commits: 0,
            pushed: true,
            merged: false,
        }
    }

    fn fact(id: i64, path: &Path, state: WorktreeState) -> WorktreeFact {
        WorktreeFact {
            id,
            repository: PathBuf::from("repo"),
            path: path.to_path_buf(),
            branch: format!("feat/{id}"),
            size_bytes: Some(5),
            state,
            working: false,
            finished: false,
        }
    }

    fn make_build(root: &Path, relative: &str, tagged: bool) -> PathBuf {
        let folder = root.join(relative);
        fs::create_dir_all(&folder).expect("Ordner");
        fs::write(folder.join("artifact.bin"), vec![0u8; 100]).expect("Datei");
        if tagged {
            fs::write(
                folder.join(CACHE_TAG),
                "Signature: 8a477f597d28d172789f06886806bc55",
            )
            .expect("Marke");
        }
        folder
    }

    #[test]
    fn build_folders_are_target_folders_with_a_cache_tag_up_to_depth_two() {
        let dir = TempDir::new("cleanup-build");
        let first = make_build(dir.path(), "target", true);
        let second = make_build(dir.path(), "src-tauri/target", true);
        make_build(dir.path(), "plain/target", false);
        make_build(dir.path(), "a/b/target", true);
        make_build(dir.path(), "other/not-target", true);
        make_build(dir.path(), ".git/target", true);
        assert_eq!(build_folders(dir.path()), vec![first, second]);
    }

    #[test]
    fn the_build_folder_of_a_finished_station_is_offered_but_not_preselected() {
        let dir = TempDir::new("cleanup-finished");
        let build = make_build(dir.path(), "target", true);
        let mut done = fact(1, dir.path(), safe());
        done.finished = true;
        let proposed = proposal(&[done.clone()], &[], true);
        let offered: Vec<&CleanupItem> = proposed
            .iter()
            .map(|candidate| &candidate.item)
            .filter(|item| item.kind == CleanupKind::Build)
            .collect();
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].id, format!("build:{}", build.display()));
        assert!(!offered[0].preselected);
        assert_eq!(offered[0].size_bytes, Some(100.0 + 43.0));
        // Ohne fertig gemeldete Station, mit laufender Station und für einen fehlenden Ordner: keiner.
        for other in [
            WorktreeFact {
                finished: false,
                ..done.clone()
            },
            WorktreeFact {
                working: true,
                ..done.clone()
            },
            WorktreeFact {
                state: WorktreeState {
                    missing: true,
                    ..safe()
                },
                ..done
            },
        ] {
            assert!(
                proposal(&[other], &[], false)
                    .iter()
                    .all(|candidate| candidate.item.kind != CleanupKind::Build)
            );
        }
    }

    #[test]
    fn a_safe_worktree_and_merged_unmanaged_folder_are_preselected() {
        let dir = TempDir::new("cleanup-preselect");
        let dirty = WorktreeState {
            dirty_files: 2,
            ..safe()
        };
        let unpushed = WorktreeState {
            unpushed_commits: 1,
            pushed: false,
            ..safe()
        };
        let worktrees = [
            fact(1, &dir.path().join("a"), safe()),
            fact(2, &dir.path().join("b"), dirty),
            fact(3, &dir.path().join("c"), unpushed),
            WorktreeFact {
                working: true,
                ..fact(4, &dir.path().join("d"), safe())
            },
            fact(
                5,
                &dir.path().join("e"),
                WorktreeState {
                    missing: true,
                    ..safe()
                },
            ),
        ];
        let merged = WorktreeState {
            merged: true,
            ..WorktreeState::default()
        };
        let unmanaged = |name: &str, state: WorktreeState| UnmanagedFact {
            repository: PathBuf::from("repo"),
            path: dir.path().join(name),
            branch: Some(name.to_owned()),
            state,
        };
        let proposed = proposal(
            &worktrees,
            &[
                unmanaged("old-merged", merged),
                unmanaged("old-open", WorktreeState::default()),
                unmanaged(
                    "old-dirty",
                    WorktreeState {
                        dirty_files: 1,
                        ..merged
                    },
                ),
            ],
            false,
        );
        let flags: Vec<(String, bool)> = proposed
            .iter()
            .map(|candidate| {
                let name = Path::new(&candidate.item.path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                (name, candidate.item.preselected)
            })
            .collect();
        assert_eq!(
            flags,
            [
                ("a".to_owned(), true),
                ("old-merged".to_owned(), true),
                ("old-open".to_owned(), false),
                ("old-dirty".to_owned(), false),
            ]
        );
        assert_eq!(proposed[0].item.id, "worktree:1");
        assert_eq!(proposed[0].item.kind, CleanupKind::Worktree);
        assert!(proposed[1].item.id.starts_with("unmanaged:"));
    }

    #[test]
    fn run_deletes_only_what_is_chosen_and_proposed_and_reports_the_rest() {
        let dir = TempDir::new("cleanup-run");
        let wanted_build = make_build(&dir.path().join("wt"), "target", true);
        let other_build = make_build(&dir.path().join("wt2"), "target", true);
        let mut done = fact(1, &dir.path().join("wt"), safe());
        done.finished = true;
        let mut done2 = fact(2, &dir.path().join("wt2"), safe());
        done2.finished = true;
        let proposed = proposal(&[done, done2], &[], false);
        let mut released: Vec<i64> = Vec::new();
        let result = run(
            &[
                format!("build:{}", wanted_build.display()),
                "worktree:1".to_owned(),
                "worktree:99".to_owned(),
                "build:/nowhere/target".to_owned(),
                format!("build:{}", wanted_build.display()),
            ],
            &proposed,
            &mut |id| {
                released.push(id);
                Ok(7)
            },
        );
        assert!(!wanted_build.exists());
        assert!(other_build.exists(), "nicht gewählt, nicht gelöscht");
        assert_eq!(released, [1]);
        assert_eq!(result.failed, ["worktree:99", "build:/nowhere/target"]);
        assert!((result.freed_bytes - (143.0 + 7.0)).abs() < f64::EPSILON);
    }

    #[test]
    fn a_refused_worktree_deletion_is_reported_as_failed() {
        let dir = TempDir::new("cleanup-refused");
        let proposed = proposal(&[fact(1, dir.path(), safe())], &[], false);
        let result = run(&["worktree:1".to_owned()], &proposed, &mut |_| {
            Err("Nicht sicher".to_owned())
        });
        assert_eq!(result.failed, ["worktree:1"]);
        assert!(result.freed_bytes.abs() < f64::EPSILON);
    }

    #[test]
    fn a_folder_that_is_no_build_folder_any_more_is_not_deleted() {
        let dir = TempDir::new("cleanup-retag");
        let build = make_build(dir.path(), "target", true);
        let mut done = fact(1, dir.path(), safe());
        done.finished = true;
        let proposed = proposal(&[done], &[], false);
        fs::remove_file(build.join(CACHE_TAG)).expect("Marke weg");
        let result = run(
            &[format!("build:{}", build.display())],
            &proposed,
            &mut |_| Ok(0),
        );
        assert_eq!(result.failed, [format!("build:{}", build.display())]);
        assert!(build.exists());
    }

    #[test]
    fn the_build_folder_description_leaves_the_size_to_the_card() {
        let dir = TempDir::new("cleanup-text");
        make_build(dir.path(), "target", true);
        let mut done = fact(1, dir.path(), safe());
        done.finished = true;
        let proposed = proposal(&[done], &[], true);
        let build = proposed
            .iter()
            .map(|candidate| &candidate.item)
            .find(|item| item.kind == CleanupKind::Build)
            .expect("Build-Ordner");
        assert_eq!(
            build.description,
            "Build-Ordner im Worktree feat/1, die Station ist fertig"
        );
    }

    #[test]
    fn one_unsaved_file_of_an_unmanaged_folder_is_singular() {
        let unmanaged = |dirty_files: u32| UnmanagedFact {
            repository: PathBuf::from("repo"),
            path: PathBuf::from("wt"),
            branch: Some("b".to_owned()),
            state: WorktreeState {
                dirty_files,
                ..safe()
            },
        };
        let describe = |dirty_files: u32| {
            proposal(&[], &[unmanaged(dirty_files)], false)[0]
                .item
                .description
                .clone()
        };
        assert_eq!(describe(1), "Bestand b: 1 ungesicherte Datei");
        assert_eq!(describe(2), "Bestand b: 2 ungesicherte Dateien");
    }

    /// Ein Haupt-Checkout mit `origin` und ein Worktree `repo-wt-<name>` daneben, den der Verwalter nicht führt.
    fn stock_worktree(fixture: &crate::worktrees::test_support::Fixture, name: &str) -> PathBuf {
        let folder = fixture.repo.with_file_name(format!("repo-wt-{name}"));
        crate::worktrees::test_support::git(
            &fixture.repo,
            &[
                "worktree",
                "add",
                "-b",
                name,
                &folder.to_string_lossy(),
                "origin/dev",
            ],
        );
        folder
    }

    fn listed(repository: &Path) -> Vec<PathBuf> {
        git::worktree_list(repository)
            .expect("Liste")
            .into_iter()
            .map(|entry| entry.path)
            .collect()
    }

    #[test]
    fn prune_drops_a_stock_entry_without_a_folder_and_names_it() {
        let fixture = crate::worktrees::test_support::fixture();
        let gone = stock_worktree(&fixture, "gone");
        let kept = stock_worktree(&fixture, "kept");
        fs::remove_dir_all(&gone).expect("Ordner weg");
        let listed_gone = managed::wt_folders(&fixture.repo)
            .into_iter()
            .find(|entry| !entry.path.exists())
            .expect("von Git gelistet");
        let prepared = prepare_stock(std::slice::from_ref(&fixture.repo));
        assert_eq!(prepared.pruned, [path_text(&listed_gone.path)]);
        assert_eq!((prepared.fetched, prepared.fetch_failed), (1, 0));
        let after = managed::wt_folders(&fixture.repo);
        assert_eq!(after.len(), 1, "nur der mit Ordner bleibt: {after:?}");
        assert!(
            listed(&fixture.repo)
                .iter()
                .any(|path| path.ends_with("repo-wt-kept"))
        );
        assert!(kept.exists());
    }

    #[test]
    fn a_locked_entry_without_folder_is_not_reported_as_pruned() {
        let fixture = crate::worktrees::test_support::fixture();
        let gone = stock_worktree(&fixture, "gone");
        let locked = stock_worktree(&fixture, "locked");
        crate::worktrees::test_support::git(
            &fixture.repo,
            &["worktree", "lock", &locked.to_string_lossy()],
        );
        fs::remove_dir_all(&gone).expect("Ordner weg");
        fs::remove_dir_all(&locked).expect("Ordner weg");
        let listed_gone = managed::wt_folders(&fixture.repo)
            .into_iter()
            .find(|entry| entry.path.ends_with("repo-wt-gone"))
            .expect("von Git gelistet");
        let prepared = prepare_stock(std::slice::from_ref(&fixture.repo));
        assert_eq!(prepared.pruned, [path_text(&listed_gone.path)]);
        assert!(
            listed(&fixture.repo)
                .iter()
                .any(|path| path.ends_with("repo-wt-locked")),
            "der gesperrte Eintrag bleibt gelistet"
        );
        assert!(
            !listed(&fixture.repo)
                .iter()
                .any(|path| path.ends_with("repo-wt-gone"))
        );
    }

    #[test]
    fn a_failed_fetch_counts_and_keeps_the_stock() {
        let fixture = crate::worktrees::test_support::fixture();
        stock_worktree(&fixture, "old");
        crate::worktrees::test_support::git(&fixture.repo, &["remote", "remove", "origin"]);
        let prepared = prepare_stock(std::slice::from_ref(&fixture.repo));
        assert_eq!((prepared.fetched, prepared.fetch_failed), (0, 1));
        assert_eq!(managed::wt_folders(&fixture.repo).len(), 1);
    }

    #[test]
    fn only_stock_is_offered_for_cleaning_up() {
        let dir = TempDir::new("cleanup-stock-only");
        let stock = UnmanagedFact {
            repository: PathBuf::from("repo"),
            path: PathBuf::from("wt"),
            branch: None,
            state: safe(),
        };
        let all = proposal(&[fact(1, dir.path(), safe())], &[stock], false);
        assert_eq!(all.len(), 2);
        let only = stock_only(all);
        assert_eq!(only.len(), 1);
        assert_eq!(only[0].item.kind, CleanupKind::Unmanaged);
    }

    #[test]
    fn a_stock_folder_with_unsaved_files_is_not_removed_and_a_clean_one_is() {
        let fixture = crate::worktrees::test_support::fixture();
        let dirty = stock_worktree(&fixture, "dirty");
        let clean = stock_worktree(&fixture, "clean");
        fs::write(dirty.join("neu.txt"), "n\n").expect("Datei");
        let facts: Vec<UnmanagedFact> = managed::wt_folders(&fixture.repo)
            .into_iter()
            .map(|entry| UnmanagedFact {
                state: managed::state(&fixture.repo, &entry.path, "", None, false),
                repository: fixture.repo.clone(),
                path: entry.path,
                branch: entry.branch,
            })
            .collect();
        let proposed = stock_only(proposal(&[], &facts, false));
        let id_of = |folder: &Path| {
            proposed
                .iter()
                .find(|candidate| {
                    candidate
                        .item
                        .path
                        .ends_with(&*folder.file_name().expect("Name").to_string_lossy())
                })
                .map(|candidate| candidate.item.id.clone())
                .expect("vorgeschlagen")
        };
        let wanted = [id_of(&dirty), id_of(&clean)];
        let result = run(&wanted, &proposed, &mut |_| Err("kein Worktree".to_owned()));
        assert_eq!(result.failed, [wanted[0].clone()]);
        assert!(dirty.exists(), "ungesicherte Dateien bleiben");
        assert!(!clean.exists());
        assert!(
            crate::worktrees::test_support::git_succeeds(
                &fixture.repo,
                &["rev-parse", "--verify", "clean"]
            ),
            "der Branch bleibt"
        );
    }
}
