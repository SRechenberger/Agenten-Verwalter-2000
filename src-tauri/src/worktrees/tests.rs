//! Die Regeln einer Session nach ADR 093 (`session_rules`) und ihre Wirkung in Claude Code (`write_denials`),
//! Codex (`writableRoots`) und dem eigenen Agenten (`Roots`).
use std::fs;
use std::path::{Path, PathBuf};

use super::model::WorktreeAccess;
use super::test_support::TempDir;
use super::{
    IN_REPOSITORY_DIR, ProjectWorktreeDirs, RepositoryCheckout, SessionRepository, WorktreeScope,
    mentioned_ticket_worktrees, rule_path, session_rules, ticket_root_of, ticket_roots,
    worktree_name_of, write_denials,
};
use crate::agents::event::Mode;
use crate::standalone::paths::{Access, Roots};

fn repository(path: &Path, checkout: RepositoryCheckout) -> SessionRepository {
    SessionRepository {
        name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        repository_path: path.to_path_buf(),
        base_ref: "dev".to_owned(),
        base_commit: String::new(),
        checkout,
    }
}

fn edit(dir: &Path) -> String {
    format!("Edit({}/**)", rule_path(dir))
}

fn read(dir: &Path) -> String {
    format!("Read({}/**)", rule_path(dir))
}

/// Ein Vorhaben mit Haupt-Checkout `work/repo` (darin das innere Repository `inner`), einem Ordner ohne Git
/// `work/notes` (darin das innere Repository `sub`) und zwei Worktrees `work/repo-wt-a`, `work/repo-wt-b`.
struct World {
    _dir: TempDir,
    main: PathBuf,
    inner: PathBuf,
    folder: PathBuf,
    folder_inner: PathBuf,
    first: PathBuf,
    second: PathBuf,
}

fn world() -> World {
    let dir = TempDir::new("rechte");
    let work = dir.path().join("work");
    let main = work.join("repo");
    let inner = main.join("inner");
    let folder = work.join("notes");
    let folder_inner = folder.join("sub");
    let first = work.join("repo-wt-a");
    let second = work.join("repo-wt-b");
    for path in [&main, &folder, &first, &second] {
        fs::create_dir_all(path).expect("Ordner");
    }
    fs::create_dir_all(main.join(".git")).expect("Git");
    fs::create_dir_all(inner.join(".git")).expect("Git");
    fs::create_dir_all(folder_inner.join(".git")).expect("Git");
    World {
        _dir: dir,
        main,
        inner,
        folder,
        folder_inner,
        first,
        second,
    }
}

impl World {
    fn repositories(&self) -> Vec<SessionRepository> {
        vec![
            repository(&self.main, RepositoryCheckout::Main),
            repository(&self.folder, RepositoryCheckout::Folder),
        ]
    }

    fn rules(&self, scope: WorktreeScope) -> Vec<String> {
        session_rules(
            &self.repositories(),
            &ProjectWorktreeDirs {
                active: vec![self.first.clone(), self.second.clone()],
                unmanaged: Vec::new(),
                scope,
            },
        )
    }
}

#[test]
fn a_non_station_may_edit_every_active_worktree_of_its_project() {
    let world = world();
    let rules = world.rules(WorktreeScope::Free);
    let denials = write_denials(&rules);
    for worktree in [&world.first, &world.second] {
        assert!(rules.contains(&edit(worktree)), "{rules:?}");
        assert!(rules.contains(&read(worktree)), "{rules:?}");
        assert!(!denials.contains(&edit(worktree)), "{denials:?}");
    }
}

#[test]
fn a_station_may_edit_only_its_own_worktree() {
    let world = world();
    let rules = world.rules(WorktreeScope::Station(Some((
        world.first.clone(),
        WorktreeAccess::Write,
    ))));
    let denials = write_denials(&rules);
    assert!(rules.contains(&edit(&world.first)), "{rules:?}");
    assert!(!denials.contains(&edit(&world.first)), "{denials:?}");
    assert!(!rules.contains(&edit(&world.second)), "{rules:?}");
    assert!(rules.contains(&read(&world.second)), "{rules:?}");
    assert!(denials.contains(&edit(&world.second)), "{denials:?}");
    let edits: Vec<&String> = rules
        .iter()
        .filter(|rule| rule.starts_with("Edit("))
        .collect();
    assert_eq!(edits, vec![&edit(&world.first)]);
}

#[test]
fn a_reading_station_gets_no_edit_rule() {
    let world = world();
    for scope in [
        WorktreeScope::Station(Some((world.first.clone(), WorktreeAccess::Read))),
        WorktreeScope::Station(None),
    ] {
        let rules = world.rules(scope);
        assert!(
            !rules.iter().any(|rule| rule.starts_with("Edit(")),
            "{rules:?}"
        );
        let denials = write_denials(&rules);
        assert!(denials.contains(&edit(&world.first)), "{denials:?}");
        assert!(denials.contains(&edit(&world.second)), "{denials:?}");
    }
}

#[test]
fn the_main_checkout_and_inner_repositories_are_read_only() {
    let world = world();
    let rules = world.rules(WorktreeScope::Free);
    let denials = write_denials(&rules);
    for dir in [&world.main, &world.inner, &world.folder_inner] {
        assert!(rules.contains(&read(dir)), "{dir:?}: {rules:?}");
        assert!(!rules.contains(&edit(dir)), "{dir:?}: {rules:?}");
        let pattern = format!("{}/**", rule_path(dir));
        assert!(denials.contains(&format!("Edit({pattern})")), "{denials:?}");
        assert!(
            denials.contains(&format!("Write({pattern})")),
            "{denials:?}"
        );
    }
}

#[test]
fn a_folder_without_git_stays_writable() {
    let world = world();
    let rules = world.rules(WorktreeScope::Free);
    let pattern = format!("{}/**", rule_path(&world.folder));
    assert!(
        !rules
            .iter()
            .any(|rule| rule.ends_with(&format!("({pattern})"))),
        "{rules:?}"
    );
    assert!(
        !write_denials(&rules)
            .iter()
            .any(|denial| denial.ends_with(&format!("({pattern})"))),
        "kein Verbot auf dem Ordner ohne Git"
    );
}

#[test]
fn an_unadopted_wt_folder_is_read_only() {
    let world = world();
    let unadopted = world.main.with_file_name("repo-wt-alt");
    let rules = session_rules(
        &world.repositories(),
        &ProjectWorktreeDirs {
            active: vec![world.first.clone()],
            unmanaged: vec![unadopted.clone()],
            scope: WorktreeScope::Free,
        },
    );
    assert!(rules.contains(&read(&unadopted)), "{rules:?}");
    assert!(!rules.contains(&edit(&unadopted)), "{rules:?}");
    assert!(write_denials(&rules).contains(&edit(&unadopted)));
}

#[test]
fn the_read_glob_creates_no_denial() {
    let world = world();
    let rules = world.rules(WorktreeScope::Free);
    let parent = world.main.parent().expect("Elternordner");
    let glob = format!("Read({}/repo-wt-*/**)", rule_path(parent));
    assert!(rules.contains(&glob), "{rules:?}");
    let inner_glob = format!("Read({}/inner-wt-*/**)", rule_path(&world.main));
    assert!(rules.contains(&inner_glob), "{rules:?}");
    let denials = write_denials(&rules);
    assert!(
        !denials
            .iter()
            .any(|denial| denial.trim_end_matches("/**)").contains('*')),
        "ein Verbots-Glob sperrte auch die eigenen Worktrees: {denials:?}"
    );
}

#[test]
fn codex_never_writes_the_main_checkout() {
    let world = world();
    let workspace = world.main.with_file_name("workspace");
    fs::create_dir_all(&workspace).expect("Workspace");
    let rules = world.rules(WorktreeScope::Station(Some((
        world.first.clone(),
        WorktreeAccess::Write,
    ))));
    let add_dirs = vec![world.main.clone(), world.folder.clone()];
    let policy =
        crate::codex::policy::turn_policy(Mode::Auto, &workspace, &add_dirs, Path::new(""), &rules);
    let writable: Vec<PathBuf> = policy["sandboxPolicy"]["writableRoots"]
        .as_array()
        .expect("Liste")
        .iter()
        .map(|root| PathBuf::from(root.as_str().expect("Text")))
        .collect();
    assert!(!writable.contains(&world.main), "{writable:?}");
    assert!(!writable.contains(&world.second), "{writable:?}");
    assert!(writable.contains(&world.first), "{writable:?}");
    assert!(writable.contains(&world.folder), "{writable:?}");
    assert!(writable.contains(&workspace), "{writable:?}");
    // Der eigene Agent ebenso: Nur lesbar geht vor `--add-dir`.
    let roots = Roots::from_args(
        &workspace,
        &add_dirs,
        &rules,
        &workspace.join(".scratchpad"),
    );
    assert_eq!(roots.access(&world.main.join("a.rs")), Access::ReadOnly);
    assert_eq!(roots.access(&world.inner.join("a.rs")), Access::ReadOnly);
    assert_eq!(
        roots.access(&world.folder_inner.join("a.rs")),
        Access::ReadOnly
    );
    assert_eq!(roots.access(&world.second.join("a.rs")), Access::ReadOnly);
    assert_eq!(roots.access(&world.first.join("a.rs")), Access::Write);
    assert_eq!(roots.access(&world.folder.join("a.md")), Access::Write);
}

#[test]
fn worktree_name_of_knows_both_forms() {
    let base = std::env::temp_dir().join("verwalter-name-of");
    let repository = base.join("app");
    let name = |folder: PathBuf| worktree_name_of(&repository, &folder);
    assert_eq!(name(base.join("app-wt-feat-x")).as_deref(), Some("feat-x"));
    assert_eq!(name(base.join("APP-WT-Feat")).as_deref(), Some("Feat"));
    assert_eq!(
        name(repository.join(IN_REPOSITORY_DIR).join("feat-x")).as_deref(),
        Some("feat-x")
    );
    assert_eq!(
        name(repository.join(".WorkTrees").join("x.1_y")).as_deref(),
        Some("x.1_y")
    );
}

#[test]
fn worktree_name_of_refuses_what_is_no_worktree_of_the_repository() {
    let base = std::env::temp_dir().join("verwalter-name-of");
    let repository = base.join("app");
    let name = |folder: PathBuf| worktree_name_of(&repository, &folder);
    assert_eq!(
        name(repository.join(IN_REPOSITORY_DIR)),
        None,
        "der Ordner selbst"
    );
    assert_eq!(
        name(repository.join(IN_REPOSITORY_DIR).join("a").join("b")),
        None,
        "ein tieferer Ordner"
    );
    assert_eq!(
        name(base.join("app-wt-x").join("src")),
        None,
        "ein Unterordner"
    );
    assert_eq!(
        name(base.join("admin-app-wt-x")),
        None,
        "admin-app neben app"
    );
    assert_eq!(name(base.join("app-wt-")), None, "ohne Namen");
    assert_eq!(
        name(base.join("app-wt-a b")),
        None,
        "Zeichen außerhalb is_folder_character"
    );
    assert_eq!(name(repository.join(IN_REPOSITORY_DIR).join("a b")), None);
    assert_eq!(name(repository.join(IN_REPOSITORY_DIR).join("ä")), None);
    assert_eq!(name(base.join("app")), None, "das Repository selbst");
    assert_eq!(
        name(base.join("other").join(IN_REPOSITORY_DIR).join("x")),
        None,
        "das .worktrees eines anderen Repositorys"
    );
}

#[test]
fn text_mentions_find_a_worktree_in_the_repository_like_a_wt_folder() {
    let base = std::env::temp_dir().join("verwalter-mentions");
    let repository = base.join("app");
    let roots = ticket_roots(&[self::repository(&repository, RepositoryCheckout::Main)]);
    let mentioned = |text: &str| mentioned_ticket_worktrees(&roots, text);
    let inside = repository
        .join(IN_REPOSITORY_DIR)
        .join("feat-x")
        .join("src");
    assert_eq!(
        mentioned(&format!("cat {}/a.rs", inside.display())),
        [(0, "app/.worktrees/feat-x".to_owned())]
    );
    assert_eq!(
        mentioned(r"C:\work\app\.worktrees\feat-x\src\a.rs"),
        [(0, "app/.worktrees/feat-x".to_owned())],
        "Windows-Trenner"
    );
    assert_eq!(
        mentioned("git -C ../app-wt-y status"),
        [(0, "app-wt-y".to_owned())],
        "die Form daneben bleibt"
    );
    assert!(
        mentioned("/work/myapp/.worktrees/x/a.rs").is_empty(),
        "myapp ist nicht app"
    );
    assert!(mentioned("/work/app/.worktrees/").is_empty(), "ohne Namen");
    let root = ticket_root_of(&roots, 0, "app/.worktrees/feat-x").expect("Wurzel");
    assert!(root.inner.is_none());
}
