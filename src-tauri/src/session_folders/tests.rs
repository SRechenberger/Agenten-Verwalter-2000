use std::fs;
use std::path::{Path, PathBuf};

use super::{check, check_planned};
use crate::changes::attribution::normalize_path;
use crate::worktrees::test_support::TempDir;
use crate::worktrees::{RepositoryCheckout, SessionRepository};

fn repository(path: &Path) -> SessionRepository {
    SessionRepository {
        name: "repo".to_owned(),
        repository_path: path.to_path_buf(),
        base_ref: "main".to_owned(),
        base_commit: String::new(),
        checkout: RepositoryCheckout::Main,
    }
}

/// `<base>/work/repo` mit Unterordner `src` und den Nachbarn `repo-wt-x` und `other`.
struct Layout {
    _base: TempDir,
    repo: PathBuf,
    worktree: PathBuf,
    other: PathBuf,
}

fn layout() -> Layout {
    let base = TempDir::new("session-folders");
    let work = base.path().join("work");
    let repo = work.join("repo");
    let worktree = work.join("repo-wt-x");
    let other = work.join("other");
    for dir in [repo.join("src"), worktree.join("src"), other.clone()] {
        fs::create_dir_all(dir).expect("Ordner");
    }
    Layout {
        _base: base,
        repo,
        worktree,
        other,
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn the_repository_itself_is_allowed() {
    let layout = layout();
    let checked = check(&text(&layout.repo), &[repository(&layout.repo)]).expect("erlaubt");
    assert_eq!(
        normalize_path(&checked.to_string_lossy()),
        normalize_path(&text(&fs::canonicalize(&layout.repo).expect("kanonisch")))
    );
}

#[test]
fn a_subfolder_of_the_repository_is_allowed() {
    let layout = layout();
    assert!(check(&text(&layout.repo.join("src")), &[repository(&layout.repo)]).is_ok());
}

#[test]
fn a_ticket_worktree_next_to_the_repository_is_allowed_with_its_subfolders() {
    let layout = layout();
    let repositories = [repository(&layout.repo)];
    assert!(check(&text(&layout.worktree), &repositories).is_ok());
    assert!(check(&text(&layout.worktree.join("src")), &repositories).is_ok());
}

#[test]
fn folders_accept_a_worktree_in_the_repository() {
    let layout = layout();
    let inside = layout.repo.join(".worktrees").join("feat-x");
    fs::create_dir_all(inside.join("src")).expect("Ordner");
    let repositories = [repository(&layout.repo)];
    assert!(check(&text(&inside), &repositories).is_ok());
    assert!(check(&text(&inside.join("src")), &repositories).is_ok());
    assert!(
        check_planned(
            &text(&layout.repo.join(".worktrees").join("noch-nicht")),
            &repositories
        )
        .is_ok(),
        "auch ein geplanter, noch nicht angelegter Worktree"
    );
    assert!(
        check(&text(&layout.other.join(".worktrees")), &repositories).is_err(),
        "das .worktrees eines Nachbarn nicht"
    );
}

#[test]
fn the_worktree_prefix_ignores_ascii_case() {
    let layout = layout();
    let shouting = layout.repo.with_file_name("REPO-WT-y");
    assert!(check_planned(&text(&shouting), &[repository(&layout.repo)]).is_ok());
}

#[test]
fn a_worktree_without_a_name_is_outside() {
    let layout = layout();
    let nameless = layout.repo.with_file_name("repo-wt-");
    let error = check_planned(&text(&nameless), &[repository(&layout.repo)]).expect_err("außen");
    assert!(error.contains("liegt nicht im Vorhaben"), "{error}");
}

#[test]
fn a_neighbour_of_the_repository_is_outside() {
    let layout = layout();
    let input = text(&layout.other);
    let error = check(&input, &[repository(&layout.repo)]).expect_err("außen");
    assert_eq!(
        error,
        format!(
            "Abgelehnt: {input} liegt nicht im Vorhaben. Erlaubt sind seine Repositories, ihre Unterordner und ihre Worktrees (.worktrees/<Name> im Repository oder <Repository>-wt-* daneben)."
        )
    );
}

#[test]
fn a_folder_that_only_shares_the_name_prefix_is_outside() {
    let layout = layout();
    let sibling = layout.repo.with_file_name("repository");
    fs::create_dir_all(&sibling).expect("Ordner");
    assert!(check(&text(&sibling), &[repository(&layout.repo)]).is_err());
}

#[test]
fn a_path_with_a_parent_part_is_refused() {
    let layout = layout();
    let input = format!(
        "{}{}..{}other",
        layout.repo.display(),
        std::path::MAIN_SEPARATOR,
        std::path::MAIN_SEPARATOR
    );
    let error = check(&input, &[repository(&layout.repo)]).expect_err("..");
    assert_eq!(
        error,
        format!("Abgelehnt: {input} ist kein absoluter Pfad ohne „..“.")
    );
}

#[test]
fn a_relative_path_is_refused() {
    let layout = layout();
    let error = check("src", &[repository(&layout.repo)]).expect_err("relativ");
    assert_eq!(error, "Abgelehnt: src ist kein absoluter Pfad ohne „..“.");
}

#[test]
fn a_file_is_no_folder() {
    let layout = layout();
    let file = layout.repo.join("a.txt");
    fs::write(&file, "a").expect("Datei");
    let input = text(&file);
    let error = check(&input, &[repository(&layout.repo)]).expect_err("Datei");
    assert_eq!(
        error,
        format!("Abgelehnt: {input} ist kein vorhandener Ordner.")
    );
}

#[test]
fn a_planned_folder_need_not_exist() {
    let layout = layout();
    let missing = layout.repo.join("kommt-noch");
    assert!(check(&text(&missing), &[repository(&layout.repo)]).is_err());
    assert!(check_planned(&text(&missing), &[repository(&layout.repo)]).is_ok());
}

#[test]
fn a_folder_without_git_is_allowed() {
    let layout = layout();
    let repositories = [SessionRepository {
        checkout: RepositoryCheckout::Folder,
        ..repository(&layout.repo)
    }];
    assert!(check(&text(&layout.repo.join("src")), &repositories).is_ok());
}

#[cfg(unix)]
#[test]
fn a_repository_entered_through_a_link_takes_the_canonical_subfolder() {
    let layout = layout();
    let linked = layout.repo.with_file_name("linked");
    std::os::unix::fs::symlink(&layout.repo, &linked).expect("Link");
    let repositories = [repository(&linked)];
    let canonical = text(&fs::canonicalize(layout.repo.join("src")).expect("kanonisch"));
    assert!(check_planned(&canonical, &repositories).is_ok());
    assert!(check(&canonical, &repositories).is_ok());
    assert!(check(&text(&linked.join("src")), &repositories).is_ok());
    let out = linked.join("hinaus");
    std::os::unix::fs::symlink(&layout.other, &out).expect("Link");
    let error = check(&text(&out), &repositories).expect_err("Link nach außen");
    assert!(error.contains("liegt nicht im Vorhaben"), "{error}");
}

#[cfg(unix)]
#[test]
fn a_link_from_the_repository_to_the_outside_is_refused() {
    let layout = layout();
    let link = layout.repo.join("hinaus");
    std::os::unix::fs::symlink(&layout.other, &link).expect("Link");
    let repositories = [repository(&layout.repo)];
    assert!(
        check_planned(&text(&link), &repositories).is_ok(),
        "vor dem Auflösen liegt er im Vorhaben"
    );
    let error = check(&text(&link), &repositories).expect_err("Link nach außen");
    assert!(error.contains("liegt nicht im Vorhaben"), "{error}");
}
