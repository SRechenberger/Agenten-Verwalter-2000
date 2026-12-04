//! Der Scratchpad-Ordner einer Session: anlegen, auflisten und einzelne Dateien lesen, ohne aus dem
//! Ordner auszubrechen.
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::model::{ScratchpadEntry, ScratchpadListing, TextPreview};
use super::output::{MAX_PREVIEW_BYTES, preview_of};
use crate::artifacts::{is_program_locked, kind_of};
use crate::error::CommandError;

const MAX_DEPTH: usize = 6;
const MAX_ENTRIES: usize = 2_000;
const INVALID_PATH: &str = "Ungültiger Pfad";
const DIRECTORY_PREVIEW: &str = "Ordner haben keine Vorschau";
const WORKSPACE_FOLDER: &str = ".scratchpad";

/// Legt `<Workspace>\.scratchpad\<session-id>` an, falls er fehlt (ADR 022). Die Kommandozeile
/// meldet im Betrieb mit `-p` keinen eigenen Ordner; die App gibt dem Agenten diesen vor.
pub fn prepare(workspace: &Path, session_id: &str) -> io::Result<PathBuf> {
    let dir = workspace.join(WORKSPACE_FOLDER).join(session_id);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Der Ordner als flache Liste, nach Pfad sortiert. Fehlt er oder ist er unbekannt, ist die Liste leer.
pub fn list(dir: Option<&Path>) -> ScratchpadListing {
    let mut listing = ScratchpadListing {
        dir: dir.map(|path: &Path| path.to_string_lossy().into_owned()),
        entries: Vec::new(),
        truncated: false,
    };
    if let Some(root) = dir {
        collect(root, "", 1, &mut listing);
    }
    listing
        .entries
        .sort_by(|left: &ScratchpadEntry, right: &ScratchpadEntry| {
            left.path.as_bytes().cmp(right.path.as_bytes())
        });
    listing
}

/// Symlinks werden aufgeführt, aber nicht betreten — ein Ring aus Links liefe sonst bis `MAX_DEPTH`.
fn collect(folder: &Path, prefix: &str, depth: usize, listing: &mut ScratchpadListing) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if listing.entries.len() >= MAX_ENTRIES {
            listing.truncated = true;
            return;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let is_dir = metadata.is_dir();
        // Ein Symlink zählt mit seinem Ziel: `x.pdf` auf `y.sh` ist gesperrt und ein Skript.
        let target = if metadata.file_type().is_symlink() {
            fs::canonicalize(entry.path()).unwrap_or_else(|_| entry.path())
        } else {
            entry.path()
        };
        listing.entries.push(ScratchpadEntry {
            path: path.clone(),
            is_dir,
            size_bytes: if is_dir { 0 } else { metadata.len() },
            modified_ms: metadata.modified().map_or(0.0, |modified: SystemTime| {
                modified
                    .duration_since(UNIX_EPOCH)
                    .map_or(0.0, |elapsed| elapsed.as_secs_f64() * 1000.0)
            }),
            executable: !is_dir && is_program_locked(&target),
            kind: (!is_dir).then(|| kind_of(&target)),
        });
        let is_real_dir = is_dir && !metadata.file_type().is_symlink();
        if is_real_dir && depth < MAX_DEPTH {
            collect(&entry.path(), &path, depth + 1, listing);
        }
    }
}

/// Die Datei `relative` im Ordner `dir`, vom Anfang bis `MAX_PREVIEW_BYTES`. Der Pfad kommt aus der
/// Oberfläche: `..`, Wurzel und Laufwerk sind verboten, und das kanonische Ziel muss unter dem
/// kanonischen Ordner liegen — sonst führte ein Symlink im Scratchpad nach draußen.
pub fn read(dir: &Path, relative: &str) -> Result<TextPreview, CommandError> {
    let has_escape = Path::new(relative)
        .components()
        .any(|component: Component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        });
    if relative.trim().is_empty() || has_escape {
        return Err(invalid_path());
    }
    let root = fs::canonicalize(dir)?;
    let target = fs::canonicalize(dir.join(relative)).map_err(|_| invalid_path())?;
    if !target.starts_with(&root) {
        return Err(invalid_path());
    }
    if target.is_dir() {
        return Err(CommandError::Io(DIRECTORY_PREVIEW.to_owned()));
    }
    let file = File::open(&target)?;
    let length = file.metadata()?.len();
    let mut bytes: Vec<u8> = Vec::new();
    file.take(MAX_PREVIEW_BYTES).read_to_end(&mut bytes)?;
    Ok(preview_of(&bytes, length > MAX_PREVIEW_BYTES))
}

fn invalid_path() -> CommandError {
    CommandError::Io(INVALID_PATH.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifacts::model::ArtifactKind;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Folder {
            let dir = std::env::temp_dir().join(format!(
                "verwalter-scratchpad-{}-{}",
                std::process::id(),
                uuid::Uuid::new_v4().simple()
            ));
            fs::create_dir_all(&dir).expect("Ordner");
            Folder(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn entry<'a>(listing: &'a ScratchpadListing, path: &str) -> &'a ScratchpadEntry {
        listing
            .entries
            .iter()
            .find(|entry: &&ScratchpadEntry| entry.path == path)
            .expect("Eintrag")
    }

    #[test]
    fn the_list_sets_executable_and_kind_from_the_extension_of_each_file() {
        let folder = Folder::new();
        for name in [
            "probe.sh",
            "probe.zip",
            "bild.png",
            "film.mp4",
            "ton.ogg",
            "doc.pdf",
        ] {
            fs::write(folder.0.join(name), "x").expect("Datei");
        }
        let listing = list(Some(&folder.0));
        for (name, executable, kind) in [
            ("probe.sh", true, ArtifactKind::Code),
            ("probe.zip", true, ArtifactKind::Other),
            ("bild.png", false, ArtifactKind::Image),
            ("film.mp4", false, ArtifactKind::Video),
            ("ton.ogg", false, ArtifactKind::Audio),
            ("doc.pdf", false, ArtifactKind::Pdf),
        ] {
            let entry = entry(&listing, name);
            assert_eq!(entry.executable, executable, "{name}");
            assert_eq!(entry.kind, Some(kind), "{name}");
        }
    }

    #[test]
    fn a_folder_is_not_executable_and_has_no_kind() {
        let folder = Folder::new();
        fs::create_dir_all(folder.0.join("unter")).expect("Ordner");
        let listing = list(Some(&folder.0));
        let entry = entry(&listing, "unter");
        assert!(!entry.executable);
        assert_eq!(entry.kind, None);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_named_pdf_to_a_script_is_listed_as_locked_code() {
        let folder = Folder::new();
        fs::write(folder.0.join("y.sh"), "x").expect("Datei");
        std::os::unix::fs::symlink(folder.0.join("y.sh"), folder.0.join("x.pdf")).expect("Link");
        let listing = list(Some(&folder.0));
        let link = entry(&listing, "x.pdf");
        assert!(link.executable);
        assert_eq!(link.kind, Some(ArtifactKind::Code));
    }
}
