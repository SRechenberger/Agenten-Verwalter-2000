//! Alles, was je Art eines Pakets verschieden ist (ADR 086, Abschnitt „Paket-Kern für weitere
//! Arten“). Eine neue Art (Taiga 368: Klangthemen, ADR 089) ergänzt hier eine Variante in `SkinKind`, `SkinData`,
//! `PackFile` und `FileFormat`, eine `KindSpec` und den Zweig je Funktion unten (auch `formats`, die
//! Formate, die ein Archiv der Art enthalten darf); `mod.rs`,
//! `archive.rs`, `icon.rs`, die Befehle und die Tabelle bleiben unverändert. Kein Trait, keine
//! Registry: ein `match` je Art.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;

use super::model::{SoundData, SoundTone, StyleData};
use super::validate;
use crate::dashboard::model::DashboardTaskKind;
use std::collections::HashSet;
use std::path::Path;

// Die Arten, die dieser Verwalter kennt. Der Text in der Datenbank ist der serde-Name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SkinKind {
    Style,
    Sound,
}

impl SkinKind {
    pub const ALL: [SkinKind; 2] = [SkinKind::Style, SkinKind::Sound];

    /// Die Art zu einem gespeicherten Text; `None` bei einer Art, die dieser Verwalter nicht kennt.
    pub fn parse(text: &str) -> Option<SkinKind> {
        serde_json::from_value(Value::String(text.to_owned())).ok()
    }

    pub fn text(self) -> &'static str {
        match self {
            SkinKind::Style => "style",
            SkinKind::Sound => "sound",
        }
    }
}

// Die Daten eines Pakets; in der Datenbank steht nur der Inhalt von `data`, die Art in `kind`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", content = "data", rename_all = "camelCase")]
pub enum SkinData {
    // Im `Box`, weil ein Stilpaket mit seinen vierzehn Farben groß ist.
    Style(Box<StyleData>),
    Sound(SoundData),
}

impl SkinData {
    pub fn kind(&self) -> SkinKind {
        match self {
            SkinData::Style(_) => SkinKind::Style,
            SkinData::Sound(_) => SkinKind::Sound,
        }
    }

    /// Baut die Daten aus der Art und dem JSON von `data`, wie die Tabelle und das Manifest sie
    /// halten. Der Fehler ist ein Satz.
    pub fn from_parts(kind: &str, data: Value) -> Result<SkinData, String> {
        let Some(kind) = SkinKind::parse(kind) else {
            return Err(format!("Die Art „{kind}“ kennt dieser Verwalter nicht."));
        };
        serde_json::from_value(json!({ "kind": kind.text(), "data": data }))
            .map_err(|error| format!("Die Daten sind ungültig: {error}"))
    }

    /// Der Inhalt von `data` als JSON-Wert, ohne die Art.
    pub fn data_value(&self) -> Result<Value, String> {
        let mut tagged: Value = serde_json::to_value(self)
            .map_err(|error| format!("Die Daten sind nicht speicherbar: {error}"))?;
        tagged
            .get_mut("data")
            .map(Value::take)
            .ok_or_else(|| "Die Daten sind nicht speicherbar.".to_owned())
    }
}

// Eine Datei im Paketordner, nach ihrer Rolle benannt, nicht nach ihrem Namen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PackFile {
    SidebarImage,
    ContentImage,
    Icon,
    // Der Ton einer Art von Dashboard-Karte (Taiga 368); die Datei heißt `<Name der Art>.<Endung>`.
    Sound { card_kind: DashboardTaskKind },
}

impl PackFile {
    /// Dateiname ohne Endung im Paketordner.
    pub fn stem(&self) -> &'static str {
        match self {
            PackFile::SidebarImage => "sidebar",
            PackFile::ContentImage => "content",
            PackFile::Icon => "icon",
            PackFile::Sound { card_kind } => card_kind.name(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    Png,
    Gif,
    Webp,
    Ico,
    Wav,
    Ogg,
    Mp3,
}

impl FileFormat {
    pub const ALL: [FileFormat; 7] = [
        FileFormat::Png,
        FileFormat::Gif,
        FileFormat::Webp,
        FileFormat::Ico,
        FileFormat::Wav,
        FileFormat::Ogg,
        FileFormat::Mp3,
    ];

    /// Das Format nach dem Dateikopf, nie nach dem Namen oder dem, was ein Server behauptet.
    pub fn sniff(bytes: &[u8]) -> Option<FileFormat> {
        const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        const ICO_SIGNATURE: [u8; 4] = [0x00, 0x00, 0x01, 0x00];
        if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            return Some(FileFormat::Gif);
        }
        if bytes.starts_with(&PNG_SIGNATURE) {
            return Some(FileFormat::Png);
        }
        if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
            return Some(FileFormat::Webp);
        }
        if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WAVE" {
            return Some(FileFormat::Wav);
        }
        if bytes.starts_with(b"OggS") {
            return Some(FileFormat::Ogg);
        }
        // MP3: ein ID3-Kopf oder gleich ein Rahmenkopf (elf Synchronisationsbits).
        if bytes.starts_with(b"ID3") || matches!(bytes, [0xFF, second, ..] if second & 0xE0 == 0xE0)
        {
            return Some(FileFormat::Mp3);
        }
        if bytes.starts_with(&ICO_SIGNATURE) {
            return Some(FileFormat::Ico);
        }
        None
    }

    pub fn ext(self) -> &'static str {
        match self {
            FileFormat::Png => "png",
            FileFormat::Gif => "gif",
            FileFormat::Webp => "webp",
            FileFormat::Ico => "ico",
            FileFormat::Wav => "wav",
            FileFormat::Ogg => "ogg",
            FileFormat::Mp3 => "mp3",
        }
    }
}

// Was für alle Pakete einer Art gilt: Name des Manifests im ZIP, Ordner der Dateien im ZIP und
// im Paket, größte Datei.
pub struct KindSpec {
    pub kind: SkinKind,
    pub manifest: &'static str,
    pub files_dir: &'static str,
    pub max_file_bytes: u64,
}

const MIB: u64 = 1024 * 1024;

static STYLE_SPEC: KindSpec = KindSpec {
    kind: SkinKind::Style,
    manifest: "skin.json",
    files_dir: "bilder",
    max_file_bytes: 2 * MIB,
};

static SOUND_SPEC: KindSpec = KindSpec {
    kind: SkinKind::Sound,
    manifest: "klang.json",
    files_dir: "toene",
    max_file_bytes: MIB,
};

pub fn spec(kind: SkinKind) -> &'static KindSpec {
    match kind {
        SkinKind::Style => &STYLE_SPEC,
        SkinKind::Sound => &SOUND_SPEC,
    }
}

const SOUND_FORMATS: &[FileFormat] = &[FileFormat::Wav, FileFormat::Ogg, FileFormat::Mp3];

/// Welche Formate eine Datei in dieser Rolle haben darf. Das Fenster kann ein Symbol nur aus PNG
/// oder ICO bauen.
pub fn allowed(file: &PackFile) -> &'static [FileFormat] {
    match file {
        PackFile::SidebarImage | PackFile::ContentImage => {
            &[FileFormat::Png, FileFormat::Gif, FileFormat::Webp]
        }
        PackFile::Icon => &[FileFormat::Png, FileFormat::Ico],
        PackFile::Sound { .. } => SOUND_FORMATS,
    }
}

/// Welche Formate eine Datei in einem Paket dieser Art überhaupt haben darf: die Vereinigung von
/// `allowed` über alle Rollen der Art. Der Import lehnt jede andere Datei ab, bevor er die Rolle
/// kennt.
pub fn formats(kind: SkinKind) -> &'static [FileFormat] {
    match kind {
        SkinKind::Style => &[
            FileFormat::Png,
            FileFormat::Gif,
            FileFormat::Webp,
            FileFormat::Ico,
        ],
        SkinKind::Sound => SOUND_FORMATS,
    }
}

/// Prüft und bereinigt die Daten; die Dateien, auf die sie verweisen, müssen in `dir` liegen.
pub fn validate_data(data: &mut SkinData, dir: &Path) -> Result<(), String> {
    match data {
        SkinData::Style(style) => validate::validate_style(style, dir),
        SkinData::Sound(sound) => validate::validate_sound(sound, dir),
    }
}

/// Die Dateinamen, auf die `data` verweist; nur sie behält das Aufräumen beim Start und nimmt der
/// Export mit.
pub fn referenced_files(data: &SkinData) -> HashSet<String> {
    match data {
        SkinData::Style(style) => [&style.sidebar_image, &style.content_image, &style.icon]
            .into_iter()
            .flatten()
            .cloned()
            .collect(),
        SkinData::Sound(sound) => sound
            .tones
            .values()
            .filter_map(|tone: &SoundTone| tone.file.clone())
            .collect(),
    }
}

/// Das Feld in `data`, in dem der Dateiname dieser Rolle steht; ein Satz, wenn die Rolle nicht zur
/// Art der Daten gehört.
pub fn file_ref<'a>(
    data: &'a mut SkinData,
    file: &PackFile,
) -> Result<&'a mut Option<String>, String> {
    match (data, file) {
        (SkinData::Style(style), PackFile::SidebarImage) => Ok(&mut style.sidebar_image),
        (SkinData::Style(style), PackFile::ContentImage) => Ok(&mut style.content_image),
        (SkinData::Style(style), PackFile::Icon) => Ok(&mut style.icon),
        (SkinData::Sound(sound), PackFile::Sound { card_kind }) => Ok(&mut sound
            .tones
            .entry(*card_kind)
            .or_insert_with(SoundTone::standard)
            .file),
        (SkinData::Style(_), PackFile::Sound { .. }) => {
            Err("Diese Rolle gehört zu einem Klangthema, nicht zu einem Theme.".to_owned())
        }
        (SkinData::Sound(_), _) => {
            Err("Diese Rolle gehört zu einem Theme, nicht zu einem Klangthema.".to_owned())
        }
    }
}

/// Alle Rollen der Art, unabhängig davon, welche davon `data` belegt, damit der Import jede Datei
/// unter ihrem Schema ablegt.
pub fn pack_files(data: &SkinData) -> Vec<PackFile> {
    match data {
        SkinData::Style(_) => vec![
            PackFile::SidebarImage,
            PackFile::ContentImage,
            PackFile::Icon,
        ],
        SkinData::Sound(_) => DashboardTaskKind::ALL
            .into_iter()
            .map(|card_kind: DashboardTaskKind| PackFile::Sound { card_kind })
            .collect(),
    }
}

/// Die Daten eines neuen Pakets ohne Vorlage (E17).
pub fn standard_data(kind: SkinKind) -> SkinData {
    match kind {
        SkinKind::Style => SkinData::Style(Box::new(StyleData::standard())),
        SkinKind::Sound => SkinData::Sound(SoundData::default()),
    }
}
