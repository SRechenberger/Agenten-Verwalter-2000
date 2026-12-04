//! Handles der Betrachter-Adresse (ADR 091): jede geprüfte Datei, die die App zeigt, bekommt eine
//! zufällige Kennung. Nur über sie liefert der Artefakt-Server eine Datei außerhalb von
//! `.artefakte` aus; wer den Pfad kennt, aber keinen Handle hat, erreicht sie nicht.
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// So viele Dateien bleiben erreichbar; danach fällt der älteste Handle weg.
const MAX_HANDLES: usize = 512;

/// Handle und echter Pfad je Datei, älteste vorn; als Tauri-State verwaltet.
#[derive(Default)]
pub struct ViewHandles(Mutex<VecDeque<(String, PathBuf)>>);

impl ViewHandles {
    /// Der Handle der Datei `path`, die der Aufrufer schon geprüft hat; derselbe Pfad behält ihn.
    pub fn issue(&self, path: PathBuf) -> String {
        let mut entries = self.entries();
        if let Some((handle, _)) = entries
            .iter()
            .find(|(_, known): &&(String, PathBuf)| *known == path)
        {
            return handle.clone();
        }
        let handle: String = uuid::Uuid::new_v4().simple().to_string();
        entries.push_back((handle.clone(), path));
        if entries.len() > MAX_HANDLES {
            entries.pop_front();
        }
        handle
    }

    /// Der Pfad hinter `handle`; ein Treffer ist buchstabengleich mit einem ausgegebenen Handle.
    pub fn get(&self, handle: &str) -> Option<PathBuf> {
        self.entries()
            .iter()
            .find(|(known, _): &&(String, PathBuf)| known == handle)
            .map(|(_, path): &(String, PathBuf)| path.clone())
    }

    /// Nach einem Panic eines anderen Threads bleibt die Liste brauchbar: jeder Schritt lässt sie
    /// vollständig zurück.
    fn entries(&self) -> MutexGuard<'_, VecDeque<(String, PathBuf)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn the_same_path_keeps_its_handle_and_another_path_gets_another() {
        let handles = ViewHandles::default();
        let first = handles.issue(PathBuf::from("/a/x.png"));
        assert_eq!(handles.issue(PathBuf::from("/a/x.png")), first);
        assert_ne!(handles.issue(PathBuf::from("/a/y.png")), first);
        assert_eq!(handles.get(&first), Some(PathBuf::from("/a/x.png")));
    }

    #[test]
    fn an_unknown_handle_finds_no_path() {
        let handles = ViewHandles::default();
        handles.issue(PathBuf::from("/a/x.png"));
        assert_eq!(handles.get("nicht-ausgegeben"), None);
        assert_eq!(handles.get(""), None);
    }

    #[test]
    fn at_most_512_handles_stay_and_the_oldest_falls_out_first() {
        let handles = ViewHandles::default();
        let oldest = handles.issue(PathBuf::from("/a/0"));
        let mut newest = String::new();
        for number in 1..=MAX_HANDLES {
            newest = handles.issue(PathBuf::from(format!("/a/{number}")));
        }
        assert_eq!(handles.get(&oldest), None);
        assert_eq!(handles.get(&newest), Some(PathBuf::from("/a/512")));
        assert_eq!(handles.entries().len(), MAX_HANDLES);
    }

    #[test]
    fn a_handle_is_32_hex_digits() {
        let handle = ViewHandles::default().issue(PathBuf::from("/a/x.png"));
        assert_eq!(handle.len(), 32);
        assert!(handle.bytes().all(|byte: u8| byte.is_ascii_hexdigit()));
    }

    #[test]
    fn a_poisoned_lock_leaves_the_list_usable() {
        let handles = Arc::new(ViewHandles::default());
        let known = handles.issue(PathBuf::from("/a/x.png"));
        let other = Arc::clone(&handles);
        let _ = std::thread::spawn(move || {
            let _guard = other.0.lock().expect("Sperre");
            panic!("absichtlich");
        })
        .join();
        assert_eq!(handles.get(&known), Some(PathBuf::from("/a/x.png")));
        assert!(!handles.issue(PathBuf::from("/a/y.png")).is_empty());
    }
}
