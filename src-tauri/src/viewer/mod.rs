//! Der Betrachter einer einzelnen Datei (ADR 091): die Grenze, hinter der `file_view_url` eine Adresse
//! ausgibt und `file_open_default` das Standardprogramm startet, und die Handles der Adresse
//! (`handles`). Ausgeliefert wird über den Artefakt-Server (`artifacts::server`).
pub mod handles;

use std::fs;
use std::path::{Path, PathBuf};

use crate::changes::model::ChangesReach;
use crate::error::CommandError;
use crate::file_links;
use crate::sessions::registry::SessionRegistry;

const OUTSIDE: &str = "Liegt außerhalb des Vorhabens und des Scratchpads der Session";

/// Die Wurzeln, in denen eine Datei dieser Session liegen darf (ADR 091, Nachtrag Stufe 2): die
/// Wurzeln des Vorhabens aus ADR 023, das Scratchpad des Verwalters und das Scratchpad der
/// Kommandozeile *dieser* Session. Das Scratchpad einer anderen Session gehört nicht dazu. Alles, was
/// eine Datei der Session zeigt, öffnet oder liest, prüft über diese Funktion und `resolve`.
pub fn allowed_roots(
    registry: &SessionRegistry,
    session_id: &str,
) -> Result<Vec<PathBuf>, CommandError> {
    let input = registry.changes_input(session_id, ChangesReach::Project)?;
    let mut roots = file_links::roots(&input).allowed;
    roots.extend(scratchpad_roots(registry, session_id)?);
    Ok(roots)
}

/// Die beiden Scratchpads *dieser* Session, soweit sie Wurzeln sein dürfen (`real_scratchpad`).
pub fn scratchpad_roots(
    registry: &SessionRegistry,
    session_id: &str,
) -> Result<Vec<PathBuf>, CommandError> {
    Ok(with_scratchpads(
        Vec::new(),
        registry.scratchpad_dir(session_id)?,
        registry.cli_scratchpad_dir(session_id)?,
    ))
}

/// `base` und die Scratchpads, soweit sie Wurzeln sein dürfen (`real_scratchpad`).
pub fn with_scratchpads(
    mut base: Vec<PathBuf>,
    scratchpad: Option<PathBuf>,
    cli_scratchpad: Option<PathBuf>,
) -> Vec<PathBuf> {
    base.extend(real_scratchpad(scratchpad));
    base.extend(real_scratchpad(cli_scratchpad));
    base
}

/// Der Scratchpad-Ordner, wenn er selbst kein symbolischer Link ist: Ein Link als Wurzel machte jeden
/// Ordner, auf den er zeigt, zur erlaubten Wurzel.
pub fn real_scratchpad(dir: Option<PathBuf>) -> Option<PathBuf> {
    let dir = dir?;
    let metadata = fs::symlink_metadata(&dir).ok()?;
    (!metadata.file_type().is_symlink()).then_some(dir)
}

/// Die kanonische Datei `path` der Session, wenn sie in den Wurzeln von `allowed_roots` liegt.
pub fn resolve_for_session(
    registry: &SessionRegistry,
    session_id: &str,
    path: &str,
) -> Result<PathBuf, CommandError> {
    resolve(path, &allowed_roots(registry, session_id)?)
}

/// Die kanonische Datei `path`, wenn sie nach `fs::canonicalize` unter einer kanonischen Wurzel aus
/// `allowed` liegt. Es gibt keine Prüfung der Endung: Der Betrachter läuft abgeschottet; was ein Programm
/// starten könnte, sperrt `artifacts::is_program_locked` beim Öffnen.
pub fn resolve(path: &str, allowed: &[PathBuf]) -> Result<PathBuf, CommandError> {
    // Ein Netzwerkpfad (`\\server\teil`, auch `\\?\UNC\…`) wird nie angefasst: schon `is_file` dahinter
    // verbände sich mit dem Rechner.
    if is_network_path(path) {
        return Err(CommandError::FileNotAllowed(format!(
            "Netzwerkpfade werden nicht geöffnet: {path}"
        )));
    }
    // Ein Doppelpunkt hinter dem Laufwerk adressiert unter Windows einen Datenstrom der Datei davor
    // (wie in `file_links::resolve`).
    if path
        .char_indices()
        .any(|(index, character): (usize, char)| character == ':' && index != 1)
    {
        return Err(CommandError::FileNotAllowed(format!(
            "Ungültiger Pfad {path}"
        )));
    }
    let given = Path::new(path);
    if !given.is_absolute() {
        return Err(CommandError::FileNotAllowed(format!(
            "Kein absoluter Pfad: {path}"
        )));
    }
    if !given.is_file() {
        return Err(CommandError::FileNotFound(path.to_owned()));
    }
    let target = fs::canonicalize(given)?;
    let is_inside = allowed
        .iter()
        .filter_map(|root: &PathBuf| fs::canonicalize(root).ok())
        .any(|root: PathBuf| target.starts_with(&root));
    if !is_inside {
        return Err(CommandError::FileNotAllowed(OUTSIDE.to_owned()));
    }
    Ok(target)
}

/// `\\server\teil`, `\\?\UNC\server\teil` und unter Windows `//server/teil`.
fn is_network_path(path: &str) -> bool {
    path.starts_with("\\\\") || (cfg!(windows) && path.starts_with("//"))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Setup {
        root: PathBuf,
        workspace: PathBuf,
        scratchpad: PathBuf,
    }

    impl Setup {
        fn new() -> Setup {
            let root = fs::canonicalize({
                let root = std::env::temp_dir().join(format!(
                    "verwalter-viewer-{}-{}",
                    std::process::id(),
                    uuid::Uuid::new_v4().simple()
                ));
                fs::create_dir_all(root.join("workspace")).expect("workspace");
                fs::create_dir_all(root.join("scratchpad")).expect("scratchpad");
                fs::create_dir_all(root.join("draussen")).expect("draussen");
                root
            })
            .expect("kanonisch");
            Setup {
                workspace: root.join("workspace"),
                scratchpad: root.join("scratchpad"),
                root,
            }
        }

        /// Der Pfad in der Form, die die App an `resolve` gibt (ohne `\\?\`).
        fn app_path(path: &Path) -> String {
            crate::filesystem::display_path(&path.to_string_lossy())
        }

        fn file(&self, folder: &str, name: &str) -> String {
            let path = self.root.join(folder).join(name);
            fs::write(&path, "x").expect("Datei");
            Setup::app_path(&path)
        }

        fn allowed(&self) -> Vec<PathBuf> {
            vec![self.workspace.clone(), self.scratchpad.clone()]
        }
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn a_file_in_the_workspace_is_inside_the_limit() {
        let setup = Setup::new();
        let path = setup.file("workspace", "bild.png");
        assert_eq!(
            resolve(&path, &setup.allowed()).expect("erlaubt"),
            setup.workspace.join("bild.png")
        );
    }

    #[test]
    fn a_file_in_the_scratchpad_outside_the_workspace_is_inside_the_limit() {
        let setup = Setup::new();
        let path = setup.file("scratchpad", "ton.ogg");
        assert!(resolve(&path, &setup.allowed()).is_ok());
    }

    #[test]
    fn a_file_outside_workspace_and_scratchpad_is_not_allowed() {
        let setup = Setup::new();
        let path = setup.file("draussen", "geheim.png");
        assert!(matches!(
            resolve(&path, &setup.allowed()),
            Err(CommandError::FileNotAllowed(text)) if text == OUTSIDE
        ));
    }

    #[test]
    fn a_path_that_climbs_out_with_dotdot_is_not_allowed() {
        let setup = Setup::new();
        setup.file("draussen", "geheim.png");
        let path = format!(
            "{}/../draussen/geheim.png",
            Setup::app_path(&setup.workspace)
        );
        assert!(matches!(
            resolve(&path, &setup.allowed()),
            Err(CommandError::FileNotAllowed(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_inside_that_points_outside_is_not_allowed() {
        let setup = Setup::new();
        let outside = setup.file("draussen", "geheim.png");
        let link = setup.workspace.join("link.png");
        std::os::unix::fs::symlink(&outside, &link).expect("Symlink");
        assert!(matches!(
            resolve(&Setup::app_path(&link), &setup.allowed()),
            Err(CommandError::FileNotAllowed(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_inside_that_points_inside_gives_its_canonical_target() {
        let setup = Setup::new();
        let real = setup.file("workspace", "echt.png");
        let link = setup.workspace.join("link.png");
        std::os::unix::fs::symlink(&real, &link).expect("Symlink");
        assert_eq!(
            resolve(&Setup::app_path(&link), &setup.allowed()).expect("erlaubt"),
            setup.workspace.join("echt.png")
        );
    }

    #[test]
    fn a_relative_path_is_refused() {
        let setup = Setup::new();
        setup.file("workspace", "bild.png");
        assert!(matches!(
            resolve("bild.png", &setup.allowed()),
            Err(CommandError::FileNotAllowed(_))
        ));
    }

    #[test]
    fn a_colon_anywhere_but_after_the_drive_letter_is_refused() {
        let setup = Setup::new();
        let path = format!("{}:strom", setup.file("workspace", "bild.png"));
        assert!(matches!(
            resolve(&path, &setup.allowed()),
            Err(CommandError::FileNotAllowed(_))
        ));
    }

    #[test]
    fn a_folder_and_a_missing_file_are_not_found() {
        let setup = Setup::new();
        let folder = Setup::app_path(&setup.workspace);
        assert!(matches!(
            resolve(&folder, &setup.allowed()),
            Err(CommandError::FileNotFound(_))
        ));
        let missing = setup.workspace.join("weg.png");
        assert!(matches!(
            resolve(&Setup::app_path(&missing), &setup.allowed()),
            Err(CommandError::FileNotFound(_))
        ));
    }

    #[test]
    fn a_sibling_folder_with_the_same_name_prefix_is_not_inside() {
        let setup = Setup::new();
        fs::create_dir_all(setup.root.join("workspace-x")).expect("Nachbar");
        let path = setup.file("workspace-x", "bild.png");
        assert!(matches!(
            resolve(&path, &setup.allowed()),
            Err(CommandError::FileNotAllowed(_))
        ));
    }
}
