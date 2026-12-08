//! Die Liste der Session-Dateien, die Grenze und das Lesen mit der Besitzer-Session (ADR 091,
//! Nachtrag Stufe 2).
use std::sync::Arc;

use super::*;
use crate::db::Database;
use crate::remote::RemoteControl;

/// Ein Vorhaben mit Workspace (samt `.artefakte`), Repository, Scratchpads und einem Ordner draußen.
struct Layout {
    root: PathBuf,
}

impl Layout {
    fn new() -> Layout {
        // In der Form der App (ohne `\\?\`): so geben Anzeige und Agent Pfade ein.
        let root = PathBuf::from(crate::filesystem::display_path(
            &fs::canonicalize(std::env::temp_dir())
                .expect("kanonisch")
                .to_string_lossy(),
        ))
        .join(format!("verwalter-liste-{}", uuid::Uuid::new_v4()));
        for folder in [
            "workspace/.artefakte",
            "workspace/.scratchpad/a",
            "workspace/.scratchpad/b",
            "repo/src",
            "cli-a",
            "cli-b",
            "draussen",
        ] {
            fs::create_dir_all(relative(&root, folder)).expect("Ordner");
        }
        Layout { root }
    }

    fn path(&self, relative_path: &str) -> PathBuf {
        relative(&self.root, relative_path)
    }

    fn file(&self, relative_path: &str) -> PathBuf {
        let path = self.path(relative_path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("Elternordner");
        }
        fs::write(&path, "x").expect("Datei");
        path
    }

    fn scope<'a>(
        &self,
        allowed: &'a [PathBuf],
        entries: &'a [PathBuf],
        artifacts: &'a Path,
    ) -> Scope<'a> {
        Scope {
            allowed,
            entries,
            artifacts,
        }
    }

    /// Die Wurzeln aus ADR 023: Workspace und Repository.
    fn allowed(&self) -> Vec<PathBuf> {
        vec![self.path("workspace"), self.path("repo")]
    }

    fn member(&self, id: &str, number: u32) -> Member {
        Member {
            id: id.to_owned(),
            number,
            name: format!("Session {number}"),
            scratchpad: Some(self.path(&format!("workspace/.scratchpad/{id}"))),
            cli_scratchpad: Some(self.path(&format!("cli-{id}"))),
            written: Vec::new(),
            linked: Vec::new(),
        }
    }

    fn list(&self, requester: &str, members: Vec<Member>) -> SessionFilesListing {
        let allowed = self.allowed();
        let entries = vec![self.path("repo")];
        let artifacts = self.path("workspace/.artefakte");
        list(
            requester,
            members,
            &self.scope(&allowed, &entries, &artifacts),
        )
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn relative(root: &Path, relative_path: &str) -> PathBuf {
    relative_path
        .split('/')
        .fold(root.to_path_buf(), |dir: PathBuf, part: &str| {
            dir.join(part)
        })
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn names(group: &SessionFileGroup) -> Vec<(SessionFileOrigin, String)> {
    group
        .files
        .iter()
        .map(|file: &SessionFile| (file.origin, file.name.clone()))
        .collect()
}

fn group<'a>(listing: &'a SessionFilesListing, id: &str) -> &'a SessionFileGroup {
    listing
        .groups
        .iter()
        .find(|group: &&SessionFileGroup| group.session_id == id)
        .expect("Gruppe")
}

#[test]
fn the_list_has_the_three_origins_in_their_order() {
    let layout = Layout::new();
    layout.file("cli-a/b-cli.png");
    layout.file("workspace/.scratchpad/a/c-pad.png");
    let elsewhere = layout.file("workspace/a-notiz.txt");
    let mut member = layout.member("a", 1);
    member.written = vec![text(&elsewhere)];
    let listing = layout.list("a", vec![member]);
    assert_eq!(
        names(group(&listing, "a")),
        vec![
            (SessionFileOrigin::Scratchpad, "c-pad.png".to_owned()),
            (SessionFileOrigin::CliScratchpad, "b-cli.png".to_owned()),
            (SessionFileOrigin::Elsewhere, "a-notiz.txt".to_owned()),
        ]
    );
}

#[test]
fn a_file_in_a_repository_the_artifacts_folder_or_a_scratchpad_is_not_listed_elsewhere() {
    let layout = Layout::new();
    let in_repo = layout.file("repo/src/lib.rs");
    let in_artifacts = layout.file("workspace/.artefakte/bericht.md");
    let in_scratchpad = layout.file("workspace/.scratchpad/a/skizze.png");
    let in_cli = layout.file("cli-a/log.txt");
    let in_other_scratchpad = layout.file("workspace/.scratchpad/b/fremd.png");
    let paths = vec![
        text(&in_repo),
        text(&in_artifacts),
        text(&in_scratchpad),
        text(&in_cli),
        text(&in_other_scratchpad),
    ];
    let mut member = layout.member("a", 1);
    member.written = paths.clone();
    member.linked = paths;
    // Die zweite Session führt ihr Scratchpad mit; `fremd.png` gehört dorthin, nicht nach `elsewhere`.
    let listing = layout.list("a", vec![member, layout.member("b", 2)]);
    let elsewhere: Vec<&SessionFile> = listing
        .groups
        .iter()
        .flat_map(|group: &SessionFileGroup| group.files.iter())
        .filter(|file: &&SessionFile| file.origin == SessionFileOrigin::Elsewhere)
        .collect();
    assert!(elsewhere.is_empty(), "{elsewhere:?}");
}

#[test]
fn a_linked_path_outside_the_limit_and_a_missing_file_are_not_listed() {
    let layout = Layout::new();
    let outside = layout.file("draussen/geheim.png");
    let missing = layout.path("workspace/weg.png");
    let mut member = layout.member("a", 1);
    member.linked = vec![text(&outside), text(&missing)];
    member.written = vec![text(&missing)];
    let listing = layout.list("a", vec![member]);
    assert!(listing.groups.is_empty(), "{listing:?}");
}

#[test]
fn written_and_linked_are_set_from_the_two_tables() {
    let layout = Layout::new();
    let both = layout.file("workspace/beide.md");
    let only_written = layout.file("workspace/geschrieben.md");
    let only_linked = layout.file("workspace/genannt.md");
    let in_scratchpad = layout.file("workspace/.scratchpad/a/pad.md");
    let mut member = layout.member("a", 1);
    member.written = vec![text(&both), text(&only_written), text(&in_scratchpad)];
    member.linked = vec![text(&both), text(&only_linked)];
    let listing = layout.list("a", vec![member]);
    let flags = |name: &str| {
        let file = group(&listing, "a")
            .files
            .iter()
            .find(|file: &&SessionFile| file.name == name)
            .expect("Datei");
        (file.written, file.linked)
    };
    assert_eq!(flags("beide.md"), (true, true));
    assert_eq!(flags("geschrieben.md"), (true, false));
    assert_eq!(flags("genannt.md"), (false, true));
    assert_eq!(flags("pad.md"), (true, false));
}

#[test]
fn the_requesting_session_comes_first_and_the_others_by_number_descending() {
    let layout = Layout::new();
    for (id, _) in [("a", 1), ("b", 2), ("c", 3)] {
        layout.file(&format!("cli-{id}/x.png"));
    }
    fs::create_dir_all(layout.path("cli-c")).expect("Ordner");
    let mut third = layout.member("c", 3);
    third.cli_scratchpad = Some(layout.path("cli-c"));
    let listing = layout.list(
        "a",
        vec![layout.member("b", 2), third, layout.member("a", 1)],
    );
    let order: Vec<&str> = listing
        .groups
        .iter()
        .map(|group: &SessionFileGroup| group.session_id.as_str())
        .collect();
    assert_eq!(order, vec!["a", "c", "b"]);
}

#[test]
fn a_session_without_files_and_without_errors_has_no_group() {
    let layout = Layout::new();
    layout.file("cli-a/x.png");
    let listing = layout.list("a", vec![layout.member("a", 1), layout.member("b", 2)]);
    assert_eq!(listing.groups.len(), 1);
    assert_eq!(listing.groups[0].session_id, "a");
}

#[test]
fn executable_and_viewer_follow_the_file_type() {
    let layout = Layout::new();
    layout.file("cli-a/bild.png");
    layout.file("cli-a/film.mp4");
    layout.file("cli-a/ton.ogg");
    layout.file("cli-a/bericht.pdf");
    layout.file("cli-a/notiz.txt");
    layout.file("cli-a/start.sh");
    let listing = layout.list("a", vec![layout.member("a", 1)]);
    let flags = |name: &str| {
        let file = group(&listing, "a")
            .files
            .iter()
            .find(|file: &&SessionFile| file.name == name)
            .expect("Datei");
        (file.viewer, file.executable)
    };
    for viewable in ["bild.png", "film.mp4", "ton.ogg", "bericht.pdf"] {
        assert_eq!(flags(viewable), (true, false), "{viewable}");
    }
    assert_eq!(flags("notiz.txt"), (false, false));
    assert_eq!(flags("start.sh"), (false, true));
}

#[test]
fn a_scratchpad_file_has_a_relative_folder_and_an_elsewhere_file_its_absolute_parent() {
    let layout = Layout::new();
    layout.file("cli-a/sub/tief/bild.png");
    layout.file("cli-a/wurzel.png");
    let notiz = layout.file("workspace/notizen/a.md");
    let mut member = layout.member("a", 1);
    member.linked = vec![text(&notiz)];
    let listing = layout.list("a", vec![member]);
    let folder = |name: &str| {
        group(&listing, "a")
            .files
            .iter()
            .find(|file: &&SessionFile| file.name == name)
            .expect("Datei")
            .folder
            .clone()
    };
    assert_eq!(folder("bild.png"), "sub/tief");
    assert_eq!(folder("wurzel.png"), "");
    assert_eq!(
        folder("a.md"),
        display_path(&text(
            &fs::canonicalize(layout.path("workspace/notizen")).expect("kanonisch")
        ))
    );
}

#[test]
fn the_files_of_a_group_are_sorted_by_origin_then_folder_then_name() {
    let layout = Layout::new();
    layout.file("cli-a/z.png");
    layout.file("cli-a/b/a.png");
    layout.file("cli-a/a.png");
    let listing = layout.list("a", vec![layout.member("a", 1)]);
    let order: Vec<(String, String)> = group(&listing, "a")
        .files
        .iter()
        .map(|file: &SessionFile| (file.folder.clone(), file.name.clone()))
        .collect();
    assert_eq!(
        order,
        vec![
            (String::new(), "a.png".to_owned()),
            (String::new(), "z.png".to_owned()),
            ("b".to_owned(), "a.png".to_owned()),
        ]
    );
}

#[cfg(unix)]
#[test]
fn a_scratchpad_folder_that_is_a_symlink_drops_out_of_the_list() {
    let layout = Layout::new();
    layout.file("draussen/geheim.png");
    fs::remove_dir_all(layout.path("cli-a")).expect("Ordner weg");
    std::os::unix::fs::symlink(layout.path("draussen"), layout.path("cli-a")).expect("Symlink");
    let listing = layout.list("a", vec![layout.member("a", 1)]);
    assert!(listing.groups.is_empty(), "{listing:?}");
}

#[cfg(unix)]
#[test]
fn a_symlink_in_a_scratchpad_that_points_outside_is_not_listed() {
    let layout = Layout::new();
    let outside = layout.file("draussen/geheim.png");
    layout.file("cli-a/echt.png");
    std::os::unix::fs::symlink(&outside, layout.path("cli-a/link.png")).expect("Symlink");
    let listing = layout.list("a", vec![layout.member("a", 1)]);
    assert_eq!(
        names(group(&listing, "a")),
        vec![(SessionFileOrigin::CliScratchpad, "echt.png".to_owned())]
    );
}

#[cfg(unix)]
#[test]
fn a_scratchpad_that_cannot_be_read_gives_one_error_sentence() {
    use std::os::unix::fs::PermissionsExt;
    let layout = Layout::new();
    layout.file("cli-a/x.png");
    let dir = layout.path("cli-a");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o000)).expect("Rechte");
    // Als Administrator liest `read_dir` trotzdem: dann gibt es nichts zu prüfen.
    let readable = fs::read_dir(&dir).is_ok();
    let listing = layout.list("a", vec![layout.member("a", 1)]);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).expect("Rechte zurück");
    if !readable {
        let group = group(&listing, "a");
        assert!(group.files.is_empty());
        assert_eq!(group.errors.len(), 1, "{:?}", group.errors);
    }
}

/// Eine Registry mit zwei Sessions des Vorhabens `p`, beide im selben Workspace.
fn registry(layout: &Layout) -> SessionRegistry {
    let database = Database::open(Path::new(":memory:")).expect("Datenbank im Speicher");
    let registry = SessionRegistry::new(Arc::new(database), Arc::new(RemoteControl::default()));
    registry.add_session_in_for_test(
        "a",
        1,
        &layout.path("workspace"),
        Some(&layout.path("workspace/.scratchpad/a")),
        Some(&layout.path("cli-a")),
    );
    registry.add_session_in_for_test(
        "b",
        2,
        &layout.path("workspace"),
        Some(&layout.path("workspace/.scratchpad/b")),
        Some(&layout.path("cli-b")),
    );
    registry
}

fn denied(result: Result<PathBuf, CommandError>) -> bool {
    matches!(result, Err(CommandError::FileNotAllowed(_)))
}

#[test]
fn the_limit_takes_the_workspace_and_both_scratchpads_of_the_session() {
    let layout = Layout::new();
    let registry = registry(&layout);
    for path in [
        layout.file("workspace/notiz.md"),
        layout.file("workspace/.scratchpad/a/pad.png"),
        layout.file("cli-a/cli.png"),
    ] {
        assert!(
            viewer::resolve_for_session(&registry, "a", &text(&path)).is_ok(),
            "{path:?}"
        );
    }
}

#[test]
fn the_cli_scratchpad_of_another_session_is_not_inside_the_limit() {
    let layout = Layout::new();
    let registry = registry(&layout);
    let foreign = layout.file("cli-b/geheim.png");
    assert!(denied(viewer::resolve_for_session(
        &registry,
        "a",
        &text(&foreign)
    )));
    // Dieselbe Datei gehört zur Grenze ihrer eigenen Session.
    assert!(viewer::resolve_for_session(&registry, "b", &text(&foreign)).is_ok());
}

#[test]
fn a_file_outside_the_limit_and_a_path_that_climbs_out_are_not_allowed() {
    let layout = Layout::new();
    let registry = registry(&layout);
    let outside = layout.file("draussen/geheim.png");
    assert!(denied(viewer::resolve_for_session(
        &registry,
        "a",
        &text(&outside)
    )));
    let climbing = format!(
        "{}{}..{}draussen{}geheim.png",
        text(&layout.path("cli-a")),
        std::path::MAIN_SEPARATOR,
        std::path::MAIN_SEPARATOR,
        std::path::MAIN_SEPARATOR
    );
    assert!(denied(viewer::resolve_for_session(
        &registry, "a", &climbing
    )));
}

#[cfg(unix)]
#[test]
fn a_symlink_inside_the_limit_that_points_outside_is_not_allowed() {
    let layout = Layout::new();
    let registry = registry(&layout);
    let outside = layout.file("draussen/geheim.png");
    for link in ["cli-a/link.png", "workspace/link.png"] {
        std::os::unix::fs::symlink(&outside, layout.path(link)).expect("Symlink");
        assert!(denied(viewer::resolve_for_session(
            &registry,
            "a",
            &text(&layout.path(link))
        )));
    }
}

#[cfg(unix)]
#[test]
fn a_scratchpad_root_that_is_a_symlink_is_not_a_root() {
    let layout = Layout::new();
    let outside = layout.file("draussen/geheim.png");
    fs::remove_dir_all(layout.path("cli-a")).expect("Ordner weg");
    std::os::unix::fs::symlink(layout.path("draussen"), layout.path("cli-a")).expect("Symlink");
    let registry = registry(&layout);
    let roots = viewer::allowed_roots(&registry, "a").expect("Wurzeln");
    assert!(!roots.contains(&layout.path("cli-a")), "{roots:?}");
    assert!(denied(viewer::resolve_for_session(
        &registry,
        "a",
        &text(&outside)
    )));
}

#[test]
fn a_network_path_is_refused_before_any_file_access() {
    // Der Pfad gibt es nirgends; nur die Ablehnung vor dem Dateisystem lässt `FileNotAllowed` zu,
    // sonst käme `FileNotFound`.
    for path in [r"\\server\teil\a.png", r"\\?\UNC\server\teil\a.png"] {
        assert!(
            matches!(
                viewer::resolve(path, &[]),
                Err(CommandError::FileNotAllowed(_))
            ),
            "{path}"
        );
    }
}

#[test]
fn reading_uses_the_limit_of_the_owner_of_the_file() {
    let layout = Layout::new();
    let registry = registry(&layout);
    let owned = layout.path("cli-b/notiz.txt");
    fs::write(&owned, "Inhalt von b").expect("Datei");
    let content = read(&registry, "b", &text(&owned)).expect("Besitzer liest");
    assert!(
        matches!(&content, FileContent::Text { text, .. } if text == "Inhalt von b"),
        "{content:?}"
    );
    // Mit der anderen Session als Besitzer liegt dieselbe Datei außerhalb der Grenze.
    assert!(matches!(
        read(&registry, "a", &text(&owned)),
        Err(CommandError::FileNotAllowed(_))
    ));
}

#[test]
fn a_deleted_file_reads_as_missing_and_a_relative_path_stays_not_allowed() {
    let layout = Layout::new();
    let registry = registry(&layout);
    let gone = layout.file("workspace/.scratchpad/a/weg.pdf");
    fs::remove_file(&gone).expect("Datei weg");
    let content = read(&registry, "a", &text(&gone)).expect("gelöscht ist kein Fehler");
    assert!(matches!(content, FileContent::Missing), "{content:?}");
    assert!(matches!(
        read(&registry, "a", "weg.pdf"),
        Err(CommandError::FileNotAllowed(_))
    ));
}
