//! Prüfung der Paketdaten vor dem Speichern. Jeder Fehler ist ein ganzer Satz für den Benutzer;
//! gespeichert wird nur, was die Prüfung ganz besteht.
use std::path::Path;

use super::model::{
    MAX_LEVEL, MAX_NAME_CHARS, MAX_OPACITY, SoundData, SoundTone, StyleColors, StyleData,
};

/// Prüft und bereinigt (Farben klein geschrieben) ein Stilpaket.
pub fn validate_style(data: &mut StyleData, dir: &Path) -> Result<(), String> {
    validate_colors(&mut data.dark, "dunkel")?;
    validate_colors(&mut data.light, "hell")?;
    if data.sidebar_opacity > MAX_OPACITY || data.content_opacity > MAX_OPACITY {
        return Err(format!(
            "Die Deckkraft der Hintergrundbilder darf höchstens {MAX_OPACITY} Prozent sein."
        ));
    }
    for file in [&data.sidebar_image, &data.content_image, &data.icon] {
        validate_file_name(file.as_deref(), dir)?;
    }
    Ok(())
}

/// Prüft und bereinigt ein Klangthema: Pegel höchstens 100, jede Datei im Paketordner; Einträge ohne
/// Datei, ohne eingebauten Ton und mit Pegel 100 sagen nichts und entfallen.
pub fn validate_sound(data: &mut SoundData, dir: &Path) -> Result<(), String> {
    for tone in data.tones.values() {
        if tone.level > MAX_LEVEL {
            return Err(format!(
                "Der Pegel eines Tons darf höchstens {MAX_LEVEL} sein."
            ));
        }
        validate_file_name(tone.file.as_deref(), dir)?;
    }
    data.tones
        .retain(|_, tone: &mut SoundTone| *tone != SoundTone::standard());
    Ok(())
}

/// Ein Name: getrimmt, nicht leer, höchstens `MAX_NAME_CHARS` Zeichen.
pub fn clean_name(name: &str, what: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(format!("{what} darf nicht leer sein."));
    }
    if trimmed.chars().count() > MAX_NAME_CHARS {
        return Err(format!(
            "{what} darf höchstens {MAX_NAME_CHARS} Zeichen lang sein."
        ));
    }
    Ok(trimmed.to_owned())
}

/// Ob `name` ein reiner Dateiname ist: kein Pfad, kein Laufwerk, nichts außerhalb des Ordners.
pub fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', ':'])
}

/// Ein Dateiname in den Daten muss eine vorhandene Datei im Paketordner sein.
pub fn validate_file_name(name: Option<&str>, dir: &Path) -> Result<(), String> {
    let Some(name) = name else {
        return Ok(());
    };
    if !is_plain_file_name(name) || !dir.join(name).is_file() {
        return Err(format!(
            "Die Datei „{name}“ liegt nicht im Ordner des Pakets."
        ));
    }
    Ok(())
}

fn validate_colors(colors: &mut StyleColors, theme: &str) -> Result<(), String> {
    for color in colors.all_mut() {
        if !is_hex_color(color) {
            return Err(format!(
                "Die Farbe „{color}“ ({theme}) ist ungültig: erwartet wird #rrggbb."
            ));
        }
        color.make_ascii_lowercase();
    }
    Ok(())
}

fn is_hex_color(text: &str) -> bool {
    let Some(digits) = text.strip_prefix('#') else {
        return false;
    };
    digits.len() == 6
        && digits
            .chars()
            .all(|character: char| character.is_ascii_hexdigit())
}
