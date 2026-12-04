//! Fenster-Symbol aus dem aktiven Theme: setzt das Symbol des Hauptfensters (Titelleiste und
//! Taskleiste, nicht die exe, ADR 086). Ohne Symbol im Theme oder bei einem Fehler gilt wieder das
//! Symbol der App. Unter Wayland setzt kein Fenster ein Symbol (E16).
use std::fs;
use std::path::Path;

use tauri::image::Image;
use tauri::{AppHandle, Manager};

use super::kinds::{PackFile, file_ref};
use super::{get, skins_root};
use crate::db::Database;
use crate::filesystem::workspace::data_dir;
use crate::settings;

const MAIN_WINDOW_LABEL: &str = "main";

/// Die Bytes des Symbols vom aktiven Theme; `None` ohne aktives Theme, ohne Symbol darin und bei
/// einer Datei, die fehlt oder sich nicht lesen lässt. Rein: kein Tauri, damit ein Test sie fährt.
pub fn active_icon_bytes(database: &Database, root: &Path) -> Option<Vec<u8>> {
    let style_id = match settings::load(database) {
        Ok(loaded) => loaded.skin_style?,
        Err(error) => {
            eprintln!("Einstellungen für das Fenster-Symbol nicht lesbar: {error}");
            return None;
        }
    };
    let mut pack = get(database, root, &style_id).ok()?;
    // Über die Rolle statt über die Art: ein Paket ohne Symbol-Rolle hat kein Symbol.
    let name = file_ref(&mut pack.data, &PackFile::Icon).ok()?.take()?;
    let path = Path::new(&pack.dir).join(name);
    match fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(error) => {
            eprintln!("Symbol {} nicht lesbar: {error}", path.display());
            None
        }
    }
}

/// Setzt das Symbol nach dem aktiven Theme, sonst das der App. Fehler stehen nur im Log: das Symbol
/// ist kosmetisch und darf weder den Start noch eine Änderung am Paket scheitern lassen.
pub fn apply_with(app: &AppHandle, database: &Database) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) else {
        return;
    };
    let root = match data_dir(app) {
        Ok(data) => skins_root(&data),
        Err(error) => {
            eprintln!("Datenordner für das Fenster-Symbol nicht gefunden: {error}");
            return;
        }
    };
    let themed: Option<Image<'static>> =
        active_icon_bytes(database, &root).and_then(|bytes: Vec<u8>| {
            match Image::from_bytes(&bytes) {
                Ok(image) => Some(image.to_owned()),
                Err(error) => {
                    eprintln!("Das Symbol des Themes ist kein lesbares PNG oder ICO: {error}");
                    None
                }
            }
        });
    let Some(image) = themed.or_else(|| app.default_window_icon().cloned()) else {
        return;
    };
    if let Err(error) = window.set_icon(image) {
        eprintln!("Fenster-Symbol nicht gesetzt: {error}");
    }
}

/// Setzt das Symbol neu, wenn `pack_id` das aktive Theme ist; andere Pakete ändern es nicht.
pub fn apply_if_active(app: &AppHandle, database: &Database, pack_id: &str) {
    match settings::load(database) {
        Ok(loaded) if loaded.skin_style.as_deref() == Some(pack_id) => apply_with(app, database),
        Ok(_) => {}
        Err(error) => eprintln!("Einstellungen für das Fenster-Symbol nicht lesbar: {error}"),
    }
}
