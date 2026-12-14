//! Ordner einer Session in den Changes (ADR 094): hinzukommen statt ersetzen, Eigentum je Datei, Basis eines
//! Ticket-Worktrees nach O1. Mit Wegwerf-Repository und Bare-Remote `origin` wie die Tests der Worktrees.
use std::fs;
use std::path::{Path, PathBuf};

use super::attribution::{Ownership, normalize_path};
use super::model::{RepositoryChanges, SessionChanges};
use super::{ChangesInput, load, sources};
use crate::filesystem::canonical_path;
use crate::session_folders::store::folder_worktrees;
use crate::worktrees::test_support::{Fixture, commit_file, fixture, git};
use crate::worktrees::{self, RepositoryCheckout, SessionRepository};

const WRITTEN_AT: f64 = 1_000_000_000_000.0;

fn repository(path: &Path, base_commit: &str, checkout: RepositoryCheckout) -> SessionRepository {
    SessionRepository {
        name: "repo".to_owned(),
        repository_path: path.to_path_buf(),
        base_ref: "dev".to_owned(),
        base_commit: base_commit.to_owned(),
        checkout,
    }
}

/// Eine Session auf dem Haupt-Checkout von `fixture()`, gemessen ab dessen erstem Commit.
struct Case {
    fixture: Fixture,
    repositories: Vec<SessionRepository>,
}

fn case() -> Case {
    let fixture = fixture();
    let base = git(&fixture.repo, &["rev-parse", "HEAD"]);
    let repositories = vec![repository(&fixture.repo, &base, RepositoryCheckout::Main)];
    Case {
        fixture,
        repositories,
    }
}

impl Case {
    fn repo(&self) -> &Path {
        &self.fixture.repo
    }

    /// Das `ChangesInput`: `written` sind die Dateien, die die Session selbst geschrieben hat.
    fn input(&self, folders: &[&Path], written: &[&Path], ticket_folders: &[&str]) -> ChangesInput {
        let mut own = Ownership::default();
        for file in written {
            own.touched
                .insert(normalize_path(&file.to_string_lossy()), WRITTEN_AT);
        }
        // Das Produkt speichert die Ordner kanonisch.
        let owned: Vec<String> = folders
            .iter()
            .map(|folder: &&Path| canonical_path(folder).to_string_lossy().into_owned())
            .collect();
        own.folders = owned
            .iter()
            .map(|folder: &String| normalize_path(folder))
            .collect();
        ChangesInput {
            workspace: self.fixture.base.path().join("workspace"),
            repositories: self.repositories.clone(),
            ticket_roots: worktrees::ticket_roots(&self.repositories),
            ticket_folders: ticket_folders
                .iter()
                .map(|folder: &&str| (0, (*folder).to_owned()))
                .collect(),
            discovered: folder_worktrees(&self.repositories, &owned, &[]),
            since_ms: 0.0,
            worktree_bases: Vec::new(),
            own,
        }
    }

    /// Legt den Worktree `repo/.worktrees/<name>` auf einem neuen Branch von `dev` an.
    fn in_repository_worktree(&self, name: &str) -> PathBuf {
        let path = self.repo().join(".worktrees").join(name);
        git(
            self.repo(),
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                &format!("feat-{name}"),
                &path.to_string_lossy(),
                "dev",
            ],
        );
        path
    }

    /// Legt den Ticket-Worktree `repo-wt-<name>` auf einem neuen Branch von `dev` an.
    fn ticket_worktree(&self, name: &str) -> PathBuf {
        let path = self.repo().with_file_name(format!("repo-wt-{name}"));
        git(
            self.repo(),
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                &format!("feat-{name}"),
                &path.to_string_lossy(),
                "dev",
            ],
        );
        path
    }
}

fn entry<'a>(changes: &'a SessionChanges, key: &str) -> &'a RepositoryChanges {
    changes
        .repositories
        .iter()
        .find(|entry: &&RepositoryChanges| entry.key == key)
        .unwrap_or_else(|| panic!("kein Eintrag {key}"))
}

fn paths(entry: &RepositoryChanges) -> Vec<&str> {
    entry.files.iter().map(|file| file.path.as_str()).collect()
}

fn write(dir: &Path, relative: &str, text: &str) -> PathBuf {
    let file = dir.join(relative);
    fs::create_dir_all(file.parent().expect("Ordner")).expect("Ordner");
    fs::write(&file, text).expect("Datei");
    file
}

#[test]
fn a_folder_adds_foreign_files_and_keeps_the_sessions_own_file_outside_it() {
    let case = case();
    let mine = write(case.repo(), "mine.txt", "a\n");
    write(case.repo(), "sub/other.txt", "b\n");
    let folder = case.repo().join("sub");
    let changes = load(&case.input(&[&folder], &[&mine], &[]));
    assert_eq!(paths(entry(&changes, "0")), ["mine.txt", "sub/other.txt"]);
}

#[test]
fn a_session_without_folders_shows_only_what_it_changed_itself() {
    let case = case();
    commit_file(case.repo(), "fremd.txt", "c\n");
    let mine = write(case.repo(), "mine.txt", "a\n");
    write(case.repo(), "sub/other.txt", "b\n");
    let changes = load(&case.input(&[], &[&mine], &[]));
    let repository = entry(&changes, "0");
    assert_eq!(paths(repository), ["mine.txt"]);
    assert_eq!(repository.commit_count, 0);
    assert!(changes.plain_folders.is_empty());
}

#[test]
fn a_foreign_commit_in_the_folder_counts_and_is_not_foreign() {
    let case = case();
    commit_file(case.repo(), "fremd.txt", "outside\n");
    fs::create_dir_all(case.repo().join("sub")).expect("Ordner");
    commit_file(case.repo(), "sub/inside.txt", "1\n");
    commit_file(case.repo(), "sub/inside.txt", "1\n2\n");
    let folder = case.repo().join("sub");
    let changes = load(&case.input(&[&folder], &[], &[]));
    let repository = entry(&changes, "0");
    assert_eq!(paths(repository), ["sub/inside.txt"]);
    assert_eq!(
        repository.commit_count, 2,
        "nur die Commits an Dateien im Ordner"
    );
    let file = &repository.files[0];
    let committed = file.committed.as_ref().expect("committet");
    assert_eq!(committed.added, 2);
    assert!(!committed.foreign);
    assert!(!file.all.as_ref().expect("gesamt").foreign);
    assert!(file.last_commit.is_some());
}

#[test]
fn an_untracked_file_in_the_folder_counts_as_uncommitted() {
    let case = case();
    write(case.repo(), "sub/neu.txt", "x\ny\n");
    let folder = case.repo().join("sub");
    let changes = load(&case.input(&[&folder], &[], &[]));
    let repository = entry(&changes, "0");
    assert_eq!(paths(repository), ["sub/neu.txt"]);
    let uncommitted = repository.files[0]
        .uncommitted
        .as_ref()
        .expect("uncommittet");
    assert_eq!(uncommitted.added, 2);
    assert!(!uncommitted.foreign);
}

#[test]
fn a_change_to_a_tracked_file_in_the_folder_counts_as_uncommitted() {
    let case = case();
    fs::create_dir_all(case.repo().join("sub")).expect("Ordner");
    commit_file(case.repo(), "sub/x.txt", "1\n");
    write(case.repo(), "sub/x.txt", "1\n2\n");
    write(case.repo(), "start.txt", "a\nb\n");
    let folder = case.repo().join("sub");
    let changes = load(&case.input(&[&folder], &[], &[]));
    let repository = entry(&changes, "0");
    assert_eq!(paths(repository), ["sub/x.txt"]);
    assert!(repository.files[0].uncommitted.is_some());
}

#[test]
fn a_file_outside_the_subfolder_does_not_count() {
    let case = case();
    fs::create_dir_all(case.repo().join("subway")).expect("Ordner");
    commit_file(case.repo(), "subway/committed.txt", "x\n");
    write(case.repo(), "sub/in.txt", "x\n");
    write(case.repo(), "subway/out.txt", "x\n");
    write(case.repo(), "out.txt", "x\n");
    let folder = case.repo().join("sub");
    let changes = load(&case.input(&[&folder], &[], &[]));
    let repository = entry(&changes, "0");
    assert_eq!(paths(repository), ["sub/in.txt"]);
    assert_eq!(repository.commit_count, 0);
}

#[test]
fn a_folder_inside_a_ticket_worktree_adds_its_entry_and_its_files() {
    let case = case();
    let worktree = case.ticket_worktree("x");
    write(&worktree, "src/a.txt", "x\n");
    let folder = worktree.join("src");
    let changes = load(&case.input(&[&folder], &[], &[]));
    let ticket = entry(&changes, "0/repo-wt-x");
    assert_eq!(paths(ticket), ["src/a.txt"]);
    assert!(
        changes.repositories.iter().any(|entry| entry.key == "0"),
        "der Haupt-Checkout bleibt"
    );
}

#[test]
fn changes_show_a_worktree_in_the_repository_like_a_wt_folder() {
    let case = case();
    let worktree = case.in_repository_worktree("x");
    commit_file(&worktree, "ticket.txt", "t\n");
    // Gemerkt aus einem Pfad im Text der Session, dazu der Ordner zugewiesen.
    let remembered = load(&case.input(&[&worktree], &[], &["repo/.worktrees/x"]));
    let ticket = entry(&remembered, "0/repo/.worktrees/x");
    assert_eq!(ticket.base_ref, "dev");
    assert_eq!(paths(ticket), ["ticket.txt"]);
    assert_eq!(ticket.commit_count, 1);
    // Gefunden über einen zugewiesenen Ordner darin: derselbe Schlüssel.
    write(&worktree, "src/a.txt", "x\n");
    let folder = worktree.join("src");
    let assigned = load(&case.input(&[&folder], &[], &[]));
    assert_eq!(
        paths(entry(&assigned, "0/repo/.worktrees/x")),
        ["src/a.txt"]
    );
    assert_eq!(
        assigned.repositories.len(),
        2,
        "Haupt-Checkout und der eine Worktree, nicht doppelt"
    );
    // Die Oberfläche fragt mit diesem Schlüssel nach den Dateien.
    assert!(
        sources::find(
            &case.input(&[], &[], &["repo/.worktrees/x"]),
            "0/repo/.worktrees/x"
        )
        .is_ok()
    );
    assert!(sources::find(&case.input(&[], &[], &[]), "0/repo/.worktrees/../x").is_err());
}

#[test]
fn a_ticket_worktree_of_dev_is_measured_from_origin_dev_not_from_the_default_branch() {
    let case = case();
    git(case.repo(), &["branch", "main", "HEAD"]);
    commit_file(case.repo(), "dev-only.txt", "d\n");
    git(case.repo(), &["push", "-q", "origin", "dev"]);
    let worktree = case.ticket_worktree("x");
    commit_file(&worktree, "ticket.txt", "t\n");
    let input = case.input(&[&worktree], &[], &["repo-wt-x"]);
    let changes = load(&input);
    let ticket = entry(&changes, "0/repo-wt-x");
    assert_eq!(ticket.base_ref, "dev");
    assert_eq!(paths(ticket), ["ticket.txt"]);
    assert_eq!(ticket.commit_count, 1, "ohne den Commit von dev");
}

#[test]
fn a_ticket_worktree_uses_the_branch_it_was_created_from_when_the_app_knows_it() {
    let case = case();
    git(case.repo(), &["branch", "-q", "other", "HEAD"]);
    git(case.repo(), &["push", "-q", "origin", "other"]);
    commit_file(case.repo(), "dev-only.txt", "d\n");
    git(case.repo(), &["push", "-q", "origin", "dev"]);
    let worktree = case.ticket_worktree("x");
    commit_file(&worktree, "ticket.txt", "t\n");
    let mut input = case.input(&[&worktree], &[], &["repo-wt-x"]);
    input.worktree_bases = vec![(worktree.to_string_lossy().into_owned(), "other".to_owned())];
    let changes = load(&input);
    let ticket = entry(&changes, "0/repo-wt-x");
    assert_eq!(ticket.base_ref, "other");
    assert_eq!(
        ticket.commit_count, 2,
        "die Abzweigung von origin/other liegt vor dem Commit von dev"
    );
}

/// Die Basis steht unter dem Pfad über den Link; der Worktree wird über seinen kanonischen Ordner gefunden.
#[cfg(unix)]
#[test]
fn a_worktree_found_by_its_canonical_folder_keeps_its_remembered_base() {
    let case = case();
    git(case.repo(), &["branch", "-q", "other", "HEAD"]);
    git(case.repo(), &["push", "-q", "origin", "other"]);
    commit_file(case.repo(), "dev-only.txt", "d\n");
    git(case.repo(), &["push", "-q", "origin", "dev"]);
    let worktree = case.ticket_worktree("x");
    commit_file(&worktree, "ticket.txt", "t\n");
    let linked = case.fixture.base.path().join("linked");
    std::os::unix::fs::symlink(&worktree, &linked).expect("Link");
    let mut input = case.input(&[&worktree], &[], &["repo-wt-x"]);
    input.worktree_bases = vec![(linked.to_string_lossy().into_owned(), "other".to_owned())];
    let changes = load(&input);
    assert_eq!(entry(&changes, "0/repo-wt-x").base_ref, "other");
}

#[test]
fn a_ticket_worktree_without_origin_branch_keeps_the_old_base() {
    let case = case();
    git(case.repo(), &["branch", "main", "HEAD"]);
    commit_file(case.repo(), "dev-only.txt", "d\n");
    let worktree = case.ticket_worktree("x");
    commit_file(&worktree, "ticket.txt", "t\n");
    git(
        case.repo(),
        &["update-ref", "-d", "refs/remotes/origin/dev"],
    );
    let changes = load(&case.input(&[&worktree], &[], &["repo-wt-x"]));
    let ticket = entry(&changes, "0/repo-wt-x");
    assert_eq!(ticket.base_ref, "main");
    assert_eq!(ticket.commit_count, 2, "ab dem Standard-Branch gemessen");
}

#[test]
fn a_folder_in_a_ticket_worktree_is_found_through_its_git_file() {
    let case = case();
    let worktree = case.ticket_worktree("x");
    let inside = worktree.join("src");
    fs::create_dir_all(&inside).expect("Ordner");
    let owned = vec![inside.to_string_lossy().into_owned()];
    let found = folder_worktrees(&case.repositories, &owned, &[]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].position, 0);
    assert_eq!(
        worktrees::normalized_dir(&found[0].path),
        worktrees::normalized_dir(&worktree)
    );
    assert!(folder_worktrees(&case.repositories, &owned, &found).is_empty());
}

#[test]
fn a_folder_in_the_main_checkout_or_outside_every_repository_names_no_worktree() {
    let case = case();
    let inside = case.repo().join("sub");
    fs::create_dir_all(&inside).expect("Ordner");
    let owned = vec![
        inside.to_string_lossy().into_owned(),
        case.fixture.base.path().to_string_lossy().into_owned(),
    ];
    assert!(folder_worktrees(&case.repositories, &owned, &[]).is_empty());
}

#[test]
fn an_inner_repository_with_a_folder_in_it_is_read_though_the_session_wrote_nothing_there() {
    let fixture = fixture();
    let attached = fixture.base.path().join("work").join("attached");
    let inner = attached.join("inner");
    fs::create_dir_all(&inner).expect("Ordner");
    git(&inner, &["init", "-q", "-b", "main"]);
    commit_file(&inner, "start.txt", "a\n");
    write(&inner, "sub/x.txt", "x\n");
    let repositories = vec![SessionRepository {
        name: "attached".to_owned(),
        repository_path: attached.clone(),
        base_ref: String::new(),
        base_commit: String::new(),
        checkout: RepositoryCheckout::Folder,
    }];
    let input_with = |folders: &[PathBuf]| ChangesInput {
        workspace: fixture.base.path().join("workspace"),
        ticket_roots: worktrees::ticket_roots(&repositories),
        repositories: repositories.clone(),
        ticket_folders: Vec::new(),
        discovered: Vec::new(),
        since_ms: 4_000_000_000_000.0,
        worktree_bases: Vec::new(),
        own: Ownership {
            folders: folders
                .iter()
                .map(|folder: &PathBuf| normalize_path(&canonical_path(folder).to_string_lossy()))
                .collect(),
            ..Ownership::default()
        },
    };
    let without = load(&input_with(&[]));
    assert!(without.repositories.is_empty(), "ohne Ordner entfällt es");
    let with = load(&input_with(&[inner.join("sub")]));
    assert_eq!(with.repositories.len(), 1);
    assert_eq!(paths(&with.repositories[0]), ["sub/x.txt"]);
}

/// Das Repository liegt hinter einem Link: Der Ordner wird über ihn zugewiesen und kanonisch gespeichert,
/// der Eintrag trägt aber den Pfad über den Link.
#[cfg(unix)]
#[test]
fn a_folder_behind_a_linked_repository_path_still_shows_its_changes() {
    let mut case = case();
    let linked = case.fixture.base.path().join("linked");
    std::os::unix::fs::symlink(case.repo(), &linked).expect("Link");
    case.repositories[0].repository_path = linked.clone();
    write(case.repo(), "sub/other.txt", "b\n");
    let stored = fs::canonicalize(linked.join("sub")).expect("kanonisch");
    let changes = load(&case.input(&[&stored], &[], &[]));
    assert_eq!(paths(entry(&changes, "0")), ["sub/other.txt"]);
}

#[test]
fn a_folder_worktree_is_an_allowed_root_without_written_files() {
    let case = case();
    let worktree = case.ticket_worktree("x");
    let file = write(&worktree, "src/a.txt", "x\n");
    let file = file.to_string_lossy().into_owned();
    // Keine geschriebene Datei der Session: Der Worktree kommt allein aus `folder_worktrees` (E10).
    let input = case.input(&[&worktree], &[], &[]);
    assert!(!input.discovered.is_empty());
    let allowed = crate::file_links::roots(&input).allowed;
    assert!(crate::viewer::resolve(&file, &allowed).is_ok());
    // Gegentest: ohne `folder_worktrees` kennt die Grenze den Worktree nicht.
    let mut without = case.input(&[&worktree], &[], &[]);
    without.discovered.clear();
    without.own.folders.clear();
    let allowed = crate::file_links::roots(&without).allowed;
    assert!(crate::viewer::resolve(&file, &allowed).is_err());
}
