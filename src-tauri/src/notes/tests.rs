use std::path::PathBuf;
use std::sync::Arc;

use super::model::NoteText;
use super::{MAX_NOTE_BYTES, path_of, read, write};
use crate::error::CommandError;

/// Ein eigener Ordner unter dem temporären Ordner, der am Ende verschwindet.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Scratch {
        let dir = std::env::temp_dir().join(format!("verwalter-notes-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("Ordner anlegen");
        Scratch(dir)
    }

    fn note(&self, id: &str) -> PathBuf {
        path_of(&self.0, id).expect("gültige ID")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn names_in(folder: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(folder)
        .expect("Ordner lesen")
        .map(|entry| {
            entry
                .expect("Eintrag")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
fn a_missing_note_reads_empty_and_creates_nothing() {
    let scratch = Scratch::new();
    let note = read(&scratch.note("p-1")).expect("lesen");
    assert_eq!(
        note,
        NoteText {
            text: String::new(),
            modified_ms: 0.0
        }
    );
    assert!(names_in(&scratch.0).is_empty());
}

#[test]
fn a_written_note_reads_back_unchanged() {
    let scratch = Scratch::new();
    let path = scratch.note("p-1");
    let text = "Größe: äöüß\r\nzweite Zeile\r\n";
    let saved = write(&path, text).expect("schreiben");
    let read_back = read(&path).expect("lesen");
    assert_eq!(read_back.text, text);
    assert!(saved.modified_ms > 0.0);
    assert_eq!(names_in(path.parent().expect("Ordner")), vec!["p-1.txt"]);
}

#[test]
fn an_id_with_path_characters_is_refused_and_writes_nothing() {
    let scratch = Scratch::new();
    for id in ["", "..", "../x", "a/b", "a\\b", "a.b", "a b"] {
        assert!(
            matches!(path_of(&scratch.0, id), Err(CommandError::Internal(_))),
            "{id:?}"
        );
    }
    assert!(names_in(&scratch.0).is_empty());
}

#[test]
fn a_note_over_one_mebibyte_is_refused_and_leaves_the_old_text() {
    let scratch = Scratch::new();
    let path = scratch.note("p-1");
    write(&path, "alt").expect("schreiben");
    let at_limit = "a".repeat(MAX_NOTE_BYTES);
    write(&path, &at_limit).expect("genau 1 MiB ist erlaubt");
    let too_big = "a".repeat(MAX_NOTE_BYTES + 1);
    assert!(matches!(
        write(&path, &too_big),
        Err(CommandError::Internal(_))
    ));
    assert_eq!(read(&path).expect("lesen").text, at_limit);
}

#[test]
fn concurrent_writes_leave_one_complete_text() {
    let scratch = Scratch::new();
    let path = Arc::new(scratch.note("p-1"));
    let texts: Vec<String> = (0..8)
        .map(|index: usize| format!("{index}").repeat(50_000))
        .collect();
    let handles: Vec<_> = texts
        .iter()
        .cloned()
        .map(|text: String| {
            let path = Arc::clone(&path);
            std::thread::spawn(move || {
                for _ in 0..5 {
                    write(&path, &text).expect("schreiben");
                }
            })
        })
        .collect();
    for handle in handles {
        handle.join().expect("Thread");
    }
    let last = read(&path).expect("lesen").text;
    assert!(texts.contains(&last));
    assert_eq!(names_in(path.parent().expect("Ordner")), vec!["p-1.txt"]);
}
