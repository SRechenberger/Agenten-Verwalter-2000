//! Karten der Worktrees (ADR 093): „Worktree freigeben?“ und „Plattenplatz knapp“ mit ihren Antworten, dem
//! Takt und dem Aufräumvorschlag, mit Wegwerf-Repository und eigenem Bare-Remote. Die Platzmessung ist in
//! jedem Test vorgegeben: der Temp-Ordner hat oft weniger als den Mindestbedarf frei.
use std::cell::Cell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::super::StationWait;
use super::*;
use crate::dashboard;
use crate::dashboard::model::{DashboardTask, DashboardTaskKind, Snapshot};
use crate::db::Database;
use crate::remote::RemoteControl;
use crate::sessions::model::SessionStatus;
use crate::worktrees::SessionRepository;
use crate::worktrees::model::{CleanupKind, WorktreeOrigin, WorktreeView};
use crate::worktrees::test_support::{Fixture, commit_file, fixture, git, plenty};

const NOW: f64 = 1_000_000.0;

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

fn project() -> ProjectFacts {
    ProjectFacts {
        id: "p".to_owned(),
        name: "V".to_owned(),
        group_name: None,
    }
}

fn create(registry: &SessionRegistry, branch: &str) -> WorktreeView {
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

/// Freier Platz in GB auf dem Dateisystem „v“.
fn free(gigabytes: u64) -> impl Fn(&Path) -> io::Result<SpaceReading> {
    move |_: &Path| Ok((gigabytes * GB, 500 * GB, "v".to_owned()))
}

fn check(registry: &SessionRegistry, space: &dyn Fn(&Path) -> io::Result<SpaceReading>) {
    assert_eq!(
        registry.check_disks_with(Some("p"), false, space),
        ["p".to_owned()]
    );
}

fn cards(registry: &SessionRegistry) -> Vec<DashboardTask> {
    let snapshot = Snapshot {
        projects: vec![project()],
        worktrees: registry.worktree_card_facts(&[project()]).expect("Karten"),
        ..Snapshot::default()
    };
    dashboard::build(&snapshot, NOW)
        .tasks
        .into_iter()
        .filter(|task| task.kind == DashboardTaskKind::Worktree)
        .collect()
}

fn disk_cards(registry: &SessionRegistry) -> Vec<DashboardTask> {
    cards(registry)
        .into_iter()
        .filter(|task| matches!(task.worktree, Some(WorktreeCard::Disk { .. })))
        .collect()
}

fn disk_of(task: &DashboardTask) -> (&DiskSpace, &[RefusedRequest], &[String], &[CleanupItem]) {
    let Some(WorktreeCard::Disk {
        disk,
        refused,
        waiting,
        proposal,
    }) = &task.worktree
    else {
        panic!("Karte „Plattenplatz knapp“ erwartet");
    };
    (disk, refused, waiting, proposal)
}

/// Ein Agent will `view` freigeben und bekommt die Bitte an den Nutzer.
fn request_release(registry: &SessionRegistry, view: &WorktreeView) {
    let outcome = registry
        .release_worktree("p", &view.path, Some("m"))
        .expect("Bitte");
    assert!(matches!(outcome, ReleaseOutcome::WaitsForUser { .. }));
}

/// Ein Worktree mit einem Commit, der nicht gepusht ist, und einer neuen Datei: nicht sicher.
fn unsafe_worktree(registry: &SessionRegistry, branch: &str) -> WorktreeView {
    let view = create(registry, branch);
    commit_file(Path::new(&view.path), "arbeit.txt", "a\n");
    fs::write(Path::new(&view.path).join("neu.txt"), "n\n").expect("Datei");
    view
}

fn is_active(registry: &SessionRegistry, id: i64) -> bool {
    registry.active_row("p", id).is_ok()
}

fn plan_with(registry: &SessionRegistry, worktree: &str) {
    registry
        .database
        .with(|connection| {
            connection.execute_batch(&format!(
                "INSERT INTO projects (id, name, created_at) VALUES ('p', 'V', 1.0); \
                 INSERT INTO implementations (id, project_id, name, created_at, master_session_id) \
                 VALUES ('i', 'p', 'U', 1.0, 'm'); \
                 INSERT INTO implementation_phases (id, implementation_id, position, key, title) \
                 VALUES ('ph', 'i', 0, 'a', 'A'); \
                 INSERT INTO implementation_stations (id, phase_id, position, stage, plan_id, worktree) \
                 VALUES ('s', 'ph', 0, 'Umsetzung', 'a-1', '{worktree}')"
            ))?;
            Ok(())
        })
        .expect("Plan");
}

#[test]
fn a_release_request_shows_a_worktree_card_with_files_and_commits() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let view = unsafe_worktree(&registry, "feat/a");
    assert!(cards(&registry).is_empty(), "ohne Bitte keine Karte");
    request_release(&registry, &view);
    let shown = cards(&registry);
    assert_eq!(shown.len(), 1);
    let task = &shown[0];
    assert_eq!(task.id, format!("worktree:p:release:{}", view.id));
    assert_eq!(task.title, "Worktree freigeben?");
    assert_eq!(task.project_name, "V");
    assert!(
        task.detail
            .as_deref()
            .is_some_and(|reason| reason.starts_with("Nicht sicher: ")),
        "{:?}",
        task.detail
    );
    let Some(WorktreeCard::Release {
        worktree,
        files,
        commits,
        requested_by_session_id,
    }) = &task.worktree
    else {
        panic!("Karte „Worktree freigeben?“ erwartet");
    };
    assert_eq!(worktree.id, view.id);
    assert_eq!(worktree.branch, "feat/a");
    assert_eq!(files, &["?? neu.txt".to_owned()]);
    assert_eq!(commits.len(), 1);
    assert!(commits[0].ends_with("arbeit.txt"), "{commits:?}");
    assert_eq!(requested_by_session_id.as_deref(), Some("m"));
}

#[test]
fn the_release_card_stays_for_an_archived_project() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    plan_with(&registry, "{}");
    let view = unsafe_worktree(&registry, "feat/a");
    request_release(&registry, &view);
    registry
        .database
        .with(|connection| {
            connection.execute_batch("UPDATE projects SET archived_at = 2.0 WHERE id = 'p'")?;
            Ok(())
        })
        .expect("archiviert");
    // Das Vorhaben steht nicht mehr unter den eigenen, nicht archivierten.
    let facts = registry.worktree_card_facts(&[]).expect("Karten");
    assert_eq!(facts.len(), 1);
    assert_eq!(facts[0].project.name, "V");
}

#[test]
fn keep_clears_the_request_and_tells_the_session() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let view = unsafe_worktree(&registry, "feat/a");
    request_release(&registry, &view);
    let notices = registry
        .answer_release("p", view.id, ReleaseAnswer::Keep)
        .expect("Antwort");
    assert_eq!(
        notices,
        [SessionNotice {
            session_id: "m".to_owned(),
            text: format!("Der Nutzer behält {}.", view.path),
        }]
    );
    assert!(
        registry
            .active_row("p", view.id)
            .expect("aktiv")
            .release_requested_at
            .is_none()
    );
    assert!(cards(&registry).is_empty());
    assert!(Path::new(&view.path).exists());
}

#[test]
fn back_tells_the_session_to_commit_and_push() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let view = unsafe_worktree(&registry, "feat/a");
    request_release(&registry, &view);
    let notices = registry
        .answer_release("p", view.id, ReleaseAnswer::Back)
        .expect("Antwort");
    assert_eq!(
        notices,
        [SessionNotice {
            session_id: "m".to_owned(),
            text: format!(
                "Der Nutzer bittet: committe in {}; darfst du pushen, pushe. Gib ihn dann erneut frei \
                 (worktree_release): gepusht geht es ohne Rückfrage, sonst entscheidet der Nutzer im Postfach \
                 (Behalten oder Löschen).",
                view.path
            ),
        }]
    );
    assert!(
        registry
            .active_row("p", view.id)
            .expect("aktiv")
            .release_requested_at
            .is_none()
    );
    assert!(Path::new(&view.path).exists());
}

#[test]
fn back_is_refused_without_a_requesting_session() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let view = unsafe_worktree(&registry, "feat/a");
    // Wie beim Archivieren: Die Bitte hat keine Session.
    registry
        .database
        .with(|connection| {
            worktree_rows::set_release_request(connection, view.id, 5.0, None, "Archiviert")
        })
        .expect("Bitte");
    let refused = registry
        .answer_release("p", view.id, ReleaseAnswer::Back)
        .expect_err("keine Session");
    assert!(refused.to_string().contains("keine Session"), "{refused}");
    assert!(
        registry
            .active_row("p", view.id)
            .expect("aktiv")
            .release_requested_at
            .is_some()
    );
    // „Behalten“ geht auch dann, ohne Nachricht.
    let notices = registry
        .answer_release("p", view.id, ReleaseAnswer::Keep)
        .expect("Antwort");
    assert!(notices.is_empty());
}

#[test]
fn delete_removes_the_worktree_and_keeps_the_branch() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let view = unsafe_worktree(&registry, "feat/a");
    request_release(&registry, &view);
    let notices = registry
        .answer_release("p", view.id, ReleaseAnswer::Delete)
        .expect("Antwort");
    assert_eq!(
        notices,
        [SessionNotice {
            session_id: "m".to_owned(),
            text: format!(
                "Der Nutzer hat {} gelöscht; Branch feat/a bleibt.",
                view.path
            ),
        }]
    );
    assert!(!Path::new(&view.path).exists());
    assert!(!is_active(&registry, view.id));
    assert_eq!(
        git(&fixture.repo, &["branch", "--list", "feat/a"]),
        "feat/a"
    );
    assert!(cards(&registry).is_empty());
}

#[test]
fn delete_is_refused_while_a_station_works_in_the_worktree() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    plan_with(&registry, "{}");
    let view = unsafe_worktree(&registry, "feat/a");
    request_release(&registry, &view);
    registry
        .database
        .with(|connection| {
            connection.execute(
                "UPDATE implementation_stations SET started_at = 1.0, worktree_id = ?1 WHERE id = 's'",
                [view.id],
            )?;
            Ok(())
        })
        .expect("Station läuft");
    let refused = registry
        .answer_release("p", view.id, ReleaseAnswer::Delete)
        .expect_err("die Station arbeitet");
    assert!(
        refused.to_string().contains("arbeitet noch darin"),
        "{refused}"
    );
    assert!(Path::new(&view.path).exists());
}

#[test]
fn the_disk_card_appears_once_per_crossing() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    check(&registry, &free(40));
    assert!(disk_cards(&registry).is_empty());
    check(&registry, &free(25));
    let first = disk_cards(&registry);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].title, "Plattenplatz knapp");
    assert_eq!(first[0].id, "worktree:p:disk:v");
    std::thread::sleep(std::time::Duration::from_millis(5));
    check(&registry, &free(24));
    check(&registry, &free(20));
    let later = disk_cards(&registry);
    assert_eq!(later.len(), 1);
    assert!(
        (later[0].since - first[0].since).abs() < f64::EPSILON,
        "weiter dieselbe Unterschreitung"
    );
    let (disk, ..) = disk_of(&later[0]);
    assert!((disk.free_bytes - 20.0e9).abs() < 1.0);
    assert!((disk.warn_below_bytes - 30.0e9).abs() < 1.0);
    assert!((disk.need_bytes - 10.0e9).abs() < 1.0);
}

#[test]
fn the_disk_card_returns_after_free_space_recovered_and_fell_again() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    check(&registry, &free(25));
    let first = disk_cards(&registry);
    assert_eq!(first.len(), 1);
    check(&registry, &free(35));
    assert!(disk_cards(&registry).is_empty());
    std::thread::sleep(std::time::Duration::from_millis(5));
    check(&registry, &free(28));
    let again = disk_cards(&registry);
    assert_eq!(again.len(), 1);
    assert!(again[0].since > first[0].since, "eine neue Unterschreitung");
}

#[test]
fn later_hides_the_disk_card_until_space_falls_by_the_minimum_need() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    check(&registry, &free(25));
    let (cleaned, notices) = registry
        .answer_disk_with("p", &DiskAnswer::Later, &free(25))
        .expect("später");
    assert!(cleaned.failed.is_empty() && notices.is_empty());
    assert!(disk_cards(&registry).is_empty());
    check(&registry, &free(16));
    assert!(
        disk_cards(&registry).is_empty(),
        "9 GB weniger sind noch kein Mindestbedarf"
    );
    check(&registry, &free(15));
    assert_eq!(disk_cards(&registry).len(), 1);
}

#[test]
fn a_refused_request_shows_on_the_disk_card() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let scarce = free(3);
    registry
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
    // Auch wenn der Platz inzwischen über der Schwelle liegt: Die Ablehnung hält die Karte.
    check(&registry, &free(100));
    let shown = disk_cards(&registry);
    assert_eq!(shown.len(), 1);
    let (disk, refused, waiting, _) = disk_of(&shown[0]);
    assert_eq!(disk.volume, "v");
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].branch, "feat/z");
    assert_eq!(refused[0].session_id.as_deref(), Some("m"));
    assert!((refused[0].need_bytes - 10.0e9).abs() < 1.0);
    assert!((refused[0].free_bytes - 3.0e9).abs() < 1.0);
    assert!(waiting.is_empty());
}

#[test]
fn the_same_branch_is_listed_once_on_the_disk_card() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    for _ in 0..2 {
        registry
            .create_worktree_with(
                "p",
                "repo",
                "feat/z",
                None,
                WorktreeOrigin::Tool,
                Some("m"),
                &free(3),
            )
            .expect_err("kein Platz");
    }
    check(&registry, &free(100));
    let shown = disk_cards(&registry);
    assert_eq!(disk_of(&shown[0]).1.len(), 1);
}

#[test]
fn a_waiting_station_is_not_listed_again_as_refusal() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    plan_with(&registry, r#"{"repository":"repo","branch":"feat/b"}"#);
    // Der Start der Station scheiterte an dem Platz: Der Kern merkt es als Ablehnung des Masters, die Station
    // wartet.
    registry
        .create_worktree_with(
            "p",
            "repo",
            "feat/b",
            None,
            WorktreeOrigin::Plan,
            Some("m"),
            &free(3),
        )
        .expect_err("kein Platz");
    registry
        .create_worktree_with(
            "p",
            "repo",
            "feat/z",
            None,
            WorktreeOrigin::Tool,
            Some("m"),
            &free(3),
        )
        .expect_err("kein Platz");
    registry.lock_station_waits().insert(
        "s".to_owned(),
        StationWait::Space {
            project_id: "p".to_owned(),
            label: "a-1 · Umsetzung".to_owned(),
            parent: fixture.repo.clone(),
            need_bytes: 10 * GB,
            free_bytes: 3 * GB,
        },
    );
    check(&registry, &free(3));
    let shown = disk_cards(&registry);
    let (_, refused, waiting, _) = disk_of(&shown[0]);
    assert_eq!(waiting, ["a-1 · Umsetzung"]);
    let branches: Vec<&str> = refused
        .iter()
        .map(|refusal| refusal.branch.as_str())
        .collect();
    assert_eq!(branches, ["feat/z"], "feat/b steht schon bei den Wartenden");
}

#[test]
fn a_waiting_station_alone_shows_the_card_above_the_threshold() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    plan_with(&registry, "{}");
    registry.lock_station_waits().insert(
        "s".to_owned(),
        StationWait::Space {
            project_id: "p".to_owned(),
            label: "a-1 · Umsetzung".to_owned(),
            parent: fixture.repo.clone(),
            need_bytes: 10 * GB,
            free_bytes: 3 * GB,
        },
    );
    check(&registry, &free(100));
    assert_eq!(disk_of(&disk_cards(&registry)[0]).2, ["a-1 · Umsetzung"]);
    registry.lock_station_waits().clear();
    check(&registry, &free(100));
    assert!(disk_cards(&registry).is_empty());
}

#[test]
fn the_disk_card_carries_the_proposal_of_its_own_volume() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let view = create(&registry, "feat/a");
    check(&registry, &free(25));
    let shown = disk_cards(&registry);
    let (_, _, _, proposal) = disk_of(&shown[0]);
    assert_eq!(proposal.len(), 1);
    assert_eq!(proposal[0].id, format!("worktree:{}", view.id));
    assert_eq!(proposal[0].kind, CleanupKind::Worktree);
    assert!(proposal[0].preselected);
    // Ein anderes Dateisystem für den Ordner des Worktrees: Sein Löschen schafft hier keinen Platz.
    let elsewhere = {
        let path = view.path.clone();
        move |probe: &Path| {
            if probe.starts_with(&path) {
                Ok((25 * GB, 500 * GB, "other".to_owned()))
            } else {
                Ok((25 * GB, 500 * GB, "v".to_owned()))
            }
        }
    };
    check(&registry, &elsewhere);
    let shown = disk_cards(&registry);
    assert!(disk_of(&shown[0]).3.is_empty());
}

#[test]
fn cleanup_never_deletes_an_entry_that_is_no_longer_proposed() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let view = create(&registry, "feat/a");
    let id = format!("worktree:{}", view.id);
    let proposed = registry.cleanup_candidates("p", false).expect("Vorschlag");
    assert!(proposed.iter().any(|candidate| candidate.item.id == id));
    // Nach der Anzeige schreibt jemand hinein: Der Worktree ist nicht mehr sicher und steht nicht mehr im
    // Vorschlag.
    fs::write(Path::new(&view.path).join("neu.txt"), "n\n").expect("Datei");
    let (cleaned, notices) = registry
        .answer_disk_with(
            "p",
            &DiskAnswer::Cleanup {
                items: vec![id.clone(), "worktree:4711".to_owned()],
            },
            &free(25),
        )
        .expect("Antwort");
    assert_eq!(cleaned.failed, [id, "worktree:4711".to_owned()]);
    assert!(cleaned.freed_bytes.abs() < f64::EPSILON);
    assert!(notices.is_empty());
    assert!(Path::new(&view.path).join("neu.txt").exists());
    assert!(is_active(&registry, view.id));
}

#[test]
fn cleanup_deletes_the_chosen_entries_only() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let chosen = create(&registry, "feat/a");
    let kept = create(&registry, "feat/b");
    let old = fixture.repo.with_file_name("repo-wt-old");
    git(
        &fixture.repo,
        &[
            "worktree",
            "add",
            "-b",
            "old",
            &old.to_string_lossy(),
            "origin/dev",
        ],
    );
    // Die Kennung nennt den Pfad, den Git schreibt (Windows: Langname statt Kurzname).
    let listed = crate::worktrees::managed::wt_folders(&fixture.repo)
        .into_iter()
        .find(|entry| crate::worktrees::same_repository(&entry.path, &old))
        .expect("von Git gelistet");
    let (cleaned, _) = registry
        .answer_disk_with(
            "p",
            &DiskAnswer::Cleanup {
                items: vec![
                    format!("worktree:{}", chosen.id),
                    format!("unmanaged:{}", listed.path.display()),
                ],
            },
            &free(25),
        )
        .expect("Antwort");
    assert!(cleaned.failed.is_empty(), "{:?}", cleaned.failed);
    assert!(cleaned.freed_bytes > 0.0);
    assert!(!Path::new(&chosen.path).exists());
    assert!(!is_active(&registry, chosen.id));
    assert!(!old.exists());
    assert!(
        Path::new(&kept.path).exists(),
        "nicht gewählt, nicht gelöscht"
    );
    assert!(is_active(&registry, kept.id));
}

#[test]
fn the_build_folder_in_the_proposal_is_deleted_without_the_worktree() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let view = create(&registry, "feat/a");
    // `target` ist für Git ausgeschlossen: Der Worktree bleibt sauber und sicher.
    fs::write(fixture.repo.join(".git/info/exclude"), "target/\n").expect("exclude");
    let build = PathBuf::from(&view.path).join("target");
    fs::create_dir_all(&build).expect("Ordner");
    fs::write(
        build.join("CACHEDIR.TAG"),
        "Signature: 8a477f597d28d172789f06886806bc55",
    )
    .expect("Marke");
    fs::write(build.join("x.bin"), vec![0u8; 64]).expect("Datei");
    registry
        .database
        .with(|connection| {
            connection.execute_batch(&format!(
                "INSERT INTO implementation_stations (id, phase_id, position, stage, plan_id, \
                 worktree_id, reported_at) VALUES ('s', 'ph', 0, 'Umsetzung', 'a-1', {}, 5.0)",
                view.id
            ))?;
            Ok(())
        })
        .expect("Station hat gemeldet");
    let proposed = registry.cleanup_candidates("p", true).expect("Vorschlag");
    let offered: Vec<_> = proposed
        .iter()
        .filter(|candidate| candidate.item.kind == CleanupKind::Build)
        .collect();
    assert_eq!(offered.len(), 1);
    assert!(!offered[0].item.preselected);
    let (cleaned, _) = registry
        .answer_disk_with(
            "p",
            &DiskAnswer::Cleanup {
                items: vec![offered[0].item.id.clone()],
            },
            &free(25),
        )
        .expect("Antwort");
    assert!(cleaned.failed.is_empty());
    assert!(!build.exists());
    assert!(Path::new(&view.path).exists());
    assert!(is_active(&registry, view.id));
}

#[test]
fn cleanup_tells_refused_sessions_that_space_is_free() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let refuse = |branch: &str| {
        registry
            .create_worktree_with(
                "p",
                "repo",
                branch,
                None,
                WorktreeOrigin::Tool,
                Some("m"),
                &free(3),
            )
            .expect_err("kein Platz");
    };
    refuse("feat/x");
    refuse("feat/y");
    // Es reicht noch nicht: Die Ablehnung bleibt, niemand bekommt eine Nachricht.
    let (_, notices) = registry
        .answer_disk_with("p", &DiskAnswer::Cleanup { items: Vec::new() }, &free(4))
        .expect("Antwort");
    assert!(notices.is_empty());
    assert_eq!(registry.space_refusals("p").len(), 2);
    // Jetzt reicht es: eine Nachricht je Session.
    let (_, notices) = registry
        .answer_disk_with("p", &DiskAnswer::Cleanup { items: Vec::new() }, &free(12))
        .expect("Antwort");
    assert_eq!(
        notices,
        [SessionNotice {
            session_id: "m".to_owned(),
            text: "Platz ist frei (12,0 GB). Fordere den Worktree erneut an.".to_owned(),
        }]
    );
    assert!(registry.space_refusals("p").is_empty());
}

#[test]
fn running_stations_keep_running_when_space_is_low() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    plan_with(&registry, "{}");
    registry.add_station_session_for_test("st", "p", "i", SessionStatus::Running);
    // Wie in der App teilen alle Sessions eines Vorhabens seine Repositories: Beide Test-Sessions haben die
    // Nummer 1, und welche `worktree_repositories` sieht, hängt sonst von der Reihenfolge der Tabelle ab.
    let shared = registry
        .get("m")
        .expect("Master")
        .repositories
        .read()
        .expect("Sperre")
        .clone();
    *registry
        .get("st")
        .expect("Station")
        .repositories
        .write()
        .expect("Sperre") = shared;
    let view = create(&registry, "feat/a");
    registry
        .database
        .with(|connection| {
            connection.execute(
                "UPDATE implementation_stations SET started_at = 1.0, session_id = 'st', worktree_id = ?1 \
                 WHERE id = 's'",
                [view.id],
            )?;
            Ok(())
        })
        .expect("Station läuft");
    check(&registry, &free(2));
    let shown = disk_cards(&registry);
    assert_eq!(shown.len(), 1);
    assert!(
        disk_of(&shown[0]).3.is_empty(),
        "nichts davon wird vorgeschlagen"
    );
    let (cleaned, _) = registry
        .answer_disk_with(
            "p",
            &DiskAnswer::Cleanup {
                items: vec![format!("worktree:{}", view.id)],
            },
            &free(2),
        )
        .expect("Antwort");
    assert_eq!(cleaned.failed, [format!("worktree:{}", view.id)]);
    assert_eq!(registry.status_for_test("st"), Some(SessionStatus::Running));
    assert!(Path::new(&view.path).exists());
    assert!(
        registry.lock_station_waits().is_empty(),
        "keine Station wurde angehalten"
    );
    let started: Option<f64> = registry
        .database
        .with(|connection| {
            Ok(connection.query_row(
                "SELECT started_at FROM implementation_stations WHERE id = 's'",
                [],
                |row| row.get(0),
            )?)
        })
        .expect("Zeile");
    assert_eq!(started, Some(1.0));
}

#[test]
fn cleanup_does_not_tell_the_master_about_a_waiting_station() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    plan_with(&registry, r#"{"repository":"repo","branch":"feat/b"}"#);
    registry
        .create_worktree_with(
            "p",
            "repo",
            "feat/b",
            None,
            WorktreeOrigin::Plan,
            Some("m"),
            &free(3),
        )
        .expect_err("kein Platz");
    registry.lock_station_waits().insert(
        "s".to_owned(),
        StationWait::Space {
            project_id: "p".to_owned(),
            label: "a-1 · Umsetzung".to_owned(),
            parent: fixture.repo.clone(),
            need_bytes: 10 * GB,
            free_bytes: 3 * GB,
        },
    );
    let (_, notices) = registry
        .answer_disk_with("p", &DiskAnswer::Cleanup { items: Vec::new() }, &free(12))
        .expect("Antwort");
    assert!(
        notices.is_empty(),
        "die Station startet der Durchgang selbst"
    );
    assert!(
        registry.space_refusals("p").is_empty(),
        "erledigt ist sie trotzdem"
    );
}

#[test]
fn an_answer_in_one_project_does_not_postpone_the_check_of_the_others() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    registry
        .create_worktree_with(
            "p",
            "repo",
            "feat/z",
            None,
            WorktreeOrigin::Tool,
            Some("m"),
            &free(3),
        )
        .expect_err("kein Platz");
    registry
        .answer_disk_with("p", &DiskAnswer::Cleanup { items: Vec::new() }, &free(4))
        .expect("Antwort");
    let watch = registry.lock_disk_watch();
    assert_eq!(
        watch.last_check, None,
        "nur der Durchgang über alle setzt den Takt"
    );
    assert_eq!(watch.pressure, (0, 0));
}

#[test]
fn cleanup_keeps_a_refusal_that_arrives_during_the_measurement() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    registry
        .create_worktree_with(
            "p",
            "repo",
            "feat/x",
            None,
            WorktreeOrigin::Tool,
            Some("m"),
            &free(3),
        )
        .expect_err("kein Platz");
    let late = Cell::new(false);
    let probe = |_: &Path| {
        if !late.replace(true) {
            registry
                .lock_worktree_refusals()
                .entry("p".to_owned())
                .or_default()
                .push(SpaceRefusal {
                    session_id: None,
                    repository: String::new(),
                    branch: "feat/late".to_owned(),
                    need_bytes: 100 * GB,
                    free_bytes: 3 * GB,
                    volume: "v".to_owned(),
                    parent: "/".to_owned(),
                    at: NOW,
                });
        }
        Ok((12 * GB, 500 * GB, "v".to_owned()))
    };
    registry.notices_after_cleanup("p", &probe);
    let left: Vec<String> = registry
        .space_refusals("p")
        .into_iter()
        .map(|refusal| refusal.branch)
        .collect();
    assert_eq!(left, ["feat/late"], "erledigt geht, Neues bleibt");
}

#[test]
fn measuring_holds_no_lock_of_the_registry() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    create(&registry, "feat/a");
    let measured = Cell::new(0_u32);
    let probe = |_: &Path| {
        // Jede Sperre, die die Ansicht oder ein Befehl braucht, ist während der Messung frei.
        assert!(registry.worktree_disk_watch.try_lock().is_ok());
        assert!(registry.worktree_refusals.try_lock().is_ok());
        assert!(registry.station_waits.try_lock().is_ok());
        assert!(registry.projects.try_lock().is_ok());
        assert!(registry.sessions.try_lock().is_ok());
        measured.set(measured.get() + 1);
        Ok((25 * GB, 500 * GB, "v".to_owned()))
    };
    registry.check_disks_with(None, true, &probe);
    assert!(measured.get() > 0, "die Messung lief");
}

#[test]
fn a_measurement_records_the_size_of_each_active_worktree() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let view = create(&registry, "feat/a");
    fs::write(Path::new(&view.path).join("gross.bin"), vec![0u8; 4096]).expect("Datei");
    registry.check_disks_with(Some("p"), true, &free(100));
    let row = registry.active_row("p", view.id).expect("aktiv");
    assert!(
        row.size_bytes.is_some_and(|size| size >= 4096),
        "{:?}",
        row.size_bytes
    );
    assert!(row.measured_at.is_some());
}

#[test]
fn only_one_measurement_runs_at_a_time() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    assert!(registry.claim_measuring());
    assert!(
        !registry.claim_measuring(),
        "die zweite wartet auf die erste"
    );
    drop(MeasuringGuard(&registry.worktree_disk_measuring));
    assert!(registry.claim_measuring(), "nach dem Ende wieder frei");
}

#[test]
fn the_check_is_due_after_the_interval_or_when_a_refusal_or_wait_appears() {
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let interval = 5.0 * 60_000.0;
    assert!(registry.disk_check_due(NOW, interval), "noch nie gemessen");
    registry.check_disks_with(None, false, &free(100));
    let measured_at = registry.lock_disk_watch().last_check.expect("gemessen");
    assert!(!registry.disk_check_due(measured_at + interval - 1.0, interval));
    assert!(registry.disk_check_due(measured_at + interval, interval));
    registry
        .create_worktree_with(
            "p",
            "repo",
            "feat/z",
            None,
            WorktreeOrigin::Tool,
            Some("m"),
            &free(3),
        )
        .expect_err("kein Platz");
    assert!(
        registry.disk_check_due(measured_at + 1.0, interval),
        "eine neue Ablehnung"
    );
    registry.check_disks_with(None, false, &free(100));
    let measured_at = registry.lock_disk_watch().last_check.expect("gemessen");
    assert!(!registry.disk_check_due(measured_at + 1.0, interval));
}

#[test]
fn a_full_measurement_clears_a_refusal_whose_need_fits_the_current_settings() {
    use crate::settings::model::SettingsChange;
    let fixture = fixture();
    let registry = registry_for(&fixture);
    let set_min_need = |value: u32| {
        crate::settings::update(
            &registry.database,
            SettingsChange::WorktreeMinNeedGb { value },
        )
        .expect("Einstellung");
    };
    set_min_need(1000);
    registry
        .create_worktree_with(
            "p",
            "repo",
            "feat/x",
            None,
            WorktreeOrigin::Tool,
            Some("m"),
            &free(5),
        )
        .expect_err("kein Platz");
    // Bei weiter 1000 GB bleibt die Ablehnung, und niemand bekommt eine Nachricht.
    let (_, notices) = registry.check_disks_noticing(None, false, &free(5));
    assert!(notices.is_empty());
    assert_eq!(registry.space_refusals("p").len(), 1);
    // Der Nutzer senkt den Mindestbedarf: Die nächste volle Messung erledigt sie.
    set_min_need(1);
    let (_, notices) = registry.check_disks_noticing(None, false, &free(5));
    assert_eq!(
        notices,
        [SessionNotice {
            session_id: "m".to_owned(),
            text: "Platz ist frei (5,0 GB). Fordere den Worktree erneut an.".to_owned(),
        }]
    );
    assert!(registry.space_refusals("p").is_empty());
}
