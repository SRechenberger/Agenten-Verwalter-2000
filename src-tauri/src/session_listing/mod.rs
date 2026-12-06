//! Die Session-Dateien (ADR 091, Nachtrag Stufe 2): je Session des Vorhabens ihre Scratchpads und die
//! Dateien, die der Agent geschrieben oder in einer Antwort genannt hat, alle innerhalb der Grenze
//! von `viewer::allowed_roots`. Die Liste liest nur; sie schreibt nichts.
pub mod links;
pub mod model;

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::artifacts::model::ArtifactKind;
use crate::artifacts::{is_program_locked, kind_of};
use crate::background::scratchpad;
use crate::error::CommandError;
use crate::files::{self, model::FileContent};
use crate::filesystem::{display_path, native_path};
use crate::sessions::registry::SessionRegistry;
use crate::viewer;
use model::{SessionFile, SessionFileGroup, SessionFileOrigin, SessionFilesListing};

/// Eine Session des Zuhauses der anfragenden Session, mit allem, was die Liste braucht.
pub struct Member {
    pub id: String,
    pub number: u32,
    pub name: String,
    pub scratchpad: Option<PathBuf>,
    pub cli_scratchpad: Option<PathBuf>,
    /// Die geschriebenen Pfade (`session_files`, Vergleichsschlüssel).
    pub written: Vec<String>,
    /// Die genannten Pfade (`session_links`).
    pub linked: Vec<String>,
}

/// Was das Vorhaben der Liste vorgibt.
pub struct Scope<'a> {
    /// Die Wurzeln aus ADR 023.
    pub allowed: &'a [PathBuf],
    /// Die Ordner der Repository-Einträge (`sources::sources`).
    pub entries: &'a [PathBuf],
    /// Der Ordner `.artefakte`.
    pub artifacts: &'a Path,
}

/// Die Fassung der Datei `path` der Session `owner`: der Besitzer der Datei, nicht die anfragende
/// Session. Die Grenze ist die von `viewer::allowed_roots` für ihn. Eine Datei, die es nicht mehr
/// gibt, ist `Missing` wie in `files::read::read`; `FileNotFound` hat das für jeden absoluten Pfad
/// ohnehin schon verraten.
pub fn read(
    registry: &SessionRegistry,
    owner: &str,
    path: &str,
) -> Result<FileContent, CommandError> {
    let real = match viewer::resolve_for_session(registry, owner, path) {
        Err(CommandError::FileNotFound(_)) => return Ok(FileContent::Missing),
        other => other?,
    };
    let (Some(dir), Some(name)) = (real.parent(), real.file_name()) else {
        return Err(CommandError::FileNotFound(path.to_owned()));
    };
    files::read::read(dir, &name.to_string_lossy())
}

/// Die Liste der Sessions von `members`; die Session `requester` steht zuerst. Jede Datei besteht
/// `viewer::resolve` mit den Wurzeln aus ADR 023 und den beiden Scratchpads *ihrer* Session, sonst
/// fehlt sie ohne Fehler.
pub fn list(requester: &str, members: Vec<Member>, scope: &Scope<'_>) -> SessionFilesListing {
    // Ein Scratchpad, das selbst ein Link ist, fällt weg: für die Liste wie für die Grenze.
    let members: Vec<Member> = members
        .into_iter()
        .map(|member: Member| Member {
            scratchpad: viewer::real_scratchpad(member.scratchpad),
            cli_scratchpad: viewer::real_scratchpad(member.cli_scratchpad),
            ..member
        })
        .collect();
    let scratchpads: Vec<PathBuf> = members
        .iter()
        .flat_map(|member: &Member| [&member.scratchpad, &member.cli_scratchpad])
        .flatten()
        .filter_map(|dir: &PathBuf| fs::canonicalize(dir).ok())
        .collect();
    let excluded: Vec<PathBuf> = scope
        .entries
        .iter()
        .map(PathBuf::as_path)
        .chain(std::iter::once(scope.artifacts))
        .filter_map(|dir: &Path| fs::canonicalize(dir).ok())
        .chain(scratchpads)
        .collect();
    let mut groups: Vec<SessionFileGroup> = members
        .into_iter()
        .map(|member: Member| group_of(member, scope, &excluded))
        .filter(|group: &SessionFileGroup| !group.files.is_empty() || !group.errors.is_empty())
        .collect();
    groups.sort_by_key(|group: &SessionFileGroup| {
        (
            group.session_id != requester,
            std::cmp::Reverse(group.number),
        )
    });
    SessionFilesListing { groups }
}

fn group_of(member: Member, scope: &Scope<'_>, excluded: &[PathBuf]) -> SessionFileGroup {
    let roots: Vec<PathBuf> = viewer::with_scratchpads(
        scope.allowed.to_vec(),
        member.scratchpad.clone(),
        member.cli_scratchpad.clone(),
    )
    .iter()
    // Einmal kanonisch statt je Datei: `resolve` kanonisiert jede Wurzel bei jedem Aufruf.
    .filter_map(|root: &PathBuf| fs::canonicalize(root).ok())
    .collect();
    let written: HashSet<PathBuf> = resolved(&member.written, &roots);
    let linked: HashSet<PathBuf> = resolved(&member.linked, &roots);
    let mut group = SessionFileGroup {
        session_id: member.id.clone(),
        number: member.number,
        name: member.name.clone(),
        scratchpad_dir: member
            .scratchpad
            .as_ref()
            .map(|dir: &PathBuf| dir.to_string_lossy().into_owned()),
        cli_scratchpad_dir: member
            .cli_scratchpad
            .as_ref()
            .map(|dir: &PathBuf| dir.to_string_lossy().into_owned()),
        files: Vec::new(),
        truncated: false,
        errors: Vec::new(),
    };
    for (origin, dir, label) in [
        (
            SessionFileOrigin::Scratchpad,
            member.scratchpad.as_deref(),
            "Scratchpad des Verwalters",
        ),
        (
            SessionFileOrigin::CliScratchpad,
            member.cli_scratchpad.as_deref(),
            "Scratchpad der Kommandozeile",
        ),
    ] {
        if let Some(dir) = dir {
            scan_scratchpad(origin, dir, label, &roots, &written, &linked, &mut group);
        }
    }
    let known: HashSet<PathBuf> = group
        .files
        .iter()
        .map(|file: &SessionFile| native_path(&file.path))
        .collect();
    let elsewhere: HashSet<&PathBuf> = written.union(&linked).collect();
    let mut elsewhere: Vec<&PathBuf> = elsewhere.into_iter().collect();
    elsewhere.sort();
    for canonical in elsewhere {
        let is_known = known.contains(&native_path(&display_path(&canonical.to_string_lossy())));
        if is_known
            || excluded
                .iter()
                .any(|dir: &PathBuf| canonical.starts_with(dir))
        {
            continue;
        }
        let file = file_of(
            canonical,
            SessionFileOrigin::Elsewhere,
            String::new(),
            written.contains(canonical),
            linked.contains(canonical),
        );
        group.files.extend(file);
    }
    group
        .files
        .sort_by(|left: &SessionFile, right: &SessionFile| {
            (left.origin, &left.folder, &left.name).cmp(&(right.origin, &right.folder, &right.name))
        });
    group
}

/// Die kanonischen Dateien aus `paths`, die in `roots` liegen; alles andere fällt ohne Fehler weg.
fn resolved(paths: &[String], roots: &[PathBuf]) -> HashSet<PathBuf> {
    paths
        .iter()
        .filter_map(|path: &String| viewer::resolve(path, roots).ok())
        .collect()
}

/// Die Dateien eines Scratchpads. Fehlt der Ordner, ist er leer; lässt er sich aus einem anderen Grund
/// nicht lesen, steht ein Satz in `errors`.
fn scan_scratchpad(
    origin: SessionFileOrigin,
    dir: &Path,
    label: &str,
    roots: &[PathBuf],
    written: &HashSet<PathBuf>,
    linked: &HashSet<PathBuf>,
    group: &mut SessionFileGroup,
) {
    if let Err(error) = fs::read_dir(dir) {
        if error.kind() != io::ErrorKind::NotFound {
            group
                .errors
                .push(format!("{label} lässt sich nicht lesen: {error}"));
        }
        return;
    }
    let listing = scratchpad::list(Some(dir));
    group.truncated |= listing.truncated;
    for entry in listing.entries.iter().filter(|entry| !entry.is_dir) {
        let given = dir.join(&entry.path);
        let Ok(canonical) = viewer::resolve(&given.to_string_lossy(), roots) else {
            continue;
        };
        let folder = entry
            .path
            .rsplit_once('/')
            .map_or_else(String::new, |(folder, _)| folder.to_owned());
        group.files.extend(file_of(
            &canonical,
            origin,
            folder,
            written.contains(&canonical),
            linked.contains(&canonical),
        ));
    }
}

/// Der Eintrag der Liste für die kanonische Datei; `None`, wenn sie sich nicht mehr lesen lässt.
fn file_of(
    canonical: &Path,
    origin: SessionFileOrigin,
    folder: String,
    written: bool,
    linked: bool,
) -> Option<SessionFile> {
    let metadata = fs::metadata(canonical).ok()?;
    let name = canonical.file_name()?.to_string_lossy().into_owned();
    let folder = if origin == SessionFileOrigin::Elsewhere {
        let parent = canonical.parent()?;
        display_path(&parent.to_string_lossy())
    } else {
        folder
    };
    let kind = kind_of(canonical);
    Some(SessionFile {
        path: display_path(&canonical.to_string_lossy()),
        folder,
        name,
        origin,
        written,
        linked,
        bytes: metadata.len(),
        modified_at: metadata.modified().ok().and_then(|modified| {
            modified
                .duration_since(UNIX_EPOCH)
                .ok()
                .map(|elapsed| elapsed.as_secs_f64() * 1000.0)
        }),
        kind,
        viewer: matches!(
            kind,
            ArtifactKind::Image | ArtifactKind::Video | ArtifactKind::Audio | ArtifactKind::Pdf
        ),
        executable: is_program_locked(canonical),
    })
}

#[cfg(test)]
mod tests;
