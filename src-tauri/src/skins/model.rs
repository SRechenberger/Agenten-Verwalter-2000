//! Typen eines Themes (Stilpaket, ADR 086), soweit sie nicht von der Art abhängen. Was je Art
//! verschieden ist, steht in `kinds.rs`. Die Oberfläche bekommt die Typen über `pnpm bindings`.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::kinds::SkinData;

pub const MAX_NAME_CHARS: usize = 40;
pub const MAX_OPACITY: u8 = 60;
pub const DEFAULT_SIDEBAR_OPACITY: u8 = 20;
pub const DEFAULT_CONTENT_OPACITY: u8 = 10;

// Sieben Farben, je `#rrggbb`, gespeichert klein.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StyleColors {
    pub base: String,
    pub sidebar: String,
    pub surface: String,
    pub fg: String,
    pub muted: String,
    pub accent: String,
    pub border: String,
}

impl StyleColors {
    /// Reihenfolge der Standardwerte: base, sidebar, surface, fg, muted, accent, border.
    fn from_hex(hex: [&str; 7]) -> StyleColors {
        let [base, sidebar, surface, fg, muted, accent, border] = hex.map(str::to_owned);
        StyleColors {
            base,
            sidebar,
            surface,
            fg,
            muted,
            accent,
            border,
        }
    }

    pub fn all_mut(&mut self) -> [&mut String; 7] {
        [
            &mut self.base,
            &mut self.sidebar,
            &mut self.surface,
            &mut self.fg,
            &mut self.muted,
            &mut self.accent,
            &mut self.border,
        ]
    }
}

// Die Farben je Satz, zwei Hintergrundbilder mit Deckkraft in Prozent (höchstens `MAX_OPACITY`)
// und das Fenster-Symbol. Bilder und Symbol sind Dateinamen im Paketordner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StyleData {
    pub dark: StyleColors,
    pub light: StyleColors,
    pub sidebar_image: Option<String>,
    pub sidebar_opacity: u8,
    pub content_image: Option<String>,
    pub content_opacity: u8,
    pub icon: Option<String>,
}

impl StyleData {
    /// Die Standardwerte eines neuen Themes (E17): die Farben von `src/styles/theme.css`.
    pub fn standard() -> StyleData {
        StyleData {
            light: StyleColors::from_hex([
                "#ffffff", "#f8f8f8", "#ffffff", "#3c3c3c", "#6e6e6e", "#c4572f", "#cecece",
            ]),
            dark: StyleColors::from_hex([
                "#1f1f1f", "#181818", "#252526", "#d4d4d4", "#8f8f8f", "#e0825c", "#3c3c3c",
            ]),
            sidebar_image: None,
            sidebar_opacity: DEFAULT_SIDEBAR_OPACITY,
            content_image: None,
            content_opacity: DEFAULT_CONTENT_OPACITY,
            icon: None,
        }
    }
}

// Ein Paket mit allen Daten. `dir` ist der absolute Ordner seiner Dateien.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SkinPack {
    pub id: String,
    pub name: String,
    pub data: SkinData,
    pub changed_at: String,
    pub dir: String,
}
