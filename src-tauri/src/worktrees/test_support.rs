//! Wegwerf-Repository samt Bare-Remote `origin` im Temp-Ordner des Tests, nie im Worktree des Projekts.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::space::GB;
use crate::db::Database;
use crate::processes;
use crate::settings::{self, model::SettingsChange, model::WorktreeLocation};

/// Ein Ordner im Temp-Verzeichnis, den `Drop` wieder löscht.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(name: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!("verwalter-{name}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&path).expect("Temp-Ordner");
        TempDir(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

/// `git <args>` in `dir`; Fehlschlag bricht den Test ab. Gibt die getrimmte Ausgabe zurück.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let output = processes::command("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// Ob `git <args>` in `dir` mit Exit 0 endet.
pub fn git_succeeds(dir: &Path, args: &[&str]) -> bool {
    processes::command("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git")
        .status
        .success()
}

pub struct Fixture {
    /// Hält den Ordner, bis der Test endet.
    pub base: TempDir,
    /// Der Haupt-Checkout `<base>/work/repo` auf `dev`, ein Commit, gepusht nach `origin`.
    pub repo: PathBuf,
}

pub fn fixture() -> Fixture {
    let base = TempDir::new("worktrees");
    let origin = base.path().join("origin.git");
    let repo = base.path().join("work").join("repo");
    fs::create_dir_all(&repo).expect("Ordner");
    fs::create_dir_all(&origin).expect("Ordner");
    git(&origin, &["init", "-q", "--bare", "-b", "dev"]);
    git(&repo, &["init", "-q", "-b", "dev"]);
    fs::write(repo.join("start.txt"), "a\n").expect("Datei");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "start"]);
    git(
        &repo,
        &["remote", "add", "origin", &origin.to_string_lossy()],
    );
    git(&repo, &["push", "-q", "origin", "dev"]);
    Fixture { base, repo }
}

/// Eine Platzfunktion mit reichlich freiem Platz.
pub fn plenty(_: &Path) -> io::Result<(u64, u64, String)> {
    Ok((1000 * GB, 2000 * GB, "test".to_owned()))
}

/// Schreibt `file` in `dir` und committet.
pub fn commit_file(dir: &Path, file: &str, text: &str) {
    fs::write(dir.join(file), text).expect("Datei");
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", file]);
}

/// Stellt die Ablage der Worktrees in der Datenbank des Tests ein (Standard ist `InRepository`).
pub fn set_location(database: &Database, location: WorktreeLocation) {
    settings::update(
        database,
        SettingsChange::WorktreeLocation { value: location },
    )
    .expect("Ablage eingestellt");
}

/// Ein Haupt-Checkout `<base>/work/repo` mit Worktrees im Repository, nur als Ordner (ohne `folder_for`):
/// `src/`, `.github/`, `.worktrees/own`, `.worktrees/other`, `.worktrees/ownx` und das innere Repository
/// `inner` mit `inner/.worktrees/x`.
pub struct InRepository {
    /// Hält den Ordner, bis der Test endet.
    pub base: TempDir,
    pub repo: PathBuf,
    pub own: PathBuf,
    pub other: PathBuf,
    pub ownx: PathBuf,
    pub inner: PathBuf,
    pub inner_worktree: PathBuf,
}

pub fn in_repository() -> InRepository {
    let base = TempDir::new("rechte-im-repo");
    let repo = base.path().join("work").join("repo");
    let worktrees = repo.join(super::IN_REPOSITORY_DIR);
    let inner = repo.join("inner");
    let world = InRepository {
        own: worktrees.join("own"),
        other: worktrees.join("other"),
        ownx: worktrees.join("ownx"),
        inner_worktree: inner.join(super::IN_REPOSITORY_DIR).join("x"),
        inner,
        repo,
        base,
    };
    for dir in [
        world.repo.join(".git"),
        world.repo.join("src"),
        world.repo.join(".github"),
        world.inner.join(".git"),
        world.own.clone(),
        world.other.clone(),
        world.ownx.clone(),
        world.inner_worktree.clone(),
    ] {
        fs::create_dir_all(dir).expect("Ordner");
    }
    world
}

/// `Edit`-Regeln, die `folder` in anderer Schreibweise nennen und doch streng derselbe Ordner sind (`/./`, `//`).
pub fn same_folder_rules(folder: &Path) -> [String; 2] {
    let path = super::rule_path(folder);
    [format!("Edit({path}/./**)"), format!("Edit({path}//**)")]
}
