//! Die Regeln einer Session nach ADR 093 (`session_rules`) und ihre Wirkung in Claude Code (`write_denials`),
//! Codex (`writableRoots`) und dem eigenen Agenten (`Roots`).
use std::fs;
use std::path::{Path, PathBuf};

use super::model::WorktreeAccess;
use super::rights_tests::{compiled, is_denied};
use super::test_support::TempDir;
use super::{
    IN_REPOSITORY_DIR, ProjectWorktreeDirs, RepositoryCheckout, SessionRepository, WorktreeScope,
    may_write_now, mentioned_ticket_worktrees, rule_path, session_rules, ticket_root_of,
    ticket_roots, worktree_name_of, write_denials,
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
    let denials = write_denials(&rules).expect("passt ins Budget");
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
    let denials = write_denials(&rules).expect("passt ins Budget");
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
        let denials = write_denials(&rules).expect("passt ins Budget");
        assert!(denials.contains(&edit(&world.first)), "{denials:?}");
        assert!(denials.contains(&edit(&world.second)), "{denials:?}");
    }
}

#[test]
fn the_main_checkout_and_inner_repositories_are_read_only() {
    let world = world();
    let rules = world.rules(WorktreeScope::Free);
    let denials = write_denials(&rules).expect("passt ins Budget");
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
            .expect("passt ins Budget")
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
    let text = rule_path(&unadopted);
    assert!(
        !rules.iter().any(|rule| rule.contains(&text)),
        "keine Einzelregel für Bestand: {rules:?}"
    );
    let denials = compiled(&write_denials(&rules).expect("passt ins Budget"));
    assert!(is_denied(&denials, &format!("{text}/a.txt")));
    assert!(!is_denied(
        &denials,
        &format!("{}/a.txt", rule_path(&world.first))
    ));
}

#[test]
fn unmanaged_worktrees_cost_no_rules() {
    let world = world();
    let dirs = |unmanaged: Vec<PathBuf>| ProjectWorktreeDirs {
        active: vec![world.first.clone()],
        unmanaged,
        scope: WorktreeScope::Free,
    };
    let many: Vec<PathBuf> = (0..300)
        .map(|index| world.main.with_file_name(format!("repo-wt-alt-{index}")))
        .collect();
    let without = session_rules(&world.repositories(), &dirs(Vec::new()));
    let with = session_rules(&world.repositories(), &dirs(many));
    assert_eq!(with, without);
    assert_eq!(
        write_denials(&with).expect("passt ins Budget"),
        write_denials(&without).expect("passt ins Budget")
    );
}

#[test]
fn the_own_agent_reads_unmanaged_worktrees_in_any_case_and_those_made_later() {
    let world = world();
    let workspace = world.main.with_file_name("workspace");
    let rules = world.rules(WorktreeScope::Station(Some((
        world.first.clone(),
        WorktreeAccess::Write,
    ))));
    let roots = Roots::from_args(&workspace, &[], &rules, &workspace.join(".scratchpad"));
    for name in ["repo-wt-alt", "repo-wt-spaeter", "REPO-WT-Alt"] {
        let folder = world.main.with_file_name(name);
        assert_eq!(roots.access(&folder), Access::ReadOnly, "{name}");
        assert_eq!(
            roots.access(&folder.join("a.txt")),
            Access::ReadOnly,
            "{name}"
        );
    }
    assert_eq!(roots.access(&world.first.join("a.txt")), Access::Write);
}

#[test]
fn the_own_agent_reads_unmanaged_worktrees_of_an_inner_repository_in_a_folder_without_git() {
    let world = world();
    let rules = world.rules(WorktreeScope::Free);
    let roots = Roots::from_args(
        &world.folder,
        std::slice::from_ref(&world.folder),
        &rules,
        &world.folder.join(".scratchpad"),
    );
    let bestand = world.folder.join("sub-wt-alt");
    assert_eq!(roots.access(&bestand.join("a.txt")), Access::ReadOnly);
    assert_eq!(roots.access(&world.folder.join("n.txt")), Access::Write);
}

#[test]
fn the_read_glob_itself_creates_no_denial() {
    let world = world();
    let rules = world.rules(WorktreeScope::Free);
    let parent = world.main.parent().expect("Elternordner");
    let glob = format!("Read({}/repo-wt-*/**)", rule_path(parent));
    assert!(rules.contains(&glob), "{rules:?}");
    let inner_glob = format!("Read({}/inner-wt-*/**)", rule_path(&world.main));
    assert!(rules.contains(&inner_glob), "{rules:?}");
    let denials = write_denials(&rules).expect("passt ins Budget");
    // Der Glob selbst wird nicht verboten; die Verbote der fremden `-wt-` (`wt_complement`) nehmen die eigenen aus.
    assert!(
        !denials
            .iter()
            .any(|denial| denial.trim_end_matches("/**)").ends_with("-wt-*")),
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

// Schreibrecht sofort (`may_write_now`): die Rechte-Abfrage einer Nicht-Station für ein Schreibwerkzeug im
// aktiven Worktree ihres Vorhabens beantwortet der Verwalter mit `allow`, alles andere fragt weiter.

fn free_dirs(world: &World) -> ProjectWorktreeDirs {
    ProjectWorktreeDirs {
        active: vec![world.first.clone(), world.second.clone()],
        unmanaged: Vec::new(),
        scope: WorktreeScope::Free,
    }
}

fn file_input(path: &Path) -> serde_json::Value {
    serde_json::json!({ "file_path": path.to_string_lossy() })
}

#[test]
fn a_write_tool_inside_an_active_worktree_is_allowed_at_once() {
    let world = world();
    let dirs = free_dirs(&world);
    for tool in ["Edit", "Write", "MultiEdit"] {
        assert!(
            may_write_now(&dirs, tool, &file_input(&world.first.join("a.txt"))),
            "{tool}"
        );
    }
    // Eine neue Datei in einem neuen Unterordner zählt wie eine vorhandene.
    assert!(may_write_now(
        &dirs,
        "Write",
        &file_input(&world.second.join("neu").join("tief").join("b.txt"))
    ));
    let notebook =
        serde_json::json!({ "notebook_path": world.first.join("n.ipynb").to_string_lossy() });
    assert!(may_write_now(&dirs, "NotebookEdit", &notebook));
}

#[test]
fn another_tool_is_never_allowed_at_once() {
    let world = world();
    let dirs = free_dirs(&world);
    let input = file_input(&world.first.join("a.txt"));
    for tool in [
        "Read",
        "Bash",
        "Glob",
        "mcp__verwalter__worktree_request",
        "",
    ] {
        assert!(!may_write_now(&dirs, tool, &input), "{tool}");
    }
    // Der Schlüssel gehört zum Werkzeug: `NotebookEdit` liest `notebook_path`, `Edit` liest `file_path`.
    assert!(!may_write_now(&dirs, "NotebookEdit", &input));
    let notebook =
        serde_json::json!({ "notebook_path": world.first.join("n.ipynb").to_string_lossy() });
    assert!(!may_write_now(&dirs, "Edit", &notebook));
}

#[test]
fn a_path_in_the_main_checkout_or_another_project_is_not_allowed_at_once() {
    let world = world();
    let dirs = free_dirs(&world);
    assert!(!may_write_now(
        &dirs,
        "Edit",
        &file_input(&world.main.join("a.txt"))
    ));
    assert!(!may_write_now(
        &dirs,
        "Edit",
        &file_input(&world.inner.join("a.txt"))
    ));
    // Ein Worktree eines anderen Vorhabens steht nicht unter den aktiven dieses Vorhabens.
    let other = world.main.with_file_name("repo-wt-fremd");
    fs::create_dir_all(&other).expect("Ordner");
    assert!(!may_write_now(
        &dirs,
        "Edit",
        &file_input(&other.join("a.txt"))
    ));
    // Der Ordner selbst ist keine Datei darin.
    assert!(!may_write_now(&dirs, "Write", &file_input(&world.first)));
}

#[test]
fn a_path_leaving_the_worktree_by_dot_dot_is_not_allowed_at_once() {
    let world = world();
    let dirs = free_dirs(&world);
    let outside = world.first.join("..").join("repo").join("a.txt");
    assert!(!may_write_now(&dirs, "Edit", &file_input(&outside)));
    // Auch ein `..`, das im Worktree bleibt, gilt nicht: Der Verwalter fragt weiter.
    let inside = world.first.join("unter").join("..").join("a.txt");
    assert!(!may_write_now(&dirs, "Edit", &file_input(&inside)));
}

#[test]
fn a_relative_or_missing_path_is_not_allowed_at_once() {
    let world = world();
    let dirs = free_dirs(&world);
    assert!(!may_write_now(
        &dirs,
        "Edit",
        &serde_json::json!({ "file_path": "a.txt" })
    ));
    assert!(!may_write_now(
        &dirs,
        "Edit",
        &serde_json::json!({ "file_path": "" })
    ));
    assert!(!may_write_now(
        &dirs,
        "Edit",
        &serde_json::json!({ "file_path": 3 })
    ));
    assert!(!may_write_now(&dirs, "Edit", &serde_json::json!({})));
    assert!(!may_write_now(&dirs, "Edit", &serde_json::Value::Null));
}

// Windows schreibt Pfade ohne Rücksicht auf Groß und Klein: derselbe Worktree in anderer Schreibweise gilt, ein
// Nachbar mit längerem Namen in beliebiger Schreibweise nicht. Läuft nur dort (Windows-CI).
#[cfg(windows)]
#[test]
fn the_case_of_a_path_does_not_matter_on_windows_but_a_longer_name_still_does() {
    let world = world();
    let dirs = ProjectWorktreeDirs {
        active: vec![world.first.clone()],
        unmanaged: Vec::new(),
        scope: WorktreeScope::Free,
    };
    let shouted = world.first.to_string_lossy().to_uppercase();
    assert!(may_write_now(
        &dirs,
        "Edit",
        &file_input(&Path::new(&shouted).join("a.txt"))
    ));
    let longer = world.main.with_file_name("repo-wt-ab");
    fs::create_dir_all(&longer).expect("Ordner");
    let shouted_longer = longer.to_string_lossy().to_uppercase();
    assert!(!may_write_now(
        &dirs,
        "Edit",
        &file_input(&Path::new(&shouted_longer).join("a.txt"))
    ));
}

#[test]
fn a_worktree_whose_name_begins_with_the_name_of_an_active_one_is_not_allowed_at_once() {
    let world = world();
    let dirs = ProjectWorktreeDirs {
        active: vec![world.first.clone()],
        unmanaged: Vec::new(),
        scope: WorktreeScope::Free,
    };
    // `repo-wt-a` ist aktiv, `repo-wt-ab` daneben nicht.
    let longer = world.main.with_file_name("repo-wt-ab");
    fs::create_dir_all(&longer).expect("Ordner");
    assert!(may_write_now(
        &dirs,
        "Edit",
        &file_input(&world.first.join("a.txt"))
    ));
    assert!(!may_write_now(
        &dirs,
        "Edit",
        &file_input(&longer.join("a.txt"))
    ));
}

#[test]
fn a_station_is_not_allowed_at_once_not_even_in_its_own_worktree() {
    let world = world();
    for scope in [
        WorktreeScope::Station(Some((world.first.clone(), WorktreeAccess::Write))),
        WorktreeScope::Station(None),
    ] {
        let dirs = ProjectWorktreeDirs {
            scope,
            ..free_dirs(&world)
        };
        assert!(!may_write_now(
            &dirs,
            "Edit",
            &file_input(&world.first.join("a.txt"))
        ));
    }
}

#[test]
fn an_unmanaged_worktree_stays_locked_until_the_next_start() {
    let world = world();
    let dirs = ProjectWorktreeDirs {
        unmanaged: vec![world.second.clone()],
        active: vec![world.first.clone()],
        scope: WorktreeScope::Free,
    };
    assert!(!may_write_now(
        &dirs,
        "Edit",
        &file_input(&world.second.join("a.txt"))
    ));
    // Selbst wenn ein Ordner zugleich als aktiv und als Bestand gelistet ist, gewinnt die Sperre.
    let both = ProjectWorktreeDirs {
        active: vec![world.second.clone()],
        ..dirs
    };
    assert!(!may_write_now(
        &both,
        "Edit",
        &file_input(&world.second.join("a.txt"))
    ));
}

#[cfg(unix)]
#[test]
fn a_link_inside_the_worktree_that_points_outside_is_not_allowed_at_once() {
    use std::os::unix::fs::symlink;

    let world = world();
    let dirs = free_dirs(&world);
    // Ein Link auf einen Ordner im Haupt-Checkout: Eine neue Datei dahinter läge außerhalb.
    symlink(&world.main, world.first.join("hinaus")).expect("Link");
    assert!(!may_write_now(
        &dirs,
        "Write",
        &file_input(&world.first.join("hinaus").join("neu.txt"))
    ));
    // Ein Link auf eine vorhandene Datei außerhalb.
    fs::write(world.main.join("vorhanden.txt"), "x").expect("Datei");
    symlink(world.main.join("vorhanden.txt"), world.first.join("datei")).expect("Link");
    assert!(!may_write_now(
        &dirs,
        "Edit",
        &file_input(&world.first.join("datei"))
    ));
    // Ein hängender Link würde die Datei dahinter außerhalb anlegen.
    symlink(world.main.join("fehlt.txt"), world.first.join("haengt")).expect("Link");
    assert!(!may_write_now(
        &dirs,
        "Write",
        &file_input(&world.first.join("haengt"))
    ));
    // Ein Link, der im Worktree bleibt, gilt wie der Ordner dahinter.
    fs::create_dir_all(world.first.join("echt")).expect("Ordner");
    symlink(world.first.join("echt"), world.first.join("kurz")).expect("Link");
    assert!(may_write_now(
        &dirs,
        "Write",
        &file_input(&world.first.join("kurz").join("a.txt"))
    ));
}

#[cfg(unix)]
#[test]
fn a_worktree_reached_through_a_link_is_compared_by_its_real_folder() {
    use std::os::unix::fs::symlink;

    let world = world();
    let dirs = free_dirs(&world);
    let alias = world.main.with_file_name("alias");
    symlink(&world.first, &alias).expect("Link");
    assert!(may_write_now(
        &dirs,
        "Edit",
        &file_input(&alias.join("a.txt"))
    ));
    let aliased = ProjectWorktreeDirs {
        active: vec![alias.clone()],
        ..free_dirs(&world)
    };
    assert!(may_write_now(
        &aliased,
        "Edit",
        &file_input(&world.first.join("a.txt"))
    ));
}
