//! Der Systemprompt in Teilen (ADR 092): die festen Texte des Verwalters liegen als Dateien unter
//! `src-tauri/resources/anleitung/systemprompt/`, `agents::claude::process` setzt nur die Pfade und
//! Listen in ihre Platzhalter (`{dir}`, `{state}`, `{folders}`) und fügt die Teile zu einem Text.
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{CORE_KEY, CoreContext, Topic, VERSION, addenda, core_text};

pub const SCRATCHPAD: &str = include_str!("../../resources/anleitung/systemprompt/scratchpad.md");
pub const COMMANDS: &str = include_str!("../../resources/anleitung/systemprompt/befehle.md");
pub const ARTIFACTS: &str = include_str!("../../resources/anleitung/systemprompt/artefakte.md");
pub const ARTIFACT_TOOLS: &str =
    include_str!("../../resources/anleitung/systemprompt/artefakte-werkzeuge.md");
pub const ARTIFACT_PUBLISH: &str =
    include_str!("../../resources/anleitung/systemprompt/artefakte-veroeffentlichen.md");
pub const FOLDERS: &str = include_str!("../../resources/anleitung/systemprompt/ordner.md");
pub const SESSION_TOOLS: &str = include_str!("../../resources/anleitung/systemprompt/sessions.md");

// Woher ein Teil stammt.
pub const ORIGIN_MANAGER: &str = "Verwalter";
pub const ORIGIN_TYPE: &str = "Typ";

// Ein Teil des Systemprompts mit Titel und Herkunft; die Oberfläche zeigt ihn so (ADR 092).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PromptPart {
    pub title: String,
    pub origin: String,
    pub text: String,
}

impl PromptPart {
    pub fn new(title: &str, origin: &str, text: String) -> Self {
        Self {
            title: title.to_owned(),
            origin: origin.to_owned(),
            text,
        }
    }
}

// Der Kern der Anleitung mit den angebotenen Themen und der Ergänzung des Nutzers (prozessweit, `set_addenda`).
pub fn core_part(context: CoreContext, topics: &[&Topic]) -> PromptPart {
    let addenda = addenda();
    let addendum = addenda.get(CORE_KEY).map(String::as_str);
    let has_addendum = addendum.is_some_and(|text: &str| !text.trim().is_empty());
    let origin = if has_addendum {
        format!("mitgeliefert · {VERSION} + Ergänzung")
    } else {
        format!("mitgeliefert · {VERSION}")
    };
    PromptPart::new(
        "Kern der Anleitung",
        &origin,
        core_text(topics, context, addendum),
    )
}
