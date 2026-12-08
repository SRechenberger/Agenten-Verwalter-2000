use std::fs;
use std::path::{Path, PathBuf};

use super::model::{FolderOrigin, SessionFolder};
use super::store::{self, Change};
use crate::db::Database;
use crate::filesystem::display_path;
use crate::worktrees::test_support::TempDir;
use crate::worktrees::{RepositoryCheckout, SessionRepository};

struct Setup {
    base: TempDir,
    repo: PathBuf,
    repositories: Vec<SessionRepository>,
}

impl Setup {
    fn database(&self) -> Database {
        Database::open(&self.base.path().join("verwalter.db")).expect("Datenbank")
    }
}

/// Ein Repository mit den Ordnern `a`, `b`; die Datenbank enthält das Vorhaben `p` und die Sessions `s1` bis `s3`.
fn setup() -> Setup {
    let base = TempDir::new("session-folder-store");
    let repo = base.path().join("work").join("repo");
    for name in ["a", "b"] {
        fs::create_dir_all(repo.join(name)).expect("Ordner");
    }
    let repositories = vec![SessionRepository {
        name: "repo".to_owned(),
        repository_path: repo.clone(),
        base_ref: "main".to_owned(),
        base_commit: String::new(),
        checkout: RepositoryCheckout::Main,
    }];
    let setup = Setup {
        base,
        repo,
        repositories,
    };
    let database = setup.database();
    database
        .with(|connection| {
            let columns: Vec<String> = connection
                .prepare("SELECT name FROM pragma_table_info('sessions') WHERE \"notnull\" = 1 AND dflt_value IS NULL AND name <> 'id'")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let names = columns.join(", ");
            let values = vec!["'x'"; columns.len()].join(", ");
            connection.execute_batch(&format!(
                "INSERT INTO projects (id, name, created_at) VALUES ('p', 'Vorhaben', 1.0); \
                 INSERT INTO sessions (id, {names}) VALUES ('s1', {values}), ('s2', {values}), ('s3', {values}); \
                 UPDATE sessions SET project_id = 'p'; \
                 INSERT INTO implementations (id, project_id, name, created_at, master_session_id) \
                     VALUES ('i', 'p', 'Umsetzung', 1.0, 's1'); \
                 INSERT INTO implementation_phases (id, implementation_id, position, key, title) \
                     VALUES ('ph', 'i', 0, 'a', 'Phase');"
            ))?;
            Ok(())
        })
        .expect("Bestand");
    setup
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn add(
    setup: &Setup,
    database: &Database,
    session: &str,
    paths: &[&Path],
    origin: FolderOrigin,
) -> Result<Vec<SessionFolder>, crate::error::CommandError> {
    let add: Vec<String> = paths.iter().map(|path| text(path)).collect();
    store::change(
        database,
        session,
        Some("p"),
        &setup.repositories,
        &Change {
            add: &add,
            remove: &[],
            origin,
            now: 5.0,
        },
    )
}

fn remove(
    setup: &Setup,
    database: &Database,
    session: &str,
    path: &str,
) -> Result<Vec<SessionFolder>, crate::error::CommandError> {
    store::change(
        database,
        session,
        Some("p"),
        &setup.repositories,
        &Change {
            add: &[],
            remove: &[path.to_owned()],
            origin: FolderOrigin::User,
            now: 6.0,
        },
    )
}

fn paths(folders: &[SessionFolder]) -> Vec<String> {
    folders.iter().map(|folder| folder.path.clone()).collect()
}

fn canonical(path: &Path) -> String {
    display_path(&text(&fs::canonicalize(path).expect("kanonisch")))
}

/// Eine Station `id` der Session `session`, optional mit dem aktiven Worktree `worktree` (Pfad).
fn station(database: &Database, id: &str, session: &str, worktree: Option<(&str, &str)>) {
    database
        .with(|connection| {
            let worktree_id = match worktree {
                Some((path, _)) => {
                    connection.execute(
                        "INSERT INTO worktrees (project_id, repository_path, path, branch, origin, created_at) \
                         VALUES ('p', 'r', ?1, 'b', 'plan', 1.0)",
                        [path],
                    )?;
                    let row = connection.last_insert_rowid();
                    Some(row)
                }
                None => None,
            };
            connection.execute(
                "INSERT INTO implementation_stations (id, phase_id, position, stage, session_id, worktree, worktree_id) \
                 VALUES (?1, 'ph', 0, 'Umsetzung', ?2, ?3, ?4)",
                rusqlite::params![
                    id,
                    session,
                    worktree.map(|(_, access)| format!("{{\"access\":\"{access}\"}}")),
                    worktree_id
                ],
            )?;
            Ok(())
        })
        .expect("Station");
}

fn worktree(database: &Database, path: &str) -> i64 {
    database
        .with(|connection| {
            connection.execute(
                "INSERT INTO worktrees (project_id, repository_path, path, branch, origin, created_at) \
                 VALUES ('p', 'r', ?1, 'b', 'tool', 1.0)",
                [path],
            )?;
            Ok(connection.last_insert_rowid())
        })
        .expect("Worktree")
}

#[test]
fn a_stored_folder_survives_reopening_the_database() {
    let setup = setup();
    let folder = setup.repo.join("a");
    add(
        &setup,
        &setup.database(),
        "s1",
        &[&folder],
        FolderOrigin::User,
    )
    .expect("angelegt");
    let reopened = setup.database();
    let listed = store::list(&reopened, "s1", Some("p")).expect("gelesen");
    assert_eq!(
        listed,
        [SessionFolder {
            path: canonical(&folder),
            origin: FolderOrigin::User,
        }]
    );
}

#[test]
fn adding_a_folder_twice_keeps_the_first_origin() {
    let setup = setup();
    let database = setup.database();
    let folder = setup.repo.join("a");
    add(&setup, &database, "s1", &[&folder], FolderOrigin::User).expect("angelegt");
    let listed = add(&setup, &database, "s1", &[&folder], FolderOrigin::Tool).expect("doppelt");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].origin, FolderOrigin::User);
}

#[test]
fn the_same_folder_with_a_trailing_separator_counts_as_a_duplicate() {
    let setup = setup();
    let database = setup.database();
    let folder = setup.repo.join("a");
    add(&setup, &database, "s1", &[&folder], FolderOrigin::User).expect("angelegt");
    let spelled = format!("{}{}", folder.display(), std::path::MAIN_SEPARATOR);
    let listed = add(
        &setup,
        &database,
        "s1",
        &[Path::new(&spelled)],
        FolderOrigin::Tool,
    )
    .expect("doppelt");
    assert_eq!(listed.len(), 1);
}

#[test]
fn a_stored_folder_can_be_removed() {
    let setup = setup();
    let database = setup.database();
    let folder = setup.repo.join("a");
    let listed = add(&setup, &database, "s1", &[&folder], FolderOrigin::Plan).expect("angelegt");
    let listed = remove(&setup, &database, "s1", &listed[0].path).expect("entfernt");
    assert!(listed.is_empty());
}

#[test]
fn a_derived_folder_cannot_be_removed() {
    let setup = setup();
    let database = setup.database();
    let wt = text(&setup.base.path().join("work").join("repo-wt-x"));
    worktree(&database, &wt);
    let error = remove(&setup, &database, "s2", &wt).expect_err("abgeleitet");
    assert_eq!(
        error.to_string(),
        format!(
            "Dateisystem: Abgelehnt: {wt} ist ein Worktree dieser Session und gehört automatisch dazu."
        )
    );
}

#[test]
fn an_unknown_folder_cannot_be_removed() {
    let setup = setup();
    let database = setup.database();
    let unknown = text(&setup.repo.join("b"));
    let error = remove(&setup, &database, "s1", &unknown).expect_err("unbekannt");
    assert_eq!(
        error.to_string(),
        format!("Dateisystem: Abgelehnt: {unknown} ist kein zugewiesener Ordner dieser Session.")
    );
}

#[test]
fn one_invalid_folder_of_two_changes_nothing() {
    let setup = setup();
    let database = setup.database();
    let good = setup.repo.join("a");
    let bad = setup.base.path().join("anderswo");
    fs::create_dir_all(&bad).expect("Ordner");
    let error =
        add(&setup, &database, "s1", &[&good, &bad], FolderOrigin::User).expect_err("ungültig");
    assert!(error.to_string().contains(&text(&bad)), "{error}");
    assert!(
        store::list(&database, "s1", Some("p"))
            .expect("gelesen")
            .is_empty()
    );
}

#[test]
fn a_removal_that_fails_keeps_the_additions_out_too() {
    let setup = setup();
    let database = setup.database();
    let add_paths = vec![text(&setup.repo.join("a"))];
    let remove_paths = vec![text(&setup.repo.join("b"))];
    let result = store::change(
        &database,
        "s1",
        Some("p"),
        &setup.repositories,
        &Change {
            add: &add_paths,
            remove: &remove_paths,
            origin: FolderOrigin::User,
            now: 5.0,
        },
    );
    assert!(result.is_err());
    assert!(
        store::list(&database, "s1", Some("p"))
            .expect("gelesen")
            .is_empty()
    );
}

#[test]
fn a_station_with_its_own_worktree_has_it_whether_it_writes_or_reads() {
    let setup = setup();
    let database = setup.database();
    let writer = text(&setup.base.path().join("work").join("repo-wt-w"));
    let reader = text(&setup.base.path().join("work").join("repo-wt-r"));
    station(&database, "st-w", "s1", Some((&writer, "write")));
    station(&database, "st-r", "s2", Some((&reader, "read")));
    let first = store::list(&database, "s1", Some("p")).expect("gelesen");
    let second = store::list(&database, "s2", Some("p")).expect("gelesen");
    assert_eq!(paths(&first), [writer]);
    assert_eq!(first[0].origin, FolderOrigin::StationWorktree);
    assert_eq!(paths(&second), [reader]);
}

#[test]
fn a_station_without_a_worktree_has_no_derived_folder_even_if_the_project_has_worktrees() {
    let setup = setup();
    let database = setup.database();
    worktree(
        &database,
        &text(&setup.base.path().join("work").join("repo-wt-v")),
    );
    station(&database, "st", "s1", None);
    assert!(
        store::list(&database, "s1", Some("p"))
            .expect("gelesen")
            .is_empty()
    );
}

#[test]
fn a_session_that_is_no_station_has_every_active_worktree_of_its_project() {
    let setup = setup();
    let database = setup.database();
    let first = text(&setup.base.path().join("work").join("repo-wt-b"));
    let second = text(&setup.base.path().join("work").join("repo-wt-a"));
    worktree(&database, &first);
    worktree(&database, &second);
    let listed = store::list(&database, "s3", Some("p")).expect("gelesen");
    assert_eq!(paths(&listed), [second, first], "nach Pfad sortiert");
    assert!(
        listed
            .iter()
            .all(|folder| folder.origin == FolderOrigin::ProjectWorktree)
    );
}

#[test]
fn a_released_worktree_is_not_a_folder() {
    let setup = setup();
    let database = setup.database();
    let path = text(&setup.base.path().join("work").join("repo-wt-z"));
    let id = worktree(&database, &path);
    database
        .with(|connection| {
            connection.execute("UPDATE worktrees SET released_at = 9.0 WHERE id = ?1", [id])?;
            Ok(())
        })
        .expect("freigegeben");
    assert!(
        store::list(&database, "s3", Some("p"))
            .expect("gelesen")
            .is_empty()
    );
}

#[test]
fn a_session_without_a_project_has_no_derived_folder() {
    let setup = setup();
    let database = setup.database();
    worktree(
        &database,
        &text(&setup.base.path().join("work").join("repo-wt-q")),
    );
    assert!(
        store::list(&database, "s3", None)
            .expect("gelesen")
            .is_empty()
    );
}

#[test]
fn a_derived_path_that_is_also_stored_appears_once_as_stored() {
    let setup = setup();
    let database = setup.database();
    let wt = setup.base.path().join("work").join("repo-wt-x");
    fs::create_dir_all(&wt).expect("Ordner");
    worktree(&database, &canonical(&wt));
    let listed = add(&setup, &database, "s3", &[&wt], FolderOrigin::User).expect("angelegt");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].origin, FolderOrigin::User);
}

#[test]
fn the_folders_of_a_scope_are_the_union_without_duplicates() {
    let setup = setup();
    let database = setup.database();
    let shared = setup.repo.join("a");
    let only_second = setup.repo.join("b");
    add(&setup, &database, "s1", &[&shared], FolderOrigin::User).expect("s1");
    add(
        &setup,
        &database,
        "s2",
        &[&shared, &only_second],
        FolderOrigin::User,
    )
    .expect("s2");
    let sessions = vec![
        ("s1".to_owned(), Some("p".to_owned())),
        ("s2".to_owned(), Some("p".to_owned())),
    ];
    let union = store::scope_paths(&database, &sessions).expect("Reichweite");
    assert_eq!(union, [canonical(&shared), canonical(&only_second)]);
}

#[test]
fn the_implementation_scope_unites_the_worktrees_of_two_stations() {
    let setup = setup();
    let database = setup.database();
    let first = text(&setup.base.path().join("work").join("repo-wt-one"));
    let second = text(&setup.base.path().join("work").join("repo-wt-two"));
    station(&database, "st-1", "s1", Some((&first, "write")));
    station(&database, "st-2", "s2", Some((&second, "read")));
    let sessions = vec![
        ("s1".to_owned(), Some("p".to_owned())),
        ("s2".to_owned(), Some("p".to_owned())),
    ];
    let union = store::scope_paths(&database, &sessions).expect("Reichweite");
    assert_eq!(union, [first, second], "jeder Worktree einmal");
}

#[test]
fn the_project_scope_contains_the_active_worktrees_of_the_project() {
    let setup = setup();
    let database = setup.database();
    let work = setup.base.path().join("work");
    let first = text(&work.join("repo-wt-a"));
    let second = text(&work.join("repo-wt-b"));
    let released = text(&work.join("repo-wt-gone"));
    worktree(&database, &first);
    worktree(&database, &second);
    let gone = worktree(&database, &released);
    database
        .with(|connection| {
            connection.execute(
                "UPDATE worktrees SET released_at = 9.0 WHERE id = ?1",
                [gone],
            )?;
            Ok(())
        })
        .expect("freigegeben");
    let sessions = vec![("s3".to_owned(), Some("p".to_owned()))];
    let union = store::scope_paths(&database, &sessions).expect("Reichweite");
    assert_eq!(union, [first, second], "ohne den freigegebenen");
}
